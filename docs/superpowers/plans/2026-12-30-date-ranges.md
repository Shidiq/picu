# Date Ranges Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show and edit a due date with an end as a range: it starts on the first day, and its deadline is the last one.

**Architecture:** The core already stores and syncs `Due::end`. This plan gives the UI the last day (`Row::until`), sorts by it, and
lets `T` move only the start of a range. In the UI one function, `deadline` in `lib/list.ts`, decides what is late. There is
no migration, and `sync`, `notion`, `calendar`, `todoist` and `reminders` do not change.

**Tech Stack:** Rust 2024 with `chrono`, Svelte 5, TypeScript, `Intl.DateTimeFormat.formatRange`.

**Spec:** `docs/superpowers/specs/2026-12-30-date-ranges-design.md`

## Global rules

- Every trial runs with `PICU_DIR` set to the `uji` folder. A build started without it opens the production data.
- Production (`dev/install.sh`) is Task 7 and needs the user's approval.
- The commit steps below were done as one commit on the branch `date-ranges`, when the user asked for it.
- No real task titles in code, tests or pictures. The repository is public.
- UI text is Indonesian, everything else English.

## Changes made while building

- The first date is called "Mulai" while "Sampai" is filled, because the deadline is the last day then.
- `shortLabel` in `lib/dates.ts` ("22 Jan") serves the month and the message after `T`. `label` gave "s.d. Senin", and a year
  that pushed the title out of the cell.

## File structure

| File | Responsibility |
|---|---|
| `crates/picu-core/src/model.rs` | `Due::until`, `Due::days`; `reschedule` moves the start, `shifted` moves everything |
| `crates/picu-core/src/store.rs` | Order by deadline |
| `crates/picu-core/src/app.rs` | `Row::until`, `When::end` |
| `crates/picu-core/tests/sync.rs` | Order, round trip, repetition |
| `src/lib/backend.ts` | `Task.until`, `due.end` |
| `src/lib/dates.ts`, `list.ts` and their tests | `rangeLabel`; `deadline`, `dueLabel`, filter |
| `src/App.svelte`, `src/lib/Row.svelte`, `Month.svelte`, `Details.svelte` | Sections, colors, labels, messages |
| `src/lib/Editor.svelte` | The field "Sampai" |
| `README.md`, `CLAUDE.md`, `Cargo.toml`, `Cargo.lock` | How to use it, invariants, version 1.5.0 |

---

### Task 1: The rules of a range in the model

**Files:**
- Modify: `crates/picu-core/src/model.rs` (`Fields::reschedule`, `Fields::repeated`, `impl Due`)
- Test: the `tests` module in the same file

- [x] **Step 1: Write the failing tests.** In `rescheduling_keeps_time_and_duration` replace the part from
  `f.due = Some(Due::new("2026-12-30", Some("2027-01-02")));` up to and including the first `assert_eq!` after it (which expects
  `2027-01-13`) with nothing. The rest of that test stays. Then add:

