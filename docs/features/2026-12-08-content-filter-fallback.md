# Text Actions - fallback model for content filter blocks

**Date:** 2026-12-08 · **Branch:** `fix/content-filter-fallback` · **Author:** Bogdan

## What it does

When the chosen model's provider blocks a request with its content filter,
`run` retries once on the **fallback model** and the overlay shows a dim note
under the result ("the content filter blocked this (sexual: high), so
DeepSeek V4.1 Flash answered"). Without a fallback, the error is one short
line naming the category instead of Azure's raw JSON.

Set it in settings: open a model, **Set as fallback** (or **Clear fallback**).
The list marks it with "· fallback". Stored as `fallbackModel` in
`config.json`; script command `set-fallback [<id>]`.

## Why

Replying to "looking for ghostwriters who've run founder accounts before /
dm me your rates pls" failed on Azure gpt-6.2-sol with `content_filter`,
`sexual: high`. The post alone triggers it, even with Fix Grammar, so it is
not the prompt or the profile; it is Azure's filter on the deployment. The
plugin cannot change that, but it can route around it.

## How it works

- After `chat`, `run` checks `.error.code == "content_filter"`. It reads the
  filtered categories from `.error.innererror.content_filter_result`, then
  calls `chat` again with the fallback model if it exists and differs from
  the one that was blocked. The note goes to stderr starting with `note:`.
- The overlay already shows stderr under the result. Lines starting with
  `note:` are shown dim in the normal text color instead of red.

## Notes

- The real fix for false positives is Azure's own filter setting for the
  deployment (Azure AI Foundry, content filters). That is the user's choice,
  not done here.
- Only prompt-side `content_filter` errors are handled; a reply cut by the
  output filter (empty content with `finish_reason: content_filter`) is not.
