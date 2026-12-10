---
name: indd-utils
description: Inspect binary .indd/.indt publication streams and convert them into RelaxNG-validated .idml archives with indd-utils.
license: MIT OR Apache-2.0
---

# InDD Utils (`storytold/indd-utils`, CLI `indd`)

## Install
- Build and install from upstream Rust source:
  `cargo install --git https://github.com/storytold/indd-utils`

## CLI (`indd`)
- `indd convert <in.indd> <out.idml>` — convert binary `.indd` or `.indt` layout documents into RelaxNG-validated `.idml` archives.
- `indd info <file.indd>...` — print document version, page count, and stream summary.
- `indd objects <file.indd>` | `indd uids <file.indd>` | `indd object <file.indd> <uid>`
- `indd dump [--full] <file.indd> <uid>...`
- `indd xmp <file.indd>` | `indd audit [--tsv] <file.indd>`

## Integration
- Standalone CLI utility with no separate MCP daemon; `designcraft-cli mcp` embeds the same `craft-indd` reader inside `open_document`.
