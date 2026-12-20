# Prepare models

Prepare models lets a user download the local speech models and wait until the server reports them ready, without starting a recording.

## Sub-features

- `prepare-refuse-record` rejects `start_recording` while `models.ready` is not true.
- `prepare-start` starts a download with `prepare_models` and reports `operation: preparing`.
- `prepare-wait` follows `wait_for_update` until idle, then checks `lastOperation.outcome` and `models.ready`.

## How to get to it (user POV)

- Ask the host to prepare gijiroku-mcp models.
- Press `モデルを準備` on the control panel.
- Call `prepare_models`, then `wait_for_update`.

## Driving it with control-gijiroku

Preconditions:

- A disposable server from this run is healthy.
- `recording_status.models.ready` is not true, or the journey is proving a fresh download into `$RUN_DIR/models`.
- Network access to the model hosts is available.

- **Refuse recording.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name start_recording --args '{}'`. The command exits 2 and the error text asks to prepare models.
- **Start download.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name prepare_models --args '{}'`. `structuredContent.operation` is `preparing`. Save `revision`.
- **Wait.** Repeat `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name wait_for_update --args '{"afterRevision":REVISION,"timeoutSeconds":20}'` with the latest `revision` until `operation` is `idle`. A `timedOut: true` response is not completion.
- **Confirm ready.** Run `recording_status`. Proof is `lastOperation.outcome` `completed` and `models.ready` true. Bytes at 100% without `ready: true` is not proof.
- **Confirm no recording.** `list_recordings` is still `[]`.
- **Proof.** Save the refused start, prepare response, wait responses, and final status under `$EVIDENCE/prepare-models/`.

## Gotchas

- A fresh `$RUN_DIR/models` downloads hundreds of megabytes. Do not use the user's Application Support models directory to skip that.
- `prepare_models` times out after 30 minutes with `lastOperation.outcome: timed_out`.
- Diarization models are separate. `diarizer: "nemotron-3-diarization"` or `"fastdiar-large"` must be passed to both `prepare_models` and `start_recording`.
