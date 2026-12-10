---
name: effectcraft
description: Composite motion graphics and visual effects, animate keyframes and expressions, run AI rotoscoping, and render video, EXR, or Lottie with EffectCraft.
license: MIT OR Apache-2.0
---

# EffectCraft (`storytold/effectcraft`, `ai.storyteller.effectcraft`)

## Install
- Install **EffectCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`effectcraft`, `effectcraft-cli`).

## CLI (`effectcraft-cli`)
- Global flags: `[--project F.ecproj|--demo|--empty] [--save|--save-as F.ecproj] [--gpu]`
- `effectcraft-cli info` | `effectcraft-cli commands [--filter T]` | `effectcraft-cli exec <ID> [--params JSON]` | `effectcraft-cli run <ID> <JSON>... | --commands FILE`
- `effectcraft-cli props <COMP> <LAYER>` | `effectcraft-cli get <COMP> <LAYER> <PATH> [--time S]` | `effectcraft-cli set <COMP> <LAYER> <PATH> <VAL> [--time S] [--expression EXPR]`
- `effectcraft-cli render-frame [--comp C] [--time S|--frame N] [--out F.png] [--transparent] [--template T.ectemplate [--values V.json]]`
- `effectcraft-cli render [--comp C] --out FILE [--format h264|hevc|av1|prores|webm|png|exr|gif|wav] [--start S] [--end S] [--fps N] [--channels rgb|rgba]`
- `effectcraft-cli script <FILE.jsx> | --eval JS` | `effectcraft-cli replay <SCRIPT.jsonl>` | `effectcraft-cli bench`

## Confined MCP (`effectcraft-cli mcp`)
- `effectcraft-cli mcp [--headless] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (36): `command_list`, `describe_command`, `command_run`, `batch`, `doc_inspect`, `get_project`, `get_comp`, `get_layer`, `get_property`, `set_property`, `add_keyframe`, `add_effect`, `list_effects`, `list_fonts`, `render_preview`, `render_frame`, `open_project`, `save_project`, `undo`, `redo`, `run_script`, `agent_folders`, plus UI tools.

## Formats
- `.ecproj`, `.ectemplate`, `.aep`, `.aepx`, `.lottie`, `.json`, OpenEXR, ProRes 4444, SAM 2.1 rotoscoping, 3D camera tracker.
