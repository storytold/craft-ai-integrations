---
name: notecraft
description: Manage local-first Markdown, HTML, SVG ink, math, and Mermaid notebooks and import .one/.onepkg or .jex archives with NoteCraft.
license: MIT OR Apache-2.0
---

# NoteCraft (`AlienTechSoftware/notecraft`, `com.alientechsoftware.notecraft` — Approved Community)

## Install
- Install **NoteCraft** via ArtCraft Launcher (`https://getartcraft.com`) or upstream releases at `https://github.com/AlienTechSoftware/notecraft` (`notecraft`, `notecraft-cli`).

## CLI (`notecraft-cli`)
- Global confinement flag: `--notebooks <DIR>`
- `notecraft-cli --notebooks <DIR> tree` | `notecraft-cli --notebooks <DIR> search <TEXT>...`
- `notecraft-cli --notebooks <DIR> check <NB>` | `notecraft-cli --notebooks <DIR> commands`
- `notecraft-cli --notebooks <DIR> run <ID> [k=v]...`
- `notecraft-cli --notebooks <DIR> import` (imports `.one`/`.onepkg` and `.jex` notebook archives with `--to <DIR>` and `--dry-run`)

## Confined MCP (`notecraft-cli mcp`)
- `notecraft-cli mcp --notebooks <DIR> [--connect PORT]`
- Tools (12): `tree`, `search`, `read_page`, `write_page`, `new_notebook`, `new_node`, `check`, `open`, `list_commands`, `execute`, plus 2 window tools.

## Formats
- `_node.toml` + `index.md`/`index.html`, SVG ink strokes, RaTeX math expressions, Mermaid diagrams, `.one`, `.onepkg`, `.jex`.
