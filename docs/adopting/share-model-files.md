# Share model files with the other apps

For an app that runs a model itself, with its own downloader. It needs `craft-ai-models` only: no
keychain, no ComfyUI, no hosted service. Keep it behind the suite's `AI-MODELS` flag (`craft-flags`)
until the app ships it.

1. **Look first.** `ModelStore::find_file` for a model of one file, `find_set` for one whose loader
   opens a folder. Give the size and SHA-256 your catalogue pins. On a settings page use
   `Check::Named`, which reads no model. A file that was read before is not read again while it is the same
   file. On Windows, other bytes written into the file itself with its time of change set back are not
   noticed, so an app that must be certain of the bytes hashes the whole file itself.
2. **Get it.** `obtain_file` or `obtain_set`, on a worker, with your own downloader as the last argument.
   It uses a copy that is there, waits for another app that downloads the same model, and otherwise runs
   your download in the shared folder. Use the path it returns: when another file has the model's name, the
   model is in a folder beside it. Check the SHA-256 in your download and do not keep a wrong file. The
   store reads the file again and refuses one with other bytes, but it deletes nothing. Use the folder
   name of the model's entry in `craft-ai-features` when it has one: `ready_native` waits for that folder
   only.
3. **Do not delete what is shared.** When `holds` says yes, another app may use the file. Offer to
   stop using the model instead of deleting it.

Files in your app's old folder stay where they are and keep working: look there first, as before.
