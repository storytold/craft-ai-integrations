---
name: deckcraft
description: Build, convert, inspect, and render OOXML slide decks (.pptx/.deckcraft) and multi-slide PDF handouts with DeckCraft.
license: MIT OR Apache-2.0
---

# DeckCraft (`storytold/deckcraft`, `ai.storyteller.deckcraft`)

## Install
- Install **DeckCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`deckcraft`, `deckcraft-cli`). Slide indices are 0-based.

## CLI (`deckcraft-cli`)
- `deckcraft-cli info <FILE>` | `deckcraft-cli convert <IN> <OUT>` | `deckcraft-cli commands [FILTER]` | `deckcraft-cli describe <CMD>`
- `deckcraft-cli render <FILE> [--slide N|--all] [--scale S] [--transparent] <OUT>`
- `deckcraft-cli render-transition <FILE> --slide N --t T <OUT.png>`
- `deckcraft-cli run [--in FILE] [--cmd CMD[=PARAMS] | --cmd-file FILE]... [--save OUT] [--export OUT]`
- `deckcraft-cli app [--port 7979] <CMD>` | `deckcraft-cli bench` | `deckcraft-cli links`

## Confined MCP (`deckcraft-cli mcp`)
- `deckcraft-cli mcp [--headless] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (26): `new_presentation`, `open_presentation`, `save_presentation`, `export`, `inspect_document`, `inspect_slide`, `render_slide`, `add_slide`, `go_to_slide`, `add_shape`, `add_text_box`, `set_text`, `insert_picture`, `insert_table`, `insert_chart`, `list_commands`, `run_command`, `batch`, `agent_folders`, plus UI tools.

## Formats
- Pure-Rust OOXML `.deckcraft` and `.pptx` read/write; `.potx`, `.ppsx`, `.ppt`, `.pot`, `.pps` read; searchable 1/2/3/4/6/9-up `.pdf` handouts, `.png`, `.jpg`, `.gif`, `.md`.
