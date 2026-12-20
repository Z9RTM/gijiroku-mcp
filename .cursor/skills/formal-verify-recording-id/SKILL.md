---
name: formal-verify-recording-id
description: Check that gijiroku-mcp recording IDs cannot escape the recordings directory. Use when changing recording_id, read_recording, read_transcript, open_gijiroku, or any path built from a recording ID.
---

# Formal verification: recording ID path confinement

A recording ID is joined onto `$DATA/recordings/<id>.jsonl`. If `recording_id` accepts `../` or another path fragment, `read_recording`, `read_transcript`, or `open_gijiroku` can open a file outside that directory and leak it to the host.

**Property.** Every string accepted by `recording_id` is exactly `<u64>-<u32>` using ASCII digits, so the joined path stays inside `recordings/`.

**Harm.** A crafted ID reads or reports a file the user did not save as a recording.

This check compiles the real `fn recording_id` extracted from `src/main.rs`. It does not keep a hand-written copy of the predicate. No Kani, CBMC, or TLA+ install is required; `rustc` from the repo toolchain is enough. Java is not available on this machine, so a TLA+ model checker is not the runnable default here.

## Coverage

- File: `src/main.rs`
- Function: `recording_id`
- Call sites that trust it: `read_recording`, `read_transcript`, `open_gijiroku`, `list_recordings`
- Last confirmed sync commit: `34b4390deb37f501823c8de323154a3c2059c2a1`

If `src/main.rs` changed after that commit, rerun the check and, only after confirming the extracted function is still the one those call sites use, move the sync commit forward.

## Scope and bounds

The checker:

1. Extracts `fn recording_id(id: &str) -> bool` from `src/main.rs`.
2. Compiles that function with `rustc`.
3. Runs every string of length 0 through 5 over the alphabet `0123456789-/.a\\`.
4. Runs extra cases: `../speech`, `1-1/../../etc/passwd`, overflow values, Unicode digits, NUL, `+1-1`, and the IDs the server tests already use.

A pass covers that bound and those extras. It does not prove speech.cpp, JSONL parsing, or host sandboxing.

## Run

From the repository root:

```sh
node .cursor/skills/formal-verify-recording-id/scripts/check-recording-id.mjs
```

Exit 0 and `"failureCount": 0` means the extracted function accepted only confined IDs in scope.

## Show that the check can fail

```sh
node .cursor/skills/formal-verify-recording-id/scripts/check-recording-id.mjs --mutate-drop-digit-check
```

That flag compiles a broken variant of the extracted function with the ASCII-digit checks and the integer parses removed. The command must exit nonzero. `abc-1` is the expected counterexample: the broken function accepts it, and `recordings/abc-1.jsonl` is no longer a server-generated recording ID. Drop the flag and rerun the real check afterward.

## If the check fails

A failure is a finding. Report the ID, whether the real function accepted it, and the path it would open. Do not weaken the property to make the check pass. Do not change product code unless the user asks.

If extraction fails, `recording_id` moved or changed signature. Update the extractor only after reading the new function and its call sites.

## What this does not cover

- Whether `list_recordings` skips non-files or symlinks
- Whether `read_recording` follows a symlink already named like a valid ID
- Microphone, model download, or job-lifecycle races
- The MCP Apps panel

A close second target is the single-job rule in `Server::launch`: at most one speech child, and `start_recording` only when `models.ready=true`.
