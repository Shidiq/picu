# Picu

Personal macOS task manager: Todoist speed, Notion as the database. Full spec: `PROMPT.md`.
Talk to the user in Indonesian. Code, identifiers, commits and comments in English. The user's shell is fish.

## Rules that must not be broken

1. The UI never waits for the network. It reads and writes local SQLite only.
2. Tasks are never lost or duplicated: offline, force quit and Notion errors included.
3. Production is for the installed app (approved 2026-12-22) and the Android app "Picu" (approved 2026-12-31) only. Development, tests and trials use the test databases.
4. Never trash pages or change the schema in production without the user's approval.
5. The Notion and Todoist tokens live only in the macOS Keychain. Never in files, logs, arguments, git or chat.

`Decluter` is the real option name. Do not correct it.

## Status

All phases done. Since 2026-12-22 the installed app writes to the production databases (126 tasks, 48 projects then).
Backups from before the first write are in `~/Library/Application Support/id.picu.desktop/backup`.

The test setup lives in `~/Library/Application Support/id.picu.desktop/uji`. **A build started without `PICU_DIR` opens the
production data**, so run every trial with `PICU_DIR` set to that folder. Never put a test `picu.db` next to the production
`config.json`: its outbox and page IDs belong to another database.

The Todoist mirror is off by default. In production the user switched it off on purpose on 2026-12-27, after a short time on:
leave it off unless asked. It added a third migration: older
builds refuse a migrated `picu.db`, and both production and `uji` are migrated. Trials use the Todoist project "Picu Uji",
production uses "Picu". Never send commands to anything else in the user's Todoist account.

The calendar is off by default too and has been on in production since 2026-12-27. Trials write to the calendar
"Picu Uji", production to "Picu". No migration. Design and plan: `docs/superpowers`.

The Kuliah page (lectures) is off by default. It has a database of its own, `lectures.db`, and no migration. Trials use
`logs` and `offerings` in `dev/test-ids.json`. In production since 2026-12-30, with the user's approval, after a
backup and a comparison without differences. Design: `docs/superpowers/specs/2026-12-30-lectures-design.md`.
Android has been cleared for production since 2026-12-31, with the user's approval, after a backup (`before-android-2026-12-31`), a
comparison without differences and version 1.6.0 on the Mac. The app is "Picu" (`id.picu.android`), next to "Picu Uji"
(`id.picu.android.trial`). An older Mac app must never run beside it: it would make the next task of a series twice.
iPad and iPhone stay on the test databases.

The user's lecture notes and student data are private: only fictional ones in code, tests, logs, pictures and commits.

## Architecture

- `crates/picu-core`: `model` (task fields and status rules), `store` (SQLite, outbox, views),
  `notion` (HTTP, error classification, property mapping), `sync` (engine and run loop). No Tauri dependency.
- `picu-core::todoist`: `Mirror` shows Today in one Todoist project and takes back ticks. State: table `todoist` and the
  `todoist` key in `meta`. Independent of `sync`: own connection, own lock (`picu.todoist.lock`), never the outbox.
- `picu-core::calendar`: which events the calendar should have, and the difference with those it has. Pure: no EventKit, no
  table, no queue. Independent of `sync` and `todoist`: own connection, own lock (`picu.calendar.lock`).
- `picu-core::lectures`: lectures from Notion (Lecture Logs, read and partly written; Course Offerings, only read): store,
  engine, and which lecture belongs in which part of the page. Independent of `sync`: own database, own `Client`, own lock
  (`picu.lectures.lock`). It reuses the sending, errors and `Timing` of `notion` and `sync`.
- `picu-core::app`: every UI action as one serializable `Command`, plus the undo stack.
- `picu-core::parser`: one typed line to a task, Indonesian and English. Pure; every rule has a row in its test tables.
- `crates/picu-cli`: developer CLI. It reads the same Keychain item as the app.
- `picu-core::recurrence`: RRULE subset: parse, print, describe in Indonesian, next date.
- `src-tauri`: the shell. One `call` command, events `status`, `changed` and `undo`, and a thread for the engine.
  `quick`: the Quick Add panel (a non-activating `NSPanel`, preloaded and hidden) and its global shortcut, kept in
  `config.json`. `reminders`: notifications scheduled with macOS itself, no timer. `refresh` in `main` updates both
  the menu bar count and the reminders after every change. `todoist`: the mirror's thread, switch and status event.
  `calendar`: EventKit on a thread of its own: permission, reading, writing, switch and status event. `refresh` wakes it.
  `lectures`: the thread, switch and status event of the lectures, and the lecture whose reminder was clicked.
  `config`: the only writer of `config.json`; it keeps every other setting.
  `login`: a launch agent that runs `open … --hidden`.