```rust
    #[test]
    fn a_range_keeps_its_deadline_when_its_start_moves() {
        let day = |s: &str| s.parse::<NaiveDate>().unwrap();
        let range = Due::new("2027-01-01", Some("2027-01-22"));
        for (date, expected) in [
            ("2027-01-03", Due::new("2027-01-03", Some("2027-01-22"))),
            ("2026-12-30", Due::new("2026-12-30", Some("2027-01-22"))),
            // From the deadline on, the new date is all that is left.
            ("2027-01-22", Due::new("2027-01-22", None)),
            ("2027-02-01", Due::new("2027-02-01", None)),
        ] {
            let mut f = Fields { due: Some(range.clone()), ..Fields::new("x") };
            f.reschedule(Some(day(date)), None);
            assert_eq!(f.due, Some(expected), "{date}");
        }
        // Whole days have no time, so a time makes it a single moment.
        let nine = "09:00:00".parse::<NaiveTime>().ok();
        let mut f = Fields { due: Some(range.clone()), ..Fields::new("x") };
        f.reschedule(Some(day("2027-01-03")), nine);
        assert_eq!(f.due, Some(Due::at(day("2027-01-03"), nine)));
        // The next one of a series moves as a whole.
        let f = Fields { due: Some(range), ..Fields::new("x") };
        let next = f.repeated(day("2027-02-01"), String::new());
        assert_eq!(next.due, Some(Due::new("2027-02-01", Some("2027-02-22"))));
        assert_eq!(next.status.as_deref(), Some("Backlog"));
    }

    #[test]
    fn only_a_later_day_makes_a_range() {
        let day = |s: &str| s.parse::<NaiveDate>().unwrap();
        let at = |date: &str, time: &str| Due::at(day(date), time.parse().ok()).start;
        let timed = |start: String, end: String| Due { start, end: Some(end) };
        for (due, expected) in [
            (Due::new("2027-01-01", None), None),
            (Due::new("2027-01-01", Some("2027-01-22")), Some(day("2027-01-22"))),
            (Due::new("2027-01-01", Some("2027-01-01")), None),
            (Due::new("2027-01-05", Some("2027-01-01")), None),
            (timed(at("2027-01-01", "09:00:00"), at("2027-01-01", "11:30:00")), None),
            (timed(at("2027-01-01", "09:00:00"), at("2027-01-03", "11:30:00")), Some(day("2027-01-03"))),
        ] {
            assert_eq!(due.until(), expected, "{due:?}");
        }
        assert_eq!(Due::days(day("2027-01-01"), Some(day("2027-01-02"))), Due::new("2027-01-01", Some("2027-01-02")));
        assert_eq!(Due::days(day("2027-01-02"), Some(day("2027-01-02"))), Due::on(day("2027-01-02")));
    }
```

- [x] **Step 2: See them fail.** Run: `cargo test -p picu-core --lib model`
  Expected: it does not compile, `no method named until` and `no function or associated item named days`.

- [x] **Step 3: Add the two functions to `impl Due`,** after `on`:

```rust
    /// Whole days. An end that is not after the start is no end.
    pub fn days(start: NaiveDate, end: Option<NaiveDate>) -> Self {
        Due { end: end.filter(|end| *end > start).map(|end| end.to_string()), ..Due::on(start) }
    }
```

  and after `local`:

```rust
    /// The last day in the system time zone, if that is after the first. It is the deadline then.
    pub fn until(&self) -> Option<NaiveDate> {
        let (first, _) = self.local()?;
        let (last, _) = Due { start: self.end.clone()?, end: None }.local()?;
        (last > first).then_some(last)
    }
```

- [x] **Step 4: Split `reschedule`.** Its body becomes `shifted`, unchanged but for the first and last line. Replace the whole
  function with:

```rust
    /// Moves the task to `date`, keeping its time of day and duration unless `time` replaces them. Of a range of days
    /// only the start moves, because its end is the deadline. From the deadline on, `date` is all that is left.
    pub fn reschedule(&mut self, date: Option<NaiveDate>, time: Option<NaiveTime>) {
        let Some(date) = date else { return self.set_due(None) };
        let mut due = self.shifted(date, time);
        if let Ok(start) = due.start.parse() {
            due = Due::days(start, self.due.as_ref().and_then(Due::until));
        }
        self.set_due(Some(due));
    }

    /// The due date moved to `date` as a whole, its end included.
    fn shifted(&self, date: NaiveDate, time: Option<NaiveTime>) -> Due {
        let old = self.due.as_ref().and_then(|d| Some((d.local()?, d.end.clone())));
        let kept_time = old.as_ref().and_then(|((_, time), _)| *time);
        let start = Due::at(date, time.or(kept_time));
        let end = old.and_then(|((old_date, old_time), end)| {
            let (end_date, end_time) = Due { start: end?, end: None }.local()?;
            let span = end_date.and_time(end_time?) - old_date.and_time(old_time?);
            let (new_date, new_time) = start.local()?;
            let new_end = new_date.and_time(new_time?) + span;
            Some(Due::at(new_end.date(), Some(new_end.time())).start)
        });
        let end = end.or_else(|| {
            // An all-day range moves as a whole.
            let due = self.due.as_ref()?;
            let from: NaiveDate = due.start.parse().ok()?;
            let to: NaiveDate = due.end.as_ref()?.parse().ok()?;
            time.is_none().then(|| (date + (to - from)).to_string())
        });
        Due { end, ..start }
    }
```

  In `repeated` replace `next.reschedule(Some(date), None);` with `next.set_due(Some(self.shifted(date, None)));`.
  `withdraw_next` in `store.rs` compares with `repeated`, so it follows by itself.

