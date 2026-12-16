//! One non-interactive material layer below the entire GTK workspace.
mod renderer;

use crate::theme::{Appearance, MATERIALS};
use gtk::{gdk, glib, prelude::*};
use renderer::{Renderer, View};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::{self, TryRecvError},
    time::{Duration, Instant},
};

struct Request {
    view: View,
    seconds: f32,
    delta: f32,
}

fn render(requests: mpsc::Receiver<Option<Request>>, reply: mpsc::SyncSender<anyhow::Result<Vec<u8>>>) {
    let mut renderer = match Renderer::new() {
        Ok(renderer) => renderer,
        Err(error) => {
            let _ = reply.send(Err(error));
            return;
        }
    };
    while let Ok(Some(request)) = requests.recv() {
        let result = renderer.draw(request.view, request.seconds, request.delta);
        let failed = result.is_err();
        if reply.send(result).is_err() || failed {
            break;
        }
    }
}

pub fn workspace(
    window: &gtk::ApplicationWindow,
    content: &gtk::Box,
    appearance: Rc<RefCell<Appearance>>,
    status: &gtk::Label,
    composited: bool,
) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let layers = gtk::Overlay::builder().hexpand(true).vexpand(true).build();
    layers.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
    root.append(&layers);
    // Only the workspace participates in measurement. A full-resolution
    // texture must never raise the minimum window size or receive input.
    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Fill).can_target(false).build();
    picture.set_widget_name("mineral-layer");
    layers.add_overlay(&picture);
    layers.add_overlay(content);
    layers.set_measure_overlay(content, true);
    let (send, requests) = mpsc::sync_channel(1);
    let (reply, frames) = mpsc::sync_channel(1);
    let failure = |label: &gtk::Label, message: &str| {
        eprintln!("Mineral Glass: {message}");
        label.set_text(&format!("Shader unavailable · Using the color palette. {message}"));
    };
    let worker = std::thread::Builder::new().name("mineral-vulkan".into()).spawn(move || render(requests, reply));
    let worker = match worker {
        Ok(worker) => RefCell::new(Some(worker)),
        Err(error) => {
            failure(status, &error.to_string());
            return root;
        }
    };
    // End this window's worker even when the main loop exits before the
    // next timeout. Finish the last job before the driver is torn down.
    let stop = send.clone();
    window.connect_close_request(move |_| {
        if let Some(worker) = worker.take() {
            let _ = stop.send(None);
            let _ = worker.join();
        }
        glib::Propagation::Proceed
    });

    let status = status.downgrade();
    let picture = picture.downgrade();
    let mut pending = None;
    let mut visible = None;
    let mut last = Instant::now();
    let mut last_frame = None;
    let mut seconds = 0.0;
    let mut last_status = None;
    // At most one request outstanding. Don't drive GTK's frame clock when
    // motion is off; no drawing, simulation or GPU work while hidden.
    glib::timeout_add_local(Duration::from_millis(16), move || {
        let (Some(picture), Some(status)) = (picture.upgrade(), status.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        if !picture.is_mapped()
            || picture.width() < 1
            || picture.height() < 1
            || picture
                .native()
                .and_then(|n| n.surface())
                .and_downcast::<gdk::Toplevel>()
                .is_some_and(|t| t.state().contains(gdk::ToplevelState::MINIMIZED))
        {
            last = Instant::now();
            return glib::ControlFlow::Continue;
        }
        let state = appearance.borrow();
        let material = &MATERIALS[state.material];
        let view = View::new(material.model, picture.width() as u32, picture.height() as u32, picture.scale_factor());
        let motion = state.motion;
        // Window tint is still applied by GTK underneath this layer. Keep
        // the shader legible even with the old minimum-tint preference.
        let opacity = if composited && state.glass { 0.6 + 0.4 * state.opacity / 100. } else { 1. };
        drop(state);

        match frames.try_recv() {
            Ok(Ok(bytes)) => {
                let ready = pending.take();
                if ready == Some(view) {
                    let texture = gdk::MemoryTexture::new(
                        view.width as i32,
                        view.height as i32,
                        gdk::MemoryFormat::R8g8b8a8Premultiplied,
                        &glib::Bytes::from_owned(bytes),
                        view.width as usize * 4,
                    );
                    picture.set_paintable(Some(&texture));
                    visible = ready;
                }
            }
            Ok(Err(error)) => {
                picture.set_paintable(gdk::Paintable::NONE);
                failure(&status, &error.to_string());
                return glib::ControlFlow::Break;
            }
            Err(TryRecvError::Disconnected) => {
                picture.set_paintable(gdk::Paintable::NONE);
                failure(&status, "The renderer stopped.");
                return glib::ControlFlow::Break;
            }
            Err(TryRecvError::Empty) => {}
        }
        if last_status != Some((visible, motion, opacity)) {
            picture.set_opacity(opacity);
            if visible == Some(view) {
                let mode = if motion { "Live" } else { "Paused" };
                status.set_text(&format!("{} · Vulkan · {mode}", material.name));
                last_status = Some((visible, motion, opacity));
            }
        }
        // Wayland can stop granting frames to a covered window without
        // reporting MINIMIZED. Don't keep rendering into an unseen texture.
        let frame = picture.frame_clock().map(|clock| clock.frame_counter());
        let elapsed = last.elapsed();
        let animate = motion && frame != last_frame && elapsed >= Duration::from_millis(32);
        if pending.is_none() && (visible != Some(view) || animate) {
            let delta = if motion { elapsed.as_secs_f32().min(0.1) } else { 0. };
            seconds = (seconds + delta) % 4096.;
            last = Instant::now();
            if send.try_send(Some(Request { view, seconds, delta })).is_ok() {
                pending = Some(view);
                last_frame = frame;
            }
        } else if !motion {
            last = Instant::now();
        }
        glib::ControlFlow::Continue
    });
    root
}
