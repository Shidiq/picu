#[allow(dead_code)]
mod fake;

use std::time::{Duration, Instant};

use chrono::{Local, TimeDelta};
use fake::{Fault, World, drain};
use picu_core::{ApiError, Due, Fields, Signal, Status, SyncError, View};
use serde_json::{Value, json};
use uuid::Uuid;

fn title(text: &str) -> Value {
    json!({ "title": [{ "text": { "content": text } }] })
}

fn today() -> chrono::NaiveDate {
    Local::now().date_naive()
}

#[tokio::test]
async fn burst_of_edits_becomes_one_create_then_minimal_updates() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = store.create(Fields::new("draf")).unwrap();
    store.edit(&id, |f| f.title = "final".into()).unwrap();
    store.edit(&id, |f| f.set_due(Some(Due::new("2027-01-01", None)))).unwrap();
    engine.push().await.unwrap();

    let page_id = store.task(&id).unwrap().unwrap().page_id.unwrap();
    world.notion(|n| {
        assert_eq!((n.count("POST /pages"), n.count("PATCH")), (1, 0));
        assert_eq!(n.title(&page_id), "final");
        let props = &n.pages[&page_id]["properties"];
        assert_eq!(props["Status"]["status"]["name"], "Backlog");
        assert_eq!(props["Client ID"]["rich_text"][0]["plain_text"], id.as_str());
    });

    store.edit(&id, Fields::complete).unwrap();
    engine.push().await.unwrap();
    world.notion(|n| {
        let (_, body) = n.log.iter().find(|(line, _)| line.starts_with("PATCH")).unwrap();
        assert_eq!(
            body,
            &json!({ "properties": { "Status": { "status": { "name": "Done" } }, "Done": { "checkbox": true } } })
        );
    });
    assert_eq!(store.pending().unwrap(), 0);
}

#[tokio::test]
async fn rate_limit_waits_as_asked_and_creates_once() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    world.notion(|n| {
        n.faults.push(("POST /pages", Fault::Refuse(429, Some(1), json!({ "code": "rate_limited" }))));
        n.faults.push(("POST /pages", Fault::Refuse(529, None, json!({}))));
    });
    store.create(Fields::new("a")).unwrap();
    let start = Instant::now();
    engine.push().await.unwrap();
    assert!(start.elapsed() >= Duration::from_secs(1));
    world.notion(|n| assert_eq!((n.pages.len(), n.count("POST /pages")), (1, 3)));
}

#[tokio::test]
async fn blocked_connection_is_not_retried() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let body = json!({ "additional_data": { "rate_limit_reason": "public_api_request_blocked" } });
    world.notion(|n| n.faults.push(("POST /pages", Fault::Refuse(429, Some(0), body))));
    store.create(Fields::new("a")).unwrap();
    store.create(Fields::new("b")).unwrap();
    assert!(matches!(engine.push().await, Err(SyncError::Api(ApiError::Fatal(_)))));
    world.notion(|n| assert_eq!(n.count("POST /pages"), 1));
    assert_eq!(store.pending().unwrap(), 2);
}

#[tokio::test]
async fn saved_despite_503_uses_the_returned_id() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    world.notion(|n| n.faults.push(("POST /pages", Fault::SaveThen503(true))));
    store.create(Fields::new("a")).unwrap();
    engine.push().await.unwrap();
    assert_eq!(store.pending().unwrap(), 0);
    world.notion(|n| assert_eq!((n.pages.len(), n.count("POST /pages")), (1, 1)));
}

#[tokio::test]
async fn lost_create_response_never_duplicates_even_when_the_index_lags() {
    for fault in [Fault::SaveThen503(false), Fault::SaveThenHang] {
        let mut world = World::new().await;
        world.timing.settle = Duration::from_secs(3600);
        let (mut store, mut engine) = (world.store(), world.engine());
        world.notion(|n| n.faults.push(("POST /pages", fault)));
        let id = store.create(Fields::new("a")).unwrap();
        assert!(matches!(engine.push().await, Err(SyncError::Api(ApiError::Uncertain { .. }))));
        store.edit(&id, |f| f.title = "b".into()).unwrap();

        // The index does not know the page yet: the first searches come back empty.
        let page_id = world.notion(|n| {
            let page_id = n.pages.keys().next().unwrap().clone();
            n.stale.insert(page_id.clone(), Value::Null);
            page_id
        });
        tokio::time::sleep(Duration::from_millis(40)).await;
        engine.push().await.unwrap();
        assert_eq!(store.pending().unwrap(), 1);
        world.notion(|n| n.stale.clear());
        drain(&mut engine, &store).await;
        world.notion(|n| {
            assert_eq!((n.pages.len(), n.count("POST /pages")), (1, 1));
            assert_eq!(n.title(&page_id), "b");
        });
    }
}

#[tokio::test]
async fn create_that_never_arrived_is_repeated_only_after_settling() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    world.notion(|n| n.faults.push(("POST /pages", Fault::Hang)));
    store.create(Fields::new("a")).unwrap();
    let start = Instant::now();
    drain(&mut engine, &store).await;
    assert!(start.elapsed() >= world.timing.settle);
    world.notion(|n| {
        assert_eq!((n.pages.len(), n.count("POST /pages")), (1, 2));
        assert!(n.count("POST /data_sources/11111111") >= 3, "must search several times first");
    });
}

