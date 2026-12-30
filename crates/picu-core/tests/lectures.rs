#[allow(dead_code)]
mod fake;

use std::time::Duration;

use chrono::{DateTime, Days, Local, TimeDelta};
use fake::{Fault, LOGS, OFFERINGS, World, drain, schema};
use picu_core::lectures::{Engine, Lectures};
use picu_core::{ApiError, App, Command, Fields, Signal, Status, Store, SyncError};
use serde_json::{Value, json};

/// Nothing listens there.
const OFFLINE: &str = "http://127.0.0.1:9";

fn text(kind: &str, text: &str) -> Value {
    json!({ kind: [{ "text": { "content": text } }] })
}

fn note(text: &str) -> Value {
    json!({ "note": text })
}

fn time(at: DateTime<Local>) -> String {
    at.to_rfc3339()
}

/// A lecture of a fictional course that ended an hour ago.
fn lecture(world: &World) -> String {
    let end = Local::now() - TimeDelta::hours(1);
    world.notion(|n| {
        let course = n.add_to(
            OFFERINGS,
            json!({ "Offering": text("title", "Medan Senin Fiktif"), "Status": { "select": { "name": "Aktif" } } }),
        );
        n.add_to(
            LOGS,
            json!({
                "Log": text("title", "Medan 3"), "Offering": { "relation": [{ "id": course }] },
                "Pertemuan ke-": { "number": 3 }, "Status": { "select": { "name": "Terjadwal" } },
                "Tanggal": { "date": { "start": time(end - TimeDelta::hours(2)), "end": time(end) } },
            }),
        )
    })
}

fn edit(store: &mut Lectures, id: &str, change: Value) -> Value {
    json!(store.edit(id, change.as_object().unwrap()).unwrap())
}

fn seen(store: &Lectures, id: &str, field: &str) -> Value {
    json!(store.log(id).unwrap().unwrap())[field].clone()
}

/// The plain value of a property in the fake Notion.
fn remote(world: &World, id: &str, property: &str) -> Value {
    world.notion(|n| {
        let value = &n.pages[id]["properties"][property];
        let kind = value["type"].as_str().unwrap();
        match kind {
            "rich_text" => {
                let parts = value[kind].as_array().unwrap().iter();
                parts.map(|t| t["plain_text"].as_str().unwrap()).collect::<String>().into()
            }
            "select" => value[kind]["name"].clone(),
            _ => value[kind].clone(),
        }
    })
}

fn patches(world: &World) -> Vec<Value> {
    world.notion(|n| {
        n.log.iter().filter(|(line, _)| line.starts_with("PATCH")).map(|(_, b)| b.clone()).collect()
    })
}

