---
title: Standalone Tool IPC reference
description: Wire format, capabilities, game asset inspection, content exports, and launch jobs for external desktop applications.
---

# Standalone Tool IPC

Tool IPC v1 connects a standalone desktop app to the local Launcher. It covers F1 25 stock asset inspection, project exports, offline builds and offline game launches. Build and launch jobs use the existing profile resolver, asset pipeline and game-folder rollback.

## Starting a connection

The Launcher supplies the following environment variables to the Tool process. If the user runs the program directly, it can continue in standalone mode when these variables are absent.

| Variable | Value |
|---|---|
| `SWOFTY_TOOL_IPC` | IPv4 loopback address and port, such as `127.0.0.1:49152`. |
| `SWOFTY_TOOL_TOKEN` | A secret 64-character hexadecimal token for this opening of the app. |
| `SWOFTY_TOOL_IPC_VERSION` | `1` for this protocol. |
| `SWOFTY_TOOL_WORKSPACE` | Absolute workspace path. Use `exports/` for submitted packages and `imports/` for files returned by asset methods. |

Open a TCP connection per request, write a four-byte unsigned big-endian length followed by that many bytes of UTF-8 JSON, and read the response with identical framing. The broker closes the connection after its reply. Request frames are limited to 256 KiB and response frames to 4 MiB. Send the request promptly after connecting. A response can take longer for large imports and texture decoding.

```json
{"ipc":1,"id":"req-1","token":"<SWOFTY_TOOL_TOKEN>","method":"hello","params":{}}
```

```json
{
  "ipc": 1,
  "id": "req-1",
  "result": {
    "ipc": 1,
    "launcher_version": "1.10.134",
    "platform": "linux-x86_64",
    "tool": "yourstudio.paint-suite",
    "tool_version": "1.0.0",
    "permissions": {"game_content": true, "game_launch": true, "account_read": false, "lobby_read": false},
    "games": ["f1_25"],
    "max_request_bytes": 262144,
    "max_response_bytes": 4194304
  }
}
```

Use a non-empty string ID of at most 128 UTF-8 bytes. It is echoed and serves as a correlation identifier. Unknown request fields and unknown method parameters are errors. `params` defaults to an empty object. The app sends its token with every request. Reject connections whose endpoint departs from IPv4 loopback and keep the token out of child process environments, logs, links and crash reports. The broker writes the app's stdout and stderr to `jobs/tool.log` inside its workspace.

The broker accepts requests serially. Job requests return immediately after the worker starts. Poll job status and logs on separate connections every 250 ms to 1 second while displaying progress. A disconnected request may already have started work. Request IDs have no deduplication semantics. When the Tool exits, its IPC session closes, and any outstanding game job continues through the normal shutdown and rollback.

The executable runs with the player's OS permissions. IPC grants control only what the Launcher broker will do on the app's behalf.

### Errors

```json
{"ipc":1,"id":"req-2","error":{"code":"permission_denied","message":"game_content permission is required"}}
```

| Code | Meaning |
|---|---|
| `unsupported_version` | The request's protocol version differs from 1. |
| `invalid_params` | Invalid types, unknown parameters, invalid range, or an unsuitable profile. |
| `permission_denied` | The user did not grant this action when opening the Tool. |
| `not_found` | The requested revision or job is unavailable to this Tool opening. |
| `signed_out` | Sign in to the Launcher and reopen the Tool. The online grant is bound to the account session at opening. |
| `online_unavailable` | The Multiplayer module or its lobby list was unavailable. Try again after ten seconds. |
| `busy` | The Tool already has a running job or F1 25 is running. |
| `method_not_found` | The broker does not implement that method. |
| `response_too_large` | Request a smaller page. |
| `operation_failed` | File, game-discovery, parser or process error. Display the message to the user. |

Malformed framing, invalid JSON envelopes and failed authentication close the socket without a response. A job can also fail after its request succeeds. Use `jobs.status` and `jobs.logs` to explain that failure.

## Methods

`hello`, `profiles.list`, `game.info` and `content.list` take no parameters. `profiles.list` returns `{selected, profiles}` with profile names. `game.info` returns `{game, installed, directory, version, steam_build, running}`. The directory, game version and Steam build can be null. Read-only ERP queries use the F1 25 copy selected when starting the Tool, or the configured copy if none was specified.

