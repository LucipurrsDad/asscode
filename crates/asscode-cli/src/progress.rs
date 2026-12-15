//! Terminal rows for `asscode qualify`: one row per stage with a pacman-style bar that fills while it runs, then
//! one result row per tool and CLI. Only used when stdout is a terminal; otherwise qualify prints JSON.
use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

const WIDTH: usize = 30;
const LABEL: usize = 26;

/// Redrawn rows, bouncing bars and colour: only on a terminal. Elsewhere (a package manager's log) each row is
/// printed once, finished.
static LIVE: AtomicBool = AtomicBool::new(false);

pub fn set_live(live: bool) {
    LIVE.store(live, Ordering::Relaxed);
}

fn live() -> bool {
    LIVE.load(Ordering::Relaxed)
}

pub fn colour() -> bool {
    live() && std::env::var_os("NO_COLOR").is_none()
}

fn paint(code: &str, text: &str) -> String {
    if colour() { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_string() }
}

pub fn good(text: &str) -> String {
    paint("32", text)
}

pub fn bad(text: &str) -> String {
    paint("31", text)
}

pub fn dim(text: &str) -> String {
    paint("2", text)
}

pub fn bold(text: &str) -> String {
    paint("1", text)
}

fn fit(label: &str) -> String {
    let mut text: String = label.chars().take(LABEL).collect();
    while text.chars().count() < LABEL {
        text.push(' ');
    }
    text
}

fn bar(fraction: f64) -> String {
    let filled = ((fraction.clamp(0.0, 1.0) * WIDTH as f64).round() as usize).min(WIDTH);
    format!("[{}{}]", "#".repeat(filled), "-".repeat(WIDTH - filled))
}

/// Redraw the current row: label, bar, percentage and a short status.
pub fn draw(label: &str, fraction: f64, status: &str) {
    if !live() {
        return;
    }
    let mut out = io::stdout().lock();
    let _ =
        write!(out, "\r\x1b[2K :: {} {} {:>3}%  {}", fit(label), bar(fraction), (fraction * 100.0) as u32, dim(status));
    let _ = out.flush();
}

/// End the current row with its final state.
pub fn finish(label: &str, passed: bool, status: &str) {
    let mark = if passed { good("✓") } else { bad("✗") };
    let full = if passed { good(&bar(1.0)) } else { bad(&bar(1.0)) };
    let clear = if live() { "\r\x1b[2K" } else { "" };
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{clear} {mark}  {} {full}  {status}", fit(label));
    let _ = out.flush();
}

/// End the current row for an optional step that did not apply (a CLI that is not installed or signed in).
pub fn skip(label: &str, status: &str) {
    let clear = if live() { "\r\x1b[2K" } else { "" };
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{clear} {}  {} {}  {}", dim("–"), fit(label), dim(&bar(0.0)), dim(status));
    let _ = out.flush();
}

/// A row for a step of unknown length: a block bounces inside the bar until `stop`.
pub struct Busy {
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Busy {
    pub fn start(label: &str, status: &str) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        if !live() {
            return Busy { stop, handle: None };
        }
        let (flag, label, status) = (Arc::clone(&stop), label.to_string(), status.to_string());
        let handle = thread::spawn(move || {
            let mut tick = 0usize;
            let started = std::time::Instant::now();
            while !flag.load(Ordering::Relaxed) {
                let span = WIDTH - 6;
                let at = if (tick / span).is_multiple_of(2) { tick % span } else { span - tick % span };
                let inner = format!("{}######{}", "-".repeat(at), "-".repeat(span - at));
                let mut out = io::stdout().lock();
                let _ = write!(
                    out,
                    "\r\x1b[2K :: {} [{inner}] {:>3}s  {}",
                    fit(&label),
                    started.elapsed().as_secs(),
                    dim(&status)
                );
                let _ = out.flush();
                drop(out);
                tick += 1;
                thread::sleep(Duration::from_millis(120));
            }
        });
        Busy { stop, handle: Some(handle) }
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_fill_and_labels_line_up() {
        assert_eq!(bar(0.0), format!("[{}]", "-".repeat(WIDTH)));
        assert_eq!(bar(1.0), format!("[{}]", "#".repeat(WIDTH)));
        assert_eq!(bar(0.5).matches('#').count(), WIDTH / 2);
        assert_eq!(fit("bash").chars().count(), LABEL);
        assert_eq!(fit(&"x".repeat(80)).chars().count(), LABEL);
    }
}
