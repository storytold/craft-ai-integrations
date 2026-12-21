# Wingman

The editors use one panel and turn runtime. [Editor integrations](../../README.md) bind native tools, selection and undo in the application's own module scope. Editor bindings and runtime come from the same adjacent integration checkout.

Native assistant panel for ArtCraft document editors. The host owns the document, the selection and undo. The panel owns the provider connection, thread, approvals and external tools. Transcripts draw Markdown tables, lists and inline styles with native widgets; copying a message preserves its original text. Custom editor panels can reuse `markdown::show` for the same presentation.

Enable **Show Wingman pane** in the host's settings, then open Wingman in the editor. **Open JSON** opens the current desktop profile's `wingman.json`. A new file points to `http://127.0.0.1:8000/v1`. Reload declared models or choose **Find models** for a configured discovery endpoint. No connection is made simply by enabling the launcher. A remote endpoint receives the text and approved context you send to it.

The context selector is the full model window. The meter separately reports estimated input usage after reserving reply tokens. An exact served limit is selectable even when it falls between presets. Discovery reads the server’s declared context length, including Basalt’s `meta.n_ctx` for the running slot.

Setting `enable_thinking: true` with a default effort requests an enabled mode supported by the model. Omit both preferences to leave the decision to the server.

Each agent can have its own model, instructions, credentials, context window, reasoning levels and capabilities. The configuration vocabulary matches [GridCraft Wingman](https://github.com/CommanderTurtle/gridcraft/blob/42556202b3bd204026cf4aab34e146a66fc9d376/docs/wingman.md); available tool sections and references belong to the current editor. Type `@` to attach a supported live reference. `/help` lists that host's references. Enter sends; Shift+Enter adds a line.

Chat only exposes no tools. Read only exposes inspection. Read / write adds native edit commands. Read / write / MCP also permits **explicitly connected** servers from `context_servers`. Approvals default to **Ask every time**. Changing modes or agents or closing the pane revokes standing approvals. Native visual inspection, when supplied by the editor and model, always needs a separate approval. A change in document or selection invalidates pending calls. External actions are outside the document undo stack.

**New** archives the previous thread; **Threads** reopens it for its original agent. Desktop hosts retain chats in `<project filename>-wingman.json` beside the project, loading that file on the first pane open. Save As follows the new filename; untitled chats remain in this window until the project is saved. Browser builds export/import separate session JSON under **Threads**. A changed provider destination or account requires explicit confirmation before restored history can be sent. Failed saves remain in this window with retry, JSON copy and confirmed discard controls; copy them before closing the window. Explicit privacy resets discard recovery copies too.

Ctrl+O and Ctrl+T in the composer toggle tool details and reasoning. `/compact` summarizes the preceding conversation. Tool rounds can be bounded or unlimited; Stop cancels further work and retains completed edit receipts. Stopping an external call ends the local wait, but the server may already have applied it. Its receipt says **unknown**; verify the result before repeating the action.

Host integration: set the existing profile directory with `set_config_dir`, expose a default-off launcher and a resizable right dock, and call `Wingman::close` when dismissed. Implement `Host` with a stable target token and a typed allowlist, routing edits through the same command history as the native UI. Tools declare whether they write, their JSON schema, and their section. Do not expose arbitrary shell, file or dispatcher access. See [NOTICE](NOTICE) for component provenance.
