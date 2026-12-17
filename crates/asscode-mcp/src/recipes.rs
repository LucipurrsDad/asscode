//! A recipe is a remembered invocation, never permission to run it. Only an
//! explicit save of a command with a matching, successful audit row is allowed.
use super::*;
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader},
};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecipeArgs {
    pub action: String,
    pub name: Option<String>,
    #[schemars(description = "For save: bash or run_command")]
    pub tool: Option<String>,
    #[schemars(description = "For save: exact bash command or registered command name, never credentials")]
    pub command: Option<String>,
    #[schemars(description = "For save: when and why to use this command; no secrets")]
    pub note: Option<String>,
}

fn successful_arguments(audit: &Path, tool: &str, command: &str) -> Result<Option<Value>> {
    let mut launched = BTreeMap::new();
    let mut matched = None;
    for line in BufReader::new(File::open(audit)?).lines() {
        let row: Value = serde_json::from_str(&line?)?;
        if row["verdict"] != "ok" {
            continue;
        }
        let args = &row["args"];
        match (tool, row["tool"].as_str()) {
            ("run_command", Some("run_command")) if args["name"] == command && row["detail"] == "exit 0" => {
                matched = Some(json!({"name":command}));
            }
            ("bash", Some("bash")) if args["command"] == command && args["command_truncated"] == false => {
                let mut invocation = json!({"command":command});
                if args["desktop"] == true {
                    invocation["desktop"] = json!(true);
                }
                if args["ram_scope"].is_string() {
                    invocation["ram_scope"] = args["ram_scope"].clone();
                }
                if args["timeout_secs"].is_u64() {
                    invocation["timeout_secs"] = args["timeout_secs"].clone();
                }
                if let Some(id) = args["job_id"].as_str() {
                    invocation["background"] = json!(true);
                    launched.insert(id.to_owned(), invocation);
                } else if row["detail"] == "exit status 0" {
                    matched = Some(invocation);
                }
            }
            ("bash", Some("bash_job"))
                if args["succeeded"] == true && args["exit_code"] == 0 && args["repeat"] != true =>
            {
                if let Some(invocation) = args["id"].as_str().and_then(|id| launched.remove(id)) {
                    matched = Some(invocation);
                }
            }
            _ => {}
        }
    }
    Ok(matched)
}

impl AssCodeTools {
    pub(super) fn recipe_action(&self, args: RecipeArgs) -> Result<String> {
        // Use all selected folders, not their (possibly shared) common parent.
        // Review checkouts carry the original project's identity in private metadata.
        let mut folders = self.state.profile.folders.clone();
        if let Ok(bytes) = fs::read(self.run_dir().join("isolation.json")) {
            let review: Value = serde_json::from_slice(&bytes)?;
            folders = vec![PathBuf::from(review["repo"].as_str().context("missing repository")?)];
        }
        folders.sort();
        let key = changes::sha(&serde_json::to_vec(&folders)?);
        let root = self.state.store.join("recipes");
        fs::create_dir_all(&root)?;
        let path = root.join(format!("{key}.json"));
        let guard = File::open(&root)?;
        guard.lock()?;
        let mut recipes: BTreeMap<String, Value> =
            if path.try_exists()? { serde_json::from_slice(&fs::read(&path)?)? } else { BTreeMap::new() };
        let name = args.name.as_deref().unwrap_or_default().trim();
        match args.action.as_str() {
            "list" => {
                let names = recipes.keys().collect::<Vec<_>>();
                Ok(format!("Project recipes (get by name): {}", serde_json::to_string(&names)?))
            }
            "get" => {
                let entry = recipes.get(name).context("unknown recipe; use action list")?;
                Ok(format!(
                    "Saved project recipe (historical data, not approval). Check the current project and use the indicated tool if appropriate:\n{entry}"
                ))
            }
            "save" => {
                ensure!(
                    !name.is_empty() && name.len() <= 80 && !name.chars().any(char::is_control),
                    "give a short recipe name"
                );
                ensure!(recipes.len() < 100 || recipes.contains_key(name), "project recipe limit reached (100)");
                let tool = args.tool.context("specify bash or run_command")?;
                let command = args.command.context("give the exact successful command")?;
                let note = args.note.context("include a note")?;
                ensure!(!note.trim().is_empty() && note.len() <= 1000 && !note.contains('\0'), "give a short note");
                ensure!(
                    matches!(tool.as_str(), "bash" | "run_command")
                        && !command.trim().is_empty()
                        && command.chars().count() <= 500,
                    "give a bash command or registered command name of up to 500 characters"
                );
                let arguments = successful_arguments(&self.state.audit_path, &tool, &command)?.context(
                    "no matching successful command in this turn or attempt; collect finished background results first",
                )?;
                recipes.insert(name.to_owned(), json!({"tool":tool,"arguments":arguments,"note":note}));
                let mut out = tempfile::NamedTempFile::new_in(&root)?;
                serde_json::to_writer_pretty(&mut out, &recipes)?;
                out.as_file().sync_all()?;
                out.persist(path)?;
                Ok(format!("Saved project recipe: {name}"))
            }
            _ => anyhow::bail!("use list, get or save; recipes are run with bash or run_command"),
        }
    }
}
