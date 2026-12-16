//! The window's side of the `tell_owner` tool: a desktop notification and, when asked for, the same words spoken.
//! One message at a time, off the window's thread. The setting is checked again here, right before anything happens.
use anyhow::{Context, Result, bail};
use asscode_store::announcements::{self, Message, Outcome};
use gtk::{gio, glib};
use std::{
    cell::Cell,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

/// Speech is stopped after this long.
const SPEECH_LIMIT: Duration = Duration::from_secs(45);

pub fn watch(store: PathBuf) {
    let busy = Rc::new(Cell::new(false));
    glib::timeout_add_local(Duration::from_millis(300), move || {
        if busy.get() {
            return glib::ControlFlow::Continue;
        }
        if let Some(message) = announcements::take(&store) {
            busy.set(true);
            let (busy, store) = (Rc::clone(&busy), store.clone());
            glib::spawn_future_local(async move {
                let _ = gio::spawn_blocking(move || {
                    let allowed = asscode_store::settings::load(&store).announce;
                    let outcome = if allowed {
                        announce(&message)
                    } else {
                        Outcome { error: "the owner has switched this off".into(), ..Default::default() }
                    };
                    let _ = announcements::finish(&store, &message.id, &outcome);
                })
                .await;
                busy.set(false);
            });
        }
        glib::ControlFlow::Continue
    });
}

fn announce(message: &Message) -> Outcome {
    let mut outcome = Outcome::default();
    let mut errors = Vec::new();
    // Titled so that it can never pass for a message from AssCode itself.
    let shown = glib::markup_escape_text(&message.text);
    match crate::notify::send("A model says", &shown) {
        Ok(_) => outcome.shown = true,
        Err(error) => errors.push(format!("the notification could not be shown: {error:#}")),
    }
    if message.speak {
        match speak(&message.text) {
            Ok(()) => outcome.spoken = true,
            Err(error) => errors.push(format!("{error:#}")),
        }
    }
    outcome.error = errors.join("; ");
    outcome
}

/// Say `text`. It goes in on standard input, so it can never be read as an option or a command.
fn speak(text: &str) -> Result<()> {
    let program = ["espeak-ng", "espeak"]
        .iter()
        .find_map(|name| asscode_providers::find_program(name))
        .context("nothing was spoken: espeak-ng is not installed (on Arch and CachyOS: sudo pacman -S espeak-ng)")?;
    let mut child = Command::new(program)
        .arg("--stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("the speech program could not be started")?;
    child.stdin.take().context("no input")?.write_all(text.as_bytes())?;
    let started = Instant::now();
    loop {
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => bail!("the speech program ended with {status}"),
            None if started.elapsed() > SPEECH_LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                bail!("the speech was stopped after {} seconds", SPEECH_LIMIT.as_secs());
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}