#[tokio::test]
async fn offline_changes_wait_and_arrive_later() {
    let world = World::new().await;
    let mut store = world.store();
    let mut offline = world.engine_at("http://127.0.0.1:1".into());
    let id = store.create(Fields::new("a")).unwrap();
    assert!(matches!(offline.push().await, Err(SyncError::Api(ApiError::Offline))));
    store.edit(&id, |f| f.title = "b".into()).unwrap();
    assert_eq!(store.view(&View::Inbox, today()).unwrap()[0].fields.title, "b");
    drop(offline);
    let mut engine = world.engine();
    engine.push().await.unwrap();
    world.notion(|n| {
        assert_eq!(n.pages.len(), 1);
        assert_eq!(n.title(n.pages.keys().next().unwrap()), "b");
    });
}

#[tokio::test]
async fn killed_at_random_moments_still_creates_exactly_one_page_per_task() {
    let mut world = World::new().await;
    world.timing.settle = Duration::from_millis(50);
    world.notion(|n| n.latency = Duration::from_millis(3));
    let mut store = world.store();
    for i in 0..100 {
        store.create(Fields::new(&format!("task {i}"))).unwrap();
    }
    let mut kills = 0;
    while store.pending().unwrap() > 0 {
        // Dropping the engine mid-request leaves exactly what a dead process leaves: the database file.
        let life = Duration::from_micros(1_000 + u64::from(Uuid::new_v4().as_fields().1) % 40_000);
        let mut engine = world.engine();
        kills += u32::from(tokio::time::timeout(life, engine.push()).await.is_err());
        drop(engine);
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(kills >= 10, "only {kills} kills");
    world.notion(|n| {
        let mut titles: Vec<String> = n.pages.keys().map(|id| n.title(id)).collect();
        titles.sort();
        titles.dedup();
        assert_eq!((n.pages.len(), titles.len()), (100, 100));
    });
}

#[tokio::test]
async fn conflicts_merge_per_property_and_log_the_overwritten_value() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let page_id = world.notion(|n| n.add(json!({ "Nama Task": title("asli") })));
    engine.pull().await.unwrap();
    for via_pull in [true, false] {
        let (ours, theirs) = (format!("lokal {via_pull}"), format!("notion {via_pull}"));
        store.edit(&page_id, |f| f.title = ours.clone()).unwrap();
        world.notion(|n| {
            let priority = if via_pull { "Tinggi" } else { "Rendah" };
            n.edit(
                &page_id,
                json!({ "Nama Task": title(&theirs), "Prioritas": { "select": { "name": priority } } }),
            );
        });
        if via_pull {
            engine.pull().await.unwrap();
            assert_eq!(store.task(&page_id).unwrap().unwrap().fields.title, ours);
        }
        engine.push().await.unwrap();

        let task = store.task(&page_id).unwrap().unwrap();
        assert_eq!(task.fields.title, ours);
        assert_eq!(task.fields.priority.as_deref(), Some(if via_pull { "Tinggi" } else { "Rendah" }));
        world.notion(|n| assert_eq!(n.title(&page_id), ours));
        let log = store.conflicts().unwrap();
        assert_eq!(log.len(), if via_pull { 1 } else { 2 });
        assert_eq!((&log[0].kept, &log[0].overwritten), (&json!(ours), &json!(theirs)));
    }
}

#[tokio::test]
async fn update_saved_despite_503_is_verified_not_repeated() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = store.create(Fields::new("a")).unwrap();
    engine.push().await.unwrap();
    world.notion(|n| n.faults.push(("PATCH", Fault::SaveThen503(false))));
    store.edit(&id, |f| f.title = "b".into()).unwrap();
    assert!(engine.push().await.is_err());
    store.edit(&id, |f| f.title = "c".into()).unwrap();
    drain(&mut engine, &store).await;
    world.notion(|n| {
        assert_eq!(n.count("PATCH"), 2, "b once, c once");
        assert_eq!(n.title(n.pages.keys().next().unwrap()), "c");
    });
    assert_eq!(store.conflicts().unwrap(), [], "our own write is not a conflict");
}

#[tokio::test]
async fn edit_while_the_create_is_in_flight_is_kept() {
    let world = World::new().await;
    world.notion(|n| n.latency = Duration::from_millis(60));
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = store.create(Fields::new("a")).unwrap();
    let (pushed, ()) = tokio::join!(engine.push(), async {
        while world.notion(|n| n.count("POST /pages")) == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        store.edit(&id, |f| f.title = "b".into()).unwrap();
    });
    pushed.unwrap();
    assert_eq!(store.task(&id).unwrap().unwrap().fields.title, "b");
    world.notion(|n| {
        assert_eq!((n.pages.len(), n.count("PATCH")), (1, 1));
        assert_eq!(n.title(n.pages.keys().next().unwrap()), "b");
    });
}

