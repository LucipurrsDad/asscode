//! The Chat page: open chats as tabs, an "Open chat…" list of every chat, a conversation view that streams the
//! model's answer, and a message box. Each message runs as its own turn process (`--chat-turn`), so the window stays
//! responsive and Stop can end exactly that turn.
use asscode_core::chat;
use asscode_providers::{Provider, Status};
use gtk::{gio, glib, prelude::*};
use std::{
    cell::RefCell,
    collections::HashMap,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command},
    rc::Rc,
    time::Duration,
};

/// An open tab: a chat on disk, or a new chat whose provider is still being chosen.
#[derive(Clone, PartialEq)]
enum Tab {
    Draft,
    Chat(String),
}

#[derive(Default)]
struct State {
    tabs: Vec<Tab>,
    active: Option<Tab>,
    /// Turn workers started by this window, by chat id.
    workers: HashMap<String, Child>,
    /// What the conversation view shows now (re-rendered only when it changes).
    shown: Option<String>,
    showing_changes: bool,
}

/// Set once the tab builder exists, so tab buttons can call it.
type Rebuild = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

pub struct ChatPage {
    pub root: gtk::Box,
    /// Open a chat (by id) in a tab and show it.
    pub open: Rc<dyn Fn(String)>,
    /// Call when the provider list changes.
    pub refresh_providers: Rc<dyn Fn()>,
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    if !class.is_empty() {
        label.add_css_class(class);
    }
    label
}

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::OpenAi => "OpenAI",
        Provider::Ollama => "Ollama",
    }
}

fn date(seconds: u64) -> String {
    glib::DateTime::from_unix_local(seconds as i64)
        .ok()
        .and_then(|time| time.format("%b %e, %H:%M").ok())
        .map(|text| text.to_string())
        .unwrap_or_default()
}

/// The conversation as text plus where each speaker's name starts and ends (for bold).
fn render(store: &Path, chat: &chat::Chat) -> (String, Vec<(usize, usize)>) {
    let model = provider_name(chat.provider);
    let mut text = String::new();
    let mut names = Vec::new();
    let mut add = |name: &str, body: &str, text: &mut String| {
        let start = text.chars().count();
        text.push_str(name);
        names.push((start, text.chars().count()));
        text.push('\n');
        text.push_str(body.trim_end());
        text.push_str("\n\n");
    };
    for message in chat::messages(store, &chat.id) {
        let name = match message.role.as_str() {
            "you" => "You",
            "model" => model,
            _ => "AssCode",
        };
        add(name, &message.text, &mut text);
    }
    if let Some(live) = chat::live(store, &chat.id) {
        let body = if live.trim().is_empty() { "…".to_owned() } else { format!("{live} …") };
        add(&format!("{model} (answering)"), &body, &mut text);
    }
    (text, names)
}