- [x] **Step 5: See them pass.** Run: `cargo test -p picu-core --lib model`
  Expected: `test result: ok`, 6 tests.

- [x] **Step 6: Commit**

```bash
git add crates/picu-core/src/model.rs
git commit -m "Keep the deadline when the start of a range moves"
```

### Task 2: Order, sync and repetition

**Files:**
- Modify: `crates/picu-core/src/store.rs:376-379`
- Test: `crates/picu-core/tests/sync.rs`

- [x] **Step 1: Write the tests.** Add after `views_select_and_order_tasks`:

```rust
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
```

- [x] **Step 2: See the order fail.** Run: `cargo test -p picu-core --test sync range`
  Expected: the first test fails, because Today is `["lewat", "berjalan", "hari ini"]`. The other two pass: they guard what
  Task 1 and the existing sync already do.

- [x] **Step 3: Order by deadline.** In `Store::view` replace the line `let due = …` inside `sort_by_cached_key` with:

```rust
                // The deadline of a range is its last day, so a long one does not cover what is due today.
                let due = t.fields.due.as_ref().and_then(|d| {
                    let (date, time) = d.local()?;
                    Some((d.until().unwrap_or(date), time))
                });
```

- [x] **Step 4: See everything pass.** Run: `cargo test -p picu-core`
  Expected: every suite reports `test result: ok`.

- [x] **Step 5: Commit**

```bash
git add crates/picu-core/src/store.rs crates/picu-core/tests/sync.rs
git commit -m "Order tasks by the deadline of their range"
```

### Task 3: The commands of the UI

**Files:**
- Modify: `crates/picu-core/src/app.rs` (`When`, `Row`, `Command::Update` in `run`, `row`)
- Test: the `tests` module in the same file

- [x] **Step 1: Write the failing test.** Add after `the_form_sets_and_clears_the_due_date`:

```rust
    #[test]
    fn the_form_sets_changes_and_clears_a_range() {
        let (mut app, path) = app();
        let id =
            call(&mut app, json!({ "cmd": "add", "text": "a", "view": { "kind": "inbox" } }))["id"].clone();
        let row = |app: &mut App| {
            let row = view(app, "inbox").remove(0);
            json!([row["date"], row["until"], row["time"]])
        };
        for (due, expected) in [
            (json!({ "date": "2030-01-01", "end": "2030-01-22" }), json!(["2030-01-01", "2030-01-22", null])),
            // The form is complete: both days are taken as they are.
            (json!({ "date": "2030-01-05", "end": "2030-01-20" }), json!(["2030-01-05", "2030-01-20", null])),
            (json!({ "date": "2030-01-05", "end": "2030-01-05" }), json!(["2030-01-05", null, null])),
            (json!({ "date": "2030-01-05", "end": "2030-01-20" }), json!(["2030-01-05", "2030-01-20", null])),
            (json!({ "date": "2030-01-05", "end": null }), json!(["2030-01-05", null, null])),
            // A time and an end do not go together.
            (json!({ "date": "2030-01-05", "time": "14:00", "end": "2030-01-20" }), json!(["2030-01-05", null, "14:00"])),
            (json!({ "date": "2030-01-05", "end": "2030-01-20" }), json!(["2030-01-05", "2030-01-20", null])),
        ] {
            call(&mut app, json!({ "cmd": "update", "id": id, "due": due }));
            assert_eq!(row(&mut app), expected, "{due}");
        }
        // Saving other fields leaves it alone, and rescheduling keeps the deadline.
        call(&mut app, json!({ "cmd": "update", "id": id, "title": "b" }));
        call(&mut app, json!({ "cmd": "reschedule", "ids": [id], "date": "2030-01-08", "time": null }));
        assert_eq!(row(&mut app), json!(["2030-01-08", "2030-01-20", null]));
        call(&mut app, json!({ "cmd": "undo" }));
        assert_eq!(row(&mut app), json!(["2030-01-05", "2030-01-20", null]));
        call(&mut app, json!({ "cmd": "update", "id": id, "due": { "date": null } }));
        assert_eq!(row(&mut app), json!([null, null, null]));
        std::fs::remove_file(path).unwrap();
    }
```

