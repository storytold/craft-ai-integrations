# Agent skills for the Craft apps (`SKILL.md`)

Portable `SKILL.md` guides for AI coding and desktop agents that work with the Craft apps through
their command-line interfaces (`<app>-cli`) or through the `craft-ai-mcp --stdio` MCP gateway.

## Layout

- [`artcraft-suite/SKILL.md`](artcraft-suite/SKILL.md) — entry router that maps a creative,
  publishing, office, CAD, 3D, audio, cutting, or engineering task to one app skill and explains
  when to call `<app>-cli` directly versus `craft-ai-mcp --stdio`.
- `<app-id>/SKILL.md` — standalone operational reference for each permissive (`MIT OR Apache-2.0`)
  Craft tool and approved community app: installation (ArtCraft Launcher for desktop apps),
  deterministic CLI subcommands, confined `<app>-cli mcp` entry points, MCP tool names, and
  supported file formats. Exceptions: `indd-utils` installs from Cargo source (`indd`) and has no
  separate MCP daemon (`designcraft-cli mcp` embeds the reader); `autocraft` runs from a
  Node/`pnpm` checkout (`craft-auto` and `autocraft-server dash serve` HTTP MCP); `craft-ai-mcp`
  and `craft-launcher` document the stdio gateway and the launcher itself.

## Safety and confinement

1. **Consent through `apps.json`.** `craft-ai-mcp --stdio` exposes four discovery and dispatch tools
   (`craft_list_apps`, `craft_find_tools`, `craft_describe_tool`, `craft_call_tool`) and refuses
   all calls unless the user has enabled AI agent access in ArtCraft Launcher (`ArtCraft/mcp/apps.json`).
2. **Explicit filesystem roots.** Direct `<app>-cli mcp` sessions require explicit directory
   confinement flags (`--automation-read-root <dir> --automation-write-root <dir>`, or the app's
   equivalent root flags) and refuse file access outside the permitted directories.
3. **Prefer deterministic CLI subcommands for batch work.** Single-shot conversions, renders,
   inspections, formula checks, and exports run directly through `<app>-cli` without holding an
   interactive MCP session open.

## Licence

All files under `crates/app/ai-mcp/skills/` are dual-licensed under `MIT OR Apache-2.0`, matching
the root `LICENSE-MIT` and `LICENSE-APACHE` files in this repository.
