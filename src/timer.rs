use std::time;

#[derive(Debug)]
enum Clock {
    System,
    #[cfg(test)]
    Scripted {
        now: std::cell::Cell<time::Instant>,
    },
}

impl Clock {
    fn now(&self) -> time::Instant {
        match self {
            Clock::System => time::Instant::now(),
            #[cfg(test)]
            Clock::Scripted { now } => now.get(),
        }
    }

    #[cfg(test)]
    fn scripted(start: time::Instant) -> Clock {
        Clock::Scripted {
            now: std::cell::Cell::new(start),
        }
    }

    #[cfg(test)]
    fn set_now(&self, instant: time::Instant) {
        if let Clock::Scripted { now } = self {
            now.set(instant);
        }
    }
}

/// The timer of your game state.
///
/// A [`Timer`] is updated once per frame, and it ticks [`Game::TICKS_PER_SECOND`]
/// times every second. When the timer ticks, your game is updated.
///
/// [`Timer`]: struct.Timer.html
/// [`Game::TICKS_PER_SECOND`]: trait.Game.html#associatedconstant.TICKS_PER_SECOND
#[derive(Debug)]
pub struct Timer {
    target_ticks: u16,
    target_delta: time::Duration,
    clock: Clock,
    last_tick: time::Instant,
    accumulated_delta: time::Duration,
    is_focused: bool,
    has_ticked: bool,
}

impl Timer {
    pub(crate) fn new(ticks_per_second: u16) -> Timer {
        Self::with_clock(ticks_per_second, Clock::System)
    }

    fn with_clock(ticks_per_second: u16, clock: Clock) -> Timer {
        let (target_seconds, target_nanos) = match ticks_per_second {
            0 => (std::u64::MAX, 0),
            1 => (1, 0),
            _ => (0, ((1.0 / ticks_per_second as f64) * 1e9) as u32),
        };
        let now = clock.now();

        Timer {
            target_ticks: ticks_per_second,
            target_delta: time::Duration::new(target_seconds, target_nanos),
            clock,
            last_tick: now,
            accumulated_delta: time::Duration::from_secs(0),
            is_focused: true,
            has_ticked: false,
        }
    }

    pub(crate) fn update(&mut self) {
        if !self.is_focused {
            return;
        }

        let now = self.clock.now();
        let diff = now - self.last_tick;

        self.last_tick = now;
        self.accumulated_delta += diff;
        self.has_ticked = false;
    }

    pub(crate) fn pause(&mut self) {
        if self.is_focused {
            self.update();
            self.is_focused = false;
        }
    }

    pub(crate) fn resume(&mut self) {
        if !self.is_focused {
            self.is_focused = true;
            self.last_tick = self.clock.now();
        }
    }

    pub(crate) fn tick(&mut self) -> bool {
        if self.accumulated_delta >= self.target_delta {
            self.accumulated_delta -= self.target_delta;
            self.has_ticked = true;

            true
        } else {
            false
        }
    }

    /// Returns `true` if the [`Timer`] has ticked since its last update.
    ///
    /// This tells you whether your game has been updated or not during a frame.
    ///
    /// You can use this to avoid computations during [`Game::draw`] when your
    /// game has not been updated during a particular frame.
    ///
    /// [`Timer`]: struct.Timer.html
    /// [`Game::draw`]: trait.Game.html#tymethod.draw
    pub fn has_ticked(&self) -> bool {
        self.has_ticked
    }

