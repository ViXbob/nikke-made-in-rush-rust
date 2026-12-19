//! Historical checks for the Phase 5 controller, now on complete archives.
use super::*;

#[path = "transfer/hazards.rs"]
mod hazards;
#[path = "transfer/healing.rs"]
mod healing;

#[derive(Default)]
pub(super) struct Cases {
    pending: Option<(bool, &'static str)>,
    catches: usize,
    rush: usize,
    closing: usize,
}

impl Cases {
    pub(super) fn check(
        &mut self,
        (session, run, i): (usize, usize, usize),
        scene: &Scene,
        controller: &Controller,
        d: &Decision,
        recorded: Action,
        recorded_reason: &str,
    ) {
        if i == 0 {
            self.pending = None;
        }
        match session {
            23 => {
                match (run, i) {
                    (3, 8612) | (4, 10580) | (5, 9618) => assert_eq!(d.reason, "closing-transfer"),
                    (1, 6836..=6855) => {
                        assert!(d.frame.face.is_some(), "blink frame {i}");
                        assert_eq!(d.frame.feet.is_some(), i < 6839);
                        if i == 6843 {
                            assert_eq!((d.anchor, d.reason), (Some(407), "blink-grapple"));
                        }
                    }
                    (2, 4207..=4211) => {
                        assert_eq!(d.reason, "pending-grapple");
                        assert!(controller.flight.swing.is_none());
                    }
                    (2, 4212) => assert_eq!(d.reason, "tracking-hook"),
                    (3, 7097) => assert!(d.frame.face.is_none(), "bright coin trail"),
                    (4, 10523) => assert_eq!(d.reason, "closing-transfer"),
                    (5, 6487) => assert_eq!(scene.gold, 1404),
                    _ => {}
                }
                // Count each recorded catch once, even on a long hold.
                match recorded {
                    Action::Grapple | Action::Transfer => self.pending = Some((d.rush, d.reason)),
                    Action::Release => self.pending = None,
                    Action::Hold
                        if matches!(
                            recorded_reason,
                            "attached" | "tracking-hook" | "healing-swing"
                        ) =>
                    {
                        assert!(controller.flight.swing.is_some(), "run {run} frame {i}");
                        if let Some((rush, why)) = self.pending.take() {
                            self.catches += 1;
                            self.rush += usize::from(rush);
                            self.closing += usize::from(why == "closing-transfer");
                        }
                    }
                    _ => {}
                }
            }
            24 => {
                if matches!(d.action, Action::Grapple | Action::Transfer) {
                    self.pending = Some((d.rush, d.reason));
                }
                if controller.flight.swing.is_some() && self.pending.take().is_some() {
                    self.catches += 1;
                }
                healing::apex(i, controller, d)
            }
            25 | 26 => {
                healing::check(session, run, i, controller, d);
                hazards::check(session, run, i, d);
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn finish(&self, session: usize) {
        match session {
            23 => assert_eq!((self.catches, self.rush, self.closing), (310, 34, 12)),
            24 => assert_eq!(self.catches, 114),
            _ => {}
        }
    }
}
