//! The Folders page: the folders models may work in. Add folder… opens the normal folder picker; each folder can be
//! made read-only or removed. That is all there is to it: no policy files, no typed paths.
use crate::folders::{self, Places};
use gtk::{gio, prelude::*};
use std::{path::PathBuf, rc::Rc};

/// Set once the list builder exists, so its own buttons can refill it.
type Refill = Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>>;

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    if !class.is_empty() {
        label.add_css_class(class);
    }
    label
}

/// `changed` is called with the managed policy after every change (None when no folders are left), so the rest of the
/// app opens it.
pub fn build(window: gtk::Window, notice: gtk::Label, changed: Rc<dyn Fn(Option<PathBuf>)>) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.add_css_class("material-card");
    let inner = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for set in [gtk::Box::set_margin_top, gtk::Box::set_margin_bottom, gtk::Box::set_margin_start, gtk::Box::set_margin_end] {
        set(&inner, 12);
    }
    inner.set_vexpand(true);
    root.append(&inner);
    inner.append(&label("Your folders", "detail-title"));
    inner.append(&label(
        "Models work only in these folders: they read, change files and run commands there, and nothing else on your \
         computer is visible to them. Keys, .env files, recovery codes and other secrets inside are hidden automatically. \
         Every change a model makes can be undone.",
        "muted",
    ));
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.set_widget_name("folders-list");
    list.add_css_class("material-card");
    inner.append(&list);
    let add = gtk::Button::with_label("Add folder…");
    add.set_widget_name("add-folder");
    add.add_css_class("suggested-action");
    add.set_halign(gtk::Align::Start);
    add.set_tooltip_text(Some("Choose a folder models may work in"));
    inner.append(&add);

    let places = Places::from_env();
    let refill: Refill = Rc::default();
    let report = {
        let notice = notice.clone();
        let changed = Rc::clone(&changed);
        let refill = Rc::clone(&refill);
        Rc::new(move |result: anyhow::Result<Option<PathBuf>>, done: String| {
            match result {
                Ok(policy) => {
                    changed(policy);
                    notice.set_text(&done);
                }
                Err(error) => notice.set_text(&format!("{error:#}")),
            }
            if let Some(refill) = refill.borrow().as_ref() {
                refill();
            }
        })
    };
    let fill: Rc<dyn Fn()> = {
        let list = list.clone();
        let places = places.as_ref().ok().cloned();
        let report = Rc::clone(&report);
        Rc::new(move || {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let Some(places) = places.clone() else {
                list.append(&label("Your home folder could not be found.", "muted"));
                return;
            };
            let folders = folders::list(&places).unwrap_or_default();
            if folders.is_empty() {
                let empty = label("No folders yet. Add the folders models may work in, for example your projects folder.", "muted");
                for set in [gtk::Label::set_margin_top, gtk::Label::set_margin_bottom, gtk::Label::set_margin_start] {
                    set(&empty, 10);
                }
                list.append(&empty);
            }
            for (index, folder) in folders.into_iter().enumerate() {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                for set in [gtk::Box::set_margin_top, gtk::Box::set_margin_bottom, gtk::Box::set_margin_start, gtk::Box::set_margin_end] {
                    set(&row, 8);
                }
                let icon = gtk::Image::from_icon_name("folder-symbolic");
                row.append(&icon);
                let path = label(&folder.path.display().to_string(), "");
                path.set_hexpand(true);
                path.set_wrap(false);
                path.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                path.set_tooltip_text(folder.path.to_str());
                row.append(&path);
                let read_only = gtk::CheckButton::with_label("Read only");
                read_only.set_widget_name(&format!("folder-read-only-{index}"));
                read_only.set_active(folder.read_only);
                read_only.set_tooltip_text(Some("Models may look at this folder but never change anything in it"));
                {
                    let places = places.clone();
                    let path = folder.path.clone();
                    let report = Rc::clone(&report);
                    read_only.connect_toggled(move |check| {
                        let on = check.is_active();
                        let result = folders::set_read_only(&places, &path, on).map(Some);
                        let done = format!("{} is {}.", path.display(), if on { "read-only for models now" } else { "writable for models again" });
                        report(result, done);
                    });
                }
                row.append(&read_only);
                let remove = gtk::Button::with_label("Remove");
                remove.set_widget_name(&format!("folder-remove-{index}"));
                remove.set_tooltip_text(Some("Models no longer see this folder (nothing in it is touched)"));
                {
                    let places = places.clone();
                    let path = folder.path.clone();
                    let report = Rc::clone(&report);
                    remove.connect_clicked(move |_| {
                        let result = folders::remove(&places, &path);
                        report(result, format!("Removed {} (nothing in it was touched).", path.display()));
                    });
                }
                row.append(&remove);
                list.append(&row);
            }
        })
    };
    *refill.borrow_mut() = Some(Rc::clone(&fill));
    fill();

    {
        let report = Rc::clone(&report);
        let places = places.ok();
        add.connect_clicked(move |_| {
            let Some(places) = places.clone() else { return };
            let report = Rc::clone(&report);
            let dialog = gtk::FileDialog::builder().title("Choose a folder models may work in").modal(true).build();
            dialog.select_folder(Some(&window), gio::Cancellable::NONE, move |result| {
                if let Ok(folder) = result
                    && let Some(path) = folder.path()
                {
                    let result = folders::add(&places, &path).map(Some);
                    report(result, format!("Added {}. New chats and jobs can work there.", path.display()));
                }
            });
        });
    }
    // Shown again (another window or the migration may have changed it): read it fresh.
    root.connect_map(move |_| fill());
    root
}
