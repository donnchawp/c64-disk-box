# C64 Disk Box: design

Status: approved 26 Dec 2026, being built.

Items marked *(my call)* were decided by Claude and are open to change. Everything else came from Donncha or was tested.

## Why

Assembly64 downloads a huge, regularly updated C64 library, but it is hard to see what an update brought. Reaching one file means opening several nested menus, which stay open and pile up. Years ago a friend posted a disk with a new demo, a game or two and a note. The app brings that back: each update becomes a small disk someone has chosen for you, with the whole box behind it.

## Goals

1. Open the app and see a disk made from the newest update: one demo, two games and a note.
2. Run anything in VICE with one click, using a VICE setup the user chose.
3. Browse everything in an update without seeing a folder tree.
4. Show a competition such as Transmission64 as one disk, across demos, graphics and music, with placings.
5. Stay small and light. Public, GPL-3.0, for Mac first, with experimental Windows and Linux builds.

## Not goals

- Replacing Assembly64. It is required and does all the downloading.
- Browsing the whole library, importing GameBase64, or driving an Ultimate 64. These may come later.
- Shipping games, demos, C64 ROMs or cartridge images.

## This would be a failure if

- It nags: no unread counts and no backlog of missed disks.
- It needs more clicks than Assembly64 to run something.
- It changes the Assembly64 folder or the user's saved VICE settings.

## Approaches considered

| Approach | Trade-off | Result |
|---|---|---|
| Electron and TypeScript | Same engine everywhere, but large, and Donncha isn't comfortable with TypeScript | Rejected |
| Tauri | Small, but needs web screens as well as Rust | Rejected |
| All Rust with egui | Quick and permissively licensed, but looks like a developer tool | Rejected |
| **All Rust with Slint** | One small program; screens are described separately from the logic; GPL suits the project | **Chosen**, after a throwaway prototype Donncha liked |

The prototype is in `~/dev/personal/c64-disc-spike`. Use it as a reference for look and behaviour, not as a starting codebase.

## What the user sees

Follow the prototype's look: a shelf of 5.25" floppies on breadbin beige, a light main area, screenshots with sharp pixels, and a note drawn as a C64 screen.

### Shelf and boxes
- Disks are kept in disk boxes *(Donncha, 26 Dec)*: Favourites, then mixed disks by year, then competitions by year, newest first.
- Only one box is open at a time, so the shelf never piles up. A search box looks in every box *(my call)*.
- The app opens on the newest mixed disk. The selected disk slides out.

### Favourites
- A star keeps a disk, or any single release *(Donncha, 26 Dec)*.
- A starred mixed disk keeps its exact picks, even after "Make me another disk" *(my call)*.
- Starred releases appear together on a disk called "My favourites" at the front of the Favourites box *(my call)*.
- Hearts are for groups and affect future picks. Stars are for keeping things.

### Mixed disk
- **One demo** rated 8 or more on CSDb, **one game** from a group the user likes, and **one wildcard game**. Each says why it was picked.
- Picks were released in the last twelve months, counted back from the update's date.
- If a slot has no candidate, use any recent release of that kind, and give an honest reason.
- "Make me another disk" draws again without repeats until that slot's candidates run out.
- The disk is saved, so it is the same when reopened *(my call)*.
- **When it is made** *(my call)*: once no new zip has arrived for two minutes. Until then the shelf shows "Assembly64 is still updating" and the previous disk stays usable.
- **How it is made quickly:** Assembly64's by-rating list already files demos under their rating, and every list has the year. So the app draws a title from those, then asks CSDb only about the ones it drew, drawing again if a date is too old.
- **If CSDb can't be reached,** the disk uses the year alone and has plain tiles for pictures. Dates and pictures fill in later, but the picks don't change.
- **Liked groups** start empty. A heart beside any group name adds or removes it. Until there are some, the second game is another wildcard *(my call)*.
- The note is built only from facts: totals, the busiest group, competitions with new entries, and new discmags.

### Whole box
- Reached from the mixed disk. Shows everything in the update as screenshot tiles.
- Filters: kind, last twelve months (on by default) or everything, and AI content (shown and labelled by default). Search covers title and group.
- Cracks and versions of the same game share one tile, which opens to show each version.

### Competition disk
- Made when an update has at least 5 new entries for one competition *(my call)*. Smaller ones are reachable from the box.
- Shows every entry in the library by category and placing, with new ones marked.

