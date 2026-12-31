//! A stateful stand-in for the Notion API with injectable faults.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, DurationRound, TimeDelta, Utc};
use picu_core::{Client, Config, Engine, Store, Timing, lectures};
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

pub const TASKS: &str = "11111111-1111-1111-1111-111111111111";
const PROJECTS: &str = "22222222-2222-2222-2222-222222222222";
pub const LOGS: &str = "33333333-3333-3333-3333-333333333333";
pub const OFFERINGS: &str = "44444444-4444-4444-4444-444444444444";
const LOG_TYPES: [(&str, &str); 11] = [
    ("Log", "title"),
    ("Offering", "relation"),
    ("Tanggal", "date"),
    ("Pertemuan ke-", "number"),
    ("Link Materi", "url"),
    ("Status", "select"),
    ("Done", "checkbox"),
    ("Topik", "rich_text"),
    ("Catatan Singkat", "rich_text"),
    ("Mode", "select"),
    ("Ada Tugas", "checkbox"),
];
const OFFERING_TYPES: [(&str, &str); 9] = [
    ("Offering", "title"),
    ("Kelas", "select"),
    ("Status", "select"),
    ("Jadwal", "rich_text"),
    ("Ruang", "rich_text"),
    ("Jumlah Mahasiswa", "number"),
    ("Classroom", "url"),
    ("Drive Semester", "url"),
    ("Periode", "date"),
];
const TYPES: [(&str, &str); 11] = [
    ("Nama Task", "title"),
    ("Status", "status"),
    ("Done", "checkbox"),
    ("Due Date", "date"),
    ("Prioritas", "select"),
    ("Project", "relation"),
    ("Tags", "multi_select"),
    ("Catatan", "rich_text"),
    ("Client ID", "rich_text"),
    ("Recurrence", "rich_text"),
    ("Parent task", "relation"),
];

#[derive(Clone, Debug)]
pub enum Fault {
    /// Refuse without applying.
    Refuse(u16, Option<u64>, Value),
    /// Apply the write, then answer 503. `true` includes the new page's ID.
    SaveThen503(bool),
    /// Apply the write, but never answer in time.
    SaveThenHang,
    /// Never answer and never apply.
    Hang,
}

#[derive(Default)]
pub struct State {
    pub pages: BTreeMap<String, Value>,
    /// Rows the query index serves instead of the current page (`null` hides the row).
    pub stale: BTreeMap<String, Value>,
    /// Faults for upcoming requests whose "METHOD path" starts with the key.
    pub faults: Vec<(&'static str, Fault)>,
    pub log: Vec<(String, Value)>,
    pub minutes: i64,
    pub page_size: usize,
    pub incomplete: bool,
    pub latency: Duration,
    /// Data sources whose schema was changed in Notion.
    pub schemas: BTreeMap<String, Value>,
}

impl State {
    fn now(&self) -> String {
        let minute = Utc::now().duration_trunc(TimeDelta::minutes(1)).unwrap();
        (minute + TimeDelta::minutes(self.minutes)).format("%Y-%m-%dT%H:%M:%S.000Z").to_string()
    }

    pub fn count(&self, prefix: &str) -> usize {
        self.log.iter().filter(|(line, _)| line.starts_with(prefix)).count()
    }

    pub fn title(&self, id: &str) -> String {
        self.pages[id]["properties"]["Nama Task"]["title"][0]["plain_text"].as_str().unwrap().into()
    }

    /// Someone edits a page in Notion.
    pub fn edit(&mut self, id: &str, properties: Value) {
        let now = self.now();
        let page = self.pages.get_mut(id).unwrap();
        page["last_edited_time"] = now.into();
        for (name, value) in properties.as_object().unwrap() {
            page["properties"][name] = stored(value);
        }
    }

    pub fn add(&mut self, properties: Value) -> String {
        self.add_to(TASKS, properties)
    }

    pub fn add_to(&mut self, source: &str, properties: Value) -> String {
        let id = Uuid::new_v4().to_string();
        let now = self.now();
        let mut props = json!({});
        for (name, kind) in types(source) {
            props[name] = json!({ "type": kind, *kind: match *kind {
                "checkbox" => json!(false),
                "date" | "select" | "number" | "url" => Value::Null,
                "status" => json!({ "name": "Not started" }),
                _ => json!([]),
            }});
        }
        self.pages.insert(
            id.clone(),
            json!({
                "object": "page", "id": id, "url": format!("https://notion.test/{id}"),
                "created_time": now, "last_edited_time": now, "in_trash": false, "is_archived": false,
                "parent": { "type": "data_source_id", "data_source_id": source }, "properties": props,
            }),
        );
        self.edit(&id, properties);
        id
    }

