# Open the control panel

Open panel lets a user or host show the gijiroku-mcp controls and confirm that opening the panel does not start a recording.

## Sub-features

- `open-idle` returns idle status from `open_gijiroku` without creating a recording.
- `open-resource` serves the embedded MCP Apps HTML when the client negotiated UI support.
- `open-id` shows a saved recording only when `open_gijiroku` is given that recording's ID.

## How to get to it (user POV)

- Ask Claude Desktop or ChatGPT to open the gijiroku-mcp control panel.
- Call `open_gijiroku` from a text-only MCP client.
- In an MCP Apps host, press the panel controls after the host has opened the resource.

## Driving it with control-gijiroku

Preconditions:

- A disposable server from this run is healthy.
- `doctor` reports `ok: true`.
- `$RUN_DIR/data/recordings` is empty or absent.

- **Negotiate UI.** Ask the server to advertise the panel. Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs rpc --run-dir "$RUN_DIR" --method initialize --params '{"protocolVersion":"2025-11-25","capabilities":{"extensions":{"io.modelcontextprotocol/ui":{"mimeTypes":["text/html;profile=mcp-app"]}}}}'`. The result `protocolVersion` is `2025-11-25`.
- **List tools.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs rpc --run-dir "$RUN_DIR" --method tools/list --params '{}'`. `open_gijiroku`, `start_recording`, and `prepare_models` carry `_meta.ui.resourceUri` `ui://gijiroku-mcp/panel-v0.6.0.html`. `recording_status` has no `resourceUri`.
- **Read panel HTML.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs rpc --run-dir "$RUN_DIR" --method resources/read --params '{"uri":"ui://gijiroku-mcp/panel-v0.6.0.html"}'`. The HTML contains `gijiroku-mcp`, `録音を開始`, and `停止`, and does not contain `APP_SCRIPT`.
- **Open panel.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name open_gijiroku --args '{}'`. `structuredContent.operation` is `idle` and `recording` is `null`.
- **Confirm no recording started.** Run `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name list_recordings --args '{}'` and `node .cursor/skills/verify-gijiroku-mcp/scripts/control-gijiroku.mjs call --run-dir "$RUN_DIR" --name recording_status --args '{}'`. `recordings` is `[]` and `operation` is `idle`.
- **Proof.** Save the initialize, tools/list, resources/read, open_gijiroku, list_recordings, and recording_status JSON under `$EVIDENCE/open-panel/`.

## Gotchas

- The helper launch already sent `initialize` without UI capabilities. A later `initialize` is required before `resources/list` returns the panel.
- Opening the HTML file from disk is not the MCP Apps path. Read the resource from the running server.
- Button clicks inside Claude or ChatGPT are a different entry point. Tool-level proof does not cover host rendering.
