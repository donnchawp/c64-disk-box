# Game pages from GameBase64: design

Status: approved by Donncha on 29 Dec 2026. Updated during the build where the data turned out differently.

Items marked *(my call)* were decided by Claude and are open to change. Everything else came from Donncha or was measured on 29 Dec 2026, on GameBase64 collection 19 and his Assembly64 library.

## Why

Donncha opens GameBase64 Browser to search for a game, then sometimes looks through its Extras (covers, adverts, manuals) and its other details. Assembly64 ships GameBase's games but none of that, so he needs two apps for one game. Disk Box should do both.

## Goals

1. Click a game to open a page with its pictures, details, notes and Extras.
2. Search finds games by publisher, programmer and musician too.
3. Everything about a game is right, or isn't shown.
4. Work offline.

## Not goals

- Replacing GameBase64 Browser. Games that Assembly64 lacks don't appear.
- Browsing by genre or filtering by details.
- Running games, tapes or disks from the GameBase folder. Assembly64's copies are the ones that run.
- Editing or adding to GameBase.
- Shipping or downloading any GameBase data.

## This would be a failure if

- A game showed another game's cover or notes.
- Running a game took more clicks than it does now.
- Someone without GameBase saw empty spaces or messages about it, outside Settings.

## Approaches considered

| Approach | Trade-off | Result |
|---|---|---|
| **A page for each game** | One new screen, with room for scans and notes | **Chosen by Donncha** |
| A panel beside the results | Quicker to skim, but cramped | Rejected |
| A separate GameBase section | Every GameBase game, but two places to search | Rejected |

## What the user sees

### Settings

A "GameBase64" part with **Choose folder**. The folder is right if it has one `.sqlitedb` file with GameBase's tables, and a `Screenshots` folder beside it. If not, the page says what is missing. `Extras` and `Games` sit there too. Without `Extras` there are no Extras, and without `Games` the matches that need the zips use the title instead *(my call)*. The page says which are missing. **Remove** forgets the folder and everything read from it. The app never writes there.

### The game page

    ‹ Back
    Armalyte                                        ☆   [ Run ▾ ]
    Thalamus · Shoot'em Up · 1 or 2 players, together · Joystick in port 2

    [screenshot]  [screenshot]

    Extras
    [cover] [cover] [advert] [advert] [advert]      Manual ↗
    Notes
    ...
    Details
    Code, graphics, music, language
    GameBase's version: PAL or NTSC, and its comment
    See also       the game before, the one after, and related ones
    Versions       the list there is now

- **Opening it:** click a game's name, which is underlined when pointed at, as group names are. Everything that runs a game today still does: the picture on a tile, the Run button, and the rest of a row in a list. Donncha chose this.
- **A row or tile that stands for several versions** opens the game page instead of the versions list, because the page has that list on it *(my call)*. In that list, a row runs that version. It shows the first 40, with a button for all of them *(my call)*.
- **Which games have one:** any game matched to GameBase. For other games nothing changes.
- **Extras come straight after the screenshots,** because they are what Donncha goes there for. Each has GameBase's own label, such as "Cover (Kixx)", and they keep its order.
- **Pictures** show as small versions. A click shows one large in the app, with Next, Previous and Escape to close *(my call)*.
- **PDFs, text and other documents** open in the computer's usual program.
- **Web links** open in the browser. GameBase has 1,155, some without `http` in front.
- **Not listed:** tapes, disks, cartridges and zips, because they are programs *(my call)*, and anything whose file isn't there. This copy lacks all 736 videos.
- **Run** and the star use the version that was clicked. When none was, as with a row for several versions or "See also", they use the GameBase version, then OneLoad64, then the first crack with files *(my call)*.
- **GameBase's own version:** PAL or NTSC and the version comment describe the copy GameBase has, not the crack that was clicked. They go under "GameBase's version" *(my call)*.
- **Names** of publishers, programmers, musicians and artists are links to a list of everything they made, with nobody else's games and with both of two that share a title, with Back to the page, as group names have *(my call)*.
- Unknown details are left out. A part with nothing in it is left out too.

### Search

Typing "Thalamus" lists games that Thalamus published, below games whose title matches. The row says why it is there: "Published by Thalamus", "Code by ...", "Music by ..." or "Graphics by ...". Only games in the Assembly64 library are listed.

### Rows with pictures

Asked for by Donncha after trying it: the search page was mostly white space. In the search, group and maker lists, a row with a picture is tall:

    [screenshot]  Armalyte                      [cover] [advert] [cover]   86 versions
                  Published by Thalamus
                  Thalamus, 1988, Shoot'em Up, H-Scrolling

- Up to three covers and adverts, as many as fit: one of each first, and boxes shared with other games last. A click shows one large.
- A row that could be several games shows the first three, with publisher and year, and says how many more there are. Clicking one opens its page. For a single release that also answers which game it is, and is remembered.
- A row with nothing to show stays short. A game's row has room for a picture until GameBase has answered, so the list doesn't jump.
- Lists of versions on a game's page stay short.
- Only rows on screen are read from GameBase's drive, the latest first.

### Pictures elsewhere

A matched game with no CSDb picture uses its GameBase screenshot, wherever pictures show now. CSDb's picture wins when there is one, because it shows the crack itself *(my call)*. A CSDb picture isn't asked for just because a GameBase one is there or not: that works as it does now.

## Matching games

### Assembly64's GameBase folder

