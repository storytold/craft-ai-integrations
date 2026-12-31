---
name: craft-launcher
description: Install and update Stable and Nightly Craft desktop apps, manage fonts, extensions, and AI agent MCP consent with ArtCraft Launcher.
license: MIT OR Apache-2.0
---

# ArtCraft Launcher (`storytold/craft-launcher`, `ai.storyteller.artcraft-launcher`)

## Install
- Download the platform installer from `https://getartcraft.com` (`artcraft-launcher`, `artcraft-launcher-helper`, `craft-ai-mcp`), or build from source with `cargo build --release`.

## Capabilities
- **Signed Release Catalogue**: Verifies Ed25519 signatures on `https://getartcraft.com/launcher-catalog.toml` and SHA-256 digests on release archives across Stable and isolated `nightly-v1` channels.
- **AI Agents Switch (`AI-MCP`)**: Writes or removes `ArtCraft/mcp/apps.json` and registers `craft-ai-mcp --stdio` with local MCP desktop clients.
- **Craft Font Manager**: Connects to `storytold/craft-fonts` and `font-preview-service` (`CRAFT_FONT_PREVIEW_URL`, `/healthz`, `/v1/manifest.json`).
- **Craft Extensions**: Manages themes, WASM plugins, and resource packs under `CRAFT_EXT_DIR` (`craft-extension.json`).
