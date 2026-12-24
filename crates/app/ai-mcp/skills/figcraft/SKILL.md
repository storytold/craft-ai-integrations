---
name: figcraft
description: Design collaborative UI systems, diff component trees, host local WebSocket collaboration, and generate framework UI code with FigCraft.
license: MIT OR Apache-2.0
---

# FigCraft (`storytold/figcraft`, `ai.storyteller.figcraft`)

## Install
- Install **FigCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`figcraft`, `figcraft-cli`, `figcraft-server`).

## CLI (`figcraft-cli` & `figcraft-server`)
- Confinement flags: `--automation-read-root <DIR> --automation-write-root <DIR>`
- `figcraft-cli info <FILE>` | `figcraft-cli diff <A> <B>` | `figcraft-cli convert <IN> <OUT> [--library PATH]`
- `figcraft-cli export <FILE> -o <OUT> [--format png|jpg|svg|webp|pdf|xml|fig|jam] [--layout flat|flutter|ios|android] [--cmyk]`
- `figcraft-cli render` | `figcraft-cli run <SCRIPT.jsonl>` | `figcraft-cli commands` | `figcraft-cli plugin publish` | `figcraft-cli connect publish`
- `figcraft-server` — WebSocket collaboration daemon on `127.0.0.1:47900` (`GET /healthz`, `links create FILE --access edit|comment|view`, `files add`).

## Confined MCP (`figcraft-cli mcp`)
- `figcraft-cli mcp --automation-read-root <DIR> --automation-write-root <DIR> [--headless] [--automation-allow-server URL]`
- Key tools (25 tools, 5 resources, 8 prompts): `create_node`, `set_properties`, `inspect_document`, `get_node`, `design_context` (CSS, React, Vue, Tailwind, Leptos, SwiftUI, Compose, Flutter), `compare_design`, `export_assets`, `component_mappings`, `sync_mappings`, `wait_for_changes`, `batch`, `open_file`, `save_file`, `export`, `agent_folders`.

## Formats
- `.figcraft`, `.fig`, `.jam`, `.xd`, `.svg`, `.pdf`, `.png`, `.webp`.
