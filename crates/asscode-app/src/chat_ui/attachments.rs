use super::*;
use chat::attachment::{Attachment, MAX_FILES};
use gtk::gdk;

#[derive(Clone)]
pub(super) struct Tray {
    row: gtk::Box,
    state: Rc<RefCell<State>>,
    notice: gtk::Label,
    loading: Rc<std::cell::Cell<bool>>,
}

impl Tray {
    pub(super) fn new(
        state: &Rc<RefCell<State>>,
        notice: &gtk::Label,
        parent: &gtk::ApplicationWindow,
        inner: &gtk::Box,
        scroll: &gtk::ScrolledWindow,
        input: &gtk::TextView,
    ) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let attach = gtk::Button::builder()
            .label("Attach…")
            .tooltip_text("Attach up to 4 files or drop them here. Files go to the selected model when you send.")
            .build();
        attach.set_widget_name("chat-attach");
        let composer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        attach.set_valign(gtk::Align::Start);
        let buttons = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let paste = gtk::Button::with_label("Paste");
        paste.set_widget_name("chat-paste");
        paste.set_tooltip_text(Some("Paste text, pictures or copied files (Ctrl+V)"));
        buttons.append(&attach);
        buttons.append(&paste);
        composer.append(&buttons);
        let body = gtk::Box::new(gtk::Orientation::Vertical, 4);
        body.set_hexpand(true);
        body.append(&row);
        body.append(scroll);
        composer.append(&body);
        inner.append(&composer);
        let tray = Self { row, state: state.clone(), notice: notice.clone(), loading: Rc::default() };
        let weak = input.downgrade();
        paste.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.grab_focus();
                view.emit_paste_clipboard();
            }
        });
        // GTK's stock menu disables Paste for non-text formats. Offer an explicit
        // action there too, using the same signal as the button and Ctrl+V.
        let menu = gio::Menu::new();
        menu.append(Some("Paste files or picture"), Some("chat.paste"));
        let actions = gio::SimpleActionGroup::new();
        let action = gio::SimpleAction::new("paste", None);
        let weak = input.downgrade();
        action.connect_activate(move |_, _| {
            if let Some(view) = weak.upgrade() {
                view.emit_paste_clipboard();
            }
        });
        actions.add_action(&action);
        input.insert_action_group("chat", Some(&actions));
        input.set_extra_menu(Some(&menu));
        let target = tray.clone();
        input.connect_paste_clipboard(move |view| {
            let clipboard = view.clipboard();
            let formats = clipboard.formats();
            let files =
                formats.contains_type(gdk::FileList::static_type()) || formats.contain_mime_type("text/uri-list");
            let images = ["image/png", "image/jpeg", "image/webp", "image/gif"];
            if !files
                && !formats.contains_type(gdk::Texture::static_type())
                && !images.iter().any(|m| formats.contain_mime_type(m))
            {
                return;
            }
            view.stop_signal_emission_by_name("paste-clipboard");
            if !target.ready() {
                return;
            }
            let Some(tab) = target.state.borrow().active.clone() else {
                target.notice.set_text("Open a chat first.");
                return;
            };
            if target.state.borrow().files().len() >= MAX_FILES {
                target.notice.set_text("Attach up to four files per message.");
                return;
            }
            let tray = target.clone();
            tray.loading.set(true);
            tray.notice.set_text("Reading clipboard…");
            glib::spawn_future_local(async move {
                if files {
                    let result =
                        clipboard.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await;
                    tray.loading.set(false);
                    if tray.state.borrow().active.as_ref() != Some(&tab) {
                        tray.notice.set_text("Chat changed. Paste cancelled.");
                        return;
                    }
                    match result.ok().and_then(|v| v.get::<gdk::FileList>().ok()) {
                        Some(list) if !list.files().is_empty() => {
                            tray.add(list.files());
                        }
                        _ => tray.notice.set_text("Could not read copied files."),
                    }
                    return;
                }
                let result = async {
                    let (stream, _) = clipboard.read_future(&images, glib::Priority::DEFAULT).await?;
                    let mut bytes = Vec::new();
                    loop {
                        let chunk = stream.read_bytes_future(65536, glib::Priority::DEFAULT).await?;
                        if chunk.is_empty() {
                            break;
                        }
                        anyhow::ensure!(bytes.len() + chunk.len() <= 16 * 1024 * 1024, "Maximum file size is 16 MiB");
                        bytes.extend_from_slice(&chunk);
                    }
                    gio::spawn_blocking(move || Attachment::clipboard_image(bytes))
                        .await
                        .map_err(|_| anyhow::anyhow!("Could not decode picture"))?
                }
                .await;
                tray.loading.set(false);
                if tray.state.borrow().active.as_ref() != Some(&tab) {
                    tray.notice.set_text("Chat changed. Paste cancelled.");
                    return;
                }
                match result {
                    Ok(image) => tray.append(tab, vec![image]),
                    Err(e) => tray.notice.set_text(&format!("Nothing pasted. {e}")),
                }
            });
        });
        let owner = parent.downgrade();
        let pick = tray.clone();
        attach.connect_clicked(move |_| {
            let Some(parent) = owner.upgrade() else { return };
            let Some(tab) = pick.state.borrow().active.clone() else {
                pick.notice.set_text("Open a chat first.");
                return;
            };
            let pick = pick.clone();
            gtk::FileDialog::builder().title("Attach text files or pictures").modal(true).build().open_multiple(
                Some(&parent),
                gio::Cancellable::NONE,
                move |result| match result {
                    Ok(items) if pick.state.borrow().active.as_ref() == Some(&tab) => {
                        pick.add(
                            items
                                .iter::<glib::Object>()
                                .flatten()
                                .filter_map(|item| item.downcast::<gio::File>().ok())
                                .collect(),
                        );
                    }
                    Err(e) if !e.matches(gtk::DialogError::Dismissed) => pick.notice.set_text(&e.to_string()),
                    _ => {}
                },
            );
        });
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop.set_propagation_phase(gtk::PropagationPhase::Capture);
        let target = tray.clone();
        drop.connect_drop(move |_, value, _, _| {
            value.get::<gdk::FileList>().is_ok_and(|list| target.add(list.files()))
        });
        inner.add_controller(drop);
        tray
    }
    pub(super) fn loading(&self) -> bool {
        self.loading.get()
    }
    pub(super) fn ready(&self) -> bool {
        if self.loading.get() {
            self.notice.set_text("Wait for the attachments to finish loading.");
            false
        } else {
            true
        }
    }
    fn add(&self, files: Vec<gio::File>) -> bool {
        let Some(tab) = self.state.borrow().active.clone() else {
            self.notice.set_text("Open a chat first.");
            return false;
        };
        if !self.ready() {
            return false;
        }
        if files.len() + self.state.borrow().files().len() > MAX_FILES {
            self.notice.set_text("Attach up to four files per message.");
            return false;
        }
        let Some(paths) = files.iter().map(|f| f.path()).collect::<Option<Vec<_>>>() else {
            self.notice.set_text("Only local files can be attached.");
            return false;
        };
        self.loading.set(true);
        self.notice.set_text("Reading attachments…");
        let tray = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                paths.iter().map(|p| Attachment::read(p)).collect::<anyhow::Result<Vec<_>>>()
            })
            .await;
            tray.loading.set(false);
            if tray.state.borrow().active.as_ref() != Some(&tab) {
                tray.notice.set_text("Chat changed. Files were not attached.");
                return;
            }
            match result {
                Ok(Ok(files)) => tray.append(tab, files),
                Ok(Err(e)) => tray.notice.set_text(&format!("Nothing added. {e}")),
                Err(_) => tray.notice.set_text("Could not prepare attachments."),
            }
        });
        true
    }
    fn append(&self, tab: Tab, files: Vec<Attachment>) {
        self.state.borrow_mut().files.entry(tab).or_default().extend(files);
        self.state.borrow_mut().files_changed = true;
        self.render();
        self.notice.set_text("Attached copies go to the selected model on Send. Check for sensitive content.");
    }
    pub(super) fn render(&self) {
        while let Some(child) = self.row.first_child() {
            self.row.remove(&child);
        }
        let state = self.state.borrow();
        self.row.set_visible(!state.files().is_empty());
        for (i, file) in state.files().iter().enumerate() {
            let chip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            if let Some(png) = file.image()
                && let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from(png))
            {
                let image = gtk::Image::from_paintable(Some(&texture));
                image.set_pixel_size(32);
                chip.append(&image);
            }
            let label = gtk::Label::builder()
                .label(file.name())
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .max_width_chars(14)
                .build();
            chip.append(&label);
            chip.append(&gtk::Image::from_icon_name("window-close-symbolic"));
            let remove = gtk::Button::builder().child(&chip).tooltip_text(format!("Remove {}", file.name())).build();
            remove.set_widget_name("chat-remove-attachment");
            let state = self.state.clone();
            let row = self.row.downgrade();
            let notice = self.notice.clone();
            let loading = self.loading.clone();
            remove.connect_clicked(move |_| {
                let Some(row) = row.upgrade() else { return };
                let mut s = state.borrow_mut();
                if let Some(tab) = s.active.clone()
                    && let Some(files) = s.files.get_mut(&tab)
                    && i < files.len()
                {
                    files.remove(i);
                    s.files_changed = true;
                }
                drop(s);
                Tray { row, state: state.clone(), notice: notice.clone(), loading: loading.clone() }.render();
            });
            self.row.append(&remove);
        }
    }
}
