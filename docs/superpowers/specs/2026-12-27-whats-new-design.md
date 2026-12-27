# What's new, and a shorter sidebar: design

Status: approved by Donncha and built on 27 Dec 2026.

Items marked *(my call)* were decided by Claude and are open to change.

## Why

"Mixed disks 2026" and "Old disks" are both places to get a disk. "Competitions 2026" and "All competitions" both list competitions. Every update also adds to the sidebar, so a year of them would bury it. What an update brought still has to be easy to see.

## Goals

1. One place each for what's new, disks and competitions.
2. The sidebar stays the same length however many updates arrive.
3. Nothing that was starred or saved is lost.

## Not goals

- Changing how disks are made, or what is on them.
- A list of earlier updates. For those, Donncha looks at releases from that year.

## Approaches considered

| Approach | For | Against |
|---|---|---|
| **A. What's new shows only the latest update (chosen)** | The sidebar never grows | Earlier updates aren't listed |
| B. What's new lists every update | Any update is one click away | It grows forever, as now |
| C. Only merge the pages | Least work | Nothing says what is new |

## What the user sees

```
Favourites ▾
What's new · 26 Dec ▾
    Mixed disk
    Transmission64 2026
    Yogis & Flex Melodic 2SID Compo 2026
Disks ›
Competitions ›
Intro show ›
```

- **What's new** is open when the app starts, on the mixed disk, as now. It has that update's disk, with the box of everything else behind it, then its competitions. The date is the day the update was first seen. When another update arrives, it takes the place of this one.
- **Disks** is today's Old disks page with a new name.
- **Competitions** is today's All competitions page with a new name. Competitions in the latest update say "New" beside their number of entries.
- A competition opened from anywhere marks the entries that the latest update brought. Today it only does so if it was opened from the update's own box *(my call)*.

## Earlier mixed disks

They leave the sidebar when the next update arrives. Anyone who wants to keep one stars it, and it stays in Favourites exactly as it was. The app keeps the others in its data, so a list of them could be added later *(my call)*.

This is the one thing that gets harder to reach than today, so the README should say it.

## Parts

| Part | Changes |
|---|---|
| `src/shelf.rs` | `boxes` gives Favourites and What's new, from the latest update only |
| `src/view.rs` | Order and names in the sidebar, "New" in the list of competitions, which entries are marked |
| `ui/app.slint`, `ui/parts.slint` | Names, and the "New" label |
| `README.md` | "Using it" and "Old disks" |

Nothing in the stored data changes, so an older version of the app can still open it.

## Tests

- What's new has only the latest update's disk and competitions, with or without competitions, and waits until the disk is ready.
- Competitions with new entries say so in the list.
- A competition marks its new entries whether it is opened from the list, What's new or Favourites, and its box stays open.

That a starred mixed disk outlives the next one was already tested.

## With 100 times more

The sidebar no longer grows with updates. An update with a hundred competitions would make What's new long, so it folds like the other boxes do. The app's data grows by one disk for each update, which is tiny.
