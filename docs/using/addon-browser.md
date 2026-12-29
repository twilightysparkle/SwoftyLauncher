---
title: Discover
description: Finding, installing and starring community addons in the launcher's Discover section - search, categories, sorting, filters, media, creators, updates and publishing your own.
---

# Discover {#addon-browser}

**Addons**, the first tab of **Discover**, lists the addons creators publish to Swofty Launcher. Every version is reviewed before it's listed.

## Find an addon

The page opens on **All**: one row per category, in the order of the category tiles (Seasons, Tracks, Cars, Helmets, Shaders, Career, AI, Performance, Utility, Other). A category with no addons has no row. Each row shows the category's addon cards in the chosen sort order, up to 24, with its count at the top.

- Drag a row sideways with the mouse, anywhere on it, cards included. The row follows the pointer and glides on a little when you let go. A drag is never a click on a card; a plain click still opens the addon. A mostly vertical drag scrolls the page instead.
- You can also scroll a row with the mouse wheel while holding Shift, with a trackpad swipe, with the Left and Right keys, or with the arrow buttons at the top right of the row. The arrows move by whole cards and stop at the ends. A fade at the edge of a row shows there are more cards past it.
- **See all** opens that category's addons as a grid. A row with more than 24 addons ends in a **See all** card.

Above the rows, a strip of category tiles shows each category's glyph, name and addon count, in the same order as the rows. Select a tile to show only that category; the selected tile is highlighted. Select **All** to return to the rows. Searching, choosing a filter or picking a category replaces the rows with a grid of the matching addons.

- **Search:** matches names, ids, creators, categories, types and descriptions, and tolerates one typo in longer words. `author:<name>` and `category:<name>` narrow it down. Creators that match show above the addons. A search from All covers every category, and a search inside a category covers that category.
- **Sort:** Most stars, Most downloads, Trending (downloads in the last 30 days), Recently updated, Newest and Name. While you search, the order is Best match.
- **Filters:** type, state (installed, not installed, update available, starred by you, works with this launcher), platform (All, Steam, EA, Not tested), creator, and **Hide addons that run code**. The platform filter starts on **All**; Steam, EA and Not tested can be ticked together, and **All** clears them. A filter chosen on All applies to every category.

Every card shows a tag for each platform its creator tested the addon on: **Steam**, **EA**, or both. An addon whose creator lists none shows **Not tested**. The tag appears on the addon's page too. A tag never stops an install.

Select an addon for its description, a 30-day downloads chart, its file size and checksum, the launcher version it needs, and every version's changelog. When the creator lists the addon's source code, a **Source code** button opens it; an addon without one has no button, and an installed addon's page shows **Not listed** under **Source code**. **More from** lists the same creator's other addons.

An addon's page, a creator's page and **Creators** have a **Back** button pinned at the top that stays in view while the page scrolls. It returns to where you came from, scrolled where you left it, with your search and filters kept. **Escape**, **Alt+Left** and the mouse's back button do the same.

### Media {#media}

An addon whose creator added pictures, videos or video links shows a **Media** card at the top of its page: the selected item, its caption, and a row of thumbnails to pick from.

- Videos and video links show a play button. Selecting a video opens it in your browser, and selecting a video link opens it on YouTube, Vimeo or Streamable. Selecting a picture opens it full size in your browser.
- The launcher plays nothing itself and loads nothing from YouTube, Vimeo or Streamable. Pictures, video posters and video thumbnails come from the Swofty registry, the same place as the addon.
- The pictures load when you open the addon's page, and are kept in `cache/registry/media` in the data folder, up to 256 MB.
- Offline, or when the registry can't be reached, the card is hidden.

## Install one

Select **Install**. The launcher queues the newest version that works with your launcher, checks its size and SHA-256, and installs it switched off in the profile you selected. A download card slides down under the top bar while the install runs. Select it to open **Downloads**. An addon marked **Runs code in the game** includes native code that runs inside F1 25.

## Downloads {#downloads}

The **Downloads** page lists Discover installs and updates, including **Update addons** jobs. Each row shows its status and any error.

The download card hangs under the top bar, at the centre of the page, while a job is queued or active. It names the addon being installed, shows its progress and adds **+N more** when other jobs wait. It slides away a few seconds after the queue empties and stays hidden on the **Downloads** page. A failed install keeps the card visible in a warning colour until you select **X** or open **Downloads**. There is no Downloads entry in the top bar; open the page from the card or from the links in Discover.

- **Concurrent jobs** sets how many installs can run at once, from 1 to 10. The default is 2. An install occupies a slot while it downloads its required addons, verifies files and installs them. Changing the limit does not interrupt an active job.
- **Remove** takes a queued job out of the queue. It cannot stop an active install.
- **Retry** starts a failed job again. If its version is no longer available, **Request current version** queues the current compatible version instead.
- **Clear finished** removes completed and failed rows. It leaves queued and active jobs alone.

The launcher remembers the concurrency limit, but clears the queue and history when it closes. If you close it while jobs are pending, it warns that active work will be interrupted and queued jobs lost. An interrupted install or update leaves the addon at the version it had, and the next start deletes the unfinished copy and writes the job's result to `state/registry.log`; **Play** stops with a **Reinstall** button when a file the build or the game loads from an addon that is on is missing, empty, all zeros, or no longer what its install wrote. Launcher updates and other downloads do not appear on this page.

