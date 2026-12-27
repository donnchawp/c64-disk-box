# C64 Disk Box

Each time [Assembly64](https://hackerswithstyle.se/assembly/) updates, this makes you a disk: one demo, two games and a note, like a friend used to send. The rest of the update is in the box behind it. Click a picture to run it in [VICE](https://vice-emu.sourceforge.io/).

You need Assembly64, which does all the downloading, and VICE 3.9. So far it has only been tried on a Mac.

    make install

You need [Rust](https://rustup.rs). On a Mac, that puts **C64 Disk Box** in Applications. Run it again to update the app. The first time it opens, macOS asks if it can use Documents, and the drive with your library if that's an external one. It asks again after an update, because the app isn't signed with an Apple developer account.

`make run` starts it without installing anything, and `make help` lists the other commands.

## Using it

- **Boxes** on the left hold your disks: favourites, mixed disks and competitions, by year.
- **★** keeps a release or a whole disk in your favourites. **♥** is for groups: new disks try to include a game from a group you like.
- **Find anything** at the top left searches your disks, competitions and your whole Assembly64 library, by name or group. Click a group to see everything by it. It works offline.
- **All competitions** has every competition in your library, a year at a time. Open one to see its entries by category and place, and its other years.
- **Run** starts VICE. The arrow beside it picks another setup, and that release remembers it.
- A demo that comes with a `.reu` file, the contents of a memory expansion, gets one for that run. If there are several, pick one in the bar.
- **Disk 1, Disk 2…** along the bottom swap disks while a demo runs. If they are in the wrong order, use **Fix disks**.
- **↗** opens a release or competition on CSDb in your browser.
- **Settings** has your VICE setups, and which one runs what. Tapes have their own choice, because some fast disk ROMs can't load them. You can add a setup with your own config file, a cartridge, or both. Your saved VICE settings are never changed.

Open the app after Assembly64 updates and before you next restart it, because Assembly64 clears its update lists. If you miss some, the app works out what it can from the library.

## CSDb

Screenshots, ratings and dates come from [CSDb](https://csdb.dk). [Its rules](https://csdb.dk/webservice/) ask every program to say how to reach you, so nothing is fetched until you type your e-mail address into Settings. It goes only to csdb.dk. The app asks for one thing at a time, one second apart, only for what you are looking at, and keeps the answers. The service is for personal, non-profit use.

## Searching

The first time it opens, the app reads the names of everything in your library in the background, which takes a few minutes. After that it only reads collections that Assembly64 has updated. Assembly64's folders don't always say who made something, so some results have no group, and the same release can appear twice if it isn't certain that both copies are the same.

Competition folders only name the group. When you open a competition, the app looks for the same files elsewhere in your library to find each title. If it isn't sure, it shows the group instead.

**Old disks** makes a disk of three demos and three games from any year in your library, or lets the app pick the year. The games are cracks where possible, so you see the intros, and each links to every other version you have. The library doesn't say when games came out, so the app works it out from their music in the HVSC collections. That is sometimes wrong, and a game it can't date may turn up as a surprise.

**Intro show** plays random crack intros one after another in the same VICE window until you stop it, and doesn't repeat any until you've seen them all. Next skips one and Stay keeps it on. Star one you like and it goes to Favourites. It needs the C64ORG or CSDb intros collection in Assembly64.

Assembly64 only gives CSDb numbers for its latest update, so most competitions open without screenshots. **Add CSDb link** on a competition's page fixes that one: paste the address of its page on CSDb, or any of its entries, or type the event's number. The app checks that it is the right party and year.

## Where things are kept

Everything is in `~/Documents/C64 Disk Box`:

- `Data` has your boxes, stars, setups and settings, including your CSDb e-mail address. `library.db` in there is the search index, about 300 MB for a full library.
- `Pictures` has screenshots from CSDb.
- `Saves` has disks that a game saved to.
- `VICE` has working files for the VICE that is running.

**Settings → Your disks** moves it all to another folder. The only thing kept elsewhere is a note of that folder's location, in `~/.config/c64-disk-box/location`. To back up, quit the app and copy the folder.

VICE runs a temporary copy of each disk. If a game saves to it, the disk goes in `Saves` and is used next time; otherwise the copy goes away. If Assembly64 brings a newer version of a disk, your old one is kept beside it with the date in its name. The app only ever reads Assembly64's folders. If a collection's folder disappears, for example because a download failed, the app names it at the top of the window.

## Licence

GPL-3.0-only. It includes no games, ROMs or cartridges.
