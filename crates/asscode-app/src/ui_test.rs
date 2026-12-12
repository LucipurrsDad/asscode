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

    widget::<gtk::Button>(&root, "new-job").emit_clicked();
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

    widget::<gtk::ToggleButton>(&root, "nav-1").set_active(true);
    wait_for(|| edit_text(&detail).contains("Import a handoff"));
    widget::<gtk::Entry>(&root, "file-path").set_text(export.to_str().unwrap());
    widget::<gtk::Entry>(&root, "handoff-key").set_text("gtk/test");
    widget::<gtk::Button>(&root, "capture-session").emit_clicked();
    wait_for(|| edit_text(&detail).contains("Restored test message."));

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
    window.close();
    assert!(!asscode_core::supervisor::online(&store).unwrap());
}
