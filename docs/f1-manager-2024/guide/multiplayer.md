---
title: Multiplayer Career
description: A Multiplayer Career is one F1 Manager 2024 career that up to ten players play live, each managing a team, in their own game.
---

# Multiplayer Career

A Multiplayer Career needs the Multiplayer Access role on the Swofty Developments Discord.

It works with F1 Manager 2024 1.11.0 from Steam or the Epic Games Store, and players on either store can share a room.

Up to ten players share one career, each managing one Formula 1 team. Everyone plays in their own game, live, and the room page on the launcher's **Multiplayer** page shows where the career is and who it waits for.

## Host a room

**Create room** opens **New multiplayer career**: career type, team, manager name, first-time guidance, AI and development difficulty, room name, and **Private** (invite code) or **Public** (listed for every player). The game must be closed to create or join a room: the launcher starts F1 Manager 2024 to make the career.

Once the career is made, the launcher closes the game and starts it again for the room, so your game plays the room live. The room gets an invite code to share. Your own saves are never used for it.

## Join a room

**Join with code** takes the host's invite code. **Find room** shows the room; pick a team marked **Free**. **Join room** takes the seat. A friend's room is listed under **Friends in rooms** with a **Join** button.

A room that needs addons you don't have says **Your game can't play this career**. **Get room addons** installs them.

The launcher then starts the game. The room's career goes into a free save slot, and the game loads it from the main menu by itself: there is nothing to click. If it stays at the main menu, open **Load Career** and pick the newest save.

## Playing live

- Keep your game open. The room plays in it.
- Each day waits for every player, the host included. Press **Continue** in the game when you are done. The page and the top of the game screen show who the day waits for; the host's **Continue** moves everyone to the next day once the others are ready.
- If the host's game isn't playing the room live yet, the page and the game say so, and your **Continue** waits until it does.
- On race weekends the host's game runs the race. A session starts when every player is ready. If it waits for someone, the page says who, and counts down.
- A guest can't watch the host's race yet: the guest's game shows it as stuck until the host's session ends.
- Before the room starts, every player's game is checked: the game build, the std-native core and the six live capabilities. The host can't start until every check passes, and the page names each player and what is missing.
- If a player's game loses a capability during play, the room pauses for everyone and names the player and the capability. It resumes when that game passes again.
- Spectators join without a team. They watch the room and don't hold a day.

### Seat states

| State | Meaning |
|---|---|
| In game | Connected, not waited on. |
| Working on the day | The day waits for this player. |
| Ready | Pressed Continue. |
| Syncing into the session | The session start waits for this player to load in. |
| Away | Not connected. The room holds their place. |
| Spectating | Watching without a team. |
| Can't play the room live | A capability is missing from their game; the page says which. |

## Host controls

- **Advance without** a player lets the day or the session go on without them. It appears once the day has waited 30 seconds for them. Their team runs as AI until they rejoin with a game that passes the check.
- **Edit in DB Editor** opens the career in the [DB Editor](/f1-manager-2024/guide/db-editor). Players' changes wait until you close it there.

## Drops

If your game or connection drops, your seat shows **Away** and the room holds your place for a while. Reopen the game to rejoin. If the host advanced without you, your team stayed with AI until you return.

## Your saves

- The launcher keeps dated backups of the room's career and of your own saves.
- Your own autosave is kept aside during a room session and restored afterwards.
- `customisation.sav` is never touched.
- Steam Cloud is guarded: the launcher stops it from overwriting a room's save while the room plays.

## Manager tools

Deals and Race Control open from the room page's **Manager tools** as each ships.
