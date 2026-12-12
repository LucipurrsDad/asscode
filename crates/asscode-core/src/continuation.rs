//! Decide what a provider's lifecycle event means independently of its reply text.

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::io::Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lifecycle {
    state: State,
    idle_count: u32,
    max_idle: u32,
    event: Event,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Active,
    Blocked,
    WaitingReview,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Idle,
    ExecutionEnded {
        exit_status: Option<i32>,
        timed_out: bool,
    },
}

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Decision {
    Stop,
    Continue {
        idle_count: u32,
    },
    Block {
        idle_count: u32,
        operation: &'static str,
        reason: &'static str,
        attempted: &'static str,
        blocker: &'static str,
        decision_needed: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_status: Option<i32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        timed_out: Option<bool>,
    },
}

pub fn decide(input: impl Read) -> Result<Decision> {
    const MAX_EVENT: u64 = 4096;
    let mut bytes = Vec::new();
    input.take(MAX_EVENT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_EVENT,
        "lifecycle event exceeds byte limit"
    );
    let input: Lifecycle = serde_json::from_slice(&bytes)?;
    ensure!(
        (1..=100).contains(&input.max_idle),
        "invalid idle continuation budget"
    );
    if !matches!(input.state, State::Active) {
        return Ok(Decision::Stop);
    }
    let decision = match input.event {
        Event::Idle => {
            let idle_count = input.idle_count.saturating_add(1);
            if idle_count < input.max_idle {
                Decision::Continue { idle_count }
            } else {
                Decision::Block {
                    idle_count,
                    operation: "idle",
                    reason: "bounded continuation limit reached",
                    attempted: "Automatically continued the session at its idle boundary.",
                    blocker: "Continuation budget exhausted before a verified phase completion.",
                    decision_needed: "Inspect the phase receipts and choose whether to authorize another run.",
                    exit_status: None,
                    timed_out: None,
                }
            }
        }
        Event::ExecutionEnded {
            exit_status,
            timed_out,
        } => Decision::Block {
            idle_count: input.idle_count,
            operation: "execution_ended",
            reason: "provider execution ended without verified completion",
            attempted: "Supervised the provider run and checked the durable phase state.",
            blocker: "Execution ended without a verified phase outcome.",
            decision_needed: "Inspect the provider or harness failure before attempting continuation.",
            exit_status,
            timed_out: Some(timed_out),
        },
    };
    Ok(decision)
}
