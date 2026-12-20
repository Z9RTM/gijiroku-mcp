# Read a transcript

Read transcript lets a user list saved recordings, choose an ID, and read either the raw event tail or the whole conversation as timestamped plain text.

## Sub-features

- `read-list` returns recordings newest first, including a live file.
- `read-events` returns the last 64 KiB of events for an explicit ID.
- `read-plain` returns the whole recording through `read_transcript`.
- `read-reject` refuses path-like or malformed IDs.

## How to get to it (user POV)

- Ask the host to summarize the meeting. The host should call `read_transcript` with a chosen ID.
- After stopping, read the saved recording from another chat that shares the data directory.
- Call `list_recordings`, then `read_recording` or `read_transcript` with that ID.

## Driving it with control-gijiroku

Preconditions:

- A disposable server from this run is healthy.
- At least one recording ID exists in `$RUN_DIR/data/recordings`. If none exists, complete start-stop-recording first or report that precondition as unmet.
- The reader always passes `id`. Omitting `id` on `read_recording` reads only this connection's latest recording.

- **List.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name list_recordings --args '{}'`. Choose an `id` from the result. Do not pick "the newest" without recording which ID was chosen.
- **Read events.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name read_recording --args '{"id":"ID"}'`. The result `id` matches, `path` is under `$RUN_DIR/data/recordings`, and `events` is the file tail.
- **Read plain text.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name read_transcript --args '{"id":"ID"}'`. `content[0].text` starts with `録音 ID / 確定発話`.
- **Reject traversal.** Call `read_recording` and `read_transcript` with `{"id":"../speech"}`. Both exit 2.
- **Proof.** Save the list, chosen ID, both reads, and both rejections under `$EVIDENCE/read-transcript/`.

## Gotchas

- `read_recording` without `id` fails if this connection never started a recording, even when files exist.
- `truncated: true` means earlier events are only in the local JSONL file.
- `running: null` means this connection cannot tell whether another connection is still writing that ID.
- Selection is not stored. Pass the same ID on every later read.
