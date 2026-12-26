#[allow(dead_code)]
mod fake;
#[path = "fake/todoist.rs"]
mod fake_todoist;

use std::time::Duration;

use chrono::{Days, Local, NaiveDate, NaiveTime};
use fake::{World, drain};
use fake_todoist::{Fault, PROJECT, State, Todoist};
use picu_core::{Due, Fields, Mirror, MirrorError, Signal, Status, Store, View};
use serde_json::{Value, json};

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn day(offset: u64) -> NaiveDate {
    today() + Days::new(offset)
}

fn due(title: &str, date: NaiveDate) -> Fields {
    let mut fields = Fields::new(title);
    fields.set_due(Some(Due::on(date)));
    fields
}

struct Setup {
    world: World,
    todoist: Todoist,
}

impl Setup {
    async fn new() -> Self {
        Setup { world: World::new().await, todoist: Todoist::new().await }
    }

    fn open(&self) -> (Store, Mirror) {
        (self.world.store(), self.todoist.mirror(&self.world.path))
    }

    fn state<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        self.todoist.state(f)
    }

    async fn until(&self, done: impl Fn(&State) -> bool) {
        while !self.state(|t| done(t)) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn sql(&self, sql: &str) {
        rusqlite::Connection::open(&self.world.path).unwrap().execute_batch(sql).unwrap();
    }

    fn number(&self, sql: &str) -> i64 {
        rusqlite::Connection::open(&self.world.path).unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

fn active(store: &Store, id: &str) -> bool {
    !store.task(id).unwrap().unwrap().complete
}

#[tokio::test]
async fn today_is_mirrored_with_all_its_fields() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let mut full = due("lengkap", today());
    full.note = "catatan & \"kutip\" + 100%".into();
    full.priority = Some("Tinggi".into());
    full.recurrence = "FREQ=DAILY".into();
    full.set_due(Some(Due::at(today(), NaiveTime::from_hms_opt(14, 30, 0))));
    let parent = store.create(full).unwrap();
    let mut step = due("terlambat", today() - Days::new(3));
    step.parent = Some(parent);
    store.create(step).unwrap();
    store.create(due("besok", day(1))).unwrap();
    store.create(Fields::new("tanpa tanggal")).unwrap();
    mirror.round(today()).await.unwrap();
    mirror.round(today()).await.unwrap();

    s.state(|t| {
        assert_eq!(t.projects.values().filter(|p| p["name"] == PROJECT).count(), 1);
        assert_eq!((t.items.len(), t.count("item_add"), t.count("item_update")), (2, 2, 0));
        let item = &t.items[&t.id("lengkap")];
        assert_eq!(item["description"], "catatan & \"kutip\" + 100%");
        assert_eq!(item["due"], json!({ "date": format!("{}T14:30:00", today()) }));
        assert_eq!(item["priority"], 4);
        let late = &t.items[&t.id("terlambat")];
        assert_eq!(late["due"], json!({ "date": (today() - Days::new(3)).to_string() }));
        assert_eq!((&late["priority"], &late["parent_id"]), (&json!(1), &Value::Null));
    });
}

#[tokio::test]
async fn edits_reach_the_same_item_and_leaving_today_closes_or_deletes_it() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let done = store.create(due("selesai", today())).unwrap();
    let moved = store.create(due("pindah", today())).unwrap();
    let kept = store.create(due("tetap", today())).unwrap();
    mirror.round(today()).await.unwrap();

    store.edit(&kept, |f| f.priority = Some("Sedang".into())).unwrap();
    store.edit(&done, Fields::complete).unwrap();
    store.edit(&moved, |f| f.reschedule(Some(day(2)), None)).unwrap();
    let (done_item, moved_item) = s.state(|t| (t.id("selesai"), t.id("pindah")));
    mirror.round(today()).await.unwrap();
    s.state(|t| {
        assert_eq!((t.items.len(), t.count("item_update")), (3, 1));
        assert_eq!(t.items[&t.id("tetap")]["priority"], 3);
        assert_eq!(t.items[&done_item]["checked"], true);
        assert_eq!(t.items[&moved_item]["is_deleted"], true);
    });

    // Open again and still due: a new item.
    store.edit(&done, Fields::reopen).unwrap();
    mirror.round(today()).await.unwrap();
    s.state(|t| {
        assert_eq!(t.items[&t.id("selesai")]["checked"], false);
        assert_eq!((t.items.len(), t.open().len()), (4, 2));
    });
    assert!(active(&store, &done) && active(&store, &moved));
}

