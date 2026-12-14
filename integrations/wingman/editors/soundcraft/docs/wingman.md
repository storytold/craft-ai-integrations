# Wingman in SoundCraft

Desktop chats, drafts, earlier threads, context summaries and tool receipts are saved as `<project filename>-wingman.json` beside the project, not inside it. The session loads when Wingman first opens; Save As follows the new project filename, even when the pane has not opened, and preserves any destination chats as separate threads. Untitled projects retain chats in this window until saved. Browser builds use **Threads → Session JSON** to export or import chats explicitly. Session JSON keeps history, not model preferences, credentials, destination fingerprints, approvals or preview pixels. Older profiles are ignored. You can read chats offline; confirm the selected destination before sending restored history. Secrets typed in chats or returned by tools can still be saved; reopening never runs an action.

New chats leave the native project format unchanged, so stock apps can open and save the project without touching its separate session. On desktop, older embedded chats migrate to the session file before their embedded copy is removed. The on-disk project still contains those chats until you save it again; do not share the old project as chat-free before that save.

In a browser, exporting Session JSON does not remove embedded chats. Export the session first, then use **Threads → Delete project chats… → Delete all chats** and save the document to remove its embedded copy. Keep the exported JSON if you want to restore those chats later.

[Command index](wingman-commands.md) · [Capability map](wingman-parity.md)

Enable **Preferences → Display → Show Wingman pane**, then select the **Wingman** tile at the right of the Edit toolbar or Mix ribbon. In a detached Mix window the tile opens the one shared chat in the main Edit window and brings it forward. The chat docks on the right; drag its left edge to resize it. **Open JSON** opens the current desktop profile’s configuration.

`@session` includes the sample rate and playhead. `@selection` includes the edit range and selected track and clip IDs. The model can inspect tracks, active playlists, memory locations and volume automation in pages of 40. An edit position is an **absolute sample offset**, not a video frame or beat: at 48 kHz, sample 96,000 is two seconds.

- “Find the dialogue track. Split the clip crossing sample 96,000 without splitting the music.”
- “On the VO track, add volume breakpoints at samples 48,000 and 72,000, at −12 dB and −6 dB. Read the resulting envelope back.”
- “Trim the selected clip’s end to sample 144,000 and name it ‘Intro’.” Trim follows the current editing mode; Shuffle can shift subsequent clips.

Clip gain changes one clip; fader changes act on the track and follow native mix groups. Breakpoints edit the volume automation lane without changing the static fader. Approved edits enter the same Undo history as manual edits. Wingman reads session structure, not microphone or source audio.

### Compose from an empty session

In **Composition**, ask “Write two voices in .muz, check the score, and put them
on instrument tracks.” Wingman can use `muz_reference` for a working example,
`muz_check` for diagnostics and `muz_apply` for the approved edit. No external
tool or model-side shell is required. To revise a clip, ask it to read the
authored source with `muz_read`, change the pattern and apply the new version
to that clip. [Score profile](muz-profile.md) · [Example score](../examples/windowlight.muz).

The same compiler works without the editor. Save the example as `windowlight.muz`, then run:

```sh
soundcraft-cli muz check windowlight.muz
soundcraft-cli muz check - < windowlight.muz
soundcraft-cli muz inspect windowlight.muz --view score --limit 32
soundcraft-cli muz apply windowlight.muz --at-tick 0 --save windowlight.scraft
```

The engine IDs are `muz.check`, `muz.inspect`, `muz.read`, and `muz.apply`. For example,
`soundcraft-cli run --in windowlight.scraft --cmd 'muz.read={"clip":2}'`
reads the fresh example's first clip (always use the actual ID printed by Apply). A `soundcraft-cli script` command
file uses one `ID JSON` per line and accepts the same inline source and
revision as Wingman. Only the local CLI accepts a file path or stdin;
the agent tools accept source text or a clip ID.

For example: “Create a stereo synth track and write four bars of chords. Make an Echo bus and an aux return, put a delay on the return, then send the synth to Echo and automate the send level.” Under **Studio tools**, it can look up `track.new`, create an instrument track (the default is `subtractive_synth`), and use the track ID returned to place an empty MIDI region. **Composition** accepts chords and phrases in clip-relative ticks, validates every note before changing the region, and returns sorted note indices through the piano roll. One phrase is one Undo step. Creating a region never overwrites an existing clip.

AudioSuite can process loaded audio clips. A polarity change or duplicate keeps clip gain editable; other offline processes print it into the new audio. Editable clip effects and fades remain on the clip and are applied once.

The conductor edits tempo and meter; the timeline supports named tracks, playlists, moves and fades. The mixer offers built-in instruments and effects with parameter ranges, buses, sends, surround pan and automation. Searches describe the available arguments. Timeline positions use session samples unless a field explicitly says ticks. Source inventory lists media already in the session; recording, external plugin loading, file I/O and hardware configuration remain manual.

## Connection and access

**Open JSON** opens this profile’s `wingman.json`. Configure a chat-completions endpoint, then reload the models or choose **Find models**. Chat only sends no tools. Read only allows inspections; Read / write adds document edits. Read / write / MCP also makes explicitly connected external tools available. **Ask every time** is the initial approval policy. External actions do not become document Undo steps.

Type `@` for this editor’s context choices or `/help` for references. Use the arrow keys to select a suggestion, Tab to accept it, or Escape to dismiss it. In the composer, Ctrl+O toggles tool detail and Ctrl+T toggles reasoning. Use `/compact` to summarize earlier exchanges. **New chat** archives the current conversation in the project.

## Updating Wingman and the session format

The native SoundCraft tools, example and profile live together in
[`integrations/wingman/editors/soundcraft`](../). Only the enabled build uses
the adjacent [Muz-aware session format](../session-format).
When updating it, retain the optional `Clip::muz_source` field, its validation
in `clip.rs`, and the `MuzSource` export in `lib.rs`. Cleared source is written as
explicit `null` so opaque-preservation writers do not restore it.

With the companion included, ordinary saves, bundles and recovery copies retain
authored Muz source and opaque extensions even when the Wingman pane is disabled.
Stock builds without this preservation support may discard source on resave, so
retain the original `.muz` when exchanging with them.
