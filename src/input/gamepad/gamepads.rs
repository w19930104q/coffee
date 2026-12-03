use crate::input::gamepad::{Axis, Button, Event, Id};
use crate::input::{Event as InputEvent, Input};

use std::collections::{HashMap, HashSet};

/// A simple gamepad input tracker.
///
/// You can use this as your [`Game::Input`] directly!
///
/// The state of every gamepad is tracked independently, per device session.
/// When a gamepad disconnects, all of its pressed buttons are released and
/// its axes and button values return to their defaults. A gamepad that
/// reconnects is tracked under a brand new [`Id`], even if it shows up on
/// the same slot as before, so its state never leaks into an old session.
///
/// [`Game::Input`]: ../trait.Game.html#associatedtype.Input
/// [`Id`]: struct.Id.html
#[derive(Debug, Clone)]
pub struct Gamepads {
    sessions: HashMap<Id, Session>,
}

#[derive(Debug, Clone, Default)]
struct Session {
    is_connected: bool,
    pressed_buttons: HashSet<Button>,
    released_buttons: HashSet<Button>,
    button_values: HashMap<Button, f32>,
    axis_values: HashMap<Axis, f32>,
}

impl Gamepads {
    /// Returns true if the gamepad with the given [`Id`] is currently
    /// connected.
    ///
    /// [`Id`]: struct.Id.html
    pub fn is_connected(&self, id: Id) -> bool {
        self.sessions
            .get(&id)
            .map(|session| session.is_connected)
            .unwrap_or(false)
    }

    /// Returns an iterator over the [`Id`]s of the currently connected
    /// gamepads.
    ///
    /// [`Id`]: struct.Id.html
    pub fn connected(&self) -> impl Iterator<Item = Id> + '_ {
        self.sessions
            .iter()
            .filter(|(_, session)| session.is_connected)
            .map(|(id, _)| *id)
    }

    /// Returns true if the given button is currently pressed on the gamepad
    /// with the given [`Id`].
    ///
    /// [`Id`]: struct.Id.html
    pub fn is_button_pressed(&self, id: Id, button: Button) -> bool {
        self.sessions
            .get(&id)
            .map(|session| session.pressed_buttons.contains(&button))
            .unwrap_or(false)
    }

    /// Returns true if the given button was released on the gamepad with the
    /// given [`Id`] during the last interaction.
    ///
    /// A disconnection releases every pressed button.
    ///
    /// [`Id`]: struct.Id.html
    pub fn was_button_released(&self, id: Id, button: Button) -> bool {
        self.sessions
            .get(&id)
            .map(|session| session.released_buttons.contains(&button))
            .unwrap_or(false)
    }

    /// Returns the current value of the given button on the gamepad with the
    /// given [`Id`], or `0.0` by default.
    ///
    /// [`Id`]: struct.Id.html
    pub fn button_value(&self, id: Id, button: Button) -> f32 {
        self.sessions
            .get(&id)
            .and_then(|session| session.button_values.get(&button))
            .cloned()
            .unwrap_or(0.0)
    }

    /// Returns the current value of the given axis on the gamepad with the
    /// given [`Id`], or `0.0` by default.
    ///
    /// [`Id`]: struct.Id.html
    pub fn axis_value(&self, id: Id, axis: Axis) -> f32 {
        self.sessions
            .get(&id)
            .and_then(|session| session.axis_values.get(&axis))
            .cloned()
            .unwrap_or(0.0)
    }
}

impl Input for Gamepads {
    fn new() -> Gamepads {
        Gamepads {
            sessions: HashMap::new(),
        }
    }

