# Charts: design

Status: approved by Donncha on 2 Jan 2027, who also asked for chart entries on the mixed disks.

Items marked *(my call)* were decided by Claude and are open to change. Everything under "What was checked" was tried on 2 Jan 2027, one request at a time.

## Why

Assembly64 has a new Charts feature, which lists the best rated releases on CSDb. Donncha asked if this app could do the same. It's an easy way to find something good among 369,000 releases, which the app is otherwise poor at: you have to know what you're looking for, or take what the next disk brings.

## Goals

1. See the best rated demos, one-file demos, graphics and music, in order, with their scores.
2. Click one and it runs, from your own library if it's there.
3. Ask the server for very little: one request for each chart you open, once a day at most.
4. Still have something to show without a network.
5. Get one from the demo charts on every mixed disk.

## Not goals

- **Games and tools.** 110 of the 200 games have a perfect 10, so their order says nothing, and the votes are mostly for somebody's crack. Tools has only 72 entries, and 32 of those have a 10.
- Charts for each year, or for a group. See "Later".
- Voting, or showing how many people voted. The server doesn't say.

## This would be a failure if

- It ran a different release with the same name.
- The order didn't match Assembly64's.
- A bad or empty answer wiped out a chart that was fine yesterday.

## What was checked

**The server.** `GET /leet/charts/{name}`, where the name is `demos`, `onefiledemos`, `graphics`, `music`, `games` or `tools`. It works with this app's client id and answers in about 0.3 seconds, with 16 KB.

- The four charts have 200 entries each. An entry is only a number, a name, a category and a score. There is no group, year, date or AI label.
- The numbers look like CSDb's own: Edge of Disgrace is 72550.
- The two demo charts don't share any entries.
- Files can be fetched for old releases too. All three disks of Edge of Disgrace, from 2008, are listed.
- A search sorted by rating isn't a substitute. It starts with a long run of 10s, and only one of its first 50 was in the demo chart. The chart must leave some out, probably those with few votes.
- A few names arrive garbled, such as "C64.COM â€“ Charged".

**The library.** Assembly64 already downloads charts as folders, and the app already reads them. They were last updated on 26 December.

| Chart | Folder | Server's entries also in the folder |
|---|---|---|
| Demos | `CSDB-demos-top200` | 195 of 200 |
| One-file demos | `CSDB-demos-onefile-top200` | 189 of 200 |
| Graphics | `CSDB-graphics-top200` | 193 of 200 |
| Music | `CSDB-music-top200` | 190 of 200 |

- The folders have the place and the name, such as `006. Edge of Disgrace`. Most don't say who made it.
- The order has moved since. Algorithmic Crusade is first on the server and isn't in the folder at all.
- Looking in the whole library by name finds all but 3 to 6 of each chart, but the name often isn't enough: for 123 of the 200 demos it finds several. Some of those are the same release listed twice, and some aren't.

## Approaches considered

| Approach | For | Against |
|---|---|---|
| A. Only the server's charts | Up to date, with scores and CSDb's numbers | Nothing without a network. Fetches files you already have |
| B. Only the library's folders | No requests at all, and everything is there to run | As old as the last update. Scores are only in some of the folders, and there are no CSDb numbers, so each picture needs a lookup |
| **C. The server's order, with the library's files (recommended)** | Up to date, and about 95% runs without fetching anything | Has to match the two |

With C, the folders are also what you see when the server can't be reached.

## The page

**Charts** goes in the sidebar, under **Just released** *(my call)*.

```
 Charts                                               [Check again]
 [Demos] [One-file demos] [Graphics] [Music]
 The best rated on CSDb, from Assembly64. Checked today.

 [picture]              [picture]         [picture]
 1. Algorithmic Crusade 2. The Lab        3. Next Level
                        Elysium           Performers
 9.9                    9.7 · 2026        9.7 · 2023
```

- The cards are the ones used everywhere else, with stars, **Run**, the file type and ↗.
- All 200 are on the page. Only the pictures you scroll to are looked up, as now.
- The place is its position in the server's answer. The score is rounded to one decimal place, as CSDb's are in the folder names *(my call)*.
- It remembers which chart you had open until you quit *(my call)*.
- The group and year come from the library. If it doesn't know them, the card leaves them out.
- The AI label appears once CSDb has been asked for the picture, as elsewhere.
- A chart is fetched when you open it, if the last answer is over a day old or you click **Check again**. The other three aren't.
- Without an e-mail address in Settings the charts still work, but have no pictures.

