---
name: gridcraft
description: Evaluate 450+ dynamic-array formulas, DAX models, PivotTables, sandboxed Python cells, and .xlsx/.xlsb/.ods/.csv workbooks with GridCraft.
license: MIT OR Apache-2.0
---

# GridCraft (`storytold/gridcraft`, `ai.storyteller.gridcraft`)

## Install
- Install **GridCraft** via ArtCraft Launcher (`https://getartcraft.com`) or platform packages (`gridcraft`, `gridcraft-cli`).

## CLI (`gridcraft-cli`)
- `gridcraft-cli info <file> [--json]` | `gridcraft-cli convert <in> <out> [--sheet NAME]`
- `gridcraft-cli eval <formula> [--in FILE] [--sheet S] [--cell A1]`
- `gridcraft-cli cat <file> [--range A1:D20] [--formulas] [--csv]`
- `gridcraft-cli check <paths...> [--tolerance 1e-9]` | `gridcraft-cli sandbox-check`
- `gridcraft-cli run [--in FILE] [--cmd 'id={json}']... [--out FILE]`
- `gridcraft-cli commands` | `gridcraft-cli functions [--search X]`

## Confined MCP (`gridcraft-cli mcp`)
- `gridcraft-cli mcp [--headless] --automation-read-root <DIR> --automation-write-root <DIR>`
- Key tools (23): `new_workbook`, `open_workbook`, `save_workbook`, `inspect_workbook`, `read_range`, `write_range`, `set_cell`, `get_cell`, `evaluate_formula`, `format_range`, `create_table`, `insert_chart` (17 chart types), `sort_range`, `filter`, `list_commands`, `list_functions`, `execute_command`, `agent_folders`.

## Formats
- `.xlsx`, `.xlsm`, `.xls`, `.xlsb`, `.ods`, `.csv`, `.tsv`, `.json`, `.pdf`, OS-sandboxed `=PY(...)` cells.
