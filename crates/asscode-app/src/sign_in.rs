//! Before a message or job goes to Claude or Codex: is it installed and signed in? If not, the owner is asked to set it
//! up right then, with a button that opens the sign-in in Settings. Nothing is sent and nothing they wrote is lost.
use asscode_providers::{Provider, Status};
use gtk::{gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

#[derive(Clone)]
pub struct Gate {
    window: gtk::ApplicationWindow,
    /// Shows the sign-ins in Settings.
    settings: Rc<dyn Fn()>,
    /// Providers found signed in while this window is open (asked once; each run checks again by itself).
    known: Rc<RefCell<HashSet<&'static str>>>,
    asking: Rc<Cell<bool>>,
}

impl Gate {
    pub fn new(window: gtk::ApplicationWindow, settings: Rc<dyn Fn()>) -> Self {
        Self { window, settings, known: Rc::default(), asking: Rc::default() }
    }

    /// Run `go` when the provider can be used, with its status when it was just looked up. False when a question or
    /// look-up is already under way.
    pub fn check(&self, provider: Provider, go: impl FnOnce(Option<Status>) + 'static) -> bool {
        if provider == Provider::Ollama || self.known.borrow().contains(provider.id()) {
            go(None);
            return true;
        }
        if self.asking.replace(true) {
            return false;
        }
        let gate = self.clone();
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(move || match asscode_providers::sign_in_needed(provider) {
                Some(reason) => Err(reason),
                None => Ok(asscode_providers::Config::load()
                    .map(|config| asscode_providers::detect_provider(&config, provider))
                    .ok()),
            })
            .await;
            match found {
                Ok(Ok(status)) => {
                    gate.asking.set(false);
                    gate.known.borrow_mut().insert(provider.id());
                    go(status);
                }
                Ok(Err(reason)) => gate.ask(provider, &reason),
                Err(_) => gate.asking.set(false),
            }
        });
        true
    }

    fn ask(&self, provider: Provider, reason: &str) {
        let dialog = gtk::Window::builder()
            .title("Sign in first")
            .transient_for(&self.window)
            .modal(true)
            .default_width(460)
            .build();
        dialog.set_widget_name("sign-in-dialog");
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        for set in [
            gtk::Box::set_margin_top,
            gtk::Box::set_margin_bottom,
            gtk::Box::set_margin_start,
            gtk::Box::set_margin_end,
        ] {
            set(&content, 18);
        }
        let name = if provider == Provider::Claude { "Claude" } else { "Codex (ChatGPT)" };
        let reason = format!("{}.", reason.trim_end_matches('.'));
        for (text, class) in [
            (format!("{name} is not ready yet"), "detail-title"),
            (reason, "muted"),
            ("Nothing was sent, and what you wrote is still there. Sign in, then send it again.".into(), "muted"),
        ] {
            let label = gtk::Label::new(Some(&text));
            label.set_xalign(0.0);
            label.set_wrap(true);
            // An install command can be copied.
            label.set_selectable(text.contains("paru") || text.contains("pacman"));
            label.add_css_class(class);
            content.append(&label);
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_halign(gtk::Align::End);
        let later = gtk::Button::with_label("Not now");
        let open = gtk::Button::with_label("Open sign-in settings");
        open.set_widget_name("sign-in-open");
        open.add_css_class("suggested-action");
        buttons.append(&later);
        buttons.append(&open);
        content.append(&buttons);
        dialog.set_child(Some(&content));
        let asking = Rc::clone(&self.asking);
        dialog.connect_close_request(move |_| {
            asking.set(false);
            glib::Propagation::Proceed
        });
        let window = dialog.clone();
        later.connect_clicked(move |_| window.close());
        let (window, settings) = (dialog.clone(), Rc::clone(&self.settings));
        open.connect_clicked(move |_| {
            window.close();
            settings();
        });
        gtk::prelude::GtkWindowExt::set_focus(&dialog, Some(&open));
        dialog.present();
    }
}
