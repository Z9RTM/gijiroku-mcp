# gijiroku-mcp verification map

This directory is the maintained source for verifying the user-facing behavior of gijiroku-mcp. Read this index before driving the server, then use the matching feature file as the recipe.

## Baseline preconditions

- Build with `pnpm run mcp:app:build` and `cargo build --locked`.
- Launch with `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs launch --run-dir "$RUN_DIR"`.
- Keep data in `$RUN_DIR/data` and models in `$RUN_DIR/models`.
- Run doctor and require `ok: true`.
- Never drive `~/Library/Application Support/gijiroku-mcp` or a Claude/ChatGPT process this run did not start.

## Driving conventions

- Start every recipe from a fresh launch unless its preconditions say otherwise.
- Call tools by the names in `manifest.json`.
- Treat every command as literal.
- After a mutation, read status or the recording file again. Do not trust the start response alone.
- Cleanup the instance this run started. Do not remove proof artifacts.

## Proof and skip reporting

- Capture the tool call and the resulting status or file, not only the final idle state.
- MCP proof includes the JSON-RPC response and, when a recording exists, the JSONL path and bytes.
- Report an unreachable path with the attempted command and the unmet precondition.
- Do not report a skipped entry point as verified through a different path.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the user-visible behavior. It then uses exactly four H2 sections in this order.

1. `Sub-features` lists short IDs with one line for each behavior.
2. `How to get to it (user POV)` lists every user entry point.
3. `Driving it with control-gijiroku` starts with `Preconditions:` and uses labeled bullets that pair each user action with an exact command and observable result.
4. `Gotchas` lists traps that can waste or invalidate a verification run.

## Features

- [Open the control panel](./open-panel.md) covers `open_gijiroku`, the embedded HTML resource, and the rule that opening never starts recording.
- [Prepare models](./prepare-models.md) covers download start, `wait_for_update`, and the ready check required before recording.
- [Start and stop recording](./start-stop-recording.md) covers microphone listing, explicit start, live status, and stop.
- [Read a transcript](./read-transcript.md) covers `list_recordings`, `read_recording`, and `read_transcript` by explicit ID.
- [Wait for updates](./wait-for-update.md) covers revision waits, timeouts that are not completion, and stop while a wait is pending.