#[tokio::test]
async fn a_lost_answer_to_a_create_leaves_one_item() {
    for fault in [Fault::SaveThenHang, Fault::Hang, Fault::Refuse(503, json!({}))] {
        let s = Setup::new().await;
        let (mut store, mut mirror) = s.open();
        mirror.round(today()).await.unwrap();
        store.create(due("a", today())).unwrap();
        s.state(|t| t.faults.push(("commands", fault)));
        assert!(matches!(mirror.round(today()).await, Err(MirrorError::Uncertain(_))));
        mirror.round(today()).await.unwrap();
        mirror.round(today()).await.unwrap();
        s.state(|t| {
            assert_eq!(t.open(), ["a"]);
            assert_eq!(t.items.len(), 1);
            assert!(t.commands.windows(2).all(|two| two[0]["type"] != two[1]["type"] || two[0] == two[1]));
        });
    }
}

#[tokio::test]
async fn a_tick_on_an_item_whose_create_got_no_answer_is_not_lost() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    mirror.round(today()).await.unwrap();
    let id = store.create(due("a", today())).unwrap();
    s.state(|t| t.faults.push(("commands", Fault::SaveThenHang)));
    mirror.round(today()).await.unwrap_err();
    s.state(|t| t.tick(&t.id("a")));
    mirror.round(today()).await.unwrap();
    assert!(!active(&store, &id));
    s.state(|t| assert_eq!(t.items.len(), 1));
}

#[tokio::test]
async fn killed_between_saving_the_uuid_and_the_answer() {
    for applied in [true, false] {
        let s = Setup::new().await;
        let (mut store, mut mirror) = s.open();
        mirror.round(today()).await.unwrap();
        store.create(due("a", today())).unwrap();
        s.state(|t| t.faults.push(("commands", if applied { Fault::SaveThenHang } else { Fault::Hang })));
        // Dropping the future and the mirror while the request is out is what a force quit looks like.
        let cut = tokio::time::timeout(Duration::from_millis(120), mirror.round(today())).await;
        assert!(cut.is_err());
        drop(mirror);
        assert_eq!(s.number("SELECT COUNT(*) FROM todoist WHERE command IS NOT NULL"), 1);
        s.state(|t| assert_eq!(t.items.len(), usize::from(applied)));

        let mut mirror = s.todoist.mirror(&s.world.path);
        mirror.round(today()).await.unwrap();
        s.state(|t| assert_eq!((t.items.len(), t.open()), (1, vec!["a".to_owned()])));
    }
}

#[tokio::test]
async fn a_project_whose_create_got_no_answer_is_found_again() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    store.create(due("a", today())).unwrap();
    s.state(|t| t.faults.push(("commands", Fault::SaveThenHang)));
    mirror.round(today()).await.unwrap_err();
    mirror.round(today()).await.unwrap();
    s.state(|t| assert_eq!((t.projects.len(), t.items.len()), (1, 1)));
}

#[tokio::test]
async fn notion_does_not_notice_when_todoist_fails() {
    let mut s = Setup::new().await;
    let mut store = s.world.store();
    let mut engine = s.world.engine();
    let mut offline = s.todoist.mirror_at(&s.world.path, "http://127.0.0.1:1".into());
    let id = store.create(due("a", today())).unwrap();
    assert!(matches!(offline.round(today()).await, Err(MirrorError::Offline)));
    drop(offline);
    let mut refused = s.todoist.mirror(&s.world.path);
    s.state(|t| t.faults.push(("pull", Fault::Refuse(401, json!({ "error": "Invalid token" })))));
    assert!(matches!(refused.round(today()).await, Err(MirrorError::Fatal(_))));

    drop(refused);

    // While Todoist does not answer, Notion and the UI go on.
    s.todoist.timeout = Duration::from_secs(20);
    let mut stuck = s.todoist.mirror(&s.world.path);
    s.state(|t| t.faults.push(("pull", Fault::Hang)));
    let notion = async {
        s.until(|t| t.faults.is_empty()).await;
        store.edit(&id, |f| f.note = "baru".into()).unwrap();
        engine.push().await.unwrap();
        engine.pull().await.unwrap();
    };
    tokio::select! {
        result = stuck.round(today()) => panic!("must still be waiting: {result:?}"),
        () = notion => {}
    }
    assert_eq!((store.pending().unwrap(), store.problems().unwrap().len()), (0, 0));
    assert_eq!(*engine.status().borrow(), Status::Synced);
    assert!(store.task(&id).unwrap().unwrap().page_id.is_some());
}

