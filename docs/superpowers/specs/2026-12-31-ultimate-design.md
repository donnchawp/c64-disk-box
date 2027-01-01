# Running on an Ultimate 64: design

Status: approved by Donncha on 31 Dec 2026, after the hardware test passed. The first version is built, and works on the real machine.

Items marked *(my call)* were decided by Claude and are open to change. Protocol details come from the firmware's source and documentation, and those under "Tested" were tried on Donncha's machine.

## Why

Donncha has an Ultimate 64 and wants to run demos, games and the rest on it from the app, as Assembly64 can.

## Goals

1. Run on the Ultimate with the same click that starts VICE.
2. Choose it for one release, or for a kind such as demos, and have that remembered.
3. If the machine isn't available, run in VICE instead *(Donncha, 31 Dec)*.
4. Swap disks from the bar while something is running.

## Not goals

- Keeping saves made on the Ultimate. They go to its own temporary copy.
- Tapes (`.tap`). No network command was found for them.
- Showing its picture or playing its sound in the app.
- More than one Ultimate *(my call)*.
- The Ultimate II+ cartridge. It may work, but there isn't one to test on.

## This would be a failure if

- The window froze while looking for a machine that is switched off.
- Something ran in VICE without the app saying why.
- A save was lost without warning.
- It changed settings stored on the Ultimate.

## Approaches considered

| Approach | For | Against |
|---|---|---|
| **A. Another setup in the Run menu (chosen by Donncha)** | Remembering it per release and per kind already works | Config files and cartridges mean nothing to it |
| B. Its own button beside Run | Easier to notice | A button everywhere, and it can't be the default for demos |

## What the user sees

- **Settings** has an Ultimate 64 section: Find, an address, and an optional network password. The password is stored unencrypted in `Data`, and Settings says so.
- **Ultimate 64** is in the menu beside Run, and in the choices for each kind, once an address is set.
- **The bar** shows the same disk buttons as for VICE. Stop reboots the C64, because a plain reset leaves a cartridge in and starts it again.
- The app can't tell when you have finished on the C64, so the bar stays until Stop or the next Run.

## Falling back to VICE

The app checks that the machine answers before something is run on it, in the background and for two seconds at most *(my call)*. Once it hasn't answered, VICE is used at once, without waiting *(Donncha, 31 Dec)*. Every five seconds the app asks whether it's back *(my call)*. It also asks when the app opens.

| What happens | What the app does |
|---|---|
| It doesn't answer | Runs in VICE. The bar says "NAME in VICE: your Ultimate isn't answering" |
| It refuses the password | Runs in VICE, and says the password is wrong *(my call)* |
| It can't run the file, such as a `.tap` | Runs in VICE, and says so *(my call)* |
| It stops answering while something is being sent, or after | Says so. VICE doesn't start by itself *(my call)* |
| VICE isn't installed either | Says that neither is available |

- **Which VICE setup:** the one for that kind. If that is the Ultimate too, the one chosen in Settings for this *(Donncha, 31 Dec)*, which starts as Standard C64. Tapes only use their own setting or Standard C64, because a fast disk ROM can't load them *(my call)*.
- **The choice isn't changed,** so the Ultimate is used again once it's back.
- VICE no longer has to be installed to run something on the Ultimate.

## How things run

| File | How |
|---|---|
| PRG, CRT, SID | Uploaded to `/v1/runners` |
| D64 up to 200,000 bytes | `RUN_IMG` on TCP port 64, which mounts, loads and runs. Bigger ones are silently dropped |
| Bigger D64, and G64, D71, D81 | Upload to `/v1/drives/a:mount`, which also sets the drive type, then send a tiny program to `run_prg` that queues the keys for `LOAD"*",8,1` and `RUN`. If the disk changed the drive type, Stop puts it back: a D71 or D81 usually does, and a D64 or G64 turns a 1581 into a 1541 |
| Another side | Uploaded to `/v1/drives/a:mount`, with no reset |
| `.reu` | Switch the expansion on at the right size, fill it through port 64, then run. Put the setting back on Stop. 16 MB takes about 40 seconds, so the bar shows how far it has got, and Stop cancels it *(my call)* |
| T64 | Not in the first version. It runs in VICE |

