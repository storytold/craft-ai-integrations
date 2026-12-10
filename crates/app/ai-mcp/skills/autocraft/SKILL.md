---
name: autocraft
description: Mirror GitHub issues and pull requests into local SQLite, groom queues from the CLI, and run sandboxed workers with AutoCraft.
license: MIT OR Apache-2.0
---

# AutoCraft (`storytold/autocraft`, Node `>=24` + `pnpm` + `node:sqlite`)

## Install
- Clone `https://github.com/storytold/autocraft` and run `pnpm install` (TypeScript runs directly on Node `>=24` via `node src/cli.ts`, with no root `build` script; `autocraft-server` / `craft-auto`; local mirror `$AUTOCRAFT_DB`, default `~/.local/share/autocraft/mirror.db`).
- Build the dashboard frontend separately when needed: `pnpm -C web install && pnpm -C web build` (writes `web/dist`).

## CLI (`craft-auto`)
- `craft-auto sync` | `craft-auto sync-status` | `craft-auto repos`
- `craft-auto classify` | `craft-auto dupes` | `craft-auto prioritize` | `craft-auto groom`
- `craft-auto item` | `craft-auto ci` | `craft-auto merge-check` | `craft-auto merge` | `craft-auto pipeline` | `craft-auto runner` | `craft-auto remote`

## Daemons & Loopback HTTP MCP
- `AUTOCRAFT_LISTEN=127.0.0.1:8993 autocraft-server dash serve` — authenticated Bearer HTTP MCP endpoint (`POST /mcp`, 47 tools: `list_repos`, `list_merge_queue`, `read_item`, `search_items`, `command`, `run_skill`, `set_repo_switch`, `workspace_*`). Requires GitHub OAuth configuration via `AUTOCRAFT_SECRETS_FILE` (or `AUTOCRAFT_DEV_AUTH=1` for local dev on `127.0.0.1:8994`), an operator account (`autocraft-server access add <login> --operator`), and a Bearer token from the dashboard Connect page (`acmcp_` or `acrun_`).
- `autocraft-server worker serve [--config FILE]` — sandboxed build worker (defaults to `$AUTOCRAFT_WORKER_CONFIG`; JSON config requires `coordinatorUrl`, `keyFile`, and `workDir`, using rootless `podman` container isolation).
