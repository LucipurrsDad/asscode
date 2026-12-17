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
use asscode_mcp::{
    client::{Reply, Tool},
    updates,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

/// The tools a local model is offered: files, search, shell and memory. Left out: web pages and search (their results
/// do not fit a small context), view_image, open_path, ask_owner and bash_job (long background work is not intern work).
pub const TOOLS: [&str; 11] = [
    "read_file",
    "list_dir",
    "find_files",
    "search_files",
    "write_file",
    "edit_file",
    "bash",
    "list_commands",
    "run_command",
    "remember",
    "recipe",
];

/// Characters per prompt (under 3,000 tokens for code and JSON), leaving room for the longest reply in 4,096 tokens.
pub const PROMPT_BUDGET: usize = 8_000;
/// The owner's instructions and workspace notes, at most (the rest is cut with a note).
pub const INSTRUCTIONS_BUDGET: usize = 2_400;
/// One tool result as shown to the model, at most.
const RESULT_LIMIT: usize = 1_400;
/// Rounds (tool calls plus the answer) before the run stops.
pub const MAX_ROUNDS: usize = 24;

pub const RULES: &str = "You are a local assistant working through AssCode, one step per reply. Reply with exactly one \
JSON object. To use a tool: {\"thought\":\"<what you know and what to do next>\",\"action\":\"tool\",\"tool\":\"<name>\",\
\"arguments\":{...}}. When you are done: {\"thought\":\"...\",\"action\":\"answer\",\"answer\":\"<your answer to the owner>\"}. \
Do every step the task asks for before you answer. A file's text is not a result: only a command's exit status \
shows whether tests pass, so run them with bash. Use foreground Bash in the sandbox. Only for host-only work, \
desktop: true requests real commands as the owner, outside folder protections and Undo. Never print secrets. \
File paths are relative to the workspace (\".\" is its root). Look at real files \
instead of guessing; state as fact only what a tool result showed you. Never say a command ran unless a tool returned \
its exit status. Prefer edit_file for small changes. Rule files (AGENTS.md, \
CLAUDE.md) change only with the owner's approval: never work around that. A file's content in one call is at most 2,400 \
characters: change big files with edit_file in pieces. If a tool refuses, do not retry the same \
call; say what was refused. Follow owner corrections delivered with tool results. Save recipes only on request. \
Keep the answer short and to the point.";

pub enum Action {
    Tool { name: String, arguments: Value, thought: String },
    Answer(String),
}

pub struct Step {
    pub thought: String,
    pub tool: String,
    pub arguments: Value,
    pub reply: Reply,
}

/// The JSON schema every reply must follow, as text. Ollama turns it into a grammar the output must match, so it
/// also bounds the reply: each tool's arguments have their own shape with no extra fields, and every string a maximum
/// length (a free-form reply once ran on for 15 minutes). The text keeps its key order, which is the order the model
/// writes in: first a short thought (the guard runs without thinking mode), then the action, the tool, its arguments.
pub fn schema(tools: &[Tool]) -> String {
    let thought = format!(r#""thought":{{"type":"string","maxLength":{THOUGHT_LIMIT}}}"#);
    let mut variants: Vec<String> = tools
        .iter()
        .map(|tool| {
            format!(
                r#"{{"type":"object","properties":{{{thought},"action":{{"const":"tool"}},"tool":{{"const":{}}},"arguments":{}}},"required":["thought","action","tool","arguments"],"additionalProperties":false}}"#,
                json!(tool.name),
                bounded_arguments(&tool.input_schema)
            )
        })
        .collect();
    variants.push(format!(
        r#"{{"type":"object","properties":{{{thought},"action":{{"const":"answer"}},"answer":{{"type":"string","minLength":1,"maxLength":{ANSWER_LIMIT}}}}},"required":["thought","action","answer"],"additionalProperties":false}}"#
    ));
    format!(r#"{{"type":"object","anyOf":[{}]}}"#, variants.join(","))
}

/// Characters in the model's thought before each action, at most.
const THOUGHT_LIMIT: usize = 300;

/// Characters in the final answer, at most.
const ANSWER_LIMIT: usize = 2_000;

/// Characters a string argument may have: file content and edits get the most room, names and paths little.
fn string_limit(name: &str) -> usize {
    match name {
        "content" | "new_text" => 2_400,
        "old_text" | "command" => 800,
        "note" => 600,
        _ => 300,
    }
}

/// An argument that reached its limit was cut off by the grammar mid-value: running the call would act on half of it
/// (half a file written). Names the first such argument.
fn cut_argument(arguments: &Value) -> Option<String> {
    arguments.as_object()?.iter().find_map(|(name, value)| {
        let limit = string_limit(name);
        value
            .as_str()
            .filter(|text| text.chars().count() >= limit)
            .map(|_| format!("{name} (limit {limit} characters)"))
    })
}

/// A tool's argument schema (as text) with every value bounded; short values (paths, names) come before long ones
/// (content), so the model names the file before writing it.
fn bounded_arguments(schema: &Value) -> String {
    let mut properties: Vec<(usize, String, String)> = Vec::new();
    for (name, spec) in schema["properties"].as_object().into_iter().flatten() {
        let kinds: Vec<&str> = match &spec["type"] {
            Value::String(kind) => vec![kind.as_str()],
            Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        let (order, bounded) = match kinds.iter().find(|kind| **kind != "null") {
            Some(&"string") => {
                (string_limit(name), format!(r#"{{"type":"string","maxLength":{}}}"#, string_limit(name)))
            }
            Some(&"integer") => (0, r#"{"type":"integer","minimum":0,"maximum":1000000}"#.to_owned()),
            Some(&"boolean") => (0, r#"{"type":"boolean"}"#.to_owned()),
            // Nothing the local tools take; left out rather than offered unbounded.
            _ => continue,
        };
        properties.push((order, name.clone(), bounded));
    }
    properties.sort_by_key(|(order, _, _)| *order);
    let required: Vec<String> = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| properties.iter().any(|(_, known, _)| known == name))
        .map(|name| json!(name).to_string())
        .collect();
    let listed: Vec<String> =
        properties.iter().map(|(_, name, bounded)| format!("{}:{bounded}", json!(name))).collect();
    format!(
        r#"{{"type":"object","properties":{{{}}},"required":[{}],"additionalProperties":false}}"#,
        listed.join(","),
        required.join(",")
    )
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

/// The latest revision request and any missed corrections have their own budget.
fn owner_input(dir: &Path) -> Result<String, Stop> {
    let path = dir.join(updates::LOCAL_INPUT);
    Ok(if path.try_exists()? { fs::read_to_string(path)? } else { String::new() })
}

fn insufficient_room() -> Stop {
    Stop::Blocked(
        "The owner corrections do not fit this local model's context. They were not truncated or marked sent.".into(),
    )
}

/// Plain chat without tools: keep owner input intact, shortening older history first.
pub fn fit_plain(rules: &str, prompt: &str, dir: &Path) -> Result<String, Stop> {
    let required = owner_input(dir)?;
    let rules = instructions(rules);
    let room = (PROMPT_BUDGET + 1_000).saturating_sub(rules.chars().count() + required.chars().count() + 80);
    if room < 512 {
        return Err(insufficient_room());
    }
    Ok(format!("{rules}\n\n---\n\n{}{required}", tail(prompt.trim(), room)))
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
fn prompt(rules: &str, catalog: &str, task: &str, steps: &[Step], required: &str) -> Result<String, Stop> {
    let foot = format!("{required}\nReply with the next JSON object.");
    let available = PROMPT_BUDGET.saturating_sub(rules.chars().count() + foot.chars().count() + 132);
    // Drop descriptions before shortening a task or losing a correction. The
    // schema still gives the model every allowed tool and argument.
    let mut list = catalog.to_owned();
    let needed = task.trim().chars().count() + steps_floor(steps);
    if available < list.chars().count() + needed.max(2_000) {
        list = catalog
            .lines()
            .map(|s| s.split_once("): ").map_or(s.to_owned(), |(args, _)| format!("{args})")))
            .collect::<Vec<_>>()
            .join("\n");
    }
    if available < list.chars().count() + needed.clamp(1_100, 3_500) {
        list = catalog.lines().map(|s| s.split_once('(').map_or(s, |(name, _)| name)).collect::<Vec<_>>().join("\n");
    }
    let head = format!("{rules}\n\n{list}");
    let room = available.saturating_sub(list.chars().count());
    if room < 850 {
        return Err(insufficient_room());
    }
    // The task keeps at least a third of the room; long chats lose their oldest messages first.
    let task = tail(task.trim(), (room / 3).max(room.saturating_sub(steps_floor(steps))));
    let mut left = room.saturating_sub(task.chars().count());
    // Newest steps first in full while they fit, then as one line each, then just a count.
    let mut shown: Vec<String> = Vec::new();
    let mut hidden = 0;
    for (index, step) in steps.iter().enumerate().rev() {
        let status = if step.reply.is_error { "error" } else { "ok" };
        let why = if step.thought.is_empty() {
            String::new()
        } else {
            format!(" (you thought: {})", cut(&step.thought, 200))
        };
        let call = format!("{}. {} {}{why}", index + 1, step.tool, cut(&step.arguments.to_string(), 300));
        let full = format!("{call}\nResult ({status}):\n{}\n", cut(step.reply.text.trim(), RESULT_LIMIT));
        let short = format!("{call} → {status} (result no longer shown)\n");
        if hidden == 0 && full.chars().count() <= left {
            left -= full.chars().count();
            shown.push(full);
        } else if index + 1 == steps.len() && left > 160 {
            // Never discard the newest result to make room for a big call.
            let label = format!("{}. {} → {status}:\n", index + 1, step.tool);
            let content =
                cut(step.reply.text.trim(), RESULT_LIMIT.min(left.saturating_sub(label.chars().count() + 50)));
            shown.push(format!("{label}{content}\n"));
            left = 0;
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
    text.push_str(&foot);
    Ok(text)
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
            let thought = value["thought"].as_str().unwrap_or_default().trim().to_owned();
            Ok(Action::Tool { name: name.to_owned(), arguments, thought })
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
    dir: &Path,
    complete: &mut dyn FnMut(&str, &str) -> Result<String, Stop>,
    call: &mut dyn FnMut(&str, Value) -> anyhow::Result<Reply>,
    stream: &mut Stream,
) -> Result<String, Stop> {
    let schema = schema(tools);
    let catalog = catalog(tools);
    let mut steps: Vec<Step> = Vec::new();
    let mut bad_replies = 0;
    let mut required = owner_input(dir)?;
    let mut pending = Vec::new();
    for _ in 0..MAX_ROUNDS {
        let text = prompt(rules, &catalog, task, &steps, &required)?;
        let reply = complete(&text, &schema)?;
        updates::acknowledge(&pending);
        pending.clear();
        match parse(&reply) {
            Ok(Action::Answer(mut answer)) => {
                if answer.chars().count() >= ANSWER_LIMIT {
                    answer.push_str("… [cut: a local model's answer is limited to 2,000 characters]");
                }
                stream.push(&format!("\n{answer}"))?;
                return Ok(answer);
            }
            Ok(Action::Tool { name, arguments, thought }) => {
                // The same call three times in a row is a loop, not progress.
                let repeats =
                    steps.iter().rev().take(2).filter(|step| step.tool == name && step.arguments == arguments).count();
                if repeats == 2 {
                    return Err(Stop::Failed(anyhow!(
                        "stopped: the local model made the same {name} call three times in a row"
                    )));
                }
                stream.push(&format!("\n[tool: {name} {arguments}]\n"))?;
                let reply = if let Some(argument) = cut_argument(&arguments) {
                    Reply {
                        text: format!(
                            "not run: {argument} was cut off at its limit. Split the work into smaller calls \
                                       (for example several edit_file calls instead of one large write_file)."
                        ),
                        is_error: true,
                    }
                } else if tools.iter().any(|tool| tool.name == name) {
                    let reply = call(&name, arguments.clone())?;
                    // Only a real AssCode result is a steering boundary. Keep the
                    // full note out of RESULT_LIMIT, even when the command fails.
                    pending = updates::pending(dir);
                    for path in &pending {
                        required.push_str(&format!("\nOwner correction (applies now): {}", fs::read_to_string(path)?));
                    }
                    reply
                } else {
                    Reply { text: format!("{name} is not one of your tools"), is_error: true }
                };
                steps.push(Step { thought, tool: name, arguments, reply });
            }
            Err(problem) => {
                bad_replies += 1;
                if bad_replies >= 3 {
                    return Err(Stop::Failed(anyhow!(
                        "stopped: the local model's replies were not usable ({problem})"
                    )));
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
        Step {
            thought: String::new(),
            tool: tool.into(),
            arguments: json!({"path": "a.txt"}),
            reply: Reply { text: text.into(), is_error: false },
        }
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
        let text =
            prompt(RULES, &catalog(&[tool("read_file")]), &format!("{long} the actual question"), &steps, "").unwrap();
        assert!(text.chars().count() <= PROMPT_BUDGET, "{}", text.chars().count());
        assert!(text.contains("the actual question"), "a long chat keeps its newest message");
        assert!(text.contains("40. read_file") && text.contains("result 39"), "the newest step is shown in full");
        assert!(text.contains("earlier steps not shown") || text.contains("result no longer shown"));
        // A short task and few steps are shown as they are.
        let text = prompt(RULES, "Tools:\n", "list the folder", &[step("list_dir", "a.txt\nb.txt")], "").unwrap();
        assert!(text.contains("Task:\nlist the folder") && text.contains("a.txt\nb.txt") && !text.contains("cut"));
    }

    #[test]
    fn the_schema_bounds_every_reply() {
        let text = schema(&[tool("read_file")]);
        // The model writes keys in the schema's order: thought, action, tool, then the arguments.
        let at = |key: &str| text.find(&format!("\"{key}\":")).unwrap();
        assert!(at("thought") < at("action") && at("action") < at("tool") && at("tool") < at("arguments"), "{text}");
        let write = schema(&[Tool {
            name: "write_file".into(),
            description: String::new(),
            input_schema: json!({"type":"object","properties":{"content":{"type":"string"},"path":{"type":"string"}},"required":["content","path"]}),
        }]);
        assert!(
            write.find("\"path\":").unwrap() < write.find("\"content\":").unwrap(),
            "the file is named before its content"
        );
        let schema: Value = serde_json::from_str(&text).unwrap();
        let variants = schema["anyOf"].as_array().unwrap();
        assert_eq!(variants.len(), 2);
        let arguments = &variants[0]["properties"]["arguments"];
        assert_eq!(arguments["additionalProperties"], false);
        assert_eq!(arguments["properties"]["path"]["maxLength"], 300);
        assert_eq!(arguments["properties"]["limit"]["type"], "integer", "optional integers lose their null");
        assert_eq!(variants[1]["properties"]["answer"]["maxLength"], ANSWER_LIMIT);
        // Every string anywhere in the schema has a maximum length.
        fn strings_bounded(value: &Value) -> bool {
            match value {
                Value::Object(map) => {
                    (map.get("type") != Some(&json!("string")) || map.contains_key("maxLength"))
                        && map.values().all(strings_bounded)
                }
                Value::Array(items) => items.iter().all(strings_bounded),
                _ => true,
            }
        }
        assert!(strings_bounded(&schema));
    }

    #[test]
    fn a_long_chat_without_tools_keeps_its_rules_and_newest_messages() {
        let chat = format!(
            "Owner: first message\n\n{}\n\nOwner: the newest question",
            "You (assistant): words. ".repeat(3_000)
        );
        let dir = tempfile::tempdir().unwrap();
        let text = fit_plain("Rules: be brief.", &chat, dir.path()).unwrap();
        assert!(text.chars().count() <= PROMPT_BUDGET + 1_000 + 200, "{}", text.chars().count());
        assert!(text.starts_with("Rules: be brief.") && text.ends_with("Owner: the newest question"));
        assert!(
            text.contains("[the start was cut to fit the local model's context]") && !text.contains("first message")
        );
        assert_eq!(fit_plain("R", "short chat", dir.path()).unwrap(), "R\n\n---\n\nshort chat");
    }

    #[test]
    fn replies_are_parsed_strictly() {
        assert!(matches!(parse(r#"{"action":"answer","answer":"done"}"#), Ok(Action::Answer(a)) if a == "done"));
        assert!(matches!(parse(r#"{"action":"tool","tool":"bash","arguments":{"command":"ls"},"answer":""}"#),
            Ok(Action::Tool { name, arguments, .. }) if name == "bash" && arguments["command"] == "ls"));
        assert!(parse(r#"{"action":"tool","tool":"none","arguments":{},"answer":""}"#).is_err());
        assert!(
            matches!(parse(r#"{"action":"tool","tool":"bash","arguments":{"tool":"bash","command":"ls"},"answer":""}"#),
            Ok(Action::Tool { arguments, .. }) if arguments == json!({"command": "ls"}))
        );
        assert!(parse(r#"{"action":"answer","tool":"none","arguments":{},"answer":"  "}"#).is_err());
        assert!(parse("I will read the file").is_err());
    }

    fn scripted(replies: Vec<&'static str>) -> impl FnMut(&str, &str) -> Result<String, Stop> {
        let mut replies = replies.into_iter();
        move |_, _| {
            Ok(replies
                .next()
                .unwrap_or(r#"{"action":"answer","tool":"none","arguments":{},"answer":"fallback"}"#)
                .to_owned())
        }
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
            dir.path(),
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
    fn a_full_correction_bypasses_the_result_cap_and_waits_for_a_model_response() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut stream = Stream::create(&root.join("stream.txt")).unwrap();
        let rules = format!("{RULES}\n{}", instructions(&"s".repeat(4_000)));
        let tools: Vec<_> = TOOLS.iter().map(|name| tool(name)).collect();
        let correction = format!("{}keep the last line", "é".repeat(1_982));
        fs::write(root.join(updates::LOCAL_INPUT), "\nOwner revision request: Keep XML").unwrap();
        let mut round = 0;
        let result = run(
            &rules,
            &format!("{}READ_LOG", "h".repeat(15_000)),
            &tools,
            root,
            &mut |prompt, _| {
                round += 1;
                assert!(prompt.chars().count() <= PROMPT_BUDGET);
                assert!(prompt.contains("READ_LOG") && prompt.contains("Keep XML"));
                if round == 1 {
                    return Ok(r#"{"action":"tool","tool":"read_file","arguments":{"path":"log"}}"#.into());
                }
                assert!(prompt.contains(&correction) && prompt.contains("LOG_OUTPUT"));
                assert_eq!(updates::pending(root).len(), 1);
                Err(Stop::Blocked("fixture: model unavailable".into()))
            },
            &mut |_, _| {
                updates::steer(root, &correction)?;
                Ok(Reply { text: format!("LOG_OUTPUT{}", "x".repeat(4_000)), is_error: false })
            },
            &mut stream,
        );
        assert_eq!(round, 2);
        assert!(matches!(result, Err(Stop::Blocked(_))));
        assert_eq!(updates::pending(root).len(), 1);
        assert!(updates::sent(root).is_empty());
    }

    #[test]
    fn a_value_cut_at_its_limit_is_never_acted_on() {
        let dir = tempfile::tempdir().unwrap();
        let mut stream = Stream::create(&dir.path().join("stream.txt")).unwrap();
        let write = Tool {
            name: "write_file".into(),
            description: String::new(),
            input_schema: json!({"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}),
        };
        let cut = format!(
            r#"{{"action":"tool","tool":"write_file","arguments":{{"path":"a.txt","content":"{}"}}}}"#,
            "x".repeat(2_400)
        );
        let fits = r#"{"action":"tool","tool":"write_file","arguments":{"path":"a.txt","content":"short"}}"#;
        let long_answer = format!(r#"{{"action":"answer","answer":"{}"}}"#, "y".repeat(ANSWER_LIMIT));
        let replies = vec![cut, fits.to_owned(), long_answer];
        let mut replies = replies.into_iter();
        let mut written = Vec::new();
        let answer = run(
            RULES,
            "write",
            &[write],
            dir.path(),
            &mut |_, _| Ok(replies.next().unwrap()),
            &mut |_, arguments| {
                written.push(arguments["content"].as_str().unwrap().to_owned());
                Ok(Reply { text: "ok".into(), is_error: false })
            },
            &mut stream,
        )
        .unwrap_or_else(|_| panic!("the loop failed"));
        assert_eq!(written, ["short"], "the cut-off content was never written");
        assert!(answer.ends_with("[cut: a local model's answer is limited to 2,000 characters]"));
    }

    #[test]
    fn a_repeating_model_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let mut stream = Stream::create(&dir.path().join("stream.txt")).unwrap();
        let same = r#"{"action":"tool","tool":"read_file","arguments":{"path":"a.txt"},"answer":""}"#;
        let result = run(
            RULES,
            "loop",
            &[tool("read_file")],
            dir.path(),
            &mut scripted(vec![same, same, same, same]),
            &mut |_, _| Ok(Reply { text: "x".into(), is_error: false }),
            &mut stream,
        );
        assert!(matches!(result, Err(Stop::Failed(error)) if error.to_string().contains("three times")));
    }
}
