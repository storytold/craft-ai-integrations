# Wingman

Place this checkout beside an editor checkout, named `craft-ai-integrations`. From the editor directory run `cargo build --release`. The same command builds the stock editor if the integration is absent. There is no Wingman download, server probe, prebuilt binary, or setup script.

The editor's default-enabled `wingman` Cargo feature also supports explicit
`--features wingman` and `--all-features` builds. Both that feature and the local
bridge are required; neither can enable the integration on its own. The pane's
visibility setting remains off by default.

The editor’s optional Cargo include selects the local [permissions bridge](bridge/agents) and enables its source hooks. The bridge uses this checkout’s actual agent-permissions code and re-exports the panel. Without the include, native Rust selects the original editor sources. Stock builds still resolve the small official `craft-ai-agents` permissions dependency; they do not compile the Wingman runtime. SoundCraft alone also selects its [compatible session format](editors/soundcraft/session-format). As with other local Cargo patches, enabling the integration can update the editor’s working lockfile; keep the standalone lockfile in the editor PR.

| Change | Location |
| --- | --- |
| Message blocks, math spans and context references | [craft-ai-transcript](../ai-transcript) |
| Session history, recovery, and sidecars | [project](all/runtime/src/wingman/project) |
| Provider configuration, reasoning, streams, and native/browser transports | [provider](all/runtime/src/wingman/provider) |
| Document metadata, undo and revision tracking | [project_data](all/runtime/src/project_data.rs) |
| Chat, tools, rich text, and shared UI | [craft-wingman](all/runtime) |
| Build integration used by all editors | [all/source](all/source) |
| One editor’s tools, UI, native changes, and guide | [editors](editors)/<editor>/ |

The panel and editor bridges build in their own workspace so the optional permissions bridge and the stock `craft-ai-agents` stay separate. The transcript parser belongs to the parent AI workspace. From the repository root, run `cargo test -p craft-ai-transcript --locked` and `cargo test --workspace --manifest-path crates/app/ai-panel/Cargo.toml --locked`.

For an offline source distribution, retain the complete sibling checkout, including `crates/app/ai-agents` and `crates/app/ai-transcript`. Cargo's vendoring of registry and Git packages does not copy these local path sources.

Each editor has one patch under `editors/<app>/<app>.patch`. The builder applies only the current package’s changes to a mirror in Cargo’s build directory. The editor’s commands and undo stack still own the document. Independent edits stay in place; an ambiguous or missing edit target reports its file and hunk. See [verification](overlays) for historical and current-checkout checks.

Native project-format adapters live in each editor's `storage` directory and use
the shared reader-budget validation where their native reader uses Serde JSON.
New conversation state is stored separately in `<project filename>-wingman.json`
beside the desktop project. These session files include a version, save timestamp,
revision and portable thread snapshot; they never resume jobs or grant approvals.
Version 3 omits agent settings, credentials and destination fingerprints. Opening
a v1 or v2 thread ignores its old profile. Review the current destination before
sending restored history. The conversation itself (including pasted text and tool
receipts) may contain sensitive information.
The first pane open imports an adjacent session or migrates legacy embedded chats,
removing the embedded copy only after the sidecar is written. Untitled and browser
projects can export/import session JSON through **Threads**. A small adjacent
`.lock` file coordinates writers; incomplete writes use a unique sibling file
and never overwrite malformed or newer sessions during normal saving.
The read-only `wingman-project` maintenance binary uses the production matcher
to inspect the enabled sources when reconciling an editor update.

If chat history exceeds a project's save limit, **Copy recovery parts…** exports
one thread in bounded JSON parts. Save each part, verify that their `sha256`
fields match, and concatenate the decoded `json` fields in `part` order.
`nextPart: null` marks the final part. This preserves a backup without bypassing
the native project's reader limits or resuming any agent actions.

Edit the shared runtime or the appropriate editor directory here. The app’s guide stays under `docs/wingman.md`. Wingman’s licenses and artwork attribution live with the [shared crate](all/runtime/NOTICE); the desktop panel can display them with `/licenses`.

Browser builds connect directly from the page to the configured provider. For an endpoint on another origin, allow the editor’s origin, GET/POST and its configured request headers (including `Content-Type` and `Authorization` if used). Use the final API URL: requests do not follow redirects or include ambient cookies. The browser still enforces mixed-content and local-network restrictions. Stop and panel close cancel the active request.

In the browser, **Open JSON** (or `/settings`) opens an editor inside the pane. Save, then use **Find models** to contact the endpoint. Settings last for the tab unless you choose **Remember provider settings on this device**; remembered settings are separate per editor. Enter bearer tokens under **API key for this tab** instead of including them in the JSON. Keys are scoped to the provider and endpoint and disappear on reload. Native MCP servers and environment variables remain desktop-only.