#[tokio::test]
async fn pagination_reads_everything_and_truncated_results_change_nothing() {
    let world = World::new().await;
    let (store, mut engine) = (world.store(), world.engine());
    world.notion(|n| {
        n.page_size = 3;
        for i in 0..20 {
            n.add(json!({ "Nama Task": title(&format!("t{i}")) }));
        }
    });
    engine.pull().await.unwrap();
    engine.pull().await.unwrap();
    assert_eq!(store.view(&View::Inbox, today()).unwrap().len(), 20);

    world.notion(|n| {
        for page in n.pages.values_mut() {
            page["in_trash"] = true.into();
        }
        n.incomplete = true;
    });
    assert!(engine.reconcile().await.is_err());
    world.notion(|n| {
        n.incomplete = false;
        n.faults.push(("POST /data_sources/11111111", Fault::Refuse(503, None, json!({}))));
    });
    assert!(engine.reconcile().await.is_err());
    assert_eq!(store.view(&View::Inbox, today()).unwrap().len(), 20);
    engine.reconcile().await.unwrap();
    assert_eq!(store.view(&View::Inbox, today()).unwrap().len(), 0);
}

#[tokio::test]
async fn reconcile_hides_only_what_is_confirmed_gone() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let ids: Vec<String> = world.notion(|n| {
        ["trash", "arsip", "pindah", "hilang", "indeks telat", "selesai", "diedit"]
            .map(|t| n.add(json!({ "Nama Task": title(t) })))
            .to_vec()
    });
    engine.pull().await.unwrap();
    store.edit(&ids[6], |f| f.title = "diedit lokal".into()).unwrap();
    world.notion(|n| {
        n.pages.get_mut(&ids[0]).unwrap()["in_trash"] = true.into();
        n.pages.get_mut(&ids[1]).unwrap()["is_archived"] = true.into();
        n.pages.get_mut(&ids[2]).unwrap()["parent"]["data_source_id"] = "elsewhere".into();
        n.pages.remove(&ids[3]);
        n.stale.insert(ids[4].clone(), Value::Null);
        n.edit(&ids[5], json!({ "Status": { "status": { "name": "Done" } }, "Done": { "checkbox": true } }));
        n.pages.get_mut(&ids[6]).unwrap()["in_trash"] = true.into();
    });
    engine.reconcile().await.unwrap();
    let titles = |view| -> Vec<String> {
        store.view(&view, today()).unwrap().into_iter().map(|t| t.fields.title).collect()
    };
    let mut inbox = titles(View::Inbox);
    inbox.sort();
    assert_eq!(inbox, ["diedit lokal", "indeks telat"], "an unsent change is never hidden");
    assert_eq!(titles(View::Completed), ["selesai"]);

    engine.push().await.unwrap();
    assert_eq!(store.problems().unwrap().len(), 1);
    assert!(matches!(&*engine.status().borrow(), Status::Failed { count: 1, .. }));

    // Restored in Notion: visible again.
    world.notion(|n| n.pages.get_mut(&ids[0]).unwrap()["in_trash"] = false.into());
    engine.reconcile().await.unwrap();
    assert!(store.view(&View::Inbox, today()).unwrap().iter().any(|t| t.id == ids[0]));
}

#[tokio::test]
async fn stale_query_results_do_not_undo_our_own_write() {
    let mut world = World::new().await;
    world.timing.grace = Duration::from_secs(3600);
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = world.notion(|n| n.add(json!({ "Nama Task": title("lama") })));
    engine.pull().await.unwrap();
    let old = world.notion(|n| n.pages[&id].clone());
    store.edit(&id, |f| f.title = "baru".into()).unwrap();
    engine.push().await.unwrap();
    world.notion(|n| n.stale.insert(id.clone(), old));
    engine.pull().await.unwrap();
    assert_eq!(store.task(&id).unwrap().unwrap().fields.title, "baru");

    // A real edit made in that window arrives with a later pull.
    world.notion(|n| {
        n.stale.clear();
        n.edit(&id, json!({ "Nama Task": title("dari notion") }));
    });
    engine.pull().await.unwrap();
    assert_eq!(store.task(&id).unwrap().unwrap().fields.title, "baru");
    drop(engine);
    world.timing.grace = Duration::ZERO;
    world.engine().pull().await.unwrap();
    assert_eq!(store.task(&id).unwrap().unwrap().fields.title, "dari notion");
}

#[tokio::test]
async fn refused_change_is_visible_blocks_nothing_else_and_recovers_when_edited() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let refused = json!({ "code": "validation_error", "message": "nope" });
    world.notion(|n| n.faults.push(("POST /pages", Fault::Refuse(400, None, refused))));
    let bad = store.create(Fields::new("ditolak")).unwrap();
    store.create(Fields::new("lancar")).unwrap();
    let mut odd = Fields::new("opsi asing");
    odd.priority = Some("Mendesak".into());
    store.create(odd).unwrap();
    engine.push().await.unwrap();

    let problems = store.problems().unwrap();
    assert_eq!(problems.len(), 2);
    assert!(problems[0].reason.contains("nope") && problems[1].reason.contains("Mendesak"));
    world.notion(|n| assert_eq!(n.pages.len(), 1, "an unknown option must not reach Notion"));

    store.edit(&bad, |f| f.title = "diperbaiki".into()).unwrap();
    engine.push().await.unwrap();
    assert_eq!(store.problems().unwrap().len(), 1);
    world.notion(|n| assert_eq!(n.pages.len(), 2));
}

