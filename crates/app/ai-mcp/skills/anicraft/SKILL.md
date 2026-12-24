---
name: anicraft
description: Author 2D vector, frame-by-frame, and inverse-kinematics bone animations, inspect legacy .fla/.xfl files, and export sprites, Lottie, or HTML5 Canvas with AniCraft.
license: MIT OR Apache-2.0
---

# AniCraft (`storytold/anicraft`, `ai.storyteller.anicraft`)

## Install
- Install **AniCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`anicraft`, `anicraft-cli`). Note: CLI frame numbers are 1-based; MCP frame numbers are 0-based.

## CLI (`anicraft-cli`)
- `anicraft-cli new --out FILE.anicraft [--width W] [--height H] [--fps F]` | `anicraft-cli info <FILE>` | `anicraft-cli fla-dump <FILE.fla>` | `anicraft-cli formats` | `anicraft-cli commands`
- `anicraft-cli render <FILE> --out FRAME.png [--frame N] [--scale S]`
- `anicraft-cli render-seq <FILE> --out-dir DIR [--from N] [--to N]`
- `anicraft-cli export <FILE> --format png|png-sequence|gif|apng|webp|svg|svg-sequence|sprite-sheet|lottie|html|video --out PATH` (shorthands: `gif`, `apng`, `webp`)
- `anicraft-cli exec <FILE> <CMD> [JSON] [--save OUT]` | `anicraft-cli run <FILE> <SCRIPT.json> [--save OUT]` | `anicraft-cli guide search <WORDS>...`

## Confined MCP (`anicraft-cli mcp`)
- `anicraft-cli mcp [<FILE>] [--headless] --automation-read-root <DIR> --automation-write-root <DIR>`
- Tools (6): `anicraft_commands`, `anicraft_run` (pass `confirm: true` on `doc.new`/`doc.open`), `anicraft_run_script`, `anicraft_document`, `anicraft_render`, `agent_folders`.

## Formats
- `.anicraft`, `.fla`, `.xfl`, `.lottie`, `.svg`, `.psd`, sprite sheets, HTML5 Canvas.
