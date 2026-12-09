# Text Actions

Run AI actions on the text you have selected in **any** window, from an
Omarchy overlay. Pick a built-in action, or type a free-form instruction.
Add your own models in an in-overlay settings screen. No account, no
hard-coded provider, no dependency on any secret manager.

![Text Actions overlay](preview.png)

```
select text  ->  Super+Alt+A  ->  pick an action  ->  Enter replaces the selection
```

## Features

- Works in any app: uses the focused window's copy key (terminals get
  `Ctrl+Shift+C`).
- 7 built-in actions in `actions.json` (Improve, Grammar, Longer, Shorter,
  Simplify, Rephrase, Continue) plus free-form instructions.
  `Ctrl+1`..`Ctrl+9` run an item directly.
- **Screenshots work too**: take a screenshot (it goes to the clipboard),
  select nothing, open the overlay and pick an action. The model reads the
  text from the image; for a conversation thread it works on the last message,
  using the earlier ones as context. Needs a model that reads images.
- Footer: switch the model, open Options.
- **Fallback model** for when a provider's content filter blocks harmless text.
- Your own actions can add a Profile as context, give several drafts to pick
  from, show quick variant buttons, or copy instead of replace (see
  [Action options](#action-options)).
- **Manage your own models** inside the overlay: provider, base URL, model,
  and API key source. Saved to one file.
- Any OpenAI-compatible endpoint (OpenRouter, OpenAI, Groq, Ollama, LM Studio,
  vLLM, ...) and Azure OpenAI.
- API key can be a literal value, an environment variable, or a command that
  prints it (so `pass`, `op`, `hort`, ... all work).
- The result shows what changed: added words highlighted, removed words struck
  through.
- Keep working on the result: follow-up actions, a refine box, regenerate and
  undo.
- Result can replace the selection or be copied to the clipboard.

## Requirements

`jq`, `curl`, `wtype`, `wl-clipboard`, and Hyprland (`hyprctl`). All are
already present on a normal Omarchy install.

## Install

```bash
omarchy plugin add <git-url> --enable
```

Remove it with:

```bash
omarchy plugin remove nichovski.text-actions --yes
```

Then bind `Super+Alt+A` to the plugin if it is not already bound:

```lua
-- ~/.config/hypr/bindings.lua
o.bind("SUPER + ALT + A", "Text actions", "$HOME/.config/omarchy/plugins/nichovski.text-actions/bin/text-actions toggle")
```

## Usage

1. Select text in any window.
2. Press `Super+Alt+A`. The overlay captures the selection and opens.
3. Press `Ctrl+1` to `Ctrl+9` to run that item in the list. Or type to filter an action and press `Enter`, or type an instruction
   (e.g. "translate to German") and press `Enter`.
4. `Enter` replaces the selection, `Copy` copies the result, `Esc` goes back.
5. No text selected but a screenshot in the clipboard? The overlay says so, and
   any action works on the screenshot instead.
6. Not quite right? Click a follow-up action, or type an instruction in the box
   under the result and press `Enter` to run it on the result. `Ctrl+R`
   regenerates the last step, `Ctrl+Z` undoes it.

![Result screen with changes highlighted and follow-up actions](result.png)

## Models and settings

Open settings from the overlay:

- the **Options** button in the footer, or
- `Ctrl+,`

The model picker in the footer switches the default model directly.

From there you can add, edit, delete, and choose the default model. Each
model has:

| Field | Meaning |
|---|---|
| Name | Label shown in the list |
| API type | `OpenAI-compatible` or `Azure OpenAI` |
| Base URL | e.g. `https://openrouter.ai/api/v1` (OpenAI-compatible) |
| Model | the provider's model id, e.g. `openai/gpt-4o-mini` |
| Endpoint / Deployment / API version | Azure only |
| API key | literal key, stored in the config file |
| API key env var | name of an environment variable holding the key |
| Key command | a command that prints the key, e.g. `pass show openai` |

The key is resolved in that order: **API key, then env var, then command**.
Use whichever fits you; nothing requires a specific secret tool.

### Fallback model

Some providers (Azure OpenAI) run a content filter that can block harmless
text, for example a post that asks people to "dm me your rates". Open a model
in settings and press **Set as fallback**: when the chosen model's filter
blocks a request, the fallback answers instead and a small note says so.

### Export and import

To use the same models and profile on another computer, press **Export** in
settings. It writes `~/text-actions-settings.json`. Copy that file to the
other computer's home folder and press **Import** there.

- Literal API keys are left out of the export (the note says how many); add
  them again on the other computer. Env var names and key commands are kept,
  since they hold no secret. `text-actions export --include-keys` keeps them.
- Import replaces the current settings and saves the old ones as
  `config.json.bak`. A model with no key in the file keeps the key it already
  has, so importing again never drops a key.
- From a terminal: `text-actions export [<file>]` and `text-actions import [<file>]`.

### Action options

Actions in `actions.json` take a few optional fields:

- `"profile": true` sends your **Profile** as context (who you are, how you
  write). Once an action uses it, a **Profile** button shows in the footer
  (and `p` in settings); `Ctrl+S` saves. The action refuses to run without it.
- `"output": "copy"` makes `Enter` copy the result instead of replacing the
  selection (useful for replies to someone else's text).
- `"options": 3` asks for 3 drafts, shown as cards. `Ctrl+1`..`Ctrl+3` or a
  click copies one, `Up`/`Down` picks, `Enter` uses the picked one; follow-ups
  work on the picked draft.
- `"variants"` shows quick buttons on the result that re-run the action with
  extra direction:

```json
{
  "id": "reply",
  "label": "Reply",
  "profile": true,
  "output": "copy",
  "options": 3,
  "variants": [
    { "label": "Agree", "instruction": "Agree and build on it with something concrete." }
  ],
  "prompt": "Write a short reply to the post the user provides, in the voice of the profile."
}
```

## Config file

Everything is stored in one file:

```
~/.config/text-actions/config.json
```

```json
{
  "version": 2,
  "defaultModel": "gpt-4o-mini",
  "fallbackModel": "",
  "profile": "Indie dev building Omarchy plugins. Direct, practical, no hype.",
  "models": [
    {
      "id": "gpt-4o-mini",
      "label": "GPT-4o mini",
      "type": "openai",
      "baseUrl": "https://openrouter.ai/api/v1",
      "model": "openai/gpt-4o-mini",
      "apiKey": "",
      "apiKeyEnv": "OPENROUTER_API_KEY",
      "keyCommand": "",
      "endpoint": "",
      "deployment": "",
      "apiVersion": ""
    }
  ]
}
```

The file may contain an API key, so it is written with `0600` permissions.
Override its location with `TEXT_ACTIONS_CONFIG` if you like.

An old `provider`/`providers` config is upgraded to the model list on first
run.

## Commands

`bin/text-actions` is the engine and can be driven from a terminal:

```
text-actions toggle
# The overlay stages the selection in a runtime file, then runs an action
# against it; the CLI can pass text explicitly instead.
text-actions run --action <id> [--model <id>] [--staged] [-- <text>]
text-actions run --custom [--model <id>] [--staged] [-- <text>] [--instruction <instr>]
text-actions paste [<text>]     # no argument: pastes the last result
text-actions copy  [<text>]     # no argument: copies the last result
text-actions stage-result       # stdin becomes the result paste/copy use
text-actions selection          # print the staged selection
text-actions capture            # print the current selection (debugging)
text-actions list               # actions as JSON
text-actions config             # the whole config as JSON
text-actions models             # model list + default
echo '<json>' | text-actions model-save   # add or update one model (reads stdin)
text-actions model-delete <id>
text-actions set-model <id>
text-actions set-fallback [<id>]         # no id clears it
text-actions export [--include-keys] [<file>]   # default ~/text-actions-settings.json
text-actions import [<file>]             # old settings kept as config.json.bak
```

## Privacy

Secrets and user text stay off the process command line:

- The API key and the request body reach `curl` through `0600` files in a
  private temp dir.
- The overlay reads the selection from a runtime file and saves models over
  stdin, so neither the selected text nor an `apiKey` is ever a process
  argument.
- `run`, `paste`, and `copy` read the staged selection/result from that file,
  and provider responses are size-capped before they are buffered.
- The staged selection is capped (`TEXT_ACTIONS_MAX_SELECTION_BYTES`, default
  200 KB). The state dir is created `0700`, carries an installation identity
  marker, and refuses a planted directory or symlink; staged files are written
  through a fresh temp file, so a symlink cannot redirect a write. The previous
  clipboard is saved and restored whole, so the cap never truncates it.
- A screenshot is staged in the same state dir (`image`, `0600`, capped by
  `TEXT_ACTIONS_MAX_IMAGE_BYTES`, default 15 MB) and reaches the request body
  through files. A screenshot is never sent to the fallback model, which may
  not read images.

## Desktop app (Windows, macOS and Linux)

The separate Tauri v2 app is in `desktop/`. It shares the Omarchy settings
format and built-in actions. The Omarchy plugin above remains independent.
On Omarchy, use the plugin: it keeps the Omarchy look and theme. The desktop app
is for Windows, macOS and other Linux desktops.
The desktop app has actions, result/history, settings, model editor and profile
screens, screenshot preview, drafts, variants, diff, copy and replacement.

### Install and start

There is no CI and there are no prebuilt installers. Build the installer on
the target OS itself (see Build from source below; on Windows run
`npm --prefix desktop run tauri -- build --bundles nsis`, on macOS
`npm --prefix desktop run tauri -- build --bundles dmg`). Builds are unsigned.
Interaction checks are release gates; see
[acceptance gate](docs/features/2026-12-08-cross-platform-desktop.md).

On Arch/Omarchy use the AppImage, copied to the Linux filesystem, for example
`~/Applications/`. Set its executable bit there. NTFS does not retain executable
permissions reliably. Start it manually and keep it running in the tray. There
is no autostart, updater, signing or notarization.

Windows may show SmartScreen for the unsigned installer. Review its origin
before choosing **More info > Run anyway**. On macOS, open the app using Finder's
context menu and **Open**; if blocked, review **System Settings > Privacy &
Security > Open Anyway**. The first attempted capture requests Accessibility
permission. Grant it to the packaged app, then retry capture.

### Shortcuts and platform requirements

- Windows defaults to `Ctrl+Alt+A`, macOS to `Cmd+Alt+A`, Linux X11 to
  `Super+Alt+A`. In Settings, choose **Change** on the Shortcut row, press a combo
  containing a modifier and a key, or Backspace to restore the default. Esc
  cancels recording. Registration failure leaves the old binding and config.
- On Wayland, set a desktop keybinding to `text-actions-desktop --toggle` using
  the installed executable's full path if it is not on PATH. The shortcut row
  explains this and is disabled. `--toggle` also works on the initial launch.
- Hyprland capture/paste needs `hyprctl`, `wtype`, `wl-copy` and `wl-paste`.
  It works with both the classic and the Lua (0.57+) Hyprland config syntax.
  It waits 250 ms before sending the copy/paste shortcut so invocation keys can
  be released. It does not depend on X11 or Xwayland. The app captures before
  showing its window and verifies
  source focus before pasting. Other Wayland compositors are not supported for
  automatic capture/paste in this version.
  Hyprland does not expose a reliable held-modifier query here; release the
  binding before the delay ends.
- X11 needs a running X server and EWMH window manager. Windows uses an explicit
  terminal process/class list. Classic console copy uses Enter only after the
  console API confirms a nonempty selection; if inspection fails, use Windows
  Terminal or copy manually. macOS uses Command+C/V and native Accessibility
  window identity. Focus restrictions can prevent replacement on every OS.
  In that case the result remains copied and an error explains manual paste.
- Capturing preserves supported text or image clipboard payloads. Unsupported
  Wayland types are restored through the raw default representation when readable.
  An unchanged clipboard is left alone, including unsupported native formats.
  Unknown snapshots are never treated as empty or cleared. Clipboard ownership races are checked
  with change markers, not an OS-wide lock. Polling uses native change counters
  or selection notifications, and a bounded prefix on Wayland. Avoid changing the clipboard during
  capture. Capturing a screenshot with nothing selected reuses the image.

The overlay closes on blur; closing its window hides it. Tray **Quit** exits.
Esc moves back through screens; in a running request it dismisses and cancels.
Ctrl+1..9 uses the filtered action list or copies a draft. Ctrl+R regenerates,
Ctrl+Z undoes a successful step when the refine field is empty, Ctrl+, opens
Settings, and Ctrl+S saves a model or profile. Enter refines when that field has
text; otherwise it accepts the result. Diff is display-only.

### Configuration and transfer

Config is `~/.config/text-actions/config.json` on Linux and macOS, and
`%APPDATA%\text-actions\config.json` on Windows. `TEXT_ACTIONS_CONFIG` overrides
it. Avoid editing settings simultaneously in desktop and Omarchy: atomic writes
prevent partial JSON, but cannot merge independent edits.

Settings Export/Import and CLI commands use `~/text-actions-settings.json` by
default. Literal `apiKey` is omitted on normal export; `apiKeyEnv` and
`keyCommand` remain. Import first validates, backs up to `config.json.bak`, then
replaces settings, retaining local keys by model id when imported keys are
empty. Unknown fields, including `shortcut`, survive transfer. Actions stay
separate; `TEXT_ACTIONS_ACTIONS` points to a custom action JSON file.

Import accepts incomplete model definitions and unknown provider names, matching
the engine. Null string fields load as empty; unknown provider types use the
OpenAI request format. Saving config replaces a symlink with a private file;
export refuses symlink targets. Malformed config is shown as a settings error
without aborting startup or overwriting the file.

```bash
text-actions-desktop --toggle
text-actions-desktop export
text-actions-desktop export --include-keys /path/to/private-settings.json
text-actions-desktop import /path/to/settings.json
```

Key priority is literal key, configured environment variable, then key command.
A configured but empty environment variable is an error. Key commands run in
`/bin/sh -c` on Unix and `cmd.exe /D /S /C` on Windows. Shell-specific commands
may need adjustment after transfer. Unix files are written atomically with
0600 permissions; Windows files get a protected owner-only DACL. Protect
exports that explicitly include keys.

Rust sends non-streaming OpenAI-compatible or Azure requests with a 120-second
timeout, a 2 MB response cap and a 100 KB result cap. Selected text is truncated
to 200 KB at a UTF-8 boundary. Images are limited to 15 MB PNG and 40 million decoded pixels. Only prompt-side
`content_filter` errors retry once on a different configured fallback. Images
never go to the fallback. Selections, screenshots and history stay in memory;
the desktop app does not use the shell engine's staging files.

### Build from source on Linux

Install Node.js 24+, Rust stable and the [Tauri Linux prerequisites](https://v2.tauri.app/start/prerequisites/).
On Arch the development packages are `webkit2gtk-4.1`, `base-devel`, `curl`,
`wget`, `file`, `openssl`, `librsvg`, `libappindicator-gtk3` and `patchelf`.
Use the main repo checkout because the core embeds its root `actions.json`.

```bash
export CARGO_TARGET_DIR="$HOME/.cache/text-actions-desktop/target"
npm --prefix desktop ci
cargo test --locked --manifest-path desktop/Cargo.toml -p text-actions-core
npm --prefix desktop run typecheck
npm --prefix desktop test
npm --prefix desktop run tauri -- build --no-bundle
APPIMAGE_EXTRACT_AND_RUN=1 npm --prefix desktop run tauri -- build --bundles appimage
```

For interactive development use `npm --prefix desktop run tauri -- dev`, with
the same Cargo target directory. That command opens the native app and can
capture clipboard/selection when invoked. Installer compilation alone does not
prove Windows/macOS focus and paste behavior.

## License

MIT
