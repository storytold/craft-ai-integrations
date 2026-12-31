---
name: mailcraft
description: Search, import, convert, and automate local-first mail, calendar, contacts, and .pst/.mbox/.eml archives with MailCraft.
license: MIT OR Apache-2.0
---

# MailCraft (`UCSLabs/mailcraft`, `io.github.billsecond.mailcraft` — Approved Community)

## Install
- Install **MailCraft** via ArtCraft Launcher (`https://getartcraft.com`) or upstream releases at `https://github.com/UCSLabs/mailcraft` (`mailcraft`, `mailcraft-cli`).

## CLI (`mailcraft-cli`)
- `mailcraft-cli info <mb>` | `mailcraft-cli folders <mb>` | `mailcraft-cli list <mb> [--folder F] [--query Q]` | `mailcraft-cli show <mb> <id>`
- `mailcraft-cli import <mb> <files...>` | `mailcraft-cli import-pst <mb> <file.pst> [--dry-run]`
- `mailcraft-cli export <mb> <out>` | `mailcraft-cli convert <in> <out>`
- `mailcraft-cli run [--file F|--sample] --cmd 'id={json}'` | `mailcraft-cli sync <mb>` | `mailcraft-cli detect <addr>` | `mailcraft-cli commands`

## Confined MCP (`mailcraft-cli mcp`)
- `mailcraft-cli mcp [--file F|--sample] --files <DIR> [--allow <class>]` — permission classes are `send`, `delete`, `accounts`, `mailbox`, `settings`, and `input` (pass `--allow` repeatedly or only for specific classes the owner explicitly approves; never grant all classes by default).
- Key tools (20, with untrusted-content boundary markers): `open_mailbox`, `save_mailbox`, `import_file`, `inspect_mailbox`, `list_folders`, `list_messages`, `read_message`, `send_message`, `list_events`, `list_contacts`, `list_tasks`, `list_commands`, `execute`, `batch`, `status`.

## Formats
- `.mailcraft`, `.eml`, `.mbox`, `.ics`, `.vcf`, `.pst`.
