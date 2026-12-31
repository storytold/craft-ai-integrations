# The MCP gateway to the Craft apps (`craft-ai-mcp`)

One MCP server through which an agent (Claude Desktop, Claude Code, Cursor, LM Studio, ...)
reaches every installed Craft app.

Each Craft app's CLI already serves MCP (`<app>-cli mcp`). Registering every app separately means
one client entry per app, and each lists all of its tools up front: PhotoCraft alone lists 26 tools,
33,082 bytes of definitions. The gateway is one entry with four tools (1,607 bytes; both the `tools`
array of `tools/list` as compact JSON, measured 2026-11-13):

| Tool | What it does |
|---|---|
| `craft_list_apps` | The apps available here; starts nothing. |
| `craft_find_tools` | Tools matching a few words (name and one-line summary, no schemas), in one app or all. With no match it names the tools that list or run an app's own engine commands (PhotoCraft's `command_list` and `command_run`). |
| `craft_describe_tool` | One tool's full definition with its input schema. |
| `craft_call_tool` | Runs one tool and returns the app's own result unchanged (text, images, `isError`). |

Tracked in #195 (EPIC-MCP-GATEWAY).

## How it works

- **On demand.** An app's MCP server is started the first time an agent needs that app (no console
  window on Windows) and kept for the life of the gateway. Its tool list is read once, and again
  after the app sends `notifications/tools/list_changed`, stops or is replaced.
- **Bounded.** Messages from an app are capped at 64 MiB per line and wait in a bounded queue;
  writes to it go through their own bounded queue. A start, a listing and a call each have a
  deadline (60 s, 30 s, and 600 s by default for a call, at most 3600 s). An app that misses one is
  dropped and started again on the next call; a call is never sent twice.
- **In parallel.** Requests from the client are answered in parallel (up to 16), and a search over
  all apps starts them at once. A call holds only its app's connection: `ping`, `craft_list_apps`
  (which shows the app as `busy`), searching and describing tools answer at once from the tool list
  read before it; a second call to the same app waits for the first.
- **The switch, at every step.** A call that waited for its app while agents were turned off never
  starts; one that was running finishes, then the app's server is stopped. A call that passes its
  deadline stops the app's server too (in a session without a window, unsaved work goes with it),
  and `craft_call_tool` is marked `destructiveHint`, so clients can ask before running it.
- **Requests from an app.** `ping` gets an empty result; anything else (sampling, roots) is
  answered as not supported.

## Which apps

The ArtCraft Launcher writes the installed apps into `ArtCraft/mcp/apps.json` in the per-user
local configuration folder (`%LOCALAPPDATA%\ArtCraft\mcp` on Windows, beside the AI layer's
`ArtCraft/ai`; `CRAFT_MCP_DIR` moves it):

```json
{ "version": 1, "apps": [
  { "id": "photocraft", "name": "PhotoCraft",
    "command": "C:/Program Files/PhotoCraft/photocraft-cli.exe",
    "args": ["mcp",
      "--automation-read-root", "C:/Users/Ana/Documents/ArtCraft/Agents/PhotoCraft",
      "--automation-write-root", "C:/Users/Ana/Documents/ArtCraft/Agents/PhotoCraft"] } ] }
```

`command` must be an absolute path. For Flatpak rows, `command` is the absolute path to the
`flatpak` executable and `args` starts with `run`. The gateway passes `args` unchanged.
When omitted, `args` defaults to `["mcp"]`. An explicit `[]` stays empty.
Rows with a bad id, a relative command or a repeated id are left out, and `craft_list_apps` says why.
Without the file the gateway offers no app: agents are turned off. The gateway keeps the rows it
reads at startup. The MCP client only needs to restart a running gateway to pick up added,
removed, or changed rows.

The format is read and written in one place, the crate `craft-ai-agents` (`crates/app/ai-agents`):
the launcher writes the list with it, the gateway reads it with it, and each app asks it whether
the person lets agents use that app (`craft_ai_agents::allowed("photocraft")`). Nobody else parses
the file.