#[tokio::test]
async fn discarding_a_new_task_forgets_it_or_trashes_its_page() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let unsent = store.create(Fields::new("a")).unwrap();
    store.discard_created(&unsent).unwrap();
    engine.push().await.unwrap();
    world.notion(|n| assert_eq!(n.count("POST /pages"), 0));

    // Withdrawn while the outcome of its create is still unknown.
    world.notion(|n| n.faults.push(("POST /pages", Fault::SaveThen503(false))));
    let sent = store.create(Fields::new("b")).unwrap();
    assert!(engine.push().await.is_err());
    store.discard_created(&sent).unwrap();
    engine.pull().await.unwrap();
    assert_eq!(store.view(&View::Inbox, today()).unwrap(), []);
    drain(&mut engine, &store).await;
    world.notion(|n| {
        assert_eq!(n.pages.len(), 1);
        assert!(n.pages.values().all(|p| p["in_trash"] == true));
    });
    engine.reconcile().await.unwrap();
    assert_eq!(store.view(&View::Inbox, today()).unwrap(), []);

    let foreign = world.notion(|n| n.add(json!({ "Nama Task": title("milik notion") })));
    engine.pull().await.unwrap();
    assert!(store.discard_created(&foreign).is_err());
}

#[tokio::test]
async fn a_task_taken_back_before_its_create_arrived_is_not_sent_again() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    world.notion(|n| n.faults.push(("POST /pages", Fault::Hang)));
    let id = store.create(Fields::new("a")).unwrap();
    assert!(engine.push().await.is_err());
    store.discard_created(&id).unwrap();
    drain(&mut engine, &store).await;
    assert_eq!(store.task(&id).unwrap(), None);
    world.notion(|n| assert_eq!((n.pages.len(), n.count("POST /pages")), (0, 1)));
}

#[tokio::test]
async fn taking_a_task_back_while_its_page_is_being_read_is_no_error() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = store.create(Fields::new("a")).unwrap();
    engine.push().await.unwrap();
    store.edit(&id, |f| f.title = "b".into()).unwrap();
    world.notion(|n| n.latency = Duration::from_millis(60));
    let (pushed, ()) = tokio::join!(engine.push(), async {
        while world.notion(|n| n.count("GET /pages")) == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        store.discard_created(&id).unwrap();
    });
    pushed.unwrap();
    assert_eq!(store.pending().unwrap(), 0);
    world.notion(|n| assert!(n.pages.values().all(|p| p["in_trash"] == true)));
}

#[tokio::test]
async fn a_pull_that_brings_nothing_new_reports_no_change() {
    let world = World::new().await;
    let (store, mut engine) = (world.store(), world.engine());
    let id = world.notion(|n| n.add(json!({ "Nama Task": title("a") })));
    let mut changes = engine.changes();
    engine.pull().await.unwrap();
    engine.reconcile().await.unwrap();
    assert!(changes.has_changed().unwrap());
    changes.mark_unchanged();

    engine.pull().await.unwrap();
    engine.reconcile().await.unwrap();
    assert!(!changes.has_changed().unwrap());

    // The same minute, so only the values tell.
    world.notion(|n| n.edit(&id, json!({ "Nama Task": title("b") })));
    engine.pull().await.unwrap();
    assert!(changes.has_changed().unwrap());
    assert_eq!(store.task(&id).unwrap().unwrap().fields.title, "b");
}

#[tokio::test]
async fn unknown_status_stays_visible_and_ranges_survive() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = world.notion(|n| {
        n.add(json!({
            "Nama Task": title("aneh"),
            "Status": { "status": { "name": "Opsi Baru" } },
            "Prioritas": { "select": { "name": "Super" } },
            "Due Date": { "date": { "start": "2027-01-01T14:00:00.000+07:00", "end": "2027-01-01T15:00:00.000+07:00" } },
        }))
    });
    engine.pull().await.unwrap();
    let task = &store.view(&View::Inbox, today()).unwrap()[0];
    assert_eq!(task.fields.status.as_deref(), Some("Opsi Baru"));
    store.edit(&id, |f| f.title = "tetap".into()).unwrap();
    engine.push().await.unwrap();
    world.notion(|n| {
        assert_eq!(n.pages[&id]["properties"]["Due Date"]["date"]["end"], "2027-01-01T15:00:00.000+07:00");
        assert_eq!(n.pages[&id]["properties"]["Prioritas"]["select"]["name"], "Super");
    });
}

#[tokio::test]
async fn run_loop_pushes_on_signal_and_pulls_on_focus() {
    let world = World::new().await;
    let mut store = world.store();
    let engine = world.engine();
    let mut status = engine.status();
    let (signals, rx) = tokio::sync::mpsc::unbounded_channel();
    let ui = async {
        let id = store.create(Fields::new("a")).unwrap();
        signals.send(Signal::Changed).unwrap();
        status.wait_for(|s| matches!(s, Status::Pending { .. })).await.unwrap();
        status.wait_for(|s| *s == Status::Synced).await.unwrap();
        let page_id = store.task(&id).unwrap().unwrap().page_id.unwrap();
        world.notion(|n| n.edit(&page_id, json!({ "Nama Task": title("dari notion") })));
        tokio::time::sleep(Duration::from_millis(50)).await;
        signals.send(Signal::Focused).unwrap();
        while store.task(&id).unwrap().unwrap().fields.title != "dari notion" {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        world.notion(|n| n.faults.push(("POST /pages", Fault::Refuse(401, None, json!({})))));
        store.create(Fields::new("b")).unwrap();
        signals.send(Signal::Changed).unwrap();
        status.wait_for(|s| matches!(s, Status::Failed { .. })).await.unwrap();
        signals.send(Signal::Retry).unwrap();
        status.wait_for(|s| *s == Status::Synced).await.unwrap();
        drop(signals);
    };
    tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(engine.run(rx), ui) }).await.unwrap();
    world.notion(|n| assert_eq!(n.pages.len(), 2));
}

