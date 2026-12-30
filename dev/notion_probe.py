#!/usr/bin/env python3
"""Phase 0 probe: create the test databases and prove the Notion API behaves as the design assumes.

  python3 dev/notion_probe.py check               validate the token and that production is invisible
  python3 dev/notion_probe.py setup <page URL>    create and seed the two test databases
  python3 dev/notion_probe.py prove               create, update, query, trash, restore
  python3 dev/notion_probe.py setup-lectures      add two lecture databases next to the test databases
  python3 dev/notion_probe.py prove-lectures      dates, partial writes, long notes and trash on those two
  python3 dev/notion_probe.py share-limit         two readers with one token, stops at the first 429

The last three name only databases from test-ids.json, so they also run while production is visible.

The token is read from the macOS Keychain and never printed, logged or passed as an argument.
"""

import json
import re
import subprocess
import sys
import threading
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


def test_ids(*needed):
    """The test databases, after making sure that none of them is a production one."""
    ids = json.loads(IDS_FILE.read_text())
    production = set(json.loads(PRODUCTION_FILE.read_text()).values()) if PRODUCTION_FILE.exists() else set()
    if production & set(ids.values()):
        sys.exit(f"STOP  {IDS_FILE.name} names a production database.")
    for name in needed:
        if name not in ids:
            sys.exit(f"STOP  {IDS_FILE.name} has no \"{name}\", run setup-lectures first.")
    return ids


def expect(label, condition):
    if not condition:
        sys.exit(f"FAIL  {label}")
    print(f"ok    {label}")


def new_row(ds, properties):
    return api("POST", "pages", {"parent": {"type": "data_source_id", "data_source_id": ds}, "properties": properties})


