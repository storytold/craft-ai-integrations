---
name: stencilcraft
description: Trace raster artwork into cut paths, apply kerf and sheet nesting, export SVG/DXF/G-code, and drive vinyl, laser, or CNC cutters with StencilCraft.
license: MIT OR Apache-2.0
---

# StencilCraft (`storytold/stencilcraft`, `ai.storyteller.stencilcraft`)

## Install
- Install **StencilCraft** (Nightly channel) via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`stencilcraft`, `stencilcraft-cli`).

## CLI (`stencilcraft-cli`)
- `stencilcraft-cli import --in F --out DOC.stencilcraft [--fit-page WxH]` | `stencilcraft-cli import-svg`
- `stencilcraft-cli trace --in IMG --out DOC.stencilcraft [--threshold PCT] [--remove-background TOL]` | `stencilcraft-cli trace-image`
- `stencilcraft-cli run --in F [--apply-kerf MM] [--tile-sheet WxH] [--feed MM_MIN] [--power S] --export OUT.svg|.dxf|.gcode|.pdf|.png`
- `stencilcraft-cli cut --in F [--machine ID] [--media PRESET] [--force N] [--speed N] [--mirror] [--weld] [--out FILE]`
- `stencilcraft-cli tile-preview` | `stencilcraft-cli print-cut` | `stencilcraft-cli machines [--json]` | `stencilcraft-cli devices` | `stencilcraft-cli make-starter`

## Confined MCP (`stencilcraft-cli mcp`)
- `stencilcraft-cli mcp [--control PORT] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (121): 17 core (`doc_open`, `doc_save`, `doc_summary`, `kerf_apply`, `tile_run`, `export_svg`, `export_dxf`, `export_gcode`, `machines_list`, `machine_dry_run`) plus 104 `path_*`, `shape_pathfinder`, `generate_*`, `production_*` tools.

## Formats
- `.stencilcraft`, `.studio`, `.studio3`, `.svg`, `.dxf`, `.gcode`, `GP-GL`, `HP-GL`, `DMPL`.
