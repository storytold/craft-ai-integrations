---
name: materialcraft
description: Author, cook, render, and publish procedural PBR texture node graphs (.sbs/.mcraft/.mcmat/MaterialX) with MaterialCraft.
license: MIT OR Apache-2.0
---

# MaterialCraft (`storytold/materialcraft`, `ai.storyteller.materialcraft`)

## Install
- Install **MaterialCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`materialcraft`, `materialcraft-cli`).

## CLI (`materialcraft-cli`)
- `materialcraft-cli new <empty|pbr|atomics> <out.sbs> [--size px]` | `materialcraft-cli info <input>`
- `materialcraft-cli nodes [--filter T]` | `materialcraft-cli commands`
- `materialcraft-cli run <input> <cmd> [json] -o <out.sbs>` | `materialcraft-cli batch <script.json>`
- `materialcraft-cli cook <input> [--graph G] [--set k=v]... [--size px]`
- `materialcraft-cli publish <in.sbs|.mcraft> <out.mcmat> --graph G`
- `materialcraft-cli export <input> <dir> [--profile maps|materialx] [--format png|exr|tif] [--depth 8|16|32] [--normal-format opengl|directx]`
- `materialcraft-cli render <input> <out.png> [--scene material_ball|sphere|cube] [--hq]`

## Confined MCP (`materialcraft-cli mcp`)
- `materialcraft-cli mcp --headless --automation-read-root <DIR> --automation-write-root <DIR>` — headless session confined to the CLI roots (both directories must exist). Omit `--headless` only to target an enabled open window, which uses the window's own agent folders (`agent_folders`) rather than the CLI roots.
- Key tools (21): `graph_new`, `node_add`, `node_connect`, `node_param`, `package_open`, `package_save`, `bitmap_import`, `outputs_export`, `material_export`, `view_render`, `library_list`, `command_list`, `command_run`, `command_batch`, `session_inspect`, `agent_folders`.

## Formats
- `.sbs`, `.mcraft`, `.mcmat`, MaterialX `.mtlx`.
