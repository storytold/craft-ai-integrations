---
name: indd-utils
description: Inspect binary .indd/.indt publication streams and convert them into .idml archives with indd-utils.
license: MIT OR Apache-2.0
---

# InDD Utils (`storytold/indd-utils`, CLI `indd`)

## Install
- Build and install from upstream Rust source:
  `cargo install --git https://github.com/storytold/indd-utils`

## CLI (`indd`)
- `indd convert <in.indd> <out.idml>` — convert binary `.indd` or `.indt` layout documents into `.idml` archives. The converter does not validate output during conversion, and upstream reports IDML RelaxNG schema failures for endnote markup and anchored form fields (plus a small number of corpus edge cases); run separate schema validation (for example with Jing against IDML RelaxNG schemas) when strict validation is required.
- `indd info <file.indd>...` — print document version, page count, and stream summary.
- `indd objects <file.indd>` | `indd uids <file.indd>` | `indd object <file.indd> <uid>`
- `indd dump [--full] <file.indd> <uid>...`
- `indd xmp <file.indd>` | `indd audit [--tsv] <file.indd>`

## Integration
- Standalone CLI utility with no separate MCP daemon; `designcraft-cli mcp` embeds the same `craft-indd` reader inside `open_document`.
