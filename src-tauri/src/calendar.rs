//! Shows dated tasks in one macOS calendar through EventKit. macOS passes them on to the account that the
//! calendar belongs to. Runs on a thread of its own, because EventKit may block.

use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use block2::RcBlock;
use chrono::{DateTime, Days, Local, NaiveDate, NaiveTime, TimeDelta, Utc};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::Bool;
use objc2_event_kit::{EKCalendar, EKEntityType, EKEvent, EKEventAvailability, EKEventStore, EKSpan};
use objc2_foundation::{NSArray, NSBundle, NSDate, NSError, NSString};
use picu_core::Status;
use picu_core::calendar::{Calendar as Tasks, Change, Event, Span};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::config;

/// Lets a burst of edits become one round.
const DEBOUNCE: Duration = Duration::from_secs(2);
/// How long a change made in the calendar itself can last.
const TICK: Duration = Duration::from_secs(15 * 60);
/// A little wider than the range in which the core makes events. EventKit allows four years.
const PAST: Days = Days::new(370);
const FUTURE: Days = Days::new(740);

enum Message {
    Changed,
    /// The calendar to write to, or `None` to stop.
    Switch(Option<String>),
}

pub struct Calendar {
    messages: Sender<Message>,
    /// `None` while the feature is off.
    status: Mutex<Option<Status>>,
}

pub fn setup(app: &AppHandle, dir: &Path) -> std::io::Result<()> {
    // An unreadable file is reported by the Notion sync, which cannot run without it.
    let name = config::enabled(&config::read(dir).unwrap_or_default()["calendar"], "name");
    let status = name.as_ref().map(|_| Status::Pending { count: 0 });
    let (messages, receiver) = channel();
    app.manage(Calendar { messages, status: Mutex::new(status) });
    let (app, dir) = (app.clone(), dir.to_owned());
    std::thread::Builder::new().name("calendar".into()).spawn(move || run(&app, &dir, name, &receiver))?;
    Ok(())
}

/// The tasks may have changed.
pub fn changed(app: &AppHandle) {
    let _ = app.state::<Calendar>().messages.send(Message::Changed);
}

/// The status, `None` if it is off, after switching it if `on` is given.
#[tauri::command]
pub fn calendar(app: AppHandle, state: State<Calendar>, on: Option<bool>) -> Result<Option<Status>, String> {
    let mut status = state.status.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(on) = on {
        let dir = crate::data_dir(&app).map_err(|e| e.to_string())?;
        let failed = |e: std::io::Error| format!("Pengaturan Calendar tidak tersimpan: {e}");
        let name = config::name(&config::read(&dir).map_err(failed)?["calendar"], "name");
        config::set(&dir, "calendar", json!({ "name": name, "enabled": on })).map_err(failed)?;
        *status = on.then_some(Status::Pending { count: 0 });
        let _ = state.messages.send(Message::Switch(on.then_some(name)));
    }
    Ok(status.clone())
}

fn run(app: &AppHandle, dir: &Path, mut name: Option<String>, messages: &Receiver<Message>) {
    let mut tasks = None;
    loop {
        match &name {
            Some(name) => {
                let result = autoreleasepool(|_| round(dir, name, &mut tasks));
                publish(app, result.unwrap_or_else(|reason| Status::Failed { count: 0, reason }));
            }
            None => {
                // Gives up the lock.
                tasks = None;
                // The last word, in case a status was still on its way to the window.
                let _ = app.emit("calendar", None::<Status>);
            }
        }
        let mut next = Instant::now() + TICK;
        loop {
            match messages.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Message::Changed) => {}
                Ok(Message::Switch(to)) => name = to,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // Counted from the first change: a busy Notion sync would otherwise put it off again and again.
            next = next.min(Instant::now() + DEBOUNCE);
        }
    }
}

/// Reads the calendar and writes what differs. Nothing is written unless everything could be read.
fn round(dir: &Path, name: &str, tasks: &mut Option<Tasks>) -> Result<Status, String> {
    if tasks.is_none() {
        *tasks = Some(Tasks::open(&dir.join("picu.db")).map_err(|e| e.to_string())?);
    }
    let Some(tasks) = tasks else { unreachable!("opened above") };
    let store = open()?;
    let calendar = find(&store, name)?;
    let today = Local::now().date_naive();
    let found = events(&store, &calendar, today);
    let known: Vec<Event> = found.iter().map(|event| read(event)).collect();
    let mut errors = Vec::new();
    for change in tasks.plan(&known, today).map_err(|e| e.to_string())? {
        // Each one is committed by itself, so that a bad one cannot hold up the others.
        // SAFETY: every event here belongs to `store`.
        let result = unsafe {
            match change {
                Change::Create(event) => {
                    let new = EKEvent::eventWithEventStore(&store);
                    new.setCalendar(Some(&calendar));
                    write(&new, &event);
                    store.saveEvent_span_commit_error(&new, EKSpan::ThisEvent, true)
                }
                Change::Update(index, event) => {
                    write(&found[index], &event);
                    store.saveEvent_span_commit_error(&found[index], EKSpan::ThisEvent, true)
                }
                Change::Delete(index) => {
                    store.removeEvent_span_commit_error(&found[index], EKSpan::ThisEvent, true)
                }
            }
        };
        if let Err(error) = result {
            errors.push(error.localizedDescription().to_string());
        }
    }
    Ok(match errors.first() {
        None => Status::Synced,
        Some(first) => {
            let count = errors.len() as u32;
            Status::Failed { count, reason: format!("{count} acara tidak bisa ditulis ke Calendar: {first}") }
        }
    })
}

