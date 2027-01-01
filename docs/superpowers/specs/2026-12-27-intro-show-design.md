# Intro show: design

Status: approved by Donncha on 27 Dec 2026. Built the same day.

Items marked *(my call)* were decided by Claude and are open to change. Everything else came from Donncha or was measured on the library on 27 Dec 2026.

## Why

Donncha likes crack intros, "sometimes better than the game", and wants to "just watch random crack intros one after another". Today the app can't do that. It sees each group's folder as one entry called "Intros", even if there are 188 files in it.

## Goals

1. Press Play, and random intros run one after another until stopped.
2. Catch one you liked, even after it has gone.
3. See no repeats until everything has been shown.
4. Work offline, using only the library.

## Not goals

- Finding the best intros, or those from one year. The library has no ratings or years for them.
- Matching an intro to the games it was used on.
- Browsing or searching for single intros. A group's page keeps its one "Intros" entry.
- Demos with "intro" in their name.

## This would be a failure if

- It needed attention to keep going.
- VICE closed and opened again between intros.
- Often enough to notice, there was nothing to see.

## Approaches considered

| Approach | For | Against |
|---|---|---|
| **A. A show that never ends (chosen)** | It is what was asked for | Not a disk, so there is nothing to put back in a box except starred intros |
| B. A disk of 20 | Fits the boxes, and can be watched again | Stops after ten minutes |

## What the user sees

**Intro show** is a box on the left, below Old disks. It opens this page:

```
Intro show                                       [ Play ]
13,278 intros from 2 collections. You have seen 41.
Show each for  [ 30 seconds v ]

While it plays:

Intro show                                       [ Stop ]
Now: Nobility Design              ☆  ♡           [ Next ]
Nobility Design_0.prg                            [ Stay ]
Next one in 18 seconds

Just watched
Energy [NRG]      Energy [NRG]_0.prg      ☆  ♡   [ Run ]
Paradox           Paradox_1.prg           ☆  ♡   [ Run ]
```

- **Play** starts VICE with the first intro. The rest play in the same window.
- **Next** goes on at once. **Stay** holds this one until Next, or until Stay is clicked again.
- **Stop** closes VICE.
- **Times** are 15, 30, 60 or 120 seconds. The choice is remembered *(my call)*.
- **Just watched** holds the last 50, newest first, until the app closes *(my call)*.
- **☆** keeps that one intro in Favourites, where it can be run like anything else. **♡** follows the group, as elsewhere.
- **Run** ends the show and runs that intro on its own.
- The show carries on if another page is opened. The bar at the bottom says what is playing, with Next and Stop.
- Running anything else in the app, or closing VICE's window, ends the show.

## Choosing intros

- Only `.prg` files from `C64ORG-intros` and `CSDB-intros`. There are 19,053, and 13,278 are left when identical files count once. Whole disks (about 5,000) and tapes (about 900) are left out: they load slowly, and some hold more than an intro.
- Every intro has the same chance, but the same group never comes twice in a row if there is a choice *(my call)*. Laxity and Excess have hundreds each, so they will come up more often than others.
- What has been shown is remembered between runs of the app, by the file's contents. A renamed file isn't shown again, and stars survive an update that renumbers a group's files.
- When everything has been shown, it starts again. At 30 seconds each, that is about 110 hours.

## Playing them

VICE's monitor has an `autostart` command that resets the C64 and runs another program. Nine random intros were tried this way in one VICE 3.9 window. Eight had something on the screen after about five seconds, and one was black.

- Each intro is copied into the app's folder first, and VICE runs the copy. Nothing can write to the library, and odd characters in a file's name can't upset the command.
- The program is put straight into memory, instead of being loaded from a disk, so it starts in a few seconds.
- The screen is black while VICE changes intros, so the C64 isn't seen starting again. The picture comes back when the new intro first sets the sound chip's volume, or after 2.5 seconds if it's silent. Of 24 random intros, 22 had their picture by then. This is done with VICE's contrast, which goes back to what it was. A VICE that can't do this switches straight over, and so does the Ultimate.
- There is no fade. VICE's sound dips every time the app talks to it, so a fade clicks at every step, and turning the volume off first pops instead.
- It uses the VICE setup chosen for intros in Settings, but never its cartridge *(my call)*. A cartridge such as an Action Replay stops programs from starting by themselves.

## Finding them

The app looks through the group folders in the background, after the library has been read, and keeps the list in the index. Listing all the files took 12 seconds. Finding the identical ones means reading them too, which takes the app 57 seconds in total. It is done again only when an intro collection changes. The show can start as soon as some have been found.

On an Ultimate 64 it works differently: see [its design](2026-12-31-ultimate-design.md#the-intro-show).

## When things go wrong

- **An intro shows nothing, or crashes:** the show moves on when the time is up. Next skips it sooner.
- **Space is pressed:** most intros then try to start a game that isn't there. The show moves on in the same way.
- **The drive is unplugged:** the show stops and says so. Starred intros stay in Favourites.
- **VICE doesn't answer:** the app tries once more, then stops the show and says so.
- **Neither collection is installed:** the box isn't shown.
- **A file has gone:** it is passed over.

## What comes after

- Saving what you just watched as a disk.
- Pictures. VICE can save its screen, so the app could keep one of each intro as it plays. The same pictures could show which intros are only a black screen, and skip them.
- Years, ratings and CSDb links for intros, if Assembly64's data has them.

## If there were 100 times more

Finding the intros would hurt first. Reading 1.9 million files would take well over an hour, and any change to a collection means doing it again. The answer would be to read only the files that are new or changed.

## Testing

Test-first, at the lowest layer that owns each rule:

- Identical files count once, and only `.prg` files count.
- Nothing repeats until everything has been shown, including after a restart.
- The same group doesn't come twice in a row if there is a choice.
- The show moves on when the time is up, but not during Stay.
- Running something else, or closing VICE, ends the show.
- A starred intro runs that file, and still does after its file is renumbered.
- With the drive unplugged, the show stops and says why.

Then by hand with the real library: ten minutes of the show in real VICE, counting how many intros are blank.

## Left to the builder

- Where the timer lives, and how a single intro is stored as something that can be starred.
- Whether `autostart` needs a pause after the reset on a slow computer.
