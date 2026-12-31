---
name: wordcraft
description: Author, convert, validate, and render .docx/.odt/.rtf/.tex documents with RTL Arabic shaping, bibliography citations, and tagged PDF export in WordCraft.
license: MIT OR Apache-2.0
---

# WordCraft (`storytold/wordcraft`, `ai.storyteller.wordcraft`)

## Install
- Install **WordCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`wordcraft`, `wordcraft-cli`).

## CLI (`wordcraft-cli`)
- `wordcraft-cli convert <in> <out> [--markup] [--update-fields] [--strict] [--format wordml2003|flatopc]`
- `wordcraft-cli info <file>` | `wordcraft-cli text <file>` | `wordcraft-cli inspect <file>` | `wordcraft-cli validate <file> [--json]`
- `wordcraft-cli render <file> <out.png> [--page N] [--scale S]`
- `wordcraft-cli run [--file F|--template T] [--script FILE|-] [--cmd 'id={json}'] [--save OUT]`
- `wordcraft-cli commands [--json]`

## Confined MCP (`wordcraft-cli mcp`)
- `wordcraft-cli mcp --automation-read-root <DIR> --automation-write-root <DIR> [--headless]`
- Key tools (19): `new_document`, `open_document`, `save_document`, `list_documents`, `type_text`, `insert_table`, `select_text`, `get_text`, `inspect_document`, `render_page`, `list_commands`, `execute`, `batch`, `agent_folders`, plus UI tools.

## Formats
- `.docx`, `.odt`, `.rtf`, `.md`, `.html`, `.doc`, OMML/LaTeX `.tex`, RTL Arabic/Kashida, local citation bridge (`127.0.0.1:23116`), tagged `.pdf`.