/// A new store every round: without a run loop on this thread, an old one may miss changes made elsewhere.
fn open() -> Result<Retained<EKEventStore>, String> {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return Err("Calendar hanya bisa dipakai dari Picu.app".into());
    }
    // SAFETY: the block stays alive until it has answered.
    let store = unsafe { EKEventStore::new() };
    let (answer, granted) = channel();
    let done = RcBlock::new(move |ok: Bool, _: *mut NSError| {
        let _ = answer.send(ok.as_bool());
    });
    unsafe { store.requestFullAccessToEventsWithCompletion(RcBlock::as_ptr(&done)) };
    // macOS asks only once, and answers at once from then on.
    if granted.recv() == Ok(true) {
        Ok(store)
    } else {
        Err("Picu belum diizinkan membuka Calendar. Pilih Full Access untuk Picu di System Settings > \
             Privacy & Security > Calendars, lalu buka Picu lagi"
            .into())
    }
}

fn find(store: &EKEventStore, name: &str) -> Result<Retained<EKCalendar>, String> {
    // SAFETY: plain reads.
    let all = unsafe { store.calendarsForEntityType(EKEntityType::Event) };
    let mut named =
        all.iter().filter(|c| unsafe { c.allowsContentModifications() && c.title().to_string() == name });
    match (named.next(), named.next()) {
        (Some(calendar), None) => Ok(calendar),
        (None, _) => Err(format!(
            "Kalender \"{name}\" tidak ditemukan. Buat di Google Calendar, lalu pastikan tampil di aplikasi Calendar"
        )),
        _ => Err(format!("Ada lebih dari satu kalender bernama \"{name}\". Sisakan satu")),
    }
}

fn events(store: &EKEventStore, calendar: &EKCalendar, today: NaiveDate) -> Vec<Retained<EKEvent>> {
    let (from, to) = (instant(today - PAST, NaiveTime::MIN), instant(today + FUTURE, NaiveTime::MIN));
    // SAFETY: the predicate comes from the same store.
    unsafe {
        let calendars = NSArray::from_slice(&[calendar]);
        let range =
            store.predicateForEventsWithStartDate_endDate_calendars(&date(from), &date(to), Some(&calendars));
        store.eventsMatchingPredicate(&range).to_vec()
    }
}

fn read(event: &EKEvent) -> Event {
    // SAFETY: plain reads.
    unsafe {
        let (start, end) = (time(&event.startDate()), time(&event.endDate()));
        let day = |at: DateTime<Utc>| at.with_timezone(&Local).date_naive();
        Event {
            title: event.title().to_string(),
            span: if event.isAllDay() { Span::Days(day(start), day(end)) } else { Span::Time(start, end) },
            notes: event.notes().map(|notes| notes.to_string()).unwrap_or_default(),
        }
    }
}

fn write(to: &EKEvent, event: &Event) {
    let whole_days = matches!(event.span, Span::Days(..));
    let (start, end) = match event.span {
        // At midnight of the last day, that day would be lost.
        Span::Days(first, last) => {
            let next = instant(last + Days::new(1), NaiveTime::MIN);
            (instant(first, NaiveTime::MIN), next - TimeDelta::seconds(1))
        }
        Span::Time(start, end) => (start, end),
    };
    // Written but not compared: some calendars do not keep it, and those would be written to forever.
    let availability = if whole_days { EKEventAvailability::Free } else { EKEventAvailability::Busy };
    // SAFETY: plain writes. Nothing leaves this process before the event is saved.
    unsafe {
        to.setTitle(Some(&NSString::from_str(&event.title)));
        to.setAllDay(whole_days);
        to.setStartDate(Some(&date(start)));
        to.setEndDate(Some(&date(end)));
        to.setAvailability(availability);
        to.setNotes(Some(&NSString::from_str(&event.notes)));
    }
}

/// A time skipped by a clock change moves on an hour.
fn instant(day: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    let local = day.and_time(time);
    let at = local.and_local_timezone(Local).earliest();
    at.or_else(|| (local + TimeDelta::hours(1)).and_local_timezone(Local).earliest())
        .map_or_else(|| local.and_utc(), |at| at.to_utc())
}

fn date(at: DateTime<Utc>) -> Retained<NSDate> {
    NSDate::dateWithTimeIntervalSince1970(at.timestamp() as f64)
}

fn time(date: &NSDate) -> DateTime<Utc> {
    DateTime::from_timestamp(date.timeIntervalSince1970().floor() as i64, 0).unwrap_or_default()
}

fn publish(app: &AppHandle, status: Status) {
    {
        let state = app.state::<Calendar>();
        let mut current = state.status.lock().unwrap_or_else(PoisonError::into_inner);
        // It may have been switched off a moment ago.
        if current.is_none() {
            return;
        }
        *current = Some(status.clone());
    }
    let _ = app.emit("calendar", Some(status));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_reads_back_the_same() {
        let day = |text: &str| text.parse::<NaiveDate>().unwrap();
        let at = |time: &str| instant(day("2026-12-28"), time.parse().unwrap());
        // Never saved, so this needs no permission and leaves nothing behind.
        let store = unsafe { EKEventStore::new() };
        for span in [
            Span::Days(day("2026-12-28"), day("2026-12-28")),
            Span::Days(day("2026-12-29"), day("2026-12-31")),
            Span::Time(at("09:00:00"), at("09:30:00")),
        ] {
            let event = Event { title: "☁️ Rapat".into(), span, notes: "picu-id: a".into() };
            let new = unsafe { EKEvent::eventWithEventStore(&store) };
            write(&new, &event);
            assert_eq!(read(&new), event);
        }
    }
}