- [x] **Step 2: See it fail.** Run: `cargo test -p picu-core --lib the_form_sets`
  Expected: the new test fails at the first case with `["2030-01-01", null, null]`.

- [x] **Step 3: Implement.** Replace `When` with:

```rust
/// A complete due date: no `date` clears it, no `time` makes it all-day. `end` is the last of several whole days, and
/// means nothing next to a `time`.
#[derive(Clone, Debug, Deserialize)]
pub struct When {
    date: Option<NaiveDate>,
    time: Option<String>,
    end: Option<NaiveDate>,
}
```

  In `Row`, after `time`:

```rust
    /// The last day of a range, which is its deadline.
    until: Option<NaiveDate>,
```

  In `row`, after `time: …`:

```rust
        until: task.fields.due.as_ref().and_then(Due::until),
```

  In `Command::Update`, replace the whole `if let Some(When { date, time }) = due { … }` with:

```rust
                    if let Some(When { date, time, end }) = due {
                        match (date, parse_clock(time)) {
                            (Some(date), None) => f.set_due(Some(Due::days(date, end))),
                            (date, time) => f.reschedule(date, time),
                        }
                    }
```

- [x] **Step 4: See it pass, and lint.** Run: `cargo test -p picu-core && cargo clippy --all-targets && cargo fmt`
  Expected: all suites ok, no warnings.

- [x] **Step 5: Commit**

```bash
git add crates/picu-core/src/app.rs
git commit -m "Give the UI the last day of a range"
```

### Task 4: Labels, deadline and filter

**Files:**
- Modify: `src/lib/backend.ts`, `src/lib/dates.ts`, `src/lib/list.ts`
- Test: `src/lib/dates.test.ts`, `src/lib/list.test.ts`

- [x] **Step 1: Write the failing tests.** In `dates.test.ts` add `rangeLabel` to the import and:

```ts
test('ranges', () => {
  // The formatter puts thin spaces around the dash.
  const range = (from: string, until: string) => rangeLabel(from, until, today).replace(/\s/g, ' ')
  assert.equal(range('2026-12-01', '2026-12-24'), '1–24 Des')
  assert.equal(range('2026-11-30', '2026-12-02'), '30 Nov – 2 Des')
  assert.equal(range('2027-01-01', '2027-01-22'), '1–22 Jan 2027')
  assert.equal(range('2026-12-28', '2027-01-05'), '28 Des 2026 – 5 Jan 2027')
})
```

  In `list.test.ts` add `deadline` and `dueLabel` to the import from `list.ts`, `until: null, time: null,` after `date: null,` in
  the helper `task`, and:

```ts
test('a range is late only after its last day', () => {
  const running = task('r', { date: '2026-12-01', until: '2026-12-31' })
  assert.equal(deadline(running), '2026-12-31')
  assert.equal(deadline(task('a', { date: today })), today)
  assert.equal(deadline(task('a')), null)
  const kept = (due: Filter['due']) => arrange([running], { ...NO_FILTER, due }, 'default', [], today).length
  assert.deepEqual([kept('overdue'), kept('today'), kept('week'), kept('later')], [0, 0, 0, 1])
})

test('due labels', () => {
  assert.equal(dueLabel(task('a'), today), '')
  assert.equal(dueLabel(task('a', { date: today, time: '14:00' }), today), 'Hari ini 14:00')
  assert.equal(dueLabel(task('a', { date: '2026-12-01', until: '2026-12-24' }), today), '1–24 Des')
})
```