    fn update(&mut self, event: InputEvent) {
        match event {
            InputEvent::Gamepad { id, event, .. } => match event {
                Event::Connected => {
                    let _ = self.sessions.insert(
                        id,
                        Session {
                            is_connected: true,
                            ..Session::default()
                        },
                    );
                }
                Event::Disconnected => {
                    let session = self
                        .sessions
                        .entry(id)
                        .or_insert_with(Session::default);

                    session.is_connected = false;

                    // Release everything: pressed buttons become released,
                    // axes and button values return to their defaults.
                    let pressed = std::mem::take(&mut session.pressed_buttons);
                    session.released_buttons.extend(pressed);
                    session.button_values.clear();
                    session.axis_values.clear();
                }
                Event::ButtonPressed(button) => {
                    let session = self
                        .sessions
                        .entry(id)
                        .or_insert_with(Session::default);

                    let _ = session.pressed_buttons.insert(button);
                    let _ = session.button_values.insert(button, 1.0);
                }
                Event::ButtonReleased(button) => {
                    let session = self
                        .sessions
                        .entry(id)
                        .or_insert_with(Session::default);

                    let _ = session.pressed_buttons.remove(&button);
                    let _ = session.released_buttons.insert(button);
                    let _ = session.button_values.insert(button, 0.0);
                }
                Event::ButtonChanged(button, value) => {
                    let _ = self
                        .sessions
                        .entry(id)
                        .or_insert_with(Session::default)
                        .button_values
                        .insert(button, value);
                }
                Event::AxisChanged(axis, value) => {
                    let _ = self
                        .sessions
                        .entry(id)
                        .or_insert_with(Session::default)
                        .axis_values
                        .insert(axis, value);
                }
            },
            InputEvent::Keyboard { .. } => {
                // Ignore keyboard events...
            }
            InputEvent::Mouse { .. } => {
                // Ignore mouse events...
            }
            InputEvent::Window { .. } => {
                // Ignore window events...
            }
        }
    }

