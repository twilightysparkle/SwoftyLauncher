---
title: DB Editor
description: Edit an F1 Manager 2024 career save in the launcher. Drivers, staff, teams, facilities, the car, parts, the calendar, regulations and every other table of the save's database, with a backup before every save.
---

# DB Editor

The **DB Editor** tab, right of **Library**, edits your F1 Manager 2024 careers: drivers, staff, teams, cars and the calendar, and every other table of a career's database. Every edit is written to the save by itself, after a backup. See [Autosave and undo](#autosave-and-undo).

<!-- TODO(docs): from the career lane's launcher page (apps/launcher/src/features/save_editor/, ef6475acf) and career core. Screenshots are the career lane's docs-f set on the sample career (proof/career/docs-f-*, 04:10 2026-12-13), the bottom bar cropped (the docs sandbox had no core). They predate career 958611970 (feat b9fa06c26), so they show the old team names (Red Bull Racing, Mercedes AMG Petronas F1, AlphaTauri, Alfa Romeo Racing) where the launcher now shows the game's (Red Bull, Mercedes, RB, Kick Sauber, Frontier Racing for an unnamed custom team): the news-desk, inbox and pit-crew shots are retaken on feat adb9919be (proof/preview/adb9919be/a-03, a-04, a-05; the pit crew table without the duplicate column), and the saves, teams and take-seat shots too (b-01, b-03, b-10). Other docs-f shots may still show an old team name. Every section is proven in game (career runs 20261212-143149 and 163206, editor-race 142832). -->

## Pick a save

**CAREER SAVES** lists the career saves in the game's saves folder, newest first. **Open** opens one.

