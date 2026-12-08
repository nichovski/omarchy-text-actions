# Cross-platform Text Actions desktop

**Date:** 2026-12-08 · **Branch:** `feature/desktop-app` · **PR:** pending orchestrator

## Status

Implemented under `desktop/` with Tauri v2, a separate Rust core, and vanilla
TypeScript/Vite. Linux release compilation, AppImage packaging, core tests,
frontend tests and headless browser checks have passed. Native app startup,
clipboard/focus/paste, live Azure, and the three installer CI jobs are NOT yet
verified. The builder did not launch the native app, read the owner's config,
resolve credentials, or operate the OS clipboard/keyboard.

The Omarchy QML, shell engine and root actions are unchanged. `brag-output/` was
left alone. Nothing was pushed, published, merged or released by the builder.
Changes remain uncommitted: staging failed with `.git/index.lock: Read-only file
system`, and the required escalation returned `Rejected("approval request
failed")`. The orchestrator must stage and commit the allowed paths.

## Implementation milestones

1. Cargo workspace with `text-actions-core` and `text-actions-desktop`, one
   hidden 640 × 560 overlay, strict TypeScript and locked dependencies.
2. Concrete Hyprland, X11, Windows and macOS adapters. Capture snapshots text or
   image clipboard payloads, polls for selection changes, and restores the
   snapshot. Replacement hides, restores and verifies source focus first.
   Hyprland mapping is polled before floating, positioning, raising and focusing
   the overlay by address. Actual native interaction remains untested.
3. Version-2 config, old provider-shape migration, model normalization and
   empty-id generation. Unknown fields survive round trips. Settings mutations
   reread config; exports and imports use private atomic writes and import
   backs up the old config. Empty imported keys retain local keys by model id.
4. Engine prompt wording/order, profile, variants and N drafts. OpenAI and Azure
   HTTP/auth/body differences, 120-second timeout, streamed response-byte cap,
   UTF-8 result cap and one prompt-filter fallback. Screenshots never retry.
5. Actions, result, settings, model editor and profile screens. History retains
   successful results on failure, follow-ups use the chosen draft, variants
   reuse the initial input including screenshots, and regeneration replaces
   the last step with the same input. Diff is escaped and bounded to 4M cells.
6. Assignable shortcuts, native registration with rollback, Wayland disabled
   row, tray Open/Settings/Quit, second-instance toggle, blur/close hiding and
   cancellation with generation checks against stale completions.
7. Windows/macOS/Linux unsigned-installer matrix, read-only repository access,
   fail-fast disabled, tests/checks and required artifact checks. CI execution
   is pending the orchestrator's push.
8. README installation/development/transfer/platform notes and this handoff.

## Compatibility and limits

- Config: Unix `~/.config/text-actions/config.json`, Windows
  `%APPDATA%\text-actions\config.json`; `TEXT_ACTIONS_CONFIG` overrides it.
- Built-in actions are embedded from root `actions.json`.
  `TEXT_ACTIONS_ACTIONS` overrides them. `profile` is retained in loaded actions.
- Literal keys are redacted from settings snapshots; only the model editor
  command returns one model's saved literal key. Normal export strips them.
  `export --include-keys [file]` and `import [file]` run before the GUI starts.
- Key priority: literal, configured environment name, key command. An empty
  configured environment value fails. Commands use `/bin/sh -c` or Windows
  `cmd.exe /D /S /C`. Shell-specific commands may need adjustment on transfer.
- Unix files are 0600. Windows files have a protected owner-only DACL. Unsafe
  symlink/directory file targets are refused. Atomic writes do not prevent
  lost updates from simultaneous settings edits by desktop and Omarchy.
- Limits: 200 KB text, 15 MB PNG, 16,000 pixels per dimension, 40M decoded
  pixels, 2 MB HTTP response, 100 KB result. Session data stays in memory.
- Clipboard preservation covers text/images, not every offered representation.
  A second read checks for a newer payload before restoring after capture.
  This is best effort; there is no cross-application clipboard lock.
