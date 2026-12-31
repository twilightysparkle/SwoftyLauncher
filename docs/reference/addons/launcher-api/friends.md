---
title: Friends and invites
description: The launcher API gives an addon the player's friends, who is online, an activity of its own, and invites that carry the addon's own join data. For addons installed from the Addon Browser, unless the player turns it off.
---

# Friends and invites

An addon can list the player's friends, show who is online, set what the player is doing and invite a friend. The launcher holds the friends and sends the invites, so an addon needs no server for them.

This event handler of a [launcher plugin](/reference/addons/launcher-api) in Rust invites the friend whose button was pressed:

```rust [src/main.rs]
fn event(&self, cx: &Cx, _section: &str, event: Event) -> Result<Effect> {
    let Event::Click { id } = event else { return Ok(Effect::None) };
    let Some(friend) = id.strip_prefix("invite:") else { return Ok(Effect::None) };
    Ok(match cx.invite(friend, "lobby-7", Some("Race?")) {
        Ok(_) => Effect::Notice("Invite sent".into()),
        Err(e) => Effect::Notice(e.message),
    })
}
```

`lobby-7` is the addon's own join data. Your friend's copy of the addon gets it back when they accept.

## Who can use it {#who}

Only an addon installed from the [Addon Browser](/using/addons) gets friends. The rest of the launcher API is open to every addon. The launcher checks that:

- the installed copy is a download from the Addon Browser;
- the Addon Browser still lists that version;
- its files are the ones it came with.

Any other copy, such as one installed from a file or one you are still working on, gets `not_allowed` with the message "only add-ons installed from the Addon Browser can use friends". There is nothing to add to `swofty.json`: publish the addon, then install it from the Addon Browser to try these calls.

Keep files your addon writes out of its own folder, or it counts as changed.

The launcher reads your files for this check once, and again when one of them changed, but not while a game runs. Until it has looked, these calls answer `busy` with `retry_after`. So a call soon after an install or an update can get `busy`: draw your page without friends and ask again.

Calls from code inside the game, a DLL or JavaScript, are not possible yet: only a launcher plugin can make them.

## The Friends switch

The player decides which of those addons gets an answer: each has a **Friends** switch in its panel in the Library, shown once the addon has asked. It is on until the player turns it off.

While it is off, `friends`, `player`, `set_activity`, `invite`, `invites` and `answer_invite` answer `not_allowed`. Show your page without friends then, and say where the switch is. `user`, `launcher` and `open` always work.

## The calls

| Call | Params | Result |
|---|---|---|
| `friends` | | A list of players: friends only, online first, then by name |
| `player` | `id` | One player: yourself or a friend |
| `set_activity` | `text`, `join` (optional) | Shows as the player's activity while the game runs |
| `clear_activity` | | Takes it away |
| `invite` | `to`, `join`, `text` (optional) | `{ "id" }`. `to` is a friend's `id` |
| `invites` | | The open invites for your addon |
| `answer_invite` | `id`, `accept` | `{ "join" }` when accepted |
| `open` | `page`: `friends`, `profile` or `chat`; `id` | Opens that page in the launcher |
| `launcher` | | `version`, `game`, `methods`, `signed_in` |
| `user` | | The [signed-in user](./host-calls#user), or null |

`text` is one line of up to 80 characters. `join` is any string of up to 512 bytes.

In Rust these are methods of `cx` with the same names, except `open`, which is `cx.open_in_launcher(page, id)`.

## A player

```json
{
  "id": "9f2c1a...",
  "name": "Jordi",
  "friend": true,
  "presence": {
    "status": "online",
    "text": "In F1 25",
    "game": "f1_25",
    "since": 1760941234,
    "join": { "addon": "you.mod", "data": "lobby-7" }
  }
}
```

- **`id`** is made for your addon and stays the same. Another addon sees a different id for the same person, and neither is an account id.
- **`avatar_url`** is there only when the picture's address doesn't give away an account id.
- **`name`** is the name they show, `Player` when they have none. It can change, and two people can have the same one, so keep the `id`.
- **`presence`** is there only for friends, and follows their privacy settings.
- **`presence.join`** is there only when your own addon set it.

## Invites

```json
{ "id": 25, "method": "invite", "params": { "to": "9f2c1a...", "join": "lobby-7", "text": "Race?" } }
{ "id": 25, "result": { "id": "inv_1" } }
```

An invite must come from something the player did. A launcher plugin can send one only while it handles an `event` of a control the player used.

The friend gets a notification that names the player, the addon and the game. Their addon reads it with `invites` and answers:

```json
{ "id": 26, "method": "invites" }
{ "id": 26, "result": [ { "id": "inv_1", "from": { "id": "9f2c1a...", "name": "Jordi" }, "join": "lobby-7", "text": "Race?", "at": 1760941234 } ] }
{ "id": 27, "method": "answer_invite", "params": { "id": "inv_1", "accept": true } }
{ "id": 27, "result": { "join": "lobby-7" } }
```

An invite lasts 10 minutes.

## Errors

An error has a `code` and a `message`. In a host call's reply, the `error` string holds that object as JSON.

| Code | Meaning |
|---|---|
| `unavailable` | The launcher is closed, too old or offline, or friends for addons are off for now |
| `signed_out` | Nobody is signed in |
| `not_allowed` | The addon isn't [the Addon Browser's copy](#who), or its Friends switch is off. The message says which |
| `refused` | Bad params, a text the server turned down, or not someone you can ask about |
| `busy` | Over a limit, or the launcher is still [checking your addon](#who). `retry_after` is in seconds |
| `failed` | Anything else |

The server screens activity texts and refuses links in them.

## Limits

| Call | Limit for each addon |
|---|---|
| `set_activity` | Once in 5 seconds. The newest one wins |
| `invite` | 5 a minute, and one for each friend in 30 seconds |
| `open` | Once in 2 seconds |

The server also allows a player 20 invites in 10 minutes, over all addons.

## What an addon must not do

- Send friend data to a server of its own without saying so on its page.
- Write names or join data to a log.

Messages, email, sign-in tokens, blocked people and friend requests are not in this API.
