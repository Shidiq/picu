//! Notion HTTP client: requests, error classification and property mapping.

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, Local, SecondsFormat};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::model::{Due, Fields, Patch, Project, Schema};

const VERSION: &str = "2026-12-01";
const CLIENT_ID: &str = "Client ID";
pub(crate) const PARENT: &str = "Parent task";
const MAX_ATTEMPTS: u32 = 6;

/// `Fields` key, Notion property name, Notion property type.
const PROPERTIES: [(&str, &str, &str); 10] = [
    ("title", "Nama Task", "title"),
    ("status", "Status", "status"),
    ("done", "Done", "checkbox"),
    ("due", "Due Date", "date"),
    ("priority", "Prioritas", "select"),
    ("projects", "Project", "relation"),
    ("tags", "Tags", "multi_select"),
    ("note", "Catatan", "rich_text"),
    ("recurrence", "Recurrence", "rich_text"),
    ("parent", PARENT, "relation"),
];

/// What a failed request means for the change it carried.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ApiError {
    /// No connection was made, so nothing was applied.
    #[error("Tidak ada koneksi ke Notion")]
    Offline,
    /// Still rate limited or overloaded after every retry. Nothing was applied.
    #[error("Notion sedang membatasi permintaan")]
    Throttled,
    /// The request may or may not have been applied.
    #[error("Jawaban Notion tidak pasti: {message}")]
    Uncertain { message: String, committed_id: Option<String> },
    /// 409: not applied, worth trying again.
    #[error("Notion sedang memproses perubahan lain")]
    Busy,
    #[error("Tidak ditemukan atau tidak bisa diakses di Notion")]
    NotFound,
    /// Notion refused this change; repeating it cannot help.
    #[error("Notion menolak perubahan: {0}")]
    Rejected(String),
    /// No request can succeed until the user fixes something.
    #[error("{0}")]
    Fatal(String),
}

#[derive(Clone)]
pub struct Config {
    pub base_url: String,
    pub token: String,
    pub tasks: String,
    pub projects: String,
    /// Longer than Notion's own 60-second limit, so a timeout means the server is done.
    pub timeout: Duration,
    /// First retry delay when Notion sends no `Retry-After`.
    pub backoff: Duration,
    /// Refuses every request that could change something in Notion.
    pub read_only: bool,
}

