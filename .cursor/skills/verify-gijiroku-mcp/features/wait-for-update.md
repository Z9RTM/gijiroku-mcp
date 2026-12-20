# Wait for updates

Wait for updates lets a user or panel follow model download or live transcription without treating a wait timeout as completion, and still stop while a wait is pending.

## Sub-features

- `wait-timeout` returns `timedOut: true` and leaves a running job running.
- `wait-change` returns `changed: true` when status or transcript revision moves.
- `wait-stop` lets `stop_recording` succeed while `wait_for_update` is outstanding.

## How to get to it (user POV)

- After asking the host to prepare models or start recording, the host calls `wait_for_update` with the latest revision.
- The control panel polls `wait_for_update` with `timeoutSeconds: 1`.
- The user can still press `停止` while that wait is in flight.

## Driving it with control-gijiroku

Preconditions:

- A disposable server from this run is healthy.
- A job is running: either `prepare_models` or `start_recording` has succeeded. If neither can start, report the unmet precondition.

- **Read revision.** Call `recording_status` and save `revision`.
- **Timeout is not completion.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name wait_for_update --args '{"afterRevision":REVISION,"timeoutSeconds":1}'`. If nothing changed, `timedOut` is true and `operation` is still `preparing` or `recording`.
- **Stop during wait.** Start a wait with `timeoutSeconds: 20` in the background against the same helper session, then immediately call `stop_recording`. Stop returns `lastOperation.outcome: stopped`. The wait then returns `changed: true`.
- **Reject a future revision.** Call `wait_for_update` with `afterRevision` larger than the current revision. The command exits 2.
- **Proof.** Save the status, timeout response, stop response, and completed wait under `$EVIDENCE/wait-for-update/`.

## Gotchas

- Start the wait helper in the background, then call `stop_recording` from a second helper process against the same `--run-dir`. The supervisor accepts concurrent control connections.
- A new MCP connection must not reuse an old revision. Call `recording_status` first.
- `timeoutSeconds` above 20 is rejected.
