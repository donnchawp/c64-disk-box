# Landing page Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace "Coming soon!" on c64diskbox.wordpress.com with the approved landing page.

**Architecture:** One page of core blocks in Twenty Twenty-Five, with colours set on the blocks. The markup is written by a script and tried in a local WordPress first. The site is changed through the WordPress.com MCP.

**Tech Stack:** WordPress blocks, Twenty Twenty-Five, WordPress Playground, the `wpcom-mcp` server.

**Spec:** `docs/superpowers/specs/2026-12-30-landing-page-design.md`

## Global Constraints

- Site: `c64diskbox.wordpress.com` (260119324). Touch no other site on the account.
- The homepage is page 2. The About page is page 1. The theme now is Spearhead.
- Free plan: no Global Styles, no custom CSS, no HTML blocks.
- The page's text is the text in the spec. Don't add claims to it.
- Donncha says yes before anything goes live, and again before About becomes a draft if anything has been written there.

## Review Focus

- A reader arriving on a phone: nothing wider than the screen, and each picture follows its own text.
- The free plan drops the block colours: white text on white would be unreadable. Check the draft before the theme switch.
- The theme switch leaves a header, menu or footer around the page: only the page and WordPress.com's own credit should show.
- "New to Assembly64?" goes to its section, and not to the top of the page.
- A picture is still loaded from the local mockup's address.

## Files

Working files are in `.superpowers/landing-page`, which git ignores:

- `build.py IMAGE_BASE` writes `homepage.html` (the page) and `check.js` (the check that every block is valid).
- `blueprint.json` and `setup.php` run it in a local WordPress.

---

### Task 1: The mockup

- [x] Write the page as blocks and run it in a local WordPress with Twenty Twenty-Five.
- [x] Run `check.js` in the editor. Expected: `bad` is empty.
- [x] Take screenshots at 1280 and 390 wide. Expected: nothing wider than the screen.
- [x] **Donncha approves the mockup.**

### Task 2: A draft on the site

Needs these tools turned on: create page, update page, upload media, switch theme, update template, update site settings. "Update template part" isn't needed any more.

- [x] Save the way back to `.superpowers/landing-page/before.json`: the theme, the raw content of pages 1 and 2, and the site title and tagline.
- [x] Upload `disk.png`, `competition.png`, `intros.png` and `ui/icon/icon.png`, with the picture descriptions from `build.py`.
- [x] Change `build.py` to take the uploaded address and ID of each picture, and run it. Expected: `grep -c 127.0.0.1 homepage.html` prints 0.
- [x] Create a draft page called "Home (new)" with that markup, then read it back. Expected: every `#40318d`, `#9a8fe8` and `#e9e5d8` is still there. If any are missing, stop and tell Donncha.

### Task 3: Go live

- [x] **Donncha says yes to going live.**
- [x] Switch to `pub/twentytwentyfive`.
- [x] Change its `page-no-title` template to `<!-- wp:post-content {"layout":{"type":"constrained"}} /-->`, which leaves out the header and footer.
- [x] Put the markup on page 2 and set its template to `page-no-title`.
- [x] Set the title to "C64 Disk Box", the tagline to "A new disk every time Assembly64 updates", and the icon to the uploaded one. If the tools can't set the icon, ask Donncha to do it.
- [x] Turn page 1 (About) into a draft if it only has the sample text. If it has anything else, ask first.

### Task 4: Check it

- [x] Open the homepage logged out, at 1280 and 390 wide. Expected: one main heading, no menu, no sample footer, nothing wider than the screen.
- [x] Open every link. Expected: all of them answer, and "New to Assembly64?" goes to its section.
- [x] Check the contrast of each text and background pair. Expected: at least 4.5 to 1.
- [x] If something is wrong and can't be fixed straight away, put everything back from `before.json`.
- [x] Move the "Home (new)" draft to the trash.