def setup_lectures():
    ids = test_ids("tasks")
    if "logs" in ids or "offerings" in ids:
        sys.exit(f"{IDS_FILE.name} already names lecture databases, refusing to create more.")
    database = api("GET", f"data_sources/{ids['tasks']}")["parent"]["database_id"]
    page = api("GET", f"databases/{database}")["parent"]["page_id"]

    # The production schema as read on 2026-12-30, without the rollups and the relation to a third database.
    offerings = create_db(page, "Course Offerings (UJI)", {
        "Offering": {"title": {}},
        "Kelas": {"select": select("GEO", "A", "B")},
        "Status": {"select": select("Rencana", "Aktif", "Selesai", "Arsip", "Batal")},
        "Jadwal": {"rich_text": {}}, "Ruang": {"rich_text": {}}, "Jumlah Mahasiswa": {"number": {}},
        "Classroom": {"url": {}}, "Drive Semester": {"url": {}}, "Periode": {"date": {}},
        "Catatan": {"rich_text": {}}, "Tim Pengampu": {"rich_text": {}},
        "Semester": {"select": select("Ganjil", "Genap", "Antara")},
        "Tahun Ajaran": {"select": select("2025/2026", "2026/2027")},
    })
    # Saved at once: a failure below must not lead to a second set.
    ids["offerings"] = offerings
    IDS_FILE.write_text(json.dumps(ids, indent=2) + "\n")
    logs = create_db(page, "Lecture Logs (UJI)", {
        "Log": {"title": {}},
        "Offering": {"relation": {"data_source_id": offerings, "dual_property": {}}},
        "Tanggal": {"date": {}}, "Pertemuan ke-": {"number": {}},
        "Link Materi": {"url": {}}, "Rekaman": {"url": {}},
        "Status": {"select": select("Terjadwal", "Terlaksana", "Diganti", "Ditunda", "Libur", "Arsip")},
        "Done": {"checkbox": {}}, "Topik": {"rich_text": {}}, "Catatan Singkat": {"rich_text": {}},
        "Mode": {"select": select("Luring", "Daring", "Hybrid", "Asinkron")}, "Ada Tugas": {"checkbox": {}},
    })
    ids["logs"] = logs
    IDS_FILE.write_text(json.dumps(ids, indent=2) + "\n")
    print("ok    databases created")

    courses = {}
    for name, group, state, schedule, room, size, link in [
        ("Gelombang Contoh", "A", "Aktif", "Senin 09.00-11.30", "Ruang Fiktif 1", 40, "https://example.com/kelas"),
        ("Medan Senin Fiktif", None, "Aktif", "Rabu pagi, lihat pengumuman", "", None, None),
        ("Statistika Lama Contoh", "B", "Selesai", "", "Ruang Fiktif 2", 25, None),
    ]:
        courses[name] = new_row(offerings, {
            "Offering": {"title": text(name)}, "Kelas": {"select": {"name": group} if group else None},
            "Status": {"select": {"name": state}}, "Jadwal": {"rich_text": text(schedule)},
            "Ruang": {"rich_text": text(room)}, "Jumlah Mahasiswa": {"number": size},
            "Classroom": {"url": link}, "Drive Semester": {"url": link}})["id"]

    def at(days, clock=None):
        day = date.today() + timedelta(days=days)
        return f"{day}T{clock}:00+07:00" if clock else str(day)

    wave, field, old = courses
    monday = -date.today().weekday()
    # course, number, start, end, status, topic, note
    seed = [
        (wave, 1, at(monday - 14, "09:00"), at(monday - 14, "11:30"), "Terlaksana", "Pengantar", "Lancar."),
        (wave, 2, at(monday - 7, "09:00"), at(monday - 7, "11:30"), "Terjadwal", "Superposisi", ""),
        (wave, 3, at(monday, "09:00"), at(monday, "11:30"), "Terlaksana", "Pemantulan", "Baris satu.\nBaris dua."),
        (wave, 4, at(0, "00:00"), at(0, "00:30"), None, "Tengah malam, status kosong", ""),
        (wave, 5, at(1, "09:00"), at(1, "11:30"), "Terjadwal", "Pembiasan", ""),
        (field, 1, at(monday), at(monday + 4), "Terjadwal", "Rentang lima hari", ""),
        (field, 2, at(2), None, "Terjadwal", "Tanpa jam", ""),
        (field, 3, at(3, "13:00"), None, "Ditunda", "Tanpa jam selesai", ""),
        (field, 4, at(monday + 7, "08:00"), at(monday + 9, "17:00"), "Terjadwal", "Berjam, lintas hari", ""),
        (field, 5, None, None, "Terjadwal", "Tanpa tanggal", ""),
        (old, 1, at(-200, "10:00"), at(-200, "12:00"), "Arsip", "Sudah diarsipkan", ""),
        (old, None, at(-190, "10:00"), at(-190, "12:00"), "Libur", "", ""),
    ]
    for course, number, start, end, state, topic, note in seed:
        new_row(logs, {
            "Log": {"title": text(f"{course} {number or ''}".strip())},
            "Offering": {"relation": [{"id": courses[course]}]},
            "Tanggal": {"date": {"start": start, "end": end} if start else None},
            "Pertemuan ke-": {"number": number}, "Status": {"select": {"name": state} if state else None},
            "Done": {"checkbox": state == "Terlaksana"}, "Topik": {"rich_text": text(topic)},
            "Catatan Singkat": {"rich_text": text(note)}, "Mode": {"select": {"name": "Luring"}}})
    print(f"ok    seeded {len(courses)} offerings and {len(seed)} logs")


