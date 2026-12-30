//! Small developer CLI for trying `picu-core` against the test databases.

use std::error::Error;
use std::path::PathBuf;
use std::time::Duration;

use chrono::{Local, NaiveDate, NaiveDateTime};
use picu_core::lectures;
use picu_core::{ApiError, Client, Config, Due, Engine, Fields, Store, SyncError, Task, Timing, View};

const USAGE: &str = "\
picu add <judul> [--due 2026-12-31 | --due 2026-12-31T14:00] [--p 1|2|3] [--project <nama>] [--tag <tag>]
picu list [inbox|today|upcoming|waiting|done|project <nama>]
picu search <kata>
picu done|reopen|discard <id>
picu due <id> <tanggal|none>
picu rename <id> <judul>
picu sync | reconcile | watch      sinkronisasi dengan Notion
picu status | conflicts | retry
picu lectures                      tarik kuliah ke lectures.db di sebelah database lokal

<id> adalah 8 karakter yang tampil di daftar. Database lokal: $PICU_DB, bawaan dev/picu-test.db.
Database Notion: $PICU_IDS, bawaan dev/test-ids.json. Selain database uji, hanya dibaca.";

type Res<T = ()> = Result<T, Box<dyn Error>>;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Err(error) = run(&args).await {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn db_path() -> PathBuf {
    std::env::var_os("PICU_DB").map_or_else(|| "dev/picu-test.db".into(), PathBuf::from)
}

async fn run(args: &[&str]) -> Res {
    let mut store = Store::open(&db_path())?;
    match args {
        ["add", title, options @ ..] => {
            let mut fields = Fields::new(title);
            for pair in options.chunks(2) {
                match pair {
                    ["--due", due] => fields.set_due(parse_due(due)?),
                    ["--p", p] => fields.priority = Some(priority(p)?.into()),
                    ["--project", name] => fields.projects.push(project(&store, name)?),
                    ["--tag", tag] => fields.tags.push((*tag).into()),
                    _ => return Err(USAGE.into()),
                }
            }
            println!("{}", short(&store.create(fields)?));
        }
        ["list"] => show(&store, &View::Inbox)?,
        ["list", "project", name] => show(&store, &View::Project(project(&store, name)?))?,
        ["list", view] => show(
            &store,
            &match *view {
                "inbox" => View::Inbox,
                "today" => View::Today,
                "upcoming" => View::Upcoming,
                "waiting" => View::Waiting,
                "done" => View::Completed,
                _ => return Err(USAGE.into()),
            },
        )?,
        ["search", words @ ..] if !words.is_empty() => show(&store, &View::Search(words.join(" ")))?,
        ["done", id] => drop(store.edit(&resolve(&store, id)?, Fields::complete)?),
        ["reopen", id] => drop(store.edit(&resolve(&store, id)?, Fields::reopen)?),
        ["discard", id] => store.discard_created(&resolve(&store, id)?)?,
        ["due", id, due] => {
            let due = parse_due(due)?;
            store.edit(&resolve(&store, id)?, |f| f.set_due(due))?;
        }
        ["rename", id, title] => drop(store.edit(&resolve(&store, id)?, |f| f.title = (*title).into())?),
        ["sync"] => sync(&store).await?,
        ["reconcile"] => engine()?.reconcile().await?,
        ["watch"] => {
            let engine = engine()?;
            let mut status = engine.status();
            let (_signals, rx) = tokio::sync::mpsc::unbounded_channel();
            tokio::spawn(async move {
                while status.changed().await.is_ok() {
                    println!("{:?}", *status.borrow_and_update());
                }
            });
            engine.run(rx).await;
        }
        ["status"] => {
            println!("{} task menunggu dikirim", store.pending()?);
            for p in store.problems()? {
                println!("gagal  {}  {}: {}", short(&p.task_id), p.title, p.reason);
            }
        }
        ["conflicts"] => {
            for c in store.conflicts()? {
                println!("{}  {}: {} menimpa {}", short(&c.task_id), c.field, c.kept, c.overwritten);
            }
        }
        ["retry"] => store.retry_failed()?,
        ["lectures"] => {
            let client = client("logs", "offerings")?;
            let path = db_path().with_file_name("lectures.db");
            let mut engine = lectures::Engine::open(&path, client, lectures::timing())?;
            engine.pull().await?;
            println!("{:?}", *engine.status().borrow());
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

async fn sync(store: &Store) -> Res {
    let mut engine = engine()?;
    loop {
        match engine.push().await {
            Ok(()) => {}
            Err(SyncError::Api(e @ (ApiError::Uncertain { .. } | ApiError::Throttled))) => eprintln!("{e}"),
            Err(e) => return Err(e.into()),
        }
        let waiting = store.pending()? as usize - store.problems()?.len();
        if waiting == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    engine.pull().await?;
    println!("{:?}", *engine.status().borrow());
    Ok(())
}

fn engine() -> Res<Engine> {
    Ok(Engine::open(&db_path(), client("tasks", "projects")?, Timing::default())?)
}

/// For the two databases with these names in the file of IDs. Anything but the test databases is only read.
fn client(rows: &str, related: &str) -> Res<Client> {
    let token = picu_core::keychain::token()?;
    let read =
        |path: &str| -> Res<serde_json::Value> { Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?) };
    let test = read("dev/test-ids.json")?;
    let ids = std::env::var("PICU_IDS").map_or_else(|_| Ok(test.clone()), |path| read(&path))?;
    let id = |key: &str| ids[key].as_str().map(String::from).ok_or(format!("ID {key} tidak ada"));
    let mut config = Config::new(token, id(rows)?, id(related)?);
    config.read_only = ids != test;
    Ok(Client::new(config)?)
}

fn show(store: &Store, view: &View) -> Res {
    let projects = store.projects()?;
    for task in store.view(view, Local::now().date_naive())? {
        let f = &task.fields;
        let due = f.due.as_ref().and_then(Due::local).map_or_else(String::new, |(date, time)| {
            time.map_or_else(|| date.to_string(), |t| format!("{date} {}", t.format("%H:%M")))
        });
        let names: Vec<&str> =
            projects.iter().filter(|p| f.projects.contains(&p.id)).map(|p| p.name.as_str()).collect();
        println!(
            "{}  [{}] {:<16}  {}  {}  {}",
            short(&task.id),
            if task.complete { "x" } else { " " },
            due,
            f.title,
            f.priority.as_deref().unwrap_or_default(),
            names.join(", "),
        );
    }
    Ok(())
}

/// Page IDs of one workspace share their first characters, so the last ones identify a task.
fn short(id: &str) -> &str {
    &id[id.len().saturating_sub(8)..]
}

fn resolve(store: &Store, id: &str) -> Res<String> {
    let mut views = vec![View::Inbox, View::Completed];
    views.extend(store.projects()?.into_iter().map(|p| View::Project(p.id)));
    let mut found: Vec<Task> = Vec::new();
    for view in &views {
        found.extend(store.view(view, Local::now().date_naive())?);
    }
    found.retain(|t| t.id.ends_with(id));
    found.dedup_by(|a, b| a.id == b.id);
    match found.as_slice() {
        [task] => Ok(task.id.clone()),
        [] => Err(format!("Tidak ada task {id}").into()),
        _ => Err(format!("{id} cocok dengan lebih dari satu task").into()),
    }
}

fn project(store: &Store, name: &str) -> Res<String> {
    let name = name.to_lowercase();
    let found = store.projects()?.into_iter().find(|p| p.name.to_lowercase().contains(&name));
    Ok(found.ok_or(format!("Tidak ada proyek {name}; jalankan picu sync dulu?"))?.id)
}

fn priority(p: &str) -> Res<&'static str> {
    Ok(match p {
        "1" => "Tinggi",
        "2" => "Sedang",
        "3" => "Rendah",
        _ => return Err(USAGE.into()),
    })
}

fn parse_due(value: &str) -> Res<Option<Due>> {
    if value == "none" {
        return Ok(None);
    }
    if let Ok(date) = value.parse::<NaiveDate>() {
        return Ok(Some(Due::on(date)));
    }
    let at = NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M")?;
    let at = at.and_local_timezone(Local).earliest().ok_or("Jam itu tidak ada di zona waktu ini")?;
    Ok(Some(Due::new(&at.to_rfc3339(), None)))
}
