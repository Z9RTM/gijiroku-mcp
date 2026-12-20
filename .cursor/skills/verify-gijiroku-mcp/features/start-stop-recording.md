# Start and stop recording

Start and stop recording lets a user choose a microphone, begin live Japanese transcription, watch status, and stop. Recording continues until stop or MCP disconnect.

## Sub-features

- `record-mics` lists microphones `start_recording` can choose.
- `record-start` starts only after models are ready and only when asked.
- `record-live` reports `awaiting_audio_events` or `transcribing` while the engine runs.
- `record-stop` returns the server to idle and reaps the speech child.

## How to get to it (user POV)

- Ask the host to start or stop meeting transcription.
- Press `録音を開始` or `停止` on the control panel.
- Call `list_microphones`, `start_recording`, `recording_status`, and `stop_recording`.

## Driving it with control-gijiroku

Preconditions:

- A disposable server from this run is healthy.
- `recording_status.models.ready` is true. If it is not, run the prepare-models journey first or report that precondition as unmet.
- `list_microphones` returns at least one device. macOS must grant microphone access to the process that spawned the server.

- **List microphones.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name list_microphones --args '{}'`. The result contains `microphones` with `name` and `default`.
- **Start.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name start_recording --args '{}'`. Save `id`. `operation` is `recording` and `autoStopSeconds` is `null`.
- **Refuse a second start.** Call `start_recording` again. The command exits 2.
- **Observe live state.** Call `recording_status`. `phase` is `awaiting_audio_events` or `transcribing`. Process start alone is not capture proof. Capture proof is a JSONL event under `$RUN_DIR/data/recordings/<id>.jsonl` or `transcript.latestFinalText`.
- **Stop.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name stop_recording --args '{}'`. `operation` is `idle` and `lastOperation.outcome` is `stopped`.
- **Confirm file remains.** `list_recordings` includes the saved `id`.
- **Proof.** Save microphone list, start, refused second start, live status, stop, and the JSONL path under `$EVIDENCE/start-stop-recording/`.

## Gotchas

- Closing the panel does not stop recording. Only `stop_recording` or ending the MCP session does.
- `remainingSeconds` stays `null` while recording.
- A sandbox or missing microphone backend makes `list_microphones` fail. That is an unmet precondition, not a pass.
- Do not start recording against the user's installed data directory.