    fn query(&self, source: &str, body: &Value) -> Value {
        let filter = &body["filter"];
        let matches = |page: &Value| {
            let props = &page["properties"];
            let time = |v: &Value| v.as_str().unwrap().parse::<DateTime<Utc>>().unwrap();
            if let Some(since) = filter["last_edited_time"].get("on_or_after") {
                time(&page["last_edited_time"]) >= time(since)
            } else if filter["property"] == "Client ID" {
                props["Client ID"]["rich_text"][0]["plain_text"] == filter["rich_text"]["equals"]
            } else if filter.get("or").is_some() {
                let status = &props["Status"]["status"]["name"];
                !["Done", "Delegate", "Decluter"].iter().any(|s| status == s)
            } else {
                true
            }
        };
        let mut rows: Vec<Value> = self
            .pages
            .iter()
            .map(|(id, page)| self.stale.get(id).unwrap_or(page))
            .filter(|p| !p.is_null() && p["in_trash"] == false && p["is_archived"] == false)
            .filter(|p| p["parent"]["data_source_id"] == source && matches(p))
            .cloned()
            .collect();
        rows.sort_by_key(|p| p["created_time"].to_string());
        let from: usize = body["start_cursor"].as_str().map_or(0, |c| c.parse().unwrap());
        let size = if self.page_size == 0 { 100 } else { self.page_size };
        let next = (from + size < rows.len()).then(|| (from + size).to_string());
        let page: Vec<Value> = rows.into_iter().skip(from).take(size).collect();
        let mut out = json!({ "results": page, "next_cursor": next, "has_more": next.is_some() });
        if self.incomplete {
            out["request_status"] = json!({ "type": "incomplete" });
        }
        out
    }

    fn handle(&mut self, line: &str, body: &Value) -> (u16, Value) {
        let (method, path) = line.split_once(' ').unwrap();
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        match (method, parts.as_slice()) {
            ("GET", ["data_sources", id]) => {
                (200, self.schemas.get(*id).cloned().unwrap_or_else(|| schema(id)))
            }
            ("POST", ["data_sources", id, "query"]) if *id == PROJECTS => {
                (200, json!({ "results": [], "next_cursor": null }))
            }
            ("POST", ["data_sources", id, "query"]) => (200, self.query(id, body)),
            ("POST", ["pages"]) => {
                let id = self.add(body["properties"].clone());
                (200, self.pages[&id].clone())
            }
            (_, ["pages", id]) if !self.pages.contains_key(*id) => {
                (404, json!({ "code": "object_not_found" }))
            }
            ("GET", ["pages", id]) => (200, self.pages[*id].clone()),
            ("PATCH", ["pages", id]) => {
                if let Some(trash) = body.get("in_trash") {
                    self.pages.get_mut(*id).unwrap()["in_trash"] = trash.clone();
                } else {
                    self.edit(id, body["properties"].clone());
                }
                (200, self.pages[*id].clone())
            }
            _ => panic!("unexpected request: {line}"),
        }
    }
}

fn types(source: &str) -> &'static [(&'static str, &'static str)] {
    match source {
        LOGS => &LOG_TYPES,
        OFFERINGS => &OFFERING_TYPES,
        _ => &TYPES,
    }
}

fn stored(value: &Value) -> Value {
    let kind = value.as_object().unwrap().keys().find(|key| *key != "type").unwrap().as_str();
    let mut inner = value[kind].clone();
    if let ("title" | "rich_text", Some(items)) = (kind, inner.as_array_mut()) {
        for item in items {
            item["plain_text"] = item["text"]["content"].clone();
        }
    }
    json!({ "type": kind, kind: inner })
}

pub fn schema(source: &str) -> Value {
    let options = |names: &[&str]| -> Value { names.iter().map(|n| json!({ "id": n, "name": n })).collect() };
    let mut props = json!({});
    for (name, kind) in types(source) {
        props[name] = json!({ "type": kind, *kind: {} });
    }
    if source == LOGS {
        let statuses = ["Terjadwal", "Terlaksana", "Diganti", "Ditunda", "Libur", "Arsip"];
        props["Status"]["select"]["options"] = options(&statuses);
        props["Mode"]["select"]["options"] = options(&["Luring", "Daring", "Hybrid", "Asinkron"]);
    }
    if source == LOGS || source == OFFERINGS {
        return json!({ "properties": props, "parent": { "database_id": "55555555-0000" } });
    }
    props["Prioritas"]["select"]["options"] = options(&["Tinggi", "Sedang", "Rendah"]);
    props["Tags"]["multi_select"]["options"] = options(&["meeting"]);
    props["Status"]["status"] = json!({
        "options": options(&["Not started", "Backlog", "In progress", "Waiting for", "Done", "Delegate", "Decluter"]),
        "groups": [
            { "name": "To-do", "option_ids": ["Not started", "Backlog"] },
            { "name": "In progress", "option_ids": ["In progress", "Waiting for"] },
            { "name": "Complete", "option_ids": ["Done", "Delegate", "Decluter"] },
        ],
    });
    json!({ "properties": props })
}

