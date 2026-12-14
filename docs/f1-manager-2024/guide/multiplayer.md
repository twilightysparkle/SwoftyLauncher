---
title: Multiplayer Career
description: A Multiplayer Career is one F1 Manager 2024 career that up to ten players share, each managing a team. The host's game runs the career and the launcher syncs everyone's saved changes.
---

# Multiplayer Career

A Multiplayer Career needs the Multiplayer Access role on the Swofty Developments Discord.

A Multiplayer Career is one career that up to ten players share. Each player manages one Formula 1 team and the launcher keeps everyone's save in step. It is a room on the launcher's **Multiplayer** page for F1 Manager 2024.

## Host a room

**Create room** on the **Multiplayer** page opens **New multiplayer career**:

- **Career type**: **Stock 2024**.
- **Team**: one of the ten teams.
- **Manager**: your first and last name.
- **First-time guidance**: **Off** or **On**.
- **Race simulation AI difficulty** and **Car development difficulty**: **Very easy**, **Easy**, **Medium**, **Hard** or **Very hard**.
- **Room name**, and **Who can join**: **Private**, where players join with the invite code, or **Public**, where the room is listed for every F1 Manager 2024 player.

The launcher starts F1 Manager 2024, which makes the new career for the room and loads you into it. Your own saves are never used. The room gets an invite code to share. The room plays with the addons you have on now, and players get them before they play.

The game must be closed to create or join a room: the launcher writes career saves only while the game is closed.

## Join a room

**Join with code** takes the host's invite code. **Find room** shows the room, then pick a team that says **Free**; the others say **Managed by** a player. **Join room** takes the seat. A friend's room in the **Multiplayer** page's friends list has a **Join** button.

If the host hasn't shared the career yet, pick your team anyway: the career comes when they do. A room whose addons you don't have, or a game that can't play the career, says **Your game can't play this career** and offers **Get room addons**. A room session turns on exactly the room's addons and puts your own back afterwards.

A room that closed has **Open again** for the host, which gives it a new invite code, and **Join new room** for a player, who keeps their team and save.

## Who runs the career

The host's game runs the career, so its difficulty and created team are the host's. A seat is fixed once the career moves past the day it was taken. The host can open the career in the [DB Editor](/f1-manager-2024/guide/db-editor) with **Edit in DB Editor**; players' changes wait until the host closes it there, and players see **The host edited the career**.

## Syncing

The room page walks through **Career shared**, **Your save** and **Play**. **Continue** loads your newest save, which after a sync is the Multiplayer Career. **Sync now** syncs at once, and the page says when the room last synced and what it took.

- While you play, the launcher sends what you save. Save in game before you quit: what you managed after the game's last save is lost.
- A new version goes into the room's save slot when the game is closed, or when you press **SYNC NOW** on the **Multiplayer** page of the in-game **SWOFTY** menu at the main menu with no career loaded. Load it from **Load Career**. The list shows the old details until you restart the game.
- Each player's standing is **Runs the career**, **Up to date**, **Changes waiting for the host**, **Played an older day** or **Nothing sent yet**.

The launcher turns on the **Multiplayer** addon while you are in a room. Start the game from the launcher: it runs the room.

## Your own saves

- The Multiplayer Career has its own save slot per room. The launcher never writes over a slot you use.
- The launcher keeps a copy of your own autosave before a room session and puts it back afterwards.
- **Steam Cloud** uploads the room's save when the game exits, and may ask about a conflict if another computer changed it.
- `customisation.sav` is never touched.

<!-- TODO(docs): from apps/launcher/src/features/multiplayer/manager_page.rs, manager_born.rs and the Multiplayer addon (games/f1_manager_24/addons/multiplayer main.js). The earlier text on what the game's AI does for a joined player's team between syncs, and the list of changes the room refuses, lived in the room server, which isn't in this branch: put it back when the server's behaviour is documented. Live play in a race weekend (Phase 2) isn't in this branch and isn't described. -->