- `src-mobile`: one shell for iPad, iPhone and Android, on the test databases, and on Android also in production
  (see "Status"). Same core and UI, without
  reminders, calendar, Todoist and lectures. The user types the token into `Token.svelte`. iOS keeps it in the Keychain of the
  device, Android encrypted with a key of the Android Keystore. What needs Kotlin is in `gen/android`: `DevicePlugin` (token,
  links), called by `device.rs`, and `MainActivity` (Back). `gen/android` is committed, but not its `generated` folders.
- `src`: Svelte 5 + TypeScript UI. No business rules here; dates arrive already in local time.
  `App` holds all state, keys and actions. `Sidebar`, `Toolbar`, `Row`, `Month`, `Board`, `Areas` and `Projects`
  only show and report. `lib/list.ts` filters and sorts what the core returned, and is pure.
  `areas` and `projects` are pages of the UI, not views of the core: they show the sidebar's own data.
  `Lectures` is the Kuliah page, with three tabs. The tab is part of `view`, and changing it saves a note being written. `App` hands it the keys only while it is open, so they keep their meaning elsewhere.

Invariants to keep:

- Visible fields = `base` (last known Notion values) + queued outbox patches, in order. Never write `fields` directly.
- `outbox.sent_at` is set before a request leaves. While it is set, the outcome is unknown and must be
  verified (`Client ID` search or page read) before anything is repeated.
- `Timing::settle` must stay well above the request timeout.
- One engine per database (file lock), one request at a time.
- `Engine::changes` moves only when a pull brought something new. Every bump reloads the page, the menu bar and the calendar,
  and every needless write is a flush to disk, so an idle pull must do neither.
- The user may withdraw an outbox entry while a request is on its way: after an `await`, a missing entry is no error.
- A task is hidden only after a direct read of its page confirms it is gone.
- In the UI, `view` changes together with its rows, never before them, and dialogs close synchronously:
  a key pressed right after Enter must not be lost.
- Edit > Undo in the menu bar is ours. The built-in item swallows Cmd+Z.
- A repeating task gets its successor inside the transaction that shows it as done (`create_next`, called by `rebase`),
  whether the completion came from here or from Notion. A row seen for the first time is no completion, except a page that
  another Picu made after the last pull (`insert_remote`): it was begun and done while this one was not looking.
- Only the Mac makes successors. iPad, iPhone and Android call `Store::follow` before their engine starts, because two devices would
  make two pages: a first create is sent without a search, and each may compute another date.
  The successor's ID derives from the finished task and the date. Reopening here takes back an untouched successor;
  reopening in Notion trashes nothing.
- A due date with a later last day is a range: it starts on the first day, and the last one is the deadline. Views select by
  the start (`shows`); order, lateness, colors and the filter go by the deadline (`Due::until`, and only `deadline` in
  `lib/list.ts` for the UI). `reschedule` moves the start and never the deadline; only `repeated` moves both.
- Nothing may take the store lock while the main thread waits on the holder: `refresh` releases it before the tray call.
- `rows` in `App` is what is on screen, in that order: filtered, sorted, without closed sections. Keys act on
  nothing else, so whatever hides a task must also move `currentId` (`keepCurrent`, `turn`).
- WebKit draws today and 12:30 in empty date and time fields, and calls a date field that was just emptied by code invalid
  until it is emptied again. `Editor` covers the first and `clearDue` does the second. Chromium does neither, so try such
  fields in a `WKWebView`.
- iOS, tried in the Simulator (27.3): what `:hover` shows costs the first tap, so such rules need `@media (hover: hover)`. Keys that
  follow a `value` set by code are dropped, those after `execCommand('delete')` are not (`reset` in `Composer`). The keyboard
  covers the page without resizing it (`covered` in `App`).
  The key that hides the iPad's keyboard leaves the focus in the field, the iPhone's takes it away.
- The phone layout starts below the Mac window's minimum of 560 px: `max-width: 559px`, written in `App` (`phone`) and in the
  styles alike. There the sidebar is a drawer (`drawer`), and a tap on a row opens the form, which has "Buka di Notion".
  Fields need 16 px there, or iOS zooms in.