An app's `mcp` command requires both `--automation-read-root` (agents may open files from it) and
`--automation-write-root` (agents may save files to it). Each must name an existing folder, and both may name the same folder. The app checks them; the gateway
neither checks nor adds them. The launcher (since storytold/craft-launcher#2303) makes one
folder for both, `Documents/ArtCraft/Agents/<App>` unless the person chose another one, and writes
the two options after `mcp` in every row. Its row for a Flatpak app runs `flatpak run`, with
`--filesystem=<folder>` among the options. Rows from an older launcher lack the folders until the
updated launcher writes the list again.

The suite's rule for the command: it works in the app's open window when the app is running and
accepts agents, and otherwise in a session without a window; `--headless` forces the latter.

The file is also the person's consent, for the apps as well as the gateway: the launcher writes it
only while Settings › AI agents › *Let AI agents use Craft apps* is on, and removes it when that is
turned off. The gateway asks for it before every tool call: while it is gone, every tool answers
that agents are turned off, and the app servers the gateway started are stopped. It is the only
switch: an app accepts agents into its open window while the file names it (and the `AI-MCP` flag
is on), and has no switch of its own (PhotoCraft since storytold/photocraft#13396). The file holds no port and no token: each app's CLI finds its own
app's connection, so tokens never pass through the gateway or the client's configuration.

## Running it

```sh
craft-ai-mcp --stdio
```

That is the only mode: MCP over stdin and stdout, the way desktop clients start a local server.
There is no network listener, so nothing else on the computer can reach it. A client entry looks
like this (the launcher writes it, see below):

```json
{ "mcpServers": { "ArtCraft": { "command": "C:/.../craft-ai-mcp.exe", "args": ["--stdio"] } } }
```

The command line is also a library function, `craft_ai_mcp::cli::main(args)`: the ArtCraft
Launcher builds its own `craft-ai-mcp` binary with it and ships it beside itself.

## The launcher

Settings › Experimental features › **AI agents (MCP)** (the `AI-MCP` flag, `craft-flags`) shows
Settings › **AI agents**: one switch that writes `apps.json` and copies `craft-ai-mcp` into
`ArtCraft/mcp/bin`, and one Add / Remove button per MCP client found on the computer. See
storytold/craft-launcher#1432.

## Modules

| Module | What it does |
|---|---|
| `apps/registry.rs` | Which apps: the launcher's `apps.json` through `craft-ai-agents`; whether agents are still turned on. |
| `apps/child.rs` | An MCP client for one app's `<app>-cli mcp`, with deadlines, queues and line caps. |
| `apps/mod.rs` | The hub: starts an app on first use, keeps its tool list. |
| `apps/search.rs` | Ranking an app's tools against a few words. |
| `apps/tools.rs` | The four tools: definitions and calls. |
| `mcp.rs` | MCP's JSON-RPC methods: `initialize`, `ping`, `tools/list`, `tools/call`. |
| `stdio.rs` | One JSON-RPC message per line on stdin and stdout (lines capped at 96 MiB). |
| `cli.rs` | The command line, `craft_ai_mcp::cli::main`. |

## Dependencies

`serde`, `serde_json` and `dirs`. None of the AI layer's crates: the gateway only forwards to the
apps' own MCP servers, and each app's AI features stay behind that app's own tools.

## Testing

- `cargo test -p craft-ai-mcp`: the gateway against in-process fake app servers (handshake, paging,
  log lines on stdout, requests from the app, error replies, a silent or exiting app, a failed
  write, a restart, a changed tool list, bad arguments), the JSON-RPC methods and the stdio loop.
- Deliberate-bug checks: `python tools/mutation/mutation_check.py mg`.
- By hand: put an `apps.json` in a folder, set `CRAFT_MCP_DIR` to it, and send JSON-RPC lines to
  `craft-ai-mcp --stdio`.

## Agent skills (`SKILL.md`)

Portable `SKILL.md` guides for `craft-ai-mcp --stdio` and the permissive Craft app CLIs live in
[`crates/app/ai-mcp/skills/`](../crates/app/ai-mcp/skills/README.md), starting at
[`artcraft-suite/SKILL.md`](../crates/app/ai-mcp/skills/artcraft-suite/SKILL.md).