### Running things
- Clicking a screenshot or Run starts VICE. Starting something else closes the VICE that this app started, never any other.
- The bottom bar shows what is running, its other files, the setup in use and disk buttons. It clears when VICE closes.
- VICE writes to the disks it runs, so it gets a temporary copy. The copy is kept only if its contents changed *(Donncha, 26 Dec)*, in `Saves`.
- The next run starts from the kept disk. If the library's disk has changed since, the kept one is renamed with its date and the new version starts afresh, with a message in the bar.
- Before stopping VICE, the app ejects the disk. Tested: without that, VICE leaves a save empty and damaged.
- If the app closes first, saves are kept the next time it opens.
- Cmd-Q in VICE closes only VICE. Quitting the app also closes the VICE it started, as in the prototype *(my call)*.
- Graphics and demos run in `x64sc`. Tunes with a `.sid` file play in `vsid`.
- Releases with no files are left off mixed disks. In the box they are labelled "No files in Assembly64". 7 of 48 sampled games were like this.

## VICE setups

A setup is a name, a VICE config file and an optional cartridge image. Two always exist:

- **Standard C64:** a config supplied by the app, containing only stock settings.
- **My VICE:** the user's normal VICE, with whatever they have saved.

The user can add others by choosing a config file, a cartridge or both. For example, "Action Replay" could be Standard C64 plus a `.crt` file, or a config saved from VICE with the cartridge in it.

**Choosing a setup**
1. Settings has a default setup for each kind: demos, games, graphics, tools. All start as Standard C64 *(my call)*. Tunes always use `vsid`.
2. The Run button has a small menu for running with another setup.
3. A setup picked that way is remembered for that release.

**How it works, tested with VICE 3.9 on this Mac**
- **`-config` must be the first option.** VICE silently ignores it anywhere else and uses the saved settings.
- `-config FILE` replaces the user's saved settings, and `+saveres` stops VICE saving on exit. The user's `vicerc` was unchanged afterwards.
- My VICE uses `+saveres` without `-config`, so the app's own options can't be saved by accident *(my call; tested, `vicerc` unchanged)*. To change those settings for good, open VICE itself.
- `-cartcrt FILE` adds a cartridge. `CartridgeType` and `CartridgeFile` in a config file work too.
- **With Action Replay 6, VICE loads the program but never types RUN.** This happened with the normal, fast-loader and silent images. Sending `keybuf run\x0d` through VICE's monitor started both demos tested. So, when a setup has a cartridge, the app waits for the loaded program's READY prompt and types RUN. If that isn't seen within 60 seconds, the bar offers a "Type RUN" button.
- A cartridge that shows a menu at startup will block this. The app should say so and suggest an image that skips the menu.

Donncha's own VICE has DolphinDOS ROMs, a parallel cable and extra drive memory, which some demos may not tolerate. This is why Standard C64 is the default.

## Multi-disk releases

- Sides are recognised from file names. The prototype's `sides.py` found sides for 76 of the Top 200 demos; its cases should become tests.
- The first side starts. "Disk 1", "Disk 2" and so on put a side in drive 8 without restarting.
- Swapping sends `attach "FILE" 8` and then `x` to VICE's monitor, on a free port open only to this computer. Tested: disk 2 was confirmed in the drive.
- The sides are also passed as a flip list, so VICE's own next-disk shortcut works. VICE loaded the list, but the shortcut itself is untested.
- The user can correct which files are disks and their order. The correction is remembered.
- VICE can't reliably say when a demo wants the next disk, so the user swaps by hand.

## Where the data comes from

```mermaid
flowchart LR
  A64[Assembly64] -->|update zips| T[temporary folder]
  A64 -->|files| L[(Library folder)]
  T -->|copy release lists| C[Update capture]
  L -->|read only| I[Library index]
  C --> DB[(App database)]
  I --> DB
  CSDb -->|dates, ratings, screenshots| M[Slow cached lookups]
  M --> DB
  DB --> UI[Slint screens]
  UI -->|run, swap disk, type RUN| V[VICE]
```