- Hyprland requires `hyprctl`, `wtype`, `wl-clipboard` and Xwayland. Modifier
  release polling uses Xwayland pointer state. This is a risk to verify with
  real native Wayland editor and terminal windows. Other Wayland compositors
  return an explicit unsupported capture error. Use a desktop binding to
  `text-actions-desktop --toggle`; native global registration is skipped.
- Windows uses saved HWND and PID, with a process/class terminal list. Classic
  console capture checks console selection state before Enter; if attachment
  or inspection fails it stops instead of sending Ctrl+C into a command.
- macOS uses NSWorkspace/NSRunningApplication and focused Accessibility window
  identity when available. It prompts only on the first attempted capture per
  process, then offers retry. A packaged-app permissions/focus test is required.
- Global shortcut defaults: Linux X11 `Super+Alt+A`, Windows `Ctrl+Alt+A`, macOS
  `Cmd+Alt+A`. Registration of a changed combo happens before old removal;
  failed persistence restores the prior registration. Import applies the same
  registration rules and uses the already validated replacement.
- No streaming, updater, signing/notarization, releases or autostart.

## Automated acceptance evidence

Run from the repo root. All Cargo/Tauri commands used:

```bash
export CARGO_TARGET_DIR="$HOME/.cache/text-actions-desktop/target"
```

Each named group ran separately with:

```bash
cargo test --locked --manifest-path desktop/Cargo.toml -p text-actions-core --test prompt
cargo test --locked --manifest-path desktop/Cargo.toml -p text-actions-core --test config
cargo test --locked --manifest-path desktop/Cargo.toml -p text-actions-core --test transfer
cargo test --locked --manifest-path desktop/Cargo.toml -p text-actions-core --test providers
cargo test --locked --manifest-path desktop/Cargo.toml -p text-actions-core --test fallback
cargo test --locked --manifest-path desktop/Cargo.toml -p text-actions-core --test screenshot
```

Real output tails, in that order:

```text
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

`cargo fmt --manifest-path desktop/Cargo.toml --all -- --check` produced no
formatter output and `fmt_exit=0`. Workspace Clippy with
`cargo clippy --locked --manifest-path desktop/Cargo.toml --workspace --all-targets -- -D warnings`
finished successfully. `cargo test --locked --manifest-path desktop/Cargo.toml -p text-actions-desktop --lib`
ran the explicit terminal class test: `1 passed; 0 failed` without native input.

```text
Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.10s
clippy_exit=0
```

Frontend commands and real tails:

```text
npm --prefix desktop ci
added 36 packages, and audited 37 packages in 939ms
found 0 vulnerabilities

npm --prefix desktop run typecheck
> tsc --noEmit

npm --prefix desktop test
Test Files  3 passed (3)
     Tests  12 passed (12)

npm --prefix desktop run build
✓ 12 modules transformed.
dist/assets/index-CPaxnTrT.js   18.33 kB │ gzip: 6.70 kB
✓ built in 161ms

npm --prefix desktop audit
found 0 vulnerabilities
```

`npm ci` also warns that the esbuild postinstall script is not covered by the
machine's npm allowScripts policy. Compilation still completed.

Linux build commands:

```bash
npm --prefix desktop run tauri -- build --no-bundle
APPIMAGE_EXTRACT_AND_RUN=1 npm --prefix desktop run tauri -- build --bundles appimage
```

The release binary is in
`~/.cache/text-actions-desktop/target/release/text-actions-desktop`; the installer
is in `target/release/bundle/appimage/Text Actions_0.1.0_amd64.AppImage` under the
same cache root. Neither was executed. Packaging needs no GUI launch.

```text
Finished `release` profile [optimized] target(s) in 18.96s
Built application at: /home/nichovski/.cache/text-actions-desktop/target/release/text-actions-desktop
Finished `release` profile [optimized] target(s) in 18.88s
Finished 1 bundle at:
    /home/nichovski/.cache/text-actions-desktop/target/release/bundle/appimage/Text Actions_0.1.0_amd64.AppImage (104.23 MiB)
