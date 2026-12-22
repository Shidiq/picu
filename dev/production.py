#!/usr/bin/env python3
"""Phase 5: checks on the production databases. Nothing here writes to Notion.

  python3 dev/production.py compare [ids.json]    pull with Picu's read-only mode into a temporary
                                                  database, read the same rows independently, compare

Prints counts and field names only, never the content of a task.
"""

import json
import os
import sqlite3
import subprocess
import sys
import tempfile
from collections import Counter
from datetime import date, datetime, timezone
from pathlib import Path

import notion_probe as notion

ROOT = Path(__file__).resolve().parent.parent
FIELDS = {"title": ("Nama Task", "title"), "status": ("Status", "status"), "done": ("Done", "checkbox"),
          "due": ("Due Date", "date"), "priority": ("Prioritas", "select"), "projects": ("Project", "relation"),
          "tags": ("Tags", "multi_select"), "note": ("Catatan", "rich_text")}


def rows(ds):
    """(schema, every row) with all properties. Raises on a truncated result."""
    schema = notion.api("GET", f"data_sources/{ds}")["properties"]
    found, cursor = [], None
    while True:
        body = {"page_size": 100, "result_type": "page"} | ({"start_cursor": cursor} if cursor else {})
        res = notion.api("POST", f"data_sources/{ds}/query", body, [("filter_properties", p) for p in schema])
        if (res.get("request_status") or {}).get("type") == "incomplete":
            sys.exit("STOP  Notion returned an incomplete result")
        found += res["results"]
        cursor = res.get("next_cursor")
        if not cursor:
            return schema, found


def instant(value):
    if value is None or len(value) == 10:
        return value
    return datetime.fromisoformat(value.replace("Z", "+00:00")).astimezone(timezone.utc)


def expected(row, field):
    name, kind = FIELDS[field]
    value = row["properties"][name][kind]
    if kind in ("title", "rich_text"):
        return "".join(t["plain_text"] for t in value)
    if kind in ("status", "select"):
        return value and value["name"]
    if kind == "date":
        return value and (instant(value["start"]), instant(value["end"]))
    if kind == "relation":
        return sorted(r["id"] for r in value)
    if kind == "multi_select":
        return sorted(o["name"] for o in value)
    return value


def actual(fields, field):
    value = fields[field]
    if field == "due":
        return value and (instant(value["start"]), instant(value["end"]))
    return sorted(value) if isinstance(value, list) else value


def pull(ids_file):
    with tempfile.TemporaryDirectory() as folder:
        db = Path(folder) / "picu.db"
        env = os.environ | {"PICU_DB": str(db), "PICU_IDS": str(ids_file)}
        cli = [str(ROOT / "target/release/picu-cli")]
        subprocess.run(["cargo", "build", "-q", "--release", "-p", "picu-cli"], cwd=ROOT, check=True)
        for command in ("sync", "reconcile"):
            subprocess.run([*cli, command], cwd=ROOT, env=env, check=True, stdout=subprocess.DEVNULL)
        views = {v: len(subprocess.run([*cli, "list", v], cwd=ROOT, env=env, check=True, capture_output=True,
                                       text=True).stdout.splitlines()) for v in ("inbox", "today", "waiting")}
        con = sqlite3.connect(db)
        tasks = {p: json.loads(f) for p, f in con.execute("SELECT page_id, fields FROM tasks WHERE hidden IS NULL")}
        projects = {i: json.loads(j) for i, j in con.execute("SELECT id, json FROM projects")}
        con.close()
        return tasks, projects, views


def compare(ids_file):
    ids = json.loads(Path(ids_file).read_text())
    local, local_projects, views = pull(Path(ids_file).resolve())
    schema, tasks = rows(ids["tasks"])
    _, projects = rows(ids["projects"])
    remote = {r["id"]: r for r in tasks}

    status = schema["Status"]["status"]
    names = {o["id"]: o["name"] for o in status["options"]}
    complete = {names[i] for g in status["groups"] if g["name"] == "Complete" for i in g["option_ids"]}
    print(f"tasks     Notion {len(remote)}, Picu {len(local)}")
    print(f"projects  Notion {len(projects)}, Picu {len(local_projects)}")
    by_status = Counter(expected(r, "status") for r in tasks)
    for name, count in by_status.most_common():
        print(f"  {name or '(empty)'}: Notion {count}, Picu {sum(f['status'] == name for f in local.values())}")

    active = [r for r in tasks if expected(r, "status") not in complete]
    due = lambda r: (r["properties"]["Due Date"]["date"] or {}).get("start")
    day = lambda s: date.fromisoformat(s) if len(s) == 10 else datetime.fromisoformat(s).astimezone().date()
    open_rows = [r for r in active if not expected(r, "done")]
    want = {"inbox": sum(not expected(r, "projects") for r in open_rows),
            "today": sum(bool(due(r)) and day(due(r)) <= date.today() for r in open_rows),
            "waiting": sum(expected(r, "status") == "Waiting for" for r in open_rows)}
    for view, count in views.items():
        print(f"  view {view}: Notion {want[view]}, Picu {count}")

    wrong = Counter()
    for page_id in remote.keys() & local.keys():
        wrong.update(f for f in FIELDS if expected(remote[page_id], f) != actual(local[page_id], f))
    name = lambda r: "".join(t["plain_text"] for t in r["properties"]["Nama Proyek"]["title"])
    wrong["project name"] = sum(local_projects.get(r["id"], {}).get("name") != name(r) for r in projects)
    wrong["only in Notion"] = len(remote.keys() - local.keys())
    wrong["only in Picu"] = len(local.keys() - remote.keys())
    wrong = {k: v for k, v in wrong.items() if v}
    print(f"differences  {wrong or 'none'}")

    note = lambda r: r["properties"]["Catatan"]["rich_text"]
    plain = lambda t: t["type"] == "text" and not t["href"] and not any(
        v is True for v in t["annotations"].values()) and t["annotations"]["color"] == "default"
    known = {r["id"] for r in projects}
    print("worth knowing")
    for label, count in {
        "missing properties": [p for p in ("Client ID", "Recurrence") if p not in schema],
        "notes with formatting or links": sum(not all(map(plain, note(r))) for r in tasks),
        "titles that are empty": sum(not expected(r, "title").strip() for r in tasks),
        "Done ticked but status active": sum(expected(r, "done") for r in active),
        "status Done but not ticked": sum(expected(r, "status") == "Done" and not expected(r, "done") for r in tasks),
        "more than one project": sum(len(expected(r, "projects")) > 1 for r in tasks),
        "relations cut off by the API": sum(bool(r["properties"]["Project"].get("has_more")) for r in tasks),
        "tasks linked to an unknown project": sum(not known.issuperset(expected(r, "projects")) for r in tasks),
        "due dates with an end": sum(bool((r["properties"]["Due Date"]["date"] or {}).get("end")) for r in tasks),
    }.items():
        print(f"  {label}: {count}")
    sys.exit(bool(wrong))


if __name__ == "__main__":
    command, *args = sys.argv[1:] or ["help"]
    if command != "compare" or len(args) > 1:
        sys.exit(__doc__)
    try:
        compare(args[0] if args else ROOT / "dev/production-ids.json")
    except notion.ApiError as err:
        sys.exit(f"FAIL  {err}")
