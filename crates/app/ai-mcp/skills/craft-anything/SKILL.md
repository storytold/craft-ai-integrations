---
name: craft-anything
description: Triage binaries and archives, inspect formats and control-flow graphs, record clean-room evidence, and orchestrate target rebuilds with Craft Anything.
license: MIT OR Apache-2.0
---

# Craft Anything (`storytold/craft-anything`, `ai.storyteller.craft-anything`)

## Install
- Install **Craft Anything** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`craft-anything`, `craft-anything-cli`).

## CLI (`craft-anything-cli`)
- Global flags: `--json`, `--project DIR.cany`, `--allow-run`, `--clean-room`
- `craft-anything-cli triage <PATH>` | `craft-anything-cli report [PATH] [--html] [--out FILE]`
- `craft-anything-cli commands` | `craft-anything-cli capabilities` | `craft-anything-cli setup` | `craft-anything-cli doctor`
- `craft-anything-cli rebuild <TARGET> <REQUEST> [--projects-dir DIR] [--build-with rust|godot] [--rounds N] [--unattended]`
- `craft-anything-cli chat <QUESTION> [--target PATH]` | `craft-anything-cli ai <list|detect|add|models|test>`

## Confined MCP (`craft-anything-cli mcp`)
- `craft-anything-cli mcp --restricted --automation-read-root <DIR> --automation-write-root <DIR> [--all-tools]`
- Default progressive surface (39 tools; 315 across 17 toolsets with `--all-tools`): `triage`, `detect_format`, `disassemble`, `decompile`, `xrefs`, `cfg`, `extract_archive`, `sqlite_inspect`, `evidence_record`, `list_toolsets`, `enable_toolset`.