#[tokio::test]
async fn a_tick_completes_the_task_once_everywhere() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let mut engine = s.world.engine();
    let mut routine = due("rutin", today());
    routine.recurrence = "FREQ=DAILY".into();
    let id = store.create(routine).unwrap();
    let mut step = Fields::new("langkah");
    step.parent = Some(id.clone());
    let step = store.create(step).unwrap();
    drain(&mut engine, &store).await;
    mirror.round(today()).await.unwrap();
    let changes = mirror.changes();

    s.state(|t| t.tick(&t.id("rutin")));
    mirror.round(today()).await.unwrap();
    assert!(changes.has_changed().unwrap());
    assert!(!active(&store, &id) && !active(&store, &step));
    let queued = |id: &str, op: &str| {
        s.number(&format!("SELECT COUNT(*) FROM outbox WHERE task_id = '{id}' AND op = '{op}'"))
    };
    assert_eq!((queued(&id, "update"), queued(&step, "update")), (1, 1));
    let next = store.next_of(&id).unwrap().unwrap();
    assert_eq!(next.fields.due, Some(Due::on(day(1))));

    for _ in 0..2 {
        drain(&mut engine, &store).await;
        engine.pull().await.unwrap();
        mirror.round(today()).await.unwrap();
    }
    // The task, its step, and one successor.
    s.world.notion(|n| assert_eq!(n.pages.len(), 3));
    assert_eq!(store.view(&View::Upcoming, today()).unwrap().len(), 1);
    s.state(|t| assert_eq!((t.items.len(), t.count("item_complete")), (1, 0)));
}

#[tokio::test]
async fn a_tick_wins_over_rescheduling_at_the_same_time() {
    // Before our pull.
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let id = store.create(due("a", today())).unwrap();
    mirror.round(today()).await.unwrap();
    store.edit(&id, |f| f.reschedule(Some(day(3)), None)).unwrap();
    s.state(|t| t.tick(&t.id("a")));
    mirror.round(today()).await.unwrap();
    assert!(!active(&store, &id));
    s.state(|t| assert_eq!(t.count("item_delete"), 0));

    // After our pull, just before the delete arrives. Only the activity log still knows, and it is late.
    let id = store.create(due("b", today())).unwrap();
    mirror.round(today()).await.unwrap();
    store.edit(&id, |f| f.reschedule(Some(day(3)), None)).unwrap();
    s.state(|t| (t.tick_first, t.log_lags) = (Some(t.id("b")), true));
    mirror.round(today()).await.unwrap();
    mirror.round(today()).await.unwrap();
    assert!(active(&store, &id));
    s.state(|t| t.log_lags = false);
    mirror.round(today()).await.unwrap();
    assert!(!active(&store, &id));
    assert_eq!(s.number("SELECT COUNT(*) FROM todoist"), 0);
}

#[tokio::test]
async fn a_rescheduled_task_stays_active_and_can_return_the_same_day() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let id = store.create(due("a", today())).unwrap();
    mirror.round(today()).await.unwrap();
    store.edit(&id, |f| f.reschedule(Some(day(3)), None)).unwrap();
    s.state(|t| t.faults.push(("commands", Fault::SaveThenHang)));
    mirror.round(today()).await.unwrap_err();
    store.edit(&id, |f| f.reschedule(Some(today()), None)).unwrap();
    for _ in 0..3 {
        mirror.round(today()).await.unwrap();
    }
    assert!(active(&store, &id));
    s.state(|t| assert_eq!((t.items.len(), t.open()), (2, vec!["a".to_owned()])));
}