- `saves::begin` already makes copies, so the Ultimate starts from any save kept from VICE, and nothing can write to the library. While something that can save is running, the bar says saves aren't kept.
- Successful answers can have something in their `errors` list, so only the HTTP status counts.
- A 403 when putting a disk in means the last one still has changes to write, so the app tries again for a few seconds. For anything else it means a wrong password.
- If Stop doesn't get through, the button stays for one more try. If that fails too the bar can be dismissed, because the Ultimate may be off. What couldn't be put back is remembered, and Stop puts it back after the next thing that runs there.
- If the app is closed while something runs, the drive type and expansion stay changed until the Ultimate is switched off.
- Settings are changed in memory only, never with `save_to_flash`.

## Tested

On Donncha's Ultimate 64 with firmware 3.14d, using a script that has since been deleted. Donncha watched the screen.

| Test | Result |
|---|---|
| Finding it with a broadcast | Worked |
| PRG (99 Luftballons) | Started by itself, 1.9 seconds to send |
| D64 through port 64 (Codeboys & Endians) | Started by itself |
| Swapping sides (We Are The Anomaly) | Carried on, 1.4 seconds to send |
| D81 (Krill's loader test) | Loaded after changing the drive type |
| 16 MB `.reu` (BluREU) | Worked, but took 40 seconds to fill |

- The colon in a command such as `runners:run_prg` must not be sent as `%3A`, or the answer is 404.
- **From the app itself,** Donncha has since run a demo from a D64, swapped disks, played a SID, reset the C64 with Stop, and had VICE take over with the Ultimate off.
- **Cartridges** (Acid Runner, Double Dragon II) start, but Stop started them again, and running one twice left the screen black. The app now reboots the C64 on Stop and before each cartridge. Both work now, and so does a D64 run straight after a cartridge.
- **The loader** for the other disk types was tried in VICE with a D64, G64, D71 and D81. From the app, a D81 (Alien 3), a D71 (Ultima IV Gold), a 2 MB `.reu` (Llama2.C64) and a 16 MB one (HaunebuII) all worked on the real machine.
- **G64 needs firmware 3.15.** Older firmware leaves it out of the table of disk types for `/v1/drives`, and the source of 3.14d and 3.14e shows it. The app uses VICE and says which firmware it needs.
- **Not tried yet:** G64 on firmware 3.15, a D64 too big for port 64, a network password, and firmware 3.15.

## Order of work

1. **Hardware test,** with a throwaway script. Done, and nothing had to be dropped.
2. **First version:** Settings, the fallback, PRG, CRT, SID, D64 and swapping sides.
3. **Then:** the other disk types and `.reu` files. Done, except that G64 has only been tried in VICE.
4. **Then:** the intro show, which falls back only when it starts. Done, and tried on the real machine: a few minutes of it, Next, Stay, Stop, and the Ultimate switched off during and before a show.

## The intro show

- It runs there when Ultimate 64 is the setup for intros. Next, Stay and the times work as in VICE, and Stop reboots the C64.
- Each intro is sent to `run_prg`, which resets the C64 first, so one that has crashed can't hold up the next. The answer comes once it is loaded, and its time starts then.
- If the Ultimate isn't there when Play is clicked, the whole show runs in VICE and the bar says why.
- If it stops answering later, the app keeps trying for ten seconds. Then the show ends and says why. VICE doesn't take over, because an intro may still be running on the Ultimate *(my call)*.

The script is deleted when the first version is finished.

## If there were 100 times more

With 100 Ultimates, the app's single "now running" slot would hurt first, and then choosing a machine from a list. One machine needs neither.

## Testing

Test-first, against a small pretend Ultimate on this computer:

- When it doesn't answer, VICE is used with the right setup, the reason is shown, and the choice is still the Ultimate afterwards.
- A file it can't run goes to VICE.
- A disk that is too big for port 64 goes the other way.
- Swapping sides sends the right disk and doesn't reset.
- An unchanged disk isn't kept as a save.
- The expansion setting is put back on Stop.

Then by hand on the real machine: the file types not tried yet, and pulling out its network cable.

## Left to the builder

- How `View` holds either a VICE or an Ultimate as the thing that is running.
- What `mac/Info.plist` needs so macOS can ask for local network access.