An installed addon joins every modded profile, turned off, whichever profile was active when you queued it.

### Requirements {#requirements}

An addon can require other addons (its manifest's [`requires`](/reference/addons/manifest#requires-conflicts-load-after)). Installing it installs them too, first:

- A required addon you have at a matching version, or one built into the launcher, stays as it is.
- A required addon you don't have, or have at a version that doesn't match, comes from Discover: the newest version that matches and works with your launcher. A required addon's own requirements install the same way.
- When a required addon isn't in Discover, no version of it matches, or replacing yours would break another addon you have, the launcher refuses the install and names the unmet requirements. If an install fails after a required addon was installed, that addon stays installed; **Downloads** lists it in the failed result.

The addon's page lists **Also installs** with the other addons the install brings, and its card shows the same line. **Downloads** shows the current requirement and progress, and **Activity** records what else was installed. Each version in **Versions** lists what it requires.

### If a download fails {#if-a-download-fails}

When the connection drops or breaks partway through a download, the launcher waits a few seconds and asks for the rest of the file. It gives up after four tries in a row that bring no new data, or twelve tries in all. The finished file is still checked against its size and SHA-256.

When it keeps breaking, the install fails with **the connection kept breaking during the download**. Antivirus HTTPS or web scanning, a VPN or a proxy usually causes it:

1. Turn off your antivirus's HTTPS or web scanning, or add an exclusion for Swofty Launcher.
2. Turn off any VPN or proxy.
3. Select **Retry** on Downloads. If it still fails, try another network, such as a phone hotspot.

The error's second line holds the network error, and `state/registry.log` in the data folder keeps it.

## Updates

When an installed addon that is on in your active profile has a newer version, an **Update addons** link appears next to **Play**, with the updates listed. This includes an addon you installed from a file. An import with the id of an addon in Discover gets no updates and shows **Your import v1.0.0 has this id** instead of **Install**; remove the import on the **Addons** page to install that addon. Updates for addons that are off are listed here and on the Addons page without changing **Play**, unless **Update turned-off addons** is on in [Settings](/using/settings#general). See [Updating](/using/updating#addon-updates). An update leaves an addon on or off, and in its place in the load order, as it was.

## Stars

Select the star on an addon to star it. The launcher keeps your stars and syncs them with the registry, so they follow you to another network. Each person counts once per addon.

## Creators

Select a creator's name, or open **Creators**, for their page: their bio and links, their totals, and every addon they've published.

## Publish your own

Creators with the **Swofty Launcher Addon Creator** role on the [Swofty Discord](https://discord.swofty.net) publish on the [Publish page](/publish/). Sign in there with Discord, or with the email account you use in the launcher; for an email account, ask Swofty in the Discord to turn publishing on. Each version goes to review first, and appears in Discover once it's approved.

A new addon's id starts with a namespace of yours, such as `yourname.my-addon`: your Discord username, or up to 3 team or brand names you claim by publishing the first addon in them. An email account has no username namespace, so it claims one. Only you can publish new addons in your namespaces. The site lists your namespaces above the upload box, and a refused id comes with the namespaces you can use and a suggested id. Addons published before namespaces keep their ids ([`id`](/reference/addons/manifest#identity)).

### Publish with others {#co-publishing}

Up to 4 people can publish one addon. It shows on each of their creator pages with all their pictures, and its downloads and stars count in full for each.

- Open the addon on the [Publish page](/publish/) and choose **Publishers**. Invite someone by their exact Discord username, Swofty handle or user id, or pick a friend.
- Nobody is added without saying yes. The invited person answers under **Invitations** on the [Publish page](/publish/). Accepting needs the Addon Creator role. An invitation runs out after 14 days, takes one of the 4 places while it's open, and any publisher can take it back.
- Every publisher has the same rights: publish versions, edit the page and gallery, unlist, yank, moderate comments, invite and remove.
- Any publisher can remove another or leave. The original publisher, who published the first version, can't be removed by the others, and the last publisher can't leave.
- Someone who is removed or leaves loses all rights at once. The versions they published stay.

### Gallery {#gallery}

Each addon under **Your addons** on the [Publish page](/publish/) has a **Gallery** section. What you add there shows on the addon's page as [Media](#media), for every version.

- **Pictures:** PNG, JPEG or WebP, up to 5 MB and 8192 pixels a side.
- **Videos:** MP4 or WebM, up to 100 MB. The page takes a frame from the video as its poster.
- **Video links:** YouTube, Vimeo or Streamable. The video's title becomes the caption, and its thumbnail is copied to the registry. Private videos are refused.
- Drop files on the gallery, or select **choose files**, to upload one or more at once. Paste a link and select **Add link** for a video link.
- Up to 12 items, and up to 30 added to one addon in a day. The same picture, video or link can't be added twice.
- Each item has a caption of up to 200 characters, saved when you press Enter or leave the field. The arrows change the order, and the bin deletes the item.
- Pictures lose their location, camera and other hidden data when they're uploaded.
- Items show in the launcher as soon as they're added. Swofty can remove an item, and the gallery then shows it as removed with the reason.

## Activity and offline use

**Activity** lists the last 50 catalog refreshes, star syncs, installs and updates, with their results. Offline, the page shows the addons from the last refresh and says when that was. Everything it does is also written to `state/registry.log` in the data folder, which **Send Logs to Developers** includes.