#[tokio::test]
async fn every_refresh_is_answered_also_without_news_and_after_a_failure() {
    let world = World::new().await;
    let engine = world.engine();
    let mut refreshed = engine.refreshed();
    let (signals, rx) = tokio::sync::mpsc::unbounded_channel();
    let ui = async {
        // Nothing in Notion, so neither the status nor the changes move.
        signals.send(Signal::Focused).unwrap();
        refreshed.changed().await.unwrap();
        assert_eq!(*refreshed.borrow_and_update(), None);

        world.notion(|n| n.faults.push(("POST /data_sources", Fault::Refuse(401, None, json!({})))));
        signals.send(Signal::Focused).unwrap();
        refreshed.changed().await.unwrap();
        assert!(refreshed.borrow_and_update().is_some());

        // The engine now waits for a retry, but whoever asks still hears why.
        signals.send(Signal::Focused).unwrap();
        refreshed.changed().await.unwrap();
        assert!(refreshed.borrow_and_update().is_some());
        drop(signals);
    };
    tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(engine.run(rx), ui) }).await.unwrap();
}

#[tokio::test]
async fn only_one_engine_may_use_a_database() {
    let world = World::new().await;
    let _engine = world.engine();
    let second = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| world.engine()));
    assert!(second.is_err());
}

#[tokio::test]
async fn views_select_and_order_tasks() {
    let world = World::new().await;
    let mut store = world.store();
    let day = |offset| Some(Due::on(today() + TimeDelta::days(offset)));
    let mut add = |name: &str, due: Option<Due>, status: Option<&str>| {
        let mut f = Fields::new(name);
        f.due = due;
        f.status = status.map(String::from);
        store.create(f).unwrap()
    };
    add("besok", day(1), None);
    add("hari ini", day(0), None);
    add("telat", day(-3), None);
    add("minggu depan", day(7), None);
    add("terlalu jauh", day(8), None);
    add("tunggu", None, Some("Waiting for"));
    add("delegasi", day(0), Some("Delegate"));
    let done = add("Selesai", None, None);
    store.edit(&done, Fields::complete).unwrap();
    let mut in_project = Fields::new("berproyek");
    in_project.projects = vec!["p".into()];
    store.create(in_project).unwrap();

    let titles = |view: View| -> Vec<String> {
        store.view(&view, today()).unwrap().into_iter().map(|t| t.fields.title).collect()
    };
    assert_eq!(titles(View::Today), ["telat", "hari ini"]);
    assert_eq!(titles(View::Upcoming), ["besok", "minggu depan"]);
    assert_eq!(titles(View::Waiting), ["tunggu"]);
    assert_eq!(titles(View::Inbox).len(), 6);
    let mut all = titles(View::All);
    assert_eq!(all[..5], ["telat", "hari ini", "besok", "minggu depan", "terlalu jauh"]);
    all[5..].sort();
    assert_eq!(all[5..], ["berproyek", "tunggu"]);
    assert_eq!(store.counts(today()).unwrap().all, 7);
    assert_eq!(titles(View::Search("SELE".into())), ["Selesai"]);
    let mut completed = titles(View::Completed);
    completed.sort();
    assert_eq!(completed, ["Selesai", "delegasi"]);
}

#[tokio::test]
async fn a_running_range_is_in_today_and_ordered_by_its_deadline() {
    let world = World::new().await;
    let mut store = world.store();
    let day = |offset| today() + TimeDelta::days(offset);
    for (name, from, to) in
        [("berjalan", -2, Some(5)), ("lewat", -9, Some(-1)), ("hari ini", 0, None), ("nanti", 3, Some(4))]
    {
        let mut fields = Fields::new(name);
        fields.set_due(Some(Due::days(day(from), to.map(day))));
        store.create(fields).unwrap();
    }
    let titles = |view: View| -> Vec<String> {
        store.view(&view, today()).unwrap().into_iter().map(|t| t.fields.title).collect()
    };
    assert_eq!(titles(View::Today), ["lewat", "hari ini", "berjalan"]);
    assert_eq!(titles(View::Upcoming), ["nanti"]);
    assert_eq!(titles(View::All), ["lewat", "hari ini", "nanti", "berjalan"]);
}