#[tokio::test]
async fn our_own_completion_does_not_close_a_task_that_was_reopened() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let id = store.create(due("a", today())).unwrap();
    mirror.round(today()).await.unwrap();
    store.edit(&id, Fields::complete).unwrap();
    s.state(|t| t.faults.push(("commands", Fault::SaveThenHang)));
    mirror.round(today()).await.unwrap_err();
    store.edit(&id, Fields::reopen).unwrap();
    mirror.round(today()).await.unwrap();
    assert!(active(&store, &id));
    s.state(|t| assert_eq!((t.items.len(), t.open()), (2, vec!["a".to_owned()])));
}

#[tokio::test]
async fn a_tick_does_not_overwrite_how_a_task_was_closed() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let id = store.create(due("a", today())).unwrap();
    mirror.round(today()).await.unwrap();
    store.edit(&id, |f| f.status = Some("Delegate".into())).unwrap();
    s.state(|t| t.tick(&t.id("a")));
    mirror.round(today()).await.unwrap();
    assert_eq!(store.task(&id).unwrap().unwrap().fields.status.as_deref(), Some("Delegate"));
}

#[tokio::test]
async fn a_new_day_sends_what_became_due_without_any_edit() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    store.create(due("besok", day(1))).unwrap();
    mirror.round(today()).await.unwrap();
    s.state(|t| assert!(t.items.is_empty()));
    mirror.round(day(1)).await.unwrap();
    s.state(|t| assert_eq!(t.open(), ["besok"]));
}

#[tokio::test]
async fn deleting_an_item_in_todoist_is_not_finishing_the_task() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let id = store.create(due("a", today())).unwrap();
    mirror.round(today()).await.unwrap();
    s.state(|t| t.delete(&t.id("a")));
    mirror.round(today()).await.unwrap();
    // Not even an edit brings it back today.
    store.edit(&id, |f| f.title = "b".into()).unwrap();
    mirror.round(today()).await.unwrap();
    assert!(active(&store, &id));
    s.state(|t| assert_eq!(t.count("item_add"), 1));
    mirror.round(day(1)).await.unwrap();
    s.state(|t| assert_eq!(t.open(), ["b"]));
}

#[tokio::test]
async fn items_of_others_are_never_touched() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let (inside, outside) = s.state(|t| {
        let (ours, other) = (t.add_project(PROJECT), t.add_project("Kerja"));
        let item = |project: &str| json!({ "content": "a", "project_id": project });
        (t.add_item(&item(&ours)), t.add_item(&item(&other)))
    });
    let before = s.state(|t| (t.items[&inside].clone(), t.items[&outside].clone()));
    let first = store.create(due("a", today())).unwrap();
    let second = store.create(due("b", today())).unwrap();
    mirror.round(today()).await.unwrap();
    // One that was ticked by hand says nothing about any task here.
    s.state(|t| t.tick(&outside));
    store.edit(&first, Fields::complete).unwrap();
    store.edit(&second, |f| f.reschedule(None, None)).unwrap();
    mirror.round(today()).await.unwrap();
    assert!(active(&store, &second));
    s.state(|t| {
        assert_eq!(t.items[&inside], before.0);
        assert_eq!(t.items[&outside]["content"], before.1["content"]);
        let named = |c: &Value| c["args"]["id"] == inside.as_str() || c["args"]["id"] == outside.as_str();
        assert!(!t.commands.iter().any(named));
        assert_eq!(t.projects.len(), 2);
    });
}