def prove_lectures():
    ids = test_ids("logs", "offerings")
    logs = ids["logs"]
    names = ["Log", "Offering", "Tanggal", "Status", "Done", "Topik", "Catatan Singkat", "Mode", "Ada Tugas"]

    def rows():
        body = {"page_size": 100, "result_type": "page"}
        found = api("POST", f"data_sources/{logs}/query", body, [("filter_properties", n) for n in names])["results"]
        return {r["id"]: r["properties"] for r in found}

    def wait(label, done, limit=45):
        start = time.monotonic()
        while time.monotonic() - start < limit:
            if done(rows()):
                return print(f"ok    {label} after {time.monotonic() - start:.1f}s")
            time.sleep(0.5)
        sys.exit(f"FAIL  {label}: not within {limit}s")

    def plain(prop):
        return "".join(t["plain_text"] for t in prop["rich_text"])

    schema = api("GET", f"data_sources/{logs}")["properties"]
    print(f"info  types: { {n: schema[n]['type'] for n in names} }")
    course = api("POST", f"data_sources/{ids['offerings']}/query", {"page_size": 1, "result_type": "page"})["results"][0]
    pid = new_row(logs, {"Log": {"title": text("Probe")}, "Offering": {"relation": [{"id": course["id"]}]},
                         "Status": {"select": {"name": "Terjadwal"}}, "Done": {"checkbox": False}})["id"]
    read = lambda: api("GET", f"pages/{pid}")["properties"]
    write = lambda props: api("PATCH", f"pages/{pid}", {"properties": props})["properties"]

    for label, start, end in [
        ("time and end", "2026-12-28T09:00:00+07:00", "2026-12-28T11:30:00+07:00"),
        ("time in UTC", "2026-12-28T02:00:00Z", "2026-12-28T04:30:00Z"),
        ("time, no end", "2026-12-28T09:00:00+07:00", None), ("day", "2026-12-28", None),
        ("days", "2026-12-28", "2027-01-01"),
        ("times over days", "2026-12-28T09:00:00+07:00", "2026-12-30T17:00:00+07:00"),
        ("until midnight", "2026-12-31T22:00:00+07:00", "2027-01-01T00:00:00+07:00"),
    ]:
        write({"Tanggal": {"date": {"start": start, "end": end}}})
        print(f"info  Tanggal, {label}: {read()['Tanggal']['date']}")
    write({"Tanggal": {"date": None}})
    print(f"info  Tanggal, empty: {read()['Tanggal']['date']}")

    before = read()
    answer = write({"Status": {"select": {"name": "Terlaksana"}}, "Done": {"checkbox": True},
                    "Catatan Singkat": {"rich_text": text("Satu.\nDua.")}})
    after = read()
    expect("a write answers with the new values", answer["Status"]["select"]["name"] == "Terlaksana"
           and plain(answer["Catatan Singkat"]) == "Satu.\nDua." and answer["Done"]["checkbox"] is True)
    expect("properties that were not sent stay", all(before[n] == after[n] for n in ("Log", "Offering", "Topik", "Mode")))
    wait("query shows the write", lambda r: pid in r and r[pid]["Status"]["select"]["name"] == "Terlaksana")
    write({"Status": {"select": {"name": "Terlaksana"}}, "Done": {"checkbox": True}})
    expect("the same write twice changes nothing", read() == after)

    write({"Topik": {"rich_text": text("T")}, "Mode": {"select": {"name": "Daring"}}, "Ada Tugas": {"checkbox": True}})
    now = write({"Topik": {"rich_text": []}, "Mode": {"select": None}, "Status": {"select": None},
                 "Ada Tugas": {"checkbox": False}, "Catatan Singkat": {"rich_text": []}})
    expect("every writable property can be emptied", now["Topik"]["rich_text"] == now["Catatan Singkat"]["rich_text"] == []
           and now["Mode"]["select"] is now["Status"]["select"] is None and now["Ada Tugas"]["checkbox"] is False)

    # Neighbours differ in format, or Notion would join them.
    parts = [{"text": {"content": f"{i} "}, "annotations": {"bold": i % 2 == 0}} for i in range(60)]
    write({"Catatan Singkat": {"rich_text": parts}})
    want = "".join(p["text"]["content"] for p in parts)
    expect("60 formatted pieces come back whole from a page", plain(read()["Catatan Singkat"]) == want)
    wait("60 formatted pieces come back whole from a query", lambda r: plain(r[pid]["Catatan Singkat"]) == want)

    parts = [part for i in range(30) for part in (
        {"mention": {"page": {"id": course["id"]}}}, {"text": {"content": f" {i} "}})]
    write({"Catatan Singkat": {"rich_text": parts}})
    time.sleep(3)
    for source, prop in (("page", read()["Catatan Singkat"]), ("query", rows()[pid]["Catatan Singkat"])):
        kinds = [t["type"] for t in prop["rich_text"]]
        print(f"info  30 mentions from a {source}: {kinds.count('mention')} mentions, {kinds.count('text')} texts, "
              f"last text {[t['plain_text'] for t in prop['rich_text'] if t['type'] == 'text'][-1:]}, "
              f"empty {sum(not t['plain_text'] for t in prop['rich_text'])}, other keys {sorted(set(prop) - {'rich_text'})}")

    try:
        write({"Status": {"select": {"name": "Tidak Ada di Skema"}}})
    except ApiError as err:
        print(f"info  unknown option is refused: {err}")
    else:
        # Leave the test schema as it was.
        found = api("GET", f"data_sources/{logs}")["properties"]["Status"]["select"]["options"]
        print(f"info  unknown option is accepted, schema now has it: {'Tidak Ada di Skema' in [o['name'] for o in found]}")
        write({"Status": {"select": None}})
        keep = [{"id": o["id"]} for o in found if o["name"] != "Tidak Ada di Skema"]
        api("PATCH", f"data_sources/{logs}", {"properties": {"Status": {"select": {"options": keep}}}})
        left = api("GET", f"data_sources/{logs}")["properties"]["Status"]["select"]["options"]
        expect("test schema restored", [o["name"] for o in left] == [o["name"] for o in schema["Status"]["select"]["options"]])

    api("PATCH", f"pages/{pid}", {"in_trash": True})
    wait("trashed page left the query", lambda r: pid not in r)
    expect("trashed page is still readable and says in_trash", api("GET", f"pages/{pid}")["in_trash"] is True)
    try:
        write({"Topik": {"rich_text": text("x")}})
        print("info  a write to a trashed page is accepted")
    except ApiError as err:
        print(f"info  a write to a trashed page is refused: {err}")
    print("done  probe page left in trash")


