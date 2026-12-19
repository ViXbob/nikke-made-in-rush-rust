//! Labels fixed independently of an incumbent's behavior. A held key,
//! a physical confirmation, and a release are separate observations.
use super::{Action, Decision};
use crate::calibration::corpus::Id;
use serde::Serialize;

#[derive(Default, Serialize)]
pub(super) struct Checks(Vec<Check>);

#[derive(Serialize)]
struct Check {
    id: Id,
    mode: String,
    first: usize,
    last: usize,
    expected: &'static str,
    passed: bool,
}

impl Checks {
    pub(super) fn failed(&self) -> usize {
        self.0.iter().filter(|c| !c.passed).count()
    }
    pub(super) fn record(&mut self, id: Id, mode: &str, trace: &[Decision]) {
        let mut check = |first: usize, last: usize, expected, valid: fn(&[Decision]) -> bool| {
            self.0.push(Check {
                id,
                mode: mode.into(),
                first,
                last,
                expected,
                passed: trace.get(first..=last).is_some_and(valid),
            });
        };
        use Action::*;
        match (id.session, id.run) {
            (26, 4) => {
                check(
                    5055,
                    5073,
                    "preserve supported healing through intermittent full poses",
                    held,
                );
                check(5074, 5074, "scheduled release after marker recovery", |d| {
                    d[0].action == Release
                });
            }
            (33, 1) => {
                check(8493, 8500, "rescue and latch", shot);
                check(8553, 8553, "defer ordinary shot", |d| d[0].action == Wait);
            }
            (33, 2) => {
                check(
                    1097,
                    1097,
                    "repeat preserves hold without confirming again",
                    |d| d[0].action == Hold && !d[0].evidence.latch,
                );
                for i in [1607, 8876] {
                    check(i, i, "marker-supported hold", held);
                }
            }
            (33, 3) => {
                check(10849, 10849, "side contact alone cannot confirm", |d| {
                    d[0].action == Hold && !d[0].evidence.latch
                });
                check(10850, 10855, "track settled side contact", held);
            }
            (34, 1) => {
                check(
                    4106,
                    4106,
                    "laser takeoff before the damage observation",
                    |d| d[0].action == Jump,
                );
                check(7060, 7060, "outbound projectile still pending", |d| {
                    d[0].action == Hold && !d[0].evidence.latch
                });
                check(7063, 7063, "settled contact", |d| d[0].evidence.latch);
                check(7711, 7720, "gap rescue", shot);
                check(8111, 8121, "late gap rescue", shot);
            }
            (34, 2) => {
                check(7582, 7582, "planned release", |d| d[0].action == Release);
                check(7587, 7588, "keep released flight without firing", |d| {
                    d.iter().all(|v| v.action == Wait && v.reason == "coast")
                });
                check(7599, 7599, "measured transfer after pose loss", |d| {
                    d[0].action == Transfer && d[0].anchor.is_some()
                });
            }
            (34, 3) => {
                check(5280, 5288, "gap rescue", shot);
                // The frozen checkpoint already launches one observation
                // earlier at 7114 and one later at 10169. Require each
                // policy's own successful timing on these two controls.
                check(
                    if mode == "Frozen" { 7114 } else { 7115 },
                    7123,
                    "intercept and latch",
                    shot,
                );
                check(
                    if mode == "Frozen" { 10169 } else { 10168 },
                    10177,
                    "high-speed transfer",
                    shot,
                );
                check(10578, 10582, "use measured high-speed opportunity", |d| {
                    d.iter().any(|v| v.action == Transfer && v.anchor.is_some())
                });
            }
            (35, 2) => {
                check(10969, 10976, "initial catch", |d| {
                    d[0].action == Grapple && d.last().unwrap().evidence.latch
                });
                check(
                    10984,
                    10986,
                    "carry clipped hook through marker handoff",
                    held,
                );
                check(10976, 11002, "release on original deadline", |d| {
                    d[0].deadline.is_some_and(|due| {
                        let (release, holds) = d.split_last().unwrap();
                        holds
                            .iter()
                            .all(|v| v.action == Hold && v.deadline == Some(due) && v.frame.t < due)
                            && release.action == Release
                            && release.frame.t >= due
                    })
                });
                for i in [11098, 11147] {
                    check(i, i, "separate bounded jump release", |d| {
                        d[0].action == Release && !d[0].evidence.latch
                    });
                }
            }
            _ => {}
        }
    }
}

fn held(d: &[Decision]) -> bool {
    d.iter()
        .all(|v| v.action == Action::Hold && v.deadline.is_some_and(|t| t > v.frame.t))
}
fn shot(d: &[Decision]) -> bool {
    d[0].action == Action::Transfer
        && d[0].anchor.is_some()
        && d[1..].iter().any(|v| v.evidence.latch)
}
