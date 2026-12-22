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

Phase 0 done: API verified against the test databases. Phase 1 starts after the user approves the plan.

## Architecture (planned)

- `picu-core`: Rust crate with sync, parser, recurrence and queries. No Tauri dependency.
- Tauri 2 shell and a Svelte 5 + TypeScript UI that only calls commands and listens to events.
- SQLite in WAL mode. Each change writes the task and its outbox entry in one transaction.

## Notion facts verified on 2026-12-22 (`Notion-Version: 2026-12-01`)

- `last_edited_time` is rounded to the minute. Detect conflicts by comparing property values
  with the last synced values, never by timestamp.
- Send `filter_properties` on every query, or only the title comes back.
- A 503 on create may carry `additional_data.committed_resource_id`. Use it before searching by `Client ID`.
- Archived pages (`is_archived`) are hidden from default queries. `archive_status: "all"` includes them.
- Queries stop at 10,000 rows with `request_status.type = "incomplete"`. Never infer deletions from that.
- A trashed page is still readable by ID, with `in_trash: true`.
- No idempotency header is documented, so `Client ID` stays the duplicate protection.

## Commands

- Store the token (hidden prompt): `security add-generic-password -U -s picu-notion -a notion -w`
- Delete the token: `security delete-generic-password -s picu-notion -a notion`
- Check the connection: `python3 dev/notion_probe.py check`
- Re-run the API proof: `python3 dev/notion_probe.py prove`

Test database IDs are in `dev/test-ids.json` (not committed).
