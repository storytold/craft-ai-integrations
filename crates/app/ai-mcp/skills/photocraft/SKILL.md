---
name: photocraft
description: Edit, convert, inspect, and batch-process layered raster documents, PSD/PSB files, Camera RAW images, and action droplets with PhotoCraft.
license: MIT OR Apache-2.0
---

# PhotoCraft (`storytold/photocraft`, `ai.storyteller.photocraft`)

## Install
- Install **PhotoCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`photocraft`, `photocraft-cli`).

## CLI (`photocraft-cli`)
- `photocraft-cli convert <IN> <OUT> [--in-place] [--pdf-dpi DPI] [--pdf-pages R] [--pdf-editable] [--gpu|--no-gpu] [--format EXT] [--quality 1..100] [--tiff-layers]`
- `photocraft-cli info <FILE> [--compact] [--detail]`
- `photocraft-cli run (<FILE>|--new JSON) [--cmd ID [--params JSON]]... [--out FILE]`
- `photocraft-cli batch --actions FILE.json|.pcdroplet|.atn --in DIR --out DIR [--recursive]`
- `photocraft-cli droplet` | `photocraft-cli commands [ID] [--json] [--filter TEXT]` | `photocraft-cli serve [--port PORT]`

## Confined MCP (`photocraft-cli mcp`)
- `photocraft-cli mcp [--headless] [--when-closed launch|headless|error] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (25): `session_list`, `agent_folders`, `doc_select`, `doc_close`, `doc_open`, `doc_new`, `doc_place`, `doc_replace_smart_object`, `doc_save`, `doc_export`, `doc_export_layers`, `doc_export_data_sets`, `doc_import_data_sets`, `doc_inspect`, `render_preview`, `command_list`, `command_run`, `command_batch`, `jobs_list`, `jobs_cancel`, plus UI automation (`ui_inspect`, `ui_screenshot`, `ui_pointer`, `ui_menu_invoke`, `ui_set`, `control_call`).

## Formats
- `.pcraft`, `.psd`, `.psb`, `.ora`, `.xcf`, `.kra`, `.afphoto`, `.svg`, `.pdf`, `.png`, `.jpg`, `.webp`, `.jxl`, `.exr`, `.hdr`, `.dds`, `.dpx`, Camera RAW, `.atn`, `.abr`, `.wasm` plugins.
