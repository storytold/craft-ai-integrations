---
name: artcraft-suite
description: Route photo, RAW, video, motion, 2D animation, slide deck, vector, page layout, UI, PDF, document, spreadsheet, CAD, 3D, audio, cutting, and engineering tasks across the Craft apps via CLI or craft-ai-mcp.
license: MIT OR Apache-2.0
---

# Craft App Suite Router

Select **one** app skill from the tables below and load its `SKILL.md`.

## CLI vs. MCP Gateway Selection

1. **Deterministic batch, conversion, inspection, or render jobs**: run `<app>-cli` directly.
2. **Multi-app tool discovery or open-window collaboration**: connect to `craft-ai-mcp --stdio`
   ([`../craft-ai-mcp/SKILL.md`](../craft-ai-mcp/SKILL.md)), which keeps initial tool definitions to
   four tools (1,607 bytes) gated by `ArtCraft/mcp/apps.json`.
3. **Direct single-app MCP sessions**: launch `<app>-cli mcp` with explicit read and write directory
   confinement (`--automation-read-root <dir> --automation-write-root <dir>` or the app's root flag).

## Photo, Video, Motion, Animation & Decks

| Task domain | App | Skill | CLI binary |
|---|---|---|---|
| Raster editing, layered `.psd`/`.psb`, droplets | PhotoCraft | [`photocraft`](../photocraft/SKILL.md) | `photocraft-cli` |
| Camera RAW catalogue, AI denoise, HDR/panorama | LightCraft | [`lightcraft`](../lightcraft/SKILL.md) | `lightcraft-cli` |
| Non-linear video editing, captions, local TTS | FilmCraft | [`filmcraft`](../filmcraft/SKILL.md) | `filmcraft-cli` |
| Motion graphics, compositing, keyframes, `.lottie` | EffectCraft | [`effectcraft`](../effectcraft/SKILL.md) | `effectcraft-cli` |
| 2D vector, frame, and bone animation (`.anicraft`/`.fla`) | AniCraft | [`anicraft`](../anicraft/SKILL.md) | `anicraft-cli` |
| Slide presentations (`.pptx`) and PDF handouts | DeckCraft | [`deckcraft`](../deckcraft/SKILL.md) | `deckcraft-cli` |

## Vector, Page Layout, UI, PDF & Office

| Task domain | App | Skill | CLI binary |
|---|---|---|---|
| Vector illustration, `.svg`/`.ai`/`.pdf`/`.dxf` | VectorCraft | [`vectorcraft`](../vectorcraft/SKILL.md) | `vectorcraft-cli` |
| Multi-page layout, RTL/CJK, data merge, PDF/X, EPUB 3 | DesignCraft | [`designcraft`](../designcraft/SKILL.md) | `designcraft-cli` |
| Binary `.indd`/`.indt` inspection and `.idml` conversion | InDD Utils | [`indd-utils`](../indd-utils/SKILL.md) | `indd` |
| Collaborative UI design, `.fig`/`.jam`, component codegen | FigCraft | [`figcraft`](../figcraft/SKILL.md) | `figcraft-cli` |
| PDF editing, OCR, redaction audit, forms, PDF/A | PDFCraft | [`pdfcraft`](../pdfcraft/SKILL.md) | `pdfcraft-cli` |
| Word processing (`.docx`/`.odt`/`.tex`), RTL, citations | WordCraft | [`wordcraft`](../wordcraft/SKILL.md) | `wordcraft-cli` |
| Spreadsheets (`.xlsx`/`.ods`), 450+ formulas, pivots | GridCraft | [`gridcraft`](../gridcraft/SKILL.md) | `gridcraft-cli` |

## CAD, 3D Materials, Audio, Cutting & Analysis

| Task domain | App | Skill | CLI binary |
|---|---|---|---|
| 2D/3D `.dxf` and `.dwg` drafting and plot output | CADCraft | [`cadcraft`](../cadcraft/SKILL.md) | `cadcraft-cli` |
| 3D PBR mesh painting and map baking | TextureCraft | [`texturecraft`](../texturecraft/SKILL.md) | `texturecraft-cli` |
| Procedural PBR material node graphs (`.sbs`/`.mtlx`) | MaterialCraft | [`materialcraft`](../materialcraft/SKILL.md) | `materialcraft-cli` |
| Multitrack digital audio workstation and stem bounce | SoundCraft | [`soundcraft`](../soundcraft/SKILL.md) | `soundcraft-cli` |
| Step-sequencer, piano roll, MIDI, and loop stems | LoopCraft | [`loopcraft`](../loopcraft/SKILL.md) | `loopcraft-cli` |
| Vector tracing, kerf, sheet nesting, G-code, cutters | StencilCraft | [`stencilcraft`](../stencilcraft/SKILL.md) | `stencilcraft-cli` |
| Binary and archive triage, disassembly, clean-room rebuild | Craft Anything | [`craft-anything`](../craft-anything/SKILL.md) | `craft-anything-cli` |

## Platform, Gateway, Automation & Community Apps

| Task domain | App | Skill | Binary |
|---|---|---|---|
| Unified 4-tool stdio MCP gateway and consent switch | Craft AI MCP | [`craft-ai-mcp`](../craft-ai-mcp/SKILL.md) | `craft-ai-mcp` |
| Signed desktop app installer, fonts, and extensions | ArtCraft Launcher | [`craft-launcher`](../craft-launcher/SKILL.md) | `artcraft-launcher` |
| Local SQLite issue/PR mirror and sandboxed runner | AutoCraft | [`autocraft`](../autocraft/SKILL.md) | `autocraft-server` |
| Parametric 3D B-rep CAD (`tangency-labs/solidcraft`) | SolidCraft | [`solidcraft`](../solidcraft/SKILL.md) | `solidcraft-cli` |
| Local-first mail, calendar, contacts (`UCSLabs/mailcraft`) | MailCraft | [`mailcraft`](../mailcraft/SKILL.md) | `mailcraft-cli` |
| Local-first Markdown/ink notebooks (`AlienTechSoftware/notecraft`) | NoteCraft | [`notecraft`](../notecraft/SKILL.md) | `notecraft-cli` |