def share_limit(seconds=60):
    """Two readers at the pace of an engine: one request at a time each. The installed app uses the same token,
    so this never goes on after a 429."""
    ids = test_ids("logs", "tasks")
    token, stop, notes = read_token(), threading.Event(), []

    def reader(name, ds):
        count, start = 0, time.monotonic()
        while not stop.is_set() and time.monotonic() - start < seconds:
            req = urllib.request.Request(f"{API}/data_sources/{ds}/query", method="POST",
                                         data=json.dumps({"page_size": 1, "result_type": "page"}).encode(),
                                         headers={"Authorization": f"Bearer {token}", "Notion-Version": VERSION,
                                                  "Content-Type": "application/json"})
            try:
                with urllib.request.urlopen(req, timeout=65) as res:
                    res.read()
                count += 1
            except urllib.error.HTTPError as err:
                stop.set()
                data = json.load(err)
                notes.append(f"{name}: HTTP {err.code} after {count} requests, {time.monotonic() - start:.1f}s, "
                             f"Retry-After {err.headers.get('Retry-After')}, {(data.get('additional_data') or {})}")
                return
        notes.append(f"{name}: {count} requests in {time.monotonic() - start:.1f}s without a 429")

    threads = [threading.Thread(target=reader, args=pair) for pair in (("tasks", ids["tasks"]), ("logs", ids["logs"]))]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    print("\n".join(f"info  {note}" for note in notes))


if __name__ == "__main__":
    command, *args = sys.argv[1:] or ["help"]
    try:
        if command == "check" and not args:
            check()
        elif command == "setup" and len(args) == 1:
            setup(args[0])
        elif command == "prove" and not args:
            prove()
        elif command == "setup-lectures" and not args:
            setup_lectures()
        elif command == "prove-lectures" and not args:
            prove_lectures()
        elif command == "share-limit" and not args:
            share_limit()
        else:
            sys.exit(__doc__)
    except ApiError as err:
        sys.exit(f"FAIL  {err}")
