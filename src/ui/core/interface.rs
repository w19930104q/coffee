use std::hash::Hasher;
use stretch::result;

use crate::graphics::{Frame, Point};
use crate::ui::core::{self, Element, Event, Layout, MouseCursor};

pub struct Interface<'a, Message, Renderer> {
    hash: u64,
    root: Element<'a, Message, Renderer>,
    layout: result::Layout,
}

pub struct Cache {
    hash: u64,
    layout: result::Layout,
}

impl<'a, Message, Renderer> Interface<'a, Message, Renderer>
where
    Renderer: core::Renderer,
{
    pub fn compute(
        root: Element<'a, Message, Renderer>,
        renderer: &Renderer,
    ) -> Interface<'a, Message, Renderer> {
        let hasher = &mut twox_hash::XxHash::default();
        root.hash(hasher);

        let hash = hasher.finish();
        let layout = root.compute_layout(renderer);

        Interface { hash, root, layout }
    }

    pub fn compute_with_cache(
        root: Element<'a, Message, Renderer>,
        renderer: &Renderer,
        cache: Cache,
    ) -> Interface<'a, Message, Renderer> {
        let hasher = &mut twox_hash::XxHash::default();
        root.hash(hasher);

        let hash = hasher.finish();

        let layout = if hash == cache.hash {
            cache.layout
        } else {
            root.compute_layout(renderer)
        };

        Interface { hash, root, layout }
    }

    pub fn on_event(
        &mut self,
        event: Event,
        cursor_position: Point,
        messages: &mut Vec<Message>,
    ) {
        let Interface { root, layout, .. } = self;

        root.widget.on_event(
            event,
            Self::layout(layout),
            cursor_position,
            messages,
        );
    }

    pub fn draw(
        &self,
        renderer: &mut Renderer,
        frame: &mut Frame<'_>,
        cursor_position: Point,
    ) -> MouseCursor {
        let Interface { root, layout, .. } = self;

        let cursor =
            root.widget
                .draw(renderer, Self::layout(layout), cursor_position);

        renderer.flush(frame);

        self.capture_cursor(cursor)
    }

    /// Keeps the cursor in the grabbing state while a child owns a drag.
    ///
    /// Widget hover results are still used for drawing, but cursor feedback and
    /// the engine's cursor-taken bookkeeping must follow the capture session
    /// until the initiating control releases the pointer.
    pub(crate) fn capture_cursor(&self, cursor: MouseCursor) -> MouseCursor {
        if self.root.widget.captures_pointer() {
            MouseCursor::Grabbing
        } else {
            cursor
        }
    }

    pub fn cache(self) -> Cache {
        Cache {
            hash: self.hash,
            layout: self.layout,
        }
    }

    fn layout(layout: &result::Layout) -> Layout<'_> {
        Layout::new(layout, Point::new(0.0, 0.0))
    }
}

#[cfg(test)]
mod pointer_replay {
    use super::*;
    use crate::graphics::Rectangle;
    use crate::input::{self, mouse, window, ButtonState, Input as _};
    use crate::ui::core::{Hasher, Node, Style, Widget};
    use crate::ui::widget::{button, slider, Button, Column, Slider};
    use std::cell::Cell;
    use std::ops::RangeInclusive;
    use std::rc::Rc;

    #[derive(Debug)]
    struct MockRenderer;

    impl crate::ui::core::Renderer for MockRenderer {
        type Configuration = ();

        fn load(_: ()) -> crate::load::Task<Self> {
            crate::load::Task::succeed(|| MockRenderer)
        }

