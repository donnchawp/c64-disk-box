# All competitions: design

Status: approved and built on 26 Dec 2026.

Measured once built, on the whole library: 2,092 competitions over 42 years, all listed in 10 ms. C64GFX.com CharSet Logo Compo 2026 (187 entries) opened in 0.24 s and had its 161 titles in 3.6 s; X2026 had 88 of 93 in 5.4 s. After that they are remembered.

Changed after review: the files decide a title when CSDb's results disagree; the newest update list says what a folder is; CSDb is only asked about the last competition opened, and never holds up the entries. Every tile also says what type it is.

Items marked *(my call)* were decided by Claude and are open to change. Everything else came from Donncha or was measured on 26 Dec 2026.

## Why

Assembly64 has the results of over 2,000 competitions, back to 1985. The app shows only the few that got at least five new entries in an update. Donncha liked meeting Transmission64 as a disk, and wants the rest within reach without losing what the front page does now.

## Goals

1. Wander through competitions by year, and follow one from year to year.
2. Find a competition by name in the search box.
3. Open any of them as a disk, with every entry by category and place, and run entries with one click.
4. Show real titles where the library has them.
5. Work offline.

## Not goals

- Changing which competitions get a disk on the shelf when an update arrives.
- Asking CSDb about competitions nobody has opened.
- Using Assembly64's online database before its author agrees.
- Playing a whole competition in order. It could come later.

## This would be a failure if

- The shelf becomes a long list that nobody looks at.
- An entry is given another entry's title.
- One competition appears twice, or two different ones are joined.

## Approaches considered

| Approach | Trade-off | Result |
|---|---|---|
| Every competition on the shelf | Closest to the idea of disks, but adds 42 boxes, and one year alone would hold 98 disks | Rejected |
| **A competitions page, and competitions in search** | One more page to build, but the shelf stays small | **Chosen by Donncha** |
| Search only | Least work, but finds only what you can already name | Rejected on its own |

## What the user sees

### On the shelf
A box called "All competitions" is always there once any have been read, just below Favourites *(my call)*. It opens the page instead of unfolding. The boxes "Competitions 2026" and so on stay as they are.

### The page

```
All competitions                                  < 2025   [2026 v]   2027 >
67 competitions

  C64GFX.com CharSet Logo Compo 2026     187 entries   Graphics                ☆
  Zoo 2026                               118 entries   Demos, Music, Graphics  ☆
  X2026                                   93 entries   Demos, Music, Graphics  ★
  ...
  38 with fewer than five entries  >
```

(Names and counts are from the library. The star is invented.)

- It opens on the newest year, and remembers the year while the app is open.
- The arrows go to the next year that has any. The menu lists all 42 years.
- Biggest first. Those with fewer than five entries are folded away at the end, because they are more than half of the total. If a year has only small ones, they are not folded *(my call)*.
- The whole row opens the disk.

### The disk
It looks as it does today, with two additions:

- **Other years:** a line such as "Also 2024, 2023, 2018, 2016…", newest first. Each year opens that disk.
- **Back** returns to the page or search it came from, at the same spot.

Entries appear at once, named as well as they can be. Better titles replace those names as they are found.

### In search
"Competitions" comes first, above Groups *(my call)*, with up to five rows and a line to show the rest. Names are matched and ordered as groups are, then newest first. All the words must match, so "syntax 2019" finds that one. Clicking opens the disk.

## What counts as one competition

A competition is a year and a name. Two names appear in two different years, and today's code would join them.

Names are compared after two clean-ups:

- **Capitals.** Eight are spelled differently in different folders, such as "ZOO 2013" and "Zoo 2013".
- **Garbled letters.** Assembly64 has some folders twice, once as "FjÃ¤lldata 2024" and once as "Fjälldata 2024". A name is repaired only if reversing the known mistake gives valid text.

