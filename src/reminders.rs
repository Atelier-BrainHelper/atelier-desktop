//! Handing the reminders to the system, which rings them (ADR 0054).
//!
//! The app doesn't watch the clock: after each save it gives the system the
//! whole list of reminders to come, which replaces the previous one. So
//! they ring even once Atelier is closed.
//!
//! Only macOS schedules them, and only for the app bundle (`Atelier.app`):
//! a bare `cargo run` has no identity to notify under, so nothing happens.
//! Linux rings nothing yet.
//!
//! A notification shows **the page's title only**: the system keeps it
//! outside the encrypted workspace.

use atelier_core::CalendarDate;

/// The most reminders handed to the system, which keeps no more pending:
/// the soonest ones. The next saves hand over the following ones.
pub const MOST_PLANNED: usize = 64;

/// One notification to ring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedReminder {
    /// What identifies it: the page's id, `/`, then when it rings. A click
    /// on the notification gives it back.
    pub tag: String,
    /// The page's title.
    pub title: String,
    /// The day and time it rings, on the computer's clock.
    pub rings_at: CalendarDate,
}

/// What rings the reminders: the system in the app, a recorder in the
/// tests.
pub trait ReminderScheduler {
    /// Replaces every reminder still pending with `reminders`.
    fn replace_all(&self, reminders: &[PlannedReminder]);
}

/// The system's notification centre.
pub struct SystemReminders;

#[cfg(target_os = "macos")]
impl ReminderScheduler for SystemReminders {
    fn replace_all(&self, reminders: &[PlannedReminder]) {
        macos::replace_all(reminders.to_vec());
    }
}

#[cfg(not(target_os = "macos"))]
impl ReminderScheduler for SystemReminders {
    fn replace_all(&self, _reminders: &[PlannedReminder]) {}
}

#[cfg(target_os = "macos")]
mod macos {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSBundle, NSDateComponents, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNCalendarNotificationTrigger, UNMutableNotificationContent,
        UNNotificationRequest, UNNotificationSound, UNUserNotificationCenter,
    };

    use super::PlannedReminder;

    pub(super) fn replace_all(reminders: Vec<PlannedReminder>) {
        // Outside an app bundle, asking for the notification centre aborts
        // the process.
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return;
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        if reminders.is_empty() {
            center.removeAllPendingNotificationRequests();
            return;
        }
        // The first time, macOS asks the user; the reminders are added once
        // it has answered. Removing happens there too, so that two saves in
        // a row leave only the last list.
        let schedule = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
            if !granted.as_bool() {
                log::info!("reminders not scheduled: notifications are not allowed");
                return;
            }
            let center = UNUserNotificationCenter::currentNotificationCenter();
            center.removeAllPendingNotificationRequests();
            for reminder in &reminders {
                add(&center, reminder);
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &schedule,
        );
    }

    fn add(center: &UNUserNotificationCenter, reminder: &PlannedReminder) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&reminder.title));
        content.setBody(&NSString::from_str("Reminder"));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        // A date with no time zone: it rings at that time wherever the
        // computer is then.
        let date = reminder.rings_at;
        let when = NSDateComponents::new();
        when.setYear(date.year() as isize);
        when.setMonth(date.month() as isize);
        when.setDay(date.day() as isize);
        if let Some(time) = date.time() {
            when.setHour(time.hour() as isize);
            when.setMinute(time.minute() as isize);
        }
        let trigger =
            UNCalendarNotificationTrigger::triggerWithDateMatchingComponents_repeats(&when, false);
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&reminder.tag),
            &content,
            Some(&trigger),
        );
        center.addNotificationRequest_withCompletionHandler(&request, None);
    }
}
