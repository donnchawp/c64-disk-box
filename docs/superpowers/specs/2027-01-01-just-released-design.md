# Just released: design

Status: approved by Donncha on 1 Jan 2027, and built the same night.

Items marked *(my call)* were decided by Claude and are open to change. Everything under "What the server does" was tried on 1 Jan 2027, one request at a time.

## Why

The app learns what is new from the lists inside Assembly64's collection updates. Between updates it says nothing has arrived, while Assembly64's own "Latest Releases" shows things from today. On 1 Jan 2027 the library was still on the update of 26 December, and the server had 265 newer releases.

## Goals

1. See what has been added to Assembly64 since your last update.
2. Click one and it runs, like anything else in the app.
3. Nothing is lost when the release turns up in a later update: stars, saves, disk order and the chosen setup all carry over.
4. Go easy on the server: one request at a time, with a second between them.

## Not goals

- Replacing Assembly64's updates. Files are only fetched for a release you run.
- Putting these on a mixed disk, or finding them in search.
- Checking in the background, or telling you that something is new.

## This would be a failure if

- It ran a file that hadn't arrived whole.
- It showed things you already have as new.
- It fetched files nobody had clicked.

## Approaches considered

| Approach | For | Against |
|---|---|---|
| **A. A list, with Run fetching that release's files (chosen)** | Works like the rest of the app | The app downloads something for the first time |
| B. A list with CSDb links only | Smallest | You'd have to go to Assembly64 to run anything |
| C. Read Assembly64's temporary folder | No downloads | Only has what you opened there, for about three days, and doesn't say which release a file is from |

Donncha chose A, and decided that Scooby needn't be asked about the downloads, as they are small and only made on demand. This replaces "Downloading anything from Assembly64" under "Not goals" in the CSDb numbers design.

## What the server does

| Request | Answer |
|---|---|
| `search/aql/{from}/50?query=repo:csdb latest:1month` | What was added, the newest first. Old releases that were only just added are there too, such as Ranx from 1989 |
| `search/entries/{id}/{category}` | The release's files: a number, a path and a size for each |
| `search/bin/{id}/{category}/{file}` | One file. Barbarian (230 KB) took half a second, and was identical to the copy Assembly64 fetched |

- A week was 265 releases, so six requests. None was listed twice, and none was in the lists of the update of 26 December.
- 95 of the 265 came out before December 2026.
- A month goes on past those into what the update did bring. Everything from 10:11 on 26 December onwards was missing from its lists, and all 285 that were checked from before then were in them.
- The `id` is CSDb's number, so screenshots and CSDb links work as they do now.
- The AI label, group, date and kind come with the list. Some have no group or date.
- Names have lost some punctuation: "Barbarian HeMan Edition".
- Asking for the files of a release that isn't in that category gives error 500, with a message that the folder doesn't exist.

## The page

**Just released** goes in the sidebar, under **Disks** *(my call)*.

```
 Just released                                        [Check again]
 [All] [Demos] [Games] [Graphics] [Music] …
 265 added to Assembly64 since your update of 26 December.

 1 January
 [picture]            [picture]            [picture]
 L.A. Crackdown +6D   Neuromancer +5D      Ranx 1.7.89
 TREX                 Fairlight            Manowar
 1 January 2027       30 December 2026     1 July 1989

 30 December
 …
                          [Show more]
```

- The cards are the ones used everywhere else, with stars, **Run** and ↗.
- The headings are the days things were added. The date on a card is when it came out, so an old release isn't mistaken for a new one.
- It asks for the newest 50 when you open the page, and for 50 more with **Show more**. It asks again if the last answer is over an hour old, or you click **Check again** *(my call)*.
- The last list is kept, so the page has something to show straight away, or with no network. It then says when it was last checked.
- A release is left out if its number is in the list of any update. Dates can't decide this, because things added on the day of an update can miss it.
- Three of those in a row mean the rest came with updates too, so the list ends there. One alone may only have been changed since.
- It goes back a month at most, which is as far as it asks.
- Choosing a kind asks for older ones, 50 at a time, until there are about 24 of it or the list ends. It stops if the server fails or repeats itself. *(Added after Donncha found that Demos was empty.)*
- The kind and the count only cover what has been fetched, so until the end is reached it says "the newest 50" rather than a total.
- Without an e-mail address in Settings the list still works, but has no pictures.

## Running one

1. If the library has the release, its files are used and nothing is fetched.
2. If it was fetched before, that copy is used.
3. Otherwise the bar says "Getting Neuromancer +5D…", with "2 of 3" if there are several files. Then it runs.

- The app gets every file that VICE or the Ultimate can use, including `.reu` and all the sides of a demo, and leaves the rest. With a second between them, a four-disk demo takes about six seconds.
- **Stop**, or running something else, cancels it.
- It goes ahead of any CSDb number lookups that are waiting.
- It works when the library's drive isn't connected.
- The card shows the file type once the files have been fetched, not before.

**Where they go:** `Downloads` in the "C64 Disk Box" folder, with a folder for each CSDb number. They move with everything else if you change that folder. VICE gets copies, as always, so saves go in `Saves`.

**When it arrives in an update,** the library's copy takes over, and the fetched one is deleted once the library is seen to have files for that release *(my call)*. The app knows both by CSDb's number, so stars, saves, disk order and setups carry over. If Assembly64's file has another name by then, its save and disk order may not match, which is already handled as it is when an update changes a file.

## Keeping it safe

- Files arrive under a temporary name and are only kept if the size is what the list said. **At the moment anything over 8 MB is cut short without a word**, so that has to become an error, with a limit of 20 MB to allow for a 16 MB `.reu`.
- A path from the server must stay inside the release's folder. Any that doesn't is refused, along with names Windows can't use.
- A file is never run on the computer itself, only given to VICE or the Ultimate.
- An error 500 about a release's files means "No files in Assembly64" for that card. It mustn't count as the server being in trouble, or three of them would stop the app asking for anything.
- Being told to stop, the pause, and only one copy of the app asking all stay as they are.
- Only the app's name is sent. The server can tell which releases were run, though, so Settings, the README and the three "Read me first" files must say so.

## Known limits

- If something is taken off the server between two pages, one release can be missed until the next check.
- A game that arrives in an update whose list was lost is matched by its name and group. If the folder spells them differently, its save and star stay with the old one.
- Stop is answered at once, but a file already on its way is finished first, for up to two minutes if the server is very slow.
- Not tried yet: real VICE, the Ultimate 64, and a demo with several disks.

## If there were 100 times more

With 26,500 releases a week, fetching pages of 50 would hurt first, then the pictures, which come from CSDb one at a time. So only one page is fetched until you ask for more, and only pictures on screen are looked up. With 100 times more people, Scooby's server would feel the downloads first, which is why nothing is fetched until it's clicked, or fetched twice.

## Testing

Test-first, against saved replies and never the real server:

- What an update already brought isn't listed, even if it was added on the same day.
- An old release that was just added is listed, with its own date.
- Running one fetches its files once. The second time asks for nothing.
- The library's copy is preferred when there is one.
- A file that is cut short, or is too big, doesn't run and isn't kept.
- A path that leads outside the folder is refused.
- A release without files doesn't stop the app asking about others.
- Stop during a fetch means nothing starts.
- A star and a save are still there after the release arrives in an update.

Then by hand, with Donncha's go-ahead: one demo with several disks, one cartridge and one tune, in VICE.

## Left to the builder

- Whether fetched releases are another place for `Library` to look, or something beside it.
- How a click gets ahead of lookups that are waiting.
- What the README says now that Assembly64 doesn't do quite all the downloading.
