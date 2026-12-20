---
name: verify-gijiroku-mcp
description: Drive the gijiroku-mcp stdio MCP server and its tool surface the way Claude Desktop or ChatGPT would, then capture proof. Use when verifying recording, model preparation, transcripts, microphones, or the control-panel resource after a code change.
---

# Verify gijiroku-mcp

gijiroku-mcp is a local stdio MCP server. Users reach it from Claude Desktop or ChatGPT by asking the host to call tools, or by opening the MCP Apps panel. The panel calls the same tools. This skill drives that tool surface against a disposable server. It does not attach to an installed Claude or ChatGPT instance.

The helper is `.cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs`. Run it with `node`.

Read [features/README.md](features/README.md) before driving. Use the matching feature file as the recipe.

## Launch

From the repository root:

```sh
pnpm run mcp:app:build
cargo build --locked
RUN_ID="$(date +%Y%m%d%H%M%S)-$$"
RUN_DIR="/tmp/gijiroku-verify-$RUN_ID"
EVIDENCE="artifacts/verify-gijiroku-mcp/$RUN_ID"
mkdir -p "$EVIDENCE"
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs launch --run-dir "$RUN_DIR" | tee "$EVIDENCE/launch.json"
```

Launch starts `target/debug/gijiroku-mcp` with:

- speech engine: `binaries/speech-aarch64-apple-darwin`
- data directory: `$RUN_DIR/data`
- model directory: `$RUN_DIR/models`

Ready means the helper printed JSON whose `initialize.serverInfo.name` is `gijiroku-mcp` and whose `status.result.structuredContent.operation` is `idle`. A live process alone is not ready.

This launch uses empty data and model directories. `models.ready` is therefore false until `prepare_models` finishes. Do not point the server at `~/Library/Application Support/gijiroku-mcp`. That is the user's installed store.

Teardown is the Cleanup section. Always run it, including after a failed drive.

Two verification instances can run together if each has its own `RUN_DIR`. Do not start two servers against the same data directory. Do not drive a server this run did not start.

## Doctor

```sh
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs doctor --run-dir "$RUN_DIR" | tee "$EVIDENCE/doctor.json"
```

Doctor is read-only. It fails unless all of these hold:

- the supervisor and `gijiroku-mcp` PIDs from this run are alive
- `initialize` identified `gijiroku-mcp`
- `recording_status` reports `dataDirectory=$RUN_DIR/data` and `modelDirectory=$RUN_DIR/models`
- those paths are not under `Application Support/gijiroku-mcp`

Run doctor first whenever a later command looks wrong.

## Drive

Send one MCP tool call at a time through the helper. The helper keeps the stdio session open, which is the same transport the host uses.

```sh
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name recording_status --args '{}'
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name open_gijiroku --args '{}'
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs rpc --run-dir "$RUN_DIR" --method resources/list --params '{}'
```

`call` exits 2 when the tool returns `isError: true`. Capture that JSON; a refused `start_recording` is often the expected proof.

Stable handles are the tool names in `manifest.json`: `prepare_models`, `start_recording`, `stop_recording`, `recording_status`, `wait_for_update`, `list_recordings`, `read_recording`, `read_transcript`, `list_microphones`, `open_gijiroku`.

The MCP Apps panel is not a standalone web page. `resources/read` of `ui://gijiroku-mcp/panel-v0.6.0.html` proves the embedded HTML. Button-level panel proof needs an MCP Apps host. Until that host is available, drive the tools the buttons call: `prepare_models`, `start_recording`, `stop_recording`, `recording_status`, `wait_for_update`, `list_microphones`.

`wait_for_update` needs `afterRevision` from the latest status. A `timedOut: true` result is not completion. Repeat with the returned `revision`.

Live recording needs `models.ready=true`, a working microphone, and macOS microphone permission for the process that spawned the server. If `list_microphones` fails or `models.ready` is not true, record the unmet precondition in the feature `Gotchas` and stop that journey. Do not substitute a fake speech engine for a user-path proof.

## Evidence

Write every proof under `artifacts/verify-gijiroku-mcp/$RUN_ID/`.

Capture:

- the command that was run
- the full JSON-RPC response
- the resulting `recording_status`
- any file the tool claims to have written, especially `$RUN_DIR/data/recordings/<id>.jsonl`

Proof standards:

- Exercise the tool a user or the panel would call. Do not call private Rust functions or edit JSONL to fake a finished recording.
- Capture the action and the resulting state, not only the last status.
- Check side effects: recording files, `speech.log`, model files under `$RUN_DIR/models`.
- `start_recording` returning `operation: recording` does not prove microphone capture. Proof of capture is a transcript event or `phase: transcribing`.
- `prepare_models` is not done at 100% bytes. Proof is `operation: idle`, `lastOperation.outcome: completed`, and `models.ready: true`.

## Cleanup

```sh
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs cleanup --run-dir "$RUN_DIR" | tee "$EVIDENCE/cleanup.json"
```

Cleanup closes this run's server stdin, then signals only the PIDs recorded in `$RUN_DIR/supervisor.pid` and `$RUN_DIR/server.pid`. Never `killall gijiroku-mcp` or `killall speech`. Leave `$EVIDENCE` in place. `$RUN_DIR` is scratch and may be deleted after evidence is copied.

## Helpers

```sh
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs launch --run-dir "$RUN_DIR"
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs doctor --run-dir "$RUN_DIR"
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name TOOL --args '{}'
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs rpc --run-dir "$RUN_DIR" --method METHOD --params '{}'
node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs cleanup --run-dir "$RUN_DIR"
```
