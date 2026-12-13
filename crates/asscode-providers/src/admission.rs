//! Fail-closed admission for cloud jobs: they may only run inside the plan's included allowance.
//!
//! With the Usage Meter installed, its helper publishes the plan limits each provider reports
//! (`$XDG_RUNTIME_DIR/usage-meter/state.json`). A job is admitted only when that reading is fresh, usage credits /
//! extra usage are off (Claude), the plan limit has not been reached (ChatGPT) and every window still has the
//! configured share left. Model-scoped limits (for example a weekly limit of its own for one Claude model) count
//! too. While a Claude job runs, the CLI's own rate-limit events are checked as well (see `claude` in lib.rs).
use crate::{Config, Provider};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{env, fs, path::PathBuf, time::SystemTime};

const FRESH_SECS: f64 = 15.0 * 60.0;

pub fn meter_state() -> Option<PathBuf> {
    let runtime = env::var_os("XDG_RUNTIME_DIR")?;
    let path = PathBuf::from(runtime).join("usage-meter/state.json");
    path.is_file().then_some(path)
}

pub fn admit(config: &Config, provider: Provider, model: Option<&str>) -> Result<()> {
    if provider == Provider::Ollama || config.admission == "none" {
        return Ok(());
    }
    let Some(path) = meter_state() else {
        ensure!(
            config.admission != "usage-meter",
            "admission requires the Usage Meter's plan-limit readings, and none are available; nothing was sent"
        );
        return Ok(());
    };
    let state: Value = serde_json::from_slice(&fs::read(&path)?).context("unreadable Usage Meter state")?;
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_secs_f64();
    admit_reading(&state, now, config.min_remaining_percent, provider, model)
}

/// The admission verdict for one Usage Meter reading.
fn admit_reading(
    state: &Value,
    now: f64,
    min_remaining_percent: f64,
    provider: Provider,
    model: Option<&str>,
) -> Result<()> {
    let tools = state["ai"]["limits"]["tools"].as_array().context("the Usage Meter has no plan-limit readings")?;
    let key = match provider {
        Provider::Claude => "claude",
        Provider::OpenAi => "codex",
        Provider::Ollama => unreachable!(),
    };
    let entry = tools
        .iter()
        .find(|tool| tool["key"] == key)
        .with_context(|| format!("the Usage Meter has no {} plan-limit reading; nothing was sent", provider.label()))?;
    check(entry, provider.label(), now, min_remaining_percent)?;
    if provider == Provider::Claude {
        match entry["credits_enabled"].as_bool() {
            Some(false) => {}
            Some(true) => bail!(
                "usage credits / extra usage are switched on for this Claude account, so a job could be billed; turn them off first"
            ),
            None => bail!("the Usage Meter does not say whether extra usage is off for Claude; nothing was sent"),
        }
        // A model with a limit of its own (e.g. "Claude Fable"): its window must have room as well.
        let model = model.unwrap_or("default").to_ascii_lowercase();
        for scoped in tools.iter().filter(|tool| tool["key"].as_str().is_some_and(|key| key.starts_with("claude_"))) {
            let name = scoped["key"].as_str().unwrap_or_default().trim_start_matches("claude_");
            if model.contains(name) {
                check(scoped, scoped["name"].as_str().unwrap_or(name), now, min_remaining_percent)?;
            }
        }
    } else if let Some(reached) = entry["reached"].as_str() {
        bail!("the ChatGPT plan limit has been reached ({reached})");
    }
    Ok(())
}

fn check(entry: &Value, name: &str, now: f64, min_remaining: f64) -> Result<()> {
    if let Some(error) = entry["error"].as_str() {
        bail!("{name} plan limits are unavailable ({error}); nothing was sent");
    }
    ensure!(entry["stale"] != true, "the {name} plan-limit reading is stale; nothing was sent");
    let updated = entry["updated"].as_f64().unwrap_or(0.0);
    ensure!(now - updated <= FRESH_SECS, "the {name} plan-limit reading is older than 15 minutes; nothing was sent");
    let windows = entry["windows"].as_array().filter(|windows| !windows.is_empty());
    let windows = windows.with_context(|| format!("no {name} plan windows were reported; nothing was sent"))?;
    for window in windows {
        let remaining = window["remaining"].as_f64().context("plan window without a remaining share")?;
        ensure!(
            remaining >= min_remaining,
            "{name} {} window has {remaining:.1}% left (needs {min_remaining}%); nothing was sent",
            window["label"].as_str().unwrap_or("plan")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(updated: f64, remaining: f64) -> Value {
        json!({"key":"claude","updated":updated,"credits_enabled":false,"windows":[{"label":"5 h","remaining":remaining}]})
    }

    #[test]
    fn pretend_tool_calls_are_recognised() {
        assert!(crate::pretend_tool_calls(
            "I'll look.\n<invoke name=\"Bash\">\n<parameter name=\"command\">ls</parameter>"
        ));
        assert!(!crate::pretend_tool_calls("Summary\n- plan the suite\n- run step 0 first"));
    }

    #[test]
    fn a_model_with_its_own_limit_is_refused_only_when_that_limit_is_used_up() {
        let now = 10_000.0;
        let state = json!({"ai":{"limits":{"tools":[
            entry(now - 60.0, 70.0),
            {"key":"claude_fable","name":"Claude Fable","updated":now - 60.0,"windows":[{"label":"Week","remaining":0.0}]}]}}});
        let fable = admit_reading(&state, now, 5.0, Provider::Claude, Some("fable")).unwrap_err().to_string();
        assert!(fable.contains("Claude Fable") && fable.contains("0.0% left"), "{fable}");
        assert!(admit_reading(&state, now, 5.0, Provider::Claude, Some("claude-fable-5-2")).is_err());
        for other in [Some("opus"), Some("sonnet"), None] {
            assert!(admit_reading(&state, now, 5.0, Provider::Claude, other).is_ok(), "{other:?}");
        }
    }

    /// The owner's live Usage Meter reading (prints the verdicts; nothing is sent anywhere).
    #[test]
    #[ignore = "reads the owner's live Usage Meter state"]
    fn live_verdicts() {
        for model in [None, Some("fable"), Some("opus"), Some("sonnet"), Some("haiku")] {
            let verdict = admit(&Config::load().unwrap(), Provider::Claude, model);
            eprintln!(
                "LIVE {model:?}: {}",
                verdict.map(|()| "admitted".to_owned()).unwrap_or_else(|error| format!("{error:#}"))
            );
        }
    }

    #[test]
    fn windows_freshness_and_errors() {
        let now = 10_000.0;
        assert!(check(&entry(now - 60.0, 50.0), "Claude", now, 5.0).is_ok());
        assert!(check(&entry(now - 60.0, 4.0), "Claude", now, 5.0).is_err());
        assert!(check(&entry(now - 3600.0, 50.0), "Claude", now, 5.0).is_err());
        assert!(check(&json!({"updated":now,"windows":[]}), "Claude", now, 5.0).is_err());
        assert!(check(&json!({"updated":now,"stale":true,"windows":[{"remaining":90}]}), "Claude", now, 5.0).is_err());
        assert!(check(&json!({"error":"offline"}), "Claude", now, 5.0).is_err());
    }
}
