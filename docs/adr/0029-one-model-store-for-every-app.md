# ADR 0029: One model store for every app, and a model is its bytes

- **Status:** proposed 29/12/2026, accepted when its pull request merges
- **Source:** the pull request that adds `craft-ai-models`

## Context

LightCraft, EffectCraft and FilmCraft each download models into a folder of their own, with their own
downloader. None of them looks in the shared folder map (ADR 0007), so two apps that use the same
model download it twice. `ai-client` has the map, but it brings ComfyUI, the hosted services and the
keychain with it, so the launcher wrote the store's path a second time instead of using it. The map
also knew a file only by name and size: our VitMatte file `vitmatte-base.onnx` is `onnx/model.onnx`
where it comes from, so a person who has it under that name would download the same 387 MB again.

## Decision

`craft-ai-models` holds the three rules an app needs, and nothing else: which folders to look in,
which one to download into, and one download at a time, into a folder and of a model. `FolderDesk`
uses it too, so there is one implementation.

- A model is its size and SHA-256. The name does not matter for a model of one file. A model of
  several files must have them in one folder under their own names, because its loader opens them so.
- The suite's own folder is always looked in, also when it is not in the person's list.
- A checked file is remembered in `verified-models.json` under its exact path, with its size, its time of
  change, the file system's number for it, and a second time (Unix: of the last change of any kind;
  Windows: of when it was made). So only the first app reads it, and a file put in its place is read
  again, also with the same size and time of change. A file system without such numbers gets no entry: its
  files are read each time. One case is left, on Windows only: a program that writes other bytes of the
  same length into the checked file itself and then sets its time of change back. For model files, which
  do not change once they are there, the list is kept all the same. It is no proof of the bytes at this
  moment: an app that needs one reads the whole file itself.
- What an app's download leaves is read before it counts as the model, whatever the app checked.
- It never moves, links, renames, replaces or deletes a model file. When the model's folder has a file
  of that name with other bytes (damaged, or another version), the model goes into a folder beside it,
  with part of its SHA-256 in the name. `ModelStore::holds` tells an app that a file is shared, so the
  app does not offer to delete it as its own.
- `craft-ai-native` has its secret stores behind the feature `secrets`, on by default. This crate
  leaves it out.

An app keeps its own downloader, licence notice and loader.

## Consequences

A damaged file stays on the disk until the person removes it. A model that is also damaged in the
folder beside it is an error that names that folder, not a third copy.

Files an app downloaded into its own folder before are still found by that app only, until the person
links that folder. Two files with different bytes (SAM 2.1 as ONNX and as safetensors) are two models,
and both are needed when two engines need them. So are the SAM 3 files of ComfyUI
(`sam3.safetensors`) and of the built-in engine (`model.safetensors`).
