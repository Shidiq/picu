# Picu

Personal macOS task manager: Todoist speed, Notion as the database. Full spec: `PROMPT.md`.
Talk to the user in Indonesian. Code, identifiers, commits and comments in English. The user's shell is fish.

## Rules that must not be broken

1. The UI never waits for the network. It reads and writes local SQLite only.
2. Tasks are never lost or duplicated: offline, force quit and Notion errors included.
3. No access to the production databases before the user approves Phase 5.
4. Never trash pages or change the schema in production without the user's approval.
5. The Notion token lives only in the macOS Keychain. Never in files, logs, arguments, git or chat.

`Decluter` is the real option name. Do not correct it.

## Status

Phases 0 to 3 done against the test databases: API, sync core, main window, Quick Add, parser, menu bar, notifications.
Next: phase 4 (recurrence engine, launch at login, signing, performance numbers, install, README).
Until then `Recurrence` is only written; completing a recurring task does not create the next one.

## Architecture

- `crates/picu-core`: `model` (task fields and status rules), `store` (SQLite, outbox, views),
  `notion` (HTTP, error classification, property mapping), `sync` (engine and run loop). No Tauri dependency.
- `picu-core::app`: every UI action as one serializable `Command`, plus the undo stack.
- `picu-core::parser`: one typed line to a task, Indonesian and English. Pure; every rule has a row in its test tables.
- `crates/picu-cli`: developer CLI. The token is read through `/usr/bin/security` until builds are signed (phase 4).
- `src-tauri`: the shell. One `call` command, events `status`, `changed` and `undo`, and a thread for the engine.
  `quick`: the Quick Add panel (a non-activating `NSPanel`, preloaded and hidden) and its global shortcut, kept in
  `config.json`. `reminders`: notifications scheduled with macOS itself, no timer. `refresh` in `main` updates both
  the menu bar count and the reminders after every change.
- `src`: Svelte 5 + TypeScript UI. No business rules here; dates arrive already in local time.

Invariants to keep:

- Visible fields = `base` (last known Notion values) + queued outbox patches, in order. Never write `fields` directly.
- `outbox.sent_at` is set before a request leaves. While it is set, the outcome is unknown and must be
  verified (`Client ID` search or page read) before anything is repeated.
- `Timing::settle` must stay well above the request timeout.
- One engine per database (file lock), one request at a time.
- A task is hidden only after a direct read of its page confirms it is gone.
- In the UI, `view` changes together with its rows, never before them, and dialogs close synchronously:
  a key pressed right after Enter must not be lost.
- Edit > Undo in the menu bar is ours. The built-in item swallows Cmd+Z.
- Nothing may take the store lock while the main thread waits on the holder: `refresh` releases it before the tray call.
- `src/lib/Composer.svelte` is the only task input. Quick Add (`#quick`) and the main window share it.
- Offsets between the parser and the UI are UTF-16.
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
  Quit Picu before `dev/kill_test.sh`, or it pulls the test tasks while they exist.
- No idempotency header is documented, so `Client ID` stays the duplicate protection.

## Keychain and signing (tested 2026-12-22 in a throwaway keychain)

A self-signed code signing certificate is enough: a second build with the same identity reads the item
without a prompt, and a build without that identity is refused. No Apple Developer certificate needed.

## Commands

- Tests and lint: `cargo test`, `cargo clippy --all-targets`, `cargo fmt`
- UI checks: `corepack pnpm check`, `corepack pnpm test` (pnpm is not installed globally)
- Build the app: `corepack pnpm tauri build`, result in `target/release/bundle/macos/Picu.app`
- UI in a browser on a database copy: `PICU_DB=dev/ui.db cargo run --example serve` and `corepack pnpm dev`
- Try the core: `cargo run -p picu-cli` prints the usage
- Force quit test on the test database: `dev/kill_test.sh 100`
- Local latency: `cargo run --release --example perf`

- Store the token (hidden prompt): `security add-generic-password -U -s picu-notion -a notion -w`
- Delete the token: `security delete-generic-password -s picu-notion -a notion`
- Check the connection: `python3 dev/notion_probe.py check`
- Re-run the API proof: `python3 dev/notion_probe.py prove`

Test database IDs are in `dev/test-ids.json` (not committed).
The app reads the same IDs from `~/Library/Application Support/id.picu.desktop/config.json`, next to `picu.db`.
