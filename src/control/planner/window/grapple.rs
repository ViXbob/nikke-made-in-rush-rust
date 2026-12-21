//! First grapple over a measured gap. A future press belongs to one
//! observed pose and cannot choose its own response lag.
use super::{
    Continuation, Decision, Frame, ROOT_X, Scene, TICK,
    gap::{Coverage, Opportunity},
    risk, route,
};
use crate::{
    control::learning::Forecast,
    physics::{
        ShotKind,
        forecast::Flight,
        jump::{Descent, LaunchPose},
        projectile::{Hit, probability::GrapplePolicy, shot},
    },
    vision::kind::ANCHOR,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Assessment {
    pub pair: risk::Pair,
    pub hit: f64,
    pub timely: f64,
    pub contact: f64,
    pub floor: usize,
    pub policy: GrapplePolicy,
    pub partial: bool,
}

impl Assessment {
    pub fn execute(self, aligned: bool) -> bool {
        self.policy == GrapplePolicy::Full || (self.policy == GrapplePolicy::Ranked && aligned)
    }
}

struct Window<'a> {
    scene: &'a Scene,
    lamp: (i32, i32),
    m: Forecast,
    phases: &'a [(Descent, f64)],
    face_error: f64,
    floor: usize,
    partial: bool,
}

impl Window<'_> {
    fn continuation(&self, wait: usize, ticks: f64) -> Option<route::Coast> {
        let settle = (ticks.ceil() + 2.) * TICK;
        let contact = Continuation::new(Some(self.m), false, false, Some(settle));
        let time = wait as f64 * TICK + settle;
        let (curve, margin) = contact.project(self.m.speed, self.lamp.0, time)?;
        let next = route::project(self.scene, self.m.speed, time + curve.seconds, margin);
        Some(route::coast(
            self.scene,
            next.x,
            (self.m.speed * margin).ceil() as i32,
        ))
    }

    fn evaluate(&self) -> Option<Assessment> {
        let m = self.m;
        let fit = m.grapple?;
        let mut hit = 0.;
        let mut timely = 0.;
        let mut contact = 0.;
        let horizon = self.phases.iter().map(|v| v.0.floor).max()?;
        let mut scores = Vec::with_capacity(horizon + 1);
        for wait in 0..=horizon {
            let x = self.lamp.0 - (m.speed * TICK * wait as f64).round() as i32;
            if x < 397 {
                break;
            }
            let mut expected_face = 0.;
            let lamp = (x, self.lamp.1);
            let weights = if wait == 0 { [fit.now; 2] } else { fit.future };
            let limits = weights.map(|w| risk::timing_limits(w, fit.support));
            let mut options = [risk::Shot::default(); 2];
            let mut possible = false;
            for &(phase, mass) in self.phases {
                let face = phase.face(wait);
                expected_face += mass * face;
                let rising = phase.rising(wait);
                for i in 0..3 {
                    let path = shot::initial(lamp, m.speed, face, i + 1, m.profile, rising);
                    let p = fit.contact.probability(path, ShotKind::Grapple);
                    let crossed = path.hit != Hit::Miss;
                    let ticks = wait as f64 + path.ticks;
                    let chance = if crossed {
                        p * phase.timely(ticks, 0.)
                    } else {
                        0.
                    };
                    possible |= chance > 0.;
                    if wait == 0 {
                        hit += mass * fit.now[i] * p * f64::from(crossed);
                        timely += mass * fit.now[i] * chance;
                        contact += mass * fit.now[i] * chance * path.ticks;
                    }
                    let coast = if crossed {
                        self.continuation(wait, path.ticks)
                    } else {
                        None
                    };
                    let escapes = [-1., 1.].map(|shift| {
                        if coast == Some(route::Coast::FatalGap) {
                            return 0.;
                        }
                        // One shared residual direction across the current and
                        // delayed alternatives. Noise is in px per observation.
                        let speed = (m.speed + shift * m.noise / TICK).max(1.);
                        let x = self.lamp.0 - (speed * TICK * wait as f64).round() as i32;
                        // With no measured shoes the inferred vertical offset
                        // may be biased. Share that error with all later poses.
                        let h = shot::initial(
                            (x, lamp.1),
                            speed,
                            face + shift * self.face_error,
                            i + 1,
                            m.profile,
                            rising,
                        );
                        if h.hit == Hit::Miss {
                            return 0.;
                        }
                        fit.contact.probability(h, ShotKind::Grapple)
                            * phase.timely(wait as f64 + h.ticks, shift)
                    });
                    for (j, s) in options.iter_mut().enumerate() {
                        s.predict(mass * weights[j][i], path, coast, chance);
                        s.perturb(limits[j].map(|v| mass * v[i]), escapes);
                    }
                }
            }
            let mut score = Coverage::default();
            score.shot = options[0];
            score.after_multiple = Some(options[1]);
            score.opportunity = if possible
                && (fit.policy == GrapplePolicy::Full
                    || route::grapple_ready(
                        x,
                        expected_face.round() as i32,
                        m.speed,
                        Flight::jump().curve.seconds
                            - self.floor.saturating_sub(wait) as f64 * TICK,
                        false,
                    )) {
                Opportunity::Ready
            } else {
                Opportunity::Unavailable
            };
            scores.push(score);
        }
        Some(Assessment {
            pair: risk::compare_action(&scores, m, false)?,
            hit: hit.clamp(0., 1.),
            timely: timely.clamp(0., 1.),
            contact: if timely > 0. { contact / timely } else { 0. },
            floor: self.floor,
            partial: self.partial,
            policy: fit.policy,
        })
    }
}

