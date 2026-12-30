#!/usr/bin/env python3
"""Phase 5: moving to the production databases. Only `add-properties` writes to Notion.

  python3 dev/production.py compare [ids.json]    pull with Picu's read-only mode into a temporary
                                                  database, read the same rows independently, compare
  python3 dev/production.py compare-lectures [ids.json]
                                                  the same for the lectures ("logs" and "offerings" in ids.json)
  python3 dev/production.py backup [ids.json]     save the schema and every row of all databases as JSON
  python3 dev/production.py add-properties [ids.json]
                                                  add the empty properties Picu needs and Notion lacks (NEW)
                                                  to the tasks, after checking today's backup against Notion

Prints counts and field names only, never the content of a task or a lecture.
"""

import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from collections import Counter
from datetime import date, datetime, timezone
from pathlib import Path

import notion_probe as notion

ROOT = Path(__file__).resolve().parent.parent
BACKUPS = Path.home() / "Library/Application Support/id.picu.desktop/backup"
NEW = {"Client ID": "rich_text", "Recurrence": "rich_text", "Parent task": "relation"}
FIELDS = {"title": ("Nama Task", "title"), "status": ("Status", "status"), "done": ("Done", "checkbox"),
          "due": ("Due Date", "date"), "priority": ("Prioritas", "select"), "projects": ("Project", "relation"),
          "tags": ("Tags", "multi_select"), "note": ("Catatan", "rich_text")}
LOG = {"title": ("Log", "title"), "offering": ("Offering", "relation"), "date": ("Tanggal", "date"),
       "number": ("Pertemuan ke-", "number"), "material": ("Link Materi", "url"), "status": ("Status", "select"),
       "topic": ("Topik", "rich_text"), "note": ("Catatan Singkat", "rich_text"), "mode": ("Mode", "select"),
       "assignment": ("Ada Tugas", "checkbox")}
OFFERING = {"name": ("Offering", "title"), "class": ("Kelas", "select"), "status": ("Status", "select"),
            "schedule": ("Jadwal", "rich_text"), "room": ("Ruang", "rich_text"),
            "students": ("Jumlah Mahasiswa", "number"), "classroom": ("Classroom", "url"),
            "drive": ("Drive Semester", "url"), "period": ("Periode", "date")}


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


def snapshot(ds):
    """The data source and all its rows, with long relations completed."""
    source = notion.api("GET", f"data_sources/{ds}")
    _, found = rows(ds)
    for row in found:
        for prop in row["properties"].values():
            if prop["type"] == "relation" and prop.get("has_more"):
                prop["relation"], prop["has_more"] = relation(row["id"], prop["id"]), False
    return {"data_source": source, "rows": found}


def relation(page, prop):
    items, cursor = [], None
    while True:
        res = notion.api("GET", f"pages/{page}/properties/{prop}", None, {"start_cursor": cursor} if cursor else None)
        items += [i["relation"] for i in res["results"]]
        cursor = res.get("next_cursor")
        if not cursor:
            return items


def content(shot, new):
    """What must stay the same: every property except the new ones, by row."""
    keep = lambda props: {k: v for k, v in props.items() if k not in new}
    return (keep(shot["data_source"]["properties"]),
            {r["id"]: (r["last_edited_time"], keep(r["properties"])) for r in shot["rows"]})


def backup(ids_file):
    ids = json.loads(Path(ids_file).read_text())
    BACKUPS.mkdir(mode=0o700, exist_ok=True)
    for name in [n for n in ("tasks", "projects", "logs", "offerings") if n in ids]:
        shot = snapshot(ids[name])
        file = BACKUPS / f"{name}-{ids[name][:8]}-{datetime.now():%Y-%m-%d-%H%M%S}.json"
        with open(file, "x", opener=lambda path, flags: os.open(path, flags, 0o600)) as out:
            json.dump(shot, out, ensure_ascii=False, indent=1)
        if json.loads(file.read_text()) != shot:
            sys.exit(f"STOP  {file} does not read back the same")
        print(f"ok    {len(shot['rows'])} rows of {name} in {file.name} ({file.stat().st_size // 1024} KB)")


def add_properties(ids_file):
    tasks = json.loads(Path(ids_file).read_text())["tasks"]
    saved = sorted(BACKUPS.glob(f"tasks-{tasks[:8]}-{date.today()}-*.json"))
    if not saved:
        sys.exit("STOP  no backup from today, run `backup` first")
    before = snapshot(tasks)
    new = {name: kind for name, kind in NEW.items() if name not in before["data_source"]["properties"]}
    if not new:
        sys.exit("STOP  every property already exists")
    if content(before, new) != content(json.loads(saved[-1].read_text()), new):
        sys.exit("STOP  Notion changed since the backup, run `backup` again")
    config = {"rich_text": {}, "relation": {"data_source_id": tasks, "single_property": {}}}
    notion.api("PATCH", f"data_sources/{tasks}", {"properties": {n: {k: config[k]} for n, k in new.items()}})
    time.sleep(3)
    after = snapshot(tasks)
    types = {name: after["data_source"]["properties"].get(name, {}).get("type") for name in new}
    print(f"new properties  {types}")
    filled = sum(bool(r["properties"][name][kind]) for r in after["rows"] for name, kind in new.items())
    same = content(after, new) == content(before, new)
    print(f"rows {len(before['rows'])} before, {len(after['rows'])} after; everything else unchanged: {same}; "
          f"new cells with a value: {filled}")
    sys.exit(not (same and types == new and filled == 0))


