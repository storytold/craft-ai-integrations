---
name: vectorcraft
description: Create, convert, and batch-edit vector illustrations, multi-artboard layouts, boolean paths, and SVG/AI/PDF/DXF assets with VectorCraft.
license: MIT OR Apache-2.0
---

# VectorCraft (`storytold/vectorcraft`, `ai.storyteller.vectorcraft`)

## Install
- Install **VectorCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`vectorcraft`, `vectorcraft-cli`, `vectorcraft-plugin-worker`).

## CLI (`vectorcraft-cli`)
- `vectorcraft-cli convert <IN> <OUT> [--scale N] [--ppi N] [--artboard I|--range R] [--outline-text]`
- `vectorcraft-cli run [--in FILE] [--cmd ID [--params JSON] | --commands FILE]... [--export FILE]...`
- `vectorcraft-cli commands` (~1,430 engine commands) | `vectorcraft-cli info <FILE>`
- `vectorcraft-cli thumbnail [--size 256] <IN> <OUT>` | `vectorcraft-cli bench` | `vectorcraft-cli perf`

## Confined MCP (`vectorcraft-cli mcp`)
- `vectorcraft-cli mcp [--headless] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (34 tools, 8 resources, 8 prompts): `draw_path`, `draw_shape`, `set_paint`, `add_text`, `text_wrap`, `apply_effect`, `pathfinder`, `transform`, `create_graph`, `open_file`, `save_file`, `export`, `render_preview`, `command_list`, `command_run`, `command_batch` (`$0.id`/`$last.id` result references), `doc_inspect`, `agent_folders`, plus UI tools.

## Formats
- `.vectorcraft`, `.svg`, `.svgz`, `.ai`, `.pdf` (including PDF/X), `.eps`, `.dxf`, `.dwg`, `.cdr`, `.psd`, `.gltf`, `.usdz`, `.obj`.
