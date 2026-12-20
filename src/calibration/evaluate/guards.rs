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
        let schema = trace
            .iter()
            .find_map(|d| d.evidence.learned)
            .map_or(0, |m| m.schema);
        let revised = schema >= 4;
        match (id.session, id.run) {
            (41, 2) if schema >= 9 => {
                check(12094, 12103, "compressed window with a viable sweep", shot);
                check(12271, 12280, "later launch on the preceding descent", shot);
                check(
                    12329,
                    12329,
                    "defer the high transfer over the final gap",
                    defer,
                );
            }
            (42, 8) if schema >= 9 => {
                check(9073, 9081, "first confirmed window", shot);
                check(9132, 9141, "second confirmed window", shot);
                check(9191, 9199, "third confirmed window", shot);
                check(
                    9248,
                    9248,
                    "retain the shot when early contact is marginal",
                    defer,
                );
            }
            (42, 6) if schema >= 9 => {
                // Both schema 8 frozen proposals precede their recorded
                // batch launches by one observation. Keep each prefix
                // exact through its own held confirmation.
                let lead = usize::from(mode == "Frozen");
                check(
                    13018 - lead,
                    13028,
                    "preserve late rescue after a repeated pose",
                    held_transfer,
                );
                check(
                    13253 - lead,
                    13261,
                    "preserve a second late rescue",
                    held_transfer,
                );
            }
            (40, 1) if schema >= 8 => {
                check(
                    4059,
                    4065,
                    "scheduled key-up preserves the original flight",
                    |d| {
                        d[0].reason == "swing-release"
                            && d[0].flight.latched.is_some()
                            && d[1..].iter().all(|v| {
                                v.action == Wait
                                    && v.flight.latched == d[0].flight.latched
                                    && v.flight.released == d[0].flight.released
                            })
                    },
                );
                check(
                    4065,
                    4076,
                    "marker descent over laser reaches the measured lamp",
                    |d| {
                        let Some(id) = d[0].evidence.target else {
                            return false;
                        };
                        d.iter()
                            .all(|v| v.evidence.target == Some(id) && !v.evidence.ambiguous)
                            && d[..11].iter().all(|v| v.action == Wait)
                            && d[11].action == Transfer
                            && d[11].reason == "healing-transfer"
                            && d[11].frame.healing_y.is_some()
                            && d[11].frame.face.is_none()
                    },
                );
                check(
                    4077,
                    4180,
                    "no fabricated latch or second shot on original damage images",
                    |d| {
                        d.iter().all(|v| !v.action.press() && !v.evidence.latch)
                            && d.iter().filter(|v| v.action == Release).count() == 1
                    },
                );
                check(
                    4181,
                    4190,
                    "retain the lip until the late lamp is measured twice",
                    |d| {
                        d[..9]
                            .iter()
                            .all(|v| v.action == Wait && v.reason == "track-gap")
                            && d[8].evidence.target.is_some()
                            && d[8].evidence.target == d[9].evidence.target
                            && d[9].action == Jump
                            && d[9].reason == "gap-route"
                    },
                );
                check(
                    4191,
                    4220,
                    "bounded tap without phantom takeoff or another press",
                    |d| {
                        d[..3].iter().all(|v| v.action == Hold)
                            && d[3].action == Release
                            && d[4..].iter().all(|v| v.action == Wait && !v.evidence.latch)
                            && d.last().is_some_and(|v| v.reason == "stationary")
                    },
                );
            }
            (28, 2) if schema >= 8 => {
                check(
                    3760,
                    3765,
                    "late lamp during blink before a second recorded fall",
                    |d| {
                        d[0].action == Wait
                            && d[1].action == Jump
                            && d[2..5].iter().all(|v| v.action == Hold)
                            && d[5].action == Release
                    },
                );
            }
            (24, 1) if schema >= 8 => {
                check(
                    11986,
                    11990,
                    "prime descent on a new lamp, no dispatch on duplicates",
                    |d| d[..4].iter().all(|v| v.action == Wait) && d[4].action == Transfer,
                );
            }
            (30, 4) if schema >= 6 => {
                check(
                    4444,
                    4453,
                    "outbound transfer crosses the lamp row before settling",
                    |d| {
                        d[0].action == Transfer
                            && held(&d[1..])
                            && d[1].evidence.projectile
                            && d[1..9].iter().all(|v| !v.evidence.latch)
                            && d[9].evidence.latch
                    },
                );
                check(
                    4488,
                    4488,
                    "scheduled release after row crossing",
                    scheduled,
                );
            }
            (39, 1) if schema >= 7 => {
                check(5989, 5996, "owned transfer without three crosses", |d| {
                    shot(d)
                        && held(&d[1..])
                        && d[1].evidence.projectile
                        && d[1..7].iter().all(|v| !v.evidence.latch)
                });
                check(5998, 5998, "Rush transition remains visible", |d| d[0].rush);
            }
            (39, 2) if schema >= 7 => {
                check(
                    2358,
                    2358,
                    "independent floor release after marker acquisition",
                    |d| {
                        d[0].reason == "planned-release"
                            && d[0].recovery.reason == "marker-clear-floor"
                    },
                );
                check(2390, 2390, "preserve observed landing", |d| {
                    d[0].frame.grounded() && !d[0].action.down()
                });
                check(
                    5801,
                    5808,
                    "rising grapple stays owned across the lamp row",
                    |d| {
                        d[0].action == Grapple
                            && held(&d[1..])
                            && d[3].evidence.projectile
                            && d[1..7]
                                .iter()
                                .all(|s| !s.evidence.latch && s.deadline == d[0].deadline)
                            && d[7].evidence.latch
                    },
                );
                check(5809, 5867, "no extra press before the recorded fall", |d| {
                    d.iter().all(|v| !v.action.press())
                        && d.last().is_some_and(|v| v.reason == "stationary")
                });
            }
            (38, 1) if schema >= 6 => {
                check(7210, 7228, "healing hold", held);
                check(7229, 7229, "scheduled healing release", scheduled);
                check(7249, 7257, "healing transfer", shot);
            }
            (38, 2) if schema >= 6 => {
                check(9464, 9473, "gap at 25% HP", shot);
                check(
                    if mode == "Frozen" { 10821 } else { 10823 },
                    10833,
                    "gap before a long repeat",
                    shot,
                );
                check(10835, 10835, "repeat after confirmation", held);
                check(11232, 11241, "gap at 9% HP", shot);
                check(12042, 12046, "ending interrupts a new shot", |d| {
                    d[0].action == Grapple
                        && d.iter().all(|v| !v.evidence.latch)
                        && d[4].reason == "stationary"
                });
            }
            (38, 3) if schema >= 6 => {
                check(8183, 8193, "unconfirmed shot during Rush transition", |d| {
                    d[0].action == Transfer
                        && d.iter().all(|v| !v.evidence.latch)
                        && rush_release(&d[10..])
                });
            }
            (38, 4) if schema >= 6 => {
                check(
                    5523,
                    5535,
                    "transfer before the lamp leaves core reach",
                    shot,
                );
                check(9980, 9989, "late gap at 10% HP", shot);
                check(10815, 10815, "empty gauge at end", ending);
            }
            (38, 5) if schema >= 6 => {
                check(9372, 9372, "catch at the near lamp", |d| {
                    d[0].evidence.latch && d[0].action == Hold
                });
                check(10372, 10372, "stationary stop after depletion", |d| {
                    d[0].reason == "stationary" && !d[0].action.down()
                });
            }
            (38, 6) if schema >= 6 => {
                check(2872, 2907, "clipped repeat into healing hold", |d| {
                    d[0].evidence.latch
                        && d[0].deadline.is_some_and(|due| {
                            let (holds, release) = d.split_at(d.len() - 1);
                            holds.iter().all(|v| {
                                v.action == Hold && v.deadline == Some(due) && v.frame.t < due
                            }) && scheduled(release)
                                && release[0].frame.t >= due
                        })
                });
                check(2889, 2889, "no new latch from unchanged hook", |d| {
                    held(d) && !d[0].evidence.latch && d[0].evidence.progress == Some(0)
                });
                check(
                    2977,
                    2983,
                    "wait for three distinct settled contacts",
                    |d| {
                        d[0].action == Grapple
                            && held(&d[1..])
                            && d[1..6].iter().all(|v| !v.evidence.latch)
                            && d[6].evidence.latch
                            && d[2].evidence.progress == Some(0)
                    },
                );
                check(
                    3037,
                    3041,
                    "fall stops even after counterfactual launch",
                    |d| d[4].reason == "stationary" && !d[4].action.down(),
                );
            }
            (37, 1) if schema >= 5 => {
                check(5627, 5637, "catch before healing", shot);
                check(5662, 5675, "retain confirmed healing hold", held);
                check(5676, 5676, "release after healing", |d| {
                    d[0].action == Release && d[0].reason == "swing-release"
                });
                check(6370, 6376, "Rush interrupts unconfirmed transfer", |d| {
                    d[0].action == Transfer
                        && d.iter().all(|v| !v.evidence.latch)
                        && rush_release(&d[6..])
                });
                check(6759, 6764, "previous transfer", shot);
                check(7015, 7085, "last successful jump and grapple", |d| {
                    d[0].action == Jump
                        && d[25].action == Grapple
                        && d[34].evidence.latch
                        && d[70].action == Release
                });
                check(7103, 7104, "preserve credible delayed contact", |d| {
                    d.iter().all(|v| v.action == Wait)
                });
                check(7105, 7106, "shrinking intercept followed by repeat", |d| {
                    let g = d[0].comparison.gap;
                    d[0].action == Transfer
                        && d[0].reason == "marginal-transfer"
                        && g.selected
                        && g.now.core == 0.
                        && g.wait.possible > 0.
                        && d[0].anchor.is_some()
                        && d[1].action == Hold
                        && d[1].evidence.progress == Some(0)
                });
                check(7107, 7124, "no retry or invented attachment", |d| {
                    d.iter().all(|v| !v.action.press() && !v.evidence.latch)
                        && d.last()
                            .is_some_and(|v| v.reason == "stationary" && !v.action.down())
                });
            }
            (36, 1) if revised => {
                if schema >= 8 {
                    check(
                        7623,
                        7645,
                        "reacquire after a jump without advancing the first shot",
                        |d| {
                            d[0].action == Jump
                                && d[7..22].iter().all(|v| v.action == Wait)
                                && d[22].action == Grapple
                        },
                    );
                }

                check(3829, 3829, "Rush during a gap jump", rush_release);
                check(4262, 4265, "first recovering gauge", recovering);
                check(7624, 7629, "healing during a bounded tap", |d| {
                    d[..5]
                        .iter()
                        .all(|v| v.action == Hold && v.reason == "jump-tap")
                        && d[5].action == Release
                        && d[5].reason == "tap-complete"
                });
                check(8143, 8145, "second recovering gauge", recovering);
                check(11232, 11232, "terminal unconfirmed shot", ending);
            }
            (36, 2) if revised => {
                // Frozen calibration fires on the next image. Neither
                // choice may be used to relabel the other one's outcome.
                check(
                    if mode == "Frozen" { 5130 } else { 5129 },
                    5138,
                    "fatal gap intercept",
                    shot,
                );
                check(5178, 5178, "intercept release", |d| {
                    d[0].action == Release && d[0].reason == "swing-release"
                });
                check(9779, 9781, "recovering gauge after Rush", recovering);
                check(11173, 11173, "terminal transfer", ending);
            }
            (36, 3) if revised => {
                check(
                    3313,
                    3344,
                    "hold unfitted healing swing to frozen deadline",
                    |d| {
                        d[0].evidence.latch
                            && d[0].deadline.is_some_and(|deadline| {
                                let (release, holds) = d.split_last().unwrap();
                                holds.iter().all(|v| {
                                    v.action == Hold
                                        && v.deadline == Some(deadline)
                                        && v.frame.t < deadline
                                        && v.flight.fit.is_none()
                                }) && release.action == Release
                                    && release.frame.t >= deadline
                                    && release.reason == "swing-release"
                            })
                    },
                );
                check(3340, 3340, "repeated marker without renewed support", |d| {
                    d[0].reason == "healing-grace"
                });
                check(6459, 6459, "Rush during an attached swing", rush_release);
                check(6900, 6903, "recovering gauge after Rush", recovering);
                check(11619, 11619, "terminal transfer", ending);
            }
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
                if schema >= 8 {
                    check(
                        1110,
                        1115,
                        "retain key-up interval across ground reacquisition",
                        |d| {
                            d[0].action == Release
                                && d[1..5].iter().all(|v| v.action == Wait)
                                && d[4].frame.t - d[0].frame.t < 0.060
                                && d[5].frame.t - d[0].frame.t >= 0.060
                                && d[5].action == Jump
                        },
                    );
                }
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
                if schema >= 6 && mode == "Frozen" {
                    check(
                        8040,
                        8040,
                        "no new shot on a rising pose with an outbound mark",
                        |d| d[0].action == Wait,
                    );
                }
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
fn defer(d: &[Decision]) -> bool {
    let c = d[0].comparison;
    d[0].action == Action::Wait
        && c.rank.choice == "risk-wait"
        && c.wait.fatal < c.now.fatal
        && c.rank.ranked
}
fn held_transfer(d: &[Decision]) -> bool {
    d[0].action == Action::Transfer
        && d[0].anchor.is_some()
        && held(&d[1..])
        && d.last().is_some_and(|p| p.evidence.latch)
}
fn recovering(d: &[Decision]) -> bool {
    d.iter()
        .all(|v| v.evidence.hp.is_none() && !v.evidence.blink)
}
fn rush_release(d: &[Decision]) -> bool {
    d[0].action == Action::Release && d[0].reason == "rush-transition"
}
fn ending(d: &[Decision]) -> bool {
    d[0].action == Action::Release && d[0].reason == "empty-gauge"
}
fn scheduled(d: &[Decision]) -> bool {
    d[0].action == Action::Release && d[0].reason == "swing-release"
}
fn shot(d: &[Decision]) -> bool {
    d[0].action == Action::Transfer
        && d[0].anchor.is_some()
        && d[1..].iter().any(|v| v.evidence.latch)
}