def instant(value):
    if value is None or len(value) == 10:
        return value
    return datetime.fromisoformat(value.replace("Z", "+00:00")).astimezone(timezone.utc)


def expected(row, field, fields=FIELDS):
    name, kind = fields[field]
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
        "missing properties": [p for p in NEW if p not in schema],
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


def compare_lectures(ids_file):
    ids = json.loads(Path(ids_file).read_text())
    if not {"logs", "offerings"} <= ids.keys():
        sys.exit(f'STOP  "logs" and "offerings" are missing in {Path(ids_file).name}')
    with tempfile.TemporaryDirectory() as folder:
        env = os.environ | {"PICU_DB": str(Path(folder) / "picu.db"), "PICU_IDS": str(Path(ids_file).resolve())}
        subprocess.run(["cargo", "run", "-q", "--release", "-p", "picu-cli", "--", "lectures"], cwd=ROOT, env=env,
                       check=True, stdout=subprocess.DEVNULL)
        con = sqlite3.connect(Path(folder) / "lectures.db")
        logs = {i: json.loads(b) for i, b in con.execute("SELECT id, base FROM logs WHERE hidden IS NULL")}
        offerings = {i: json.loads(j) for i, j in con.execute("SELECT id, json FROM offerings")}
        waiting = con.execute("SELECT count(*) FROM logs WHERE patch <> '{}' OR sent IS NOT NULL").fetchone()[0]
        con.close()

    def here(value):
        if isinstance(value, dict):
            return instant(value["start"]), instant(value["end"])
        return value

    def there(row, field, fields):
        value = expected(row, field, fields)
        return (value[0] if value else None) if field == "offering" else value

    wrong, found = Counter(), {}
    for name, local, fields in (("logs", logs, LOG), ("offerings", offerings, OFFERING)):
        _, found[name] = rows(ids[name])
        remote = {r["id"]: r for r in found[name]}
        print(f"{name:<10}Notion {len(remote)}, Picu {len(local)}")
        for i in remote.keys() & local.keys():
            wrong.update(f"{name}.{f}" for f in fields if there(remote[i], f, fields) != here(local[i].get(f)))
        wrong[f"{name} only in Notion"] = len(remote.keys() - local.keys())
        wrong[f"{name} only in Picu"] = len(local.keys() - remote.keys())
        for value, count in Counter(expected(r, "status", fields) for r in found[name]).most_common():
            print(f"  {value or '(empty)'}: Notion {count}, Picu {sum(l['status'] == value for l in local.values())}")
    wrong["changes waiting to be sent"] = waiting
    wrong = {k: v for k, v in wrong.items() if v}
    print(f"differences  {wrong or 'none'}")

    prop = lambda r, name, kind: r["properties"][name][kind]
    dates = [prop(r, "Tanggal", "date") for r in found["logs"]]
    timed = [d for d in dates if d and len(d["start"]) > 10]
    day = lambda s: datetime.fromisoformat(s).astimezone().date()
    plain = lambda t: t["type"] == "text" and not t["href"] and not any(
        v is True for v in t["annotations"].values()) and t["annotations"]["color"] == "default"
    print("worth knowing")
    for label, count in {
        "lectures without a date": sum(not d for d in dates),
        "lectures without a time of day": sum(bool(d) for d in dates) - len(timed),
        "lectures with a start but no end time": sum(not d["end"] for d in timed),
        "lectures over several days": sum(bool(d and d["end"]) and day(d["start"]) != day(d["end"]) for d in dates),
        "Done does not follow Status": sum(
            prop(r, "Done", "checkbox") != (expected(r, "status", LOG) == "Terlaksana") for r in found["logs"]),
        "topics or notes with formatting or links": sum(
            not all(map(plain, prop(r, "Topik", "rich_text") + prop(r, "Catatan Singkat", "rich_text")))
            for r in found["logs"]),
        "topics or notes long enough to be cut off": sum(
            max(len(prop(r, "Topik", "rich_text")), len(prop(r, "Catatan Singkat", "rich_text"))) >= 25
            for r in found["logs"]),
        "lectures without exactly one course": sum(len(prop(r, "Offering", "relation")) != 1 for r in found["logs"]),
        "active courses": sum(expected(r, "status", OFFERING) == "Aktif" for r in found["offerings"]),
    }.items():
        print(f"  {label}: {count}")
    sys.exit(bool(wrong))


if __name__ == "__main__":
    command, *args = sys.argv[1:] or ["help"]
    commands = {"compare": compare, "compare-lectures": compare_lectures, "backup": backup, "add-properties": add_properties}
    if command not in commands or len(args) > 1:
        sys.exit(__doc__)
    try:
        commands[command](args[0] if args else ROOT / "dev/production-ids.json")
    except notion.ApiError as err:
        sys.exit(f"FAIL  {err}")
