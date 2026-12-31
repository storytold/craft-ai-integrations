---
name: texturecraft
description: Bake mesh maps, paint 3D PBR materials across UV and 3D viewports, and export game/DCC texture sets with TextureCraft.
license: MIT OR Apache-2.0
---

# TextureCraft (`storytold/texturecraft`, `ai.storyteller.texturecraft`)

## Install
- Install **TextureCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`texturecraft`, `texturecraft-cli`).

## CLI (`texturecraft-cli`)
- `texturecraft-cli new <INPUT|builtin:sphere> <OUT.tcraft> [--resolution PX]` | `texturecraft-cli info <INPUT>`
- `texturecraft-cli bake <INPUT> -o <OUT.tcraft> [--resolution PX] [--maps ao,curvature,normal,world_space_normal,position,thickness,id,height,bent_normal,opacity]`
- `texturecraft-cli export <INPUT> <DIR> [--preset glTF|USD] [--format png|exr|psd] [--size PX]`
- `texturecraft-cli render <INPUT> <OUT.png> [--size WxH] [--view 3d|2d|uv] [--samples N]`
- `texturecraft-cli run` | `texturecraft-cli batch <SCRIPT.json>` | `texturecraft-cli commands` | `texturecraft-cli serve [--port P]`

## Confined MCP (`texturecraft-cli mcp`)
- `texturecraft-cli mcp [--headless] --read-root <DIR> --write-root <DIR>`
- Key tools (23): `project_new`, `project_open`, `project_save`, `mesh_import`, `mesh_reimport`, `mesh_export`, `bake_mesh_add`, `bake`, `paint_stroke`, `material_load`, `material_save`, `textures_export`, `viewport_render`, `command_list`, `command_run`, `command_batch`, `session_inspect`, `agent_folders`.

## Formats
- `.tcraft`, `.tcmat`, MaterialX `.mtlx`, `.glb`, `.gltf`, `.fbx`, `.usd`, `.abc`, `.obj`.