final_checks_exit=0
```

The original Verify skill CLI was copied unchanged to the disposable cache
workspace `~/.cache/text-actions-desktop/verify/.verify/verify.mjs`. A test-only
server injects Tauri's IPC mocks into the production frontend. Its data is
synthetic, including model names, literal keys and the PNG preview fixture.
No native commands or provider requests are possible through that server.

```bash
export PLAYWRIGHT_BROWSERS_PATH="$HOME/.cache/text-actions-desktop/verify/browsers"
node "$HOME/.cache/text-actions-desktop/verify/.verify/verify.mjs" flow parity
node "$HOME/.cache/text-actions-desktop/verify/.verify/verify.mjs" check / '/?image=1' '/?wayland=1'
node "$HOME/.cache/text-actions-desktop/verify/keyboard.mjs"
```

Run the cache `server.mjs` concurrently for those commands. Real results:

```text
PASS  flow parity - Production frontend, mocked Tauri IPC; no OS input or providers
perf: LCP 44ms, CLS 0, long tasks 0 (max 0ms), heap 5.2MB, 7 req / 71KB
1/1 passed.
PASS  check /
PASS  check /?image=1
PASS  check /?wayland=1
3/3 passed.
PASS filtered Ctrl+1 numbering
PASS no-match custom instruction
PASS draft arrows and Ctrl+2 copy
PASS shortcut recording, Esc cancellation and Backspace default
PASS refine Enter, Ctrl+R input reuse, Ctrl+Z editing/undo and empty-refine Enter replace
5/5 headless keyboard flows passed (DOM events, mocked IPC only)
```

Browser reports are in cache `verify/.verify/runs/2026-12-08T16-19-35-912Z/`
and `2026-12-08T16-19-39-861Z/`. Additional 640 × 560 screenshots are
`verify/diagnostic-{result,drafts,settings,screenshot-input,wayland-settings}.png`.
Screenshots were visually inspected. Browser flows do not prove native IPC,
global shortcut registration, native blur, clipboard restoration or focus.

An isolated cache crate directly includes the real macOS/Windows adapter and
core config source. `cargo clippy --manifest-path "$HOME/.cache/text-actions-desktop/platform-check/Cargo.toml" --target aarch64-apple-darwin -- -D warnings`
and the equivalent `--target x86_64-pc-windows-msvc` completed successfully.
They type-check those modules only, not the complete native app or installers.

Earlier failed checks were corrected: initial scaffold lacked icons and had a
snapshot borrow lifetime error; Clippy found an unhandled read count, an unused
helper and an iterator issue; macOS needed the `libc` feature and a current
activation option. `--locked` was rerun after manifest/lock regeneration. The
first browser flow used bad selectors; another run lost its temporary server.
Corrected flows passed with the server kept alive for the run. A complete
Windows GNU core cross-check remains blocked by missing
`x86_64-w64-mingw32-gcc`; its real error was `failed to find tool ... No such file
or directory`. This does not substitute for Windows CI.

## Manual handoff: not run by builder

Perform these with the owner ready for desktop interaction. Record actual model
label, operation, status, visible nonprivate result and failures here. Do not
record keys, private source text or credential-command output.

1. Start the cached release binary with `--toggle` while a scratch editor has
   `the backups are must` selected. Confirm selection capture, correct monitor,
   search focus, floating overlay and screenshot-free text preview. Run the
   same executable with `--toggle` again and confirm it hides without a second
   window/process. Invoke once more and confirm clean search/refine/history.
2. Configure a temporary Hyprland binding to the cached executable plus
   `--toggle`, or use the installed command. Test released and held invocation
   modifiers in a native Wayland editor and terminal. Confirm timeout rather
   than typing into a source with held modifiers. Test Ctrl+Shift+C/V terminal
   handling in a scratch prompt without executing its contents.
3. Put a distinctive text item on the clipboard, select different scratch
   text, invoke, dismiss, then manually paste elsewhere. Confirm the original
   item was restored. Repeat with a screenshot: select nothing, invoke and
   confirm preview, dismiss, and manually paste the original image elsewhere.
4. Select the owner's existing Azure model in the footer. Run Fix Grammar on
   `the backups are must`; record a nonempty result and visible diff. Choose
   Replace and verify replacement only in the source editor. Repeat with a
   nonprivate clipboard screenshot on a vision-capable Azure deployment.
5. With a result open, close the source or focus another app before Replace.
   Confirm the unrelated app receives no paste, result stays on clipboard,
   and the overlay reports manual paste. Test ordinary blur and early blur
   during initial overlay mapping.
6. Check search, arrows, filtered Ctrl+1..9, a no-match custom instruction,
   model picker, diff, chosen-draft follow-up/refinement, Ctrl+R regeneration,
   Ctrl+Z undo and normal refine-field editing. Induce a controlled provider
   failure and confirm the prior result remains. Start a request, Esc, reopen
   and confirm a late response never changes the new session.
7. Quit via tray. Restart with `TEXT_ACTIONS_ACTIONS` pointing to a temporary
   custom file in the cache containing this action, alongside ordinary actions:

   ```json
   {"id":"reply","label":"Reply","icon":"↗","prompt":"Write a reply.","profile":true,"output":"copy","options":3,"variants":[{"label":"Warm","instruction":"Use a warm tone"}]}
   ```

   The file must contain an array of action objects. Test missing profile,
   profile save and caller navigation, three drafts, chosen-draft copy using
   Ctrl+1..3, chosen-draft refinement, initial-image reuse by Warm, inherited
   copy mode and no diff in copy mode. Restore the normal actions environment
   afterwards. The shipped root actions must stay unchanged.
8. Add/edit/delete a temporary model; exercise default and fallback selection.
   Export to a cache path, verify literal keys are omitted without displaying
   them, import it, confirm local keys still work and `.bak` exists. Preserve
   the original settings before this replacement test.
9. Check Esc: editor to settings, profile to caller, settings/result to
   actions, actions to hidden. Test window close, tray Open with the previous
   external source, Settings and Quit. Confirm no taskbar/Dock entry where
   supported. On Wayland verify the disabled shortcut note; on X11 test Change,
   Esc, Backspace, an occupied combo, immediate re-registration and persistence.
10. After orchestrator push, require green Ubuntu 22.04, Windows 2022 and macOS
    14 jobs with every expected installer artifact. Then test installed Windows
    editor/Windows Terminal/classic console focus and paste, and the packaged
    macOS Accessibility grant/retry, multiple windows and terminal paste.

## Boundary and deviations

`git diff --exit-code de0057d -- TextActions.qml bin/text-actions actions.json; echo exit=$?`
returned `exit=0`. Review all staged paths before committing; only `desktop/`,
the desktop workflow, README, changelog and this document may change.

The requested `git log --oneline de0057d..HEAD` and `git diff --stat de0057d..HEAD`
are empty because committing is blocked by the sandbox. This is not a clean
working tree: new implementation files are untracked, README/changelog are
modified. Do not lose those untracked files during handoff.
The allowed working set is 48 new files plus README and changelog. Generated
dependencies, frontend output and Tauri schemas are ignored.

Native-first interaction, live Azure and CI execution were deferred under the
builder-specific no-GUI/no-secrets/no-push rules. `tauri dev` was deliberately
not run. Hyprland modifier polling adds an explicit Xwayland requirement.
macOS activation uses the current native API without the deprecated
ignoring-other-apps option. Verification fixtures/reports and isolated compile
helpers stay in the allowed cache instead of adding extra repo files. Meshnote
updates and the PR link belong to the orchestrator's integration step; the
builder's write boundary did not include Meshnote. No native success is claimed.
