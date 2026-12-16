//! The worker owns both the Vulkan device and the optional animation host.
//! Only completed, tightly packed RGBA pixels go back to GTK.
use anyhow::{Result, anyhow, ensure};
use rquickjs_core::{CatchResultExt, Context, Function, Runtime, TypedArray};
use std::{
    ffi::{CStr, c_char, c_void},
    ptr::NonNull,
};

#[repr(C)]
struct Code {
    bytes: *const u8,
    length: usize,
}

impl Code {
    fn from(bytes: &'static [u8]) -> Self {
        Self { bytes: bytes.as_ptr(), length: bytes.len() }
    }
}

unsafe extern "C" {
    fn mineral_create(vert: Code, art: Code, pane: Code, error: *mut c_char) -> *mut c_void;
    fn mineral_draw(
        renderer: *mut c_void,
        model: u32,
        width: u32,
        height: u32,
        frame: *const f32,
        game: *const u8,
        out: *mut u8,
        error: *mut c_char,
    ) -> bool;
    fn mineral_destroy(renderer: *mut c_void);
}

fn failure(error: &[c_char; 256]) -> anyhow::Error {
    // SAFETY: zero-initialized buffer; the C++ exception handler uses snprintf with this capacity.
    anyhow!("{}", unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy())
}

const SLIME: u32 = 13;
const RETRO: u32 = 15;

// Like Mineral Glass's shared/retroarcade.h, execute only the compiled-in
// simulations, with no host functions, module loader, file or network APIs.
fn animation() -> Result<Context> {
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(16 * 1024 * 1024);
    let context = Context::full(&runtime)?;
    let script = concat!(
        include_str!("../../assets/mineral/upstream/slime-eyes.js"),
        "\n",
        include_str!("../../assets/mineral/upstream/retro-games.js"),
        r#"
        function eyes(seconds) {
            const [l,r] = slimeEyePose(seconds * 1.4, .7);
            return [...l.position, ...l.gaze, ...r.position, ...r.gaze, l.open, l.stretch, r.open, r.stretch];
        }
        const arcade = createArcade(2026);
        const settings = {genre: RETRO_ROTATE, speed: 1, density: .6};
        // Advance past the startup wipe, including when motion starts paused.
        for (let i = 0; i < 3; ++i) arcade.step(.5, settings);
        function game(delta) {
            arcade.step(delta, settings);
            return arcade.frame;
        }
        "#,
    );
    context.with(|ctx| {
        ctx.eval::<(), _>(script.replace("\nexport ", "\n")).catch(&ctx).map_err(|e| anyhow!("animation: {e}"))
    })?;
    Ok(context)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct View {
    pub model: u32,
    pub width: u32,
    pub height: u32,
    logical: [u32; 2],
}

impl View {
    pub fn new(model: u32, width: u32, height: u32, scale: i32) -> Self {
        let scale = (scale as f64).min(1920. / width as f64).min(1200. / height as f64);
        let pixels = |n| ((n as f64 * scale).round() as u32).max(1);
        Self { model, width: pixels(width), height: pixels(height), logical: [width, height] }
    }
}

pub(super) struct Renderer {
    device: NonNull<c_void>,
    animations: Option<Context>,
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: this worker is the only owner; draw returns after its queue is idle.
        unsafe { mineral_destroy(self.device.as_ptr()) }
    }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        let mut error = [0; 256];
        // SAFETY: these are the embedded SPIR-V byte slices with exact lengths.
        let ptr = unsafe {
            mineral_create(
                Code::from(include_bytes!(concat!(env!("OUT_DIR"), "/pane.vert.spv"))),
                Code::from(include_bytes!(concat!(env!("OUT_DIR"), "/showcase.frag.spv"))),
                Code::from(include_bytes!(concat!(env!("OUT_DIR"), "/pane.frag.spv"))),
                error.as_mut_ptr(),
            )
        };
        Ok(Self { device: NonNull::new(ptr).ok_or_else(|| failure(&error))?, animations: None })
    }

    pub fn draw(&mut self, view: View, seconds: f32, delta: f32) -> Result<Vec<u8>> {
        let [w, h] = view.logical;
        ensure!(w != 0 && h != 0 && view.width <= 1920 && view.height <= 1200, "invalid material size");
        let mut frame = [0f32; 16];
        frame[..4].copy_from_slice(&[w as f32, h as f32, seconds, view.width as f32 / w as f32]);
        let mut arcade = None;
        if matches!(view.model, SLIME | RETRO) {
            if self.animations.is_none() {
                self.animations = Some(animation()?);
            }
            self.animations.as_ref().unwrap().with(|ctx| -> Result<()> {
                if view.model == SLIME {
                    let eyes: Function = ctx.globals().get("eyes")?;
                    let pose: Vec<f32> = eyes.call((seconds,)).catch(&ctx).map_err(|e| anyhow!("SlimeGL: {e}"))?;
                    ensure!(pose.len() == 12, "invalid eye pose");
                    frame[4..].copy_from_slice(&pose);
                } else {
                    let game: Function = ctx.globals().get("game")?;
                    let data: TypedArray<u8> = game.call((delta,)).catch(&ctx).map_err(|e| anyhow!("RetroGL: {e}"))?;
                    // SAFETY: no JavaScript runs while we copy the worker-local typed array.
                    let bytes = unsafe { data.as_bytes() }.ok_or_else(|| anyhow!("detached arcade frame"))?;
                    ensure!(bytes.len() == 160 * 90 * 4, "invalid arcade frame size");
                    arcade = Some(bytes.to_vec());
                }
                Ok(())
            })?;
        }
        let mut error = [0; 256];
        let mut pixels = vec![0; view.width as usize * view.height as usize * 4];
        // SAFETY: draw borrows 16 floats, an optional checked 160×90 RGBA frame,
        // width×height×4 writable bytes and a 256-byte error buffer for this call only.
        let ok = unsafe {
            mineral_draw(
                self.device.as_ptr(),
                view.model,
                view.width,
                view.height,
                frame.as_ptr(),
                arcade.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
                pixels.as_mut_ptr(),
                error.as_mut_ptr(),
            )
        };
        if !ok {
            return Err(failure(&error));
        }
        Ok(pixels)
    }
}
