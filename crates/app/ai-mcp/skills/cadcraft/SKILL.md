---
name: cadcraft
description: Draft, inspect, script, and plot 2D/3D DXF and DWG drawings with pure-Rust CAD entities and CTB/STB plot styles in CADCraft.
license: MIT OR Apache-2.0
---

# CADCraft (`storytold/cadcraft` + `storytold/acadrust`, `ai.storyteller.cadcraft`)

## Install
- Install **CADCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`cadcraft`, `cadcraft-cli`).

## CLI (`cadcraft-cli`)
- `cadcraft-cli info <FILE> [--compact]`
- `cadcraft-cli convert <IN> <OUT> [--window x0,y0,x1,y1|--view extents|current]`
- `cadcraft-cli run [FILE...] [--metric] [--script TEXT] [--script-file F.scr] [--cmd 'id {json}'] [--save OUT.dxf] [--export OUT.png]`
- `cadcraft-cli commands [FILTER]` | `cadcraft-cli sample <bracket|floorplan> <OUT>` | `cadcraft-cli roundtrip` | `cadcraft-cli perf`

## Confined MCP (`cadcraft-cli mcp`)
- `cadcraft-cli mcp [--headless] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (16): `command_line`, `script`, `execute`, `list_commands`, `inspect_drawing`, `query_entities`, `render`, `find_text`, `new_drawing`, `open`, `save`, `cancel`, `agent_folders`, plus UI tools.

## Formats
- Pure-Rust `.dxf` (R12+) and `.dwg` (2000-2018), `.scr` command scripts, sandboxed `.lsp` CAD scripts, CTB/STB plot export to `.pdf`, `.svg`, `.png`.