#[tokio::test]
async fn an_item_with_subtasks_made_in_todoist_is_left_alone() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let done = store.create(due("selesai", today())).unwrap();
    let moved = store.create(due("pindah", today())).unwrap();
    mirror.round(today()).await.unwrap();
    let (open, ticked) = s.state(|t| {
        let child =
            |parent: String| json!({ "content": "milik saya", "parent_id": parent, "project_id": "p0" });
        let (open, ticked) = (t.add_item(&child(t.id("selesai"))), t.add_item(&child(t.id("pindah"))));
        t.tick(&ticked);
        (open, ticked)
    });
    store.edit(&done, Fields::complete).unwrap();
    store.edit(&moved, |f| f.reschedule(Some(day(3)), None)).unwrap();
    mirror.round(today()).await.unwrap();
    mirror.round(today()).await.unwrap();
    s.state(|t| {
        assert_eq!(t.items[&open]["checked"], false);
        assert_eq!(t.items[&ticked]["is_deleted"], false);
        assert_eq!((t.count("item_complete"), t.count("item_delete")), (0, 0));
        t.delete(&open);
        t.delete(&ticked);
    });
    assert_eq!(s.number("SELECT COUNT(*) FROM todoist WHERE failed IS NOT NULL"), 2);
    mirror.round(today()).await.unwrap();
    s.state(|t| assert!(t.open().is_empty()));
}

#[tokio::test]
async fn commands_older_than_the_uuid_memory_are_not_repeated_blindly() {
    let old = "UPDATE todoist SET command_at = command_at - 14 * 86400000 WHERE command IS NOT NULL";
    for (fault, ticked) in [(Fault::SaveThenHang, false), (Fault::SaveThenHang, true), (Fault::Hang, false)] {
        let s = Setup::new().await;
        let (mut store, mut mirror) = s.open();
        mirror.round(today()).await.unwrap();
        let id = store.create(due("a", today())).unwrap();
        s.state(|t| t.faults.push(("commands", fault)));
        mirror.round(today()).await.unwrap_err();
        let first = s.state(|t| t.commands.last().cloned());
        s.sql(old);
        if ticked {
            s.state(|t| t.tick(&t.id("a")));
        }
        mirror.round(today()).await.unwrap();
        assert_eq!(active(&store, &id), !ticked);
        s.state(|t| {
            assert_eq!(t.items.len(), 1);
            assert!(t.commands.iter().filter(|c| Some(*c) == first.as_ref()).count() <= 1);
        });
    }

    // Two items fit: sending a third would be the worst answer.
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    mirror.round(today()).await.unwrap();
    store.create(due("a", today())).unwrap();
    s.state(|t| t.faults.push(("commands", Fault::SaveThenHang)));
    mirror.round(today()).await.unwrap_err();
    s.state(|t| t.add_item(&json!({ "content": "a", "project_id": "p0" })));
    s.sql(old);
    mirror.round(today()).await.unwrap();
    mirror.round(today()).await.unwrap();
    s.state(|t| assert_eq!(t.items.len(), 2));
    assert_eq!(s.number("SELECT COUNT(*) FROM todoist WHERE failed IS NOT NULL"), 1);
}

#[tokio::test]
async fn a_full_sync_tells_finished_from_deleted() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let ids: Vec<String> =
        ["selesai", "terhapus", "aktif"].iter().map(|t| store.create(due(t, today())).unwrap()).collect();
    mirror.round(today()).await.unwrap();
    s.state(|t| {
        t.tick(&t.id("selesai"));
        t.delete(&t.id("terhapus"));
    });
    s.sql("UPDATE meta SET value = json_remove(value, '$.sync_token') WHERE key = 'todoist'");
    mirror.round(today()).await.unwrap();
    assert_eq!(ids.iter().map(|id| active(&store, id)).collect::<Vec<_>>(), [false, true, true]);
    s.state(|t| assert_eq!((t.count("item_add"), t.open()), (3, vec!["aktif".to_owned()])));
}

#[tokio::test]
async fn a_lost_project_is_replaced_only_when_the_user_says_so() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    let id = store.create(due("a", today())).unwrap();
    mirror.round(today()).await.unwrap();
    s.state(|t| {
        t.delete(&t.id("a"));
        let version = json!(1000);
        let project = t.projects.get_mut("p0").unwrap();
        (project["is_deleted"], project["version"]) = (true.into(), version);
    });
    for _ in 0..2 {
        assert!(matches!(mirror.round(today()).await, Err(MirrorError::Fatal(_))));
    }
    drop(mirror);
    let mut mirror = s.todoist.mirror(&s.world.path);
    assert!(matches!(mirror.round(today()).await, Err(MirrorError::Fatal(_))));
    s.state(|t| assert_eq!(t.projects.len(), 1));
    mirror.retry().unwrap();
    mirror.round(today()).await.unwrap();
    assert!(active(&store, &id));
    s.state(|t| assert_eq!((t.projects.len(), t.open()), (2, vec!["a".to_owned()])));
}

