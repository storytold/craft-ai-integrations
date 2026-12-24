---
name: autocraft
description: Mirror GitHub issues and pull requests into local SQLite, groom queues from the CLI, and run sandboxed workers with AutoCraft.
license: MIT OR Apache-2.0
---

# AutoCraft (`storytold/autocraft`, Node `>=24` + `pnpm` + `node:sqlite`)

## Install
- Clone `https://github.com/storytold/autocraft` and run `pnpm install`. Invoke commands directly from the checkout with `node src/cli.ts <command>`, or run `pnpm link --global` to put `craft-auto` and `autocraft-server` on `PATH` (TypeScript runs on Node `>=24` with no root `build` script; local mirror `$AUTOCRAFT_DB`, default `~/.local/share/autocraft/mirror.db`).
- Build the dashboard frontend separately when needed: `pnpm -C web install && pnpm -C web build` (writes `web/dist`).

## CLI (`node src/cli.ts` / `craft-auto`)
- `node src/cli.ts sync` | `node src/cli.ts sync-status` | `node src/cli.ts repos`
- `node src/cli.ts classify` | `node src/cli.ts dupes` | `node src/cli.ts prioritize` | `node src/cli.ts groom`
- `node src/cli.ts item` | `node src/cli.ts ci` | `node src/cli.ts merge-check` | `node src/cli.ts merge` | `node src/cli.ts pipeline` | `node src/cli.ts runner` | `node src/cli.ts remote`

## Daemons & Loopback HTTP MCP
- `AUTOCRAFT_BASE_URL=https://<host> AUTOCRAFT_SECRETS_FILE=<path> AUTOCRAFT_LISTEN=127.0.0.1:8993 AUTOCRAFT_TRUST_PROXY=1 node src/cli.ts dash serve` (or `autocraft-server dash serve` when linked) — authenticated Bearer HTTP MCP endpoint (`POST /mcp`, 47 tools: `list_repos`, `list_merge_queue`, `read_item`, `search_items`, `command`, `run_skill`, `set_repo_switch`, `workspace_*`). The server speaks plain HTTP on `127.0.0.1:8993`, so place an HTTPS reverse proxy in front to forward `AUTOCRAFT_BASE_URL` (public origin, no path) to `127.0.0.1:8993` and set `AUTOCRAFT_TRUST_PROXY` to the trusted proxy chain length appending `X-Forwarded-For` (`1` behind one proxy; default `0` uses the socket address). Requires GitHub OAuth callback `<AUTOCRAFT_BASE_URL>/auth/callback`, `AUTOCRAFT_SECRETS_FILE` (mode `0600` JSON with `github_client_id`, `github_client_secret`, and `session_key` of `>=32` characters), an operator account (`node src/cli.ts access add <login> --operator`), and a Bearer token from the dashboard Connect page (`acmcp_` or `acrun_`).
- `AUTOCRAFT_DEV_AUTH=1 node src/cli.ts dash serve` (or `AUTOCRAFT_DEV_AUTH=1 autocraft-server dash serve`) — local dev dashboard + `POST /mcp` on `127.0.0.1:8994` with fake sign-in (no `AUTOCRAFT_SECRETS_FILE` or `AUTOCRAFT_BASE_URL` required; omit `AUTOCRAFT_LISTEN=127.0.0.1:8993`).
- `node src/cli.ts worker serve [--config FILE]` — sandboxed build worker (defaults to `$AUTOCRAFT_WORKER_CONFIG`; JSON config requires `coordinatorUrl`, `keyFile`, and `workDir`, using rootless `podman` container isolation).
