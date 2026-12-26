# C64 Disk Box

Each time [Assembly64](https://hackerswithstyle.se/assembly/) updates, this makes you a disk: one demo, two games and a note, like a friend used to send. The rest of the update is in the box behind it. Click a picture to run it in [VICE](https://vice-emu.sourceforge.io/).

You need Assembly64, which does all the downloading, and VICE 3.9. So far it has only been tried on a Mac.

    make run

You need [Rust](https://rustup.rs). `make help` lists the other commands.

## Using it

- **Boxes** on the left hold your disks: favourites, mixed disks and competitions, by year.
- **★** keeps a disk or a release. **♥** marks a group you like, so future disks pick from it.
- **★** keeps a release or a whole disk in your favourites. **♥** is for groups: new disks try to include a game from a group you like.
- **Run** starts VICE. The arrow beside it picks another setup, and that release remembers it.
- **Disk 1, Disk 2…** along the bottom swap disks while a demo runs. If they are in the wrong order, use **Fix disks**.
- **↗** opens a release or competition on CSDb in your browser.
- **Settings** has your VICE setups. Add one with your own config file, a cartridge, or both. Your saved VICE settings are never changed.

Open the app after Assembly64 updates and before you next restart it, because Assembly64 clears its update lists. If you miss some, the app works out what it can from the library.

## CSDb

Screenshots, ratings and dates come from [CSDb](https://csdb.dk). [Its rules](https://csdb.dk/webservice/) ask every program to say how to reach you, so nothing is fetched until you type your e-mail address into Settings. It goes only to csdb.dk. The app asks for one thing at a time, one second apart, only for what you are looking at, and keeps the answers. The service is for personal, non-profit use.

## Where things are kept

Everything is in `~/Documents/C64 Disk Box`:

- `Data` has your boxes, stars, setups and settings, including your CSDb e-mail address.
- `Pictures` has screenshots from CSDb.
- `Saves` has disks that a game saved to.
- `VICE` has working files for the VICE that is running.

**Settings → Your disks** moves it all to another folder. The only thing kept elsewhere is a note of that folder's location, in `~/.config/c64-disk-box/location`. To back up, quit the app and copy the folder.

VICE runs a temporary copy of each disk. If a game saves to it, the disk goes in `Saves` and is used next time; otherwise the copy goes away. If Assembly64 brings a newer version of a disk, your old one is kept beside it with the date in its name. The app only ever reads Assembly64's folders. If a collection's folder disappears, for example because a download failed, the app names it at the top of the window.

## Licence

GPL-3.0-only. It includes no games, ROMs or cartridges.
