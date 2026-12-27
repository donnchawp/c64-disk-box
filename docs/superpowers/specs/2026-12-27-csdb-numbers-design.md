# Missing CSDb numbers: design

Status: approved by Donncha on 27 Dec 2026, tried and built the same day. "What the trial changed" says where the app differs from the rest of this.

Items marked *(my call)* were decided by Claude and are open to change. Library figures were measured on 27 Dec 2026. What is said about the API comes from its published description and from other apps' code. Nothing here has been tried on the real server.

## What the trial changed

Each run used 100 different releases whose number was known.

| Rules | Right | Wrong | Not found |
|---|---|---|---|
| As designed below | 82 | 0 | 18 |
| Also asking by group | 86 | 1 | 13 |
| Final | 90 | 0 | 10 |

With the group and year hidden, the final rules got 69 right, none wrong. Of 50 older releases without a number, the first rules matched 42. Donncha checked ten of those on CSDb, six of them without a group, and all were right.

- The server looks through every group that made a release, but only gives the first. So the app asks again with the group's name if the first answer doesn't show it, or if another group has a release with the same name, kind and year.
- Only plain letters, digits, spaces and `+ . #` are sent, using the longest such part of the name. The server can't search for anything else, such as brackets. Whole names are still compared in the app.
- Only one open copy of the app asks. It holds `asking.lock`, beside the note of where the data folder is.

## Why

A release needs its CSDb number to get a screenshot, a rating, a date and a link. The app only gets numbers from Assembly64's lists for its latest update.

| | Releases |
|---|---|
| In the library | 371,218 |
| With a number today | 1,032 |
| From CSDb collections, without a number | 267,879 |

Assembly64's API gives each item from CSDb an `id`, which is CSDb's own number. Donncha checked one: 259366 is Qdor Qdor.

## Goals

1. Releases you look at get their screenshot, wherever in the app they are.
2. Competitions find their own results, so **Add CSDb link** is rarely needed.
3. Never show another release's picture. No picture is better than a wrong one.
4. Go easy on Scooby's server.

## Not goals

- Finding people, such as Xeer. It would use the same API, and gets its own design.
- Numbers for things that aren't from CSDb, such as HVSC and GameBase.
- Numbers for single crack intros. The library sees each group's folder as one entry.
- Downloading anything from Assembly64.

## This would be a failure if

- More than 1 number in 50 were wrong.
- A star, a save or a setup were lost because a release got its number.
- Scooby had to ask us to slow down, or blocked anyone for using the app.

## Approaches considered

| Approach | For | Against |
|---|---|---|
| **A. Ask about what is on screen, and keep the answers (recommended)** | Small, always up to date, needs only the client id | A request for each new name. Pictures arrive one by one |
| B. Scooby's `sandbox.tar.gz` | One download could give every number at once, and work offline. His server never learns what you look at | We don't know what is in it, or whether apps may download it for their users |
| C. Read the whole catalogue through the API | As B | Thousands of requests for each person. Unfair on a home server |

B could turn out better than A. He made that file for people building apps, so it's worth asking him. The rules for matching would be the same, and only where the candidates come from would change.

## What the user sees

Nothing new to click. Tiles that had no picture get one a few seconds after they appear, along with the **↗** link.

- It only happens once an e-mail address for CSDb is in Settings, as now. Until then the app asks nobody anything *(my call)*. The address itself still goes only to csdb.dk.
- Settings and the README say that names of releases you look at are sent to Assembly64's server.
- If no number is found, the tile stays as it is today.

## Asking

"On screen" is the same rule the app uses for screenshots now. It has no page for a single release, so waiting until one is opened isn't possible.

- One request asks for a name in Assembly64's CSDb collections: `repo:csdb name:"Commando"`, 50 answers at most.
- That answer is used for every release with the name, so a page of versions costs one request.
- If all 50 places are filled, there may be more. It asks once more with the group added. 64 names in the library have more than 50 releases.
- One request at a time, with a pause of one second after each reply. Donncha promised Scooby this, so it is fixed in the code and isn't a setting.
- A number that was found is kept for good. "Not found" is kept for a month *(my call)*.
- Scooby has no rate limit, but blocks the addresses of people who abuse the server. That could stop Assembly64 itself from working for them, so the app gives up early. If the server says to stop, or refuses the client id, the app waits a quarter of an hour, then longer each time, up to a day, as it does with CSDb now.
- A blocked address may simply get no answer. After one failure the app waits a minute, and after three in a row it waits as if it had been told to stop *(my call)*.
- Neither server's trouble holds up the other.
- The request carries the client id `c64-disk-box` and the app's name and version, and nothing about the person.

