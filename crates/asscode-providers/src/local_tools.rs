//! AssCode tools for local models (Ollama), which have no CLI of their own to drive them.
//!
//! AssCode runs the loop itself: every round the model answers with one JSON object (forced by a JSON schema), either
//! a tool call or its final answer. Tool calls go to AssCode's own tool server (`asscode _mcp`, the one the Claude and
//! Codex CLIs use), so the policy, sandbox, refusals, undo and audit log are the same; this side only relays.
//!
//! Through the owner's local-model guard a model gets Ollama's default context of 4,096 tokens (the guard's VRAM
//! admission assumes it), and Ollama rejects a longer prompt outright. Every prompt is therefore built to a character
//! budget: the rules and tool list are compact, the newest tool results are shown in full and older ones shrink to a
//! line, and a long conversation is cut from the front with a note saying so.
use crate::{Stop, Stream};
use anyhow::anyhow;
use asscode_mcp::client::{Reply, Tool};
use serde_json::{Value, json};

/// The tools a local model is offered: files, search, shell and memory. Left out: web pages and search (their results
/// do not fit a small context), view_image, open_path, ask_owner and bash_job (long background work is not intern work).
pub const TOOLS: [&str; 10] =
    ["read_file", "list_dir", "find_files", "search_files", "write_file", "edit_file", "bash", "list_commands", "run_command", "remember"];

/// Characters per prompt (about 3,000 tokens for code and JSON), leaving room for the answer in 4,096 tokens.
pub const PROMPT_BUDGET: usize = 9_000;
/// The owner's instructions and workspace notes, at most (the rest is cut with a note).
pub const INSTRUCTIONS_BUDGET: usize = 2_400;
/// One tool result as shown to the model, at most.
const RESULT_LIMIT: usize = 1_400;
/// Rounds (tool calls plus the answer) before the run stops.
pub const MAX_ROUNDS: usize = 24;

pub const RULES: &str = "You are a local assistant working through AssCode, one step per reply. Reply with exactly one \
JSON object. To use a tool: {\"action\":\"tool\",\"tool\":\"<name>\",\"arguments\":{...},\"answer\":\"\"}. When you are \
done: {\"action\":\"answer\",\"tool\":\"none\",\"arguments\":{},\"answer\":\"<your answer to the owner>\"}. You only see \
the owner's folders through these tools; paths are relative to the workspace (\".\" is its root). Look at real files \
instead of guessing; state as fact only what a tool result showed you. Never say a command ran unless a tool returned \
its exit status. Prefer edit_file for small changes; every change can be undone by the owner. Rule files (AGENTS.md, \
CLAUDE.md) change only with the owner's approval: never work around that. If a tool refuses, do not retry the same \
call; say what was refused. Keep the answer short and to the point.";

pub enum Action {
    Tool { name: String, arguments: Value },
    Answer(String),
}

pub struct Step {
    pub tool: String,
    pub arguments: Value,
    pub reply: Reply,
}

/// The JSON schema every reply must follow (Ollama constrains its output to it; the guard checks it again).
pub fn schema(tools: &[Tool]) -> Value {
    let mut names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    names.push("none");
    json!({
        "type": "object",
        "properties": {
            "action": {"type": "string", "enum": ["tool", "answer"]},
            "tool": {"type": "string", "enum": names},
            "arguments": {"type": "object"},
            "answer": {"type": "string"}
        },
        "required": ["action", "tool", "arguments", "answer"]
    })
}

/// One line per tool: its name, parameters (`?` = optional) and the first sentence of its description.
pub fn catalog(tools: &[Tool]) -> String {
    let mut text = String::from("Tools:\n");
    for tool in tools {
        let required: Vec<&str> =
            tool.input_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let params: Vec<String> = tool.input_schema["properties"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, spec)| {
                let kind = spec["type"].as_str().or_else(|| spec["type"][0].as_str()).unwrap_or("value");
                format!("{name}{}: {kind}", if required.contains(&name.as_str()) { "" } else { "?" })
            })
            .collect();
        text.push_str(&format!("- {}({}): {}\n", tool.name, params.join(", "), first_sentence(&tool.description, 150)));
    }
    text
}

fn first_sentence(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = text.find(". ").map_or(text.len(), |at| at + 1);
    cut(&text[..end], limit)
}

/// At most `limit` characters, marked when cut.
fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().take(limit).collect();
    format!("{kept}… [cut, {} characters in all]", text.chars().count())
}

/// The end of `text` within `limit` characters, marked when the front was cut.
fn tail(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().skip(count - limit).collect();
    format!("[the start was cut to fit the local model's context]\n…{kept}")
}

/// The owner's instructions and notes for a local model, within its share of the budget.
pub fn instructions(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= INSTRUCTIONS_BUDGET {
        return text.to_owned();
    }
    let kept: String = text.chars().take(INSTRUCTIONS_BUDGET).collect();
    format!("{kept}\n[the rest of the owner's instructions was cut to fit the local model's context]")
}

