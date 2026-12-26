# Searching the whole library: design

Status: approved by Donncha on 26 Dec 2026, and built. Figures were updated from the finished code.

Items marked *(my call)* were decided by Claude and are open to change. Everything else came from Donncha or was measured on 26 Dec 2026.

## Why

The disks bring up things Donncha would never have looked for, and that stays as it is. But when he remembers a group, or the name of a demo or game, the only way to find it is Assembly64's menus. The app should find anything in the library from a name, and run it with the same one click.

## Goals

1. Type a group or an item name and see matches from the whole library as you type.
2. See each release once, however many collections hold it.
3. Run, star and heart results exactly as on a disk.
4. Work offline.

## Not goals

- Finding things that haven't been downloaded.
- A folder browser.
- Pictures for every result. CSDb forbids bulk copying, and most results have no CSDb number.
- Any use of Assembly64's online database until its author agrees.

## This would be a failure if

- It gets between Donncha and the newest disk when the app opens.
- Different releases are merged, so one can't be reached.
- The app is slow or unusable while the index is being built.

## Approaches considered

| Approach | Trade-off | Result |
|---|---|---|
| Index the folders | Offline and instant, but few CSDb numbers, and music and graphics rarely name the group | First half of the choice |
| Search Assembly64's database | Better details, but needs permission, depends on its server and finds things not on the drive | Rejected on its own |
| **Index the folders, then add details from Assembly64's database** | Two stages, and the second may never happen | **Chosen by Donncha.** This design covers only the first stage |

## What the user sees

The search box above the shelf stays where it is. Today it filters the disks. It will still do that, and the main area will also show matches from the library *(my call: one box, not two)*. Clearing it brings back the disk that was open.

```
 [ fairlight            x ]   Groups
                              Fairlight            1,204 releases   ♥  >
 v Mixed 2026                 Fairlight TV             3 releases   ♡  >
   ...matching disks...
                              Items      All  Demos  Games  Music  Graphics ...
                              Fairlight Intro      Some Group    1988   ☆  Run
                              Fairlight Demo       Another       1990   ☆  Run
```

(The names and numbers in the sketch are invented.)

- **Groups come first, then items** *(approved in outline)*. In each part, exact names come first, then names that start with the text, then names that contain it.
- **Opening a group** shows everything by it, with kind filters. Competition entries that only name the group appear there as "Transmission64 2026, Demo, 3rd".
- **Results are rows, not tiles** *(my call)*, because most would be blank tiles. A row that has a picture shows a small one.
- **Versions of one game** share a row that opens, using the existing rule for tiles.
- The year is shown when known and left out when not. Nothing is guessed.
- **Small spelling slips** still match, but only when there are few proper matches, and under the heading "Close matches" *(my call)*.
- The first 200 items are shown, with the total *(my call)*.
- Releases with no files are labelled "No files in Assembly64", checked as they come on screen.

## The index

### What was measured
All 50 installed collections, on Donncha's external drive:

| | |
|---|---|
| Entries | 444,354 |
| Releases after merging | 371,569 |
| First build | about 3 to 3½ minutes, mostly HVSC musicians and games |
| Size | 297 MB |
| One search | 1 to 75 milliseconds; the slowest was "the" |
| Memory while reading | 234 MB at most |
| Starting a game during the first build | under 0.1 seconds |

### What the folders say

| Folders | Title | Group | Year |
|---|---|---|---|
| Demos: all, one-file, C64.com; charts | yes | yes | no |
| Demos by year and by rating | yes | yes | yes |
| Games: all, 4k | yes | yes | no |
| Party folders | no | yes | yes |
| Intros | no | yes | no |
| HVSC musicians | yes | the musician | no |
| Everything else, including all music and graphics | yes | no | only in "year" lists |

