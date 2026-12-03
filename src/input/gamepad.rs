//! Listen to gamepad events.

mod event;
mod gamepads;

pub use event::Event;
pub use gamepads::Gamepads;

pub use gilrs::Axis;
pub use gilrs::Button;

use gilrs::Gilrs;
use std::collections::HashMap;
use std::convert::TryInto;
use std::time::SystemTime;

/// A gamepad identifier.
///
/// An [`Id`] is unique per device session: every time a gamepad connects, it
/// is given a brand new [`Id`], even if it shows up on the same slot as a
/// previously disconnected gamepad. This means an [`Id`] can never be reused
/// by a different physical device and stale state from an old session can
/// never leak into a new one.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct Id {
    slot: usize,
    session: u64,
}

/// The kind of a raw gamepad event, as far as session tracking is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Connection {
    Connected,
    Disconnected,
    StateChange,
}

impl From<&gilrs::EventType> for Connection {
    fn from(event_type: &gilrs::EventType) -> Connection {
        match event_type {
            gilrs::EventType::Connected => Connection::Connected,
            gilrs::EventType::Disconnected => Connection::Disconnected,
            _ => Connection::StateChange,
        }
    }
}

/// Maps raw device slots to session-scoped gamepad [`Id`]s.
///
/// `gilrs` reuses the same `GamepadId` when a gamepad reconnects on the same
/// slot. [`Sessions`] adds a session counter on top: a `Connected` event
/// always starts a new session, so events of a reconnected gamepad can be
/// told apart from the ones of its predecessor.
struct Sessions {
    next_session: u64,
    active: HashMap<usize, u64>,
}

impl Sessions {
    fn new() -> Sessions {
        Sessions {
            next_session: 0,
            active: HashMap::new(),
        }
    }

    fn process(&mut self, slot: usize, connection: Connection) -> Id {
        match connection {
            Connection::Connected => {
                let session = self.fresh_session();
                let _ = self.active.insert(slot, session);

                Id { slot, session }
            }
            Connection::Disconnected => {
                let session = match self.active.remove(&slot) {
                    Some(session) => session,
                    None => self.fresh_session(),
                };

                Id { slot, session }
            }
            Connection::StateChange => {
                let next_session = &mut self.next_session;
                let session = self.active.entry(slot).or_insert_with(|| {
                    let session = *next_session;
                    *next_session += 1;
                    session
                });

                Id {
                    slot,
                    session: *session,
                }
            }
        }
    }

    fn fresh_session(&mut self) -> u64 {
        let session = self.next_session;
        self.next_session += 1;
        session
    }
}

pub(crate) struct Tracker {
    context: Gilrs,
    sessions: Sessions,
}

impl Tracker {
    pub fn new() -> Option<Tracker> {
        match Gilrs::new() {
            Ok(context) => Some(Tracker {
                context,
                sessions: Sessions::new(),
            }),
            Err(gilrs::Error::NotImplemented(dummy_context)) => {
                // Use the dummy context as a fallback on unsupported platforms
                Some(Tracker {
                    context: dummy_context,
                    sessions: Sessions::new(),
                })
            }
            _ => {
                // Either `gilrs::error::InvalidAxisToBtn` has occured, or a
                // platform specific error has occured.
                None
            }
        }
    }

    pub fn next_event(&mut self) -> Option<(Id, Event, SystemTime)> {
        while let Some(gilrs::Event { id, event, time }) =
            self.context.next_event()
        {
            let id = self.sessions.process(id.into(), Connection::from(&event));

            match event.try_into() {
                Ok(gamepad_event) => {
                    return Some((id, gamepad_event, time));
                }
                Err(_) => {}
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_on_the_same_slot_starts_a_new_session() {
        let mut sessions = Sessions::new();

        let first = sessions.process(0, Connection::Connected);
        let pressed = sessions.process(0, Connection::StateChange);
        assert_eq!(pressed, first);

        let gone = sessions.process(0, Connection::Disconnected);
        assert_eq!(gone, first);

        let second = sessions.process(0, Connection::Connected);
        assert_ne!(second, first);

        let pressed = sessions.process(0, Connection::StateChange);
        assert_eq!(pressed, second);
    }

    #[test]
    fn sessions_are_tracked_independently_per_slot() {
        let mut sessions = Sessions::new();

        let first = sessions.process(0, Connection::Connected);
        let second = sessions.process(1, Connection::Connected);
        assert_ne!(first, second);

        // Disconnecting a slot does not disturb the session of another one.
        let gone = sessions.process(0, Connection::Disconnected);
        assert_eq!(gone, first);

        let still_connected = sessions.process(1, Connection::StateChange);
        assert_eq!(still_connected, second);

        // A replacement on the freed slot is a new session, while the
        // survivor keeps its own.
        let replacement = sessions.process(0, Connection::Connected);
        assert_ne!(replacement, first);
        assert_ne!(replacement, second);

        let still_connected = sessions.process(1, Connection::StateChange);
        assert_eq!(still_connected, second);
    }

    #[test]
    fn events_on_unknown_slots_are_given_a_consistent_session() {
        let mut sessions = Sessions::new();

        let id = sessions.process(3, Connection::StateChange);
        let again = sessions.process(3, Connection::StateChange);
        assert_eq!(again, id);

        let gone = sessions.process(3, Connection::Disconnected);
        assert_eq!(gone, id);
    }
}
