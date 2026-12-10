---
name: filmcraft
description: Edit non-linear video timelines, transcode media without external codecs, generate Whisper captions, and synthesize local Kokoro speech with FilmCraft.
license: MIT OR Apache-2.0
---

# FilmCraft (`storytold/filmcraft`, `ai.storyteller.filmcraft`)

## Install
- Install **FilmCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`filmcraft`, `filmcraft-cli`).

## CLI (`filmcraft-cli`)
- Global flags: `[--project p.fcproj] [--save] [--save-as p.fcproj] [--bridge 127.0.0.1:PORT] [--data-dir DIR]`
- `filmcraft-cli exec <ID> [key=val|JSON]` | `filmcraft-cli run <SCRIPT.jsonl|->`
- `filmcraft-cli commands [FILTER] [--json]` | `filmcraft-cli describe <ID>` | `filmcraft-cli inspect [project|sequence]`
- `filmcraft-cli import <FILE>...` | `filmcraft-cli probe <MEDIA>` | `filmcraft-cli bench-decode`
- `filmcraft-cli export <OUT> [--preset NAME|--list-presets] [--format h264|hevc|prores|dnxhr|apv|mjpeg|mxf-op1a|mxf-opatom|png|tiff|gif|wav|aiff|aac|mp3] [--range entire|inOut|workArea] [--start S --end S] [--gpu-rendering auto|off] [--quality 0..100]`
- `filmcraft-cli render --seconds S --out FILE.png`

## Confined MCP (`filmcraft-cli mcp`)
- `filmcraft-cli mcp [--headless] [--when-closed launch|headless|error] [--project p.fcproj] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (18): `command_list`, `command_run`, `command_batch`, `doc_inspect`, `project_inspect`, `sequence_inspect`, `media_import`, `render_preview`, `render_frame`, `agent_folders`, plus UI tools.

## Formats
- `.fcproj`, `.fcpxml`, `.otio`, `.edl`, `.aaf`, `.omf`, `.srt`, `.vtt`, `.scc`, Whisper ASR (`craft-asr`), Kokoro-82M TTS (`filmcraft-tts`).
