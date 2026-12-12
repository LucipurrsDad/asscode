use super::*;
use asscode_core::queue::Queue;
use asscode_store::approvals::Approvals;
use serde_json::json;
use std::{fs, time::Instant};

fn widget<T: IsA<gtk::Widget> + glib::object::Cast>(root: &gtk::Widget, name: &str) -> T {
    fn find(root: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if root.widget_name() == name {
            return Some(root.clone());
        }
        let mut child = root.first_child();
        while let Some(current) = child {
            if let Some(found) = find(&current, name) {
                return Some(found);
            }
            child = current.next_sibling();
        }
        None
    }
    find(root, name)
        .unwrap_or_else(|| panic!("missing GTK widget {name}"))
        .downcast()
        .unwrap_or_else(|_| panic!("wrong type for GTK widget {name}"))
}

#[track_caller]
fn wait_for(condition: impl Fn() -> bool) {
    let context = glib::MainContext::default();
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        while context.pending() {
            context.iteration(false);
        }
        if condition() {
            return;
        }
        thread::sleep(Duration::from_millis(12));
    }
    panic!("GTK action did not produce the expected state");
}

#[test]
#[ignore = "requires a GTK display; run locally on Wayland or under Xvfb"]
fn desktop_commits_real_operator_actions() {
    gtk::init().unwrap();
    let sandbox = tempfile::tempdir_in("/tmp/opencode").unwrap();
    let store = sandbox.path().join("store");
    let export = sandbox.path().join("export.json");
    fs::write(
        &export,
        serde_json::to_vec(&json!({
            "info": {"id": "ses_desktop_test", "title":"Saved conversation"},
            "messages": [{"id":"msg_desktop_test", "type":"user", "text":"Restored test message."}]
        }))
        .unwrap(),
    )
    .unwrap();
    // Nothing in this test may reach a real provider: queued jobs stay queued.
    unsafe { std::env::set_var("ASSCODE_DESKTOP_NO_AUTOSTART", "1") };
    let root = sandbox.path().join("briefs");
    fs::create_dir_all(root.join(".handoffs")).unwrap();
    fs::create_dir_all(root.join("normal")).unwrap();
    fs::write(root.join("normal/Brief.md"), "# GTK brief\nbrief body").unwrap();
    fs::write(root.join(".handoffs/ledger.json"),
        r#"{"version":1,"entries":[{"file":"normal/Brief.md","title":"GTK brief","status":"open","archived":null}]}"#).unwrap();
    fs::create_dir_all(&store).unwrap();
    std::os::unix::fs::PermissionsExt::set_mode(&mut fs::metadata(&store).unwrap().permissions(), 0o700);
    fs::set_permissions(&store, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    fs::write(store.join("desktop-settings.json"), serde_json::to_vec(&json!({"handoff_roots":[root]})).unwrap()).unwrap();
    let approval = Approvals::open(&store, true)
        .unwrap()
        .add(
            "fixture-policy",
            "inspect logs",
            r#"{"program":"/usr/bin/cat","args":["receipt"]}"#,
        )
        .unwrap();
    let app = gtk::Application::new(
        Some("org.asscode.Desktop.Test"),
        gtk::gio::ApplicationFlags::NON_UNIQUE,
    );
    app.register(gtk::gio::Cancellable::NONE).unwrap();
    open(&app, store.clone(), None).unwrap();
    let window = app.active_window().unwrap();
    let root = window.clone().upcast::<gtk::Widget>();
    let notice = widget::<gtk::Label>(&root, "notice");
    let detail = widget::<gtk::TextView>(&root, "record-detail");
    let records = widget::<gtk::ListBox>(&root, "records");

    wait_for(|| widget::<gtk::Label>(&root, "provider-summary").text().starts_with("Providers:")
        || widget::<gtk::Label>(&root, "provider-summary").text().starts_with("No model provider"));
    widget::<gtk::Button>(&root, "new-job").emit_clicked();
    let provider = widget::<gtk::DropDown>(&root, "provider");
    assert_eq!(provider.model().unwrap().n_items(), 4, "placeholder plus three providers");
    assert_eq!(provider.selected(), 0, "no provider is picked for the user");
    if let Some(path) = std::env::var_os("ASSCODE_DESKTOP_PROOF_PROVIDERS") {
        provider.emit_by_name::<()>("activate", &[]);
        let popover: std::cell::RefCell<Option<gtk::Popover>> = Default::default();
        wait_for(|| {
            let mut child = provider.first_child();
            while let Some(widget) = child {
                if let Ok(found) = widget.clone().downcast::<gtk::Popover>() {
                    *popover.borrow_mut() = Some(found);
                }
                child = widget.next_sibling();
            }
            popover.borrow().as_ref().is_some_and(|popover| popover.is_visible() && popover.width() > 0)
        });
        let popover = popover.take().unwrap();
        let path = PathBuf::from(path);
        wait_for(|| capture_view(&popover, &popover, &path).is_ok());
        let composer = path.with_file_name("composer.png");
        let child = window.child().unwrap().downcast::<gtk::Box>().unwrap();
        let app_window = window.clone().downcast::<gtk::ApplicationWindow>().unwrap();
        wait_for(|| capture_view(&app_window, &child, &composer).is_ok());
        popover.popdown();
    }
    let submit = widget::<gtk::Button>(&root, "submit-job");
    assert_eq!(submit.label().unwrap(), "Choose a provider first");
    submit.emit_clicked();
    wait_for(|| notice.text().contains("Choose a provider"));
    // ...and that click opened the provider list.
    let open_list = || {
        let mut child = provider.first_child();
        while let Some(widget) = child {
            if widget.is::<gtk::Popover>() && widget.is_visible() {
                return true;
            }
            child = widget.next_sibling();
        }
        false
    };
    wait_for(open_list);
    let list = {
        let mut child = provider.first_child();
        let mut found = None;
        while let Some(widget) = child {
            if let Ok(popover) = widget.clone().downcast::<gtk::Popover>() {
                found = Some(popover);
            }
            child = widget.next_sibling();
        }
        found.unwrap()
    };
    list.popdown();
    // Pick the first usable provider; the button then names it.
    let usable = (1..4).find(|&index| {
        provider.set_selected(index);
        submit.label().is_some_and(|label| label.starts_with("Queue with"))
    });
    assert!(usable.is_some(), "no provider is usable on this machine");
    widget::<gtk::Entry>(&root, "job-title").set_text("GTK queue fixture");
    widget::<gtk::TextView>(&root, "job-input")
        .buffer()
        .set_text("Answer with a small synthetic string.");
    widget::<gtk::Button>(&root, "submit-job").emit_clicked();
    wait_for(|| notice.text().contains("Task queued"));
    let tasks = Queue::open(&store, false).unwrap().list(false).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "GTK queue fixture");
    assert_eq!(tasks[0].state, "queued");
    if let Some(path) = std::env::var_os("ASSCODE_DESKTOP_PROOF") {
        let window = window.clone().downcast::<gtk::ApplicationWindow>().unwrap();
        let child = window.child().unwrap().downcast::<gtk::Box>().unwrap();
        let path = PathBuf::from(path).with_file_name("queue.png");
        wait_for(|| capture_view(&window, &child, &path).is_ok());
    }

    widget::<gtk::ToggleButton>(&root, "nav-2").set_active(true);
    wait_for(|| {
        records
            .row_at_index(0)
            .is_some_and(|row| row.widget_name() == approval.to_string())
    });
    records.select_row(records.row_at_index(0).as_ref());
    wait_for(|| edit_text(&detail).contains("/usr/bin/cat"));
    widget::<gtk::Entry>(&root, "reason").set_text("Tested exact sandbox command");
    widget::<gtk::Button>(&root, "allow-command").emit_clicked();
    wait_for(|| notice.text().contains("One-use approval recorded"));
    assert_eq!(
        Approvals::open(&store, false).unwrap().list().unwrap()[0].state,
        "allowed"
    );

    // Handoffs: the remembered folder is listed; open normal/, pick the brief, then its saved checkpoint.
    widget::<gtk::ToggleButton>(&root, "nav-1").set_active(true);
    let row_named = |name: &str| (0..20).filter_map(|i| records.row_at_index(i)).find(|row| row.widget_name().ends_with(name));
    wait_for(|| row_named("/normal").is_some());
    // Selecting or focusing a folder row (as GTK does by itself after a refill) must not navigate.
    records.select_row(records.row_at_index(0).as_ref());
    records.row_at_index(0).unwrap().grab_focus();
    let settle = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < settle {
        glib::MainContext::default().iteration(false);
    }
    assert!(row_named("/normal").is_some(), "a selected folder row navigated by itself");
    // A click activates the row and opens the folder; the new list must then stay put.
    row_named("/normal").unwrap().emit_activate();
    wait_for(|| row_named("/Brief.md").is_some());
    let settle = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < settle {
        glib::MainContext::default().iteration(false);
    }
    assert!(row_named("/Brief.md").is_some(), "the list walked away from the opened folder");
    records.select_row(row_named("/Brief.md").as_ref());
    wait_for(|| edit_text(&detail).contains("brief body"));
    let key = asscode_store::handoffs::Handoffs::open(&store, false).unwrap().list().unwrap();
    let key = serde_json::to_value(&key).unwrap()[0]["key"].as_str().unwrap().to_owned();
    asscode_store::sessions::Store::open(&store, true).unwrap()
        .capture(&key, asscode_store::sessions::read_export(fs::File::open(&export).unwrap()).unwrap()).unwrap();
    widget::<gtk::Button>(&root, "refresh").emit_clicked();
    let checkpoint = widget::<gtk::DropDown>(&root, "checkpoint");
    wait_for(|| checkpoint.model().unwrap().n_items() == 1);
    widget::<gtk::Button>(&root, "open-checkpoint").emit_clicked();
    wait_for(|| edit_text(&detail).contains("Restored test message."));

    // Queue the brief from the Handoffs page: the composer is filled from it and the task is linked.
    records.select_row(row_named("/Brief.md").as_ref());
    wait_for(|| widget::<gtk::Button>(&root, "queue-brief").is_visible());
    widget::<gtk::Button>(&root, "queue-brief").emit_clicked();
    assert_eq!(widget::<gtk::Entry>(&root, "job-title").text(), "Brief");
    assert!(edit_text(&widget::<gtk::TextView>(&root, "job-input")).contains("write a concrete plan"));
    assert!(widget::<gtk::Label>(&root, "linked-brief").text().contains("Brief.md"));
    widget::<gtk::Button>(&root, "submit-job").emit_clicked();
    wait_for(|| notice.text().contains("Task queued"));
    let linked = Queue::open(&store, false).unwrap().list(false).unwrap();
    assert!(linked.iter().any(|task| task.title == "Brief" && task.handoff_key.as_deref() == Some(key.as_str())));
    // It switched to the Work queue, which lists active tasks only.
    wait_for(|| widget::<gtk::ToggleButton>(&root, "nav-0").is_active() && records.row_at_index(1).is_some());

    widget::<gtk::ToggleButton>(&root, "nav-4").set_active(true);
    let material = widget::<gtk::DropDown>(&root, "material-picker");
    material.set_selected(4);
    assert_eq!(Appearance::load(&store).unwrap().material, 4);
    if let Some(path) = std::env::var_os("ASSCODE_DESKTOP_PROOF") {
        wait_for(|| {
            widget::<gtk::Label>(&root, "compositor-state")
                .text()
                .contains("Compositor backdrop enabled")
        });
        let child = window.child().unwrap().downcast::<gtk::Box>().unwrap();
        let window = window.clone().downcast::<gtk::ApplicationWindow>().unwrap();
        let path = PathBuf::from(path);
        wait_for(|| capture_view(&window, &child, &path).is_ok());
    }
    // Settings: all off at first; a switch saves at once; a tool's question shows a dialog, and dismissing it
    // answers "no" without changing anything.
    material.set_selected(0);
    widget::<gtk::ToggleButton>(&root, "nav-7").set_active(true);
    let network = widget::<gtk::CheckButton>(&root, "setting-network");
    let external = widget::<gtk::CheckButton>(&root, "setting-external_mcp");
    assert!(!network.is_active() && !external.is_active());
    assert_eq!(asscode_store::settings::load(&store), asscode_store::settings::Settings::default());
    network.set_active(true);
    assert!(asscode_store::settings::load(&store).network);
    let heading_line = || widget::<gtk::Label>(&root, "page-summary").text().contains("All off by default");
    wait_for(heading_line);
    if let Some(path) = std::env::var_os("ASSCODE_DESKTOP_PROOF_SETTINGS") {
        let child = window.child().unwrap().downcast::<gtk::Box>().unwrap();
        let app_window = window.clone().downcast::<gtk::ApplicationWindow>().unwrap();
        let path = PathBuf::from(path);
        wait_for(|| capture_view(&app_window, &child, &path).is_ok());
    }
    network.set_active(false);
    assert!(!asscode_store::settings::load(&store).network);
    let before = gtk::Window::list_toplevels().len();
    asscode_store::settings::request(&store, "network", "cargo fetch").unwrap();
    wait_for(|| gtk::Window::list_toplevels().len() > before);
    let dialog = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
        .find(|candidate| candidate != &window.clone().downcast::<gtk::Window>().unwrap() && candidate.is_visible())
        .expect("the question dialog");
    if let Some(path) = std::env::var_os("ASSCODE_DESKTOP_PROOF_QUESTION") {
        let dialog_child = dialog.child().unwrap();
        let path = PathBuf::from(path);
        wait_for(|| dialog_child.width() > 0 && capture_view(&dialog, &dialog_child, &path).is_ok());
    }
    dialog.close();
    wait_for(|| asscode_store::settings::pending(&store).is_empty());
    assert!(!asscode_store::settings::load(&store).network);
    window.close();
    assert!(!asscode_core::supervisor::online(&store).unwrap());
}