**Without the server,** the last answer is shown, and the page says when it was checked. If there has never been one, the folder's chart is shown, and the page says it's from your last update. Those cards have no score.

## Finding it in the library

For each entry, in this order:

1. A release the app already knows by that CSDb number.
2. The one with the same name in the matching folder from the table above. Both lists are CSDb's best rated of one kind, so this is almost certainly the same release. If the folder has the name twice, this step is skipped.
3. The only one of that kind with that name in the CSDb collections.
4. Otherwise, or if its folder is empty, it isn't in the library and **Run** fetches it by its number.

Names are compared the way search does it, without case, spaces or punctuation. When 2 finds one, the number is remembered for that release. So it gets its picture and CSDb link without asking Assembly64's server, and that helps everywhere else in the app too. With 3 it isn't remembered, because only the name says it's the same one.

If it's unsure, it fetches. That costs a small download, where a wrong guess would run the wrong thing.

## Running one

This works as it does for Just released, with the same limits, the same `Downloads` folder, **Stop** and the same checks on what arrives. A fetched one is deleted once the library has that release.

The app marks a fetched release as from "Just released" in its own data. Nobody sees that, and stars and saves rely on it, so it stays.

## On a mixed disk

A disk gets a fourth pick, such as "No. 12 in CSDb's demo chart". The new demo and the two games stay. *(my call)*

- It comes from the two demo charts, at random, and only if its files are in the library.
- Making a disk never asks the server. It uses the last answer, or the library's own folders if there is none. Until the library has been read for the first time, a disk has no such pick.
- None comes back until all of them have been on a disk.
- The disk keeps the release itself, because it isn't in the update's list. It's looked up again after the library is read, because each update renumbers those folders. Disks made before this don't change, and old disks don't get one.

## Keeping it safe

- Requests go through the same queue as the rest: one at a time, a second between them, and only from one copy of the app. A chart goes ahead of number lookups, and behind files that someone is waiting for.
- A chart that can't be read isn't counted as trouble with the server, so it can't stop Just released. One that failed isn't asked for again for an hour, unless you click **Check again**.
- A new answer replaces the old one only if it can be read and has something in it.
- An entry that is missing a number or a name, or has a category the app doesn't know, is left out. The others keep their places.
- Only the chart's name is sent. Settings, the README and the three "Read me first" files must mention charts where they say what the server can tell.

## Known limits

- The score is an average, so 20 fans can beat 200 critics. Graphics and music have 17 and 30 perfect 10s, and the order among those means little.
- Two different releases with the same name could be mixed up if only one is in the folder and the other is in the newer chart.
- Names that arrive garbled aren't repaired, so those are fetched instead of found.
- The address isn't documented. If it changes, the page falls back to the last answer.

## If there were 100 times more

With 20,000 entries in a chart, matching names each time the page is drawn would hurt first. So the matches are worked out once, when an answer arrives or the library has been read again. After that it would be the pictures, which come from CSDb one a second. With 100 times more people, Scooby's server would get up to four small requests a day from each.

## Testing

Test-first, against saved replies and never the real server:

- The page has the server's order and scores.
- One in the library runs from there, and nothing is fetched.
- When two share a name, the one in the chart's folder is used. Without a folder, neither is guessed, and it's fetched by number.
- One that isn't in the library is fetched and runs.
- A match gives the library's release its CSDb number.
- A chart is asked for once a day, and only if it's opened.
- An empty or broken answer leaves the last one in place.
- With no answer yet and no network, the folder's chart is shown.

Then by hand, with Donncha's go-ahead: open each chart once against the real server, and run one from the library and one that has to be fetched.

## Later, if wanted

Assembly64 also has `CSDB-demos-year-top20`, the 20 best demos of each year, already in the library. A year's page could start with those, without asking the server anything.

## Left to the builder

- How the page shares code with Just released, which keeps its list, draws its cards and asks the server in much the same way.
- What the README says about it.