## Choosing the right one

An answer counts only if it is in one of the CSDb categories. Then:

1. The name must be the same, ignoring capitals, accents and punctuation. That is how the app compares names already.
2. The kind must be the same: a game's picture never goes on a demo.
3. If the library knows the group, one of the answer's groups must be it.
4. If both have a year, they must be the same.
5. If exactly one is left, that's it. If several are left, or none, there is no number.

Without a group, rule 5 is only trusted if the answer was complete. That matters for 74,860 of the 267,879. Of all the releases with no group, 90% share their name with nothing else of that kind in the library, though CSDb may have more.

The same group sometimes released the same thing twice. The app shows nothing for those, instead of guessing.

## Keeping it

The number goes beside the release, in the app's own data. The release's key stays as it is.

This matters because today a release with a number uses it as its key, and stars, saves and setups are stored under keys. Changing 267,879 keys as people browse would put all of those at risk for no gain. If Assembly64 later lists the release with its number, the app moves them over, as it does now.

Numbers are kept in `disks.db`, not in the search index, because the index is rebuilt.

## Competitions

When a competition is opened and none of its entries has a number, the app looks for one, trying up to three entries whose titles it knows *(my call)*. CSDb then says which event that release was at, and gives every entry's number and picture in one reply.

The event must have the same name and year, which is already checked for pasted links. Otherwise it is ignored. **Add CSDb link** stays for when this doesn't work.

## Parts

| Part | Does |
|---|---|
| `src/assembly.rs` (new) | Builds the request, reads the reply, chooses the match. Knows nothing about windows |
| `src/csdb.rs` | Its waiting and backing off is shared, so both servers get the same manners |
| `src/worker.rs` | Finds the number before looking for the picture, and for competitions |
| `src/view.rs` | Uses the kept number for pictures, details and links |

```mermaid
flowchart LR
    T[Tile on screen] --> N{Number known?}
    N -- yes --> C[CSDb: details and picture]
    N -- no --> K{Asked this month?}
    K -- yes --> X[Leave the tile as it is]
    K -- no --> A[Assembly64: this name]
    A --> M{Exactly one match?}
    M -- yes --> S[Keep the number] --> C
    M -- no --> X
```

## Trying it before trusting it

Once Scooby agrees, and before any of the window is changed:

1. Take 100 releases whose number the app already knows, hide the number, and look them up. Count right, wrong and not found. This takes about two minutes.
2. Those are all recent, so look up 50 old ones too. Donncha checks 10 of them on CSDb.

More than 1 wrong in 50 means the rules change first. If fewer than half are found, I'll bring the figures before building the rest.

This also answers what we can't know yet: whether a shortened folder name is found, and whether `repo:csdb` covers every CSDb category.

## Tests: about 12 new

- **Choosing (5):** another group's, another kind's or another year's release isn't taken; two equal matches give none; without a group, an incomplete answer gives none.
- **Asking (4):** one request serves every version; a refusal stops the asking, and so do three failures in a row; nothing is asked without an e-mail address, and the address isn't sent.
- **Keeping (2):** a star and a save stay with a release that gets its number; "not found" isn't asked again the next day.
- **Competitions (1):** an event with another name or year isn't used.

## Most likely to go wrong

- Old releases with common names, such as the 192 demos called "New Intro". Most will get no picture.
- Names in the library that differ from CSDb's, because folders can't hold every character.
- The API changing. It has dropped one way of searching before, according to another app's notes. The app must then carry on as it does today.

## With 100 times more

Requests to Scooby's server would hurt first: 100 people each looking at 200 new names is 20,000 requests. If the app gets popular, approach B is the answer.

## Questions for Scooby

1. May the app use `c64-disk-box`, visible in public GPL code?
2. How often may it ask? **Answered 27 Dec 2026:** there is no limit, but he blocks addresses for abuse. Donncha told him requests go one at a time with a second between them.
3. Does `sandbox.tar.gz` have CSDb numbers in it, and may the app download it for its users?