Differences in punctuation are left alone *(my call)*. "KozMOS2024" and "KozMOS 2024" stay separate, as do two spellings of one 1988 party. Joining those would be a guess.

If both copies hold the same entry (same category, group, place and file names), it is shown once. If they differ in any of those, both are shown.

| | |
|---|---|
| Competitions | 2,092 |
| Entries | 22,595, after leaving out second copies |
| With one entry | 646 |
| With five or more | 935 |
| Most in one year | 98, in 2021 |

**Other years** are found by removing the year or number from the end of the name: "X2024" and "X2026" are both "X". 222 names cover more than one year. This only adds links and never joins anything, so a wrong one does no harm. Names that change, such as "Assembly" to "Assembly Summer", are not linked.

## Finding titles

Party folders name only the group and the place. The same files are elsewhere in the library, in folders that have the title. An entry gets its title from the first of these that works:

1. The update list that brought it, as now.
2. CSDb's results, if the app knows the competition's CSDb number, as now. That is mostly recent ones, because the number comes from a new entry.
3. **New:** a release of the same kind that holds all the entry's files, by name and contents. Demos are looked up in their group's folder, for that year and then for all years. Music and graphics folders don't name the group, so they are looked up by file name.

If several releases fit and their titles differ, the entry keeps its group's name. This is common in the 1990s, probably because one disk holding several entries was filed under each of them.

Measured on four sample years:

| Year | Entries | Given a title |
|---|---|---|
| 1996 | 233 | 74% |
| 2006 | 388 | 84% |
| 2016 | 488 | 93% |
| 2026 | 1,158 | 94% |
| All four | 2,267 | 90% |

Comparing contents matters: in 5 cases the only release with the right file names held different files.

An entry that gets its title this way is treated as that release. A star, save or VICE setup is therefore the same one wherever it is opened, and a picture appears if the release's CSDb number is known. Stars already given to the entry move with it, using the code that already does this.

### Cost
- File names of music and graphics are read into the index along with the folders. It adds about 1¼ minutes to the first reading, in the background, and about 65,000 names. The index is rebuilt once, because its format changes.
- Contents are read only when a competition is opened, and only for its entries and what they might be. The slowest took 10 seconds, with two other measurements running on the same drive.
- Titles found are remembered until one of the collections involved changes.
- None of this may hold up running something, or CSDb lookups.

## Stars

- A star belongs to the competition, not to the update that brought it. Starring it on the page and on the shelf is the same star.
- Stars given before this change are kept.
- Entries new in an update are still marked when the disk is opened from that update's box. Opened from elsewhere, nothing is marked *(my call)*.

## When things go wrong

- **Still reading:** the page shows what has been read, and the existing line says that there is more to come.
- **Drive unplugged:** the page and search still work. A competition's disk needs the drive, and says so.
- **Party collections not installed:** the box isn't shown.
- **A title can't be found:** the group's name is shown, as now.

## What comes after

1. **Old disks:** ask for a disk made from the whole library, such as one from 1988.
2. **Assembly64's database,** if its author agrees. It has the competition, place and title of each entry, so it could name many of the ones left over.

## If there were 100 times more

Finding titles would hurt first. More releases would share file names such as "music.sid", so more contents would have to be read for each entry, and more would end up unclear. The page would hurt next: a year with thousands of competitions would need more than one list.

## Testing

Test-first, using small made-up libraries. Rules to protect:

- One competition in three folders is one row with the right count and kinds, including when capitals or garbled letters differ.
- The same name in two years stays two competitions.
- An entry gets a title only from a release with the same contents, and never when two titles fit.
- A star on a competition is the same from the shelf, the page and search, and old stars survive.
- A star on an entry follows it to the release it turns out to be.
- Other years are linked, and Back returns to where you were.
- Searching for a competition's name and year puts it above groups.

By hand before release: open the largest 2026 competition, an old one and a garbled one from the real library, run one entry of each kind, and time them.

## Left to the builder

Code structure, tables, exact wording and spacing.