#[derive(Clone, Default)]
struct Responder(Arc<Mutex<State>>);

impl Respond for Responder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.lock().unwrap();
        let line = format!("{} {}", request.method, request.url.path());
        let body = serde_json::from_slice(&request.body).unwrap_or_default();
        state.log.push((line.clone(), body));
        let body = state.log.last().unwrap().1.clone();
        let hang = Duration::from_secs(30);
        let fault = state.faults.iter().position(|(key, _)| line.starts_with(key));
        let fault = fault.map(|i| state.faults.remove(i).1);
        match fault {
            Some(Fault::Refuse(status, retry_after, body)) => {
                let response = ResponseTemplate::new(status).set_body_json(body);
                match retry_after {
                    Some(s) => response.insert_header("retry-after", s.to_string().as_str()),
                    None => response,
                }
            }
            Some(Fault::Hang) => ResponseTemplate::new(200).set_delay(hang),
            Some(Fault::SaveThenHang) => {
                state.handle(&line, &body);
                ResponseTemplate::new(200).set_delay(hang)
            }
            Some(Fault::SaveThen503(with_id)) => {
                let (_, page) = state.handle(&line, &body);
                let data = if with_id { json!({ "committed_resource_id": page["id"] }) } else { json!({}) };
                ResponseTemplate::new(503)
                    .set_body_json(json!({ "code": "service_unavailable", "additional_data": data }))
            }
            None => {
                let (status, body) = state.handle(&line, &body);
                ResponseTemplate::new(status).set_body_json(body).set_delay(state.latency)
            }
        }
    }
}

/// A fake Notion plus a local database file, as one installation of the app would see them.
pub struct World {
    server: MockServer,
    responder: Responder,
    pub path: PathBuf,
    pub timing: Timing,
}

impl World {
    pub async fn new() -> Self {
        let server = MockServer::start().await;
        let responder = Responder::default();
        Mock::given(any()).respond_with(responder.clone()).mount(&server).await;
        let dir = std::env::temp_dir().join(format!("picu-test-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let ms = Duration::from_millis;
        let timing = Timing {
            verify: [ms(10), ms(20), ms(40)],
            settle: ms(800),
            grace: Duration::ZERO,
            retry: ms(20),
            ..Timing::default()
        };
        World { server, responder, path: dir.join("picu.db"), timing }
    }

    pub fn notion<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.responder.0.lock().unwrap())
    }

    pub fn uri(&self) -> String {
        self.server.uri()
    }

    pub fn store(&self) -> Store {
        Store::open(&self.path).unwrap()
    }

    pub fn engine(&self) -> Engine {
        self.engine_at(self.server.uri())
    }

    /// A database of its own on the same Notion, as another device has it.
    pub fn device(&self, name: &str) -> (Store, Engine) {
        let path = self.path.with_file_name(name);
        (Store::open(&path).unwrap(), self.engine_with(&path, self.server.uri(), false))
    }

    pub fn engine_at(&self, base_url: String) -> Engine {
        self.engine_with(&self.path, base_url, false)
    }

    pub fn read_only_engine(&self) -> Engine {
        self.engine_with(&self.path, self.server.uri(), true)
    }

    pub fn lectures(&self) -> lectures::Lectures {
        lectures::Lectures::open(&self.path.with_file_name("lectures.db")).unwrap()
    }

    pub fn lecture_engine(&self) -> lectures::Engine {
        self.lecture_engine_at(self.server.uri(), false)
    }

    pub fn lecture_engine_at(&self, base_url: String, read_only: bool) -> lectures::Engine {
        let mut config = Config::new("test-token".into(), LOGS.into(), OFFERINGS.into());
        config.base_url = base_url;
        config.read_only = read_only;
        config.timeout = Duration::from_millis(250);
        config.backoff = Duration::from_millis(20);
        let path = self.path.with_file_name("lectures.db");
        lectures::Engine::open(&path, Client::new(config).unwrap(), self.timing.clone()).unwrap()
    }

    fn engine_with(&self, path: &Path, base_url: String, read_only: bool) -> Engine {
        let mut config = Config::new("test-token".into(), TASKS.into(), PROJECTS.into());
        config.base_url = base_url;
        config.read_only = read_only;
        config.timeout = Duration::from_millis(250);
        config.backoff = Duration::from_millis(20);
        Engine::open(path, Client::new(config).unwrap(), self.timing.clone()).unwrap()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.path.parent().unwrap());
    }
}

/// Pushes until the outbox is empty, riding out transient errors like the run loop does.
pub async fn drain(engine: &mut Engine, store: &Store) {
    for _ in 0..500 {
        let _ = engine.push().await;
        if store.pending().unwrap() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("outbox did not drain: {:?}", store.problems());
}