- Android: Back runs `back` in `App`, the same as Escape, and with nothing to close Picu goes to the background. Certificates are
  checked against Mozilla's roots from the build (`Client::new`), because Android's own check needs one more Kotlin library.
  The address `#token` scrolls to an element with that ID, so there must be none.
- Pull to refresh (`Pull`) exists only for touch. On the Mac the button and Cmd+R stand in for it, and all call `syncNow` in `App`.
  `Engine::refreshed` answers every `Signal::Focused`, also when nothing is new or it failed: `status` and `changes` stay still
  then, and the ring would turn forever. On iPad, iPhone and Android coming back to Picu asks Notion at once, because the
  engine's clock may stand still while the device sleeps.
- In `App`, `load` may scroll to the current row and `refresh` may not: changes from sync must not move the list.
- The folded connections in the sidebar still show whatever is offline or failed. Nothing may hide a failure.
- The board exists only in Today (`shape` in `App`). Its columns come from `columns` in `lib/list.ts`. `Not started` is never a
  target, because the core turns a dated one into `Backlog`. Selesai goes through `complete`, like the checkbox.
- `dragDropEnabled` stays false for the main window: Tauri's own handler swallows every drag inside the page. That is why
  `App` refuses dropped files itself.
- Colors (`app.css`): ink for what can be acted on, never an accent. Red late, failed or priority Tinggi, amber Sedang,
  blue Rendah, green today and done. The eight `.hue` classes belong to areas and,
  on the Kuliah page, to courses. `hues` chooses them, `localStorage` keeps them (`hues`, `course-hues`).
  Text on a tinted surface uses `--muted-tint`.
