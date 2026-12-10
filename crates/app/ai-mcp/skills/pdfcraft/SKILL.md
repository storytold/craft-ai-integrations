---
name: pdfcraft
description: Inspect, edit, split, combine, OCR-scan, form-fill, sign, convert to PDF/A, and audit redactions in PDF files with PDFCraft.
license: MIT OR Apache-2.0
---

# PDFCraft (`storytold/pdfcraft`, `ai.storyteller.pdfcraft`)

## Install
- Install **PDFCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`pdfcraft`, `pdfcraft-cli`, `pdfcraft-ocr-worker`).

## CLI (`pdfcraft-cli`)
- `pdfcraft-cli info <f.pdf>` | `pdfcraft-cli text <f.pdf> [--page N]` | `pdfcraft-cli render <f.pdf> --page N [--dpi 96] --out x.png`
- `pdfcraft-cli edit <in.pdf> --out <out.pdf> [--rotate 1:90] [--delete 2] [--move 5:1] [--full]`
- `pdfcraft-cli combine` | `pdfcraft-cli extract --pages 1,3-5` | `pdfcraft-cli split` | `pdfcraft-cli check`
- `pdfcraft-cli audit <f.pdf>` — detect incomplete or overlay-only redactions.
- `pdfcraft-cli batch <paths...> --steps convert,ocr,optimize --out-dir DIR [--language en]`
- `pdfcraft-cli tools` (223 tool schemas) | `pdfcraft-cli run <tool> [k=v...] --root <DIR>`

## Confined MCP (`pdfcraft-cli mcp`)
- `pdfcraft-cli mcp --root <DIR> --compact [--headless]` (also honours `--automation-read-root <DIR> --automation-write-root <DIR>` confinement policy via root scoping)
- `--compact` exposes 17 core/discovery tools (`tool_search`, `tool_call`) plus 7 UI tools across 230 operations (`doc_*`, `page_*`, `text_*`, `form_*`, `sign_*`, `redact_*`, `ocr_*`, `accessibility_*`, `pdfa_*`).
