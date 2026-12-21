# Wingman

Desktop chats, drafts, earlier threads, context summaries and tool receipts are saved as `<project filename>-wingman.json` beside the project, not inside it. The session loads when Wingman first opens; Save As follows the new project filename, even when the pane has not opened, and preserves any destination chats as separate threads. Untitled projects retain chats in this window until saved. Browser builds use **Threads → Session JSON** to export or import chats explicitly. Session JSON keeps history, not model preferences, credentials, destination fingerprints, approvals or preview pixels. Older profiles are ignored. You can read chats offline; confirm the selected destination before sending restored history. Secrets typed in chats or returned by tools can still be saved; reopening never runs an action.

New chats leave the native project format unchanged, so stock apps can open and save the project without touching its separate session. On desktop, older embedded chats migrate to the session file before their embedded copy is removed. The on-disk project still contains those chats until you save it again; do not share the old project as chat-free before that save.

In a browser, exporting Session JSON does not remove embedded chats. Export the session first, then use **Threads → Delete project chats… → Delete all chats** and save the document to remove its embedded copy. Keep the exported JSON if you want to restore those chats later.

[Command index](wingman-commands.md) · [Capability map](wingman-parity.md)

Enable **Show Wingman pane** in **Preferences → Interface**, then select the **Wingman** tile beside the window controls. It stays visible while the rest of the bar scrolls. You can configure a model and chat from Home; opening a layout also makes its document tools available. Drag the pane’s left edge to resize it.

Use `@document`, `@selection`, `@layers` or `@swatches` to attach live context. Wingman can list a spread’s frames and their linked story IDs, read a story, format a text range, style frame outlines, group or resize frames, and insert pages. Page and spread indices start at zero. Frame rectangles are `[left, top, right, bottom]` in points. Story offsets are UTF-8 bytes, so a read returns the exact next offset for selecting or replacing text.

For example: “On the first spread, find the frame containing ‘Spring collection’, center that paragraph, and move the frame 12 points down.”

Read-only access inspects the open document. In edit mode, changes use the same undo history as manual edits. With an image-capable model, an approved preview renders the page in view up to 1024 pixels on its longest edge; it never captures the desktop.

Open the configuration from the pane to choose an endpoint and model. `wingman.json` lives in this app’s settings directory, separate from other editors and Nightly profiles.

In **Design tools**, search the native catalog by menu label or command, then inspect or apply its parameters. For example, create three frames, combine their outlines with Pathfinder, apply a named gradient and a drop shadow, then align them against the page. Tables, text threads, styles, parents, guides and layers use the same document commands and undo history as the editor. Place external artwork with the normal file picker; Wingman can position a loaded graphic and adjust its frame afterward.

## Connection and access

**Open JSON** opens this profile’s `wingman.json`. Configure a chat-completions endpoint, then reload the models or choose **Find models**. Chat only sends no tools. Read only allows inspections; Read / write adds document edits. Read / write / MCP also makes explicitly connected external tools available. **Ask every time** is the initial approval policy. External actions do not become document Undo steps.

Type `@` for this editor’s context choices or `/help` for references. Use the arrow keys to select a suggestion, Tab to accept it, or Escape to dismiss it. In the composer, Ctrl+O toggles tool detail and Ctrl+T toggles reasoning. Use `/compact` to summarize earlier exchanges. **New chat** archives the current conversation in the project.
