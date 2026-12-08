# Text Actions - export and import settings

**Date:** 2026-12-08 · **Branch:** `feature/settings-export` · **Author:** Bogdan

## What it does

Move your models, default and fallback model and profile to another computer.

- **Export** (settings screen, or `text-actions export [--include-keys] [<file>]`)
  writes `~/text-actions-settings.json` (0600). Literal `apiKey` values are
  blanked unless `--include-keys`; the note says how many were left out.
  `apiKeyEnv` and `keyCommand` stay, they hold no secret.
- **Import** (settings screen, or `text-actions import [<file>]`) replaces the
  settings with the file.

## Why

Setting up the same models and profile again on each computer is slow, and
copying `config.json` by hand would carry literal keys along.

## How it works

- `cmd_export`: `jq` over the config, written to a temp file in the target
  folder, `chmod 600`, then moved into place (refuses a directory or symlink).
- `cmd_import`: checks the file is an object with a `models` array of objects
  that each have an `id`. The new config is built fully before anything is
  written, so a bad file never leaves an empty config. Then:
  - the current config is copied to `config.json.bak`;
  - a model with an empty `apiKey` gets this computer's key for the same id,
    so re-importing an export never drops a key;
  - `defaultModel` falls back to the first model and `fallbackModel` to none
    when they name a model that is not in the file.
- `TextActions.qml`: Export and Import buttons in the settings header run the
  script through `transferProc`; stdout shows as a dim note (`settingsNote`),
  stderr in the error line, and the model list reloads.

## Notes

- One fixed file in the home folder because the overlay has no file picker;
  the CLI takes any path.
- Import replaces, it does not merge. `config.json.bak` is the undo.
- `actions.json` is part of the plugin, not the settings, so it is not exported.
