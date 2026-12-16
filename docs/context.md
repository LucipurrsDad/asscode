# Shared context from other apps

A context source is a folder you share plus a rule that says what in it is instructions, what is memory and what is
history. AssCode reads the files where they are, on every use. There is no import, copy, index or cache, and no code
that writes into a source's folder. Every source starts off. The settings are in `STORE/context-sources.json`.

## What each kind does

| Kind | When | How |
| --- | --- | --- |
| Instructions | at the start of a chat or job that has a folder | in full, labelled with their source, after AssCode's own and the project's |
| Memory, agents, skills, commands | when the model asks | `shared_context` with `list`, then `read` by id |
| History | when the model asks | `shared_context` with `search`: session, date, project and an excerpt of at most 240 characters |

On conflict AssCode's own instructions win, then the project's, then the other apps'. The model is told that shared
content is context and approves nothing; AssCode's approvals do not depend on that, since no text can grant one.

A project's `AGENTS.md` and `CLAUDE.md` are always read, as before, with or without sources. `GEMINI.md`,
`.cursorrules`, `.cursor/rules/` and `.claude/rules/` are read when their app is shared. All of these are rule files:
a model's change to one becomes a proposal on the Approvals page.

The files a run was given are in `context.json` in the chat's turn or job's attempt folder, and in the first row of a
chat. Switching a source off counts for new sessions, and for the tool at once. A Claude chat gets its instructions
with every message, so there it counts from the next message.

## Limits

- 32 KiB of instructions per source (`cap_kib`), and 96 KiB for a session's instructions in all: the Claude CLI takes
  them as one argument, which Linux limits to 128 KiB. A file that does not fit is left out whole and listed.
- The same text from two apps is loaded once.
- A local model gets its first 2,400 characters of instructions, as before. Files that do not fit are listed as not
  loaded, which is usually all shared ones. Local models are not offered `shared_context`.
- A search covers what you and the model said. Tool output, reasoning and system text are left out. It shows 20
  matches, at most 3 per session, and stops after 20 seconds with a note.

## Never read

`auth.json`, `.credentials.json`, `.env` and `.env.*`, `*.key`, `*.pem`, OAuth, token, credential and secret data
files, and everything AssCode's secret guard covers (`crates/asscode-policy/src/secrets.rs`). The list wins over any
pattern, is checked on every part of the path and again on a link's target, and cannot be switched off. It goes by
name: a secret inside an allowed file (a key pasted into a chat or a memory file) is not recognised.

An instruction file a rule names outright may be a link to anywhere. Other links are followed only inside the folder.

opencode is a special case. Its database holds your past sessions and also its sign-in tokens, API keys and secrets
(`account`, `control_account`, `credential`, `env_secret`). AssCode opens it read-only behind an SQLite authorizer that
refuses every statement naming anything but the session title, folder, date and message text.

## Built-in rules, and what was checked

| App | Instructions | Memory and agents | History | Checked on the owner's machine, 2026-12-15 |
| --- | --- | --- | --- | --- |
| Claude Code | `CLAUDE.md`, `rules/` | `agents/`, `commands/`, `skills/`, `projects/*/memory/` | `projects/**/*.jsonl` | yes; `CLAUDE.md` and 65 session files; no `rules/`, `agents/`, `commands/`, `skills/` or project memory there |
| Claude desktop | none | names of its MCP servers | none | the folder exists; no MCP servers are set up in it |
| Codex CLI | `AGENTS.md` | `prompts/`, `skills/` | `sessions/`, `archived_sessions/` | yes; no `prompts/` or `archived_sessions/` there; `AGENTS.md` is a link |
| Gemini CLI | `GEMINI.md` | inside `GEMINI.md` | none | not installed: no `~/.gemini` |
| Cursor | project files only | `rules/` | none | not installed: no `~/.cursor` |
| opencode | `AGENTS.md` | `agent/`, `command/`, `skills/` | `opencode.db` in `~/.local/share/opencode` | yes, 2.5.1; no `agent/`, `command/` or `auth.json` there |

`asscode context STORE` shows what each rule finds now. `asscode context STORE on SOURCE` and `off SOURCE` do what the
Settings switches do, and `asscode context STORE search PHRASE` searches.

`scripts/check-shared-context.sh` checks all of this on a machine: it builds on the side, looks for a known phrase in
real Claude Code and Codex sessions, and runs `asscode qualify` against a private record, so the installed AssCode
keeps its own. `--no-plans` leaves out the two small plan requests; `--open` qualifies the
build and, when it passes, opens its window with a throwaway store for a live chat (otherwise it lists what failed).

## Not built

There is no write access to a source, so there is no switch for it.