- [x] **Step 2: See them fail.** Run: `corepack pnpm test`
  Expected: `does not provide an export named 'rangeLabel'` and the same for `deadline`.

- [x] **Step 3: Implement.** In `backend.ts`, in `Task` after `time: string | null`:

```ts
  /** The last day of a range, which is its deadline. */
  until: string | null
```

  and in the command `update`:

```ts
      /** `end` is the last of several whole days, and is ignored next to a time. */
      due?: { date: string | null; time: string | null; end: string | null }
```

  In `dates.ts`, after `monthYear`:

```ts
const rangeFormatter = (options: Intl.DateTimeFormatOptions) => {
  const format = new Intl.DateTimeFormat('id-ID', { ...options, timeZone: 'UTC' })
  return (from: string, until: string) => format.formatRange(parse(from), parse(until))
}
const range = rangeFormatter({ day: 'numeric', month: 'short' })
const rangeYear = rangeFormatter({ day: 'numeric', month: 'short', year: 'numeric' })
```

  and after `label`:

```ts
/** "1–22 Jan", "30 Jan – 2 Feb", "28 Des 2026 – 5 Jan 2027" */
export function rangeLabel(from: string, until: string, today: string): string {
  // Two different years are always shown.
  return (until.slice(0, 4) === today.slice(0, 4) ? range : rangeYear)(from, until)
}
```

  In `list.ts` import `{ daysBetween, label, rangeLabel }` from `./dates.ts`, and add before `dueKind`:

```ts
/** The day after which a task is late: the last one of a range. Nothing else may decide that. */
export const deadline = (task: Task) => task.until ?? task.date

/** "Besok 14:00", "1–22 Jan". Empty without a date. */
export function dueLabel(task: Task, today: string): string {
  if (!task.date) return ''
  const days = task.until ? rangeLabel(task.date, task.until, today) : label(task.date, today)
  return task.time ? `${days} ${task.time}` : days
}
```

  In `matches` replace `dueKind(task.date, today)` with `dueKind(deadline(task), today)`.

- [x] **Step 4: See them pass.** Run: `corepack pnpm test`
  Expected: `fail 0`.
  `corepack pnpm check` still complains about `Editor.svelte`, which does not send `end` yet. Task 6 settles that.

- [x] **Step 5: Commit**

```bash
git add src/lib/backend.ts src/lib/dates.ts src/lib/dates.test.ts src/lib/list.ts src/lib/list.test.ts
git commit -m "Label ranges and filter by their deadline"
```

### Task 5: Lists, calendar and messages

**Files:**
- Modify: `src/App.svelte`, `src/lib/Row.svelte`, `src/lib/Month.svelte`, `src/lib/Details.svelte`

- [x] **Step 1: `App.svelte`.** Add `deadline` and `dueLabel` to the import from `list.ts`. Both sections must change together:
  with only the first one, a running range is in neither and vanishes.

```ts
  const overdue = $derived(view.kind === 'today' ? arranged.filter((r) => r.date && deadline(r)! < today) : [])
```

```ts
        { name: 'Hari ini', rows: arranged.filter((r) => deadline(r)! >= today) },
```

  In `complete`:

```ts
      const when = next && dueLabel(next, today)
```

  In `typedDate`, replace the `return` with:

```ts
    // Whole days have no time, so a time ends the range and its deadline goes with it.
    const range = time ? tasks.find((t) => t.until && !t.time && t.until > date) : undefined
    const lost = range ? `. Rentang sampai ${label(range.until!, today)} dihapus` : ''
    return {
      label: `${longLabel(date)} ${date.slice(0, 4)}${time ? ` ${time}` : ''}`,
      run: () => run({ cmd: 'reschedule', ids: tasks.map((t) => t.id), date, time }, `Dijadwalkan ${when}: ${what}${lost}`),
    }
```

