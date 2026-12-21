# Wingman

Desktop chats, drafts, earlier threads, context summaries and tool receipts are saved as `<project filename>-wingman.json` beside the project, not inside it. The session loads when Wingman first opens; Save As follows the new project filename, even when the pane has not opened, and preserves any destination chats as separate threads. Untitled projects retain chats in this window until saved. Browser builds use **Threads → Session JSON** to export or import chats explicitly. Session JSON keeps history, not model preferences, credentials, destination fingerprints, approvals or preview pixels. Older profiles are ignored. You can read chats offline; confirm the selected destination before sending restored history. Secrets typed in chats or returned by tools can still be saved; reopening never runs an action.

New chats leave the native project format unchanged, so stock apps can open and save the project without touching its separate session. On desktop, older embedded chats migrate to the session file before their embedded copy is removed. The on-disk project still contains those chats until you save it again; do not share the old project as chat-free before that save.

In a browser, exporting Session JSON does not remove embedded chats. Export the session first, then use **Threads → Delete project chats… → Delete all chats** and save the document to remove its embedded copy. Keep the exported JSON if you want to restore those chats later.

[Command index](wingman-commands.md) · [Capability map](wingman-parity.md)

Enable **Show Wingman pane** in Preferences → General, then select the labeled **Wingman** tile at the right of the mode toolbar. You can configure a model and chat from Home; opening a PDF makes its page and editing tools available. Drag the pane’s left edge to resize it.

Use `@document`, `@page`, or `@selection` to specify context. Ask to find a phrase on a page (optionally case-sensitive or whole words), read page text or comment threads, add a bookmark, place a sticky note, reply to a reviewer, or move, rotate or duplicate pages. Pages are numbered from 1; annotation indices start at 0. Sticky-note coordinates are PDF user-space points as reported by the page tool, not screen coordinates.

Content and page-image reads honor the PDF’s copy permissions. Edits use the same permission checks, view updates and undo history as manual edits. Scanned pages without a text layer do not yield editable lines.

For example: “Reply to the reviewer on @page and bookmark the page as Final review.”

Configure an endpoint with **Open JSON**. Desktop stores `wingman.json` in the current profile. In the browser, edit the JSON in the pane and use an endpoint that allows the editor’s origin (CORS). Settings stay in the tab unless you choose **Remember provider settings on this device**; a separately entered bearer token stays in memory. Use read-only access for inspection, and switch to edit access to change the document. A visual request captures the document page, never the desktop.

**Attach PDF or image…** selects a local PDF or a picture supported by PdfCraft’s image importer. Ask to insert source pages before a numbered page, append them at the end, or place a picture inside displayed page coordinates. Wingman uses the same merge, edit permissions and undo stack as Organize Pages. For scans, use an agent with images and tool calling enabled and approve a preview of a named page for transcription. This returns text to chat; it does not silently create a searchable text layer. Original text blocks and images can be inspected and edited independently of added content. Forms, added content, bookmarks, page boxes and review annotations have their own editing tools.

## Connection and access

**Open JSON** opens this profile’s `wingman.json`. Configure a chat-completions endpoint, then reload the models or choose **Find models**. Chat only sends no tools. Read only allows inspections; Read / write adds document edits. Read / write / MCP also makes explicitly connected external tools available. **Ask every time** is the initial approval policy. External actions do not become document Undo steps.

Type `@` for this editor’s context choices or `/help` for references. Use the arrow keys to select a suggestion, Tab to accept it, or Escape to dismiss it. In the composer, Ctrl+O toggles tool detail and Ctrl+T toggles reasoning. Use `/compact` to summarize earlier exchanges. **New chat** archives the current conversation in the project.
