---
title: Multiplayer Career
description: A Multiplayer Career is one F1 Manager 2024 career that up to ten players play live, each managing a team, in their own game.
---

# Multiplayer Career

A Multiplayer Career needs the Multiplayer Access role on the Swofty Developments Discord.

It works with F1 Manager 2024 1.11.0 from Steam or the Epic Games Store, and players on either store can share a room. An older version has to be updated first.

::: tip Save your own career first
Before you create or join a room, save your own career to a normal save slot. See [Your own career](#your-own-career).
:::

Up to ten players share one career, each managing one Formula 1 team. Everyone plays in their own game, live, and the room page on the launcher's **Multiplayer** page shows where the career is and who it waits for.

## Host a room

**Create room** opens **New multiplayer career**: career type, team, manager name, first-time guidance, AI and development difficulty, room name, and **Private** (invite code) or **Public** (listed for every player). With a season addon on, no career type is picked for you: pick a season or **Stock 2024** before **Create room**. The game must be closed to create or join a room: the launcher starts F1 Manager 2024 to make the career.

Once the career is made, the launcher closes the game and starts it again for the room, so your game plays the room live. The room gets an invite code to share. A room always starts a new career, so you can't host one of your own saves.

## Join a room

Close the game first. **Join with code** takes the host's invite code. **Find room** shows the room; pick a team marked **Free**. **Join room** takes the seat. A friend's room is listed under **Friends in rooms** with a **Join** button.

Keep your team for the whole career, and don't pick a team someone else has. If you leave and come back on a different team, what you do with the new team can get lost.

Everyone in a room plays with the same addon versions. When you join, the launcher installs the versions the room plays with, also over a newer version you have. It leaves your other addons alone, and offers updates for the room's addons again once you leave the room.

Three things stay as they are until you decide. If you have a version of a room addon that isn't in Discover, such as one you made or changed yourself, the page names it, and **Get room addons** replaces it. If you host and have a newer version than the room, **Update room addons** makes yours the room's, and **Get room addons** installs the room's. If your F1 Manager 2024 addons are linked to another disk than `$DATA`, the page names one that needs another version too: to keep yours the launcher has to copy it first, and **Get room addons** does that.

When a room's version replaces the one you have, the launcher puts yours in `$DATA/set-aside/replaced-addons/f1_manager_24/` and says so. It keeps it for 14 days. A version that the launcher itself installed for an earlier room, and that you haven't changed, isn't kept. To get it back, leave the room, close the game and drop its folder on the launcher.

If a download fails, the page says why, and **Try again** repeats it. To install them yourself, turn off **Install a room's addons automatically** in **Settings** for F1 Manager 2024. **Get room addons** then installs them.

The launcher then starts the game. Always start the game from the launcher while you are in a room, and keep the launcher open while you play.

## Open a room again

A room closes when the host's launcher has been closed for more than five minutes, for example after an update. The career stays.

1. The host opens the **Multiplayer** page, where the room is shown as closed, and presses **Open again**.
2. The room gets a new invite code. Send it to the other players.
3. They close F1 Manager, press **Join new room** and enter the code. Everyone keeps their team.
4. Everyone starts the game with **Play**.

If F1 Manager is still open when a guest joins the new room, **Continue** can stay blocked in their game. Close the game and start it again from the launcher; nothing in the career is lost.

Don't press **Leave** if you want to go on with the career. After that, the launcher can't open it again yet.

## How the room's career loads

1. The launcher puts the room's career into a free save slot, and the game opens it from the main menu by itself.
2. If the host's career is further on, your game loads that one next. The game goes through a loading screen again for this.

The game waits for a quiet moment before it loads, so this can take a few minutes. Leave the game open and don't open another save. If the career doesn't open, close the game and press **Play** on the room page.

## Playing live

- Keep your game open. The room plays in it.
- Each day waits for every player, the host included. Press **Continue** in the game when you are done. The page and the top of the game screen show who the day waits for; the host's **Continue** moves everyone on once the others are ready.
- Press **Continue** as soon as you're done; the days start when the last player is ready.
- If the host's game isn't playing the room live yet, the page and the game say so, and your **Continue** waits until it does.
- Before the room starts, every player's game is checked: the game build, the std-native core and the six live capabilities. The host can't start until every check passes, and the page names each player and what is missing.
- If a player's game loses a capability during play, the room pauses for everyone and names the player and the capability. It resumes when that game passes again.
- Spectators join without a team. They watch the room and don't hold a day.
- You keep your team for as long as you are in the room. Switching teams is off.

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

## Race weekends

The host's game runs every session. When the weekend is live, the guests see the host's session in their own game and give orders to their own cars. Weekends can be live on Steam 1.11.0 and Epic Games 1.11.0, and only when every player's game supports it.

Live race weekends are new. If something looks wrong, [send your logs](#if-something-goes-wrong).

### The host

1. Choose **Manage session**. If you simulate a session, it is skipped for everyone.
2. Press the start button. The session starts once every guest is ready. After 45 seconds it starts without the guests who aren't, and the AI makes their set-up. A guest whose car misses a part is waited for longer, until you choose **Start without**.
3. Play the session to its end. Don't leave or simulate a session that has started live.

Pausing your game stops the session for everyone.

### Guests

1. Set up your cars, choose **Manage session** and press the start button. That makes you ready; press it again to take that back. A set-up sent after the start is refused.
2. Give your cars their orders on the race screen, as in any race. The host's game carries them out, so an order can take a moment or be refused; the screen says why.
3. Order your pit stops yourself. Your cars don't make their planned stops on their own.
4. If the host is already in a later session, simulate yours to catch up.

The host's result is the one that counts. After the weekend every game gets the host's career.

### When a weekend isn't live

If one player's game can't show live weekends, the weekend isn't live for anyone. The game says so at the top of the screen. The host then races it alone, and the guests wait and get the results afterwards. Changes a guest makes in that time are not kept. The days between race weekends work as usual.

If your game says it needs a restart, close it and press **Play** on the room page to join the next weekend.

## What guests don't get yet

- The choice of sponsors.
- Most of the game's mail.

## Host controls

- **Go on without** a player lets the day go on when the room waits for them. The button is at the top of the game screen, and the room page has the same one as **Advance without**. It appears once the day has waited 30 seconds for them. Before a session it is **Start without**. Their team runs as AI until they are back.
- **An older day**: when your game opens an older day than the room's, it asks which one to go on from. Going back costs everyone the days in between; **Return to** the later day stays at the top of the screen until the next day passes.
- **Edit in DB Editor** opens the career in the [DB Editor](/f1-manager-2024/guide/db-editor). Players' changes wait until you close it there.

## Drops

If your game or connection drops, your seat shows **Away** and the room holds your place for a while. Press **Play** on the room page to come back. If the room went on without you, your team stayed with AI until you return.

If your game closes during a session, press **Play** on the room page. You can't get back into the session that is running: the AI keeps your cars, and your game joins by itself at the next session, or gets the career when the weekend ends. Leave the game open and stay in the room while you wait.

If the host drops, the room waits for them. After five minutes **Continue** works in your own game again, but the days you play alone don't count for the room.

## Your own career

The game has only one autosave, and it writes the room's career into it. So:

- Save your own career to a normal save slot before you play in a room.
- Close the game after a room before you go on with your own career. Otherwise the game may not autosave it until you restart.
- While the game is open, **Continue** on the main menu can open the room's career, even after you left the room. Use **Load Career** to open your own.
- The launcher keeps a copy of your own autosave and puts it back once the game is closed. If the launcher wasn't open then, it does so the next time you open it.

## Your saves

- The launcher keeps dated backups of the room's career and of your own saves.
- `customisation.sav` is never touched.
- Steam Cloud is guarded: the launcher stops it from overwriting a room's save while the room plays.

## Manager tools

Deals and Race Control open from the room page's **Manager tools** as each ships.

## If something goes wrong

Right after it happened, select the **Send logs** icon in the launcher's top bar. Write that you were in an F1 Manager room, whether you were host or guest, and the time. If you can, have the other players send theirs too. See [Send your logs](/using/send-logs).