/// The prompt for the next round: rules, tools, the task and the steps so far, within `PROMPT_BUDGET` characters.
pub fn prompt(rules: &str, catalog: &str, task: &str, steps: &[Step]) -> String {
    let head = format!("{rules}\n\n{catalog}");
    let foot = "\nReply with the next JSON object.";
    let fixed = head.chars().count() + foot.len() + 64;
    let room = PROMPT_BUDGET.saturating_sub(fixed);
    // The task keeps at least a third of the room; long chats lose their oldest messages first.
    let task = tail(task.trim(), (room / 3).max(room.saturating_sub(steps_floor(steps))));
    let mut left = room.saturating_sub(task.chars().count());
    // Newest steps first in full while they fit, then as one line each, then just a count.
    let mut shown: Vec<String> = Vec::new();
    let mut hidden = 0;
    for (index, step) in steps.iter().enumerate().rev() {
        let status = if step.reply.is_error { "error" } else { "ok" };
        let call = format!("{}. {} {}", index + 1, step.tool, cut(&step.arguments.to_string(), 300));
        let full = format!("{call}\nResult ({status}):\n{}\n", cut(step.reply.text.trim(), RESULT_LIMIT));
        let short = format!("{call} → {status} (result no longer shown)\n");
        if hidden == 0 && full.chars().count() <= left {
            left -= full.chars().count();
            shown.push(full);
        } else if hidden == 0 && short.chars().count() <= left {
            left -= short.chars().count();
            shown.push(short);
        } else {
            hidden += 1;
        }
    }
    shown.reverse();
    let mut text = format!("{head}\nTask:\n{task}\n");
    if !steps.is_empty() {
        text.push_str("\nYour steps so far:\n");
        if hidden > 0 {
            text.push_str(&format!("({hidden} earlier steps not shown)\n"));
        }
        text.extend(shown);
    }
    text.push_str(foot);
    text
}

/// Room the steps need at least: the newest one in full.
fn steps_floor(steps: &[Step]) -> usize {
    steps.last().map_or(0, |step| step.reply.text.chars().count().min(RESULT_LIMIT) + 400)
}

pub fn parse(reply: &str) -> Result<Action, String> {
    let value: Value = serde_json::from_str(reply.trim()).map_err(|error| format!("not one JSON object ({error})"))?;
    match value["action"].as_str() {
        Some("answer") => {
            let answer = value["answer"].as_str().unwrap_or_default().trim().to_owned();
            if answer.is_empty() { Err("an answer without text".into()) } else { Ok(Action::Answer(answer)) }
        }
        Some("tool") => {
            let name = value["tool"].as_str().unwrap_or_default();
            if name.is_empty() || name == "none" {
                return Err("a tool call without a tool name".into());
            }
            let mut arguments = if value["arguments"].is_object() { value["arguments"].clone() } else { json!({}) };
            // Small models often repeat the tool's name inside its arguments.
            if let Some(object) = arguments.as_object_mut()
                && object.get("tool").and_then(Value::as_str) == Some(name)
            {
                object.remove("tool");
            }
            Ok(Action::Tool { name: name.to_owned(), arguments })
        }
        _ => Err("no action (\"tool\" or \"answer\")".into()),
    }
}