pub fn build(
    store: PathBuf,
    parent: gtk::ApplicationWindow,
    providers: Rc<RefCell<Vec<Status>>>,
    policy: Rc<dyn Fn() -> Option<PathBuf>>,
    notice: gtk::Label,
) -> ChatPage {
    let state = Rc::new(RefCell::new(State::default()));
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.add_css_class("material-card");
    let inner = gtk::Box::new(gtk::Orientation::Vertical, 8);
    inner.set_margin_top(10);
    inner.set_margin_bottom(10);
    inner.set_margin_start(10);
    inner.set_margin_end(10);
    inner.set_vexpand(true);
    root.append(&inner);

    // Tabs, New chat, Open chat.
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let tab_scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .build();
    let tab_strip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    tab_strip.set_widget_name("chat-tabs");
    tab_scroll.set_child(Some(&tab_strip));
    let new_chat = gtk::Button::with_label("+ New chat");
    new_chat.set_widget_name("new-chat");
    new_chat.add_css_class("suggested-action");
    let past = gtk::StringList::new(&["Open chat…"]);
    let open_chat = gtk::DropDown::builder().model(&past).build();
    open_chat.set_widget_name("open-chat");
    open_chat.set_tooltip_text(Some("Every chat you have had, newest first; pick one to open it in a tab"));
    top.append(&tab_scroll);
    top.append(&new_chat);
    top.append(&open_chat);
    inner.append(&top);

    // Setup for a new chat (provider, model, tools); a fixed description once the chat has started.
    let setup = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let provider_names = gtk::StringList::new(&["Choose a provider…"]);
    let provider_pick = gtk::DropDown::builder().model(&provider_names).build();
    provider_pick.set_widget_name("chat-provider");
    let model_names = gtk::StringList::new(&[]);
    let model_pick = gtk::DropDown::builder().model(&model_names).build();
    model_pick.set_widget_name("chat-model");
    let use_tools = gtk::CheckButton::with_label("Let it use AssCode tools");
    use_tools.set_widget_name("chat-tools");
    for (caption, widget) in [
        ("Provider", provider_pick.clone().upcast::<gtk::Widget>()),
        ("Model", model_pick.clone().upcast::<gtk::Widget>()),
    ] {
        let field = gtk::Box::new(gtk::Orientation::Vertical, 2);
        field.append(&label(caption, "muted"));
        field.append(&widget);
        setup.append(&field);
    }
    use_tools.set_valign(gtk::Align::End);
    setup.append(&use_tools);
    inner.append(&setup);
    let about = label("", "muted");
    about.set_widget_name("chat-about");
    inner.append(&about);

    let view = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(8)
        .right_margin(8)
        .top_margin(6)
        .bottom_margin(6)
        .build();
    view.set_widget_name("chat-view");
    view.buffer().create_tag(Some("who"), &[("weight", &700i32)]);
    let transcript = gtk::ScrolledWindow::builder().child(&view).vexpand(true).hexpand(true).build();
    transcript.add_css_class("material-card");
    inner.append(&transcript);

    let input = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).left_margin(8).right_margin(8).top_margin(6).bottom_margin(6).build();
    input.set_widget_name("chat-input");
    let input_scroll = gtk::ScrolledWindow::builder().child(&input).min_content_height(70).max_content_height(180).build();
    input_scroll.set_propagate_natural_height(true);
    input_scroll.add_css_class("material-card");
    inner.append(&input_scroll);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let send = gtk::Button::with_label("Send");
    send.set_widget_name("chat-send");
    send.add_css_class("suggested-action");
    send.set_tooltip_text(Some("Send (Ctrl+Enter)"));
    let stop = gtk::Button::with_label("Stop");
    stop.set_widget_name("chat-stop");
    let changes = gtk::ToggleButton::with_label("Show file changes");
    changes.set_widget_name("chat-changes");
    let evidence = gtk::Button::with_label("Open evidence page");
    evidence.set_widget_name("chat-evidence");
    evidence.set_tooltip_text(Some("The whole chat with every tool call and file change as one HTML page, opened in your browser"));
    let videos = gtk::Button::with_label("Open videos");
    videos.set_widget_name("chat-videos");
    videos.set_tooltip_text(Some("Play the videos this chat made in your system video player"));
    let undo = gtk::Button::with_label("Undo file changes");
    undo.set_widget_name("chat-undo");
    undo.add_css_class("destructive-action");
    let hint = label("Ctrl+Enter sends.", "muted");
    hint.set_hexpand(true);
    for widget in [send.upcast_ref::<gtk::Widget>(), stop.upcast_ref(), changes.upcast_ref(), evidence.upcast_ref(), videos.upcast_ref(), undo.upcast_ref(), hint.upcast_ref()] {
        actions.append(widget);
    }
    inner.append(&actions);

    let active_chat = {
        let state = Rc::clone(&state);
        move || match state.borrow().active.clone() {
            Some(Tab::Chat(id)) => Some(id),
            _ => None,
        }
    };

    // Models of the chosen provider.
    let show_models = {
        let providers = Rc::clone(&providers);
        let model_names = model_names.clone();
        let provider_pick = provider_pick.clone();
        let use_tools = use_tools.clone();
        let policy = Rc::clone(&policy);
        move || {
            let providers = providers.borrow();
            model_names.splice(0, model_names.n_items(), &[]);
            let status = provider_pick.selected().checked_sub(1).and_then(|index| providers.get(index as usize));
            if let Some(status) = status {
                for index in 0..status.models.len() {
                    model_names.append(&status.model_label(index));
                }
            }
            let ollama = status.is_some_and(|status| Provider::parse(&status.provider).ok() == Some(Provider::Ollama));
            let folder = policy();
            use_tools.set_sensitive(folder.is_some() && !ollama);
            // On whenever the chosen provider can use tools in an open policy's folder; the owner can untick it.
            use_tools.set_active(folder.is_some() && !ollama);
            use_tools.set_label(Some(&match (&folder, ollama) {
                (_, true) => "AssCode tools are not available for Ollama yet".to_owned(),
                (None, _) => "Let it use AssCode tools (first make or open a policy on the Policy page)".to_owned(),
                (Some(path), _) => {
                    let workspace = asscode_policy::profile::Profile::load(path)
                        .map(|(profile, _)| profile.workspace.display().to_string())
                        .unwrap_or_else(|_| path.display().to_string());
                    format!("Let it use AssCode tools in {workspace}")
                }
            }));
        }
    };
    let refresh_providers: Rc<dyn Fn()> = {
        let providers = Rc::clone(&providers);
        let provider_names = provider_names.clone();
        let provider_pick = provider_pick.clone();
        let show_models = show_models.clone();
        Rc::new(move || {
            let names: Vec<String> = providers.borrow().iter().map(|status| status.label.clone()).collect();
            let previous = provider_pick.selected();
            let mut items = vec![if names.is_empty() { "No provider found" } else { "Choose a provider…" }];
            items.extend(names.iter().map(String::as_str));
            provider_names.splice(0, provider_names.n_items(), &items);
            provider_pick.set_selected(if (previous as usize) <= names.len() { previous } else { 0 });
            show_models();
        })
    };
    let models = show_models.clone();
    provider_pick.connect_selected_notify(move |_| models());

    // Tabs and the "Open chat" list from the state and the chats on disk.
    let rebuild: Rebuild = Rc::default();
    let rebuild_tabs: Rc<dyn Fn()> = {
        let state = Rc::clone(&state);
        let store = store.clone();
        let tab_strip = tab_strip.clone();
        let past = past.clone();
        let open_chat = open_chat.clone();
        let rebuild = Rc::clone(&rebuild);
        let setup = setup.clone();
        let about = about.clone();
        let show_models = show_models.clone();
        Rc::new(move || {
            while let Some(child) = tab_strip.first_child() {
                tab_strip.remove(&child);
            }
            let (tabs, active) = {
                let state = state.borrow();
                (state.tabs.clone(), state.active.clone())
            };
            let ids: Vec<String> = tabs.iter().filter_map(|tab| if let Tab::Chat(id) = tab { Some(id.clone()) } else { None }).collect();
            let _ = chat::save_tabs(&store, &ids);
            for tab in &tabs {
                let title = match tab {
                    Tab::Draft => "New chat".to_owned(),
                    Tab::Chat(id) => chat::load(&store, id).map(|chat| chat.title).unwrap_or_else(|_| "Missing chat".into()),
                };
                let short: String = if title.chars().count() > 28 { format!("{}…", title.chars().take(27).collect::<String>()) } else { title.clone() };
                let button = gtk::ToggleButton::with_label(&short);
                button.set_tooltip_text(Some(&title));
                button.set_active(active.as_ref() == Some(tab));
                button.set_widget_name("chat-tab");
                let close = gtk::Button::with_label("×");
                close.set_tooltip_text(Some("Close this tab (the chat is kept; reopen it from Open chat…)"));
                let pair = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                pair.append(&button);
                pair.append(&close);
                tab_strip.append(&pair);
                let pick = tab.clone();
                let chosen_state = Rc::clone(&state);
                let again = Rc::clone(&rebuild);
                button.connect_clicked(move |_| {
                    chosen_state.borrow_mut().active = Some(pick.clone());
                    chosen_state.borrow_mut().shown = None;
                    if let Some(rebuild) = again.borrow().clone() {
                        rebuild();
                    }
                });
                let gone = tab.clone();
                let closing_state = Rc::clone(&state);
                let again = Rc::clone(&rebuild);
                close.connect_clicked(move |_| {
                    {
                        let mut state = closing_state.borrow_mut();
                        let index = state.tabs.iter().position(|tab| *tab == gone);
                        state.tabs.retain(|tab| *tab != gone);
                        if state.active.as_ref() == Some(&gone) {
                            let next = index.and_then(|index| state.tabs.get(index.saturating_sub(1)).cloned()).or_else(|| state.tabs.first().cloned());
                            state.active = next;
                        }
                        state.shown = None;
                    }
                    if let Some(rebuild) = again.borrow().clone() {
                        rebuild();
                    }
                });
            }
            let chats = chat::list(&store);
            let mut items = vec!["Open chat…".to_owned()];
            items.extend(chats.iter().map(|chat| format!("{} — {} · {}", chat.title, provider_name(chat.provider), date(chat.updated))));
            let items: Vec<&str> = items.iter().map(String::as_str).collect();
            past.splice(0, past.n_items(), &items);
            open_chat.set_selected(0);
            // The setup row is for a chat that has not started; a started chat shows what it is fixed to.
            let started = match &active {
                Some(Tab::Chat(id)) => chat::load(&store, id).ok(),
                _ => None,
            };
            setup.set_visible(matches!(active, Some(Tab::Draft)));
            about.set_text(&match (&active, &started) {
                (None, _) => "No chat open. Press + New chat, or pick an earlier one from Open chat….".to_owned(),
                (Some(Tab::Draft), _) => "Pick who to talk to, then write your first message. The provider and tools stay fixed for this chat; \
                    the model remembers the whole conversation."
                    .to_owned(),
                (Some(Tab::Chat(_)), Some(chat)) => {
                    let model = chat.model.as_deref().unwrap_or("default model");
                    let tools = match &chat.policy {
                        Some(path) => asscode_policy::profile::Profile::load(path)
                            .map(|(profile, _)| format!("AssCode tools in {}", profile.workspace.display()))
                            .unwrap_or_else(|_| "AssCode tools (its policy can no longer be read)".into()),
                        None => "no tools".into(),
                    };
                    // The exact model the CLI reported on the latest answer, when it says.
                    let used = std::fs::read_dir(store.join("chats").join(&chat.id).join("turns"))
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter_map(|entry| Some((entry.file_name().to_str()?.parse::<u32>().ok()?, entry.path())))
                        .max()
                        .and_then(|(_, turn)| std::fs::read(turn.join("result.json")).ok())
                        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                        .and_then(|result| result["model_used"].as_str().map(String::from));
                    let model = match used {
                        Some(used) => format!("{model} ({used})"),
                        None => model.to_owned(),
                    };
                    format!("{} · {model} · {tools} · started {}", provider_name(chat.provider), date(chat.created))
                }
                (Some(Tab::Chat(_)), None) => "This chat can no longer be read.".to_owned(),
            });
            if matches!(active, Some(Tab::Draft)) {
                show_models();
            }
        })
    };
    *rebuild.borrow_mut() = Some(Rc::clone(&rebuild_tabs));

    // Chats made elsewhere (another window, a test) show up whenever the page is shown.
    {
        let rebuild_tabs = Rc::clone(&rebuild_tabs);
        root.connect_map(move |_| rebuild_tabs());
    }
    // Restore the tabs that were open last time.
    {
        let mut state = state.borrow_mut();
        state.tabs = chat::open_tabs(&store).into_iter().map(Tab::Chat).collect();
        state.active = state.tabs.first().cloned();
    }
    rebuild_tabs();

    {
        let state = Rc::clone(&state);
        let rebuild_tabs = Rc::clone(&rebuild_tabs);
        let provider_pick = provider_pick.clone();
        let input = input.clone();
        let use_tools = use_tools.clone();
        new_chat.connect_clicked(move |_| {
            {
                let mut state = state.borrow_mut();
                if !state.tabs.contains(&Tab::Draft) {
                    state.tabs.push(Tab::Draft);
                }
                state.active = Some(Tab::Draft);
                state.shown = None;
            }
            provider_pick.set_selected(0);
            rebuild_tabs();
            // Tools on by default whenever a policy is open (show_models has just set what is possible).
            use_tools.set_active(use_tools.is_sensitive());
            input.grab_focus();
        });
    }
    {
        let state = Rc::clone(&state);
        let store = store.clone();
        let rebuild_tabs = Rc::clone(&rebuild_tabs);
        open_chat.connect_selected_notify(move |pick| {
            let index = pick.selected();
            if index == 0 {
                return;
            }
            let Some(chosen) = chat::list(&store).get(index as usize - 1).map(|chat| chat.id.clone()) else { return };
            {
                let mut state = state.borrow_mut();
                let tab = Tab::Chat(chosen);
                if !state.tabs.contains(&tab) {
                    state.tabs.push(tab.clone());
                }
                state.active = Some(tab);
                state.shown = None;
            }
            // Rebuilding resets this list, so do it after the selection signal has finished.
            let rebuild_tabs = Rc::clone(&rebuild_tabs);
            glib::idle_add_local_once(move || rebuild_tabs());
        });
    }

    let do_send: Rc<dyn Fn()> = {
        let state = Rc::clone(&state);
        let store = store.clone();
        let providers = Rc::clone(&providers);
        let provider_pick = provider_pick.clone();
        let model_pick = model_pick.clone();
        let use_tools = use_tools.clone();
        let policy = Rc::clone(&policy);
        let input = input.clone();
        let notice = notice.clone();
        let rebuild_tabs = Rc::clone(&rebuild_tabs);
        Rc::new(move || {
            let buffer = input.buffer();
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string();
            if text.trim().is_empty() {
                return;
            }
            let active = state.borrow().active.clone();
            let id = match active {
                None => {
                    notice.set_text("Press + New chat first.");
                    return;
                }
                Some(Tab::Chat(id)) => id,
                Some(Tab::Draft) => {
                    let providers = providers.borrow();
                    let Some(status) = provider_pick.selected().checked_sub(1).and_then(|index| providers.get(index as usize)) else {
                        notice.set_text("Choose who to talk to first.");
                        provider_pick.emit_by_name::<()>("activate", &[]);
                        return;
                    };
                    let model = status.models.get(model_pick.selected() as usize).cloned();
                    let tools = if use_tools.is_active() { policy() } else { None };
                    let Ok(provider) = Provider::parse(&status.provider) else {
                        notice.set_text("Unknown provider.");
                        return;
                    };
                    match chat::create(&store, provider, model, tools) {
                        Ok(made) => {
                            let mut state = state.borrow_mut();
                            let tab = Tab::Chat(made.id.clone());
                            if let Some(slot) = state.tabs.iter_mut().find(|tab| **tab == Tab::Draft) {
                                *slot = tab.clone();
                            } else {
                                state.tabs.push(tab.clone());
                            }
                            state.active = Some(tab);
                            made.id
                        }
                        Err(error) => {
                            notice.set_text(&format!("Could not start the chat: {error:#}"));
                            return;
                        }
                    }
                }
            };
            let turn = match chat::send(&store, &id, &text) {
                Ok(turn) => turn,
                Err(error) => {
                    notice.set_text(&format!("{error:#}"));
                    rebuild_tabs();
                    return;
                }
            };
            // Tests run from the test harness, so they name the desktop binary that serves turns.
            let exe = std::env::var_os("ASSCODE_CHAT_WORKER").map(PathBuf::from).map_or_else(std::env::current_exe, Ok);
            let worker = exe.map_err(anyhow::Error::from).and_then(|exe| {
                Command::new(exe)
                    .arg("--chat-turn")
                    .arg(&store)
                    .arg(&id)
                    .arg(turn.to_string())
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    // Its own process group, so Stop ends the turn and everything it started, nothing else.
                    .process_group(0)
                    .spawn()
                    .map_err(anyhow::Error::from)
            });
            match worker {
                Ok(child) => {
                    state.borrow_mut().workers.insert(id.clone(), child);
                    buffer.set_text("");
                    notice.set_text("Sent.");
                }
                Err(error) => {
                    let _ = chat::note(&store, &id, &format!("Could not start the turn: {error:#}"));
                }
            }
            state.borrow_mut().shown = None;
            rebuild_tabs();
        })
    };
    let sending = Rc::clone(&do_send);
    send.connect_clicked(move |_| sending());
    let keys = gtk::EventControllerKey::new();
    let sending = Rc::clone(&do_send);
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        if modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK) && matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter) {
            sending();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    input.add_controller(keys);

    {
        let state = Rc::clone(&state);
        let store = store.clone();
        let active_chat = active_chat.clone();
        let notice = notice.clone();
        stop.connect_clicked(move |_| {
            let Some(id) = active_chat() else { return };
            let Some(mut child) = state.borrow_mut().workers.remove(&id) else {
                notice.set_text("That answer was started by another window; it will finish on its own.");
                return;
            };
            // The worker leads its own process group: end the turn and the CLI it started.
            let group = child.id() as i32;
            unsafe {
                libc::killpg(group, libc::SIGTERM);
            }
            let _ = child.wait();
            let _ = chat::note(&store, &id, "Stopped by you.");
            state.borrow_mut().shown = None;
        });
    }
    {
        let state = Rc::clone(&state);
        changes.connect_toggled(move |button| {
            let mut state = state.borrow_mut();
            state.showing_changes = button.is_active();
            state.shown = None;
        });
    }
    {
        let store = store.clone();
        let active_chat = active_chat.clone();
        let notice = notice.clone();
        let state = Rc::clone(&state);
        undo.connect_clicked(move |_| {
            let Some(id) = active_chat() else { return };
            let count = chat::undoable(&store, &id);
            let dialog = gtk::AlertDialog::builder()
                .modal(true)
                .message(format!("Undo {count} file change(s) made in this chat?"))
                .detail(
                    "Files are put back exactly as they were before the model changed them, and files it created are removed. \
                     If you edited any of them since, nothing is undone and you are told which file.",
                )
                .buttons(["Cancel", "Undo changes"])
                .cancel_button(0)
                .default_button(0)
                .build();
            let store = store.clone();
            let notice = notice.clone();
            let state = Rc::clone(&state);
            dialog.choose(Some(&parent), gio::Cancellable::NONE, move |choice| {
                if choice == Ok(1) {
                    notice.set_text(&match chat::undo(&store, &id) {
                        Ok(report) => format!("Undone: {} restored, {} removed.", report.restored.len(), report.removed.len()),
                        Err(error) => format!("Nothing was undone: {error:#}"),
                    });
                    state.borrow_mut().shown = None;
                }
            });
        });
    }

    {
        let store = store.clone();
        let active_chat = active_chat.clone();
        let notice = notice.clone();
        evidence.connect_clicked(move |_| {
            let Some(id) = active_chat() else { return };
            notice.set_text(&match asscode_core::evidence::chat_page(&store, &id).and_then(|page| crate::ui::open_in_browser(&page)) {
                Ok(text) => text,
                Err(error) => format!("{error:#}"),
            });
        });
    }

    {
        let store = store.clone();
        let active_chat = active_chat.clone();
        let notice = notice.clone();
        videos.connect_clicked(move |_| {
            let Some(id) = active_chat() else { return };
            notice.set_text(&match crate::ui::open_videos(&asscode_core::evidence::videos(&store, &id)) {
                Ok(text) => text,
                Err(error) => format!("{error:#}"),
            });
        });
    }

    // Keep the view current: stream the running answer, pick up finished ones, reap finished workers.
    {
        let state = Rc::clone(&state);
        let store = store.clone();
        let view = view.clone();
        let transcript = transcript.clone();
        let (send, stop, undo, changes, evidence, videos) =
            (send.clone(), stop.clone(), undo.clone(), changes.clone(), evidence.clone(), videos.clone());
        let rebuild_tabs = Rc::clone(&rebuild_tabs);
        let root_weak = root.downgrade();
        glib::timeout_add_local(Duration::from_millis(350), move || {
            let Some(root) = root_weak.upgrade() else { return glib::ControlFlow::Break };
            let mut finished = false;
            state.borrow_mut().workers.retain(|_, child| match child.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    finished = true;
                    false
                }
                Ok(None) => true,
            });
            if finished {
                state.borrow_mut().shown = None;
                rebuild_tabs();
            }
            if !root.is_mapped() {
                return glib::ControlFlow::Continue;
            }
            let active = state.borrow().active.clone();
            let chat = match &active {
                Some(Tab::Chat(id)) => chat::load(&store, id).ok(),
                _ => None,
            };
            let busy = chat.as_ref().is_some_and(|chat| chat::running(&store, &chat.id).is_some());
            let undoable = chat.as_ref().map_or(0, |chat| chat::undoable(&store, &chat.id));
            send.set_sensitive(active.is_some() && !busy);
            stop.set_visible(busy);
            undo.set_visible(undoable > 0 && !busy);
            evidence.set_visible(chat.is_some());
            // Counted only when the conversation changes (not on every refresh).
            if state.borrow().shown.is_none() {
                videos.set_visible(chat.as_ref().is_some_and(|chat| !asscode_core::evidence::videos(&store, &chat.id).is_empty()));
            }
            undo.set_label(&format!("Undo file changes ({undoable})"));
            changes.set_visible(undoable > 0 || changes.is_active());
            let showing_changes = state.borrow().showing_changes;
            let (text, names) = match (&chat, showing_changes) {
                (Some(chat), true) => {
                    let diffs = chat::diffs(&store, &chat.id);
                    (if diffs.is_empty() { "This chat has no file changes left.".to_owned() } else { diffs }, vec![])
                }
                (Some(chat), false) => render(&store, chat),
                (None, _) => (String::new(), vec![]),
            };
            if state.borrow().shown.as_ref() != Some(&text) {
                let buffer = view.buffer();
                buffer.set_text(&text);
                if showing_changes {
                    crate::ui::colour_diff(&buffer);
                } else {
                    for (start, end) in names {
                        let (from, to) = (buffer.iter_at_offset(start as i32), buffer.iter_at_offset(end as i32));
                        buffer.apply_tag_by_name("who", &from, &to);
                    }
                }
                state.borrow_mut().shown = Some(text);
                let adjustment = transcript.vadjustment();
                glib::idle_add_local_once(move || adjustment.set_value(adjustment.upper()));
            }
            glib::ControlFlow::Continue
        });
    }

    let open: Rc<dyn Fn(String)> = {
        let state = Rc::clone(&state);
        let rebuild_tabs = Rc::clone(&rebuild_tabs);
        Rc::new(move |id: String| {
            {
                let mut state = state.borrow_mut();
                let tab = Tab::Chat(id);
                if !state.tabs.contains(&tab) {
                    state.tabs.push(tab.clone());
                }
                state.active = Some(tab);
                state.shown = None;
            }
            rebuild_tabs();
        })
    };
    ChatPage { root, open, refresh_providers }
}
