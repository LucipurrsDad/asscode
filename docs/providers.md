# Provider setup and admission

The Rust supervisor can launch an explicitly declared, schema-constrained local intern job through the installed operator `intern` guard. The guard owns model residency, GPU admission, and unloading. The integration test uses an isolated Ollama-compatible fixture and does not change the installed model inventory.

The standalone Anthropic and OpenAI adapters, subscription admission and Linux Secret Service/KWallet integration are not implemented. Do not route jobs through paid fallback or infer quota from an installed client. Remote-provider validation requires fresh included-quota and no-overage evidence for each authorized account.

The pinned OpenCode compatibility provider sends only synthetic input to loopback inside the test namespace.