#[tokio::test]
async fn a_range_made_here_reaches_notion_and_so_does_its_end() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = store.create(Fields::new("a")).unwrap();
    let range = Due::new("2099-01-01", Some("2099-01-22"));
    store.edit(&id, |f| f.set_due(Some(range.clone()))).unwrap();
    drain(&mut engine, &store).await;
    let page_id = store.task(&id).unwrap().unwrap().page_id.unwrap();
    let date = || world.notion(|n| n.pages[&page_id]["properties"]["Due Date"]["date"].clone());
    assert_eq!((&date()["start"], &date()["end"]), (&json!("2099-01-01"), &json!("2099-01-22")));
    engine.pull().await.unwrap();
    assert_eq!(store.task(&id).unwrap().unwrap().fields.due, Some(range));

    store.edit(&id, |f| f.reschedule("2099-02-01".parse().ok(), None)).unwrap();
    drain(&mut engine, &store).await;
    assert_eq!((&date()["start"], &date()["end"]), (&json!("2099-02-01"), &Value::Null));
}

#[tokio::test]
async fn a_repeating_range_moves_as_a_whole_and_can_be_taken_back() {
    let world = World::new().await;
    let mut store = world.store();
    let mut fields = Fields::new("rutin");
    fields.recurrence = "FREQ=MONTHLY".into();
    fields.set_due(Some(Due::new("2099-01-01", Some("2099-01-22"))));
    let id = store.create(fields).unwrap();
    let undo = store.edit(&id, Fields::complete).unwrap();
    let next = store.next_of(&id).unwrap().unwrap();
    assert_eq!(next.fields.due, Some(Due::new("2099-02-01", Some("2099-02-22"))));
    store.apply(&[(id, undo)]).unwrap();
    assert_eq!(store.view(&View::Inbox, today()).unwrap().len(), 1);
}

#[tokio::test]
async fn edit_recovers_an_update_that_failed_after_an_uncertain_send() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = store.create(Fields::new("a")).unwrap();
    engine.push().await.unwrap();
    let page_id = store.task(&id).unwrap().unwrap().page_id.unwrap();
    store.edit(&id, |f| f.title = "b".into()).unwrap();
    world.notion(|n| n.faults.push(("PATCH", Fault::Hang)));
    assert!(engine.push().await.is_err());
    store.edit(&id, |f| f.note = "catatan".into()).unwrap();
    let trash = |on: bool| world.notion(|n| n.pages.get_mut(&page_id).unwrap()["in_trash"] = on.into());
    trash(true);
    tokio::time::sleep(Duration::from_millis(40)).await;
    engine.push().await.unwrap();
    assert_eq!(store.problems().unwrap().len(), 1);

    trash(false);
    store.edit(&id, |f| f.title = "c".into()).unwrap();
    engine.push().await.unwrap();
    assert_eq!(store.pending().unwrap(), 0);
    world.notion(|n| {
        assert_eq!(n.title(&page_id), "c");
        assert_eq!(n.pages[&page_id]["properties"]["Catatan"]["rich_text"][0]["plain_text"], "catatan");
    });
}

#[tokio::test]
async fn refused_changes_can_be_given_up() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let id = world.notion(|n| n.add(json!({ "Nama Task": title("asli") })));
    engine.pull().await.unwrap();
    store.edit(&id, |f| f.priority = Some("Mendesak".into())).unwrap();
    let mut odd = Fields::new("baru");
    odd.priority = Some("Mendesak".into());
    let new = store.create(odd).unwrap();
    engine.push().await.unwrap();
    assert_eq!(store.problems().unwrap().len(), 2);
    store.drop_failed(&id).unwrap();
    store.drop_failed(&new).unwrap();
    assert_eq!((store.pending().unwrap(), store.problems().unwrap().len()), (0, 0));
    assert_eq!(store.task(&id).unwrap().unwrap().fields.priority, None);
    assert_eq!(store.task(&new).unwrap(), None);
}

fn repeating(rule: &str, due: &str) -> Value {
    json!({
        "Nama Task": title("rutin"),
        "Due Date": { "date": { "start": due, "end": null } },
        "Recurrence": { "rich_text": [{ "text": { "content": rule } }] },
    })
}

#[tokio::test]
async fn completing_a_repeating_task_in_notion_creates_the_next_page_once() {
    let world = World::new().await;
    let (store, mut engine) = (world.store(), world.engine());
    let done = |done: bool| json!({ "Done": { "checkbox": done } });
    let page = world.notion(|n| {
        // Finished before this database knew it: history, not a completion to react to.
        let old = n.add(repeating("FREQ=WEEKLY", "2099-01-05"));
        n.edit(&old, done(true));
        n.add(repeating("FREQ=WEEKLY", "2099-01-05"))
    });
    engine.pull().await.unwrap();
    assert_eq!(store.pending().unwrap(), 0);

    // Reopening in Notion trashes nothing on our own initiative, and no second page follows.
    for state in [true, true, false, true] {
        world.notion(|n| n.edit(&page, done(state)));
        engine.pull().await.unwrap();
        engine.push().await.unwrap();
        world.notion(|n| assert_eq!((n.pages.len(), n.count("POST /pages")), (3, 1)));
    }
    let next = store.next_of(&page).unwrap().unwrap();
    assert_eq!(next.fields.due, Some(Due::new("2099-01-12", None)));
}

