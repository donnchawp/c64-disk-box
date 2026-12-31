# Landing page on WordPress.com: design

Status: approved by Donncha on 30 Dec 2026.

Items marked *(my call)* were decided by Claude and are open to change. Everything else came from Donncha or was checked on 30 Dec 2026.

## Why

c64diskbox.wordpress.com says "Coming soon!" and the README is the only description of the app. People need somewhere to find out what it does and download it.

## Who it's for

Commodore 64 fans who will use VICE on their computer. Assembly64 users are the main group. The rest may never have heard of Assembly64, so the page has to say what it is and where to get it.

## Goals

1. Someone who has Assembly64 can get to the download from the top of the page.
2. Someone who hasn't learns that they need Assembly64 and VICE before they download anything.
3. Nobody is surprised by the security warnings, or by how little it has been tested on Windows and Linux.

## Not goals

- A manual. The README on GitHub does that. *(my call)*
- A blog, newsletter or contact form. *(my call)*
- Hosting the downloads. They stay on GitHub. *(my call)*

## This would be a failure if

- Someone thought the app works without Assembly64 and VICE.
- Someone thought it sends games to a real C64 or an Ultimate. It only runs them in VICE.
- It looked like an official Assembly64 page.

## Approaches considered

| Approach | Trade-off | Result |
|---|---|---|
| **Twenty Twenty-Five** | Free, with a monospace font and an editable header and footer. The switch is live immediately, and the header and footer need tidying | **Chosen by Donncha** |
| Keep Spearhead | Least work, but stuck with its fonts and no Site Editor | Rejected |
| Paid plan with custom CSS | Closest to the app's look, but costs money | Rejected |

## The page

Sections run full width and their text stays at the theme's reading width. *(my call)*

### 1. Top: white on C64 blue (`#40318d`)

> # C64 Disk Box
>
> I used to swap C64 disks with friends years ago. Now I get new disks every time Assembly64 updates. There's a mixed disk with a demo, two games and a note on it, like a friend used to send.
>
> Click a picture and it runs in VICE.
>
> **[Download the test version]** [New to Assembly64?]

Then `disk.png`. The first button goes to `https://github.com/donnchawp/c64-disk-box/releases`, the second to section 3.

Under the buttons, in small text: "It's free, for Mac, Windows and Linux."

### 2. What's in the box: light background

Three blocks, each with a heading and a short paragraph. The two pictures go beside the second and third.

> ## What's in the box
>
> ### Disks
> Don't fancy what's on this one? Click **Make me another disk** and you'll get a different demo and games. You can pick a year too, and get a disk of demos and games from 1987.
>
> ### Competitions
> See who came where at X2026, and go back through the same party in other years.
>
> ### Intro show
> Random crack intros, one after another, until you stop it. I have over 13,000 of them, so that'll take a while..

### 3. New to Assembly64?: dark text on the app's beige (`#e9e5d8`)

> ## New to Assembly64?
>
> Assembly64 is a huge collection of C64 games, demos, music and more, and an app to search and download it all. Scooby and friends give it away for free. C64 Disk Box works from the library it downloads, so you'll need it first.
>
> 1. Install Assembly64 and download some collections.
> 2. Install VICE, version 3.9 or newer. That's the emulator that runs everything.
> 3. Download C64 Disk Box and open it.
>
> It only runs things in VICE. It can't send them to a real C64 or an Ultimate.

Links: `https://assembly64.hackerswithstyle.se/assembly/index.html`, `https://vice-emu.sourceforge.io/` and the releases page.

### 4. Before you download: light background

> ## Before you download
>
> These are test versions. I've only used it on a Mac, so I'd love to hear how it goes on Windows and Linux.
>
> The app isn't signed, because I don't have an Apple developer account, and Windows will probably complain too. The download page tells you how to open it.
>
> The screenshots and ratings come from CSDb. Nothing is fetched until you add your e-mail address in Settings, because CSDb needs a way to contact you.
>
> There are no games or ROMs in it.

### 5. End: white on C64 blue, monospace, like the note on a disk

> None of this would work without Assembly64. If you enjoy it, buy them a coffee on Ko-fi.
>
> This is my own project, so tell me about any problems and not them.
>
> Source code / Report a problem

Links: `https://ko-fi.com/assembly64`, the GitHub repository and its issues page.

A small line below: "The demos, games and intros in the screenshots belong to the people who made them."

## Around the page *(my calls)*

- Site title "C64 Disk Box", tagline "A new disk every time Assembly64 updates", and the app's icon.
- No menu. There's only one page.
- The theme's sample footer goes. WordPress.com's own footer credit stays, because the free plan needs it.
- The page title isn't shown, so "C64 Disk Box" is the only main heading.
- The published "About" page came with the site. It becomes a draft, if Donncha agrees.

## Order of work

1. Show a local mockup. Nothing on the site changes.
2. After Donncha approves it, record the current theme and page so both can be put back.
3. Upload the three pictures and the icon, and save the new page as a draft. Check that colours set on blocks work on the free plan.
4. After Donncha says yes, switch theme, tidy the header and footer, and put the new content on the existing homepage.
5. Check it at desktop and phone widths: every link, the contrast and the picture descriptions.

## Needs from Donncha

These tools have to be turned on in the WordPress.com MCP settings: create page, update page, upload media, switch theme, update template part, update template and update site settings.

## Keeping it up to date

The page names no version of the app and links to the list of releases, so a new test version doesn't change it. It needs an edit when the app leaves testing, when someone has tried Windows or Linux properly, or when the screenshots get old.
