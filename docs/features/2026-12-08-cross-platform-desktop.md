# Cross-platform Text Actions desktop

**Date:** 2026-12-08 · **Branch:** `feature/desktop-app`

## What it does

A Tauri v2 app under `desktop/` provides actions on selected text or clipboard
screenshots on Windows, macOS and Linux. It uses the same version-2 config and
action format as the Omarchy overlay. The Omarchy implementation is unchanged.

The five screens cover actions, results, settings, model editing and profile.
Results support follow-ups, refinement, regeneration, undo, multiple drafts,
variants and display-only diff. Follow-ups use the chosen draft; variants reuse
the original input, including a screenshot. Copy mode follows the initial action.

## How it works

- `desktop/core` owns config, migration, import/export, prompt building, input
  validation and provider requests. It embeds the root `actions.json` and honors
  `TEXT_ACTIONS_ACTIONS`. Session content stays in memory.
- Config uses `~/.config/text-actions/config.json` on Unix and
  `%APPDATA%\text-actions\config.json` on Windows. `TEXT_ACTIONS_CONFIG` overrides
  this path. Unknown JSON fields survive transfer. Null string fields load as
  empty strings. Import keeps incomplete model definitions; unknown provider
  names use OpenAI-compatible requests.
- Config writes are atomic and private. Saving a symlinked config replaces the
  link, leaving its target untouched. Exports refuse symlink/directory targets.
  Normal export blanks literal keys; import retains local keys by model id when
  imported keys are empty and saves the previous config as `config.json.bak`.
  Avoid simultaneous settings edits in desktop and Omarchy.
- Rust resolves keys from a literal, a configured environment variable, then a
  key command. An empty configured variable fails. Commands use `/bin/sh -c` or
  `cmd.exe /D /S /C`. Windows preserves command quoting and suppresses the child
  console window. CLI import/export attach to the parent console for output.
- OpenAI-compatible requests use Bearer auth and include `model`. Azure uses
  deployment URLs, API-version query parameters and `api-key` auth. Provider
  errors retain their code/message. Only prompt-side `content_filter` retries
  once on a different configured fallback. Screenshots never use fallback.
- Selection text is truncated to 200 KB at a UTF-8 boundary. PNG input is capped
  at 15 MB, 16,000 pixels per dimension and 40 million decoded pixels. HTTP
  responses have a 120-second timeout and 2 MB cap; results have a 100 KB cap.
- Capture snapshots the previous clipboard without applying the selection cap.
  Empty and unknown snapshots are distinct. An unchanged clipboard is not
  restored; unknown snapshots are never cleared. Supported text/images are
  restored only while comparison markers still match the captured value. Native
  emptiness is checked with Windows format counts, macOS pasteboard types and
  X11 selection ownership. Unsupported Wayland types use the raw default
  representation when readable.
- Polling uses Windows/macOS change counters, X11 selection notifications and
  a 4 KB prefix on Wayland, with native prefix probes when change markers are
  unavailable, instead of repeatedly reading the complete payload. Each Wayland
  probe shares a deadline of at most 100 ms, bounded by the polling deadline;
  stalled probe children are killed and reaped.
  The full payload is read once for the snapshot and once for the final capture.
- Hyprland uses `hyprctl`, `wtype` and `wl-clipboard`. It waits 250 ms before
  synthetic input without opening an X11/Xwayland connection. Real X11 sessions
  poll modifier release. X11 copy/paste uses existing layout keycodes; Windows
  uses virtual keys. macOS translates C/V using the active keyboard layout with
  Command held, then tries the ASCII-capable layout. ANSI positions are a last
  fallback when neither layout produces the letter. Keyboard-layout lookup runs
  on the main dispatch queue; synthetic input stays on the capture worker.
- The source window is saved before showing the overlay. Replacement hides,
  restores and verifies that source before pasting. Tray Open reuses a known
  source; without one it opens with empty input and performs no capture.
- Show transitions suppress blur dismissal until mapping/focus finishes, then
  start a fresh grace period and schedule a focus check even when blur events
  were suppressed during mapping. Close hides; tray Quit exits. Dismissal cancels
  requests, and generation checks reject stale completions.
- Shortcuts are assignable in Settings. Defaults are Linux X11 `Super+Alt+A`,
  Windows `Ctrl+Alt+A`, macOS `Cmd+Alt+A`. Failed registration keeps the previous
  binding. Wayland uses a desktop binding to `text-actions-desktop --toggle`.
- Malformed config leaves the app running and displays the error in Settings
  without overwriting the file. Startup shortcut failures also open Settings;
  the initial bootstrap retains that screen and error.

## Build and verification

From the repo root, keep Cargo output on the Linux filesystem when the repo is
on NTFS:

```bash
export CARGO_TARGET_DIR="$HOME/.cache/text-actions-desktop/target"
npm --prefix desktop ci
npm --prefix desktop run build
cargo test --locked --manifest-path desktop/Cargo.toml --workspace
cargo fmt --manifest-path desktop/Cargo.toml --all -- --check
cargo clippy --locked --manifest-path desktop/Cargo.toml --workspace --all-targets -- -D warnings
npm --prefix desktop run typecheck
npm --prefix desktop test
npm --prefix desktop run tauri -- build --no-bundle
```