#[tokio::test]
async fn a_restored_database_does_not_repeat_the_series() {
    let world = World::new().await;
    let page = world.notion(|n| n.add(repeating("FREQ=WEEKLY", "2099-01-05")));
    world.engine().pull().await.unwrap();
    let backup = world.path.with_extension("backup");
    let conn = rusqlite::Connection::open(&world.path).unwrap();
    conn.execute("VACUUM INTO ?1", [backup.to_str().unwrap()]).unwrap();
    drop(conn);

    let (mut store, mut engine) = (world.store(), world.engine());
    store.edit(&page, Fields::complete).unwrap();
    engine.push().await.unwrap();
    drop((store, engine));

    // The old copy still thinks the task is active, and learns about both pages in one pull.
    std::fs::rename(&backup, &world.path).unwrap();
    let (store, mut engine) = (world.store(), world.engine());
    engine.pull().await.unwrap();
    engine.push().await.unwrap();
    assert_eq!(store.pending().unwrap(), 0);
    world.notion(|n| assert_eq!((n.pages.len(), n.count("POST /pages")), (2, 1)));
    assert_eq!(store.view(&View::Inbox, today()).unwrap().len(), 1);
}

#[tokio::test]
async fn two_devices_make_one_next_task() {
    let world = World::new().await;
    let (mac, mut mac_engine) = (world.store(), world.engine());
    let (mut ipad, mut ipad_engine) = world.device("ipad.db");
    ipad.follow().unwrap();
    let page = world.notion(|n| n.add(repeating("FREQ=WEEKLY", "2099-01-05")));
    mac_engine.pull().await.unwrap();
    ipad_engine.pull().await.unwrap();

    // Done on the iPad. Nothing follows until the Mac has seen it.
    let id = ipad.view(&View::Inbox, today()).unwrap()[0].id.clone();
    ipad.edit(&id, Fields::complete).unwrap();
    drain(&mut ipad_engine, &ipad).await;
    assert_eq!((ipad.next_of(&id).unwrap(), world.notion(|n| n.pages.len())), (None, 1));
    mac_engine.pull().await.unwrap();
    drain(&mut mac_engine, &mac).await;
    ipad_engine.pull().await.unwrap();
    assert_eq!(world.notion(|n| n.pages.len()), 2);

    // Done in Notion, seen by both before either has sent anything.
    let next = mac.next_of(&page).unwrap().unwrap().page_id.unwrap();
    world.notion(|n| n.edit(&next, json!({ "Done": { "checkbox": true } })));
    ipad_engine.pull().await.unwrap();
    mac_engine.pull().await.unwrap();
    drain(&mut ipad_engine, &ipad).await;
    drain(&mut mac_engine, &mac).await;
    ipad_engine.pull().await.unwrap();
    assert_eq!(world.notion(|n| n.pages.len()), 3);
    let active = ipad.view(&View::Inbox, today()).unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].fields.due, Some(Due::new("2099-01-19", None)));
}

#[tokio::test]
async fn a_series_begun_and_done_elsewhere_goes_on() {
    let world = World::new().await;
    let (mac, mut mac_engine) = (world.store(), world.engine());
    let (mut ipad, mut ipad_engine) = world.device("ipad.db");
    ipad.follow().unwrap();
    world.notion(|n| n.add(json!({ "Nama Task": title("lama") })));
    mac_engine.pull().await.unwrap();

    // The Mac sleeps from before the task exists until after it is done.
    let mut fields = Fields::new("rutin");
    fields.recurrence = "FREQ=WEEKLY".into();
    fields.set_due(Some(Due::new("2099-01-05", None)));
    let id = ipad.create(fields).unwrap();
    drain(&mut ipad_engine, &ipad).await;
    ipad.edit(&id, Fields::complete).unwrap();
    drain(&mut ipad_engine, &ipad).await;
    for _ in 0..2 {
        mac_engine.pull().await.unwrap();
        drain(&mut mac_engine, &mac).await;
    }
    assert_eq!(world.notion(|n| n.pages.len()), 3);

    // A copy made in Notion of the finished task is no second completion.
    world.notion(|n| {
        let copy = n.pages.values().find(|p| p.to_string().contains(&id)).unwrap()["properties"].clone();
        n.add(copy)
    });
    mac_engine.pull().await.unwrap();
    drain(&mut mac_engine, &mac).await;
    assert_eq!(world.notion(|n| n.pages.len()), 4);

    // For a new database all of it is history.
    let (fresh, mut fresh_engine) = world.device("fresh.db");
    fresh_engine.pull().await.unwrap();
    assert_eq!(fresh.pending().unwrap(), 0);
}

#[tokio::test]
async fn undoing_a_completion_trashes_only_the_next_page_and_it_can_come_back() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let mut fields = Fields::new("rutin");
    fields.recurrence = "FREQ=DAILY".into();
    fields.set_due(Some(Due::new("2099-01-05", None)));
    let id = store.create(fields).unwrap();
    let undo = store.edit(&id, Fields::complete).unwrap();
    drain(&mut engine, &store).await;
    let first = store.next_of(&id).unwrap().unwrap();
    let pages =
        || world.notion(|n| (n.pages.len(), n.pages.values().filter(|p| p["in_trash"] == true).count()));
    assert_eq!(pages(), (2, 0));

    store.apply(&[(id.clone(), undo)]).unwrap();
    drain(&mut engine, &store).await;
    assert_eq!(pages(), (2, 1));
    assert_eq!(store.view(&View::Inbox, today()).unwrap().len(), 1);

    store.edit(&id, Fields::complete).unwrap();
    drain(&mut engine, &store).await;
    let second = store.next_of(&id).unwrap().unwrap();
    assert!(second.id != first.id && second.fields == first.fields);
    assert_eq!(pages(), (3, 1));
}

