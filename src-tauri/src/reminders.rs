//! Local notifications for tasks due at a time of day, and for lectures that end. macOS holds the schedule itself,
//! so they arrive on time without a timer here, and even after Picu quits.

use std::sync::{Mutex, OnceLock, PoisonError};

use block2::{DynBlock, RcBlock};
use chrono::{Datelike, Timelike};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSDateComponents, NSError, NSString, ns_string};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNCalendarNotificationTrigger, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSound,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use picu_core::Reminder;
use picu_core::lectures::REMINDER as LECTURE;
use tauri::AppHandle;

/// macOS keeps a limited number of pending notifications. The rest follow as these pass.
const LIMIT: usize = 50;

static APP: OnceLock<AppHandle> = OnceLock::new();
static SCHEDULED: Mutex<Option<Vec<Reminder>>> = Mutex::new(None);

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Delegate does not implement Drop.
    #[unsafe(super(NSObject))]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Without this, nothing is shown while Picu itself is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            if let Some(app) = APP.get() {
                let handle = app.clone();
                let id = response.notification().request().identifier().to_string();
                let _ = app.run_on_main_thread(move || {
                    crate::show(&handle);
                    if let Some(lecture) = id.strip_prefix(LECTURE) {
                        crate::lectures::clicked(&handle, lecture);
                    }
                });
            }
            done.call(());
        }
    }
);

/// `None` outside an app bundle, where macOS has no notifications and would abort.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

pub fn setup(app: &AppHandle) {
    let Some(center) = center() else { return };
    let _ = APP.set(app.clone());
    // SAFETY: `Delegate` has no state to initialize beyond NSObject.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center only keeps a weak reference, and the delegate lives as long as the app.
    std::mem::forget(delegate);
}

/// Makes the pending notifications match `reminders`, which are sorted by time.
pub fn schedule(mut reminders: Vec<Reminder>) {
    let Some(center) = center() else { return };
    reminders.truncate(LIMIT);
    let mut scheduled = SCHEDULED.lock().unwrap_or_else(PoisonError::into_inner);
    let old = match &*scheduled {
        // A previous run may have left anything behind.
        None => {
            center.removeAllPendingNotificationRequests();
            &[]
        }
        Some(old) => old.as_slice(),
    };
    let gone: Vec<_> = old
        .iter()
        .filter(|o| o.at > chrono::Local::now() && !reminders.iter().any(|r| r.id == o.id))
        .map(|o| NSString::from_str(&o.id))
        .collect();
    if !gone.is_empty() {
        center.removePendingNotificationRequestsWithIdentifiers(&NSArray::from_retained_slice(&gone));
    }
    // Equal instants in another time zone are not the same: macOS was given the time on the clock.
    let same = |a: &Reminder, b: &Reminder| a == b && a.at.offset() == b.at.offset();
    let new: Vec<_> = reminders.iter().filter(|r| !old.iter().any(|o| same(o, r))).cloned().collect();
    *scheduled = Some(reminders);
    drop(scheduled);
    if new.is_empty() {
        return;
    }
    // Asks once, the first time there is something to announce. macOS refuses requests made
    // before the answer, which may take minutes, so only what is still wanted by then is added.
    let answered = RcBlock::new(move |granted: Bool, _: *mut NSError| {
        let mut scheduled = SCHEDULED.lock().unwrap_or_else(PoisonError::into_inner);
        if !granted.as_bool() {
            // The next change tries again, in case the user allows it in System Settings.
            *scheduled = None;
            return;
        }
        for reminder in new.iter().filter(|r| scheduled.as_ref().is_some_and(|s| s.contains(r))) {
            UNUserNotificationCenter::currentNotificationCenter()
                .addNotificationRequest_withCompletionHandler(&request(reminder), None);
        }
    });
    let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
    center.requestAuthorizationWithOptions_completionHandler(options, &answered);
}

/// The ID is the identifier, so a moved task or lecture replaces its earlier notification.
fn request(reminder: &Reminder) -> Retained<UNNotificationRequest> {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&reminder.title));
    content.setBody(&NSString::from_str(&reminder.body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    content.setThreadIdentifier(ns_string!("due"));
    let at = NSDateComponents::new();
    at.setYear(reminder.at.year() as isize);
    at.setMonth(reminder.at.month() as isize);
    at.setDay(reminder.at.day() as isize);
    at.setHour(reminder.at.hour() as isize);
    at.setMinute(reminder.at.minute() as isize);
    let trigger = UNCalendarNotificationTrigger::triggerWithDateMatchingComponents_repeats(&at, false);
    UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&reminder.id),
        &content,
        Some(&trigger),
    )
}
