---
name: solidcraft
description: Model, measure, section-render, and export parametric 3D B-rep CAD solids (.sc/.step/.stl/.3mf/.usd/.urdf) with SolidCraft.
license: MIT OR Apache-2.0
---

# SolidCraft (`tangency-labs/solidcraft`, `io.tangencylabs.solidcraft` — Approved Community)

## Install
- Install **SolidCraft** via ArtCraft Launcher (`https://getartcraft.com`) or upstream releases at `https://github.com/tangency-labs/solidcraft` (`solidcraft`, `solidcraft-cli`).

## CLI (`solidcraft-cli`)
- `solidcraft-cli run <script.json|design.sc|part.step> [--out FILE] [--param NAME=EXPR]`
- `solidcraft-cli eval` | `solidcraft-cli exec [--in FILE] [--save FILE] <cmd> [json]` | `solidcraft-cli check`
- `solidcraft-cli snapshot <design> --out shot.png [--view iso|front|top] [--section z=27]`
- `solidcraft-cli render <design> --out img.png [--samples N] [--tone-map aces_fitted]`
- `solidcraft-cli commands [FILTER] [--schemas]`

## Confined MCP (`solidcraft-cli mcp`)
- `solidcraft-cli mcp [--headless] --allow-path <DIR> [--all-tools]` (or `solidcraft-cli mcp setup`)
- Progressive tools (9 core; 35 with `--all-tools`): `find_commands`, `call_command`, `batch`, `inspect_design`, `measure`, `body_topology`, `screenshot`, `pending`, `skill_reference`.

## Formats
- `.sc`, `.scdwg`, `.step`, `.stp`, `.iges`, `.stl`, `.3mf`, `.obj`, `.dxf`, `.FCStd`, `.3dm`, `.gltf`, `.glb`, `.usd`, `.urdf`, `.pdf`.