30,816 files, the same ones that are in GameBase's zips. Each file is matched, not each folder, because Assembly64 puts games with the same name in one folder: "Kung Fu" holds four and "Mastermind" 41. A GameBase zip is named after the file inside it, with the game's number: `ARMALYTE_00411_02.zip`. Try in this order:

| Step | Files settled |
|---|---|
| The file name fits one game | 27,878 |
| It fits several, and the title picks one | 456 |
| Still several: compare name, size and checksum with the lists inside the zips | up to 646, from 649 zips |
| No file name fits | 1,836, often second disks |

A folder with several games in it asks "Which game is this?", and Run on the page then starts that game's own file.

If any of the zips can't be read, the file isn't settled and the app asks. In 300 matches made by name and size, every file was byte for byte the same.

Only those 649 zips are opened, in the background, and what they say is kept. Reading GameBase and matching the whole library took 16 seconds on Donncha's drives.

### Everything else

CSDb cracks, OneLoad64 and the rest match by title, compared as old disks compare them (`dates::title`: no trainers, version numbers, notes or leading "The"). GameBase writes "Ninja, The", so an article at the end counts as one at the start. A preview and the finished game are told apart when the name says so. Of 113,888 cracks:

| Games with that title | Cracks |
|---|---|
| One | 71,721 |
| Several | 21,964 |
| None | 20,203 |

- **One:** it is that game.
- **Several:** clicking it opens a list headed "Which game is this?" with each one's screenshot, publisher and year. The language is there too if they differ in it, as Elite's English and German versions do. If two would still look the same, it adds who wrote them, then GameBase's version comment. Choosing opens that page and is remembered for that release *(my call)*. The page has "Not this game?" to choose again. Until one is chosen, no GameBase picture or details are shown for it.
- **A row for several versions** whose title fits several games asks too. That answer isn't kept, because its versions may be of different games *(my call)*.
- **What is remembered** is the game's number and its name. If a later collection has another name for that number, the app asks again rather than trust it *(my call)*.
- Sixty games are called Mastermind, so the list scrolls.

A single title match can still be wrong, if the crack is of a game GameBase doesn't have. "Not this game?" covers that too, with "None of these".

## Reading GameBase

What the app needs is copied into the app's own index, so searching doesn't depend on that drive. Pictures and documents are read from the GameBase folder when shown. It is read again only if the database file changes.

Facts about the data that aren't obvious:

- **Text is Windows-1252, not UTF-8.** 1,246 titles, names and notes break otherwise.
- **Paths use backslashes.** Extras' first folder says what they are: `Cover`, `Adverts`, `Docs`, `Maps`, `Tips`, `Books`, `Magcover`, `Listings`, `Missing`.
- **Screenshots:** the database names one. Others put `_1`, `_2` before the `.png`. `Kung_Fu_v3.png` is a different game from `Kung_Fu_v4.png`, so other names must not be guessed.
- **Years above 9990 aren't years.** 9991 is "????", 9992 "19??", 9994 "198?", 9995 "199?", 9996 "20??" and 9997 "200?". Show none of them.
- **Control:** 0 joystick port 2, 1 joystick port 1, 2 keyboard, 3 paddle port 2, 4 paddle port 1, 5 mouse, 6 light pen, 7 Koala pad, 8 light gun.
- **V_PalNTSC:** 0 PAL, 1 both, 2 NTSC, 3 PAL and maybe NTSC. Show 3 as PAL.
- **Players:** -1 is unknown. `PlayersSim` 1 means together.
- **Notes** are in `Comment`, `V_Comment` and `MemoText`. 18,405 games have at least one.
- Names such as "(Unknown)" and "(None)" mean there is nothing to show.
- `ReviewRating` is blank for every game, and `Rating` for all but 108. Ignore both.
- 223 games are marked `Adult`. Treat them like the rest: Assembly64 has them too *(my call)*.

A file name from the database must never lead outside the GameBase folder. Only document types the app knows are opened: `pdf`, `txt`, `rtf`, `doc`. Only `http` and `https` links are.

## When things go wrong

- **GameBase drive unplugged:** the page still opens, with details and notes. Where the pictures were, it says the GameBase drive isn't connected.
- **Assembly64's drive unplugged:** the page opens, and Run says what it says now.
- **A picture is missing or broken:** it is left out.
- **Still reading:** the settings page says so. Games work as they do without GameBase until it is ready.

## What comes after

1. Old disks could take their years from GameBase, which dates 26,642 games. The tunes date 5,940.
2. Browsing by genre.

## If there were 100 times more

Titles shared by several games would hurt first: more clicks on "Which game is this?". Next would be reading zip lists one at a time from an external drive.

## Testing

Test-first, using a small made-up GameBase folder. Rules to protect:

- A file name that fits one game matches it. One that fits several is settled by title, then by contents.
- A title shared by several games shows nobody's picture or details until one is chosen, and the choice is remembered.
- A numbered screenshot belongs to its own game only.
- Accents survive, and a year such as "19??" is never shown as a number.
- Searching for a publisher, programmer or musician finds their games, and only ones in the library.
- A path that leads outside the folder isn't opened, nor is an unknown kind of file.
- With the drive gone, a page still opens.
- Removing the folder puts everything back as it was.
- Everything that ran a game with one click still does.
- A remembered choice whose number now has another name is asked for again.

By hand before release: open Armalyte, a Kung Fu crack, one of the Masterminds and a game with a PDF manual, from the real folders. Compare a few pages with GameBase64 Browser. Check the app with no GameBase folder set.

## Left to the builder

Code structure, tables, exact wording and spacing, and how small pictures are made and kept.