Regression tests cover empty/delayed clipboard reads, unknown and unsupported
payloads, newer clipboard changes, large uncapped snapshots, tray opening without
a source, layout keycodes, startup config errors and transition completion,
including early errors after showing. Probe tests cover missing change markers,
stalled-child termination and capped output. Core
tests cover config compatibility, symlink replacement/export refusal, valid
duplicate model entries, provider error detail and a timeout against a valid
completion response. A Windows-only test covers quoted key commands.
Import tests explicitly cover replacement, save and load of incomplete models,
and a mock request from an unknown provider type verifies OpenAI URL/auth/body.
The macOS key lookup has a Dvorak mapping test that uses no native input.
Frontend unit tests cover `Session.variant` with the original screenshot and
session reset behavior. The asynchronous error branch in `main.ts:run` has no
automated test and remains an interactive acceptance check.

There is no CI: the GitHub Actions workflow was removed on 2026-12-09 to save
GitHub Actions minutes. Before removal it built green on Ubuntu 22.04, Windows
2022 and `macos-latest` (universal DMG) at commit 4944855.

A local build and run on Windows and macOS is required before treating those
builds as verified. Isolated adapter checks alone do not prove `lib.rs`, command
integration, native packaging or interactive behavior. A compile-time test
requires `AppState` to be `Send + Sync` in each native workspace test run.

## Found in the real Hyprland run (2026-12-09)

- Hyprland 0.57 with a Lua config rejects `hyprctl dispatch <name> <args>`; it only
  takes Lua expressions such as `hl.dsp.focus({ window = "address:0x.." })`. Every
  overlay dispatch failed and the overlay showed "hyprctl failed". `hypr_dispatch`
  in `platform/linux.rs` tries the classic form, falls back to the Lua form, and
  remembers which one worked.
- `input:float_switch_override_focus` (on by default) gives focus to the window under
  the pointer when a window switches from tiled to floating. The overlay mapped tiled
  and was then floated, so it lost focus and hid on blur. On Wayland the window is
  now non-resizable, so Hyprland maps it floating from the start.
- `alter_zorder` / `bring_to_top` also moved focus away, so that step was removed;
  focusing a floating window already raises it.
- Verified end to end on this machine: capture from Kate, real Azure Fix Grammar,
  diff, Enter replaced the text. Screenshot input was not re-run.

## Known limits

- macOS mixed-DPI displays can place the overlay on the wrong monitor because
  Accessibility positions use points while monitor selection uses physical pixels.
- Other Wayland compositors do not support automatic capture/paste in this version.
- The Wayland delay gives time to release invocation keys; it cannot detect held
  modifiers. The `hyprctl devices` response exposes layouts and lock keys, not
  reliable depressed Ctrl/Alt/Super state. Release the binding before the 250 ms
  delay ends.
- Clipboard preservation is best effort, not an OS-wide lock. Unsupported native
  formats cannot be restored after a changed selection; unchanged formats are left
  alone. HTML, file lists and app-private representations are not guaranteed.
  Identical Wayland prefixes may delay capture until the 700 ms polling limit;
  capped markers cannot distinguish every simultaneous clipboard update. Native
  prefix fallback cannot compare every format, including X11 incremental
  transfers. X11 clipboard managers that re-own CLIPBOARD and Windows delayed
  rendering (including Word) may change a marker during capture. Restoration
  then fails safe by leaving the current clipboard untouched.
- Windows foreground restrictions and macOS Accessibility permissions can prevent
  replacement. The result remains on the clipboard with a manual-paste error.
- No autostart, streaming, updater, signing, notarization or release publishing.

## Native acceptance gate

Run with the owner ready for desktop interaction. Use nonprivate scratch input
and record model label, operation, status and visible result without credentials.

1. Select `the backups are must` in a scratch editor and invoke `--toggle`.
   Check capture, monitor placement and search focus. Invoke again to hide and
   reopen, confirming a single resident instance and cleared session fields.
2. On Hyprland with Xwayland disabled, test normal editor and terminal capture,
   copy/paste and a clipboard that starts empty. Release shortcut modifiers
   before the 250 ms delay ends. Verify large previous text remains intact.
3. Check text/PNG clipboard restoration after capture and dismissal. Invoke with
   no selection while holding a file list or non-PNG image; it must not be cleared.
4. Choose the Azure model, run Fix Grammar, confirm nonempty text and diff, then
   Replace into the source editor. Repeat with a nonprivate screenshot and a
   vision-capable deployment. Never send screenshot input to fallback.
5. Close the source before Replace or focus another app. Confirm no paste into
   the unrelated window and a manual-paste error. Check blur during slow mapping.
6. Exercise filtered Ctrl+1..9, custom instructions, chosen-draft follow-ups,
   variants, refinement, regeneration, undo, copy mode, profile and failure
   retention. Dismiss a running request and ensure late results cannot reappear.
7. Test model add/edit/delete, default/fallback, assignable shortcuts where
   supported, import/export with omitted keys, preserved local keys and backup.
   Check malformed-config startup and an occupied startup shortcut separately.
8. Test Esc navigation, tray Open with and without a previous source, Settings,
   close/hide and Quit. On Windows use a non-Latin layout and verify CLI output
   and quoted key commands. In Word, capture a selection with an existing text
   clipboard, then verify the selection and clipboard restoration. On packaged
   macOS grant Accessibility, retry capture
   and verify copy/paste in multiple windows and terminals on both architectures.
