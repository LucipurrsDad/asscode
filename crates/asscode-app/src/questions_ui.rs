//! "A model needs your decision": shows each question a model asked with `ask_owner` (one at a time), with its
//! options, room for the owner's own answer, and Skip. The model's tool call is waiting for the answer.
use asscode_store::questions::{self, Answer, Question};
use gtk::{glib, prelude::*};
use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_max_width_chars(70);
    if !class.is_empty() {
        label.add_css_class(class);
    }
    label
}

/// Which job or chat asked, from the run folder the question came from.
fn origin_name(store: &Path, origin: &Path) -> String {
    let parts: Vec<String> = origin.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    if let Some(index) = parts.iter().position(|part| part == "chats")
        && let Some(id) = parts.get(index + 1)
        && let Ok(chat) = asscode_core::chat::load(store, id)
    {
        return format!("Chat “{}”", chat.title);
    }
    if let Ok(key) = std::fs::read_to_string(origin.join("task"))
        && let Ok(tasks) = asscode_core::queue::Queue::open(store, false).and_then(|queue| queue.list(true))
        && let Some(task) = tasks.iter().find(|task| task.key == key)
    {
        return format!("Job “{}”", task.title);
    }
    "A model".into()
}

fn show(
    store: &Path,
    parent: &gtk::ApplicationWindow,
    question: &Question,
    open: Rc<RefCell<Option<(String, gtk::Window)>>>,
    pause: Rc<std::cell::Cell<u32>>,
) {
    let window = gtk::Window::builder()
        .title("A model needs your decision")
        .transient_for(parent)
        .modal(false)
        .default_width(560)
        .build();
    window.set_widget_name("question-window");
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    for side in [
        gtk::Widget::set_margin_top,
        gtk::Widget::set_margin_bottom,
        gtk::Widget::set_margin_start,
        gtk::Widget::set_margin_end,
    ] {
        side(body.upcast_ref(), 16);
    }
    // Paint a solid base even when the desktop theme makes transient windows translucent.
    let panel = gtk::Overlay::new();
    let background = gtk::DrawingArea::new();
    background.set_draw_func(|area, cr, _, _| {
        let fg = area.color();
        let light_text = fg.red() * 0.21 + fg.green() * 0.72 + fg.blue() * 0.07 > 0.55;
        let shade = if light_text { 0.14 } else { 0.98 };
        cr.set_source_rgb(shade, shade, shade);
        let _ = cr.paint();
    });
    panel.set_child(Some(&background));
    panel.add_overlay(&body);
    panel.set_measure_overlay(&body, true);
    window.set_child(Some(&panel));
    body.append(&label(&format!("{} asks:", origin_name(store, &question.origin)), ""));
    let asked = label(&question.question, "heading");
    asked.set_selectable(true);
    body.append(&asked);
    let mut buttons: Vec<(gtk::CheckButton, String)> = Vec::new();
    for option in &question.options {
        let button = gtk::CheckButton::with_label(&option.label);
        button.set_widget_name("question-option");
        if !question.multiple
            && let Some((first, _)) = buttons.first()
        {
            button.set_group(Some(first));
        }
        body.append(&button);
        if !option.description.is_empty() {
            let detail = label(&option.description, "");
            detail.set_margin_start(28);
            body.append(&detail);
        }
        buttons.push((button, option.label.clone()));
    }
    let own = gtk::Entry::builder()
        .placeholder_text("Or type your own answer (optional, also added to a chosen option)")
        .build();
    own.set_widget_name("question-text");
    body.append(&own);
    gtk::prelude::GtkWindowExt::set_focus(&window, Some(&own));
    let note =
        label(if question.multiple { "You can pick several." } else { "Pick one, or type your own answer." }, "");
    body.append(&note);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.set_halign(gtk::Align::End);
    let skip = gtk::Button::with_label("Skip");
    skip.set_widget_name("question-skip");
    skip.set_tooltip_text(Some("The model decides itself and says what it assumed"));
    let send = gtk::Button::with_label("Answer");
    send.set_widget_name("question-answer");
    send.add_css_class("suggested-action");
    row.append(&skip);
    row.append(&send);
    body.append(&row);
    let finish = {
        let store = store.to_path_buf();
        let id = question.id.clone();
        let window = window.clone();
        let open = Rc::clone(&open);
        let note = note.clone();
        move |answer: Answer| match questions::answer(&store, &id, &answer) {
            Ok(()) => {
                open.borrow_mut().take();
                window.close();
            }
            Err(error) => note.set_text(&format!("{error:#}")),
        }
    };
    {
        let finish = finish.clone();
        skip.connect_clicked(move |_| finish(Answer { skipped: true, ..Default::default() }));
    }
    {
        let own = own.clone();
        send.connect_clicked(move |_| {
            let chosen =
                buttons.iter().filter(|(button, _)| button.is_active()).map(|(_, label)| label.clone()).collect();
            finish(Answer { chosen, text: own.text().to_string(), skipped: false });
        });
    }
    {
        // Closing the window without answering leaves the question waiting; it comes back.
        let open = Rc::clone(&open);
        window.connect_close_request(move |_| {
            if open.borrow_mut().take().is_some() {
                pause.set(8);
            }
            glib::Propagation::Proceed
        });
    }
    *open.borrow_mut() = Some((question.id.clone(), window.clone()));
    window.present();
}

/// Watch for questions while the window lives.
pub fn watch(store: std::path::PathBuf, parent: gtk::ApplicationWindow) {
    let open: Rc<RefCell<Option<(String, gtk::Window)>>> = Rc::default();
    let weak = parent.downgrade();
    let pause = Rc::new(std::cell::Cell::new(0u32));
    glib::timeout_add_local(Duration::from_millis(600), move || {
        let Some(parent) = weak.upgrade() else { return glib::ControlFlow::Break };
        let waiting = questions::pending(&store);
        let showing = open.borrow().as_ref().map(|(id, window)| (id.clone(), window.clone()));
        match showing {
            // The model gave up waiting: close its window.
            Some((id, window)) if !waiting.iter().any(|question| question.id == id) => {
                open.borrow_mut().take();
                window.close();
            }
            Some(_) => {}
            None => {
                // A question closed without an answer comes back after a short pause.
                if pause.get() > 0 {
                    pause.set(pause.get() - 1);
                } else if let Some(question) = waiting.first() {
                    show(&store, &parent, question, Rc::clone(&open), Rc::clone(&pause));
                }
            }
        }
        glib::ControlFlow::Continue
    });
}
