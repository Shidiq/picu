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

Phases 0 and 1 done: API verified, `picu-core` and a developer CLI work against the test databases.
Next: phase 2 (main window). Parser is phase 3, recurrence phase 4.

## Architecture

- `crates/picu-core`: `model` (task fields and status rules), `store` (SQLite, outbox, views),
  `notion` (HTTP, error classification, property mapping), `sync` (engine and run loop). No Tauri dependency.
- `crates/picu-cli`: developer CLI. Reads the token through `/usr/bin/security`, so rebuilds never prompt.
- Planned: Tauri 2 shell and a Svelte 5 + TypeScript UI that only calls commands and listens to events.

Invariants to keep:

- Visible fields = `base` (last known Notion values) + queued outbox patches, in order. Never write `fields` directly.
- `outbox.sent_at` is set before a request leaves. While it is set, the outcome is unknown and must be
  verified (`Client ID` search or page read) before anything is repeated.
- `Timing::settle` must stay well above the request timeout.
- One engine per database (file lock), one request at a time.
- A task is hidden only after a direct read of its page confirms it is gone.
- Options missing from the Notion schema are never sent: Notion would add them to the schema.

## Notion facts verified on 2026-12-22 (`Notion-Version: 2026-12-01`)

- `last_edited_time` is rounded to the minute. Detect conflicts by comparing property values
  with the last synced values, never by timestamp.
- Send `filter_properties` on every query, or only the title comes back.
- A 503 on create may carry `additional_data.committed_resource_id`. Use it before searching by `Client ID`.
- Archived pages (`is_archived`) are hidden from default queries. `archive_status: "all"` includes them.
- Queries stop at 10,000 rows with `request_status.type = "incomplete"`. Never infer deletions from that.
- A trashed page is still readable by ID, with `in_trash: true`.
- No idempotency header is documented, so `Client ID` stays the duplicate protection.

## Keychain and signing (tested 2026-12-22 in a throwaway keychain)

A self-signed code signing certificate is enough: a second build with the same identity reads the item
without a prompt, and a build without that identity is refused. No Apple Developer certificate needed.

## Commands

- Tests and lint: `cargo test`, `cargo clippy --all-targets`, `cargo fmt`
- Try the core: `cargo run -p picu-cli` prints the usage
- Force quit test on the test database: `dev/kill_test.sh 100`
- Local latency: `cargo run --release --example perf`

- Store the token (hidden prompt): `security add-generic-password -U -s picu-notion -a notion -w`
- Delete the token: `security delete-generic-password -s picu-notion -a notion`
- Check the connection: `python3 dev/notion_probe.py check`
- Re-run the API proof: `python3 dev/notion_probe.py prove`

Test database IDs are in `dev/test-ids.json` (not committed).
