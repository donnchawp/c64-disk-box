# Old disks: design

Status: approved by Donncha on 27 Dec 2026, then changed the same day: undated games are welcome, and cracks are preferred for their intros. Built the same day.

Items marked *(my call)* were decided by Claude and are open to change. Everything else came from Donncha or was measured on the library on 27 Dec 2026.

## Why

Mixed disks only hold what is new. Donncha used to swap disks by post, and wants that for the rest of the collection: "make me a disk from 1988". The app is for diving into the collection, so a surprise is welcome.

## Goals

1. Ask for a disk from a year, or let the app choose the year.
2. Get three demos and three games from that year, good ones mostly, with something unexpected.
3. Meet the crack intros too. Donncha: "Sometimes those are better than the game!"
4. Work offline, using only the library.

## Not goals

- **Tools.** Donncha has little use for them now.
- **Discmags.** The old disks had them. They could come later.
- Browsing everything from a year in order. The disk links to a list, and that is all.
- Dating every game.

## This would be a failure if

- The same famous games came up every time.
- A game was on a disk from the wrong year often enough to notice.
- A disk had things on it with nothing to run.

## Approaches considered

| Approach | Trade-off | Result |
|---|---|---|
| Like a mixed disk: one demo, two games | Least work, but thin for a whole year | Rejected |
| **A swapper's disk: three demos, three games** | Closest to a disk in the post. Games need dates from their music | **Chosen by Donncha** |
| A page for each year | Misses nothing, but 1988 has 7,161 demos | Rejected |

## What the user sees

A box called "Old disks" sits below "All competitions" *(my call)*. It opens a page:

    Old disks                          [1988 v]  [Make me a disk]  [Surprise me]

    1988                                                    ☆   Make me another disk
    Demos
      Double Density      Ash & Dave         Rated 9 on CSDb
      ContestDemo         Finnish Gold       No. 2 one-file demo of 1988
      Our Style 2         Starion            Wildcard
    Games
      Armalyte            (a crack group)    1988 Thalamus           86 versions >
      Katakis             (a crack group)    1988 ...                63 versions >
      (any game)          (a crack group)    Year unknown            9 versions >
    More from 1988 >

- The disk looks and works like a mixed disk: tiles, Run, stars, and a reason for each pick.
- Each year has one disk, saved until another is made. Disks already made are listed on the page, newest first *(my call)*.
- **Make me another disk** draws again, without repeats until the choices run out.
- A star keeps the exact disk in Favourites, as with mixed disks.
- **86 versions** opens the list of them, where each can be run to see its intro.
- **Surprise me** picks a year that has no disk yet, if there is one *(my call)*.
- The menu lists years with at least three demos. That is 1983 to 2026.
- **More from 1988** opens a list of that year's demos and games in the search page, best first, up to the usual limit *(my call)*.

Most tiles will have no picture. Only about 1,000 of 371,000 releases have a known CSDb number. That changes if Assembly64's data becomes available.

## Choosing demos

1. One rated 8 or more on CSDb, from the by-rating folders.
2. One from that year's top-20 folders, or another rated one.
3. One wildcard: any demo from that year.

| | 1984 | 1988 | 1995 | 2005 | 2015 | 2025 |
|---|---|---|---|---|---|---|
| All demos | 17 | 7,161 | 480 | 224 | 471 | 743 |
| Rated 8 or more | 1 | 25 | 11 | 13 | 90 | 131 |
| Top-20 folders | 1 | 31 | 19 | 41 | 63 | 41 |

If a slot has nothing left, the next kind down fills it, and the reason says what it really is. The three demos come from different groups where possible *(my call)*.

## Dating games

Only 443 of 150,381 games have a year. SID tunes state one, such as "1985 Elite" for Commando, so a game takes the year of the tune with its title.

- Titles are compared as versions already are: without trainers, version numbers, notes, or a leading "The".
- Only tunes whose file name matches a game are read, plus the HVSC games folder: 8,959 of about 60,000.
- If several tunes match, the earliest year wins, because later ones are remixes. For 16 well-known games checked by hand, that was right every time.
- Years such as "199?" are ignored.

