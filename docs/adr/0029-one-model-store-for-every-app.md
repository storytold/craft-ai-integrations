# ADR 0029: One model store for every app, and a model is its bytes

- **Status:** proposed 29/12/2026, accepted when its pull request merges
- **Source:** the pull request that adds `craft-ai-models`

## Context

LightCraft, EffectCraft and FilmCraft each download models into a folder of their own, with their own
downloader. None of them looks in the shared folder map (ADR 0007), so two apps that use the same
model download it twice. `ai-client` has the map, but it brings ComfyUI, the hosted services and the
keychain with it, so the launcher wrote the store's path a second time instead of using it. The map
also knew a file only by name and size: SAM 3 in ComfyUI's folder is `sam3.safetensors`, an app
wants `model.safetensors`, so it would download the same 3.4 GB again.

## Decision

`craft-ai-models` holds the three rules an app needs, and nothing else: which folders to look in,
which one to download into, and one download into a folder at a time. `FolderDesk` uses it too, so
there is one implementation.

- A model is its size and SHA-256. The name does not matter for a model of one file. A model of
  several files must have them in one folder under their own names, because its loader opens them so.
- The suite's own folder is always looked in, also when it is not in the person's list.
- A checked file is remembered in `verified-models.json` with its size and time of change, so
  only the first app reads it.
- It never moves, links, renames or deletes a model file. `ModelStore::holds` tells an app that a file
  is shared, so the app does not offer to delete it as its own.
- `craft-ai-native` has its secret stores behind the feature `secrets`, on by default. This crate
  leaves it out.

An app keeps its own downloader, licence notice and loader.

## Consequences

Files an app downloaded into its own folder before are still found by that app only, until the person
links that folder. Two files with different bytes (SAM 2.1 as ONNX and as safetensors) are two models,
and both are needed when two engines need them.
