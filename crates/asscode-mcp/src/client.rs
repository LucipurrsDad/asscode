//! A client of AssCode's own tool server, for models without a CLI of their own (Ollama). It starts the same
//! `asscode _mcp JOB.json` the Claude and Codex CLIs start, so every call goes through the same policy, sandbox,
//! refusals and audit log; this side only relays the model's requests.
use anyhow::{Context, Result};
use rmcp::{
    ServiceExt,
    model::CallToolRequestParams,
    service::{RoleClient, RunningService},
    transport::{ConfigureCommandExt, TokioChildProcess},
};
use serde_json::Value;
use std::path::Path;

/// One tool as the server lists it.
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// What a call returned: its text, and whether the server reported it as an error (a refusal, a failed command).
#[derive(Clone, Debug)]
pub struct Reply {
    pub text: String,
    pub is_error: bool,
}

pub struct ToolClient {
    runtime: tokio::runtime::Runtime,
    service: Option<RunningService<RoleClient, ()>>,
}

impl ToolClient {
    /// Start `exe _mcp config` and complete the MCP handshake.
    pub fn connect(exe: &Path, config: &Path) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let (exe, config) = (exe.to_path_buf(), config.to_path_buf());
        let service = runtime
            .block_on(async move {
                let transport = TokioChildProcess::new(tokio::process::Command::new(&exe).configure(move |command| {
                    command.arg("_mcp").arg(&config);
                }))?;
                anyhow::Ok(().serve(transport).await?)
            })
            .context("AssCode's tool server did not start")?;
        Ok(Self { runtime, service: Some(service) })
    }

    fn service(&self) -> &RunningService<RoleClient, ()> {
        self.service.as_ref().expect("connected")
    }

    pub fn tools(&self) -> Result<Vec<Tool>> {
        let listed = self.runtime.block_on(self.service().list_all_tools())?;
        Ok(listed
            .into_iter()
            .map(|tool| Tool {
                name: tool.name.into_owned(),
                description: tool.description.map(|text| text.into_owned()).unwrap_or_default(),
                input_schema: Value::Object((*tool.input_schema).clone()),
            })
            .collect())
    }

    pub fn call(&self, name: &str, arguments: Value) -> Result<Reply> {
        let arguments = arguments.as_object().cloned().unwrap_or_default();
        let result = self
            .runtime
            .block_on(self.service().call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(arguments)));
        match result {
            Ok(result) => Ok(Reply {
                text: result
                    .content
                    .iter()
                    .filter_map(|block| block.as_text().map(|text| text.text.clone()))
                    .collect::<Vec<_>>()
                    .join("\n"),
                is_error: result.is_error == Some(true),
            }),
            // An unknown tool or bad arguments: the protocol error is the model's to read, not the end of the run.
            Err(error) => Ok(Reply { text: format!("error: {error}"), is_error: true }),
        }
    }
}

impl Drop for ToolClient {
    fn drop(&mut self) {
        if let Some(service) = self.service.take() {
            let _ = self.runtime.block_on(service.cancel());
        }
    }
}
