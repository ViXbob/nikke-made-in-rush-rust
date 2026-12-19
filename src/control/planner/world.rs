//! One frozen viewport, in the coordinates of the current observation.
//! Moving Ade right at the estimated world speed keeps every mark stationary.
use super::Path;
use crate::physics::ROOT_X;
use crate::vision::{Scene, kind::*};

#[derive(Clone, Copy, Debug)]
pub(super) struct Outcome {
    seen: u128,
    hit_until: f64,
    hp: f64,
    shield: bool,
    fragments: i32,
    reward: f64,
    damage: f64,
    incurred: f64,
    healing: f64,
    hit_cost: f64,
    value: Option<Value>,
    pub risk: f64,
    pub fatal: bool,
}

#[derive(Clone, Copy, Debug)]
struct Value {
    primary: bool,
    coins: f64,
    seen: u128,
    score: f64,
    gold: f64,
    hp: f64,
    magnet: f64,
    fragment: f64,
    pickup: [f64; 2],
    margin: [f64; 2],
    drain: f64,
    arrival_risk: f64,
}

impl Outcome {
    pub(super) fn initial(scene: &Scene, evidence: crate::control::belief::Estimate) -> Self {
        let mut o = Self::new(scene);
        if let Some(m) = evidence.learned {
            o.damage = m.profile.damage;
            o.healing = m.profile.heal;
            o.hit_cost = m.profile.hit_weight;
            if let Some(fit) = m.profile.measured {
                let p = m.profile;
                o.value = Some(Value {
                    primary: evidence.policy.primary_points,
                    coins: 0.,
                    seen: 0,
                    score: 0.,
                    gold: p.gold / p.silver,
                    hp: fit.hp_silver,
                    magnet: fit.magnet_silver,
                    fragment: fit.rush_silver / 4.,
                    pickup: fit.pickup_y,
                    margin: std::array::from_fn(|i| {
                        fit.hazard_lead[i] + (1. - fit.reliability(i == 1)) * p.hazard_margin
                    }),
                    drain: p.drain,
                    arrival_risk: 0.,
                });
            }
        }
        if evidence.policy.tracking {
            // Treat unsupported health as vulnerable to the next hit.
            o.hp = f64::from(
                evidence
                    .hp
                    .unwrap_or(if scene.hp >= 0 { scene.hp } else { 1 }),
            );
        }
        o
    }
    pub fn new(scene: &Scene) -> Self {
        Self {
            seen: 0,
            hit_until: -1.,
            // Empty HP sometimes appears during flashes. Only a result screen
            // ends the live controller. Unknown HP gets no assumed heal bonus.
            hp: if scene.hp > 0 {
                f64::from(scene.hp)
            } else {
                100.
            },
            shield: scene.find(BUBBLE).is_some(),
            fragments: scene.fragments.clamp(0, 3),
            reward: 0.,
            damage: 10.,
            incurred: 0.,
            healing: 10.,
            hit_cost: 18.,
            value: None,
            risk: 0.,
            fatal: false,
        }
    }

    // Preserve the validated first-action and survival ordering. The
    // calibrated score breaks ties between equally supported routes.
    pub fn utility(&self) -> f64 {
        if self.value.is_some_and(|v| v.primary) {
            // This candidate is evaluated offline on matched inputs.
            // Charge lost HP via the reserve only, not again as a hit.
            return self.projected_score(super::HORIZON) - self.risk;
        }
        self.reward + 3. * self.hp + if self.shield { 24. } else { 0. } - self.risk
    }

    pub fn projected_score(&self, t: f64) -> f64 {
        self.value.map_or(0., |v| {
            let shield = if self.shield { self.damage } else { 0. };
            v.score + v.hp * ((self.hp - v.drain * t).max(0.) + shield - v.arrival_risk)
        })
    }

    pub fn calibrated(&self) -> bool {
        self.value.is_some()
    }

    pub(super) fn exposure(self, silver: f64) -> super::rank::Risk {
        super::rank::Risk {
            fatal: f64::from(self.fatal),
            damage: self.incurred,
            reward: if self.fatal {
                0.
            } else {
                self.value.map_or(0., |v| v.coins * silver)
            },
            unresolved: 0.,
        }
    }

    fn touch(&mut self, kind: i32) {
        match kind {
            GOLD => self.reward += 2.,
            SILVER => self.reward += 1.,
            MAGNET => self.reward += 12.,
            SHIELD => self.shield = true,
            CHOCOLATE => self.hp = (self.hp + self.healing).min(100.),
            FRAGMENT => {
                self.fragments += 1;
                self.reward += if self.fragments == 4 { 30. } else { 8. };
            }
            GAP => self.fatal = true,
            LASER | OBSTACLE if self.shield => self.shield = false,
            LASER | OBSTACLE => {
                self.incurred += self.damage.min(self.hp.max(0.));
                self.hp -= self.damage;
                if !self.value.is_some_and(|v| v.primary) {
                    self.risk += self.hit_cost;
                }
                self.fatal |= self.hp <= 0.;
            }
            _ => {}
        }
    }
}

struct Event {
    index: usize,
    enter: f64,
    exit: f64,
}

pub(super) struct World<'a> {
    pub scene: &'a Scene,
    pub speed: f64,
    events: Vec<Event>,
    pad: Option<[f64; 2]>,
}

