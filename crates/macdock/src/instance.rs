//! One dock per session. Starting MacDock again opens the settings of the one
//! that is running. Uses the same bus name as the Qt version, so the two
//! cannot run at the same time either.

use futures::channel::mpsc::UnboundedSender;
use std::collections::HashMap;
use zbus::blocking::{Connection, connection};
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::zvariant::OwnedValue;

const NAME: &str = "macdock.macdock";
const PATH: &str = "/macdock/macdock";

struct Service(UnboundedSender<()>);

#[zbus::interface(name = "org.freedesktop.Application")]
impl Service {
    fn activate(&self, _platform_data: HashMap<String, OwnedValue>) {
        self.0.unbounded_send(()).ok();
    }
    fn open(&self, _uris: Vec<String>, _platform_data: HashMap<String, OwnedValue>) {
        self.0.unbounded_send(()).ok();
    }
    fn activate_action(
        &self,
        _name: String,
        _parameter: Vec<OwnedValue>,
        _platform_data: HashMap<String, OwnedValue>,
    ) {
        self.0.unbounded_send(()).ok();
    }
}

/// The connection that holds the name, or nothing when another dock has it and
/// was asked to show its settings.
pub fn claim(settings: UnboundedSender<()>) -> zbus::Result<Option<Connection>> {
    let bus = connection::Builder::session()?.serve_at(PATH, Service(settings))?.build()?;
    let reply = match bus.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()) {
        Err(zbus::Error::NameTaken) => RequestNameReply::Exists,
        other => other?,
    };
    if matches!(reply, RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) {
        return Ok(Some(bus));
    }
    let nothing: HashMap<String, OwnedValue> = HashMap::new();
    bus.call_method(Some(NAME), PATH, Some("org.freedesktop.Application"), "Activate", &(nothing,))?;
    Ok(None)
}
