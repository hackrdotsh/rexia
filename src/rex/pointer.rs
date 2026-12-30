//! Pointer movement and scrolling on their way to a program, paced by the server's replies
//! so a slow connection never builds up a backlog of them.
use serde_json::{Value, json};
use std::collections::VecDeque;

/// Pointer input that newer input can replace or add to while it waits. Clicks aren't: each
/// one is sent as it happens.
#[derive(Clone, Debug, PartialEq)]
pub enum PointerEvent {
    /// The pointer moved to a cell, with the button a drag holds.
    Motion {
        x: u16,
        y: u16,
        button: Option<&'static str>,
        mods: String,
    },
    /// Lines scrolled over a cell; up is negative.
    Wheel { x: u16, y: u16, lines: i32 },
}

impl PointerEvent {
    /// The block events that report this.
    fn block_events(self) -> Vec<Value> {
        match self {
            Self::Motion { x, y, button, mods } => {
                let mut payload = json!({"action": "motion", "x": x, "y": y, "mods": mods});
                if let Some(button) = button {
                    payload["button"] = json!(button);
                }
                vec![json!({"type": "mouse", "payload": payload})]
            }
            // Rex reports one wheel step to the program per event, however large its delta.
            Self::Wheel { x, y, lines } => {
                let step = json!({"type": "wheel",
                    "payload": {"x": x, "y": y, "delta_x": 0, "delta_y": lines.signum()}});
                vec![step; lines.unsigned_abs() as usize]
            }
        }
    }
}

/// One pane's pointer input that waits for the server to answer what was sent before it.
#[derive(Debug, Default)]
pub struct PointerQueue {
    waiting: VecDeque<PointerEvent>,
}

impl PointerQueue {
    pub fn push(&mut self, event: PointerEvent) {
        match &event {
            // Only where the pointer is now matters. Scrolls carry their own cell, so they
            // don't need the movement before them.
            PointerEvent::Motion { button, .. } => {
                self.waiting.retain(
                    |e| !matches!(e, PointerEvent::Motion { button: held, .. } if held == button),
                );
            }
            // A program can scroll something else in each cell, so only scrolls in a row
            // over the same one add up.
            PointerEvent::Wheel { x, y, lines } => {
                let last = self
                    .waiting
                    .iter_mut()
                    .rev()
                    .find(|e| matches!(e, PointerEvent::Wheel { .. }));
                if let Some(PointerEvent::Wheel {
                    x: last_x,
                    y: last_y,
                    lines: total,
                }) = last
                    && (&*last_x, &*last_y) == (x, y)
                {
                    *total += lines;
                    self.waiting
                        .retain(|e| !matches!(e, PointerEvent::Wheel { lines: 0, .. }));
                    return;
                }
            }
        }
        self.waiting.push_back(event);
    }

    /// The block events to send now, in order.
    pub fn take(&mut self) -> Vec<Value> {
        self.waiting
            .drain(..)
            .flat_map(PointerEvent::block_events)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn motion(x: u16, button: Option<&'static str>) -> PointerEvent {
        PointerEvent::Motion {
            x,
            y: 0,
            button,
            mods: String::new(),
        }
    }

    fn wheel(x: u16, lines: i32) -> PointerEvent {
        PointerEvent::Wheel { x, y: 0, lines }
    }

    fn waiting(events: impl IntoIterator<Item = PointerEvent>) -> Vec<PointerEvent> {
        let mut queue = PointerQueue::default();
        for event in events {
            queue.push(event);
        }
        queue.waiting.into()
    }

    #[test]
    fn only_the_newest_position_waits() {
        assert_eq!(
            waiting((0..100).map(|x| motion(x, None))),
            [motion(99, None)]
        );
        assert_eq!(
            waiting([motion(1, Some("left")), motion(2, None)]),
            [motion(1, Some("left")), motion(2, None)]
        );
    }

    #[test]
    fn scrolls_add_up_over_one_cell_only() {
        assert_eq!(waiting([wheel(1, 2), wheel(1, 3)]), [wheel(1, 5)]);
        assert_eq!(
            waiting([wheel(1, 2), wheel(9, 3), wheel(1, 1)]),
            [wheel(1, 2), wheel(9, 3), wheel(1, 1)]
        );
        assert_eq!(waiting([wheel(1, 2), wheel(1, -3)]), [wheel(1, -1)]);
        assert_eq!(waiting([wheel(1, 2), wheel(1, -2)]), []);
    }

    #[test]
    fn moving_while_scrolling_keeps_every_line() {
        assert_eq!(
            waiting([
                wheel(1, 1),
                motion(1, None),
                wheel(1, 1),
                motion(2, None),
                wheel(2, 1),
                motion(3, None),
            ]),
            [wheel(1, 2), wheel(2, 1), motion(3, None)]
        );
    }

    #[test]
    fn a_scroll_is_one_event_a_line() {
        let mut queue = PointerQueue::default();
        queue.push(wheel(4, -3));
        let sent = queue.take();
        assert_eq!(sent.len(), 3);
        assert!(sent.iter().all(|e| e["payload"]["delta_y"] == -1));
        assert!(queue.take().is_empty());
    }
}
