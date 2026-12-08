# Text Actions - result diff

**Date:** 2026-12-08 · **Branch:** `feature/result-diff` · **Author:** Bogdan

## What it does

The result screen no longer shows only the new text. It shows the new text with
the changes marked:

- added words (and punctuation) get a background in the theme accent color,
- removed words are struck through in the theme `urgent` color.

So "the backups are must" -> "The backups are a must." reads as
~~the~~ **The** backups are **a** must**.**

`Copy` and `Replace` still use the plain result; the diff is display only.

## Why

After a grammar fix it was hard to see what the model changed. Other writing
tools mark the changes, and that makes it fast to check the result before
replacing the selection.

## How it works

All in `TextActions.qml`, three functions next to the actions code:

- `tokenize(s)` splits text into words and single punctuation marks, each with
  its trailing whitespace. A separate punctuation token means "must" -> "must."
  marks only the ".".
- `diffHtml(before, after)` runs a longest-common-subsequence diff over the
  tokens and builds rich text. Tokens are compared without their trailing
  whitespace, so a changed space or line break does not mark the word before it.
  When a removal and an addition sit at the same spot, the removal is shown
  first.
- `escapeHtml(s)` escapes the text; line breaks become `<br>`.

The result `Text` switches to `Text.RichText` only when `diffHtml` returns
something; otherwise it stays plain text as before.

Non-obvious choices:

- **No `\p{L}`.** QML's JS engine does not support Unicode property escapes
  (the regex silently returns `null`). Letters are `\w` plus Latin accents
  (`U+00C0-024F`), Greek and Cyrillic (`U+0370-052F`). Other scripts still work
  but are split per character.
- **Whitespace is never marked.** Only the visible part of a token gets the
  highlight or strikethrough. Highlighting a line break made Qt paint the whole
  next line, and `white-space:pre-wrap` keeps repeated spaces.
- **Fallback to plain text** when there is no original text (custom instruction
  with nothing selected), the result is identical, or `tokens(before) x
  tokens(after)` is over 4,000,000 (the diff table would get slow).

## Notes

- A case-only change shows as a removed word plus an added word
  (~~the~~ **The**), not a single marked letter.
- After changing `TextActions.qml` in the installed plugin, run
  `omarchy-restart-shell`. `omarchy-shell shell reloadPlugins` keeps the old
  component cached.