impl Config {
    pub fn new(token: String, tasks: String, projects: String) -> Self {
        Config {
            base_url: "https://api.notion.com/v1".into(),
            token,
            tasks,
            projects,
            timeout: Duration::from_secs(70),
            backoff: Duration::from_secs(1),
            read_only: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RemotePage {
    pub id: String,
    pub url: Option<String>,
    pub created: String,
    pub last_edited: String,
    /// In trash, archived, or moved to another data source.
    pub gone: Option<&'static str>,
    pub client_id: Option<String>,
    pub fields: Fields,
}

pub(crate) struct Batch {
    pub pages: Vec<RemotePage>,
    pub next: Option<String>,
}

pub struct Client {
    http: reqwest::Client,
    pub(crate) config: Config,
}

type Result<T> = std::result::Result<T, ApiError>;

impl Client {
    pub fn new(config: Config) -> Result<Self> {
        let http = reqwest::Client::builder();
        // Android's own certificate check needs a Kotlin library, so there the roots of Mozilla come with the build.
        #[cfg(target_os = "android")]
        let http = http.tls_certs_only(
            webpki_root_certs::TLS_SERVER_ROOT_CERTS
                .iter()
                .filter_map(|cert| reqwest::Certificate::from_der(cert).ok()),
        );
        let http = http
            .timeout(config.timeout)
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| ApiError::Fatal(e.to_string()))?;
        Ok(Client { http, config })
    }

    /// Sends one request. 429 and 529 are retried here because Notion guarantees they were
    /// not applied; since the engine sends one request at a time, waiting pauses everything.
    pub(crate) async fn send(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value> {
        let reads = method == "GET" || (path.starts_with("data_sources/") && path.ends_with("/query"));
        if self.config.read_only && !reads {
            return Err(ApiError::Fatal("Mode hanya baca: perubahan tidak dikirim ke Notion".into()));
        }
        let method = method.parse().map_err(|_| ApiError::Fatal("invalid method".into()))?;
        let url = format!("{}/{path}", self.config.base_url);
        let uncertain = |message: String| ApiError::Uncertain { message, committed_id: None };
        for attempt in 0..MAX_ATTEMPTS {
            let mut request = self
                .http
                .request(reqwest::Method::clone(&method), &url)
                .bearer_auth(&self.config.token)
                .header("Notion-Version", VERSION)
                .query(query);
            if let Some(body) = body {
                request = request.json(body);
            }
            let response = match request.send().await {
                Ok(response) => response,
                Err(e) if e.is_connect() => return Err(ApiError::Offline),
                Err(e) if e.is_timeout() => return Err(uncertain("waktu tunggu habis".into())),
                Err(e) => return Err(uncertain(e.without_url().to_string())),
            };
            let status = response.status().as_u16();
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .map(Duration::from_secs);
            let body = response.json::<Value>().await;
            if status == 200 {
                return body.map_err(|e| uncertain(e.without_url().to_string()));
            }
            let body = body.unwrap_or_default();
            if let Some(error) = classify(status, &body) {
                return Err(error);
            }
            if attempt + 1 < MAX_ATTEMPTS {
                // The first wait follows Retry-After; repeated ones also grow exponentially.
                let grown = self.config.backoff * 2u32.pow(attempt);
                let wait = match retry_after {
                    Some(asked) if attempt == 0 => asked,
                    Some(asked) => asked.max(grown),
                    None => grown,
                };
                tokio::time::sleep(wait + jitter(self.config.backoff / 4)).await;
            }
        }
        Err(ApiError::Throttled)
    }

    pub(crate) async fn schema(&self) -> Result<Schema> {
        let path = format!("data_sources/{}", self.config.tasks);
        let tasks = self.send("GET", &path, &[], None).await.map_err(no_access)?;
        let path = format!("data_sources/{}", self.config.projects);
        let projects = self.send("GET", &path, &[], None).await.map_err(no_access)?;
        let mut schema = parse_schema(&tasks)?;
        schema.complete_projects = complete_options(&projects["properties"]["Status"]["status"]);
        Ok(schema)
    }

    pub(crate) async fn projects(&self) -> Result<Vec<Project>> {
        let mut projects = Vec::new();
        let mut cursor = None;
        let names = ["Nama Proyek", "Kategori", "Status", "Tenggat"];
        loop {
            let (rows, next) = self.query(&self.config.projects, &names, None, cursor.as_deref()).await?;
            for row in &rows {
                projects.push(parse_project(row)?);
            }
            if next.is_none() {
                return Ok(projects);
            }
            cursor = next;
        }
    }

    pub(crate) async fn tasks(
        &self,
        schema: &Schema,
        filter: Option<Value>,
        cursor: Option<&str>,
    ) -> Result<Batch> {
        let names: Vec<&str> = PROPERTIES
            .iter()
            .map(|(_, name, _)| *name)
            .chain([CLIENT_ID])
            .filter(|name| schema.has(name))
            .collect();
        let (rows, next) = self.query(&self.config.tasks, &names, filter, cursor).await?;
        let pages = rows.iter().map(|row| self.parse_page(row)).collect::<Result<_>>()?;
        Ok(Batch { pages, next })
    }

    pub(crate) async fn query(
        &self,
        data_source: &str,
        properties: &[&str],
        filter: Option<Value>,
        cursor: Option<&str>,
    ) -> Result<(Vec<Value>, Option<String>)> {
        // Sorting by creation time keeps pages stable while rows are being edited.
        let mut body = json!({
            "page_size": 100, "result_type": "page",
            "sorts": [{ "timestamp": "created_time", "direction": "ascending" }],
        });
        if let Some(filter) = filter {
            body["filter"] = filter;
        }
        if let Some(cursor) = cursor {
            body["start_cursor"] = cursor.into();
        }
        let query: Vec<_> = properties.iter().map(|p| ("filter_properties", *p)).collect();
        let path = format!("data_sources/{data_source}/query");
        let mut raw = self.send("POST", &path, &query, Some(&body)).await.map_err(no_access)?;
        // shortcut: more than 10,000 matching rows is an error; split by created_time if it ever happens.
        if raw["request_status"]["type"] == "incomplete" {
            return Err(ApiError::Fatal("Hasil dari Notion terpotong di 10.000 baris".into()));
        }
        let Value::Array(rows) = raw["results"].take() else {
            return Err(malformed("results"));
        };
        Ok((rows, raw["next_cursor"].as_str().map(String::from)))
    }

    pub(crate) async fn page(&self, id: &str) -> Result<RemotePage> {
        self.parse_page(&self.send("GET", &format!("pages/{id}"), &[], None).await?)
    }

    /// Finds the page a lost create may have produced. The oldest wins: copies made with
    /// Notion's Duplicate command carry the same `Client ID`.
    pub(crate) async fn find(&self, schema: &Schema, client_id: &str) -> Result<Option<RemotePage>> {
        let filter = json!({ "property": CLIENT_ID, "rich_text": { "equals": client_id } });
        Ok(self.tasks(schema, Some(filter), None).await?.pages.into_iter().next())
    }

    pub(crate) async fn create(&self, client_id: &str, patch: &Patch) -> Result<RemotePage> {
        let mut properties = to_properties(patch)?;
        properties[CLIENT_ID] = json!({ "rich_text": rich_text(client_id) });
        let body = json!({
            "parent": { "type": "data_source_id", "data_source_id": self.config.tasks },
            "properties": properties,
        });
        let raw = self.send("POST", "pages", &[], Some(&body)).await.map_err(no_access)?;
        self.parse_write(&raw)
    }

    pub(crate) async fn update(&self, page_id: &str, patch: &Patch) -> Result<RemotePage> {
        let body = json!({ "properties": to_properties(patch)? });
        self.parse_write(&self.send("PATCH", &format!("pages/{page_id}"), &[], Some(&body)).await?)
    }

    pub(crate) async fn trash(&self, page_id: &str) -> Result<RemotePage> {
        let body = json!({ "in_trash": true });
        self.parse_write(&self.send("PATCH", &format!("pages/{page_id}"), &[], Some(&body)).await?)
    }

    /// A write that succeeded with an unreadable answer must not look like a refusal.
    fn parse_write(&self, raw: &Value) -> Result<RemotePage> {
        self.parse_page(raw).map_err(|e| ApiError::Uncertain {
            message: e.to_string(),
            committed_id: raw["id"].as_str().map(String::from),
        })
    }

    fn parse_page(&self, raw: &Value) -> Result<RemotePage> {
        let text = |key: &str| raw[key].as_str().map(String::from).ok_or_else(|| malformed(key));
        let props = &raw["properties"];
        let mut patch = Patch::new();
        for (key, name, kind) in PROPERTIES {
            if let Some(mut value) = from_property(kind, &props[name]) {
                if key == "parent" {
                    value = value.get(0).cloned().unwrap_or_default();
                }
                patch.insert(key.into(), value);
            }
        }
        let client_id = plain_text(&props[CLIENT_ID]["rich_text"]);
        Ok(RemotePage {
            id: text("id")?,
            url: raw["url"].as_str().map(String::from),
            created: text("created_time")?,
            last_edited: text("last_edited_time")?,
            gone: gone(raw, &self.config.tasks),
            client_id: Some(client_id).filter(|id| !id.is_empty()),
            fields: Fields::default().overlay(&patch).map_err(|e| malformed(&e.to_string()))?,
        })
    }
}

/// Why a page is no longer a row of `data_source`, if it is not.
pub(crate) fn gone(raw: &Value, data_source: &str) -> Option<&'static str> {
    let parent = raw["parent"]["data_source_id"].as_str();
    if raw["in_trash"] == true {
        Some("trashed")
    } else if raw["is_archived"] == true {
        Some("archived")
    } else if parent.is_some_and(|p| p.replace('-', "") != data_source.replace('-', "")) {
        Some("moved")
    } else {
        None
    }
}

/// `None` means "wait and retry".
fn classify(status: u16, body: &Value) -> Option<ApiError> {
    let message = || body["message"].as_str().map_or_else(|| format!("HTTP {status}"), String::from);
    let data = &body["additional_data"];
    let blocked = "public_api_request_blocked";
    Some(match status {
        429 if data["rate_limit_reason"] == blocked || body["code"] == blocked => {
            ApiError::Fatal("Akses API connection ini diblokir oleh Notion".into())
        }
        429 | 529 => return None,
        401 => ApiError::Fatal("Token Notion tidak valid atau kedaluwarsa".into()),
        403 if data["block_limit"].is_string() => ApiError::Fatal("Kuota blok workspace Notion habis".into()),
        404 => ApiError::NotFound,
        409 => ApiError::Busy,
        408 | 500.. => ApiError::Uncertain {
            message: message(),
            committed_id: data["committed_resource_id"].as_str().map(String::from),
        },
        _ => ApiError::Rejected(message()),
    })
}

/// A missing data source affects every task, so it is not the fault of a single change.
pub(crate) fn no_access(error: ApiError) -> ApiError {
    match error {
        ApiError::NotFound => ApiError::Fatal("Database Notion tidak bisa diakses connection ini".into()),
        other => other,
    }
}

pub(crate) fn malformed(what: &str) -> ApiError {
    ApiError::Uncertain { message: format!("format respons tidak dikenal ({what})"), committed_id: None }
}

pub(crate) fn jitter(max: Duration) -> Duration {
    let random = (Uuid::new_v4().as_u128() >> 64) as u32;
    max.mul_f64(f64::from(random) / f64::from(u32::MAX))
}

fn plain_text(items: &Value) -> String {
    items.as_array().into_iter().flatten().filter_map(|t| t["plain_text"].as_str()).collect()
}

pub(crate) fn names(items: &Value, key: &str) -> Vec<String> {
    items.as_array().into_iter().flatten().filter_map(|o| o[key].as_str()).map(String::from).collect()
}

pub(crate) fn from_property(kind: &str, property: &Value) -> Option<Value> {
    let value = property.get(kind)?;
    Some(match kind {
        "title" | "rich_text" => plain_text(value).into(),
        "status" | "select" => value["name"].clone(),
        "date" => match value["start"].as_str() {
            Some(start) => json!(Due::new(start, value["end"].as_str())),
            None => Value::Null,
        },
        "relation" => names(value, "id").into(),
        "multi_select" => names(value, "name").into(),
        _ => value.clone(),
    })
}

/// Rich text objects hold at most 2,000 UTF-16 units each.
pub(crate) fn rich_text(text: &str) -> Value {
    let mut chunks = vec![(String::new(), 0)];
    for c in text.chars() {
        if chunks.last().is_some_and(|(_, units)| units + c.len_utf16() > 2000) {
            chunks.push((String::new(), 0));
        }
        if let Some((chunk, units)) = chunks.last_mut() {
            chunk.push(c);
            *units += c.len_utf16();
        }
    }
    chunks
        .into_iter()
        .filter(|(chunk, _)| !chunk.is_empty())
        .map(|(chunk, _)| json!({ "text": { "content": chunk } }))
        .collect()
}

/// Times go out with the local offset, so Notion shows them the way they were entered.
fn date_value(value: &str) -> String {
    DateTime::parse_from_rfc3339(value).map_or_else(
        |_| value.to_owned(),
        |at| at.with_timezone(&Local).to_rfc3339_opts(SecondsFormat::Secs, false),
    )
}

fn to_properties(patch: &Patch) -> Result<Value> {
    let fields = Fields::default()
        .overlay(patch)
        .map_err(|e| ApiError::Rejected(format!("data lokal rusak ({e})")))?;
    let option = |name: &Option<String>| name.as_ref().map(|n| json!({ "name": n }));
    let mut out = json!({});
    for (key, name, kind) in PROPERTIES {
        if !patch.contains_key(key) {
            continue;
        }
        let value = match key {
            "title" => rich_text(&fields.title),
            "status" => json!(option(&fields.status)),
            "done" => json!(fields.done),
            "due" => json!(fields.due.as_ref().map(|d| json!({
                "start": date_value(&d.start), "end": d.end.as_deref().map(date_value),
            }))),
            "priority" => json!(option(&fields.priority)),
            "projects" => fields.projects.iter().map(|id| json!({ "id": id })).collect(),
            "tags" => fields.tags.iter().map(|t| json!({ "name": t })).collect(),
            "note" => rich_text(&fields.note),
            "parent" => fields.parent.iter().map(|id| json!({ "id": id })).collect(),
            _ => rich_text(&fields.recurrence),
        };
        out[name] = json!({ kind: value });
    }
    Ok(out)
}

/// Options the patch uses that Notion does not have. Writing them would change the schema.
pub(crate) fn unknown_options(patch: &Patch, schema: &Schema) -> Vec<String> {
    let mut unknown = Vec::new();
    for (key, name, _) in PROPERTIES.iter().filter(|p| ["status", "priority", "tags"].contains(&p.0)) {
        let known = schema.properties.get(*name);
        let used = match patch.get(*key) {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(items)) => items.iter().filter_map(|v| v.as_str()).map(String::from).collect(),
            _ => continue,
        };
        unknown.extend(used.into_iter().filter(|u| !known.is_some_and(|k| k.contains(u))));
    }
    unknown
}

fn parse_schema(raw: &Value) -> Result<Schema> {
    let props = &raw["properties"];
    for (_, name, kind) in PROPERTIES {
        let optional = ["Recurrence", PARENT].contains(&name);
        match props[name]["type"].as_str() {
            Some(found) if found == kind => {}
            None if optional => {}
            Some(_) => return Err(ApiError::Fatal(format!("Tipe property \"{name}\" di Notion berubah"))),
            None => return Err(ApiError::Fatal(format!("Property \"{name}\" tidak ada di Notion"))),
        }
    }
    let options_of = |p: &Value| {
        let kind = p["type"].as_str().unwrap_or_default();
        names(&p[kind]["options"], "name")
    };
    let properties: BTreeMap<_, _> =
        props.as_object().into_iter().flatten().map(|(name, p)| (name.clone(), options_of(p))).collect();
    let complete = complete_options(&props["Status"]["status"]);
    Ok(Schema { properties, complete, complete_projects: Vec::new() })
}

fn complete_options(status: &Value) -> Vec<String> {
    let complete_ids: Vec<&Value> = status["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| g["name"] == "Complete")
        .flat_map(|g| g["option_ids"].as_array().into_iter().flatten())
        .collect();
    status["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| complete_ids.contains(&&o["id"]))
        .filter_map(|o| o["name"].as_str().map(String::from))
        .collect()
}

fn parse_project(raw: &Value) -> Result<Project> {
    let props = &raw["properties"];
    let name = |p: &Value| p["name"].as_str().map(String::from);
    let due = &props["Tenggat"]["date"];
    Ok(Project {
        id: raw["id"].as_str().ok_or_else(|| malformed("id"))?.to_owned(),
        name: plain_text(&props["Nama Proyek"]["title"]),
        category: name(&props["Kategori"]["select"]),
        status: name(&props["Status"]["status"]),
        due: due["start"].as_str().map(|s| Due::new(s, due["end"].as_str())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_split_without_loss() {
        let text = "é😀".repeat(1500);
        let parts = rich_text(&text);
        let parts: Vec<&str> =
            parts.as_array().unwrap().iter().map(|p| p["text"]["content"].as_str().unwrap()).collect();
        assert_eq!(parts.concat(), text);
        assert!(parts.iter().all(|p| p.encode_utf16().count() <= 2000));
        assert_eq!(rich_text(""), json!([]));
    }

    #[test]
    fn only_patched_properties_are_sent() {
        let before = Fields::new("a");
        let mut after = before.clone();
        after.complete();
        let sent = to_properties(&before.diff(&after)).unwrap();
        assert_eq!(sent, json!({ "Status": { "status": { "name": "Done" } }, "Done": { "checkbox": true } }));
        let mut cleared = Patch::new();
        cleared.insert("due".into(), Value::Null);
        cleared.insert("priority".into(), Value::Null);
        assert_eq!(
            to_properties(&cleared).unwrap(),
            json!({ "Due Date": { "date": null }, "Prioritas": { "select": null } })
        );
    }

    #[test]
    fn errors_are_classified_by_what_happened_to_the_write() {
        let blocked = json!({ "additional_data": { "rate_limit_reason": "public_api_request_blocked" } });
        assert_eq!(classify(429, &json!({})), None);
        assert_eq!(classify(529, &json!({})), None);
        assert!(matches!(classify(429, &blocked), Some(ApiError::Fatal(_))));
        assert!(matches!(classify(401, &json!({})), Some(ApiError::Fatal(_))));
        assert!(matches!(classify(400, &json!({})), Some(ApiError::Rejected(_))));
        assert!(matches!(classify(504, &json!({})), Some(ApiError::Uncertain { .. })));
        let saved = json!({ "additional_data": { "committed_resource_id": "p1" } });
        assert!(matches!(classify(503, &saved),
            Some(ApiError::Uncertain { committed_id: Some(id), .. }) if id == "p1"));
    }
}