impl<'a> World<'a> {
    pub fn new(scene: &'a Scene, speed: f64) -> Self {
        Self::swept(scene, speed, None)
    }
    pub fn swept(scene: &'a Scene, speed: f64, pad: Option<[f64; 2]>) -> Self {
        let time = |x| f64::from(x - ROOT_X) / speed;
        let mut events = Vec::new();
        for (index, m) in scene.objects().iter().enumerate() {
            let (enter, exit) = if is_pickup(m.kind) {
                let t = time(m.center().0);
                (t, t)
            } else if matches!(m.kind, LASER | OBSTACLE) {
                let dx = pad.map_or(0, |a| a[0].ceil() as i32);
                (time(m.left - dx), time(m.right - 1 + dx))
            } else if m.kind == GAP {
                (time(m.left), time(m.right - 1))
            } else {
                continue;
            };
            if exit >= 0. {
                events.push(Event { index, enter, exit });
            }
        }
        events.sort_unstable_by(|a, b| a.enter.total_cmp(&b.enter).then(a.index.cmp(&b.index)));
        Self {
            scene,
            speed,
            events,
            pad,
        }
    }

    pub fn distance(&self, t: f64) -> i32 {
        (self.speed * t).round() as i32
    }

    // At high speed the last tick of the landing margin can be offscreen
    // even on an uninterrupted floor. Require two visible ticks beyond
    // contact and check every obstacle against the rising and falling arc.
    // This is still an uncertain landing, never a clear one.
    pub fn edge_obstacle(&self, path: Path, root: i32) -> bool {
        let contact = ROOT_X + self.distance(path.contact());
        let marks = self.scene.objects();
        let Some(floor) = marks
            .iter()
            .find(|m| m.kind == FLOOR && m.left <= root && m.right >= 746)
        else {
            return false;
        };
        if contact + self.distance(path.margin) < floor.right
            || contact + self.distance(2. * super::TICK) >= floor.right
        {
            return false;
        }
        let mut first = i32::MAX;
        let mut last = i32::MIN;
        for m in marks.iter().filter(|m| m.right > root) {
            if matches!(m.kind, GAP | LASER) {
                return false;
            }
            if m.kind == OBSTACLE {
                first = first.min(m.left);
                last = last.max(m.right);
                for x in [m.left, m.right] {
                    let t = f64::from(x - ROOT_X) / self.speed;
                    if path.feet(t - path.margin) >= f64::from(m.top)
                        || path.feet(t + path.margin) >= f64::from(m.top)
                    {
                        return false;
                    }
                }
            }
        }
        first < last && ((first + last) / 2).abs_diff(root + self.distance(0.26)) <= 30
    }

    // Sweep each leg, including both ends of broad lasers. Test gaps only
    // on the ground. The flight's actual contact is checked separately.
    pub fn travel(&self, outcome: &mut Outcome, from: f64, to: f64, path: Option<Path>) {
        let feet = |t| path.map_or(591., |p| p.feet(t));
        for e in &self.events {
            if e.enter > to || outcome.fatal {
                break;
            }
            let mask = 1u128 << e.index;
            if e.exit < from || outcome.seen & mask != 0 {
                continue;
            }
            let m = self.scene.objects()[e.index];
            let hit = match m.kind {
                GAP => path.is_none(),
                LASER | OBSTACLE => {
                    if let Some(v) = &mut outcome.value {
                        let lead = v.margin[usize::from(m.kind == OBSTACLE)] / self.speed;
                        if feet(from.max(e.enter - lead)) >= f64::from(m.top) {
                            v.arrival_risk = outcome.damage;
                        }
                    }
                    let a = from.max(e.enter);
                    let b = to.min(e.exit);
                    let dy = self.pad.map_or(0., |pad| pad[1]);
                    [a, (a + b) / 2., b]
                        .iter()
                        .any(|&t| feet(t) + dy >= f64::from(m.top))
                }
                _ => {
                    let dy = feet(e.enter) - f64::from(m.center().1);
                    if let Some(v) = &mut outcome.value
                        && v.seen & mask == 0
                        && from <= e.enter
                        && (v.pickup[0]..=v.pickup[1]).contains(&dy)
                    {
                        v.seen |= mask;
                        v.coins += match m.kind {
                            GOLD => v.gold,
                            SILVER => 1.,
                            _ => 0.,
                        };
                        v.score += match m.kind {
                            GOLD => v.gold,
                            SILVER => 1.,
                            MAGNET => v.magnet,
                            FRAGMENT => v.fragment,
                            _ => 0.,
                        };
                    }
                    (-18.0..=74.0).contains(&dy)
                }
            };
            if hit {
                outcome.seen |= mask;
                // A single row of overlapping tables consumed one bubble
                // in the live trace. Do not charge HP for each adjacent box.
                if matches!(m.kind, LASER | OBSTACLE) {
                    if let Some(v) = &mut outcome.value {
                        v.arrival_risk = 0.;
                    }
                    let same_contact = e.enter <= outcome.hit_until;
                    outcome.hit_until = outcome.hit_until.max(e.exit);
                    if same_contact {
                        continue;
                    }
                }
                outcome.touch(m.kind);
            }
        }
    }
}