![CAREER SAVES with one card: Team Principal, Red Bull, 18 Feb, 2024, Race 1 of 24, autosave.sav](/screenshots/f1-manager-2024/db-editor-saves.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

Each card has the manager, the team, the career's date and race, the career's type, a bar for how far the season has gone, the file, when it was saved and its size. The type is `F1 Manager 2024` for the game's own career, or such as `2021 Season · SWOFTY 2021` for a [career type](/f1-manager-2024/registries/career) a season addon adds.

```text
Windows   %LOCALAPPDATA%\F1Manager24\Saved\SaveGames\
Linux     <Steam library>/steamapps/compatdata/2591280/pfx/drive_c/users/steamuser/AppData/Local/F1Manager24/Saved/SaveGames/
```

- `save0.sav`, `save1.sav` and on are the game's save slots, and `autosave.sav` its autosave. `customisation.sav` holds liveries and isn't listed.
- **Open saves folder** shows the folder, **Backups** the backups, and **Refresh** reads the folder again.
- With no folder, the page says **F1 Manager 2024's saves weren't found**: play the game once, save a career, and press **Refresh**. With a folder but no career save yet, it says **No career saves yet**.

## Sections

The sidebar groups the sections:

- **CAREER**
  - **Career**, one sheet of fields: your first and last name, the team's balance and the board's confidence. The team, the date and the season are shown.
- **PEOPLE**
  - **Drivers**: name, driver code, race number, nationality, date of birth, team, seat, salary, contract end, the next contract's team, salary and end, retired, retirement age, morale, improvability, aggression, marketability, super licence, and every rating, such as **Cornering** or **Overtaking**.
  - **Technical chiefs**, **Race engineers**, **Heads of aerodynamics**, **Sporting directors**: name, nationality, date of birth, team, salary, contract end, the next contract's team, salary and end, retirement, morale and every rating. The game shows a race engineer's stats with its own bonuses on top: a **Composure** of 90 here shows as 96 in the game.
- **TEAMS**
  - **Teams**: each Formula 1 team's balance and engine. Changing a customer team's engine fits that supplier's engine, ERS and gearbox to its car; works teams keep their own. Its cost cap, what it has spent and has left, its drivers and salaries are shown.
  - **Facilities**: each building of each team: level, condition and state. Condition is how worn a building is; 100% is new.
  - **Pit crew**: each team's pit crew: every rating. The month's starting value moves with it: the game's crew screens count training from there.
  - **Team history**: what each team won before the career started: constructors' and drivers' titles, wins, poles, podiums, fastest laps, points, race starts, first season, first and last win. The game adds what it wins in the career on top: **Titles in this career** and **Wins in this career** are shown.
  - **AI priorities**: the list every AI team works down from the top, one step at a time: hire staff, develop a car part, upgrade or refurbish a building, or wait for the steps above. Each step has its goal: **Part rating goal** and **Development speed**, **Building**, **Building level** and **Refurbish below**, or **Staff role** and **Staff rating goal**. A step that waits holds the list until the steps above it are done.
  - **Car performance**: each part on each team's car: the figure and score of every stat the game uses. Figure is the stat in the game's own unit and Score its value out of 1000; changing the figure moves the score with it. The bars compare every team's score out of 100. **−** and **+** beside a score move it by 5, or 25 with Shift, between 0 and 1000; the pair beside a part's name moves every stat of that part on that car.
  - **Parts in stock**: each built part: its condition.
- **SEASON**
  - **Calendar**: the season as a card for each round: its date, track, weekend format and weather. Finished rounds can't be changed. **Table view** shows every field of the races as a table. See [Calendar](#calendar), [Swap tracks](#swap-tracks) and [Add a round](#add-a-round).
  - **Weather director**: the sky and temperature of each weekend. See [Weather director](#weather-director).
  - **Race results**: this season's Formula 1 drivers in championship order: position, team, points, wins, and their finish in every race run, or `DNF`.
  - **Constructors**: this season's teams in championship order: position, points, wins, podiums, poles and retirements.
  - **Career records**: each driver's championships, starts, wins, podiums, poles, points, fastest laps and sprint wins.
  - **Race results**, **Constructors** and **Career records** are read only.
  - **Regulations**: the current value of each rule, between its lowest and highest.
- **STORIES**
  - **Inbox and News desk**: the career's mail, and stories you write into it. See [Inbox and News desk](#inbox-and-news-desk).
- **DATABASE**
  - **All tables**: every table of the career's database as the game keeps it. It warns: `Not proven in game: an edit here may be undone or stop the game. The sections hold the edits a test run showed the game takes.`

![The Career section as one sheet of fields](/screenshots/f1-manager-2024/db-editor-career.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Teams: each team's balance, engine, cost cap, drivers and salaries, with the game's names such as RB and Kick Sauber](/screenshots/f1-manager-2024/db-editor-teams.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Facilities: each building's level, condition and state](/screenshots/f1-manager-2024/db-editor-facilities.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Pit crew: every rating of each team's crew](/screenshots/f1-manager-2024/db-editor-pit-crew.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Team history: each team's titles, wins, poles, podiums, fastest laps, points, starts, first season and first and last win](/screenshots/f1-manager-2024/db-editor-history.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![AI priorities: Step 1 to Step 5 hire staff, then steps that refurbish each building below 20% or 10%](/screenshots/f1-manager-2024/db-editor-ai.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Car performance: each part's figure and score, with bars across the teams](/screenshots/f1-manager-2024/db-editor-car.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Parts in stock: each built part's condition](/screenshots/f1-manager-2024/db-editor-parts.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Calendar: the season's races with their weather](/screenshots/f1-manager-2024/db-editor-calendar.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Regulations: each rule's current value](/screenshots/f1-manager-2024/db-editor-regulations.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![All tables, with its warning](/screenshots/f1-manager-2024/db-editor-tables.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

**Search** keeps the rows that have every word of the search, with or without accents: `perez` finds Pérez. Names show as the game spells them. The sidebar counts each section's matches, and the search stays as you move between sections. **All tables** counts the tables whose name matches.

![A search for ferrari: Pit crew shows 1 of 10, and the sidebar counts Drivers 9, Teams 3, Facilities 16](/screenshots/f1-manager-2024/db-editor-search.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

## People

The **PEOPLE** sections show **Cards** or a **Table**. The cards are grouped by team, then **Without a team** and **Retired**, with **Your team** on yours. Click a card for the person's **PROFILE**, **CONTRACT**, **STATUS** and **RATINGS**.

![Drivers as cards, grouped by team](/screenshots/f1-manager-2024/db-editor-drivers.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![Technical chiefs as cards](/screenshots/f1-manager-2024/db-editor-chiefs.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

The cards show each person's face and flag, and each team's logo, from your copy of the game. A career of a season addon that is on shows that season's team names and logos in the editor, in Formula 1 and the junior series; your own created team keeps its name, and nothing is written into the save. A person the game has no face for shows their initials on their team's colour. A driver's card shows their race number, such as `#44`. **Teams**, **Pit crew** and **Constructors** show each team's logo beside its row, and **Race results** and **Career records** each driver's face.

<!-- TODO(docs): faces, logos and flags from the career lane's career/art.rs and save_editor/people.rs (6c89329be, b137d56f5, a0ad66217); future contracts from 923437442. -->

**Compare** on up to four people of a section puts their ratings **Side by side**, with their **Average**. **Clear** empties it.

With two drivers in **Compare**, **Swap seats** swaps their race seats: each takes the other's team, seat, car number and race engineer. Both must have a race seat, in the same series.

### Create a driver

**+ New person**, above the cards, adds `New Driver` without a team, with each rating, such as **Cornering**, at the game's default of 50. In the other **PEOPLE** sections it adds `New Chief`, `New Engineer`, `New Aerodynamicist` or `New Director`. Give them a name, a code, a nationality and ratings in the panel.

Each new person gets a face of their own from the game's made-up people, and keeps it when you change their details.

Under **FACE** in the panel, the arrows go through the game's faces for the person's age, and **Gender** switches between men and women. This works for everyone the game or you made up, and for copies of real people. Real people keep their picture. The pictures come from your own copy of the game.

![New Driver without a team, open in the panel](/screenshots/f1-manager-2024/db-editor-new-person.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

In a person's panel, the copy button adds a copy of them, without a team. The bin takes a person away: only someone with no contract and no record in the game, such as one you made and haven't seated.

With a person without a team and one with a seat in **Compare**, **Take the seat** gives the first the second's seat: the contract, the car, a race number for an F1 driver who has none, the super licence F1 asks for and the race engineer. A retired person comes out of retirement. The other is then without a team. The **Team** field only changes a contract someone already has, so this is how a person without a team or a retired one gets a seat. A driver who takes a race seat gets a line in the season's standings.

![Side by side: New Driver and Sergio Pérez, with Take the seat](/screenshots/f1-manager-2024/db-editor-compare.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

![New Driver in Red Bull's seat 2 with number 8, Sergio Pérez without a team](/screenshots/f1-manager-2024/db-editor-take-seat.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

A driver's **Number** takes 1 to 99. The number they had goes free. Number 1 is the champion's and stays theirs beside their own:

```text
"100" is not a race number: they go from 1 to 99
number 44 is Lewis Hamilton's
New Driver has no F1 seat, so no race number
```

## Weather director

**Weather director**, under **SEASON**, lists each weekend of this season, such as `Round 1 · Bahrain`, with its race day, weekend and chance of rain, and the sky and temperature of its three days:

```text
Practice        Practice °C        Friday
Qualifying      Qualifying °C      Saturday
Race            Race °C            Sunday
```

The sky is **Sunny**, **Partly cloudy**, **Cloudy**, **Light rain**, **Rain** or **Heavy rain**. The game reads the weekend's weather when the weekend starts, for its forecast and the sessions. A weekend under way or run keeps its weather and can't be changed.

<!-- TODO(docs): the Weather director is the editor-race lane's sections/race.rs (c685ef6e7, 73fcaa2a6), proven in run 20261212-142832-editor-race (Bahrain: Friday heavy rain, Saturday moderate rain, race 16.0 °C in the Strategy Prep mail). The docs-f shots were taken before it was offered and don't show it in the sidebar: add a shot of it. -->

## Calendar

**Calendar** shows the season as a card for each round: `R3 · 8 Mar`, its track and flag, **Sprint** or **Normal**, **Pending**, **In progress** or **Finished**, **Custom** for a [custom track](/f1-manager-2024/guide/tracks), and its weather. **Season** and **Table view** switch between the cards and the table of every field.

A round that has been run is locked, and says why. Click any other round to open its panel:

- **Weekend format**: **Sprint** or **Normal**. `Formats are fixed once the season's first race starts.`
- **Weather**: **Practice**, **Qualifying** and **Race**, each with a sky to pick: **Sunny**, **Partly cloudy**, **Cloudy**, **Light rain**, **Rain** or **Heavy rain**, and the temperature.
- **Track**: the tracks the round can take. See [Swap tracks](#swap-tracks).

Click the round again, or the close button, to close the panel.

## Swap tracks

A round's **Track** lists **Your custom tracks** (the tracks of the [track addons](/f1-manager-2024/guide/tracks) that are on), **On this calendar** and **Other tracks**, each with the game's photo, filtered by **Search tracks or countries**. A track says `R3` when it is on the calendar, and `Not on the calendar` when it is a custom track the career doesn't race yet. Pick one to see the round before and after:

- A stock track replaces the round's track. **Replace**: `Round 1 keeps its date and format and takes the weather Bahrain usually has.`
- A track already on the calendar trades rounds with the round you picked. **Swap**: `Rounds 2 and 3 trade tracks, each with its weather. Both keep their dates and formats.`
- A custom track the career doesn't race yet is put into the career, then on the round. **Put in**: `Puts Bahrain Reverse into this career, then on round 1, which keeps its date and format. No round is added.`

The round keeps its date and format. **Undo** takes the change back.

![Swap tracks: Bahrain Reverse not in this career yet, round 1 Bahrain picked and Bahrain Reverse as its new track](/screenshots/f1-manager-2024/db-editor-swap.png)

![Rounds 2 and 3 trading tracks: Jeddah to Albert Park and Albert Park to Jeddah, with round 1 already Bahrain Reverse](/screenshots/f1-manager-2024/db-editor-swap-trade.png)

With a custom track ready and no round picked, the page says `Custom tracks ready: Bahrain Reverse. Pick a round to put one in its place, or choose Add a round.` Without a track addon on, **Your custom tracks** says **No custom tracks yet** and **Open Library** goes to the addons.

A round whose track the game has no level for, such as one left at the Sochi or Paul Ricard slot by an older track addon, says so: `Round 1 is at the Sochi slot, which no track addon on fills, so the game has no track to race there. Turn the track's addon on in Library, or swap the round to another track.` A round that can't change says `Its track is fixed:` and why.

<!-- TODO(docs): the career lane's core career/swap.rs and calendar.rs swap, the launcher's save_editor/swap.rs (the Season view and round panel are 594d82312, Put in on a picked round cd482ad41), the CLI's career tracks and swap-track. Proven in run 20261213-033211-career: Bahrain Reverse swapped into round 1 of the sample career, raced live to lap 9 of 33. The two shots are proof/career/docs-swap-03 and 05 from the earlier swap page (sample career): they show the old Swap tracks layout and name Bahrain Reverse 0.1.4; retake against the round cards when a box run has room. The unfilled-slot line is not in a shot. -->

## Add a round

**Add a round**, at the top of **Calendar**, adds a track to this season as a new round, and no round is replaced. Pick the track, then the day under **Pick the day**: the free Saturdays and Sundays, at least a week from today. A custom track the career doesn't race yet is put into the career first.

`Adds Bahrain Reverse as round 4 on 23 Mar, 2025. No round is replaced.`

A custom track at an id of its own also offers **This season only** and **Every season**: `It comes back every season in week 12.` **Add round** adds it. A stock track already on the calendar can't be added again: `Already on this calendar`. When the season can't take a round, the tracks say `No round can be added:` and why, such as `the 2025 season has started: races are added and taken off before its first race`.

A round goes on a Saturday or Sunday, at least 6 days from another round and a week before the season's end. A season takes up to 40 rounds.

**Take off**, in a round's panel, takes the round off this season's calendar, and the rounds after it move up: `The round is off the calendar.` Only a round of the current season that hasn't started and has nothing the game wrote for it comes off, and a season keeps at least one round. Otherwise it says why, such as `This round can't come off: round 14 has started or been run.` **Undo** puts it back.

<!-- TODO(docs): from career/rounds.rs (add_round, MAX_ROUNDS 40, LEAD_DAYS 7, END_DAYS 7, free_days, free_weeks, add_to_every_season) and swap.rs career_add_preview. The sample strings are the code's templates with example values: the round number, date and week are illustrative. Not shown in a shot. Taking a round off is Take off in the round panel (swap.rs career_remove_round -> Career::remove_round) and the CLI's remove-round; not shown in a shot or proven in game yet. -->

## Inbox and News desk

**Inbox and News desk**, under **STORIES**, lists the career's mail, newest first, with how many are unread: `6 mails · 2 unread`. The game's own mail is in the game's English, read from your copy of the game, and dates are as the header writes them, `18 Feb, 2024`. **Search** filters it. Click a mail to read it with its cards and links.

![The inbox: 1 mail, 1 unread, First Day from Bernadette Arnaud on 18 Feb, 2024](/screenshots/f1-manager-2024/db-editor-inbox.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

- **Mark read** and **Mark unread**, and **Delete**, on each mail. Mail the game still waits on, such as a question it waits for an answer to or a mail it waits for you to read, says **Waits for an answer** or **Waits to be read**, and can't be deleted: `The game still needs this mail`.
- **Deleted (2)** lists the mail you deleted. **Restore** puts one back, also after it has been written.
- **Clear read mail:** deletes the read mail of a category in one go, except mail the game waits on or keeps pinned.
- **Deleted careers' texts** lists the careers whose saves are all gone but whose texts or deleted mail the launcher still keeps. **Move 2 careers aside** puts their files in a dated folder. Nothing is deleted.

### Write a story

**Write a story** opens the News desk:

```text
News article | Mail
FROM          Swofty News · FIA · The board · a team
OR A DRIVER   any of the 20 race drivers
HEADLINE      Verstappen: we are ready for Bahrain
STORY         The story. A blank line starts a new paragraph.
PICTURE       No picture · Team principal · Starting grid · Headquarters · FIA logo · F1 logo
              Add the sender's card (a driver) · Add the team's card (a team)
              Important: the game waits until it's read
```

![The News desk: News article or Mail, the sender, headline, story, picture and Important](/screenshots/f1-manager-2024/db-editor-news-desk.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

A driver's face or a team's logo shows on the mail in the game. **Add to the inbox** puts the story in the career, and the editor writes it into the save with the other edits.

![The game's inbox with stories from Swofty News, the board, the FIA and Max Verstappen](/screenshots/f1-manager-2024/news-inbox.png)

![Verstappen: we are ready for Bahrain, with a picture and his card](/screenshots/f1-manager-2024/news-article.png)

The command line does the same:

```sh
swofty --game f1_manager_24 career news inbox save1                       # the mail, newest first
swofty --game f1_manager_24 career news read save1 412
swofty --game f1_manager_24 career news post save1 --from fia --subject "Technical directive for the 2024 season" --body "…"
swofty --game f1_manager_24 career news post save1 --story story.json    # a whole story; `career news example` prints one
swofty --game f1_manager_24 career news pictures                          # the pictures a story can show
swofty --game f1_manager_24 career news mark save1 412 413 --unread
swofty --game f1_manager_24 career news delete save1 412
swofty --game f1_manager_24 career news bin save1
swofty --game f1_manager_24 career news restore save1 412
swofty --game f1_manager_24 career news clear save1 news                  # the read mail of a category
swofty --game f1_manager_24 career news cleanup --yes                     # moves the texts of careers with no save left aside
```

`--from` takes `swofty`, `fia`, `board`, `team:<TeamID>`, `staff:<StaffID>` or `name:<any name>`. `--important` makes the game wait until it is read, and `--dry-run` shows the story and writes nothing.

<!-- TODO(docs): pinning is left out (editor-news may hide the Pin button). The Inbox and News desk are the editor-news lane's core career/news.rs and launcher save_editor/desk.rs, offered in 3368c8eda (PROVEN), race drivers only 5f7be4148; proven in run 20261212-142836-editor-news (six mails, cards, pictures, read, restore, one day advanced). The in-game shots are proof/editor-news/20261212-142836-editor-news/03 and 04 (sample career). the card checkbox shows only for a driver or a team (desk.rs card_label). The game's English for mail and the header's dates are editor-news 62f62be68 and 669872979 (in feat 2e5a4a206); without a copy of the game a mail shows its key's words ("Mail welcome to f1 subject"). The launcher shots of the Inbox and the News desk are preview adb9919be a-03 and a-04 (sample career, bottom bar cropped). Text with | [ ] is refused until the string-route proof (5c6d52a9e, not in feat). -->

## Change a value

Click a value and type, then press Enter or click away. A choice, such as a team or a nationality, takes a name from its list. A date takes `YYYY-MM-DD`. A percentage takes `55` or `55%`. A name is saved as the game saves the names of drivers you create, and can't hold `|`, `[` or `]`.

The editor checks each change against the game's rules before it takes it:

```text
Staff_PerformanceStats.Val takes 0 to 100, not 140
Staff_Contracts.PosInTeam takes 1 to 20, not 0
Staff_DriverData.HasSuperLicense takes 0 or 1, not 2
Races.Day: 2026-03-08 is not in 2025
Regulations_Enum_Changes.CurrentValue takes 1 to 3, not 5
not saved: two drivers have seat 1 of Ferrari
not saved: a track is on the calendar of 2025 twice
Staff_Contracts row 412 would point at a row Teams doesn't have
```

A key column, which other rows point at, and binary data don't change.

**Set a field on 168 rows**, above a section, sets one field on every row it shows: pick the field, type the value, then **Set 10 rows**. Search first to set it on fewer rows. Every row takes the value or none does, and it counts as one change.

![Pit crew: Jacks for every row shown: 90, with Set 10 rows](/screenshots/f1-manager-2024/db-editor-bulk.png)
<!-- TODO(docs): screenshot shows the pre-1.13 frame; retake -->

## Tools

**Tools** makes a change across the whole career, as one change:

- **Max facilities**: every building of your team at its top level, like new, with any work on it finished.
- **Equal cars**: every F1 team's car takes the grid's average for each stat of each part.
- **Underdog**: the slowest F1 chassis takes the grid's best value for each stat of each of its parts. The engine, ERS and gearbox stay their supplier's.
- **Export grid…** writes who holds every seat of every team, with their contract terms and race number, to a JSON file, such as `autosave-grid.json`: `Grid written to …`.
- **Import grid…** puts a grid into the career: everyone takes their seat, their contract terms and their race number.

![The Tools menu: Max facilities, Equal cars, Underdog, Export grid…, Import grid…](/screenshots/f1-manager-2024/db-editor-tools.png)

A preset with nothing to change says `The preset had nothing to change.`

A grid moves between careers of F1 Manager 2024: people and teams are matched by id and name. Its `seats` each name the team, the job (`0` for a driver), the seat, the person, the race number and the contract `terms`: `EndSeason`, `Salary`, `StartingBonus`, `RaceBonus`, `RaceBonusTargetPos` and `BreakoutClause`. An import names what it leaves out:

```text
New Driver isn't in this career, so is left out
New Driver doesn't get number 44: number 44 is Lewis Hamilton's
```

A person with seats in two series, such as an F1 reserve who races in F2, keeps them: `… has seats in two series, so … doesn't move to Ferrari seat 3`.

<!-- TODO(docs): presets from the career lane's core career/presets.rs (131bd7d70, offered in 102033e4a), grids from career/grid.rs (PROVEN, 102033e4a) and the launcher's jobs.rs career_preset, career_grid_export and career_grid_import (40c83aa5b); bulk edit from save_editor/grid.rs and Career::set_rows (a17cb48b5, BULK_PROVEN in 53116c5e9); undo from Career::undo (ccf92c94e) with the Undo button (624cf71ad) and Ctrl+Z (8078f91f5); search counts from 88fb556ad; Team history and AI priorities from sections/history.rs and ai.rs (d0f18019e), with the notes in grid.rs. All proven in career run 20261212-200015-career (max facilities, equal cars, underdog, grid import with Hamilton and Sainz swapped, pit crew bulk Jacks 95; history and AI by read-back after a day). Shots are proof/career/docs-t-02, 04, 08, 10, 11, 12 on the sample career (docs-t-02 and 04 cropped to the toolbar), bottom bar cropped. The grid lines are grid.rs's own texts (left out, numbers through transfer::number, two series); the examples' names are illustrative. Team colour and team name stay hidden (not shown in game). -->

## Autosave and undo

The editor writes every edit to the save a moment after the last one, and at once before the game starts, when you leave the page and when the launcher closes. The header says **Saving…** and then **Saved**, or `Not saved:` or `Couldn't save:` with the reason.

The first write of a session copies the save it replaces into `$DATA/games/f1_manager_24/career-backups/` as `<date>-<time>-<file>`, such as `20261212-214500-save1.sav`. The writes after it don't make a backup, so the backup is the save as it was when you opened it. The game's load screen shows the new date, team, manager name and next race.

- **Undo** takes back the last change, and says which: `Undo Preset: Equal cars`. **Ctrl+Z** does the same when no field has focus: `Undone: Preset: Equal cars`. It goes back up to 30 changes, until the editor writes them, or a discard or an import.
- **Undo changes since you opened it** puts the save back as the backup holds it, after a question: `Undo the changes made since you opened it?`, with **Keep my changes** and **Undo changes**. Every edit made since is lost.

![Undo Preset: Equal cars, over the Undo button](/screenshots/f1-manager-2024/db-editor-undo.png)

- **All saves** goes back to the list.

While F1 Manager 2024 runs, the DB Editor only reads. A career opens, but nothing in it can be changed or saved:

```text
F1 Manager 2024 is running. Close the game to edit careers: it keeps the loaded career and its next save would replace your changes.
```

The buttons say `Close F1 Manager 2024 to edit`. When the game closes, editing carries on. If the game saved the open career meanwhile, the editor reads it again: `F1 Manager 2024 saved save1 while it was open, so the editor read it again.` With changes not yet saved, it asks instead, with **Reload** and **Keep editing my copy**:

```text
F1 Manager 2024 saved this career while it was open. Reload it to drop your edits and see the game's save, or keep editing your copy: saving it then replaces the game's save.
```

The command line stops with `close F1 Manager 2024 first: it keeps the career it has loaded and its next save would replace this one` while the game runs.

<!-- TODO(docs): the career lane's 9cf882adc (save_editor/gate.rs: running_text, Gate::why, on_close, career_reread, career_gate_banner; the CLI's career.rs write). The read-only editor while the game runs is proven in the preview's run 20261213-040207-preview; the reload and the question after the game closes are not in a run yet, and there is no shot. -->

### A career an addon replaced

::: warning Not switched on yet
The released launcher doesn't make these copies yet.
:::

An addon can put another career in while the game runs. Your career is copied first, to the same folder, `$DATA/games/f1_manager_24/career-backups/`: `20261227-104530-before-addon-first-yourname.mod.sav`, with the time in UTC and the addon's id. `first` is the first copy of a game start, `career` another career of the same start, and `again` a later copy. The launcher keeps the `first` copies of the last 10 game starts, 8 of `career` and 4 of `again`.

To get one back:

1. Close the game.
2. Click **Backups** in the DB Editor to open the folder with the copies, and **Open saves folder** to open the game's.
3. Copy the file into the saves folder under a new name that ends in `.sav`, such as `save20.sav`, and click **Refresh**.
4. Start the game and load it.

When a copy can't be made, your career stays in the game and a message says why: `Your career couldn't be backed up`.

The game's saves are in Steam Cloud. Steam uploads a saved change at its next sync, and the backups stay on this computer.

## Export and import

**Export database** writes the career's database as a plain SQLite file, for another tool. **Import database** takes a SQLite file back as the whole database: `/home/you/save1.db is loaded in place of the career's database. It is written into the save in a moment.` It must be an F1 Manager 2024 career database:

```text
career.db is not an F1 Manager 2024 career database (it has no Staff_BasicData table)
```

An import replaces every change made before it.

## Command line

```sh
swofty --game f1_manager_24 career list                                   # the career saves, newest first, with their career type
swofty --game f1_manager_24 career start --type 2021                      # rewrite a fresh save into a career type's season
swofty --game f1_manager_24 career show save1                             # the career and its sections
swofty --game f1_manager_24 career show save1 --section drivers --search Norris
swofty --game f1_manager_24 career show save1 --table Staff_BasicData --offset 200 --json
swofty --game f1_manager_24 career edit save1 teams 2 balance 150000000   # a section's field, by the row id show prints
swofty --game f1_manager_24 career edit save1 pitcrew all stat32 90       # one field on every row, or on rows 1,4,7
swofty --game f1_manager_24 career set save1 Staff_DriverData 412 Aggression 80   # any table's cell, by its rowid
swofty --game f1_manager_24 career swap save1 12 38                       # two people's seats, by the row ids show prints
swofty --game f1_manager_24 career add-row save1 drivers --from 12        # a copy of a row, without a team
swofty --game f1_manager_24 career remove-row save1 drivers 412          # someone with no contract and no record in the game
swofty --game f1_manager_24 career remove-race save1 6                    # a race off this season's calendar, by the row id show prints
swofty --game f1_manager_24 career add-race save1 Monaco                  # a track on it, on the free weekend nearest its usual one
swofty --game f1_manager_24 career add-race save1 Jeddah --date 2025-03-29
swofty --game f1_manager_24 career add-round save1 "Bahrain Reverse" --date 2025-03-23   # a round at a track, a custom track's included
swofty --game f1_manager_24 career remove-round save1 127                 # a round that hasn't started, by the race id tracks prints
swofty --game f1_manager_24 career every-season save1 "Bahrain Reverse" --week 12   # a custom track back every season; --remove stops it
swofty --game f1_manager_24 career migrate-slots save1                    # rounds an older track addon left at Sochi or Paul Ricard move to its own id; --pick 8=44 answers a slot more than one addon had
swofty --game f1_manager_24 career prepare-track save1 --addon twilight.f1m-bahrain-reverse   # a track addon's slot readied, as a new career has it
swofty --game f1_manager_24 career tracks save1                           # the rounds and the tracks each can take, custom tracks included
swofty --game f1_manager_24 career swap-track save1 127 "Bahrain Reverse"  # a track on a round, by the race id tracks prints
swofty --game f1_manager_24 career weather save1                          # the Weather director: each weekend's sky and temperature
swofty --game f1_manager_24 career weather save1 --race 3 --day race --sky "heavy rain" --temp 16
swofty --game f1_manager_24 career weather save1 --preset wet             # dry, wet, wet-qualifying, reroll or chaos, for every race to come
swofty --game f1_manager_24 career results save1 3 race                   # a session's classification: race, sprint, feature, q1-q3, sq1-sq3
swofty --game f1_manager_24 career rewrite save1 3 race 12,7,38:dnf      # a new classification, by driver id: points, championships and records follow
swofty --game f1_manager_24 career standing save1 2024 12 250            # a driver's points in a season's championship; --team for a team's
swofty --game f1_manager_24 career release --slot 1                      # a stuck first-time tutorial turned off
swofty --game f1_manager_24 career preset save1 equal-cars                 # max-facilities, equal-cars or underdog
swofty --game f1_manager_24 career grid-export save1 --out grid.json
swofty --game f1_manager_24 career grid-import save2 grid.json
swofty --game f1_manager_24 career search save1 ferrari                   # rows in every section by their label, and tables by name
swofty --game f1_manager_24 career compare save1 save2                    # every cell and row the two hold differently
swofty --game f1_manager_24 career export save1 career.db
swofty --game f1_manager_24 career import save1 career.db
swofty --game f1_manager_24 career backups
```

A save is its name in the saves folder, such as `save1` or `autosave.sav`, or a path. `--dir` names another saves folder. `edit`, `set`, `swap`, `add-row`, `remove-row`, `add-race`, `remove-race`, `add-round`, `remove-round`, `every-season`, `migrate-slots`, `start`, `prepare-track`, `swap-track`, `weather`, `preset`, `grid-import` and `import` back the save up and write it at once. `prepare-track` gives the save the rows a track addon's slot needs, the ones a career started with that addon on has, and keeps the career's own; the addon may be off. It doesn't put the track on the calendar. `weather --race` takes the row id `show --section calendar` prints, and `--races 3,4` limits a preset.

`swap` takes two people of one kind. A free agent takes the other's seat.

`compare` prints one line per difference, tab-separated, up to `--limit 500`. The second save can also be a SQLite file:

```text
<table>	<rowid>	<column>	<value in save1>	<value in save2>
<table>	<rowid>	only in save1
```

The command line also makes edits no test run has shown the game takes yet, which the tab doesn't offer. `show` marks a field the tab offers with `*` and one it doesn't with `?`, and `edit` warns on one:

```text
note: no box run has shown F1 Manager 2024 takes a change of Colour yet
```

`add-race` and `remove-race` are older commands. Use `add-round` and `remove-round`, which the tab's **Add a round** also does.

`add-race` and `remove-race` change the current season's calendar before its first race. A season has at most 24 races, at least 6 days apart. A track goes on when the game has a race weekend for it, with that weekend's weather:

```text
the 2025 season has started: races are added and taken off before its first race
the 2025 calendar has 24 races, the most the game runs: take one off first
the game has no race weekend for Paul Ricard
```

<!-- TODO(docs): add-race and remove-race from the career lane's apps/cli/src/commands/career.rs (a4b38ce16) and core career/calendar.rs (a4fd99430); add-row, remove-row, the */? marks and the proof gate from ff669c12e, e05d336e7 and e4b1f2b60; dates as the game's top bar writes them 8aac3458e, edits counted on Save 1d22d2834, accent-free search and the game's name spellings a7baae470, decimals a1077ada4; the race number's setter 8ee15e6f7, offered in 6c014ca3c; New person, copy, remove and Take the seat offered in 20d15a067 (rows_proven on people), standings lines 471ba3af6, pit crew month start 95de5d2f6; Figure/Score from eb7e67028 and e35d7555b, the Career sheet from 75e309cb1, the game's stat names and the engineers' note b4b222a85. The Calendar's Add a round (not add-race) is the tab's way to add a round. Rewrite history (editor-race, CLI rewrite) is proven but has no UI: left out, with `standing`. The weather and results commands are editor-race's apps/cli career.rs. -->

The section ids are `career`, `drivers`, `chiefs`, `engineers`, `aero`, `directors`, `teams`, `facilities`, `pitcrew`, `history`, `ai`, `car`, `parts`, `calendar`, `weather`, `results`, `constructors`, `records` and `regulations`.

