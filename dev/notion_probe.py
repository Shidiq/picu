#!/usr/bin/env python3
"""Phase 0 probe: create the test databases and prove the Notion API behaves as the design assumes.

  python3 dev/notion_probe.py check               validate the token and that production is invisible
  python3 dev/notion_probe.py setup <page URL>    create and seed the two test databases
  python3 dev/notion_probe.py prove               create, update, query, trash, restore

The token is read from the macOS Keychain and never printed, logged or passed as an argument.
"""

import json
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from datetime import date, datetime, timedelta, timezone
from pathlib import Path

API = "https://api.notion.com/v1"
VERSION = "2026-12-01"
KEYCHAIN = ["-s", "picu-notion", "-a", "notion"]
IDS_FILE = Path(__file__).with_name("test-ids.json")
PRODUCTION_FILE = Path(__file__).with_name("production-ids.json")
TASK_PROPS = ["Nama Task", "Status", "Done", "Due Date", "Prioritas", "Project",
              "Tags", "Catatan", "Client ID", "Recurrence"]


class ApiError(Exception):
    def __init__(self, status, body):
        super().__init__(f"HTTP {status} {body.get('code')}: {body.get('message')}")
        self.status = status


def read_token():
    out = subprocess.run(["/usr/bin/security", "find-generic-password", *KEYCHAIN, "-w"],
                         capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit("No token in Keychain (service picu-notion, account notion).")
    return out.stdout.strip()


TOKEN = None


def api(method, path, body=None, query=None):
    """One request. Retries only 429/529, which Notion guarantees were not applied."""
    global TOKEN
    TOKEN = TOKEN or read_token()
    url = f"{API}/{path}" + ("?" + urllib.parse.urlencode(query) if query else "")
    data = None if body is None else json.dumps(body).encode()
    for attempt in range(5):
        req = urllib.request.Request(url, data=data, method=method, headers={
            "Authorization": f"Bearer {TOKEN}", "Notion-Version": VERSION,
            "Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=65) as res:
                return json.load(res)
        except urllib.error.HTTPError as err:
            try:
                payload = json.load(err)
            except ValueError:
                payload = {"code": "non_json_error", "message": err.reason}
            if err.code in (429, 529) and attempt < 4:
                time.sleep(int(err.headers.get("Retry-After") or 2 ** attempt))
                continue
            raise ApiError(err.code, payload) from None


def query(ds, filter=None, page_size=100):
    """All matching rows. Raises rather than returning a silently truncated result."""
    rows, cursor = [], None
    while True:
        body = {"page_size": page_size, "result_type": "page"}
        if filter:
            body["filter"] = filter
        if cursor:
            body["start_cursor"] = cursor
        res = api("POST", f"data_sources/{ds}/query", body,
                  [("filter_properties", p) for p in TASK_PROPS])
        if (res.get("request_status") or {}).get("type") == "incomplete":
            raise RuntimeError("query result is incomplete")
        rows += res["results"]
        cursor = res.get("next_cursor")
        if not cursor:
            return rows


def text(value):
    return [{"text": {"content": value[i:i + 2000]}} for i in range(0, len(value), 2000)]


def select(*names):
    return {"options": [{"name": n} for n in names]}


def status(**groups):
    names = {"todo": "To-do", "doing": "In progress", "complete": "Complete"}
    return {"options": [{"name": n, "group": names[g]} for g, opts in groups.items() for n in opts]}


def check():
    api("GET", "users/me")
    print("ok    token accepted")
    if not PRODUCTION_FILE.exists():
        sys.exit(f"STOP  {PRODUCTION_FILE.name} is missing, so nothing proves that production is invisible.")
    production = json.loads(PRODUCTION_FILE.read_text())
    for name, ds in (("Task Tracker", production["tasks"]), ("Project Tracker", production["projects"])):
        try:
            api("GET", f"data_sources/{ds}")
        except ApiError as err:
            if err.status != 404:
                raise
            print(f"ok    production {name} is not visible")
        else:
            sys.exit(f"STOP  this connection can see production {name}. Remove that access first.")


def create_db(page_id, title, properties):
    db = api("POST", "databases", {
        "parent": {"type": "page_id", "page_id": page_id},
        "title": text(title), "initial_data_source": {"properties": properties}})
    return db["data_sources"][0]["id"]


def setup(page_url):
    if IDS_FILE.exists():
        sys.exit(f"{IDS_FILE} already exists, refusing to create a second set of databases.")
    found = re.findall(r"[0-9a-f]{32}", page_url.split("?")[0].replace("-", ""))
    if not found:
        sys.exit("No page ID found in that URL.")
    check()

    projects = create_db(found[-1], "Project Tracker (UJI)", {
        "Nama Proyek": {"title": {}},
        "Kategori": {"select": select("20 RESEARCH", "30 SUPERVISION", "40 SERVICE", "SPACE")},
        "Status": {"status": status(todo=["Not started"],
                                    doing=["In progress", "Waiting for", "Active"],
                                    complete=["Done", "Decluter"])},
        "Tenggat": {"date": {}},
    })
    tasks = create_db(found[-1], "Task Tracker (UJI)", {
        "Nama Task": {"title": {}},
        "Status": {"status": status(todo=["Not started", "Backlog"],
                                    doing=["In progress", "Waiting for"],
                                    complete=["Done", "Delegate", "Decluter"])},
        "Done": {"checkbox": {}},
        "Due Date": {"date": {}},
        "Prioritas": {"select": select("Tinggi", "Sedang", "Rendah")},
        "Project": {"relation": {"data_source_id": projects, "single_property": {}}},
        "Tags": {"multi_select": select("meeting", "reporting", "akreditasi", "bkd/penunjang",
                                        "penguji", "monitoring", "ketua", "kolokium", "revision")},
        "Catatan": {"rich_text": {}},
        "Assignee": {"people": {}},
        "Client ID": {"rich_text": {}},
        "Recurrence": {"rich_text": {}},
    })
    # It points at its own database, which has to exist first.
    api("PATCH", f"data_sources/{tasks}", {"properties": {
        "Parent task": {"relation": {"data_source_id": tasks, "single_property": {}}}}})
    IDS_FILE.write_text(json.dumps({"projects": projects, "tasks": tasks}, indent=2) + "\n")
    print("ok    databases created")

    project_ids = {}
    for name, category, state in [
        ("Akademik", "SPACE", "Active"), ("Laboratorium", "SPACE", "Active"),
        ("Pribadi", "SPACE", "Active"), ("Sensor Suhu Fiktif", "20 RESEARCH", "In progress"),
        ("Bimbingan Contoh", "30 SUPERVISION", "Waiting for"),
        ("Pelatihan Warga Contoh", "40 SERVICE", "Not started"),
        ("Proyek Lama Contoh", "20 RESEARCH", "Done"),
    ]:
        project_ids[name] = api("POST", "pages", {
            "parent": {"type": "data_source_id", "data_source_id": projects},
            "properties": {"Nama Proyek": {"title": text(name)},
                           "Kategori": {"select": {"name": category}},
                           "Status": {"status": {"name": state}}}})["id"]

    def day(offset):
        return (date.today() + timedelta(days=offset)).isoformat()

    # title, status, due, priority, project, tags, note
    seed = [
        ("Beli kertas printer", "Not started", None, None, None, [], ""),
        ("Ide judul seminar", "Not started", None, "Rendah", None, [], ""),
        ("Tugas terlambat seminggu", "Backlog", day(-7), "Tinggi", "Akademik", ["reporting"], ""),
        ("Tugas terlambat kemarin", "Backlog", day(-1), None, "Pribadi", [], ""),
        ("Rapat contoh hari ini", "Backlog", day(0) + "T14:00:00+07:00", "Sedang", "Akademik", ["meeting"], ""),
        ("Rapikan rak sampel", "In progress", day(0), None, "Laboratorium", [], ""),
        ("Kalibrasi sensor", "Backlog", day(1), "Tinggi", "Sensor Suhu Fiktif", ["monitoring"], ""),
        ("Baca draf bab 2", "Backlog", day(3), "Sedang", "Bimbingan Contoh", ["revision"], ""),
        ("Siapkan modul", "Backlog", day(6), None, "Pelatihan Warga Contoh", [], ""),
        ("Lewat tahun baru", "Backlog", day(30), None, "Akademik", ["akreditasi", "ketua"], ""),
        ("Menunggu balasan vendor", "Waiting for", None, None, "Laboratorium", [], ""),
        ("Menunggu tanda tangan", "Waiting for", day(2), "Rendah", "Akademik", ["bkd/penunjang"], ""),
        ("Sudah selesai", "Done", day(-2), None, "Pribadi", [], ""),
        ("Didelegasikan", "Delegate", None, None, "Akademik", [], ""),
        ("Dibuang", "Decluter", None, None, None, [], ""),
        ("Catatan panjang", "Not started", None, None, "Akademik", [], "Teks fiktif. " * 200),
    ]
    for title, state, due, priority, project, tags, note in seed:
        api("POST", "pages", {
            "parent": {"type": "data_source_id", "data_source_id": tasks},
            "properties": {
                "Nama Task": {"title": text(title)},
                "Status": {"status": {"name": state}},
                "Done": {"checkbox": state == "Done"},
                "Due Date": {"date": {"start": due} if due else None},
                "Prioritas": {"select": {"name": priority} if priority else None},
                "Project": {"relation": [{"id": project_ids[project]}] if project else []},
                "Tags": {"multi_select": [{"name": t} for t in tags]},
                "Catatan": {"rich_text": text(note)},
                "Client ID": {"rich_text": text(str(uuid.uuid4()))}}})
    print(f"ok    seeded {len(project_ids)} projects and {len(seed)} tasks")


def prove():
    check()
    tasks = json.loads(IDS_FILE.read_text())["tasks"]

    def expect(label, condition):
        if not condition:
            sys.exit(f"FAIL  {label}")
        print(f"ok    {label}")

    def poll(filter, want, limit=45):
        """Seconds until the page set matching `filter` equals `want`."""
        start = time.monotonic()
        while time.monotonic() - start < limit:
            if {r["id"] for r in query(tasks, filter)} == want:
                return time.monotonic() - start
            time.sleep(0.5)
        sys.exit(f"FAIL  query did not converge within {limit}s")

    schema = api("GET", f"data_sources/{tasks}")["properties"]
    options = {o["id"]: o["name"] for o in schema["Status"]["status"]["options"]}
    groups = {g["name"]: {options[i] for i in g["option_ids"]}
              for g in schema["Status"]["status"]["groups"]}
    expect("status groups match production layout", groups == {
        "To-do": {"Not started", "Backlog"}, "In progress": {"In progress", "Waiting for"},
        "Complete": {"Done", "Delegate", "Decluter"}})

    client_id = str(uuid.uuid4())
    by_client_id = {"property": "Client ID", "rich_text": {"equals": client_id}}
    before = datetime.now(timezone.utc)
    page = api("POST", "pages", {
        "parent": {"type": "data_source_id", "data_source_id": tasks},
        "properties": {"Nama Task": {"title": text("Probe")},
                       "Status": {"status": {"name": "Not started"}},
                       "Prioritas": {"select": {"name": "Tinggi"}},
                       "Client ID": {"rich_text": text(client_id)}}})
    pid = page["id"]
    lag = poll(by_client_id, {pid})
    expect(f"created page found by Client ID after {lag:.1f}s", True)
    print(f"info  last_edited_time precision sample: {page['last_edited_time']}")

    api("PATCH", f"pages/{pid}", {"properties": {
        "Due Date": {"date": {"start": "2027-01-01T14:00:00+07:00"}},
        "Status": {"status": {"name": "Backlog"}}}})
    props = api("GET", f"pages/{pid}")["properties"]
    expect("partial update keeps untouched properties",
           props["Prioritas"]["select"]["name"] == "Tinggi"
           and props["Nama Task"]["title"][0]["plain_text"] == "Probe")
    expect("due time is the same instant",
           datetime.fromisoformat(props["Due Date"]["date"]["start"])
           == datetime.fromisoformat("2027-01-01T14:00:00+07:00"))
    print(f"info  due date returned as: {props['Due Date']['date']}")

    api("PATCH", f"pages/{pid}", {"properties": {
        "Status": {"status": {"name": "Done"}}, "Done": {"checkbox": True}}})
    lag = poll({"and": [by_client_id, {"property": "Status", "status": {"group_equals": "Complete"}}]}, {pid})
    expect(f"group_equals finds the completed page after {lag:.1f}s", True)

    since = (before - timedelta(minutes=2)).isoformat()
    recent = query(tasks, {"timestamp": "last_edited_time", "last_edited_time": {"on_or_after": since}})
    expect("incremental filter returns the edited page", pid in {r["id"] for r in recent})

    everything = query(tasks)
    expect(f"pagination in pages of 5 returns the same {len(everything)} rows",
           {r["id"] for r in query(tasks, page_size=5)} == {r["id"] for r in everything})

    api("PATCH", f"pages/{pid}", {"in_trash": True})
    lag = poll(by_client_id, set())
    expect(f"trashed page left query results after {lag:.1f}s", True)
    expect("trashed page is still readable and says in_trash", api("GET", f"pages/{pid}")["in_trash"] is True)
    api("PATCH", f"pages/{pid}", {"in_trash": False})
    lag = poll(by_client_id, {pid})
    expect(f"restored page is back after {lag:.1f}s", True)
    api("PATCH", f"pages/{pid}", {"in_trash": True})
    print("done  probe page left in trash")


if __name__ == "__main__":
    command, *args = sys.argv[1:] or ["help"]
    try:
        if command == "check" and not args:
            check()
        elif command == "setup" and len(args) == 1:
            setup(args[0])
        elif command == "prove" and not args:
            prove()
        else:
            sys.exit(__doc__)
    except ApiError as err:
        sys.exit(f"FAIL  {err}")