- The UI says "tugas", "subtugas" and "deadline". "Task" stays only in names that belong to Notion.
- `src/lib/Settings.svelte` and the command list call the same functions in `App`. A new setting goes into both.
- `src/lib/Composer.svelte` is the only task input. Quick Add (`#quick`) and the main window share it.
- A subtask is a normal task whose `parent` field (Notion: the relation `Parent task`; in production
  it belongs to Notion's own sub-items feature, with `Sub-task` as its other side, which Picu ignores) names another one: by page ID,
  or by local ID until that page exists. Its entry waits for the parent's page, and drops the link if that page is gone
  (`Engine::settle_parent`).
  Closing or moving a parent here takes its active subtasks along in the same transaction (`Store::edit_family`).
- Offsets between the parser and the UI are UTF-16.
- Todoist: no queue. `Mirror::plan` compares `View::Today` with `sent`, what Todoist last accepted. A command is saved
  with its UUID before it leaves and repeated word for word until its outcome is known. After 13 days Todoist may have
  forgotten the UUID, so a create is matched by text and age instead (`renew_old_commands`).
- Todoist: the order of `Mirror::round` protects ticks. Creates of unknown outcome, then the pull, then everything else.
- Todoist: only explicit proof (`checked`, or `completed` in the activity log) completes a task. An item that is missing
  or deleted never does. A tick and the end of its mapping are one transaction (`store::complete`).
- Todoist: commands name only items from the table, and none is closed or deleted while it has subtasks there.
- Todoist: a lost project halts the mirror until the user retries. It is never recreated silently.
- Calendar: `picu-id` in an event's notes is the only link to its task. Events without it are never touched.
- Calendar: events are made in a narrower range than is read, or they would not be found again and be made twice.
- Calendar: compare only what every calendar keeps. Notes are searched for the link, never compared as a whole, and
  availability is not compared at all. Otherwise a round writes the same event forever.
- Calendar: one way. Nothing in the calendar ever changes a task, and Picu never creates a calendar.
- `calendar::setup` and `lectures::setup` run before the first `refresh`, which needs their state.
- Lectures: Picu changes existing ones only. It never makes, deletes or moves one, and never writes to Course Offerings.
- Lectures: visible = `base` + `patch`, computed when read. Only fields the user changed are in `patch`, because writing a
  text again strips its formatting. `sent` is the patch on its way: while it is set, nothing may be dropped from `patch` for
  being equal to `base`.
- Lectures: only `absorb` replaces `base`, for push and pull alike, and it records what the user's change overwrites.
- Lectures: a lecture is called by its title in Notion (`name`). `place`, the course with its number, stands in for an empty
  title and is the first text of `G`.
- Lectures: `Done` is derived from `Status` when that is sent. Old rows that disagree are left alone.
- Lectures: options are checked against the schema before every write.
- One undo stack in `App` for tasks and lectures. Switching the lectures off drops their steps.
- Reminders of tasks and lectures are merged and sorted in `App::agenda`: `reminders::schedule` removes whatever is not in
  its list. IDs of lectures start with `kuliah:`.
- The event `lectures` only makes the UI ask for the status again. Taking the status from the event would let a late answer
  to the switch hide a newer one. Todoist and the calendar still do that.
- No CSS animation may start from invisible: WebKit freezes it while the window is covered.
- Options missing from the Notion schema are never sent: Notion would add them to the schema.

## Notion facts verified on 2026-12-22 (`Notion-Version: 2026-12-01`)

- `last_edited_time` is rounded to the minute. Detect conflicts by comparing property values
  with the last synced values, never by timestamp.
- Send `filter_properties` on every query, or only the title comes back.
- A 503 on create may carry `additional_data.committed_resource_id`. Use it before searching by `Client ID`.
- Archived pages (`is_archived`) are hidden from default queries. `archive_status: "all"` includes them.
- Queries stop at 10,000 rows with `request_status.type = "incomplete"`. Never infer deletions from that.
- A trashed page is still readable by ID, with `in_trash: true`.
- Seen once (2026-12-22): trashing answered 200 and the page left query results, yet a direct read still showed it live.
- No idempotency header is documented, so `Client ID` stays the duplicate protection.
- A select option that is not in the schema is accepted and added to it (2026-12-30).
- Writing to a trashed page answers 400, not 404 (2026-12-30).
- The rate limit belongs to the connection: two clients with one token got 429 in the same second, after 244 requests in
  46 s together, `Retry-After` 26 (2026-12-30).

## Todoist facts verified on 2026-12-27 (`/api/v1`)

- Repeating a UUID answers `ok` with the same `temp_id_mapping` and applies nothing. Remembered for at least 14 days (docs).
- An incremental sync reports finished items with `checked: true`. A deleted item comes back blank, its tick included, so
  a tick that crossed our delete shows only in `activities`. That log lags (4 to 23 s seen); once it shows `deleted`,
  the earlier events were there too.
- A full sync leaves out finished and deleted items alike. `tasks/{id}` tells them apart: finished ones answer 200,
  against the docs, and deleted ones 404.
- `item_complete` and `item_delete` take subtasks along. On a deleted item both answer `ok`, `item_update` answers
  `ITEM_NOT_FOUND`.
- Titles are cut at 2,048 characters and descriptions at 16,383, without an error. `p1`, `#x` and `@x` stay plain text.
- Archiving a project keeps its items: they come back when it is restored.
- Limits: 100 commands per request (tried); 1,000 partial and 100 full syncs per 15 minutes, 1 MiB per request (docs).
- The free plan allows 5 projects. Creating "Picu" needs a free one.

## EventKit facts verified on 2026-12-27 (macOS 27.3, Google account)

- The hardened runtime needs the entitlement `personal-information.calendars` besides the usage text in `Info.plist`.
- The permission survives rebuilds signed with "Picu Local Signing": it follows the certificate, not the `cdhash`.
- Start trials with `open --env PICU_DIR=…`. A binary started from a terminal asks on behalf of the terminal.
- To try the UI next to the installed app: `tauri build --config '{"productName":"Picu Uji","identifier":"id.picu.trial"}'`,
  with another `shortcut` in the `config.json` of `uji`. Remove that bundle afterwards.
- A click on a notification starts a closed app without the variables of `open --env`, so a trial bundle would open the
  production data. Before trying notifications, put `PICU_DIR` into `LSEnvironment` of its `Info.plist` and sign it again
  with `codesign -f -s "Picu Local Signing" --preserve-metadata=entitlements,flags,identifier`.
- An all-day event must end at 23:59:59 of its last day. Midnight of that day loses it.
- Title, emoji, times and notes survive Google in both directions. Events reach Google in seconds, while changes made in
  Google took up to 2 minutes to reach the Mac.
- An event without a calendar has no availability.

## Keychain and signing (corrected 2026-12-22 on the login keychain)

The login keychain ties an item to the exact binary (`cdhash:` partition) unless the certificate comes from Apple.
A self-signed identity therefore prompts after every build. The phase 0 test missed this because keychains made with
`security create-keychain` use an older format without partitions. So the token is read through `/usr/bin/security`.
Builds are still signed with "Picu Local Signing" (`dev/signing.sh`), which keeps the app's identity stable.

## Measured on 2026-12-22, release build, 2,000 tasks

Quick Add 32 to 50 ms from shortcut to painted (measured with 16 tasks), Enter to saved median 11 ms, max 13 ms,
view switch median 11 ms, max 27 ms, search median 12 ms, max 17 ms, start to list 354 to 400 ms, first start after a build 869 ms,
155 MB with all WebKit processes, no CPU time used in 15 s idle.

## Versions

Semantic versioning, written once: `version` in the root `Cargo.toml`. Raise it in the commit that ships the change: patch for a
fix, minor for a feature, major when data or settings of the previous version no longer work. The build number is the number
of commits, set by `dev/install.sh`. About ("Tentang Picu") is the standard panel of macOS: it reads both from the bundle, and
its text is `src-tauri/Credits.rtf`.

## Commands

- Tests and lint: `cargo test`, `cargo clippy --all-targets`, `cargo fmt`
- UI checks: `corepack pnpm check`, `corepack pnpm test` (pnpm is not installed globally)
- Build and install: `dev/install.sh`. Only build: `corepack pnpm tauri build`
- Run on another data folder: `env PICU_DIR="$HOME/Library/Application Support/id.picu.desktop/uji" target/release/picu`
  (without a `config.json` it stays local)
- UI in a browser on a database copy: `PICU_DB=dev/ui.db cargo run --example serve` and `corepack pnpm dev`
- iOS trial: `dev/ios.sh` builds `target/ios/Picu Uji.app` for the Simulator, with the Rust of rustup (keg-only; Mac builds keep
  Homebrew's). It reads `config.json` in its own container: put only the IDs of `dev/test-ids.json` there. Started with
  `SIMCTL_CHILD_PICU_ASK_TOKEN=1` it forgets the token and asks again. The Simulator cannot read the Mac's Keychain.
- On a real iPad or iPhone: `dev/ios.sh <UDID>` builds, signs through `src-mobile/Device.xcodeproj` (which only wraps the binary of
  cargo), installs and copies `dev/test-ids.json` as `config.json`. The Apple account is a free one: the app stops 7 days after
  its profile was made. Needs Developer Mode on the device (`idevicedevmodectl -u <UDID> reveal` shows a missing menu) and,
  the first time, the user's trust in Settings > General > VPN & Device Management. First run on an iPad on 2026-12-31.
- Android: `dev/android.sh` builds `target/android/Picu-Uji.apk`, `dev/android.sh --production` builds `Picu.apk` for the real
  databases. Both are signed with the debug key of this Mac and contain the database IDs, so never publish them. Never start
  the production one with a real token anywhere but on the phone. `-f tauri/devtools` opens the page to an inspector: only for the
  emulator (`Picu_Uji`), never for the phone. The phone gets the APK as a file: its Developer options stay off, because of the
  user's banking apps. For the same reason nothing is installed on the iPhone. First run on the phone (realme, Android 15) on
  2026-12-31: connected, and the banking apps still open.
- Try the core: `cargo run -p picu-cli` prints the usage
- Compare production with Picu, read-only: `python3 dev/production.py compare`. Back it up: `… backup`. `picu-cli` writes to the test databases
  only: with any other `PICU_IDS` file, `Config::read_only` refuses everything except reads and queries.
- Add the Notion properties Picu needs, after a backup: `python3 dev/production.py add-properties` (changes the schema: ask first)
- Force quit test on the test database: `dev/kill_test.sh 100`
- Local latency: `cargo run --release --example perf`

- Store the token (hidden prompt): `security add-generic-password -U -s picu-notion -a notion -w`
- Delete the token: `security delete-generic-password -s picu-notion -a notion`
- The same for Todoist: item `picu-todoist`, account `todoist`
- Mirror tests alone: `cargo test -p picu-core --test todoist`, lectures: `--test lectures`
- Compare the lectures with production, read-only: `python3 dev/production.py compare-lectures`
- Lecture databases for tests: `python3 dev/notion_probe.py setup-lectures`, their API proof: `prove-lectures`
- Check the connection: `python3 dev/notion_probe.py check`
- Re-run the API proof: `python3 dev/notion_probe.py prove`. `check` and `prove` now stop on purpose, because the
  connection can see production

Test database IDs are in `dev/test-ids.json` and production IDs in `dev/production-ids.json`
(`{"projects": "…", "tasks": "…", "logs": "…", "offerings": "…"}`). Neither is committed: the repository is public.
The app reads its IDs from `~/Library/Application Support/id.picu.desktop/config.json`, next to `picu.db`.