/// Run the loop. `complete` sends one prompt with the schema and returns the model's JSON reply; `call` runs one
/// tool through AssCode's server.
pub fn run(
    rules: &str,
    task: &str,
    tools: &[Tool],
    complete: &mut dyn FnMut(&str, &Value) -> Result<String, Stop>,
    call: &mut dyn FnMut(&str, Value) -> anyhow::Result<Reply>,
    stream: &mut Stream,
) -> Result<String, Stop> {
    let schema = schema(tools);
    let catalog = catalog(tools);
    let mut steps: Vec<Step> = Vec::new();
    let mut bad_replies = 0;
    for _ in 0..MAX_ROUNDS {
        let reply = complete(&prompt(rules, &catalog, task, &steps), &schema)?;
        match parse(&reply) {
            Ok(Action::Answer(answer)) => {
                stream.push(&format!("\n{answer}"))?;
                return Ok(answer);
            }
            Ok(Action::Tool { name, arguments }) => {
                // The same call three times in a row is a loop, not progress.
                let repeats = steps.iter().rev().take(2).filter(|step| step.tool == name && step.arguments == arguments).count();
                if repeats == 2 {
                    return Err(Stop::Failed(anyhow!("stopped: the local model made the same {name} call three times in a row")));
                }
                stream.push(&format!("\n[tool: {name} {arguments}]\n"))?;
                let reply = if tools.iter().any(|tool| tool.name == name) {
                    call(&name, arguments.clone())?
                } else {
                    Reply { text: format!("{name} is not one of your tools"), is_error: true }
                };
                steps.push(Step { tool: name, arguments, reply });
            }
            Err(problem) => {
                bad_replies += 1;
                if bad_replies >= 3 {
                    return Err(Stop::Failed(anyhow!("stopped: the local model's replies were not usable ({problem})")));
                }
            }
        }
    }
    Err(Stop::Failed(anyhow!(
        "stopped after {MAX_ROUNDS} rounds without an answer; the local model may need a smaller task"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str) -> Tool {
        Tool {
            name: name.into(),
            description: format!("Does {name}. More text that is not needed."),
            input_schema: json!({"type":"object","properties":{"path":{"type":"string"},"limit":{"type":["integer","null"]}},"required":["path"]}),
        }
    }

    fn step(tool: &str, text: &str) -> Step {
        Step { tool: tool.into(), arguments: json!({"path": "a.txt"}), reply: Reply { text: text.into(), is_error: false } }
    }

    #[test]
    fn the_catalog_is_one_compact_line_per_tool() {
        let text = catalog(&[tool("read_file")]);
        assert_eq!(text, "Tools:\n- read_file(limit?: integer, path: string): Does read_file.\n");
    }

    #[test]
    fn every_prompt_fits_the_budget_and_keeps_the_newest_step() {
        let long = "x".repeat(50_000);
        let steps: Vec<Step> = (0..40).map(|n| step("read_file", &format!("result {n} {long}"))).collect();
        let text = prompt(RULES, &catalog(&[tool("read_file")]), &format!("{long} the actual question"), &steps);
        assert!(text.chars().count() <= PROMPT_BUDGET, "{}", text.chars().count());
        assert!(text.contains("the actual question"), "a long chat keeps its newest message");
        assert!(text.contains("40. read_file") && text.contains("result 39"), "the newest step is shown in full");
        assert!(text.contains("earlier steps not shown") || text.contains("result no longer shown"));
        // A short task and few steps are shown as they are.
        let text = prompt(RULES, "Tools:\n", "list the folder", &[step("list_dir", "a.txt\nb.txt")]);
        assert!(text.contains("Task:\nlist the folder") && text.contains("a.txt\nb.txt") && !text.contains("cut"));
    }

    #[test]
    fn replies_are_parsed_strictly() {
        assert!(matches!(parse(r#"{"action":"answer","tool":"none","arguments":{},"answer":"done"}"#), Ok(Action::Answer(a)) if a == "done"));
        assert!(matches!(parse(r#"{"action":"tool","tool":"bash","arguments":{"command":"ls"},"answer":""}"#),
            Ok(Action::Tool { name, arguments }) if name == "bash" && arguments["command"] == "ls"));
        assert!(parse(r#"{"action":"tool","tool":"none","arguments":{},"answer":""}"#).is_err());
        assert!(matches!(parse(r#"{"action":"tool","tool":"bash","arguments":{"tool":"bash","command":"ls"},"answer":""}"#),
            Ok(Action::Tool { arguments, .. }) if arguments == json!({"command": "ls"})));
        assert!(parse(r#"{"action":"answer","tool":"none","arguments":{},"answer":"  "}"#).is_err());
        assert!(parse("I will read the file").is_err());
    }

    fn scripted(replies: Vec<&'static str>) -> impl FnMut(&str, &Value) -> Result<String, Stop> {
        let mut replies = replies.into_iter();
        move |_, _| Ok(replies.next().unwrap_or(r#"{"action":"answer","tool":"none","arguments":{},"answer":"fallback"}"#).to_owned())
    }

    #[test]
    fn the_loop_relays_tool_calls_and_returns_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let mut stream = Stream::create(&dir.path().join("stream.txt")).unwrap();
        let mut calls = Vec::new();
        let answer = run(
            RULES,
            "what is in a.txt?",
            &[tool("read_file")],
            &mut scripted(vec![
                r#"{"action":"tool","tool":"read_file","arguments":{"path":"a.txt"},"answer":""}"#,
                r#"{"action":"tool","tool":"delete_all","arguments":{},"answer":""}"#,
                "not json",
                r#"{"action":"answer","tool":"none","arguments":{},"answer":"a.txt says hello"}"#,
            ]),
            &mut |name, arguments| {
                calls.push((name.to_owned(), arguments));
                Ok(Reply { text: "hello".into(), is_error: false })
            },
            &mut stream,
        )
        .unwrap_or_else(|_| panic!("the loop failed"));
        assert_eq!(answer, "a.txt says hello");
        assert_eq!(calls.len(), 1, "an unknown tool never reaches the server");
        let text = std::fs::read_to_string(dir.path().join("stream.txt")).unwrap();
        assert!(text.contains(r#"[tool: read_file {"path":"a.txt"}]"#) && text.ends_with("a.txt says hello"), "{text}");
    }

    #[test]
    fn a_repeating_model_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let mut stream = Stream::create(&dir.path().join("stream.txt")).unwrap();
        let same = r#"{"action":"tool","tool":"read_file","arguments":{"path":"a.txt"},"answer":""}"#;
        let result = run(RULES, "loop", &[tool("read_file")], &mut scripted(vec![same, same, same, same]),
            &mut |_, _| Ok(Reply { text: "x".into(), is_error: false }), &mut stream);
        assert!(matches!(result, Err(Stop::Failed(error)) if error.to_string().contains("three times")));
    }
}
