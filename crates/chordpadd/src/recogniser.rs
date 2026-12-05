//! Turns one libinput pinch gesture into at most one pinch in or out.
//!
//! The input is libinput's `scale`: absolute relative to the fingers'
//! starting spread, 1.0 at begin (`libinput.h`,
//! `libinput_event_gesture_get_scale`).

use chordpad_core::gesture::{Fingers, Gesture, PinchDirection};

/// From Even More Gestures' `GestureKit/GestureEngine.swift` (`ratio <= 0.75`,
/// `ratio >= 1.30`). On one laptop touchpad (libinput 1.31.3), deliberate
/// 3-finger pinches in reached 0.28–0.55 and spreads 1.31–2.42, plus one
/// spread that peaked at 1.29 and did not fire; 4-finger pinches move less,
/// and 4 of 26 missed, stopping at 0.77–0.78 and 1.21–1.24.
const PINCH_IN_SCALE: f64 = 0.75;
const PINCH_OUT_SCALE: f64 = 1.30;

/// Tracks the current libinput pinch gesture.
#[derive(Debug, Default)]
pub struct PinchRecogniser {
    /// Fingers of a bound pinch that has not emitted yet; `None` between
    /// gestures, for unbound finger counts, and after the one emission.
    pending: Option<Fingers>,
}

impl PinchRecogniser {
    /// A pinch gesture began with this many fingers (libinput's count).
    pub fn begin(&mut self, finger_count: i32) {
        self.pending = u32::try_from(finger_count)
            .ok()
            .and_then(Fingers::from_count);
    }

    /// Feeds one libinput pinch update; returns the gesture to emit now, if any.
    pub fn update(&mut self, scale: f64) -> Option<Gesture> {
        let direction = pinch_direction(scale)?;
        let fingers = self.pending.take()?;
        Some(Gesture::pinch(fingers, direction))
    }

    /// The pinch gesture ended or was cancelled.
    pub fn end(&mut self) {
        self.pending = None;
    }
}

fn pinch_direction(scale: f64) -> Option<PinchDirection> {
    if scale <= PINCH_IN_SCALE {
        Some(PinchDirection::In)
    } else if scale >= PINCH_OUT_SCALE {
        Some(PinchDirection::Out)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chordpad_core::gesture::{Fingers::*, PinchDirection::*};

    /// Runs one gesture with this many fingers and collects everything emitted.
    fn run(recogniser: &mut PinchRecogniser, fingers: i32, scales: &[f64]) -> Vec<Gesture> {
        recogniser.begin(fingers);
        let emitted = scales
            .iter()
            .filter_map(|&scale| recogniser.update(scale))
            .collect();
        recogniser.end();
        emitted
    }

    #[test]
    fn only_three_and_four_finger_pinches_are_ours() {
        for fingers in [2, 5] {
            assert_eq!(
                run(&mut PinchRecogniser::default(), fingers, &[0.5, 2.0]),
                []
            );
        }
    }

    #[test]
    fn fingers_together_is_one_pinch_in() {
        let emitted = run(&mut PinchRecogniser::default(), 3, &[0.9, 0.8, 0.7, 0.5]);
        assert_eq!(emitted, [Gesture::pinch(Three, In)]);
    }

    #[test]
    fn fingers_apart_is_one_pinch_out() {
        let emitted = run(&mut PinchRecogniser::default(), 4, &[1.1, 1.4, 2.0]);
        assert_eq!(emitted, [Gesture::pinch(Four, Out)]);
    }

    #[test]
    fn small_movements_emit_nothing() {
        assert_eq!(
            run(&mut PinchRecogniser::default(), 3, &[1.1, 0.9, 1.05]),
            []
        );
    }

    #[test]
    fn only_the_first_threshold_crossed_counts() {
        let emitted = run(&mut PinchRecogniser::default(), 3, &[1.4, 1.0, 0.5]);
        assert_eq!(emitted, [Gesture::pinch(Three, Out)]);
    }

    #[test]
    fn each_gesture_emits_independently() {
        let mut recogniser = PinchRecogniser::default();
        assert_eq!(run(&mut recogniser, 3, &[0.5]), [Gesture::pinch(Three, In)]);
        assert_eq!(run(&mut recogniser, 4, &[2.0]), [Gesture::pinch(Four, Out)]);
    }

    #[test]
    fn updates_after_the_end_emit_nothing() {
        let mut recogniser = PinchRecogniser::default();
        recogniser.begin(3);
        recogniser.end();
        assert_eq!(recogniser.update(0.5), None);
    }
}
