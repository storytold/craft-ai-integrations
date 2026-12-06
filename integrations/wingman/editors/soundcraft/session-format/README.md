# SoundCraft session format

The optional SoundCraft integration preserves editable Muz notation on its owning MIDI clip across save, reopen and undo. The stock editor still uses its upstream format; older readers can play the MIDI notes but discard the optional `muz_source` field when resaving.

The Rust sources are unchanged from [the tested format revision](https://github.com/CommanderTurtle/craft-libs/tree/8d633d9dbacb13acee5f1fe5cc42d9421e6c9414/crates/scraft-format), based on [Storytold’s session format](https://github.com/storytold/craft-libs/tree/8fa4db64a9bb943520259ea95331a303ba788f21/crates/scraft-format) (MIT OR Apache-2.0). The audio, MIDI and time crates must resolve to the same upstream revision as SoundCraft’s engine: the session exposes their Rust types directly. When the upstream format preserves Muz source itself, remove this package and its SoundCraft-only Cargo patch.
