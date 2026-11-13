use core::fmt::Debug;

use notify_rust::Notification;
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::{Layer, layer::Context};

#[derive(Default)]
struct NotificationFields {
    /// Only events that set a title become notifications.
    title: Option<String>,
    message: Option<String>,
}

// tracing hands over an event's fields one by one through the `record_*` method for its value's type.
// fields without a matching name are left out.
impl Visit for NotificationFields {
    // `title = "Starting Steam"` is a `&str`, so it arrives here.
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "title" {
            self.title = Some(value.to_owned());
        }
    }

    // every type without its own `record_*` ends up here, which ignores everything but `message`.
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        // the formatted message arrives as `fmt::Arguments`, through `Debug`.
        if field.name() == "message" {
            self.message = Some(format!("{value:?}"));
        }
    }
}

/// Shows events that carry a `title` field as desktop notifications.
pub struct Notifications;

// a Layer sits in the subbscriber next to the terminal output and sees every event logged
impl<S: Subscriber> Layer<S> for Notifications {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut fields = NotificationFields::default();
        // calls the `Visit` methods once per field of this event
        event.record(&mut fields);

        if let Some(title) = fields.title
            && let Some(message) = fields.message
        {
            let shown = Notification::new()
                .appname("Mod Organizer 2")
                .summary(&title)
                .body(&message)
                .show();

            // carries no title so it doesn't loop back to here.
            if let Err(error) = shown {
                tracing::warn!(%error, "failed to show a notification");
            }
        }
    }
}