- [x] **Step 2: `Row.svelte`.** Replace the import of `label` with `import { deadline, dueLabel } from './list.ts'`, and the lines
  `const when` and `const due` with:

```ts
  const last = $derived(task.complete ? null : deadline(task))
  const when = $derived(!last ? '' : last < today ? 'late' : last === today ? 'now' : '')
  const due = $derived(dueLabel(task, today))
```

- [x] **Step 3: `Month.svelte`.** Add `label` to the import from `dates.ts` and `import { deadline } from './list.ts'`. In the class of
  the `li` replace `day < today` with `deadline(task)! < today`. After the line with `task.time`:

```svelte
              {#if task.until}<time>s.d. {label(task.until, today)}</time>{/if}
```

- [x] **Step 4: `Details.svelte`.** Add `rangeLabel` to the import from `dates.ts`. In `show`, replace the branch for objects with:

```ts
    if (typeof value === 'object') {
      const { start, end } = value as { start: string; end: string | null }
      if (!start.includes('T')) return end && end > start ? rangeLabel(start, end, today) : label(start, today)
      const at = (time: string) => new Date(time).toLocaleString('id-ID', { dateStyle: 'medium', timeStyle: 'short' })
      return end ? `${at(start)} – ${at(end)}` : at(start)
    }
```

- [x] **Step 5: Check.** Run: `corepack pnpm check`
  Expected: one error left, in `Editor.svelte` (`Property 'end' is missing`).

- [x] **Step 6: Commit**

```bash
git add src/App.svelte src/lib/Row.svelte src/lib/Month.svelte src/lib/Details.svelte
git commit -m "Show ranges, late only after their last day"
```

### Task 6: The field "Sampai", documents and version

**Files:**
- Modify: `src/lib/Editor.svelte`, `README.md`, `CLAUDE.md`, `Cargo.toml`, `Cargo.lock`

- [x] **Step 1: State.** After `let time = …`:

```ts
  let until = $state(original.until ?? '')
```

  After `let timeField: HTMLInputElement`:

```ts
  let untilField: HTMLInputElement
```

- [x] **Step 2: Clearing, saving, Escape.** In `clearDue`:

```ts
    date = time = until = ''
```

```ts
    const fields = [dateField, timeField, untilField]
    for (const field of [...fields, ...fields]) field.value = ''
```

  In `save`, replace `const sameDue = …` with:

```ts
    const last = date ? until : ''
    const sameDue = date === (original.date ?? '') && at === (original.time ?? '') && last === (original.until ?? '')
```

  and the line `due:` with:

```ts
      due: sameDue ? undefined : { date: date || null, time: at || null, end: last || null },
```

  In `onkeydown` replace `event.target === dateField` with `(event.target === dateField || event.target === untilField)`.

- [x] **Step 3: Markup.** Give the two `span`s in `.due` the class `field` (`class={['field', { empty: !date }]}`, and the same with
  `time`). The time is off while there is a range without one:

```svelte
          <input type="time" aria-label="Jam" bind:this={timeField} bind:value={time} disabled={!date || (!!until && !time)} />
```

  After the `</div>` that closes the row of the deadline:

```svelte
    <!-- A range has whole days: a time and a last day exclude each other, so that neither goes missing unseen. -->
    <label class="row">
      {@render name('calendar', 'Sampai')}
      <span class={['field', { empty: !until }]}>
        <input type="date" min={date} max="9999-12-31" bind:this={untilField} bind:value={until} disabled={!date || !!time} />
        <span class="nothing" aria-hidden="true">Tanpa rentang</span>
      </span>
    </label>
```

- [x] **Step 4: Style.** Rename the three selectors `.due > span`, `.due > span > *` and `.due > span:has(:disabled)` to `.field`,
  `.field > *` and `.field:has(:disabled)`.

- [x] **Step 5: Check.** Run: `corepack pnpm check && corepack pnpm test`
  Expected: 0 errors, 0 warnings, `fail 0`.