### Update capture
- Assembly64 leaves each update's zips in `~/.assembly64/tmp`. Most contain `.releaselog.json`, listing name, group, year, path and CSDb id. The app reads the lists from the zips at startup and watches the folder while open.
- Assembly64 is set to delete temporary files. They were still there more than half an hour after the update began, but the exact moment of deletion is unknown.
- **Fallback:** most collections also keep their latest `.releaselog.json` in the library folder. The main games collection's copy was out of date (June), so new games are then found by comparing the library index with its previous version. Those have no CSDb id, so they have no date, rating or screenshot. They can still fill a game slot, with the reason "New to your library, date unknown" *(my call)*.
- **Several missed updates become one disk,** never a pile of them *(my call)*.
- A background helper would avoid missed lists, but goes against staying light, so there isn't one *(my call)*. Opening the app before next restarting Assembly64 should be enough, but this needs checking.
- Zips with no list, such as Top 200 and HVSC, are full replacements and are ignored.
- Lists with the same version number are one update. Its date is when it was first seen. The same release in several lists is merged by CSDb id.
- On first run, the app makes a disk from whatever lists it finds. If there are none, it explains that the next update will become the first disk.

### Library index
- Read-only. The library path comes from Assembly64's `worklocations_new.json` (base64), or the user picks the folder.
- Files are found by title and group folder, because Assembly64 splits games into range folders such as `0-9/211A - 4THA`.
- Only folders changed since the last scan are read again. Listing the games folder took 10 seconds on Donncha's external drive.
- If the drive is missing, disks still open and Run explains what is needed.
- Assembly64 can list a release without including its files. These are marked as soon as they are on screen, ahead of CSDb lookups, and are never picked for a disk.
- Assembly64 deletes a collection before it downloads the new one, so a failed download leaves no folder. The app names installed collections with no folder, but not during an update. Hiding the warning lasts until the folder comes back and goes again.

### CSDb lookups
- One release: `https://csdb.dk/webservice/?type=release&id=ID&depth=1`. A competition: `type=event`, which returns all its entries in one request.
- These follow [CSDb's rules](https://csdb.dk/webservice/) *(Donncha, 26 Dec)*:
  - Every request names the app and gives the user's own e-mail address, which they type into Settings. Without one, the app never contacts CSDb, and still works without pictures, ratings or exact dates.
  - One request at a time, one second apart *(Donncha, 26 Dec)*, and cached. Votes on releases under three months old are refreshed after a month, and only if viewed.
  - If CSDb answers 429 or 403, the app stops for a quarter of an hour, then longer each time, up to a day. It remembers this after a restart.
  - Only what is on screen, or drawn for a disk, is looked up. There are no background lookups, so nothing copies their database. Until a release has been viewed, "last twelve months" goes by its year alone, and "Hide AI content" can't know about it.

### Storage
Everything is in one folder the user can change, with subfolders `Data`, `Pictures`, `Saves` and `VICE` *(Donncha, 26 Dec)*. The default is `~/Documents/C64 Disk Box`. A moved folder's location is noted in `~/.config/c64-disk-box/location`, because it can't be stored inside itself *(my call)*. Moving copies everything first and clears the old folder last. If the folder is missing, such as on an unplugged drive, the app says so and never starts again empty. The app never writes to Assembly64's folders.

## Staying light
- Load only the screenshots on screen, and limit the number held in memory. The prototype loaded them all and used about 135 MB.
- Program size target: under 20 MB. The prototype was 12 MB.
- No background process: nothing runs when the app is closed.

## If there were 100 times more
1. **100 more users:** CSDb feels it first. The cache and slow queue matter from the first version.
2. **100 more updates:** the shelf fills up first. Hence the year groups and search.
3. **100 more multi-disk releases:** odd file names hurt first. Hence remembered corrections.

## Testing
Test-first, at the layer that owns each rule: disk sides, disk picking, merging lists, finding files, and building VICE's command for each setup. Use small made-up folders and saved CSDb replies, never the real library or live CSDb. A fake monitor checks disk swapping and typing RUN. Check real VICE by hand before each release.

## Build order
1. Capture updates, index the library, and look up CSDb.
2. Mixed disk, Run, setups and disk swapping. Usable from here.
3. Whole box with filters and grouped versions.
4. Competition disks.
5. Windows and Linux, packaging, public release. The app tells you when a new version exists but doesn't install it *(my call)*. Donncha has no Apple developer account and no Windows or Linux machines, so *(my call)*: the first public release is for Mac, unsigned, with instructions for getting past the macOS warning. Windows and Linux builds are made and tested automatically on GitHub, and marked experimental until volunteers have run them with real VICE and Assembly64. Where those two live on Windows and Linux is still to be found out. The oldest supported VICE is 3.9 until others are tested.

## Left to the builder
Code structure, database layout, crates, exact spacing and wording, and how titles are cleaned up to group versions of a game.
