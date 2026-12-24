---
name: loopcraft
description: Sequence beats and piano-roll patterns, host SoundFont/CLAP/VST3 instruments, convert MIDI, and render stems with LoopCraft.
license: MIT OR Apache-2.0
---

# LoopCraft (`storytold/loopcraft`, `ai.storyteller.loopcraft`)

## Install
- Install **LoopCraft** (Nightly channel) via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`loopcraft`, `loopcraft-cli`).

## CLI (`loopcraft-cli`)
- `loopcraft-cli info <project|--demo>` | `loopcraft-cli commands [--json]` | `loopcraft-cli control <port>`
- `loopcraft-cli run [project] [-c 'cmd json']... [--script f.loopscript] [--save path]`
- `loopcraft-cli render <project> <-o out.wav|.flac|.mp3 | --stems folder> [--mode song|pattern] [--rate hz] [--bits 16|24|32] [--tail seconds|cut|wrap] [--normalize dBFS]`
- `loopcraft-cli convert <in.mid> <out.loopproj> [--split byTrack|byChannel|single] [--soundfont f.sf2]`
- `loopcraft-cli convert <in.loopproj> <out.mid>`

## Confined MCP (`loopcraft-cli mcp`)
- `loopcraft-cli mcp [project] [--bridge port] --automation-read-root <DIR> --automation-write-root <DIR>`
- Tools (11): `commands`, `inspect`, `execute`, `run_script`, plus 7 bridged UI tools.

## Formats
- `.loopproj`, `.loopscript`, `.sf2`, CLAP/VST3 instruments, `.mid`, `.wav`, `.flac`, `.mp3` stems.
