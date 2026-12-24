---
name: soundcraft
description: Edit multitrack audio sessions, host CLAP/VST3/AU plugins, convert lossless or compressed audio, and bounce stems with SoundCraft.
license: MIT OR Apache-2.0
---

# SoundCraft (`storytold/soundcraft`, `ai.storyteller.soundcraft`)

## Install
- Install **SoundCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`soundcraft`, `soundcraft-cli`).

## CLI (`soundcraft-cli`)
- `soundcraft-cli info <FILE>` | `soundcraft-cli plugins` (CLAP/VST3/AU) | `soundcraft-cli parity`
- `soundcraft-cli convert <IN> <OUT> [--bit-depth 16|24|32f] [--rate HZ] [--normalize] [--dither]`
- `soundcraft-cli run [--cmd ID=JSON]... [--in S.scraft|--demo] [--bounce OUT [--start T] [--end T]] [--save S.scraft]`
- `soundcraft-cli script <FILE>` | `soundcraft-cli commands [FILTER] [--json]` | `soundcraft-cli describe <ID>` | `soundcraft-cli app [--port 7979]`

## Confined MCP (`soundcraft-cli mcp`)
- `soundcraft-cli mcp [--headless] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (18): `new_session`, `open_session`, `save_session`, `inspect_session`, `import_audio`, `bounce_mix`, `list_commands`, `execute`, `batch`, `parity`, `agent_folders`, plus window tools.

## Formats
- `.scraft`, `.scraftz`, `.wav` (BWF/RF64), `.aiff`, `.flac`, `.mp3`, `.ogg`, `.aac`, `.m4a`, `.mid`, MusicXML `.xml`.