#[tokio::test]
async fn read_only_pulls_but_never_writes() {
    let world = World::new().await;
    let page_id = world.notion(|n| n.add(json!({ "Nama Task": title("dari Notion") })));
    let (mut store, mut engine) = (world.store(), world.read_only_engine());
    engine.pull().await.unwrap();
    engine.reconcile().await.unwrap();
    let task = store.view(&View::Inbox, today()).unwrap().remove(0);
    assert_eq!(task.page_id.as_deref(), Some(page_id.as_str()));

    let created = store.create(Fields::new("lokal")).unwrap();
    assert!(matches!(engine.push().await, Err(SyncError::Api(ApiError::Fatal(_)))));
    store.discard_created(&created).unwrap();
    store.edit(&task.id, |f| f.title = "diubah".into()).unwrap();
    assert!(matches!(engine.push().await, Err(SyncError::Api(ApiError::Fatal(_)))));
    world.notion(|n| {
        assert_eq!((n.count("POST /pages"), n.count("PATCH"), n.pages.len()), (0, 0, 1));
        assert_eq!(n.title(&page_id), "dari Notion");
    });
}

#[tokio::test]
async fn subtasks_wait_for_their_parent_and_link_to_its_page() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let step = |title: &str, parent: &str| Fields { parent: Some(parent.into()), ..Fields::new(title) };
    let refused = json!({ "code": "validation_error", "message": "nope" });
    world.notion(|n| n.faults.push(("POST /pages", Fault::Refuse(400, None, refused))));
    let parent = store.create(Fields::new("induk")).unwrap();
    let child = store.create(step("anak", &parent)).unwrap();
    engine.push().await.unwrap();
    world.notion(|n| assert_eq!((n.pages.len(), n.count("POST /pages")), (0, 1)));

    store.retry_failed().unwrap();
    drain(&mut engine, &store).await;
    let page = store.task(&parent).unwrap().unwrap().page_id.unwrap();
    let child = store.task(&child).unwrap().unwrap();
    assert_eq!(child.fields.parent.as_ref(), Some(&page));
    world.notion(|n| {
        let relation = &n.pages[&child.page_id.unwrap()]["properties"]["Parent task"]["relation"];
        assert_eq!(relation, &json!([{ "id": page }]));
    });

    // Set in Notion.
    let foreign = world.notion(|n| {
        n.add(json!({ "Nama Task": title("dari notion"), "Parent task": { "relation": [{ "id": page }] } }))
    });
    engine.pull().await.unwrap();
    assert_eq!(store.task(&foreign).unwrap().unwrap().fields.parent.as_ref(), Some(&page));

    // The parent is gone: the task still arrives, without the link.
    world.notion(|n| n.pages.get_mut(&page).unwrap()["in_trash"] = true.into());
    for gone in [page.as_str(), "tidak-pernah-ada"] {
        let orphan = store.create(step("yatim", gone)).unwrap();
        drain(&mut engine, &store).await;
        let orphan = store.task(&orphan).unwrap().unwrap();
        assert!(orphan.page_id.is_some() && orphan.fields.parent.is_none());
    }
}

#[tokio::test]
async fn an_existing_task_can_change_its_parent() {
    let world = World::new().await;
    let (mut store, mut engine) = (world.store(), world.engine());
    let child = store.create(Fields::new("anak")).unwrap();
    engine.push().await.unwrap();
    let page_of = |store: &picu_core::Store, id: &str| store.task(id).unwrap().unwrap().page_id.unwrap();
    let child_page = page_of(&store, &child);
    let relation = |world: &World| {
        world.notion(|n| n.pages[&child_page]["properties"]["Parent task"]["relation"].clone())
    };

    // The new parent was never sent, and the first answer to the link gets lost.
    let parent = store.create(Fields::new("induk")).unwrap();
    store.edit(&child, |f| f.parent = Some(parent.clone())).unwrap();
    world.notion(|n| n.faults.push(("PATCH", Fault::SaveThen503(false))));
    drain(&mut engine, &store).await;
    let parent_page = page_of(&store, &parent);
    assert_eq!(relation(&world), json!([{ "id": parent_page }]));
    assert_eq!(store.task(&child).unwrap().unwrap().fields.parent, Some(parent_page.clone()));
    assert_eq!(store.conflicts().unwrap(), []);

    // Another parent that is gone: the old link stays, the rest of the edit arrives.
    store
        .edit(&child, |f| {
            f.parent = Some("tidak-pernah-ada".into());
            f.title = "baru".into();
        })
        .unwrap();
    drain(&mut engine, &store).await;
    assert_eq!(relation(&world), json!([{ "id": parent_page }]));
    let task = store.task(&child).unwrap().unwrap();
    assert_eq!((task.fields.title.as_str(), task.fields.parent), ("baru", Some(parent_page)));

    store.edit(&child, |f| f.parent = None).unwrap();
    drain(&mut engine, &store).await;
    assert_eq!(relation(&world), json!([]));
}
