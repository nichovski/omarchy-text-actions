# Changelog

All notable changes to this project are documented here.

## [Unreleased]

### Added
- A separate Tauri v2 desktop app for Windows, macOS and Linux, with shared settings transfer, screenshot input, history/diff/drafts and assignable native shortcuts. Hyprland uses compositor tools without Xwayland and works with both classic and Lua configs; the overlay maps floating so it keeps focus; macOS packaging targets Apple silicon and Intel. Capture restores positively empty native clipboards, uses bounded polling, translates macOS copy/paste keys on the main queue and rechecks overlay focus after mapping. Installers are built locally on each OS (no CI); capture/paste checks remain release gates.
- **Export and import settings** to reuse models and profile on another computer: Export and Import buttons in settings (`~/text-actions-settings.json`), or `text-actions export [--include-keys] [<file>]` / `import [<file>]`. Literal API keys are left out unless asked for; import keeps the old settings as `config.json.bak` and keeps keys already on this computer.
- **Screenshots as input**: with nothing selected and an image in the clipboard, the overlay sends the screenshot to the model, which reads the text from it. For a conversation thread it works on the last message, using the earlier ones as context. A screenshot blocked by a content filter is not sent to the fallback model.
- **Fallback model**: when a provider's content filter (Azure) blocks harmless text, the fallback model (set in a model's settings, `set-fallback` in the script) answers instead, with a small note under the result. Without one, the error is short and names the category.
- `Ctrl+1` to `Ctrl+9` run the matching item in the action list (numbers follow the filtered list). Each row shows its shortcut.
- Footer of the main screen: a **model picker** (switch the default model without opening settings) and an **Options** button (settings).
- New action fields in `actions.json`: `"profile": true` (your Profile text as context, edited in a new Profile screen that shows once an action uses it), `"output": "copy"` (Enter copies), `"options": N` (N drafts to pick from, as cards) and `"variants"` (quick buttons that re-run the action with extra direction; `run --action` takes `--instruction`). New `profile-save` and `set-fallback` commands.

### Fixed
- Opening the overlay starts clean: the search box and the refine box no longer keep text from last time.
- Leaving settings with `Esc` puts the cursor back in the search box.
- An image in the clipboard is no longer staged as garbage text.

## [0.3.0] - 2026-12-08

### Added
- The result screen shows what changed: added words are highlighted with the theme accent and removed words are struck through.
- Follow-ups on the result: run any action on it, or type an instruction in the refine box. **Regenerate** (`Ctrl+R`) re-runs the last step, **Undo** (`Ctrl+Z`) goes back one step.
- `run --stdin` takes the text on stdin, and `stage-result` sets the result that `paste`/`copy` use, so follow-ups keep text off the command line.

## [0.2.4] - 2026-09-29

### Fixed
- The previous clipboard is saved and restored whole, so an ordinary toggle no longer truncates a clipboard item larger than the selection cap.

### Security
- The state dir now carries an installation identity marker (`.identity`). A pre-existing `text-actions` directory without the marker is only adopted when it holds nothing but this plugin's staged files, and is never `chmod`ed or written into otherwise, so another program's directory cannot be taken over.
- `private_write` refuses to replace a directory target.

## [0.2.3] - 2026-09-29

### Security
- The staged selection is capped (`TEXT_ACTIONS_MAX_SELECTION_BYTES`, default 200 KB) when captured and when written, so a huge clipboard payload cannot be buffered whole.
- The state dir is created `0700` and verified to be a real, user-owned directory; `selection` and `result` are written through a fresh temp file plus `mv`, so a pre-existing symlink cannot redirect a write onto another file. Reads refuse symlinks.

## [0.2.2] - 2026-09-29

### Security
- The selected text no longer travels as a process argument. `toggle` stages it in a private runtime file, the overlay reads it from there, and `run`/`paste`/`copy` operate on the staged file. A custom instruction goes over stdin.

## [0.2.1] - 2026-09-29

### Security
- The API key and the selected text reach `curl` through files, never the process command line.
- Provider responses are capped with `--max-filesize`, and result/error text is truncated before buffering.
- Models are saved over stdin instead of as a command-line argument.

## [0.2.0] - 2026-09-29

### Added
- In-overlay settings screen (`Ctrl+,`) to add, edit, delete, and choose your own models.
- Support for any OpenAI-compatible endpoint and Azure OpenAI.
- API keys from a literal value, an environment variable, or a command that prints it, so no secret tool is required.
- `config`, `models`, `model-save`, `model-delete`, and `set-model` subcommands.
- README, MIT license, and an example config.

### Changed
- Configuration is now a single `models`-based file (version 2). Old `provider`/`providers` configs are upgraded on first run.
- `run` takes `--model <id>` and a `--` separator before the text.

### Fixed
- A failed API-key lookup no longer continues and calls the provider with an empty key.

## [0.1.0] - 2026-09-29

### Added
- Omarchy overlay that runs an AI action on the current selection from any window.
- Seven built-in actions plus free-form instructions.
- Result can replace the selection or be copied to the clipboard.
