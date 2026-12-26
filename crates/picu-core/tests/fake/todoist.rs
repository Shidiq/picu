//! A stateful stand-in for the Todoist API. It behaves the way the real one did on 2026-12-27.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{SecondsFormat, Utc};
use picu_core::{Mirror, MirrorConfig};
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

pub const PROJECT: &str = "Picu Uji";

#[derive(Clone, Debug)]
pub enum Fault {
    /// Refuse without applying.
    Refuse(u16, Value),
    /// Apply the commands, but never answer in time.
    SaveThenHang,
    /// Never answer and never apply.
    Hang,
}

#[derive(Default)]
pub struct State {
    /// Items and projects, each with the `version` of its last change.
    pub items: BTreeMap<String, Value>,
    pub projects: BTreeMap<String, Value>,
    /// Real ID by the UUID of every command that succeeded.
    done: HashMap<String, Option<String>>,
    events: Vec<Value>,
    /// The activity log lags: it knows nothing yet.
    pub log_lags: bool,
    /// Someone ticks this item right before the next batch of commands arrives.
    pub tick_first: Option<String>,
    /// Faults for upcoming requests: `commands`, `pull` or a path.
    pub faults: Vec<(&'static str, Fault)>,
    /// Refuse commands whose content is this.
    pub refuse: Option<&'static str>,
    /// Fail the next command with this content for a passing reason.
    pub stumble: Option<&'static str>,
    /// Every command that arrived, repeated ones included.
    pub commands: Vec<Value>,
    pub requests: Vec<String>,
    version: u64,
}

impl State {
    fn stamp(&mut self) -> Value {
        self.version += 1;
        self.version.into()
    }

    pub fn add_project(&mut self, name: &str) -> String {
        let id = format!("p{}", self.projects.len());
        let version = self.stamp();
        let project =
            json!({ "id": id, "name": name, "is_deleted": false, "is_archived": false, "version": version });
        self.projects.insert(id.clone(), project);
        id
    }

    pub fn add_item(&mut self, args: &Value) -> String {
        let id = format!("i{}", self.items.len());
        let mut item = json!({
            "description": "", "due": null, "priority": 1, "parent_id": null, "checked": false,
            "is_deleted": false, "added_at": Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true),
        });
        item.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
        (item["id"], item["version"]) = (id.as_str().into(), self.stamp());
        self.items.insert(id.clone(), item);
        id
    }

    pub fn set(&mut self, id: &str, key: &str, value: Value) {
        let version = self.stamp();
        let item = self.items.get_mut(id).unwrap();
        (item[key], item["version"]) = (value, version);
    }