    /// Returns how close the next tick is.
    ///
    /// The returned value is in the `[0.0, 1.0]` interval. You should use this
    /// value in your [`Game::draw`] function to perform _graphics
    /// interpolation_. You can read more about it in [this excellent article].
    ///
    /// [`Game::draw`]: trait.Game.html#tymethod.draw
    /// [this excellent article]: http://web.archive.org/web/20190506030345/https://gafferongames.com/post/fix_your_timestep/
    pub fn next_tick_proximity(&self) -> f32 {
        let delta = self.accumulated_delta;

        self.target_ticks as f32
            * (delta.as_secs() as f32
                + (delta.subsec_micros() as f32 / 1_000_000.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    struct ScriptedTimer {
        timer: Timer,
        now: Instant,
    }

    impl ScriptedTimer {
        fn new(ticks_per_second: u16) -> ScriptedTimer {
            let now = Instant::now();

            ScriptedTimer {
                timer: Timer::with_clock(
                    ticks_per_second,
                    Clock::scripted(now),
                ),
                now,
            }
        }

        fn advance(&mut self, duration: Duration) {
            self.now += duration;
            self.timer.clock.set_now(self.now);
        }

        fn update(&mut self) {
            self.timer.update();
        }

        fn pause(&mut self) {
            self.timer.pause();
        }

        fn resume(&mut self) {
            self.timer.resume();
        }

        fn tick(&mut self) -> bool {
            self.timer.tick()
        }

        fn ticks_until_next_frame(&mut self) -> usize {
            if self.tick() {
                1
            } else {
                0
            }
        }

        fn proximity(&self) -> f32 {
            self.timer.next_tick_proximity()
        }

        fn replay_frame(&mut self, duration: Duration) -> (usize, f32) {
            self.advance(duration);
            self.update();
            let ticks = self.ticks_until_next_frame();

            (ticks, self.proximity())
        }
    }

    #[test]
    fn normal_focused_frames_keep_the_original_fixed_timestep() {
        let frame_delta = Duration::from_millis(100);
        let mut scripted = ScriptedTimer::new(10);

        scripted.update();

        let (first_ticks, first_proximity) = scripted.replay_frame(frame_delta);
        assert_eq!(first_ticks, 1);
        assert!(first_proximity >= 0.0 && first_proximity < 1.0);

        let (second_ticks, second_proximity) =
            scripted.replay_frame(frame_delta);
        assert_eq!(second_ticks, 1);
        assert!(second_proximity >= first_proximity);
        assert!(second_proximity < 1.0);
    }

    #[test]
    fn default_60hz_timer_does_not_burst_after_losing_focus() {
        let frame_delta = Duration::new(0, 16_666_667);
        let mut scripted = ScriptedTimer::new(60);

        scripted.update();
        let _ = scripted.replay_frame(frame_delta);
        scripted.pause();
        scripted.advance(Duration::from_secs(5 * 60));
        scripted.resume();

        let (ticks, proximity) = scripted.replay_frame(frame_delta);

        assert!(ticks <= 1);
        assert!((0.0..1.0).contains(&proximity));
    }

    #[test]
    fn background_time_does_not_accumulate_during_focus_changes() {
        let frame_delta = Duration::from_millis(100);
        let mut scripted = ScriptedTimer::new(10);
        let mut updates = 0;
        let mut proximities = Vec::new();
        let mut resumed_sequences = Vec::new();

        scripted.update();

        for _ in 0..60 {
            let (ticks, proximity) = scripted.replay_frame(frame_delta);
            updates += ticks;
            proximities.push(proximity);
        }

        assert_eq!(updates, 60);
        assert!(proximities.iter().all(|proximity| *proximity < 1.0));

        scripted.pause();
        scripted.advance(Duration::from_secs(5 * 60));
        scripted.resume();
        let resumed_now = scripted.now;

        let (first_ticks, first_proximity) = scripted.replay_frame(frame_delta);
        assert_eq!(scripted.now - resumed_now, frame_delta);
        assert_eq!(first_ticks, 1);
        assert_eq!(first_proximity, proximities[0]);
        let mut resumed_sequence = vec![(first_ticks, first_proximity)];

        for _ in 0..3 {
            let (ticks, proximity) = scripted.replay_frame(frame_delta);
            updates += ticks;
            proximities.push(proximity);
            resumed_sequence.push((ticks, proximity));
        }
        resumed_sequences.push(resumed_sequence);

        scripted.pause();
        scripted.advance(Duration::from_secs(5 * 60));
        scripted.resume();
        let resumed_now = scripted.now;

        let (first_ticks, first_proximity) = scripted.replay_frame(frame_delta);
        assert_eq!(scripted.now - resumed_now, frame_delta);
        assert_eq!(first_ticks, 1);
        assert_eq!(first_proximity, proximities[0]);
        let mut resumed_sequence = vec![(first_ticks, first_proximity)];

        for _ in 0..3 {
            let (ticks, proximity) = scripted.replay_frame(frame_delta);
            updates += ticks;
            proximities.push(proximity);
            resumed_sequence.push((ticks, proximity));
        }
        resumed_sequences.push(resumed_sequence);

        for _ in 0..52 {
            let (ticks, proximity) = scripted.replay_frame(frame_delta);
            updates += ticks;
            proximities.push(proximity);
        }

        assert_eq!(updates, 118);
        assert!(proximities
            .iter()
            .all(|proximity| (0.0..1.0).contains(proximity)));
        assert_eq!(resumed_sequences.len(), 2);
        assert!(resumed_sequences.iter().all(|sequence| {
            sequence[0] == (1, proximities[0])
                && sequence[1..].iter().all(|(ticks, _)| *ticks == 1)
                && sequence.windows(2).all(|window| window[1].1 < 1.0)
        }));
    }

    #[test]
    fn zero_update_rate_keeps_original_timer_semantics_while_unfocused() {
        let mut scripted = ScriptedTimer::new(0);

        scripted.update();
        scripted.advance(Duration::from_secs(1));
        scripted.pause();
        scripted.advance(Duration::from_secs(5 * 60 - 1));
        scripted.resume();
        scripted.update();

        assert!(!scripted.tick());
        assert_eq!(scripted.proximity(), 0.0);
    }

    #[test]
    fn paused_timer_without_draw_updates_keeps_original_semantics() {
        let target_delta = Duration::from_millis(100);
        let mut scripted = ScriptedTimer::new(10);

        scripted.pause();
        scripted.advance(target_delta);
        scripted.advance(Duration::from_secs(5 * 60));
        scripted.resume();

        assert!(!scripted.tick());
        assert_eq!(scripted.proximity(), 0.0);
    }

    #[test]
    fn paused_timer_ignores_updates_until_it_is_resumed() {
        let target_delta = Duration::from_millis(100);
        let mut scripted = ScriptedTimer::new(10);

        scripted.advance(target_delta);
        scripted.pause();
        assert_eq!(scripted.ticks_until_next_frame(), 1);

        for _ in 0..5 {
            scripted.advance(target_delta);
            scripted.update();
        }

        assert_eq!(scripted.ticks_until_next_frame(), 0);

        scripted.resume();
        scripted.advance(target_delta);
        scripted.update();

        assert_eq!(scripted.ticks_until_next_frame(), 1);
    }
}