- [x] **Step 6: `README.md`.** Replace the sentence "Tanggal merah berarti terlambat, hijau berarti hari ini." (it spans two lines) with
  "Tanggal merah berarti terlambat, hijau berarti deadline-nya hari ini." After the item about `C` add:

```markdown
- Tugas bisa punya rentang tanggal: isi "Sampai" di form edit, atau tanggal akhir di Notion. Tugas itu ada di Hari ini sejak
  hari pertama, dan baru terlambat setelah hari terakhir. `T` hanya menggeser hari pertamanya. Jika tanggal barunya
  sampai di hari terakhir atau sesudahnya, yang tersisa hanya tanggal baru itu. Rentang tidak punya jam.
```

  In "Tugas berulang", after the item "Tanggal berikutnya selalu setelah hari ini": `- Rentang tanggal dipindahkan utuh ke
  tanggal berikutnya.`

- [x] **Step 7: `CLAUDE.md`.** Under "Invariants to keep", after the item about repeating tasks:

```markdown
- A due date with a later last day is a range: it starts on the first day, and the last one is the deadline. Views select by
  the start (`shows`); order, lateness, colors and the filter go by the deadline (`Due::until`, and only `deadline` in
  `lib/list.ts` for the UI). `reschedule` moves the start and never the deadline; only `repeated` moves both.
```

- [x] **Step 8: Version.** Set `version = "1.5.0"` in the root `Cargo.toml`, then run `cargo check` to update `Cargo.lock`.

- [x] **Step 9: Try it in a browser** on a copy of the test data. Copy `dev/ui.db` to the scratchpad, start `core` with `PICU_DB` set to
  the copy, then `ui`. Make a range from three days ago to five days ahead, one that ended yesterday, and a task for today. Check:
  - Today: the second under "Terlambat", then the task for today, then the running range, in a neutral color;
  - the month: each once, on its first day, with "s.d."; only the second is red;
  - the form: "Sampai" is off with a time, the time is off with a range, "Sampai" before the start is refused;
  - `T` then "Besok" on the running range keeps its last day; `T` then `besok jam 14` says that the range is gone; `⌘Z`.

- [x] **Step 10: Commit**

```bash
git add src/lib/Editor.svelte README.md CLAUDE.md Cargo.toml Cargo.lock
git commit -m "Version 1.5.0: due dates that span several days"
```

### Task 7: Trial in the app, then production

- [x] **Step 1: Everything once more.** Run:
  `cargo test && cargo clippy --all-targets && cargo fmt --check && corepack pnpm check && corepack pnpm test`
  Expected: no failure and no warning.

- [x] **Step 2: Build a trial app.** Note the `shortcut` in the `config.json` of `uji`, and set it to `Control+Alt+Shift+Space`: the
  installed app holds the other one. Then:

```bash
corepack pnpm tauri build --config '{"productName":"Picu Uji","identifier":"id.picu.trial"}'
```

```bash
open --env PICU_DIR="$HOME/Library/Application Support/id.picu.desktop/uji" "target/release/bundle/macos/Picu Uji.app"
```

  Before anything is written, check that the sidebar shows the test data and not the production data.

- [x] **Step 3: WebKit.** In the form: "Sampai" empty reads "Tanpa rentang"; half-typed blocks saving; "Hapus" clears all three and
  the form saves right after; `Escape` in "Sampai" closes the calendar and not the form.

- [x] **Step 4: Notion.** With the test databases only: a range made in Picu shows both days in Notion; one changed in Notion
  arrives in Picu; `T` before the last day changes only the start in Notion; `⇧T` on a range that is over leaves one date.

- [x] **Step 5: Clean up.** Quit the trial app by its process ID, remove `target/release/bundle/macos/Picu Uji.app`, put the old
  `shortcut` back in the `config.json` of `uji`.

- [x] **Step 6: Production, only after the user's approval.**

```bash
python3 dev/production.py backup
```

```bash
dev/install.sh
```

```bash
python3 dev/production.py compare
```

  Expected: no differences.