    fn record(&mut self, id: &str, event: &str) {
        let date = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true);
        self.events.push(json!({ "object_id": id, "event_type": event, "event_date": date }));
    }

    fn family(&self, id: &str) -> Vec<String> {
        let child = |(_, item): &(&String, &Value)| item["parent_id"] == id && item["is_deleted"] == false;
        [id.to_owned()].into_iter().chain(self.items.iter().filter(child).map(|(id, _)| id.clone())).collect()
    }

    pub fn tick(&mut self, id: &str) {
        for id in self.family(id) {
            self.set(&id, "checked", true.into());
            self.record(&id, "completed");
        }
    }

    pub fn delete(&mut self, id: &str) {
        for id in self.family(id) {
            let version = self.stamp();
            // Nothing survives of a deleted item, not even its tick.
            let gone = json!({ "id": id, "content": "", "checked": false, "is_deleted": true,
                               "project_id": "2222222222222222", "parent_id": null, "version": version });
            self.items.insert(id.clone(), gone);
            self.record(&id, "deleted");
        }
    }

    /// Items that are neither ticked nor deleted, by content.
    pub fn open(&self) -> Vec<String> {
        let open = |item: &&Value| item["checked"] == false && item["is_deleted"] == false;
        self.items.values().filter(open).map(|item| item["content"].as_str().unwrap().into()).collect()
    }

    pub fn id(&self, content: &str) -> String {
        let last = self.items.iter().rfind(|(_, item)| item["content"] == content);
        last.unwrap_or_else(|| panic!("no item {content}")).0.clone()
    }

    pub fn count(&self, kind: &str) -> usize {
        self.commands.iter().filter(|c| c["type"] == kind).count()
    }

    fn run(&mut self, command: &Value, mapping: &mut Value) -> Value {
        self.commands.push(command.clone());
        let uuid = command["uuid"].as_str().unwrap().to_owned();
        let args = &command["args"];
        let id = args["id"].as_str().unwrap_or_default().to_owned();
        let missing = |what: &str, tag: &str| json!({ "error": what, "error_tag": tag, "http_code": 400 });
        if let Some(made) = self.done.get(&uuid) {
            if let Some(made) = made {
                mapping[command["temp_id"].as_str().unwrap()] = made.as_str().into();
            }
            return "ok".into();
        }
        if self.refuse.is_some_and(|content| args["content"] == content) {
            return missing("Invalid argument value", "INVALID_ARGUMENT_VALUE");
        }
        if self.stumble.is_some_and(|content| args["content"] == content) {
            self.stumble = None;
            return json!({ "error": "Internal error", "error_tag": "INTERNAL_ERROR", "http_code": 500 });
        }
        let gone = self.items.get(&id).is_none_or(|item| item["is_deleted"] == true);
        let made = match command["type"].as_str().unwrap() {
            "project_add" => Some(self.add_project(args["name"].as_str().unwrap())),
            "item_add" => {
                let project = self.projects.get(args["project_id"].as_str().unwrap());
                if project.is_none_or(|p| p["is_deleted"] == true) {
                    return missing("Project not found", "PROJECT_NOT_FOUND");
                }
                Some(self.add_item(args))
            }
            "item_update" if gone => return missing("Item not found", "ITEM_NOT_FOUND"),
            "item_update" => {
                for (key, value) in args.as_object().unwrap() {
                    self.set(&id, key, value.clone());
                }
                None
            }
            "item_complete" => {
                if !gone {
                    self.tick(&id);
                }
                None
            }
            "item_delete" => {
                if !gone {
                    self.delete(&id);
                }
                None
            }
            other => panic!("unexpected command {other}"),
        };
        if let Some(made) = &made {
            mapping[command["temp_id"].as_str().unwrap()] = made.as_str().into();
        }
        self.done.insert(uuid, made);
        "ok".into()
    }

    fn sync(&mut self, form: &HashMap<String, String>) -> Value {
        if let Some(commands) = form.get("commands") {
            let commands: Vec<Value> = serde_json::from_str(commands).unwrap();
            assert!(commands.len() <= 100);
            if let Some(id) = self.tick_first.take() {
                self.tick(&id);
            }
            let (mut status, mut mapping) = (json!({}), json!({}));
            for command in &commands {
                let result = self.run(command, &mut mapping);
                status[command["uuid"].as_str().unwrap()] = result;
            }
            return json!({ "sync_status": status, "temp_id_mapping": mapping, "sync_token": "unused" });
        }
        let since: Option<u64> = form["sync_token"].parse().ok();
        let changed = |rows: &BTreeMap<String, Value>| -> Vec<Value> {
            let active = |row: &Value| {
                ["checked", "is_deleted", "is_archived"]
                    .iter()
                    .all(|key| row.get(key).is_none_or(|v| v == false))
            };
            let news = |row: &&Value| since.map_or(active(row), |v| row["version"].as_u64().unwrap() > v);
            rows.values().filter(news).cloned().collect()
        };
        json!({
            "full_sync": since.is_none(), "sync_token": self.version.to_string(),
            "items": changed(&self.items), "projects": changed(&self.projects),
        })
    }

    fn read(&self, path: &str, query: &HashMap<String, String>) -> (u16, Value) {
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let children = |checked: bool| -> Vec<&Value> {
            let of = |item: &&Value| {
                query.get("parent_id").is_none_or(|parent| item["parent_id"] == parent.as_str())
                    && query.get("project_id").is_none_or(|project| item["project_id"] == project.as_str())
                    && item["checked"] == checked
                    && item["is_deleted"] == false
            };
            self.items.values().filter(of).collect()
        };
        let one = |row: Option<&Value>| match row {
            Some(row) if row["is_deleted"] == false => (200, row.clone()),
            _ => (404, json!({ "error": "Not found" })),
        };
        match parts.as_slice() {
            ["tasks"] => (200, json!({ "results": children(false), "next_cursor": null })),
            ["tasks", "completed", _] => (200, json!({ "items": children(true), "next_cursor": null })),
            ["tasks", id] => one(self.items.get(*id)),
            ["projects", id] => one(self.projects.get(*id)),
            ["activities"] => {
                let of = |e: &&Value| !self.log_lags && e["object_id"] == query["object_id"].as_str();
                let events: Vec<&Value> = self.events.iter().rev().filter(of).collect();
                (200, json!({ "results": events, "next_cursor": null }))
            }
            _ => panic!("unexpected request: {path}"),
        }
    }
}

#[derive(Clone, Default)]
struct Responder(Arc<Mutex<State>>);

impl Respond for Responder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let mut state = self.0.lock().unwrap();
        let mut url = request.url.clone();
        if request.method.as_str() == "POST" {
            url.set_query(Some(std::str::from_utf8(&request.body).unwrap()));
        }
        let form: HashMap<String, String> = url.query_pairs().into_owned().collect();
        let path = url.path().to_owned();
        let kind = match path.as_str() {
            "/sync" if form.contains_key("commands") => "commands",
            "/sync" => "pull",
            other => other,
        };
        state.requests.push(kind.to_owned());
        let answer = |state: &mut State| match path.as_str() {
            "/sync" => (200, state.sync(&form)),
            path => state.read(path, &form),
        };
        let hang = ResponseTemplate::new(200).set_delay(Duration::from_secs(30));
        let fault = state.faults.iter().position(|(key, _)| *key == kind);
        match fault.map(|i| state.faults.remove(i).1) {
            Some(Fault::Refuse(status, body)) => ResponseTemplate::new(status).set_body_json(body),
            Some(Fault::Hang) => hang,
            Some(Fault::SaveThenHang) => {
                answer(&mut state);
                hang
            }
            None => {
                let (status, body) = answer(&mut state);
                ResponseTemplate::new(status).set_body_json(body)
            }
        }
    }
}

pub struct Todoist {
    server: MockServer,
    responder: Responder,
    pub timeout: Duration,
}

impl Todoist {
    pub async fn new() -> Self {
        let server = MockServer::start().await;
        let responder = Responder::default();
        Mock::given(any()).respond_with(responder.clone()).mount(&server).await;
        Todoist { server, responder, timeout: Duration::from_millis(250) }
    }

    pub fn state<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.responder.0.lock().unwrap())
    }

    pub fn mirror(&self, path: &Path) -> Mirror {
        self.mirror_at(path, self.server.uri())
    }

    pub fn mirror_at(&self, path: &Path, base_url: String) -> Mirror {
        let mut config = MirrorConfig::new(format!("test-{}", Uuid::new_v4()), PROJECT.into());
        config.base_url = base_url;
        config.timeout = self.timeout;
        (config.poll, config.recheck) = (Duration::from_secs(3600), Duration::from_millis(20));
        (config.debounce, config.retry) = (Duration::from_millis(5), Duration::from_millis(10));
        Mirror::open(path, config).unwrap()
    }
}
