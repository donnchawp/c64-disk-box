# C64 Disk Box

I used to swap C64 disks with friends years ago. These days I use [Assembly64](https://assembly64.hackerswithstyle.se/assembly/index.html), and it has more C64 stuff than I'll ever get through, but when it updates I find it hard to see what's new.

So this makes me new disks. Every time Assembly64 updates you get a mixed disk with a new demo, two games, a favourite from CSDb's charts and a note, like a friend used to send. Click a picture and it runs in [VICE](https://vice-emu.sourceforge.io/), or on an Ultimate 64 if you have one.

If you don't fancy what's on it, click **Make me another disk** and you'll get a different demo and games from the same update. Everything else that arrived is in the box behind the disk, if you'd rather look through it all yourself.

![A disk made from the update of 26 December 2026, with a demo by Censor Design and games from Triad and Bad Karma](docs/images/disk.png)

[Here's a three minute video](https://youtu.be/XQlh1OK7Rfo) of it working. There's a short introduction, with a link to the downloads, at [c64diskbox.wordpress.com](https://c64diskbox.wordpress.com/).

You'll need Assembly64, because it downloads the collections this reads, and the latest version of VICE. You can do without VICE if you have an Ultimate 64, but tapes won't run. I've mostly used this on a Mac, but it has run a demo on Linux too.

## Installing it

You'll need [Rust](https://rustup.rs) too. On a Mac, run this:

    make install

That builds the app and puts **C64 Disk Box** in Applications. Run it again when you want to update.

The first time you open it, macOS will ask if it can use your Documents folder, and the drive your library is on if that's an external one. It'll probably ask again after an update because I don't have an Apple developer account to sign it with.

`make run` starts it without installing anything, and `make help` lists the other commands.

## Using it

- **What's new** on the left has everything from the latest Assembly64 update: a mixed disk, and any competitions that got new entries. The next update takes its place, so star a disk if you want to keep it.
- **Just released** lists what's been added to Assembly64 since your last update. Click one and it runs. There's more about that below.
- **Charts** has the best rated demos, one-file demos, graphics and music on CSDb, 200 of each, with their scores.
- **★** keeps a release, or a whole disk, in your favourites.
- **♥** is for groups. If you like a group, new disks will try to include one of their games.
- **Click a group's name** anywhere to see everything of theirs in your library.
- **Click a game's name** to read about it, if you have GameBase64. There's more about that below.
- **Find anything** at the top left searches your disks, the competitions and your whole Assembly64 library by name or group. It works offline.
- **Competitions** shows every competition in your library, a year at a time. Open one to see who came where, and to get to the same party in other years. If the latest update added to one, it says **New** beside it.
- **Run** starts VICE. Use the arrow beside it to pick a different setup, or your Ultimate 64, and it'll remember that for the release.
- **The label on a picture** says what kind of file you'll get, like D64, CRT or PRG + REU.
- **Disk 1, Disk 2…** along the bottom swap disks while a demo is running. If they're in the wrong order, click **Fix disks**.
- **↗** opens the release or competition on CSDb in your browser.

Here's X2026, with everything in the order it came:

![The X2026 competition, with a screenshot, group and place for each entry](docs/images/competition.png)

Some demos come with a `.reu` file, which is what goes in a memory expansion. VICE gets one for that run. If there are a few of them you can pick one in the bar.

**Settings** has your VICE setups, and you can choose which one runs demos, games and so on. You can add your own with a config file, a cartridge, or both. Tapes have their own setting. I use a DolphinDOS ROM and it can't load tapes, so I needed a separate setup for them. The app never changes your saved VICE settings.

If a setup doesn't have a config file it uses the app's own default settings. VICE might warn you that they're from a different version. Save the settings in VICE and it'll stop, until the next time you update it.

Open the app after Assembly64 updates, before you restart Assembly64. It clears its update lists when it starts. If you forget, the app works out what it can from the library.

## Running on an Ultimate 64

If you have an Ultimate 64 on your network, you can run things on the real hardware instead of in VICE.

1. Switch it on, open **Settings** in the app and click **Find it**. If it isn't found, type its address.
2. Click **Save**.
3. Choose **Ultimate 64** for your demos, games and so on, in Settings. You can also pick it for one release, with the arrow beside **Run**.

macOS will ask if the app can use your local network. It has to, or it can't talk to the Ultimate.

It runs programs, cartridges, tunes and disks, and the buttons along the bottom swap disks there too. `.reu` files are sent as well, but a 16MB one takes about 40 seconds. The intro show works there if you choose it for intros.

If the Ultimate is switched off, or can't run something, it runs in VICE and the bar tells you why. You can choose which of your VICE setups is used for that in Settings.

- Tapes always run in VICE.
- `.g64` disks need firmware 3.15 or later.
- Saves you make on the Ultimate aren't kept. If you saved to a disk in VICE, the Ultimate gets that one.
- **Stop** resets the C64 and takes out any cartridge the app started. If the app changed the drive type or the memory expansion to run something, it changes them back. If you quit the app, whatever is running there carries on.
- Drive A has to be on as device 8, and the web and DMA services have to be on in the network settings. They are unless you changed them.
- If it has a network password, that's kept in `Data` with your other settings. It isn't encrypted.

I've only tried this with my own Ultimate 64, on firmware 3.14d. If you have a newer one, or a Commodore 64 Ultimate, I'd love to know if it works!

## Disks from any year

Click **Disks**, then pick a year, or let the app pick one, and it makes a disk of three demos and three games from your library. It goes for cracked games where it can, because you get the intros too. Sometimes those are better than the game! Each game links to all the other versions you have. If you'd rather pick things yourself, **Browse** lists what you have from that year.

The library doesn't say when a game came out. If you have GameBase64 (there's more about that below), the app gets the year from there, and picks from thousands more games.

If you don't, or if it's a game that GameBase64 doesn't know, the app looks for its music in the HVSC collections and uses the year from that. It's wrong now and then, and a game with no date might turn up as a surprise.

## Just released

New things turn up on Assembly64's server between updates. **Just released** lists the ones your last update didn't have, going back a month at most. They're sorted by the day they were added, so you'll see some very old releases in there as well, if somebody only just uploaded them.

Click one and the app gets its files from the server, then runs it. It's usually quick, but there's a second between files, so a demo with a few disks takes longer. The files are kept, so that only happens once. When the release arrives in an update the app uses that copy, and deletes its own. Your saves and stars stay.

The list is checked when you open it, if that hasn't been done in the last hour. Click **Check again** if you can't wait.

## GameBase64

If you have the [GameBase64](https://gb64.com) collection, choose its folder in **Settings**. Click the name of a game and you'll get its screenshots, covers, adverts, manual and notes, along with all the versions of it in your library. Clicking the picture still runs it.

You can search for the people who made a game too. Try "Rob Hubbard" or "Thalamus".

Lots of games have the same name. There are sixty called Mastermind! If the app can't tell which one you have, it'll ask, and it remembers what you said. It goes by the title for cracks, so if it gets one wrong, click **Not this game?**

The app only reads the GameBase64 folder. You don't need it for anything else in here.

## Intro show

This plays random crack intros, one after another, until you stop it. You won't see the same one twice until you've seen them all. I have over 13,000 of them, so that'll take a while..

![Twelve crack intros, from groups like Onslaught, Triumwyrat, Excess and Laxity](docs/images/intros.png)

Click **Next** to skip one or **Stay** to keep watching it. If you like one, star it and you'll find it in Favourites. You'll need the C64ORG or CSDb intros collection in Assembly64.

## Searching

The first time you open the app it reads the names of everything in your library. It does that in the background and it takes a few minutes. After that it only reads the collections that Assembly64 has updated.

Assembly64's folders don't always say who made something, so some results have no group. You might see the same release twice as well, if the app can't be sure that both copies are the same.

Competition folders only have the name of the group. When you open a competition, the app looks for the same files elsewhere in your library to find the titles. If it isn't sure, you'll see the group's name instead.

## CSDb

The screenshots, ratings and dates come from [CSDb](https://csdb.dk). [Their rules](https://csdb.dk/webservice/) say that programs must include a way to contact you, so nothing is fetched until you add your e-mail address in Settings. It's only sent to csdb.dk.

The app only asks for what you're looking at, one request at a time with a second between them, and it keeps the answers. The service is for personal, non-profit use, so please don't be mean to it.

To get a screenshot, the app needs the release's number on CSDb, and your library only has those for the latest update. For everything else it asks Assembly64's server, which Scooby kindly let me use. It sends the name and group of the release you're looking at, and nothing about you. That's one request at a time with a second between them too, and it isn't asked for those numbers until you've added your e-mail address.

The list in **Just released** and the **Charts** come from that server as well. So do the files when you run something from them that isn't in your library. So it can tell what was fetched, but not who you are. You don't need an e-mail address for that, but there won't be any screenshots without one.

If it can't be sure which release is the right one, you won't get a screenshot. I'd rather that than the wrong picture.

Competitions are found the same way, from the entries. If one isn't, click **Add CSDb link** on the competition's page. Paste in the address of the event on CSDb, or any release from it, or type the event's number. The app checks that it's the right party and year.

## Where things are kept

Everything is in `~/Documents/C64 Disk Box`:

- `Data` has your boxes, stars, setups and settings, and that includes your e-mail address. The search index, `library.db`, is in there too. It's about 300MB for a full library.
- `Pictures` has the screenshots from CSDb.
- `Saves` has any disks that a game saved to.
- `Downloads` has the files of anything you ran from **Just released** or **Charts** that wasn't in your library, until an update brings them.
- `VICE` has working files for the VICE that's running, and the default settings in `standard.ini`. Delete that one if you want to start again with a standard C64.

You can move it all to another folder in **Settings → Your disks**. The only thing kept anywhere else is a note of where that folder is, in `~/.config/c64-disk-box/location`. To back it up, quit the app and copy the folder.

VICE gets a copy of each disk. If a game saves to it, the disk goes into `Saves` and you'll get that one the next time you play. If Assembly64 brings a newer version of the disk, your old one is kept beside it with the date in its name.

The app only reads Assembly64's folders and never writes to them. If a collection's folder goes missing (I've had downloads fail) you'll see its name at the top of the window.

## Support Assembly64

None of this would work without Assembly64. Scooby and friends give it away for free and keep the servers going, so if you enjoy it, buy them a coffee on [Ko-fi](https://ko-fi.com/assembly64) or donate with [PayPal](https://www.paypal.com/donate/?hosted_button_id=8D6YK9LXULYPE). The links are in Settings too.

This app is my own project, so please report problems with it here and not to them.

## Licence

GPL-3.0-only. There are no games, ROMs or cartridges in here.

The demos, games and intros in the screenshots belong to the people who made them.

If something breaks, or you have an idea for it, open an issue and tell me about it.
