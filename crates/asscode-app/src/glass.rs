//! Detect compositor support; GTK 4.24+ owns the actual Wayland surface effect.

use gdk4_wayland::{WaylandDisplay, prelude::*};
use gtk::gdk;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry,
};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::{
    self as manager, ExtBackgroundEffectManagerV1,
};

#[derive(Default)]
struct Capabilities {
    blur: bool,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Capabilities {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Capabilities {
    fn event(
        state: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::Capabilities { flags } = event {
            state.blur = flags
                .into_result()
                .is_ok_and(|flags| flags.contains(manager::Capability::Blur));
        }
    }
}

pub fn supported(display: &gdk::Display) -> bool {
    // Never create a second effect for the surface. GDK does it internally
    // when the CSS backdrop-filter property is present.
    gtk::check_version(4, 24, 0).is_none() && compositor_support(display).unwrap_or(false)
}

fn compositor_support(display: &gdk::Display) -> Option<bool> {
    let display = display.clone().downcast::<WaylandDisplay>().ok()?;
    let connection = Connection::from_backend(display.wl_display()?.backend().upgrade()?);
    let (globals, mut queue) = registry_queue_init::<Capabilities>(&connection).ok()?;
    let manager: ExtBackgroundEffectManagerV1 = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
    let mut capabilities = Capabilities::default();
    let result = queue.roundtrip(&mut capabilities).ok();
    manager.destroy();
    let _ = connection.flush();
    result.map(|_| capabilities.blur)
}