| Method | Parameters | Result |
|---|---|---|
| `game.archives` | Optional `prefix` (case-sensitive game-relative prefix), `offset`, `limit` | `{items, next_offset}` where each item is a path under `2025_asset_groups/`. |
| `game.resources` | `archive`, optional `filter` (case-sensitive substring), `offset`, `limit` | `{items, next_offset}`. Each item has `name`, `kind` and `fragments`. Each fragment has its four-character `name`, decompressed `size` in bytes and numeric `compression` code. |
| `game.export_asset` | `path`, a game-relative path | `{file, size}`. Copies the stock game database (`game_package/gamedatabases/gamedatabases.2025.bin`) or an ERP, mipmaps or stream file under `2025_asset_groups/` into the workspace. Limit 512 MiB. |
| `game.fragment` | `archive`, full `resource` name, zero-based fragment `index` | `{file, size}`. The file contains decompressed fragment bytes, up to 128 MiB. |
| `game.texture` | `archive`, full `resource` name | `{file, width, height, format, levels, layers}`. The file is an RGBA PNG preview of the ERP's inline mip data. The preview is limited to 16 megapixels. Use `game.export_asset` for loose mip chains and lossless round trips. See [ERP and texture formats](/reference/data/textures). |
| `content.import` | `file`, a ZIP path relative to the workspace's `exports/` directory | `{revision, tool, project, addon_id}`. Requires `game_content`. |
| `content.list` | — | `{items}` of previously staged revisions owned by this Tool ID. |
| `content.remove` | `revision` | `{removed:true}`. Deletes a staged revision owned by this Tool while its jobs are idle. Requires `game_content`. |
| `game.build` | `revision`, optional `profile` | `{job}`. Runs the ordinary F1 25 profile build with the revision mounted. Requires `game_content`. |
| `game.launch` | `revision`, optional `profile`, optional boolean `vr` (default false) | `{job}`. Starts the F1 25 offline launch with the revision mounted. Requires both permissions. |
| `jobs.status` | `job` | `{job, kind, state, revision, profile, exit_code, game_started, game_ended, game_result}`. |
| `jobs.logs` | `job`, optional byte `offset` (default 0) | `{text, next_offset, complete}`. Pass `next_offset` back exactly. Returns up to 64 KiB of process output per page. |

For paged asset queries, `offset` defaults to 0 and `limit` defaults to 50. `limit` must be 1–200. A null `next_offset` means the last page. Paths in API inputs and returned workspace file paths are relative and use forward slashes. Use the full resource name returned by `game.resources`, including `eaid://` when present.

`kind` is `build` or `launch`. `state` is `building`, `starting`, `running`, `restoring`, `finished` or `failed`. The game timestamps are Unix seconds and are null until recorded. The process `exit_code` is null while running or when the OS reports no numeric code. `game_result` is null until the game records its end. When present it contains `end` (`quit`, `crash`, `stopped` or `unknown`), `exit_code`, optional `crash_code` and `reason`. Surface that result even when the wrapper exits successfully.

Use an existing modded profile. Omitting `profile` uses the one selected when the Tool opened. Complete the usual F1 25 first-play setup in Launcher before requesting a launch. The game reads the export during startup. To show another export, close the game, wait until rollback ends and launch with the new revision.

## Account and lobby context

The player grants `account_read` and `lobby_read` when using **Open with requested access**. From the CLI, grant them individually with `swofty tools run <id> --allow-account-access --allow-lobby-access`. The manifest must request each scope the caller grants. The permissions in `hello` report the scopes granted for this opening. Signing out or switching accounts invalidates the online context. Reopen the Tool to grant access for the new sign-in.

| Method | Parameters | Result |
|---|---|---|
| `account.get` | — | Requires `account_read`. Returns `{signed_in, account}`. The account contains `id`, `display_name`, `avatar_url`, `multiplayer` and `coop`. An older cached sign-in can have a null `id` until Launcher refreshes it. An unavailable sign-in returns `{signed_in:false, account:null}`. |
| `lobbies.current` | — | Requires `lobby_read` and a signed-in account with Multiplayer or Co-op access. Returns `{lobby}`. When opened by Launcher, it follows the player's current race or career room as they join, play and leave. With no current room or when started from the CLI, `lobby` is null. |
| `lobbies.list` | Optional `offset` and `limit` | Requires `lobby_read` and a signed-in account with Multiplayer access. Returns `{items, next_offset}` for public race lobbies. The first call can wait for the Multiplayer module. Results are cached for ten seconds. Each row has `code`, `name`, `category`, `mode`, `members` (a count), `max_members`, `created_at` (Unix seconds) and `host` with `id`, `display_name` and `avatar_url`. |