        fn explain(&mut self, _: &Layout<'_>, _: crate::graphics::Color) {}

        fn flush(&mut self, _: &mut Frame<'_>) {}
    }

    impl slider::Renderer for MockRenderer {
        fn draw(
            &mut self,
            cursor_position: Point,
            bounds: Rectangle<f32>,
            state: &slider::State,
            _range: RangeInclusive<f32>,
            _value: f32,
        ) -> MouseCursor {
            if state.is_dragging() {
                MouseCursor::Grabbing
            } else if bounds.contains(cursor_position) {
                MouseCursor::Grab
            } else {
                MouseCursor::OutOfBounds
            }
        }
    }

    impl button::Renderer for MockRenderer {
        fn draw(
            &mut self,
            cursor_position: Point,
            bounds: Rectangle<f32>,
            _state: &button::State,
            _label: &str,
            _class: button::Class,
        ) -> MouseCursor {
            if bounds.contains(cursor_position) {
                MouseCursor::Pointer
            } else {
                MouseCursor::OutOfBounds
            }
        }
    }

    impl crate::ui::widget::panel::Renderer for MockRenderer {
        fn draw(&mut self, _bounds: Rectangle<f32>) {}
    }

    #[derive(Debug)]
    struct EventSpy {
        presses: Rc<Cell<u32>>,
        moves: Rc<Cell<u32>>,
        releases: Rc<Cell<u32>>,
    }

    impl<Message> Widget<Message, MockRenderer> for EventSpy {
        fn node(&self, _renderer: &MockRenderer) -> Node {
            Node::new(Style::default().width(120).height(20))
        }

        fn on_event(
            &mut self,
            event: Event,
            _layout: Layout<'_>,
            _cursor_position: Point,
            _messages: &mut Vec<Message>,
        ) {
            match event {
                Event::Mouse(mouse::Event::Input {
                    state: ButtonState::Pressed,
                    ..
                }) => self.presses.set(self.presses.get() + 1),
                Event::Mouse(mouse::Event::Input {
                    state: ButtonState::Released,
                    ..
                }) => self.releases.set(self.releases.get() + 1),
                Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                    self.moves.set(self.moves.get() + 1)
                }
                _ => {}
            }
        }

        fn draw(
            &self,
            _renderer: &mut MockRenderer,
            _layout: Layout<'_>,
            _cursor_position: Point,
        ) -> MouseCursor {
            MouseCursor::OutOfBounds
        }

        fn hash(&self, _state: &mut Hasher) {}
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Message {
        Slider(f32),
        Apply,
    }

    fn feed_event(
        mouse: &mut mouse::Mouse,
        interface: &mut Interface<'_, Message, MockRenderer>,
        event: input::Event,
        position: Point,
        messages: &mut Vec<Message>,
    ) {
        mouse.update(event);

        if let Some(ui_event) = Event::from_input(event) {
            interface.on_event(ui_event, position, messages);
        }
    }

    fn observe_cursor(
        interface: &Interface<'_, Message, MockRenderer>,
        renderer: &mut MockRenderer,
        position: Point,
        mouse: &mut mouse::Mouse,
        previous: &mut MouseCursor,
    ) -> MouseCursor {
        let layout =
            Interface::<Message, MockRenderer>::layout(&interface.layout);
        let drawn = interface.root.widget.draw(renderer, layout, position);
        let next = interface.capture_cursor(drawn);

        if next != *previous {
            if next == MouseCursor::OutOfBounds {
                mouse.update(input::Event::Mouse(mouse::Event::CursorReturned));
            } else if *previous == MouseCursor::OutOfBounds {
                mouse.update(input::Event::Mouse(mouse::Event::CursorTaken));
            }

            *previous = next;
        }

        next
    }

    #[test]
    fn drag_session_stays_with_starting_slider_through_focus_and_repeat_release(
    ) {
        let mut slider_state = slider::State::new();
        let mut button_state = button::State::new();
        let spy_presses = Rc::new(Cell::new(0));
        let spy_moves = Rc::new(Cell::new(0));
        let spy_releases = Rc::new(Cell::new(0));

        let spy = EventSpy {
            presses: spy_presses.clone(),
            moves: spy_moves.clone(),
            releases: spy_releases.clone(),
        };

        let page = Column::new()
            .width(900)
            .height(500)
            .spacing(20)
            .push(crate::ui::widget::panel::Panel::new(
                Column::new().width(500).push(Slider::new(
                    &mut slider_state,
                    0.0..=100.0,
                    50.0,
                    Message::Slider,
                )),
            ))
            .push(
                Button::new(&mut button_state, "Apply")
                    .on_press(Message::Apply),
            )
            .push(Element::new(spy));

        let mut renderer = MockRenderer;
        let mut interface = Interface::compute(page.into(), &renderer);

        let root_layout =
            Interface::<Message, MockRenderer>::layout(&interface.layout);
        let panel_layout = root_layout.children().next().unwrap();
        let nested_layout = panel_layout.children().next().unwrap();
        let slider_bounds = nested_layout.children().next().unwrap().bounds();
        let button_bounds = root_layout.children().nth(1).unwrap().bounds();

        let center_y = slider_bounds.y + slider_bounds.height / 2.0;
        let press =
            Point::new(slider_bounds.x + slider_bounds.width / 2.0, center_y);
        let beyond_slider =
            Point::new(slider_bounds.x + slider_bounds.width + 20.0, center_y);
        let outside_window = Point::new(950.0, center_y);
        let back_inside =
            Point::new(slider_bounds.x + slider_bounds.width * 0.25, center_y);
        let beyond_again =
            Point::new(slider_bounds.x + slider_bounds.width + 120.0, center_y);

        assert!(slider_bounds.contains(press));
        assert!(!slider_bounds.contains(beyond_slider));
        assert!(!button_bounds.contains(press));

        let mut messages = Vec::new();
        let mut mouse = mouse::Mouse::new();
        let mut cursor_state = MouseCursor::OutOfBounds;

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::Input {
                button: mouse::Button::Left,
                state: ButtonState::Pressed,
            }),
            press,
            &mut messages,
        );