| | |
|---|---|
| Reading the tunes | 88 seconds the first time, in the background |
| Games given a year | 5,940 |
| Releases that covers | 78,597, just over half |
| Most in one year | 532, in 1987 |
| Fewest since 1983 | 22, in 2007 and 2008 |

**It is sometimes wrong.** When the original tune is missing, a remix or an unrelated tune decides: Infiltrator, from 1986, came out as 2015. Games since 2000 rarely have many versions, so one dated 2000 or later with more than 15 versions is left undated *(my call)*. That catches Infiltrator (35 versions). The limit was 12 until a check showed that it lost Knight Lore (2018) and Bouncy (2001). Two different games can also share a title, and the earlier one wins: Kick Off, from 1989, came out as 1983. That can't be spotted from the library alone, so short, common titles will sometimes be wrong.

The dates are kept in the index and only worked out again when the tunes or games change. If the HVSC collections aren't installed, the games on a disk are all undated ones, and the page says that installing HVSC would date them.

## Choosing games

There are no ratings by year, so the number of versions in the library stands in for popularity. For 1985 that puts Rambo, Yie Ar Kung-Fu, Commando and The Way of the Exploding Fist at the top.

1. Two from the most popular quarter of that year's games, at least ten of them *(my call)*. Drawing from a pool stops the same few always winning.
2. One wildcard: half the time any game from that year, and half the time one with no known year, which says "Year unknown" *(the half is my call)*. There are about 29,000 undated titles to a few hundred dated ones, so an even draw would nearly always be undated.

Once every dated game from a year has had its turn, they start again. Undated ones stand in for them only when a year has too few for one disk. A game known to be from another year is never used.

**Which version to run:** Armalyte has 86, many with their own intro. The app draws one of the CSDb cracks at random, so the same game can come back with another intro. If none of those has files, it uses GameBase, then OneLoad64. The other versions are one click away.

The library doesn't say which cracks have an intro, or a good one. A random crack is also likelier to misbehave than a OneLoad64 version, which is still in the list.

## With GameBase64

Added on 29 December 2026, once the app could read GameBase64. If its folder is chosen, all three games come from there for every year it covers, which is up to 2023 in collection 19. For 1984 that is 4,069 games in the library, where the tunes gave 465.

- GameBase's year is used even if a tune says something else. Of 3,971 games that both know, 614 were more than a year apart, and Aces High had come out as 2001 instead of 1984.
- A game that GameBase doesn't list, or has no year for, still gets one from its tune.
- Nothing is "Year unknown" in those years.
- The well-known ones come from the top quarter by versions, but never more than 100, or a busy year would reach down to games with three versions.
- Previews are left out, and the wildcard is never an educational program.
- If several games share a title, nobody can say whose the cracks are. The disk uses GameBase's own copy and remembers which game and file it is.
- If GameBase has no copy of any of them, a tune still counts if its year is the same as one of theirs.
- The list of a year has each of them on its own row, saying who published it.
- Without GameBase, and for newer years, everything is as described above. Disks that were already made don't change.

## When things go wrong

- **Still reading:** the page says so, and offers the years it can.
- **Drive unplugged:** saved disks open. Making or running one needs the drive, and says so.
- **A pick has no files:** it is skipped and another drawn, as now.

## What comes after

1. Discmags on old disks.
2. Years beside games in search, now that many are known.
3. Pictures and better dates from Assembly64's data, if its author agrees.

## If there were 100 times more

Matching by title would hurt first. More games would share a name, so more would get another game's year. Next would be reading the tunes, which is one small file at a time from an external drive.

## Testing

Test-first, using small made-up libraries. Rules to protect:

- The earliest matching tune dates a game. A "199?" tune doesn't.
- A game with many versions isn't given a recent year.
- Every pick is from the year asked for, and has files.
- Asking again gives different picks until they run out.
- A slot with no candidate is filled, with an honest reason.
- A crack is chosen before a version without an intro, and one with no files is passed over.
- An undated game says so, and one from another year is never used.
- A saved disk is the same when reopened, and a star keeps it.

By hand before release: make disks for 1983, 1988, 1995, 2008 and 2026 from the real library, check the years, and run several.

## Left to the builder

Code structure, tables, exact wording and spacing.