#[tokio::test]
async fn a_refused_task_is_reported_and_blocks_nothing() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    s.state(|t| t.refuse = Some("buruk"));
    let bad = store.create(due("buruk", today())).unwrap();
    for n in 0..120 {
        store.create(due(&format!("t{n}"), today())).unwrap();
    }
    mirror.round(today()).await.unwrap();
    mirror.round(today()).await.unwrap();
    s.state(|t| {
        assert_eq!(t.open().len(), 120);
        assert_eq!(t.commands.iter().filter(|c| c["args"]["content"] == "buruk").count(), 1);
    });
    store.edit(&bad, |f| f.title = "baik".into()).unwrap();
    mirror.round(today()).await.unwrap();
    s.state(|t| assert_eq!(t.open().len(), 121));
    assert_eq!(s.number("SELECT COUNT(*) FROM todoist WHERE failed IS NOT NULL"), 0);
}

#[tokio::test]
async fn a_command_that_failed_for_a_passing_reason_is_repeated_as_it_was() {
    let s = Setup::new().await;
    let (mut store, mut mirror) = s.open();
    store.create(due("a", today())).unwrap();
    store.create(due("b", today())).unwrap();
    s.state(|t| t.stumble = Some("a"));
    assert!(matches!(mirror.round(today()).await, Err(MirrorError::Uncertain(_))));
    mirror.round(today()).await.unwrap();
    s.state(|t| {
        let sent: Vec<&Value> = t.commands.iter().filter(|c| c["args"]["content"] == "a").collect();
        assert_eq!((sent.len(), sent[0]), (2, sent[1]));
        assert_eq!((t.items.len(), t.count("item_add")), (2, 3));
    });
}

#[tokio::test]
async fn an_old_database_with_tasks_gets_the_new_table() {
    let s = Setup::new().await;
    let id = s.world.store().create(due("lama", today())).unwrap();
    s.sql("DROP TABLE todoist; PRAGMA user_version = 2;");
    let (store, mut mirror) = s.open();
    assert_eq!(store.task(&id).unwrap().unwrap().fields.title, "lama");
    assert_eq!(store.pending().unwrap(), 1);
    mirror.round(today()).await.unwrap();
    s.state(|t| assert_eq!(t.open(), ["lama"]));
}

#[tokio::test]
async fn only_one_mirror_may_use_a_database() {
    let s = Setup::new().await;
    let _first = s.todoist.mirror(&s.world.path);
    let second = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.todoist.mirror(&s.world.path)));
    assert!(second.is_err());
}

#[tokio::test]
async fn run_loop_sends_on_signal_pulls_on_focus_and_halts_on_a_bad_token() {
    let s = Setup::new().await;
    let (mut store, mirror) = s.open();
    let mut status = mirror.status();
    let (signals, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let ui = async {
        s.until(|t| t.projects.len() == 1).await;
        let id = store.create(due("a", today())).unwrap();
        signals.send(Signal::Changed).unwrap();
        s.until(|t| t.open() == ["a"]).await;
        s.state(|t| t.tick(&t.id("a")));
        signals.send(Signal::Focused).unwrap();
        while active(&store, &id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        s.state(|t| t.faults.push(("pull", Fault::Refuse(401, json!({})))));
        store.create(due("b", today())).unwrap();
        signals.send(Signal::Changed).unwrap();
        status.wait_for(|s| matches!(s, Status::Failed { .. })).await.unwrap();
        let requests = s.state(|t| t.requests.len());
        signals.send(Signal::Focused).unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        s.state(|t| assert_eq!(t.requests.len(), requests));
        signals.send(Signal::Retry).unwrap();
        s.until(|t| t.open() == ["b"]).await;
        status.wait_for(|s| *s == Status::Synced).await.unwrap();
        drop(signals);
    };
    tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(mirror.run(&mut rx), ui) })
        .await
        .unwrap();
}
