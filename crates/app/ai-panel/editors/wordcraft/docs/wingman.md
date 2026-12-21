# Wingman

Desktop chats, drafts, earlier threads, context summaries and tool receipts are saved as `<project filename>-wingman.json` beside the project, not inside it. The session loads when Wingman first opens; Save As follows the new project filename, even when the pane has not opened, and preserves any destination chats as separate threads. Untitled projects retain chats in this window until saved. Browser builds use **Threads → Session JSON** to export or import chats explicitly. Session JSON keeps history, not model preferences, credentials, destination fingerprints, approvals or preview pixels. Older profiles are ignored. You can read chats offline; confirm the selected destination before sending restored history. Secrets typed in chats or returned by tools can still be saved; reopening never runs an action.

New chats leave the native project format unchanged, so stock apps can open and save the project without touching its separate session. On desktop, older embedded chats migrate to the session file before their embedded copy is removed. The on-disk project still contains those chats until you save it again; do not share the old project as chat-free before that save.

In a browser, exporting Session JSON does not remove embedded chats. Export the session first, then use **Threads → Delete project chats… → Delete all chats** and save the document to remove its embedded copy. Keep the exported JSON if you want to restore those chats later.

[Command index](wingman-commands.md) · [Capability map](wingman-parity.md)

Enable **Show Wingman pane** in File → Options → General, then select the labeled Wingman tile at the right of the ribbon. The tile stays available on the collapsed ribbon. Each document window owns its conversation and pending actions.

Use `@document`, `@editor`, or `@selection` in a request. Wingman can read paragraphs and tables, search the body, inspect review comments, select text, apply styles and character formatting, and insert or extend tables. Document edits enter the regular undo history.

For example: “Find the paragraph that mentions shipping delays, make it a Heading 2, and add a comment asking for the source.”

Configure an endpoint using the pane’s configuration button. The app stores `wingman.json` in its own settings directory; a Nightly profile uses its own copy. Use read-only access for inspection, and switch to edit access to change the document. A visual request captures the document page or slide, never the desktop.

Use a one-based word pointer such as `the:34` to inspect an occurrence or insert text immediately before or after it. The body is searched in reading order, including nested table cells; enable `paragraphs` to insert true paragraph breaks. Right-click selected text and open **Wingman rephrase** for synonyms, more precise language, a shorter version, or natural wording. Only requesting a style sends the selection; choosing an alternative applies one undoable edit. **Attach picture…** lets Wingman insert or replace a local image, or use it as a tiled or stretched document background. The Pictures, Arrange, Design, Font and Paragraph sections expose native formatting tools.

## Connection and access

**Open JSON** opens this profile’s `wingman.json`. Configure a chat-completions endpoint, then reload the models or choose **Find models**. Chat only sends no tools. Read only allows inspections; Read / write adds document edits. Read / write / MCP also makes explicitly connected external tools available. **Ask every time** is the initial approval policy. External actions do not become document Undo steps.

Type `@` for this editor’s context choices or `/help` for references. Use the arrow keys to select a suggestion, Tab to accept it, or Escape to dismiss it. In the composer, Ctrl+O toggles tool detail and Ctrl+T toggles reasoning. Use `/compact` to summarize earlier exchanges. **New** archives the current conversation in the project.
