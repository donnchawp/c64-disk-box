# Just released: build plan

**Goal:** a page of what has been added to Assembly64 since the last update, which can be run.

**Spec:** `docs/superpowers/specs/2027-01-01-just-released-design.md`

**Approach:** the worker asks the server, one thing at a time, and keeps the list in the store. Fetched files go in `Downloads/{category}/{number}`, which is treated as a small library with one collection, so running, saves and disk order work on it unchanged.

## Rules for every task

- Test first, and see it fail for the right reason. Never ask the real server from a test.
- One request at a time, through the same `Manners` as number lookups.
- Nothing is pushed or installed.

## Review focus

- The list changes between two pages, so an entry turns up twice or is skipped.
- A fetched release arrives in an update while its page is open.
- Another copy of the app has the lock.
- The folder is moved while something is being fetched.
- A file's path is hostile, or two paths end up the same.

## Tasks

- [x] **1. What the server says.** `csdb.rs`: a reply over the limit is an error, 20 MB for Assembly64 and 8 MB for CSDb. A folder that doesn't exist is `Absent`, which `Manners` counts as an answer. `assembly.rs`: `latest(from)`, `files(category, id)` and `file(category, id, n)`.
- [x] **2. The list.** New `fresh.rs`: `Kept` list with `add(page, first)`, `since(store)` which leaves out what an update brought and stops at three of those in a row, and `release(&Item)`.
- [x] **3. Fetching.** `fresh.rs`: `Fetching` takes one step per call, writes to `Downloads/.part`, and renames it once every file is whole. `shelf(downloads)` is the small library, and `arrived(store, release)` gives the library's own entry for it once there is one.
- [x] **4. The worker.** `Ask::Fresh`, `Ask::Fetch`, `Ask::Forget`, with a fetch ahead of CSDb work. Formats are noted for fetched releases, and fetched files are deleted once the library has the release.
- [x] **5. The folder.** `place.rs`: `Downloads` moves and is cleared with the rest.
- [x] **6. The page.** `Page.fresh`, its place in the sidebar, kinds, **Check again** and **Show more**. Running one fetches it first, and **Stop** cancels.
- [x] **7. Words.** Settings, `README.md` and the Mac's "Read me first". The ones for Windows and Linux are on their own branches, and change when this is merged there.
- [x] **8. Checks.** All tests, clippy, a look at the page, one try of the worker against the real server, then a fresh review.