- Each collection needs a small rule saying which folder level holds the title, group and year. The rules live in one table. A collection without a rule uses its last folder as the title *(my call)*, so a new one is still searchable.
- Most HVSC tunes have a folder each, but some collections put many tunes in one folder. Those are run as single files.
- A full download of games has a folder for each version inside the group's folder: `Uridium/The Terminator/Uridium +3`. An update puts the files straight into the group's folder: `Uridium +3/The Terminator`. Both are read.
- Leading places and ratings, such as "081." and "(9.4)", are not part of the title.
- Update lists the app has already captured supply the group, year and CSDb number for the releases in them.

### Merging copies
1. The same CSDb number is the same release.
2. Otherwise, the same kind, title and group, ignoring case and punctuation. "+2D" and "+3" stay different, because they are different cracks. "+" must therefore survive the clean-up.
3. A copy in one of CSDb's best-of lists, which don't name the group, joins a release only if exactly one CSDb release of that kind has that title.
4. Everything else with no group stays separate. GAMEBase and OneLoad64 often hold a different version of a game.
5. Two folders in one collection with the same title and group are different releases, and neither is merged by name.

If in doubt, show two rows. A duplicate is a nuisance, but a wrong merge hides something.

### Storage
- It is its own file, `Data/library.db`, because it can always be rebuilt and `disks.db` can't *(my call)*. If it is damaged, the app deletes and rebuilds it.
- When a release's key changes, for example because its CSDb number turns up, its stars, saves, disk order and setup move with it, even while it is running.
- Paths are stored the way update lists write them. For games that means without the range folder, such as `KILL - KLAX`, because Assembly64 renames those as they grow. The existing file finder already handles both. The exception is a title that is in two ranges, such as `1942`: 151 of those hold different files, so they keep the whole path.
- SQLite's built-in text search does the matching. It needs three letters, so shorter searches, such as "F4", look for names that start with the text.

### Keeping it current
- Assembly64 records each collection's installed version. Only collections whose record has changed are read again, each replaced in one step, so a search never sees half of one.
- Reading waits until Assembly64 has finished updating, using the existing two-minute rule.
- It runs in the background, separately from CSDb lookups, so neither holds up the other. Searches work on whatever is ready, and a line says what is still being read.
- If a collection's folder is missing, its results go, and the existing missing-folder warning explains why.
- If the drive is unplugged, the index is left alone. Search still works, and Run says the drive is needed.
- Nothing is ever written to Assembly64's folders.

### Stars and pictures
- A starred release with no CSDb number is remembered by title and group. If its number becomes known later, it must stay starred.
- Pictures come only from CSDb numbers already known, for rows on screen, under the existing CSDb rules.

## What comes after

Each gets its own short design, in this order:

1. **All competitions.** The party folders hold 2,151 since 1985, including 67 for 2026, and the app shows 2. Titles can be recovered by matching files: this worked for 285 of 407 demo entries in 2026.
2. **Old disks.** Ask for a disk made from the whole library, perhaps all from one year. The by-rating folders can help it choose something good.
3. **Assembly64's database,** if its author agrees: CSDb numbers, dates, groups and pictures for results on screen. Its API is described at https://hackerswithstyle.se/leet/swagger-ui/index.html. A search returns name, group, date, rating, competition, placing and whether AI was used, and another call returns picture addresses. The description has no terms of use, so ask first. It could also give the competition step its titles.

## If there were 100 times more

Keeping the index current would hurt first. Reading one collection means listing all its folders, and games already take 50 seconds. Next would be merging, where more copies mean more chances to join two different things.

## Testing

Test-first, using small made-up libraries and never the real one. Rules to protect:
- Each folder layout gives the right title, group and year.
- Copies merge, different cracks don't, and an unclear copy stays separate.
- Groups come before items, and exact names before partial ones.
- Two-letter searches and small spelling slips find what they should.
- Only a changed collection is read again, and an unplugged drive doesn't empty the index.
- A result can be run, and a star survives a CSDb number arriving later.

By hand before release: search the real library for a group, a demo and a game, and time the first build.

## Left to the builder

Code structure, tables, exact wording and spacing, and how close a "close match" has to be.
