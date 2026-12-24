---
name: designcraft
description: Lay out multi-page books and publications with RTL/Arabic/CJK shaping, GREP styles, CSV data merge, PDF/X validation, and EPUB 3 export in DesignCraft.
license: MIT OR Apache-2.0
---

# DesignCraft (`storytold/designcraft`, `ai.storyteller.designcraft`)

## Install
- Install **DesignCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`designcraft`, `designcraft-cli`).

## CLI (`designcraft-cli`)
- `designcraft-cli run [--in FILE] [--cmd ID[=JSON]]... [--export OUT] [--all-pages DIR]`
- `designcraft-cli script [FILE|-] [--in FILE] [--save OUT] [--export OUT]`
- `designcraft-cli validate-pdf <FILE.pdf> [--standard x4|x1a]`
- `designcraft-cli thumbnail <FILE> <OUT.png>` | `designcraft-cli commands [FILTER]` | `designcraft-cli describe <CMD>` | `designcraft-cli app`

## Confined MCP (`designcraft-cli mcp`)
- `designcraft-cli mcp [--headless] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (27): `new_document`, `open_document`, `save_document`, `inspect_document`, `get_story`, `set_story_text`, `place_image`, `render_page`, `export_png`, `list_commands`, `execute`, `batch`, `agent_folders`, plus UI tools.

## Formats
- Embedded `craft-indd` binary `.indd`/`.indt` to `.idml` loader, RTL/Arabic/CJK typography, GREP styles, CSV data merge, PDF/X-1a and PDF/X-4, EPUB 3, `.idml`, `.pptx`, packaged print folders.
