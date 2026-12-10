---
name: craft-ai-mcp
description: Connect AI agents to installed Craft apps through the unified 4-tool craft-ai-mcp stdio gateway and ArtCraft/mcp/apps.json consent switch.
license: MIT OR Apache-2.0
---

# Craft AI MCP (`storytold/craft-ai-integrations`, `crates/app/ai-mcp`)

## Install
- Bundled with **ArtCraft Launcher** (`https://getartcraft.com`) under Settings -> Experimental features -> **AI agents (MCP)**, or build from source with `cargo build -p craft-ai-mcp --release`.

## CLI & Client Configuration
- Start the stdio server:
  `craft-ai-mcp --stdio`
- Standard MCP client entry:
  `{"mcpServers": {"ArtCraft": {"command": "/path/to/craft-ai-mcp", "args": ["--stdio"]}}}`

## Four Gateway Tools (1,607 bytes)
- `craft_list_apps {}` — list consented apps from `ArtCraft/mcp/apps.json` without starting child processes.
- `craft_find_tools {"query": "...", "app": "optional-id", "limit": 20}` — rank matching tools across one or all apps; falls back to engine command runners such as `command_list` and `command_run`.
- `craft_describe_tool {"app": "<id>", "tool": "<name>"}` — return full JSON input schema for one tool.
- `craft_call_tool {"app": "<id>", "tool": "<name>", "arguments": {}, "timeoutSeconds": 600}` — invoke the tool on the app's child MCP server and return text, image, or `isError` output unchanged.

## Consent & Storage
- Consent file: `ArtCraft/mcp/apps.json` inside the per-user configuration directory (or `$CRAFT_MCP_DIR`). Turning off *Let AI agents use Craft apps* removes `apps.json` and stops running app servers.
