---
title: Privacy Policy
description: What Swofty Launcher and its websites collect and how it is used.
---

# Privacy Policy

Last updated: 28 December 2026

This policy explains what Swofty Launcher and its websites collect and how it is used. The launcher is provided by Swofty.

## 1. Usage data from the launcher

Release builds of the launcher send anonymised usage reports once you have accepted the offline play terms: when the launcher opens and every five minutes while it stays open, and when a game session starts, every five minutes while it runs and when it ends. A report contains:

- a random install identifier created on your computer, which is not linked to your name or game account;
- the launcher version, your operating system, the game it is for (F1 25, F1 Manager 2024 or Overcooked 2) and which store your copy of the game is from (Steam, the EA app or the Epic Games Launcher);
- which addons a game session plays with, and their versions; for an addon not installed from the Addon Browser, also the name and author written in its own files;
- when a game session starts and ends, how it ended and the exit code; when the game failed while it was closing, also the program file and offset where it failed.

When you play in a multiplayer room, the launcher also tells our server how the connection to the relay ended: over which port it worked, that nothing answered, or that it was refused. It does so only while usage reports are on. The result arrives over your signed-in room connection. The server adds it to a daily count for each game right away and stores nothing else about it: not your account, install identifier, IP address or room. Until you leave the room, it remembers only whether a failed and a working connection of yours were counted, so that neither is counted twice. It also counts how often a connection worked after a failed one. The daily counts are deleted after 400 days.

The launcher asks our server for short-lived credentials to use the relay. The server counts for each hour and each game how many it gave out and how many requests it refused because a player had reached the hourly limit. It counts them whether or not usage reports are on, and stores no account, IP address or room with the count. The hourly counts are deleted after 90 days.

The launcher has no setting to turn usage reports off. Setting the environment variable `SWOFTY_USAGE` to `0` stops all of them, and the relay result with them. Set it for your whole user account and restart the launcher and Steam, because a game started from Steam reads it from there. It doesn't stop anything else the launcher sends: what multiplayer rooms need, including the hourly count above, your sign-in, laps and replays, logs you send, update checks, addon downloads and the advertising in section 4.

We use this to count active installs, see which versions are in use, see which addons are played, measure crash rates and see how often the relay can't be reached.

## 2. Information you choose to send

- **Logs.** If you press Send Logs, the launcher sends its log files, the name you enter and your description of the problem, so that we can diagnose it.
- **Accounts and leaderboards.** If you sign in to the launcher, we store your account name and the laps and replays you submit, and show them on public leaderboards.
- **Car setups.** We store the car setup of the laps you submit. Others see it only if Share Car Setup was Yes in Time Trial when you set the lap (it is No until you change it). It then shows with your account name to anyone, on the leaderboards, lap and profile pages and the Setups page. Changing it back to No applies to later laps only. You can ask us to remove a setup you already shared.
- **Addon publishing.** If you publish an addon, we store your publisher account details and the addon you upload.
- **Shared profiles.** If you share a profile, we store it with your account: its title, which Addon Browser addons it turns on and in which order, their versions and settings, the settings of the built-in addons and its shader. Anyone with the link can see it and your account name. When someone adds a shared profile, we store a keyed hash of their IP address, only to count each address once, and nothing else about them. When you stop sharing, the profile and those hashes are deleted, and only the link's code is kept so it is never reused. A shared profile we take down for breaking the rules is kept so that we can review it.

## 3. Discord bot

Our bot runs in our Discord servers. It uses member IDs, names, avatars and roles to give roles and access, and stores them on our server for multiplayer access, leagues and support. It also stores:

- the ID of each member who has posted in our main server, to detect image spam;
- the text, author and attachment links of messages that mention or reply to the bot, or that ping the owner for support, and of the messages they reply to;
- the log reports the launcher posts to our Discord server;
- addon posts in our beta testing channel, which the launcher shows as previews.

The bot reads other messages to check league posts, detect spam and remove unwanted pings, and does not store their text. It does not read your Discord status or activity.

Staff may use an AI assistant to read and answer log reports and support messages, including help threads. We do not sell Discord data or use it to train AI models.

## 4. Advertising

The launcher shows advertising through a web page that it loads in an embedded browser panel. Advertising is provided by RevIQ and its advertising partners, which include Google. When an advert loads, these partners may:

- receive your IP address, browser type and approximate location;
- set or read cookies and similar identifiers;
- use that information to choose, limit and measure adverts, and to detect fraud.

Where the law requires consent for personalised advertising, you are asked before it is used, and you can decline. Google explains how it uses information from sites and apps that use its services at [policies.google.com/technologies/partner-sites](https://policies.google.com/technologies/partner-sites). You can also manage interest-based advertising at [youradchoices.com](https://youradchoices.com/) and [youronlinechoices.eu](https://www.youronlinechoices.eu/).

## 5. What we do not do

- We do not sell the usage data described in section 1.
- We do not collect your game account password or payment details.

## 6. Keeping and deleting data

Usage reports are kept in aggregate form for statistics. You can ask for data linked to your launcher account, logs you sent, addons you published, or profiles or car setups you shared to be deleted.

Data the Discord bot stores has no fixed deletion date. You can ask for it to be deleted by giving us your Discord user ID.

## 7. Children

The launcher is not directed at children under 13, and we do not knowingly collect personal information from them.

## 8. Changes

We may update this policy. The date at the top shows the latest version.

## 9. Contact

Privacy questions and deletion requests can be raised on the [project's GitHub page](https://github.com/Swofty-Developments/SwoftyLauncher) or with staff in our Discord server.