async fn settle(engine: &mut Engine, store: &Lectures) {
    for _ in 0..500 {
        let _ = engine.push().await;
        if store.pending().unwrap() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("changes were not sent: {:?}", store.problems());
}

/// A world with one lecture that was pulled.
async fn pulled() -> (World, String, Lectures, Engine) {
    let world = World::new().await;
    let id = lecture(&world);
    let (store, mut engine) = (world.lectures(), world.lecture_engine());
    engine.pull().await.unwrap();
    (world, id, store, engine)
}

/// Waits until the write has reached Notion.
async fn write_arrives(world: &World, count: usize) {
    while world.notion(|n| n.count("PATCH")) < count {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

// 1
#[tokio::test]
async fn offline_changes_are_sent_once_when_the_connection_is_back() {
    let (world, id, mut store, engine) = pulled().await;
    drop(engine);
    let mut offline = world.lecture_engine_at(OFFLINE.into(), false);
    edit(&mut store, &id, json!({ "status": "Terlaksana" }));
    edit(&mut store, &id, note("Lancar."));
    assert!(matches!(offline.push().await, Err(SyncError::Api(ApiError::Offline))));
    assert_eq!(
        (seen(&store, &id, "status"), seen(&store, &id, "note")),
        (json!("Terlaksana"), json!("Lancar."))
    );
    drop(offline);

    let mut engine = world.lecture_engine();
    engine.push().await.unwrap();
    engine.push().await.unwrap();
    let sent = json!({ "properties": {
        "Status": { "select": { "name": "Terlaksana" } }, "Done": { "checkbox": true },
        "Catatan Singkat": text("rich_text", "Lancar."),
    } });
    assert_eq!(patches(&world), [sent]);
    assert_eq!(store.pending().unwrap(), 0);

    // Back to planned keeps the note, and only what changed is sent.
    edit(&mut store, &id, json!({ "status": "Terjadwal" }));
    engine.push().await.unwrap();
    let sent = json!({ "properties": {
        "Status": { "select": { "name": "Terjadwal" } }, "Done": { "checkbox": false },
    } });
    assert_eq!(patches(&world)[1], sent);
    assert_eq!(remote(&world, &id, "Catatan Singkat"), "Lancar.");
}

// 2
#[tokio::test]
async fn a_write_whose_answer_was_lost_with_the_app_is_verified_first() {
    for (fault, writes) in [(Fault::SaveThenHang, 1), (Fault::Hang, 2)] {
        let (world, id, mut store, mut engine) = pulled().await;
        edit(&mut store, &id, note("sebelum mati"));
        world.notion(|n| n.faults.push(("PATCH", fault)));
        tokio::select! {
            _ = engine.push() => panic!("the app was killed before the answer"),
            () = write_arrives(&world, 1) => {}
        }
        drop((store, engine));

        let (store, mut engine) = (world.lectures(), world.lecture_engine());
        assert_eq!((store.pending().unwrap(), seen(&store, &id, "note")), (1, json!("sebelum mati")));
        engine.push().await.unwrap();
        assert_eq!(patches(&world).len(), writes);
        assert_eq!(remote(&world, &id, "Catatan Singkat"), "sebelum mati");
        assert_eq!((store.pending().unwrap(), store.conflicts().unwrap()), (0, vec![]));
    }
}

// 3
#[tokio::test]
async fn an_edit_made_while_a_request_is_on_its_way_survives_the_answer() {
    // The second one returns to the value Notion had before.
    for newer in ["versi dua", ""] {
        let (world, id, mut store, mut engine) = pulled().await;
        edit(&mut store, &id, note("versi satu"));
        world.notion(|n| n.latency = Duration::from_millis(120));
        let (result, ()) = tokio::join!(engine.push(), async {
            write_arrives(&world, 1).await;
            edit(&mut store, &id, note(newer));
            assert_eq!(seen(&store, &id, "note"), newer);
        });
        result.unwrap();
        assert_eq!((patches(&world).len(), remote(&world, &id, "Catatan Singkat")), (2, json!(newer)));
        assert_eq!((seen(&store, &id, "note"), store.pending().unwrap()), (json!(newer), 0));
        assert_eq!(store.conflicts().unwrap(), []);
    }
}

#[tokio::test]
async fn an_edit_after_an_uncertain_answer_is_sent_even_if_it_restores_the_old_value() {
    let (world, id, mut store, mut engine) = pulled().await;
    edit(&mut store, &id, note("B"));
    world.notion(|n| n.faults.push(("PATCH", Fault::SaveThen503(false))));
    assert!(matches!(engine.push().await, Err(SyncError::Api(ApiError::Uncertain { .. }))));
    edit(&mut store, &id, note(""));
    settle(&mut engine, &store).await;
    assert_eq!((remote(&world, &id, "Catatan Singkat"), seen(&store, &id, "note")), (json!(""), json!("")));
    assert_eq!(store.conflicts().unwrap(), []);
}

#[tokio::test]
async fn a_request_that_may_still_land_is_written_over() {
    let (world, id, mut store, mut engine) = pulled().await;
    edit(&mut store, &id, note("B"));
    world.notion(|n| n.faults.push(("PATCH", Fault::Hang)));
    assert!(engine.push().await.is_err());
    // Notion still shows the old value, but "B" may arrive any moment.
    edit(&mut store, &id, note(""));
    settle(&mut engine, &store).await;
    assert_eq!(patches(&world)[1]["properties"]["Catatan Singkat"]["rich_text"], json!([]));
}

// 4
#[tokio::test]
async fn both_sides_changed_the_note_and_the_lost_text_is_kept_on_record() {
    // Seen by the push itself, or by a pull that came first.
    for pull_first in [false, true] {
        let (world, id, mut store, mut engine) = pulled().await;
        edit(&mut store, &id, note("dari Picu"));
        world.notion(|n| {
            n.edit(
                &id,
                json!({ "Catatan Singkat": text("rich_text", "dari Notion"), "Topik": text("rich_text", "Baru") }),
            );
        });
        if pull_first {
            engine.pull().await.unwrap();
            assert_eq!(seen(&store, &id, "note"), "dari Picu");
        }
        engine.push().await.unwrap();
        engine.pull().await.unwrap();
        assert_eq!(remote(&world, &id, "Catatan Singkat"), "dari Picu");
        assert_eq!(
            (seen(&store, &id, "note"), seen(&store, &id, "topic")),
            (json!("dari Picu"), json!("Baru"))
        );
        let conflicts = store.conflicts().unwrap();
        assert_eq!(conflicts.len(), 1);
        let conflict = &conflicts[0];
        assert_eq!((conflict.field.as_str(), conflict.title.as_str()), ("note", "Medan 3"));
        assert_eq!((&conflict.kept, &conflict.overwritten), (&json!("dari Picu"), &json!("dari Notion")));
    }
}

// 5
#[tokio::test]
async fn a_deleted_page_keeps_the_unsent_note_readable() {
    for pull_first in [false, true] {
        let (world, id, mut store, mut engine) = pulled().await;
        edit(&mut store, &id, note("jangan hilang"));
        world.notion(|n| n.pages.get_mut(&id).unwrap()["in_trash"] = true.into());
        if pull_first {
            engine.pull().await.unwrap();
        }
        engine.push().await.unwrap();
        engine.pull().await.unwrap();
        assert!(patches(&world).is_empty());
        let problems = store.problems().unwrap();
        assert_eq!((problems.len(), &problems[0].changes["note"]), (1, &json!("jangan hilang")));
        assert!(matches!(&*engine.status().borrow(), Status::Failed { count: 1, .. }));
        assert!(store.page(Local::now(), 0).unwrap().overdue.is_empty());

        // Restored in Notion: the note arrives after all.
        world.notion(|n| n.pages.get_mut(&id).unwrap()["in_trash"] = false.into());
        engine.pull().await.unwrap();
        engine.push().await.unwrap();
        assert_eq!(remote(&world, &id, "Catatan Singkat"), "jangan hilang");
        assert_eq!(store.problems().unwrap(), []);
    }
}

#[tokio::test]
async fn a_lost_note_goes_away_only_when_the_user_drops_it() {
    let (world, id, mut store, mut engine) = pulled().await;
    edit(&mut store, &id, note("dibuang"));
    world.notion(|n| n.pages.remove(&id));
    engine.pull().await.unwrap();
    store.retry_failed().unwrap();
    assert_eq!(store.problems().unwrap().len(), 1);
    store.drop_changes(&id).unwrap();
    engine.pull().await.unwrap();
    assert_eq!((store.problems().unwrap(), store.pending().unwrap()), (vec![], 0));
    assert_eq!(*engine.status().borrow(), Status::Synced);
}

// 6 and 7 are tables in `lectures.rs`; here the same shapes come from the API.
#[tokio::test]
async fn every_kind_of_date_is_read() {
    let world = World::new().await;
    let today = Local::now().date_naive();
    let monday = today - Days::new(chrono::Datelike::weekday(&today).num_days_from_monday().into());
    let add = |date: Value| world.notion(|n| n.add_to(LOGS, json!({ "Tanggal": { "date": date } })));
    let range = add(json!({ "start": monday + Days::new(7), "end": monday + Days::new(11) }));
    let day = add(json!({ "start": monday + Days::new(8), "end": null }));
    add(Value::Null);
    let (store, mut engine) = (world.lectures(), world.lecture_engine());
    assert!(!store.page(Local::now(), 0).unwrap().ready);
    engine.pull().await.unwrap();
    let page = store.page(Local::now(), 1).unwrap();
    assert_eq!((page.ready, page.undated, page.days.len()), (true, 1, 2));
    assert!(page.url.unwrap().ends_with("555555550000"));
    let row = &page.days[0].rows[0];
    assert_eq!((&row.id, row.until, &row.time), (&range, Some(monday + Days::new(11)), &None));
    assert_eq!((&page.days[1].rows[0].id, page.days[1].rows[0].until), (&day, None));
}

// 8
#[tokio::test]
async fn a_missing_or_changed_property_stops_lectures_and_is_named() {
    let (world, id, mut store, mut engine) = pulled().await;
    let before = seen(&store, &id, "topic");
    for (source, name, change) in [
        (LOGS, "Topik", Value::Null),
        (LOGS, "Status", json!({ "type": "status", "status": {} })),
        (LOGS, "Done", Value::Null),
        (OFFERINGS, "Ruang", Value::Null),
    ] {
        let mut changed = schema(source);
        changed["properties"][name] = change;
        world.notion(|n| n.schemas = [(source.to_owned(), changed)].into());
        let Err(SyncError::Api(ApiError::Fatal(reason))) = engine.pull().await else { panic!("{name}") };
        assert!(reason.contains(&format!("\"{name}\"")), "{reason}");
        assert_eq!(seen(&store, &id, "topic"), before);
    }
    world.notion(|n| n.schemas.clear());
    edit(&mut store, &id, note("tetap terkirim nanti"));
    engine.pull().await.unwrap();
    engine.push().await.unwrap();
    assert_eq!(remote(&world, &id, "Catatan Singkat"), "tetap terkirim nanti");
}

#[tokio::test]
async fn a_changed_property_is_named_even_while_a_change_waits() {
    let (world, id, mut store, engine) = pulled().await;
    edit(&mut store, &id, note("menunggu"));
    let mut changed = schema(LOGS);
    changed["properties"]["Status"] = json!({ "type": "status", "status": {} });
    world.notion(|n| {
        n.schemas.insert(LOGS.into(), changed);
        n.edit(&id, json!({ "Status": { "status": { "name": "Terjadwal" } } }));
    });
    let mut status = engine.status();
    let (_signals, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move { engine.run(&mut receiver).await });
    let named = |s: &Status| matches!(s, Status::Failed { reason, .. } if reason.contains("\"Status\""));
    tokio::time::timeout(Duration::from_secs(2), status.wait_for(named)).await.unwrap().unwrap();
    assert_eq!(
        (seen(&store, &id, "note"), seen(&store, &id, "status")),
        (json!("menunggu"), json!("Terjadwal"))
    );
}

#[tokio::test]
async fn an_unknown_option_is_never_sent_and_holds_up_nothing_else() {
    let (world, id, mut store, mut engine) = pulled().await;
    let other = world.notion(|n| n.add_to(LOGS, json!({ "Log": text("title", "Lain") })));
    engine.pull().await.unwrap();
    edit(&mut store, &id, json!({ "mode": "Tatap Layar" }));
    edit(&mut store, &other, note("lolos"));
    engine.push().await.unwrap();
    assert_eq!(patches(&world).len(), 1);
    assert_eq!(remote(&world, &other, "Catatan Singkat"), "lolos");
    let problems = store.problems().unwrap();
    assert_eq!((problems.len(), problems[0].id.as_str()), (1, id.as_str()));
    assert!(problems[0].reason.contains("Tatap Layar"));

    // Another choice replaces the refused one. An option that is new in Notion is fine.
    let mut grown = schema(LOGS);
    let options = grown["properties"]["Mode"]["select"]["options"].as_array_mut().unwrap();
    options.push(json!({ "id": "n", "name": "Lapangan" }));
    world.notion(|n| n.schemas.insert(LOGS.into(), grown));
    edit(&mut store, &id, json!({ "mode": "Lapangan" }));
    engine.push().await.unwrap();
    assert_eq!(remote(&world, &id, "Mode"), "Lapangan");
    assert_eq!(store.problems().unwrap(), []);
}

#[tokio::test]
async fn a_change_notion_refuses_waits_for_the_user() {
    let (world, id, mut store, mut engine) = pulled().await;
    let refused = json!({ "code": "validation_error", "message": "nope" });
    world.notion(|n| n.faults.push(("PATCH", Fault::Refuse(400, None, refused))));
    edit(&mut store, &id, note("x"));
    engine.push().await.unwrap();
    engine.push().await.unwrap();
    assert_eq!((patches(&world).len(), store.problems().unwrap().len()), (1, 1));
    store.retry_failed().unwrap();
    engine.push().await.unwrap();
    assert_eq!((remote(&world, &id, "Catatan Singkat"), store.pending().unwrap()), (json!("x"), 0));
}

// 9
#[tokio::test]
async fn lectures_and_tasks_do_not_hold_each_other_up() {
    let denied = || Fault::Refuse(404, None, json!({ "code": "object_not_found" }));
    for (broken, key) in [
        ("lectures", "GET /data_sources/33333333-3333-3333-3333-333333333333"),
        ("tasks", "GET /data_sources/11111111-1111-1111-1111-111111111111"),
    ] {
        let world = World::new().await;
        let id = lecture(&world);
        world.notion(|n| n.faults.push((key, denied())));
        let (tasks, lectures) = (world.engine(), world.lecture_engine());
        let (mut task_status, mut lecture_status) = (tasks.status(), lectures.status());
        let (task_signals, receiver) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(tasks.run(receiver));
        let (lecture_signals, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move { lectures.run(&mut receiver).await });

        let failed = |s: &Status| matches!(s, Status::Failed { .. });
        let wait = Duration::from_secs(5);
        if broken == "lectures" {
            tokio::time::timeout(wait, lecture_status.wait_for(failed)).await.unwrap().unwrap();
            let mut store = world.store();
            let task = store.create(Fields::new("tetap jalan")).unwrap();
            task_signals.send(Signal::Changed).unwrap();
            while store.task(&task).unwrap().unwrap().page_id.is_none() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            task_status.wait_for(|s| *s == Status::Synced).await.unwrap();
            assert!(failed(&lecture_status.borrow()));
            // Only the user starts it again.
            lecture_signals.send(Signal::Retry).unwrap();
            tokio::time::timeout(wait, lecture_status.wait_for(|s| *s == Status::Synced))
                .await
                .unwrap()
                .unwrap();
        } else {
            tokio::time::timeout(wait, task_status.wait_for(failed)).await.unwrap().unwrap();
            let mut store = world.lectures();
            while store.log(&id).unwrap().is_none() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            edit(&mut store, &id, note("tetap jalan"));
            lecture_signals.send(Signal::Changed).unwrap();
            tokio::time::timeout(wait, async {
                while store.pending().unwrap() > 0 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            assert!(failed(&task_status.borrow()));
        }
    }
}

#[tokio::test]
async fn a_throttled_lecture_request_does_not_delay_a_task() {
    let (world, id, mut lectures, mut engine) = pulled().await;
    edit(&mut lectures, &id, note("menunggu"));
    world.notion(|n| {
        n.faults.push(("PATCH", Fault::Refuse(429, Some(1), json!({ "code": "rate_limited" }))));
    });
    let (mut store, mut tasks) = (world.store(), world.engine());
    let start = std::time::Instant::now();
    let (result, waited) = tokio::join!(engine.push(), async {
        write_arrives(&world, 1).await;
        store.create(Fields::new("a")).unwrap();
        drain(&mut tasks, &store).await;
        start.elapsed()
    });
    result.unwrap();
    assert!(waited < Duration::from_millis(800) && start.elapsed() >= Duration::from_secs(1));
    assert_eq!(remote(&world, &id, "Catatan Singkat"), "menunggu");
}

#[tokio::test]
async fn an_idle_pull_writes_and_reports_nothing() {
    let (world, id, store, mut engine) = pulled().await;
    let reader = rusqlite::Connection::open(world.path.with_file_name("lectures.db")).unwrap();
    let version = || reader.pragma_query_value(None, "data_version", |r| r.get::<_, i64>(0)).unwrap();
    let mut changes = engine.changes();
    changes.mark_unchanged();
    let before = version();
    // Editing the body of a page moves its time stamp and nothing else.
    world.notion(|n| {
        n.minutes = 5;
        n.edit(&id, json!({}));
    });
    engine.pull().await.unwrap();
    engine.push().await.unwrap();
    assert_eq!((version(), changes.has_changed().unwrap()), (before, false));

    world.notion(|n| n.edit(&id, json!({ "Topik": text("rich_text", "Baru") })));
    engine.pull().await.unwrap();
    assert!(changes.has_changed().unwrap() && version() != before);
    assert_eq!(seen(&store, &id, "topic"), "Baru");
}

#[tokio::test]
async fn a_late_query_result_does_not_bring_back_the_old_note() {
    let mut world = World::new().await;
    world.timing.grace = Duration::from_secs(10);
    let id = lecture(&world);
    let (mut store, mut engine) = (world.lectures(), world.lecture_engine());
    engine.pull().await.unwrap();
    let old = world.notion(|n| n.pages[&id].clone());
    edit(&mut store, &id, note("baru"));
    engine.push().await.unwrap();
    world.notion(|n| n.stale.insert(id.clone(), old));
    engine.pull().await.unwrap();
    assert_eq!(seen(&store, &id, "note"), "baru");
    // A row the index hides for a moment is still there.
    world.notion(|n| n.stale.insert(id.clone(), Value::Null));
    engine.pull().await.unwrap();
    assert_eq!(seen(&store, &id, "note"), "baru");
}

#[tokio::test]
async fn read_only_and_second_engines_write_nothing() {
    let (world, id, mut store, engine) = pulled().await;
    drop(engine);
    let mut engine = world.lecture_engine_at(world.uri(), true);
    engine.pull().await.unwrap();
    edit(&mut store, &id, note("x"));
    assert!(matches!(engine.push().await, Err(SyncError::Api(ApiError::Fatal(_)))));
    assert_eq!((patches(&world).len(), store.pending().unwrap()), (0, 1));
    assert!(world.path.with_file_name("picu.lectures.lock").exists());
    let client = picu_core::Client::new(picu_core::Config::new("t".into(), "a".into(), "b".into())).unwrap();
    let second = Engine::open(&world.path.with_file_name("lectures.db"), client, world.timing.clone());
    assert!(matches!(second, Err(SyncError::AlreadyRunning)));
}

// ---- through the command layer ---------------------------------------------------------

fn call(app: &mut App, command: Value) -> Value {
    app.run(serde_json::from_value(command).unwrap()).unwrap()
}

fn row(app: &mut App) -> Value {
    let page = call(app, json!({ "cmd": "lectures", "week": 0 }));
    let days = page["days"].as_array().unwrap().iter().flat_map(|d| d["rows"].as_array().unwrap());
    page["overdue"].as_array().unwrap().iter().chain(days).next().unwrap().clone()
}

#[tokio::test]
async fn undo_follows_the_order_of_events_across_both_stores() {
    let (world, id, lectures, _engine) = pulled().await;
    let mut app = App::new(world.store());
    app.set_lectures(Some(lectures));
    let inbox = json!({ "cmd": "view", "view": { "kind": "inbox" } });
    let add = json!({ "cmd": "add", "text": "tugas", "view": { "kind": "inbox" } });
    let original = row(&mut app);

    assert_eq!(call(&mut app, json!({ "cmd": "mark_lecture", "id": id }))["status"], "Terlaksana");
    let task = call(&mut app, add)["id"].clone();
    call(&mut app, json!({ "cmd": "edit_lecture", "id": id, "note": "Lancar." }));
    call(&mut app, json!({ "cmd": "complete", "id": task }));

    let undo = |app: &mut App| call(app, json!({ "cmd": "undo" }));
    undo(&mut app);
    assert_eq!(
        (call(&mut app, inbox.clone())[0]["complete"].clone(), &row(&mut app)["note"]),
        (json!(false), &json!("Lancar."))
    );
    undo(&mut app);
    assert_eq!((&row(&mut app)["note"], &row(&mut app)["status"]), (&json!(""), &json!("Terlaksana")));
    undo(&mut app);
    assert_eq!(call(&mut app, inbox), json!([]));
    undo(&mut app);
    assert_eq!(row(&mut app), original);
    assert_eq!(undo(&mut app), Value::Null);
    // Nothing is left to send either.
    assert_eq!(world.lectures().pending().unwrap(), 0);
}

#[tokio::test]
async fn a_task_from_a_lecture_ticks_the_box_and_is_one_step_to_undo() {
    let (world, id, lectures, _engine) = pulled().await;
    let mut app = App::new(world.store());
    app.set_lectures(Some(lectures));
    let start = row(&mut app)["task"].as_str().unwrap().to_owned();
    assert_eq!(start.trim(), "Medan Senin Fiktif pertemuan 3");
    // The name of the course is no date, what is typed after it is.
    let text = format!("{start}siapkan soal besok");
    let add =
        json!({ "cmd": "add", "text": text, "ignored": [start], "view": { "kind": "inbox" }, "lecture": id });
    let added = call(&mut app, add);
    assert_eq!(added["title"], "Medan Senin Fiktif pertemuan 3 siapkan soal");
    let inbox = json!({ "cmd": "view", "view": { "kind": "inbox" } });
    assert_eq!(call(&mut app, inbox.clone())[0]["date"], json!(Local::now().date_naive() + Days::new(1)));
    assert_eq!(row(&mut app)["assignment"], true);
    call(&mut app, json!({ "cmd": "undo" }));
    assert_eq!((call(&mut app, inbox.clone()), &row(&mut app)["assignment"]), (json!([]), &json!(false)));

    // An empty task is refused, and nothing is ticked.
    let empty = json!({ "cmd": "add", "text": " ", "view": { "kind": "inbox" }, "lecture": id });
    assert!(app.run(serde_json::from_value(empty).unwrap()).is_err());
    assert_eq!(row(&mut app)["assignment"], false);
    // The lecture is gone: the task stays, and the answer says so.
    let orphan = json!({ "cmd": "add", "text": "a", "view": { "kind": "inbox" }, "lecture": "hilang" });
    assert!(call(&mut app, orphan)["warning"].is_string());
    assert_eq!(call(&mut app, inbox).as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn details_never_pass_over_lectures_that_cannot_be_read() {
    let (world, id, lectures, _engine) = pulled().await;
    let mut app = App::new(world.store());
    app.set_lectures(Some(lectures));
    call(&mut app, json!({ "cmd": "mark_lecture", "id": id }));
    let details = json!({ "cmd": "details" });
    assert!(call(&mut app, details.clone())["lectures"].get("error").is_none());
    let file = rusqlite::Connection::open(world.path.with_file_name("lectures.db")).unwrap();
    file.execute_batch("DROP TABLE conflicts").unwrap();
    let details = call(&mut app, details);
    assert!(details["lectures"]["error"].is_string());
    assert_eq!(details["problems"], json!([]));
}

#[tokio::test]
async fn without_lectures_everything_else_works() {
    let (world, id, lectures, _engine) = pulled().await;
    let mut app = App::new(world.store());
    let page = json!({ "cmd": "lectures", "week": 0 });
    assert!(app.run(serde_json::from_value(page.clone()).unwrap()).is_err());
    assert!(call(&mut app, json!({ "cmd": "details" })).get("lectures").is_none());

    app.set_lectures(Some(lectures));
    let add = |text: &str, lecture: Value| json!({ "cmd": "add", "text": text, "view": { "kind": "inbox" }, "lecture": lecture });
    call(&mut app, add("satu", Value::Null));
    call(&mut app, add("dua", json!(id)));
    call(&mut app, json!({ "cmd": "mark_lecture", "id": id }));
    app.set_lectures(None);
    // Steps on lectures are gone, those on tasks are not.
    for left in [1, 0] {
        call(&mut app, json!({ "cmd": "undo" }));
        let inbox = call(&mut app, json!({ "cmd": "view", "view": { "kind": "inbox" } }));
        assert_eq!(inbox.as_array().unwrap().len(), left);
    }
    assert_eq!(call(&mut app, json!({ "cmd": "undo" })), Value::Null);

    // A damaged file is an error of its own.
    let path = world.path.with_file_name("rusak.db");
    std::fs::write(&path, "bukan database, hanya teks yang cukup panjang untuk dibaca").unwrap();
    assert!(Lectures::open(&path).is_err());
}

#[tokio::test]
async fn reminders_of_tasks_and_lectures_come_as_one_sorted_list() {
    let world = World::new().await;
    let tomorrow = Local::now().date_naive() + Days::new(1);
    let at = |hour: u32| time(tomorrow.and_hms_opt(hour, 0, 0).unwrap().and_local_timezone(Local).unwrap());
    let ids = world.notion(|n| {
        let mut add = |start: Value, end: Value, status: Value| {
            n.add_to(
                LOGS,
                json!({ "Log": text("title", "Kuliah Fiktif"), "Status": { "select": status },
                "Tanggal": { "date": { "start": start, "end": end } } }),
            )
        };
        let planned = json!({ "name": "Terjadwal" });
        let wanted = [
            add(json!(at(8)), json!(at(10)), planned.clone()),
            add(json!(at(12)), json!(at(14)), Value::Null),
        ];
        add(json!(at(8)), json!(at(9)), json!({ "name": "Terlaksana" }));
        add(json!(at(8)), json!(at(9)), json!({ "name": "Libur" }));
        add(json!(at(8)), Value::Null, planned.clone());
        add(json!(tomorrow), Value::Null, planned.clone());
        let days = tomorrow + Days::new(1);
        add(
            json!(at(8)),
            json!(time(days.and_hms_opt(9, 0, 0).unwrap().and_local_timezone(Local).unwrap())),
            planned,
        );
        wanted
    });
    world.lecture_engine().pull().await.unwrap();
    let mut app = App::new(world.store());
    app.set_lectures(Some(world.lectures()));
    call(&mut app, json!({ "cmd": "add", "text": "Tugas besok jam 11", "view": { "kind": "inbox" } }));
    let reminders = app.agenda().unwrap().reminders;
    let found: Vec<_> = reminders.iter().map(|r| (r.title.as_str(), r.body.as_str())).collect();
    let after = "Kuliah selesai. Tulis catatannya.";
    assert_eq!(
        found,
        [("Kuliah Fiktif", after), ("Tugas", "Jatuh tempo pukul 11.00"), ("Kuliah Fiktif", after)]
    );
    assert_eq!(
        (&reminders[0].id, &reminders[2].id),
        (&format!("kuliah:{}", ids[0]), &format!("kuliah:{}", ids[1]))
    );
}

#[test]
fn commands_wake_only_the_engine_they_concern() {
    let signals = |command: Value| {
        let command: Command = serde_json::from_value(command).unwrap();
        (command.signal(), command.lecture_signal())
    };
    let changed = Some(Signal::Changed);
    assert_eq!(signals(json!({ "cmd": "lectures", "week": 0 })), (None, None));
    assert_eq!(signals(json!({ "cmd": "mark_lecture", "id": "a" })), (None, changed));
    assert_eq!(signals(json!({ "cmd": "edit_lecture", "id": "a", "note": "x" })), (None, changed));
    assert_eq!(signals(json!({ "cmd": "complete", "id": "a" })), (changed, None));
    assert_eq!(signals(json!({ "cmd": "undo" })), (changed, changed));
    assert_eq!(signals(json!({ "cmd": "retry" })), (Some(Signal::Retry), Some(Signal::Retry)));
}

#[test]
fn a_store_without_lectures_makes_no_file() {
    let dir = std::env::temp_dir().join(format!("picu-off-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(Store::open(&dir.join("picu.db")).unwrap());
    call(&mut app, json!({ "cmd": "sidebar" }));
    app.agenda().unwrap();
    assert!(!dir.join("lectures.db").exists());
    std::fs::remove_dir_all(dir).unwrap();
}