        let cursor = observe_cursor(
            &interface,
            &mut renderer,
            press,
            &mut mouse,
            &mut cursor_state,
        );
        assert_eq!(cursor, MouseCursor::Grabbing);
        assert!(mouse.is_cursor_taken());
        assert!(mouse.is_button_pressed(mouse::Button::Left));
        assert!(
            interface.capture_cursor(MouseCursor::Pointer)
                == MouseCursor::Grabbing
        );

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::CursorMoved {
                x: beyond_slider.x,
                y: beyond_slider.y,
            }),
            beyond_slider,
            &mut messages,
        );
        assert_eq!(
            observe_cursor(
                &interface,
                &mut renderer,
                beyond_slider,
                &mut mouse,
                &mut cursor_state,
            ),
            MouseCursor::Grabbing
        );

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::CursorMoved {
                x: outside_window.x,
                y: outside_window.y,
            }),
            outside_window,
            &mut messages,
        );

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Window(window::Event::Unfocused),
            outside_window,
            &mut messages,
        );
        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::CursorLeft),
            outside_window,
            &mut messages,
        );

        assert!(!mouse.is_cursor_within_window());
        assert!(mouse.is_button_pressed(mouse::Button::Left));
        assert_eq!(
            observe_cursor(
                &interface,
                &mut renderer,
                outside_window,
                &mut mouse,
                &mut cursor_state,
            ),
            MouseCursor::Grabbing
        );
        assert!(mouse.is_cursor_taken());

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Window(window::Event::Focused),
            back_inside,
            &mut messages,
        );
        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::CursorEntered),
            back_inside,
            &mut messages,
        );
        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::CursorMoved {
                x: back_inside.x,
                y: back_inside.y,
            }),
            back_inside,
            &mut messages,
        );

        assert!(mouse.is_cursor_within_window());
        assert_eq!(
            observe_cursor(
                &interface,
                &mut renderer,
                back_inside,
                &mut mouse,
                &mut cursor_state,
            ),
            MouseCursor::Grabbing
        );

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::CursorMoved {
                x: beyond_again.x,
                y: beyond_again.y,
            }),
            beyond_again,
            &mut messages,
        );

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::Input {
                button: mouse::Button::Left,
                state: ButtonState::Released,
            }),
            beyond_again,
            &mut messages,
        );

        let final_cursor = observe_cursor(
            &interface,
            &mut renderer,
            beyond_again,
            &mut mouse,
            &mut cursor_state,
        );
        assert_eq!(final_cursor, MouseCursor::OutOfBounds);
        assert!(!mouse.is_cursor_taken());
        assert!(!mouse.is_button_pressed(mouse::Button::Left));
        assert_eq!(spy_releases.get(), 0);

        // A duplicate release after the session ended follows the normal broadcast
        // path, but the slider has already cleared its drag state.
        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::Input {
                button: mouse::Button::Left,
                state: ButtonState::Released,
            }),
            beyond_again,
            &mut messages,
        );

        let slider_values: Vec<f32> = messages
            .iter()
            .filter_map(|message| match message {
                Message::Slider(value) => Some(*value),
                Message::Apply => None,
            })
            .collect();

        assert_eq!(slider_values, vec![50.0, 100.0, 100.0, 25.0, 100.0]);
        assert!(!messages.contains(&Message::Apply));
        assert_eq!(spy_presses.get(), 1);
        assert_eq!(spy_moves.get(), 0);
        assert_eq!(spy_releases.get(), 1);

        drop(interface);
        assert!(!slider_state.is_dragging());
        assert!(!button_state.is_pressed());
    }

    #[test]
    fn button_click_response_keeps_bounds_coordinate_rules() {
        let mut pressed_state = button::State::new();
        let button =
            Button::new(&mut pressed_state, "Apply").on_press(Message::Apply);
        let mut interface = Interface::compute(
            Column::new().width(200).height(100).push(button).into(),
            &MockRenderer,
        );
        let bounds =
            Interface::<Message, MockRenderer>::layout(&interface.layout)
                .children()
                .next()
                .unwrap()
                .bounds();
        let center = Point::new(
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
        );
        let outside = Point::new(bounds.x + bounds.width + 50.0, center.y);
        let mut messages = Vec::new();
        let mut mouse = mouse::Mouse::new();
        let mut cursor = MouseCursor::OutOfBounds;

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::Input {
                button: mouse::Button::Left,
                state: ButtonState::Pressed,
            }),
            center,
            &mut messages,
        );
        let cursor_result = observe_cursor(
            &interface,
            &mut MockRenderer,
            center,
            &mut mouse,
            &mut cursor,
        );
        assert_eq!(cursor_result, MouseCursor::Pointer);
        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::Input {
                button: mouse::Button::Left,
                state: ButtonState::Released,
            }),
            center,
            &mut messages,
        );
        assert_eq!(messages, vec![Message::Apply]);

        drop(interface);
        assert!(!pressed_state.is_pressed());

        let mut outside_state = button::State::new();
        let button =
            Button::new(&mut outside_state, "Apply").on_press(Message::Apply);
        let mut interface = Interface::compute(
            Column::new().width(200).height(100).push(button).into(),
            &MockRenderer,
        );
        let mut messages = Vec::new();
        let mut mouse = mouse::Mouse::new();

        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::Input {
                button: mouse::Button::Left,
                state: ButtonState::Pressed,
            }),
            outside,
            &mut messages,
        );
        feed_event(
            &mut mouse,
            &mut interface,
            input::Event::Mouse(mouse::Event::Input {
                button: mouse::Button::Left,
                state: ButtonState::Released,
            }),
            center,
            &mut messages,
        );
        assert!(messages.is_empty());

        drop(interface);
        assert!(!outside_state.is_pressed());
    }
}
