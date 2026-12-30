//! Local latency with a realistic amount of data: `cargo run --release --example perf`

use std::time::{Duration, Instant};

use chrono::{Days, Local};
use picu_core::{App, Command, Due, Fields, Store, View};

fn report(name: &str, runs: usize, mut f: impl FnMut()) {
    let mut times: Vec<Duration> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "{name:<22} median {:>8.2?}  p95 {:>8.2?}  max {:>8.2?}",
        times[runs / 2],
        times[runs * 95 / 100],
        times[runs - 1]
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("picu-perf-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let path = dir.join("perf.db");
    let mut store = Store::open(&path)?;
    let today = Local::now().date_naive();
    for i in 0..2000u64 {
        let mut fields = Fields::new(&format!("Task fiktif nomor {i}"));
        fields.note = "Catatan pendek".into();
        if i % 3 > 0 {
            fields.set_due(Some(Due::on(today + Days::new(i % 40))));
        }
        store.create(fields)?;
    }
    println!("2,000 tasks");
    report("save a new task", 200, || drop(store.create(Fields::new("Baru")).unwrap()));
    let id = store.create(Fields::new("Diedit"))?;
    let mut n = 0;
    report("edit a task", 200, || {
        n += 1;
        store.edit(&id, |f| f.title = format!("Diedit {n}")).unwrap();
    });
    for (name, view) in
        [("inbox", View::Inbox), ("today", View::Today), ("search", View::Search("nomor 19".into()))]
    {
        report(name, 100, || drop(store.view(&view, today).unwrap()));
    }
    report("open database", 20, || drop(Store::open(&path).unwrap()));
    // What Quick Add does on each key and on Enter, menu bar and notifications included.
    let mut app = App::new(store);
    let text = "Kirim nilai UTS besok jam 14 #akademik p1 tiap senin".to_owned();
    report("read a typed line", 200, || {
        let parse = Command::Parse { text: text.clone(), ignored: Vec::new(), caret: 5 };
        app.run(parse).unwrap();
    });
    report("quick add", 200, || {
        app.run(Command::Add {
            text: text.clone(),
            ignored: Vec::new(),
            view: View::Inbox,
            parent: None,
            lecture: None,
        })
        .unwrap();
        app.agenda().unwrap();
    });
    // What the window asks for after every change, with a subtask for every tenth task.
    let mut store = Store::open(&path)?;
    let parents: Vec<String> = store.view(&View::All, today)?.into_iter().take(200).map(|t| t.id).collect();
    for parent in parents {
        let mut fields = Fields::new("Langkah");
        fields.parent = Some(parent);
        store.create(fields)?;
    }
    report("list with subtasks", 100, || drop(app.run(Command::View { view: View::All }).unwrap()));
    report("sidebar", 100, || drop(app.run(Command::Sidebar).unwrap()));
    report("menu bar and reminders", 100, || drop(app.agenda().unwrap()));
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