The current lobby object has `code` (public rooms only), `name`, `public`, `mode` (`race` or `career`), `category`, `max_members`, `local_host`, `phase` (`connecting`, `waiting_for_game`, `in_lobby` or `racing`), `game_connected` and `members`. Each member has `id`, `display_name`, `avatar_url`, `slot`, `host`, `is_self` and `connected`. Avatars can be null. Poll the current lobby about once a second while displaying it. The snapshot expires when Launcher stops sending updates.

These methods expose display profiles and read-only lobby state. Account email, credentials, player IP addresses, relay details and private invite codes stay outside the Tool protocol. Joining, hosting and leaving a room are player actions in Launcher.

## Exporting a livery or other data project

Export a ZIP under `SWOFTY_TOOL_WORKSPACE/exports/`, with `swofty-content.json` at its root. Close or atomically rename the file before calling `content.import`. Each successful import produces a separate revision. Keep your editor project in the workspace and pass the exact revision to every build or run.

```json
{
  "schema_version": 1,
  "game": "f1_25",
  "project": "safety-car-decal",
  "name": "Safety car decal",
  "version": "1.0.0",
  "erp": ["erp/replace.json"]
}
```

The `project` slug accepts 1–40 lowercase ASCII letters, digits, hyphens or underscores. Use a stable slug per project. The generated content namespace is `tool-output.<tool-id>.<project>`. Use the returned `addon_id` when constructing operation and registry references. The optional `database`, `erp` and `assets` arrays declare operation JSON paths. You can also include standard declarative records under `registry/` with an optional `registry.json`. Keep the bundle data-only. Put the application and its executable dependencies in its Tool package. Operation sources are relative to the export. ERP operations use archives under `2025_asset_groups/`. A `file.put` may place `.erp`, `.mipmaps` or `.stream` files there.

```json
{
  "schema_version": 1,
  "ops": [
    {
      "op": "replace-resource",
      "erp": "2025_asset_groups/f1_safetycar_package/safety_car_2/wep/safety_car_2.erp",
      "resource": "eaid://f1_safetycar_package/safety_car_2/textures/safety_car_2_decal_da.tif.image",
      "fragment": 1,
      "source": "erp/decal-pixels.bin"
    }
  ]
}
```

Choose the target and fragment from the installed game build. Encode replacement pixels for the stock surface's format, dimensions and mip layout. A PNG preview is useful in the editor, while the operation above consumes raw decompressed fragment bytes. For special liveries, include the archive and the standard livery and vehicle records or layers. See [texture operations](/reference/data/textures) and the [livery registry](/std/systems/liveries).

1. Discover the game and modded profile with `game.info` and `profiles.list`.
2. Identify the archive and resource with `game.archives` and `game.resources`. Use `game.texture` for the preview or `game.fragment` for the original bytes.
3. Write the export ZIP, then call `content.import` with `{"file":"safety-car-decal.zip"}`.
4. Pass the returned revision to `game.build`. Poll `jobs.status` and read `jobs.logs` to show warnings, failures and overlap with other content.
5. Pass that revision to `game.launch`. Show the job as starting until the game reports a start. Close the game normally to release the game files and start another test.

## Minimal Python IPC client

```python
import json
import os
import socket
import struct
import uuid

def read_exact(sock, length):
    data = bytearray()
    while len(data) < length:
        chunk = sock.recv(length - len(data))
        if not chunk:
            raise EOFError("Tool IPC connection closed")
        data.extend(chunk)
    return bytes(data)

def swofty(method, **params):
    host, port = os.environ["SWOFTY_TOOL_IPC"].rsplit(":", 1)
    if host != "127.0.0.1":
        raise ValueError("Expected an IPv4 loopback Tool IPC endpoint")
    request_id = uuid.uuid4().hex
    request = {
        "ipc": 1,
        "id": request_id,
        "token": os.environ["SWOFTY_TOOL_TOKEN"],
        "method": method,
        "params": params,
    }
    data = json.dumps(request).encode("utf-8")
    with socket.create_connection((host, int(port)), timeout=3) as sock:
        sock.settimeout(300)
        sock.sendall(struct.pack(">I", len(data)) + data)
        size = struct.unpack(">I", read_exact(sock, 4))[0]
        if not 1 <= size <= 4 * 1024 * 1024:
            raise ValueError("Invalid Tool IPC response size")
        reply = json.loads(read_exact(sock, size))
    if reply["id"] != request_id or reply["ipc"] != 1:
        raise ValueError("Unexpected Tool IPC response")
    if "error" in reply:
        raise RuntimeError(reply["error"]["message"])
    return reply["result"]

print(swofty("hello"))
```