    fn clear(&mut self) {
        // Sessions of disconnected gamepads are dropped once their final
        // releases have been observed during an interaction.
        self.sessions.retain(|_, session| session.is_connected);

        for session in self.sessions.values_mut() {
            session.released_buttons.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::gamepad::{Connection, Sessions};

    use std::time::SystemTime;

    fn event(id: Id, event: Event) -> InputEvent {
        InputEvent::Gamepad {
            id,
            event,
            time: SystemTime::now(),
        }
    }

    #[test]
    fn disconnect_releases_buttons_and_zeroes_axes() {
        let mut sessions = Sessions::new();
        let mut gamepads = Gamepads::new();

        // Two gamepads connect on different slots.
        let pad_a = sessions.process(0, Connection::Connected);
        let pad_b = sessions.process(1, Connection::Connected);
        gamepads.update(event(pad_a, Event::Connected));
        gamepads.update(event(pad_b, Event::Connected));

        // Both gamepads are used: buttons are pressed and axes are moved.
        gamepads.update(event(pad_a, Event::ButtonPressed(Button::South)));
        gamepads
            .update(event(pad_a, Event::AxisChanged(Axis::LeftStickX, 0.5)));
        gamepads.update(event(
            pad_a,
            Event::ButtonChanged(Button::RightTrigger, 0.8),
        ));
        gamepads.update(event(pad_b, Event::ButtonPressed(Button::East)));
        gamepads.update(event(pad_b, Event::AxisChanged(Axis::RightZ, -0.25)));

        // Gamepad A disconnects: its whole state must be released...
        let gone = sessions.process(0, Connection::Disconnected);
        assert_eq!(gone, pad_a);
        gamepads.update(event(gone, Event::Disconnected));

        assert!(!gamepads.is_connected(pad_a));
        assert!(!gamepads.is_button_pressed(pad_a, Button::South));
        assert!(gamepads.was_button_released(pad_a, Button::South));
        assert_eq!(gamepads.button_value(pad_a, Button::RightTrigger), 0.0);
        assert_eq!(gamepads.axis_value(pad_a, Axis::LeftStickX), 0.0);

        // ...while gamepad B is left completely untouched.
        assert!(gamepads.is_connected(pad_b));
        assert!(gamepads.is_button_pressed(pad_b, Button::East));
        assert!(!gamepads.was_button_released(pad_b, Button::East));
        assert_eq!(gamepads.axis_value(pad_b, Axis::RightZ), -0.25);

        // The releases of gamepad A are consumed by the next interaction.
        gamepads.clear();
        assert!(!gamepads.was_button_released(pad_a, Button::South));
        assert!(gamepads.is_button_pressed(pad_b, Button::East));
    }

    #[test]
    fn reconnect_and_same_slot_replacement_start_fresh_sessions() {
        let mut sessions = Sessions::new();
        let mut gamepads = Gamepads::new();

        // Two gamepads connect; the first one is actively used.
        let pad_a = sessions.process(0, Connection::Connected);
        let pad_b = sessions.process(1, Connection::Connected);
        gamepads.update(event(pad_a, Event::Connected));
        gamepads.update(event(pad_b, Event::Connected));
        gamepads.update(event(pad_a, Event::ButtonPressed(Button::South)));
        gamepads
            .update(event(pad_a, Event::AxisChanged(Axis::LeftStickX, 1.0)));

        // Both gamepads disconnect.
        for pad in &[pad_a, pad_b] {
            let slot = if *pad == pad_a { 0 } else { 1 };
            let gone = sessions.process(slot, Connection::Disconnected);
            assert_eq!(gone, *pad);
            gamepads.update(event(gone, Event::Disconnected));
        }
        gamepads.clear();

        // A gamepad reconnects on slot 0: it must be a new session, and the
        // state of the old session must not leak into it.
        let reconnected = sessions.process(0, Connection::Connected);
        assert_ne!(reconnected, pad_a);
        assert_ne!(reconnected, pad_b);
        gamepads.update(event(reconnected, Event::Connected));

        assert!(gamepads.is_connected(reconnected));
        assert!(!gamepads.is_button_pressed(reconnected, Button::South));
        assert!(!gamepads.was_button_released(reconnected, Button::South));
        assert_eq!(gamepads.axis_value(reconnected, Axis::LeftStickX), 0.0);

        // The old session stays released and zeroed.
        assert!(!gamepads.is_connected(pad_a));
        assert!(!gamepads.is_button_pressed(pad_a, Button::South));
        assert_eq!(gamepads.axis_value(pad_a, Axis::LeftStickX), 0.0);

        // A different gamepad replaces the old one on slot 1.
        let replacement = sessions.process(1, Connection::Connected);
        assert_ne!(replacement, pad_b);
        assert_ne!(replacement, reconnected);
        gamepads.update(event(replacement, Event::Connected));

        // Each session is isolated: using the replacement does not affect
        // the reconnected gamepad nor the previous tenants of the slots.
        gamepads.update(event(replacement, Event::ButtonPressed(Button::East)));
        gamepads
            .update(event(replacement, Event::AxisChanged(Axis::RightZ, 0.75)));

        assert!(gamepads.is_button_pressed(replacement, Button::East));
        assert!(!gamepads.is_button_pressed(reconnected, Button::East));
        assert!(!gamepads.is_button_pressed(pad_b, Button::East));
        assert_eq!(gamepads.axis_value(replacement, Axis::RightZ), 0.75);
        assert_eq!(gamepads.axis_value(reconnected, Axis::RightZ), 0.0);
        assert_eq!(gamepads.axis_value(pad_b, Axis::RightZ), 0.0);

        // Exactly the two live sessions are reported as connected.
        assert_eq!(gamepads.connected().count(), 2);
        assert!(gamepads.is_connected(reconnected));
        assert!(gamepads.is_connected(replacement));
    }

    #[test]
    fn other_input_events_are_ignored() {
        let mut gamepads = Gamepads::new();

        gamepads.update(InputEvent::Keyboard(
            crate::input::keyboard::Event::TextEntered { character: 'a' },
        ));

        assert_eq!(gamepads.connected().count(), 0);
    }
}