pub(in crate::control) fn assess(
    scene: &Scene,
    recent: &[Frame; 3],
    d: &mut Decision,
    elapsed: f64,
) -> Option<Assessment> {
    let m = d.evidence.learned?;
    let fit = m.grapple?;
    if d.rush
        || scene.hp <= 0
        || d.evidence.projectile
        || d.evidence.latch
        || d.frame.hook.is_some()
        || d.frame.feet.is_none()
        || d.frame.face.is_none()
        || d.landing.is_some_and(|(_, clear)| clear)
        || m.speed <= 0.
    {
        return None;
    }
    let x = d.anchor?;
    let lamp = scene
        .objects()
        .iter()
        .find(|v| v.kind == ANCHOR && v.quality > 0 && v.center().0 == x)?
        .center();
    let phase = Descent::observe(recent, elapsed);
    let mut contact = Flight::jump().contact(elapsed, m.speed)?;
    let mut remaining = contact.travel_px / m.speed;
    if fit.policy >= GrapplePolicy::Descent
        && let Some(v) = phase
    {
        remaining = v.floor as f64 * TICK;
        contact.travel_px = m.speed * remaining;
        contact.pad_px = (v.error * TICK * m.speed).ceil() as i32;
    }
    let speed_error = (m.speed - d.frame.motion.speed?).abs() * remaining;
    let pad = contact.pad_px
        + (speed_error + m.noise * (remaining / TICK).sqrt() + d.evidence.sigma).ceil() as i32;
    let center = ROOT_X + contact.travel_px.round() as i32;
    if route::forward_coast(scene, center, pad) != route::Coast::FatalGap {
        return None;
    }
    d.landing = Some((center, false));
    d.comparison.gap.coast = route::Coast::FatalGap;
    if fit.policy < GrapplePolicy::Projectile {
        return None;
    }
    Window {
        scene,
        lamp,
        m,
        phases: &[(phase?, 1.)],
        face_error: 0.,
        floor: phase?.floor,
        partial: false,
    }
    .evaluate()
}

/// A measured face and the clock of an owned jump can price a rescue
/// without establishing a landing or editing the detector observations.
pub(in crate::control) fn partial(scene: &Scene, d: &Decision, elapsed: f64) -> Option<Assessment> {
    let e = d.evidence;
    let m = e.learned?;
    let f = d.frame;
    if !m.rescue().partial
        || !f.active
        || d.rush
        || scene.hp <= 0
        || e.ambiguous
        || e.projectile
        || e.latch
        || f.hook.is_some()
        || f.feet.is_some()
        || f.healing_y.is_some()
        || e.target.is_none()
        || e.target_samples < 2
        || !matches!(e.progress, Some(1..))
        || e.modes[1] <= 0.5
        || m.speed <= 0.
    {
        return None;
    }
    let x = d.anchor?;
    let lamp = scene
        .objects()
        .iter()
        .find(|v| v.kind == ANCHOR && v.center().0 == x && v.quality > 0)?
        .center();
    let pose = LaunchPose::face_only(elapsed, f.face?.1, e.height?, e.spread)?;
    let t = pose.center as f64 * TICK;
    let speed_error = (m.speed - f.motion.speed?).abs() * t;
    let pad =
        (pose.radius as f64 * TICK * m.speed + speed_error + m.noise * (t / TICK).sqrt() + e.sigma)
            .ceil() as i32;
    let center = ROOT_X + (m.speed * t).round() as i32;
    if route::forward_coast(scene, center, pad) != route::Coast::FatalGap {
        return None;
    }
    Window {
        scene,
        lamp,
        m,
        phases: &pose.phases,
        face_error: e.spread,
        floor: pose.center,
        partial: true,
    }
    .evaluate()
}
