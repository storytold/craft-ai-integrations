---
name: lightcraft
description: Develop Camera RAW photo catalogues, run AI Bayer denoise and SAM 3 masking, and merge HDR or panorama brackets with LightCraft.
license: MIT OR Apache-2.0
---

# LightCraft (`storytold/lightcraft`, `ai.storyteller.lightcraft`)

## Install
- Install **LightCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`lightcraft`, `lightcraft-cli`).

## CLI (`lightcraft-cli`)
- `lightcraft-cli render <IN> -o <OUT> [--set CONTROL=VAL]... [--settings FILE.json|.lcpreset|.xmp] [--preset ID] [--size N] [--quality 1..100]`
- `lightcraft-cli run [--library DIR] [--import PATH]... [--script FILE|-] [COMMAND JSON...]`
- `lightcraft-cli merge hdr|panorama|hdr-panorama|hdr-batch [--deghost none|low|medium|high] [--projection auto|spherical|cylindrical|perspective] [--auto-crop] <FILES...>`
- `lightcraft-cli denoise-serve [--model ID] [--listen 127.0.0.1:7990] [--token-env LIGHTCRAFT_DENOISE_TOKEN] [--run-on auto|gpu|cpu]`
- `lightcraft-cli snapshot` | `lightcraft-cli commands [--json]` | `lightcraft-cli controls [--json]` | `lightcraft-cli calibrate` | `lightcraft-cli bench-cull`

## Confined MCP (`lightcraft-cli mcp`)
- `lightcraft-cli mcp [--headless] --automation-read-root <DIR> --automation-write-root <DIR> [--library DIR] [--command-tools] [--compact]`
- Key tools (26): `import`, `query_photos`, `select_photos`, `list_controls`, `get_develop`, `set_develop`, `apply_preset`, `crop`, `render_photo`, `export`, `render_preview`, `doc_inspect`, `command_list`, `command_run`, `command_batch`, `agent_folders`, plus UI tools.

## Formats
- `.dng`, `.cr3`, `.arw`, `.nef`, `.raf`, `.rw2`, `.orf`, `.pef`, `.xmp`, `.lcpreset`, `.lrcat` catalogue import, ISO 21496-1 HDR gain maps, `.avif`, `.jxl`.
