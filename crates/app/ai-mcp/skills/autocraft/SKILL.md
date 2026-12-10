---
name: autocraft
description: Mirror GitHub issues and pull requests into local SQLite, groom queues from the CLI, and run sandboxed workers with AutoCraft.
license: MIT OR Apache-2.0
---

# AutoCraft (`storytold/autocraft`, Node `>=24` + `pnpm` + `node:sqlite`)

## Install
- Clone `https://github.com/storytold/autocraft` and build with `pnpm install && pnpm build` (`autocraft-server` / `craft-auto`; local mirror `$AUTOCRAFT_DB`, default `~/.local/share/autocraft/mirror.db`).

## CLI (`craft-auto`)
- `craft-auto sync` | `craft-auto sync-status` | `craft-auto repos`
- `craft-auto classify` | `craft-auto dupes` | `craft-auto prioritize` | `craft-auto groom`
- `craft-auto item` | `craft-auto ci` | `craft-auto merge-check` | `craft-auto merge` | `craft-auto pipeline` | `craft-auto runner` | `craft-auto remote`

## Daemons & Loopback HTTP MCP
- `AUTOCRAFT_LISTEN=127.0.0.1:8993 autocraft-server dash` — authenticated Bearer HTTP MCP endpoint (`POST /mcp`, 47 tools: `list_repos`, `list_merge_queue`, `read_item`, `search_items`, `command`, `run_skill`, `set_repo_switch`, `workspace_*`).
- `autocraft-server worker` (`127.0.0.1:8981`, `bwrap` or Podman sandbox isolation).
