# Phase 6.0 · Optional hook collection

After releasing a swing, Ade can sometimes spend one spare Space press
to sweep elevated coins or props with the rope. The controller calls
this action `Collect`. It requires a safe projected landing without a
latch. A pickup can succeed even when the hook never touches a lamp.

**Schema 27 is the current opt-in policy.** It adds
[transfer recovery during partial observations](#schema-27-transfer-recovery).
It models
[continuous tip motion and future pose uncertainty](#schema-26-trajectory-and-pose-uncertainty)
and evaluates
[all measured launch heights](#schema-25-launch-height) using
[finite-horizon stopping](#schema-24-finite-horizon-stopping) and
[conditional collection](#schema-23-conditional-collection).
It preserves schema 22 [Rush entry recovery](#schema-22-rush-entry).
The collection policy compares the extra value
of pressing now with the probability-weighted value of waiting. It also
checks the swing trajectory and adjusts the available hook reach.
See the [five cases in live-50](#live-50-run-01) and the
[94-run validation](#matched-replay-through-live-50). The safety checks run first.
No reward can bypass them. Passing them does not establish a zero
probability of death.

| Schema 20 benchmark through live-49 | Score | Meaning |
| --- | ---: | --- |
| [Live-42 run 06](../play/results.md#training-record) | **753,240** | Verified result card |
| Same path with forecast coins | **759,446** | Online, 20 optional presses |
| Same path with forecast coins and props | **766,333** | Online planning total, including one chocolate |

The last two rows are offline estimates. The recorded outcome cannot
show what would have happened after the first additional press.
[See the calculation and ranking](#best-run-and-historical-ranking).

- [Schema 27 transfer recovery](#schema-27-transfer-recovery)
- [Schema 26 trajectory and pose uncertainty](#schema-26-trajectory-and-pose-uncertainty)
- [Schema 25 launch height](#schema-25-launch-height)
- [Schema 24 finite-horizon stopping](#schema-24-finite-horizon-stopping)
- [Schema 23 conditional collection](#schema-23-conditional-collection)
- [Schema 22 Rush entry](#schema-22-rush-entry) and [97-run comparison](#p4-validation)
- [Schema 21 timing and landing](#schema-21-timing-and-landing)
- [Controller and safety checks](#controller-and-safety-checks)
- [Pickup probability and response timing](#pickup-probability)
- [Schema 20 reward model, P0–P4](#schema-20-reward-model)
- [Coin and prop valuation](#coin-and-prop-valuation)
- [Press now or wait](#press-now-or-wait) and [worked decisions](#worked-decisions)
- [Manual calibration and validation](#manual-calibration-and-validation)
- [Schema 20 replay results, P5](#schema-20-replay-results)
- [Reproduction and diagnostics](#reproduction-and-diagnostics)
- [Schema 19 reference](#schema-19-reference)

## Schema 27 transfer recovery

This policy changes transfer recovery on a real swing. It leaves
optional collection, jumping and Rush entry on their existing models.
The snapshot stores four independent `handoff` switches. A missing
field on schemas 18–26 keeps all four disabled.

| Switch | Behavior |
| --- | --- |
| P0 · `contact` | [Retain one displaced settling observation](../../src/control/flight/shot.rs) while the body is visible. Only a second distinct on-row observation moving with the same unambiguous lamp may bridge the missing pose. The original launch clock, confirmation limit and latch test remain in force. |
| P1 · `phase` | [Estimate swing speed](../../src/control/flight/landmarks.rs) from advancing, confirmed hook positions before clipping. When contact has left the screen and a fresh rising healing track disagrees with the original prediction, both endpoint speeds must explain the height, the same three distinct markers and the most recent step. Keep the frozen release deadline. |
| P2 · `landmarks` | Keep separate, timestamped face, foot and healing-marker measurements per lamp. Repeats do not advance a track. A partial face can coexist with the third distinct descending cross. Extra transfer eligibility requires an observed fatal gap. A laser over solid floor keeps the original timing. |
| P3 · `partial_risk` | [Score the current shot and delayed opportunities](../../src/control/planner/window/gap.rs) with the existing transfer projectile and fatal-gap solver. Supply missing pose coordinates only to the forecast. Require a measured lamp, positive progress, a unique healing marker and consistent downward travel. |

For P1, if confirmed hook travel is $D$ pixels over $n$ world ticks,
compute the two speeds $60(D\pm\epsilon_x)/n$ using the profile's
hook drift allowance. The original trajectory continues to determine
when to let go. In live-55 run 01, P0 changes frame 10422 from release
to hold. The existing attachment test confirms at 10423. The same
sequence occurs in live-54 run 04 at frames 9808–9809.

For P3 the [partial pose estimate](../../src/physics/descent.rs)
uses the descending marker center plus 22 px as $Y_c$. A missing
face has nominal $Y_c-16$ with perturbations of $\pm16$ px. A missing
foot has nominal $Y_f+27$ with perturbations of $\pm17$ px. These are
rounded median offsets and allowances from 86 face observations and
45 complete poses in live-23 through live-42. The sample required
a visible forward lamp and descending crosses outside Rush, with
$250\le Y_c\le460$ and no visible hook. Measured coordinates stay fixed.
The central loss is the nominal probability. Bounds span the original
timing and trajectory scenarios and the independent pose perturbations.
An unsupported alternative widens the envelope to $[0,1]$.
These are sensitivity ranges. Sparse observations limit their calibration.

After a measured multi-step advance, a visible face and supported
intercept can justify a shot when the nominal gain exceeds the motion
allowance and the entire SHOT interval lies below the WAIT interval.
The controller keeps an independent marker cue on an unresolved vote.
No estimate can fabricate a landing or attachment.

In live-55 run 02, the new speed estimate was 860 px/s from 129 px over
nine ticks. The controller held through frames 7280–7281 and released
at 7282, the first observation past the original deadline. Distinct
crosses at 7290, 7292 and 7294 moved down through Y299, 326 and 357.
At 7294 the controller saw the face at Y378 without feet. P2 and P3
independently select a transfer. P3 estimates SHOT fatal risk of
0.00537% [0.00282%, 0.01137%] and WAIT risk of 38.06219%
[0.04683%, 38.64170%]. In the recording no shot was issued there.
Replay cannot show whether the changed shot attaches or either run survives.

### Matched validation through live-55

The [paired regression](../../tests/unit/calibration/handoff_replay.rs)
loads 100 complete attempts through live-53, the five verified live-54
games and three verified live-55 games. The cleared live-54 startup
has no game. The policies share normalized scenes, both clocks, focus
and Rush evidence. Only the policy switches differ within an attempt.
An attachment counts as confirmed when its latch is seen while the
press is owned. The test preserves every original press and catch.
For a confirmed shot, a changed release must replace an early
`marker-separated` with supported holds through the last observation
before the same frozen deadline, then release on the first due observation.

| Variant | Jumps | Attachment presses | Confirmed | Collection presses |
| --- | ---: | ---: | ---: | ---: |
| Schema 26 or schema 27 with all switches off | 6,833 | 9,636 | 9,562 | 2,186 |
| P0 | 6,833 | 9,636 | 9,564 | 2,186 |
| P1 | 6,833 | 9,636 | 9,562 | 2,186 |
| P2 | 6,833 | 9,637 | 9,562 | 2,186 |
| P3 | 6,833 | 9,637 | 9,562 | 2,186 |
| All | 6,833 | 9,637 | 9,564 | 2,186 |

Use a new report directory. The per-frame CSV uses unit probabilities
for `shot` and `wait`. Empty fields mean there was no transfer pair,
including while holding, releasing or observing an unchanged frame.

```powershell
$d = 'recordings/handoff-study'
New-Item -ItemType Directory -Path $d
cargo build --release --locked
target/release/rush.exe import-auto --through 53 --workers 5 --output "$d/history.json"
$env:RUSH_HANDOFF_DIR = $d
try {
    cargo test --release --locked --lib calibration::handoff_replay::history -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_HANDOFF_DIR
}
```

## Schema 26 trajectory and pose uncertainty

The [trajectory model](../../src/physics/collection/trajectory.rs) changes
the outward tip geometry and estimates where the face will be if Ade waits.
The observed launch height still prices SHOT now. The existing swing model
continues to determine the landing interval and veto unsafe casts.

### Continuous geometry

For face Y $F$, launch lag $d$, tick $t$ and slot $s=t-d$, let $a(F)$
interpolate the six launch offsets in the source at 30 px spacing from
Y250 to Y400. With $u=(\operatorname{clamp}(F,250,400)-300)/60$,

$$
Y_{\mathrm{tip}}=F+a(F)+(b_0+b_1u)(d-1)
                    +(c_0+c_1u)s+\tfrac12s(s-1).
$$

Outside the knots, hold the end coefficients constant and continue to
move the hand and tip with the actual face. There is no eligibility
boundary at a knot. The [fitter](../../src/physics/collection/trajectory.py)
uses robust regression on 301 outward observations before live-54.
On 126 live-54 observations, mean absolute tip error changed from
2.23 to 1.11 px and median error from 2.00 to 0.82 px. These samples
mainly observe the first few extension ticks. Late reach remains uncertain.

The conditional pickup coefficients were refitted on the new distances.
For each held game, both the tip fit and the pickup fit exclude that
game. Across 2,937 labelled tracks, the leave-one-run-out Brier score
changed from 0.09139 to 0.08955. For live-54 alone the scores were
0.09091 and 0.08893. The largest observed positive separation rounded
up to 92 px. This guard still limits distance extrapolation.

### Forecast if Ade waits

The [offline replay](../../tests/unit/calibration/pickup_replay.rs)
collects future observations after eligible poses. A recorded input edge
ends the sample sequence. The controller receives scenes, clocks and
focus only. Training uses 70,488 future pose observations from live-23
through live-42, excluding the quarantined sessions by corpus rules.
Live-45 through live-49 contribute 11,982 separate observations to
measure uncertainty. The final 6,375 observations in live-50 through
live-54 measure prediction error. Multiple horizons can share an origin.

At each lead of one through sixteen world ticks the fitted displacement
uses the latest face displacement per world tick, the measured face and
feet, horizontal pose, remaining safe flight time and the original swing
displacement. Predictions start from the current observation each time.
Beyond sixteen ticks carry the last correction along the swing. Without
a previous face sample, fall back to the uncorrected swing.

| Held-out face observations | Count | Schema 25 mean absolute error | Schema 26 mean absolute error |
| --- | ---: | ---: | ---: |
| One tick | 1,204 | 4.91 px | 1.02 px |
| Two ticks | 1,010 | 9.18 px | 2.35 px |
| Four ticks | 741 | 14.31 px | 6.25 px |
| Eight ticks | 292 | 11.14 px | 8.14 px |
| All leads | 6,375 | 10.84 px | 4.97 px |

At each lead, split calibration residuals into thirds and use the mean
of each third to obtain three possible heights. From the current frame,
each third has weight $1/3$. On subsequent transitions the
[solver](../../src/control/flight/collection/window/stopping.rs) uses
the observed frequencies of moving between thirds after one to four
world advances, with half a count added per cell. With residual group
$i$, callback branch $b$, and future group $j$,

$$
Q_{\mathrm{wait}}(s,i)=
\sum_b p_b(s)\sum_j T^{(k_b)}_{ij}\,V(s_b,j).
$$

The controller chooses between SHOT and WAIT separately for each
observable future pose. It averages those values before the preceding
decision. A missing or expired branch still contributes zero. The
independent coin and close-body timing safeguard uses the historical
geometry in its reference quote. This preserves the coin tie at
live-54 run 05 frame 3017 and the short cast at live-35 run 03 frame 2460.

### Replay and limits

All comparisons use the same 105 runs and 1,038,513 observations.
Relative to schema 25, continuous geometry alone moved four collection
presses. Adding the mean trajectory moved five. The full distribution
also moved five. All 2,132 pickup swings, 6,648 jumps, 9,361 attachment
presses and 9,288 confirmed latches were preserved in each comparison.
All five final timing changes occur before live-50. Replay cannot
measure the pickup outcome of a changed action.

On live-54 run 05 the three collection presses remain at 5743, 8931
and 11364. Excluding that game from the pickup fit produced identical
actions. Frame 8930 projected the next face near Y303 if Ade waited.
The recorded game actually fired and supplied Y286 on the next frame.
Those pixels cannot show the alternative unpressed trajectory. The
replay still shows a sharp WAIT decline, from 15,605 to 4,219, and a
low 21.94% second chocolate forecast.

### Reproduce the trajectory study

Start with the input and manifest from the [pickup workflow](#timing-and-replay).
Use a fresh output directory. Running `height_history` on this revision
also writes the unpressed training rows under `paired/pose`. The Python
step emits the [coast coefficients](../../src/physics/collection/coast_fit.rs)
and the tip and pickup fit for review in the selected local directory.

```powershell
$d = 'recordings/trajectory-study'
New-Item -ItemType Directory -Path "$d/coasts" -Force
cargo build --release --locked
target/release/rush.exe import-auto --through 53 --workers 5 --output "$d/coasts/history.json"
python src/physics/collection/calibrate.py "$d/tracks"
$env:RUSH_HEIGHT_DIR = "$d/coasts"
try {
    cargo test --release --locked --lib calibration::pickup_replay::height_history -- --ignored --exact --nocapture
    python src/physics/collection/trajectory.py "$d/tracks" "$d/coasts/paired/pose" "$d/fit"
    foreach ($mode in 'geometry','mean','distribution') {
        $env:RUSH_PROJECTION = $mode
        $env:RUSH_FORECAST_DIR = "$d/$mode"
        New-Item -ItemType Directory -Path $env:RUSH_FORECAST_DIR
        Copy-Item -LiteralPath "$d/coasts/history.json" -Destination "$env:RUSH_FORECAST_DIR/history.json"
        cargo test --release --locked --lib calibration::pickup_replay::forecast_history -- --ignored --exact --nocapture
    }
} finally {
    Remove-Item Env:RUSH_HEIGHT_DIR, Env:RUSH_PROJECTION, Env:RUSH_FORECAST_DIR -ErrorAction SilentlyContinue
}
```

## Schema 25 launch height

Use every observed face height for calibration, immediate collection and
projected WAIT branches. The hand and tip use the actual height. The
geometry bands at Y300 and Y355 choose trajectory coefficients and never
reject a cast. The controller still checks descent, world progress, an
unused press, pose visibility and a safe landing. The original Y250–420
check remains only for historical compatibility. At newly eligible
heights the old policy had no timing decision to protect, so its gold
distance table cannot override the conditional forecast.

Removing the face filter from the [fitter](../../src/physics/collection/calibrate.py)
added the gold track from manual run 01 frame 4656 at Y424. The refit
includes 2,937 labelled tracks from 343 casts. The observed launch heights
span Y250–424. No labelled launch covers Y223, so the model extrapolates
there. The estimates at those heights have no direct validation.

The [height adjustment](../../src/physics/collection/conditional.rs)
uses a run-level jackknife. For each of the $N$ runs with labels,
refit without that entire run. Let $b_j$ denote the resulting face-height
coefficient in log odds per pixel. The standard error and adjusted log
odds for a launch at $F$ are

$$
s_b = \sqrt{\frac{N-1}{N}\sum_{j=1}^N (b_j-\bar b)^2},
\qquad
z'_d=z_d-s_b\max(0,F_{\min}-F,F-F_{\max}).
$$

The one-standard-error deduction is a conservative scoring choice.
The fitted $s_b$ is approximately 0.001828 per pixel. It accounts for
uncertainty in the extrapolated height effect, leaving uncertainty in
the physical rope trajectory unmeasured. Each validation fold estimates
both the extrema and the error using only its training runs. The pooled
leave-one-run-out Brier score is 0.09139. Calibration exports the
coefficients and height evidence separately in `all.json` and
`all-height.json`, with corresponding `held` files for live-54 run 05.

### Height replay

Across the same 105 live runs, 465 frames outside the old band received
a comparison. Five proposed shots had Y below 250 and two had Y above 420.
All 6,648 jumps, 9,361 attachment presses and 9,288 confirmed latches
matched schema 24. Of the 2,129 prior collection casts, 2,099 kept their
timing, four moved earlier and 26 moved later. Three additional swings
gained a collection shot. Six retimed presses had positive gold proxies
in the recordings. Their new outcomes are unknown.

In live-54 run 05 the first chocolate moved from replay frame 5746 to
5743 at Y238. Frame 5738 was ascending. Subsequent descending poses from
Y223 gained estimates. The other two presses remained at 8931 and 11364.
The replay still sees the effects of the recorded shot at 5737.

Use the [paired test](../../tests/unit/calibration/pickup_replay.rs)
with the same through-53 manifest and five verified live-54 archives.
Place `history.json` in a new report directory before running the test.

```powershell
$env:RUSH_HEIGHT_DIR = 'recordings/height-study'
try {
    cargo test --release --locked --lib calibration::pickup_replay::height_history -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_HEIGHT_DIR
}
```

## Schema 24 finite-horizon stopping

A swing supplies one optional shot. At each possible next observation,
Ade can take that shot, keep waiting or lose the opportunity. The
[solver](../../src/control/flight/collection/window/stopping.rs) works
backward from the conservative landing deadline. It only uses the
current scene, the current swing fit and the online cadence forecast.

Let $n$ count world ticks since the current observation, $e$ be the
accumulated callback time beyond nominal world travel and $c$ describe
whether the last observation advanced one tick or several. Let $T$ be
the remaining safe flight time measured at the root. At state $s=(n,e,c)$
the available duration is $T-n/60-e$. A mark advances by $vn/60$ pixels
from the initial observation. Repeated images consume time without moving
the mark. The predicted launch height follows the swing curve at $n/60$.
The last advance selects the forecast response and next cadence.

$$
\begin{aligned}
Q_{\mathrm{shot}}(s)&=R(n,e,c),\\
Q_{\mathrm{wait}}(s)&=\sum_b p_b(s)\,V(n+k_b,e+\delta_b,c_b),\\
V(s)&=\max\left\{Q_{\mathrm{wait}}(s),
    Q_{\mathrm{shot}}(s)\mathbf1_{Q_{\mathrm{shot}}(s)\ge G}\right\}.
\end{aligned}
$$

Here $R$ is the schema 23 conditional reward for a single cast, $G$ is
the value of one gold coin, $k_b$ is world travel in ticks and
$\delta_b=\max(0,\text{callback duration}-k_b/60)$. One shot ends the
decision. An eligible tie fires. Expired branches and lost observations
have value zero. Their mass is never redistributed. The existing
[observation model](../../src/control/flight/collection/window.rs)
supplies immediate advances, one repeat, latency quintiles, pose loss
and a possible recovery after four ticks. The solver shares continuation
values across equivalent states. Sixteen subdivisions per game tick
preserve whole-tick release boundaries. It keeps the initial fractional
time through the first transition and rounds subsequent budgets down.

The [controller](../../src/control/flight/collection.rs) reevaluates the
real scene on every callback. Existing safety gates, the minimum
seven-tick future reach for a prop, and the coin and body timing
safeguards still apply. A shorter current shot remains available.
In an exploratory replay, pricing future prop holds down to three ticks
shifted the second chocolate to frame 8934. The safeguard then selected
a coin-only shot with zero chocolate credit. The final policy keeps the
original minimum future reach.

For a conditional quote, `collect_next` and `collect_wait_expected`
report the continuation value. `collect_wait_one` remains the nominal
next-tick price for diagnosis. `collect_wait_probability` is the
probability of eventually pressing if Ade waits, distinct from the
probability of collecting any particular item. If a timing safeguard
selects the incumbent quote, the CSV reports its original operands.

### Paired replay through live-54

The [paired test](../../tests/unit/calibration/pickup_replay.rs) compared
schemas 23 and 24 on the same 105 retained games and 1,038,513 observations.
All actions matched, including 6,648 jumps, 9,361 attachment presses,
9,288 confirmed latches and 2,129 collection casts. Among 11,336 frames
with both quotes, displayed WAIT rose on 5,024 and fell on 18. All 18
also changed the SHOT quote as the timing safeguard selected a different
valuation. The recorded run-05 decisions predate both policies.

| Live-54 run 05 | Original frame | SHOT | WAIT in schema 23 | WAIT in schema 24 | Replay press | SHOT / WAIT at press | Predicted pickup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Chocolate | 5737 | 7,608.60 | 13,462.42 | 14,503.40 | 5746 | 14,631.97 / 13,383.29 | 97.23% |
| Chocolate | 8930 | 3,318.95 | 7,504.83 | 10,902.85 | 8931 | 4,810.02 / 4,447.39 | 21.13% |
| Fragment | 11360 | 535.15 | 641.44 | 3,705.26 | 11364 | 4,000.76 / 3,846.21 | 89.64% |

All 13,587 actions also matched when the pickup fit excluded run 05.
The images after the original press still show the consequences of that
press, including a pose change on the first chocolate. A replay can
verify decision timing but cannot confirm the outcome of a changed cast.
The second chocolate still has a low pickup forecast.

To repeat the comparison, place the through-53 `history.json` from
[the calibration workflow](#timing-and-replay) in a fresh local directory.
The test opens the five verified live-54 archives separately.

```powershell
$env:RUSH_STOPPING_DIR = 'recordings/stopping-study'
try {
    cargo test --release --locked --lib calibration::pickup_replay::stopping_history -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_STOPPING_DIR
}
```

## Schema 23 conditional collection

The [pickup fit](../../src/physics/collection/conditional.rs) scores each
visible item once per possible response lag. A close approach late in
the cast carries less weight than the same approach during extension.

For lag $d$, the [sweep](../../src/physics/collection.rs) measures three
minimum distances to the moving rope. $D$ uses every reachable tick,
$E$ uses ticks through 8 and $O$ uses the first seven extension samples
$0\le t-d<7$. All stop at the planned release deadline. Use speed $v$
in px/s, launch face height $F$ and horizontal pose
$X=x_{\rm face}-x_{\rm feet}$ in reference pixels. WAIT projects height
on the swing and carries forward the last observed horizontal pose.

$$
\begin{aligned}
z_d &= \beta_0+\beta_1 D/10
 +\beta_2\min(E/20,2)+\beta_3\min(O/20,2)\\
&\quad+\beta_4(v-800)/200+\beta_5(F-300)/60+\beta_6 X/40+b_{\rm kind},\\
P_{\rm rope} &= \sum_{d=1}^3 P(d)\,
  \mathbf{1}_{D_d<88}\,(1+\exp(-z_d))^{-1}.
\end{aligned}
$$

The last five coefficients are offsets for silver, chocolate, fragment,
shield and magnet. Gold is the reference. Nonpositive distance slopes
ensure additional reachable ticks cannot reduce the probability at
fixed pose and lag. The 88 px guard rounds up the largest positive
proxy distance. It limits extrapolation and gives no physical collision
guarantee. Coast, magnet and marginal-value calculations still apply.

### Evidence and limitations

The [offline fitter](../../src/physics/collection/calibrate.py) scanned
five manual runs and 105 retained live runs through live-54 run 05.
There were 82 manual post-swing presses without a forward lamp and 269
live collection presses. The 93 live runs before live-50 provided no
optional collection actions. Mandatory lamp shots involve different
attachment physics and supply regression coverage only.

The fitter follows elevated tracks, limits observation time before
body arrival and checks for survivors by identity or projected position.
Disappearance requires a matching counter increase or shield activation.
A surviving mark is a negative proxy. Overlapping pickups, magnet
attraction, occlusion and brief HUD errors can confound these labels.
The 2,936 tracks from 342 presses comprise 2,882 gold, 41 silver,
10 fragment, two chocolate and one shield. Both chocolates are misses
from the target game. There was no reliable magnet activation label.
Rare item offsets shrink toward the shared curve. An unseen type
uses a zero offset.

Ridge logistic regression uses penalty 1 on shared slopes, 8 on item
offsets and zero on the intercept. Observed response lag comes from
world progress and the first identifiable hook slot. Unidentified casts
share an empirical lag prior with half a count added per category.
Validation holds out complete runs and uses a training-only lag prior
for both predictors. Replay uses the controller's causal response
mixture. The folds assess coefficients on this corpus. The policy
was developed with the live-54 examples in view.

| Leave-one-run-out Brier score | Tracks | Old distance table | Conditional |
| --- | ---: | ---: | ---: |
| Manual | 553 | 0.08065 | 0.08204 |
| Live | 2,383 | 0.15509 | 0.09360 |
| Live-54 run 05 alone | 225 | 0.19388 | 0.10296 |
| Combined | 2,936 | 0.14107 | 0.09143 |

### Timing and replay

The [WAIT comparison](../../src/control/flight/collection/window.rs)
can price a future seven- or eight-tick prop cast when a full cast would
expire. A current shorter fallback remains eligible. The seven-tick
minimum for future prop shots is a scheduling preference. It prevents
repeated deferral into the last three ticks. The original landing,
hazard, input and release checks remain in force.

The unrestricted trial dropped four optional shots with positive
gold proxies. The [controller](../../src/control/flight/collection.rs)
therefore allows a timing change only when prop value covers the greater
of one gold and the coin component. Every visible mark of a credited
prop type must also stay outside body reach for a full cast plus the
four-tick pose recovery window. Otherwise, when the policies disagree,
the controller keeps the schema 22 action and reports the complete quote
that selected it. Pinned schema 19–22 snapshots retain their arithmetic.

The [paired regression](../../tests/unit/calibration/pickup_replay.rs)
replays 1,038,513 frames using the same clock pair, focus and measured
Rush cue for both policies. It uses the base profile before live-50
and the saved calibration of each later attempt with the same Rush
controls. All 6,648 jumps, 9,361 attachment presses and 9,288 confirmed
latches were preserved. Of 2,129 optional casts, 49 moved and none
lost their swing. The only timing changes from live-50 onward were
the three target shots in live-54 run 05.

| Target | Original frame | New SHOT / WAIT there | New press frame | SHOT / WAIT at new press | Prop probability at new press |
| --- | ---: | ---: | ---: | ---: | ---: |
| Chocolate | 5737 | 7,608.60 / 13,462.42 | 5746 | 14,631.97 / 13,383.29 | 97.23% |
| Chocolate | 8930 | 3,318.95 / 7,504.83 | 8931 | 4,810.02 / 4,447.39 | 21.13% |
| Fragment | 11360 | 535.15 / 641.44 | 11364 | 4,000.76 / 3,846.21 | 89.64% |

Excluding the target game from the fit produced identical actions.
The later images still contain the original casts. In particular the
first shot changes the face pose, and the replay next finds it eligible
at frame 5746. These forecasts cannot establish new catches or scores.

For a fresh report, run the following commands at the repository root.
The fitter expects NumPy and the original manual traces and detection
CSVs under `recordings/projectile-validation-221949`. The importer stops
at the last complete session. The paired test separately opens the five
verified live-54 archives. The sixth startup was cleared before a game.

```powershell
$d = 'recordings/pickup-study'
python src/physics/collection/calibrate.py "$d/fit"
cargo build --release --locked
target/release/rush.exe import-auto --through 53 --workers 5 --output "$d/history.json"
$env:RUSH_PICKUP_DIR = $d
try {
    cargo test --release --locked --lib calibration::pickup_replay::paired_history -- --ignored --exact --nocapture
} finally {
    Remove-Item Env:RUSH_PICKUP_DIR
}
```

## Schema 22 Rush entry

The [entry controller](../../src/control/rush.rs) assists the first
jump while the screen changes to the Rush lane. The original running
pose check and the existing takeoff, grapple, transfer and release
rules remain available. The new evidence can authorize a Rush jump only.
It never supplies a synthetic ground contact or attachment.

### Opening and takeoff cues

The four switches below are stored in `rush_entry` on the schema 22
snapshot. They share the transition and hazard checks, even when a
single source of evidence is tested. This keeps each comparison within
the same eligibility window.

| Change | Decision rule |
| --- | --- |
| P0 · `entry` | Track the gauge from filling to the opening. After establishing the lane, one measured running pose with motion can recover a missed sequence. |
| P1 · `lane` | Use a leftward shift of 8–38 px in the upper three-coin stroke to confirm motion when the ordinary pose is unavailable. |
| P2 · `face` | Count three compatible face observations, including the supplemental measurement described below. Require a moving stroke or a positive world advance. |
| P3 · `guard` | Require an idle and ready key, no swing, latch or projectile, and keep a dispatched jump locked across missing poses. Two advancing observations with both face and feet above the running band unlock ordinary re-entry. |

The controller must observe four fragments and a gauge below 95%,
then the full gauge. The additional entry path is available down to
95%. A full gauge on its own cannot arm it on resume. The transition
flash may obscure the terrain. Losing terrain clears the lane samples.
A focus or clock failure clears the entry state. The original late
jump check still requires at least 9% Rush.

For three consecutive observations, require a measured floor covering
X 220–740, no visible gap, laser, obstacle or hook, and at least 12
gold coins above Y 500. A measured airborne pose vetoes the fallback.
The [takeoff cue](../../src/control/route.rs) is a lamp at X 620 or
farther ahead or, before the first lamp, a top-row stroke beginning
at X 540–650. A current or immediately preceding reliable runner
gives the existing tracker the first three cue observations to complete
its ordinary launch. This preserved the timing of 13 previously early
jumps that moved in the first trial.

### Supplemental face measurement

The [Rush face check](../../src/rush_pose.rs) reads the normalized
960 × 740 pixels only for a missing player in a high-gauge lane. It
uses the original face and warm Rush color masks in X 258–343 and
Y 512–564. Count the strongest 25-row band. Accept 24–235 matching
pixels centered in X 287–317 and Y 532–552 only with corroborating
costume and hem pixels. At least 500 dark pixels must cover at least
22 rows in the costume region, with another hem check of 320 pixels.
A dark pixel has no channel above 85.

The [offline sample](../../recordings/phase6-rush-97/calibration.csv)
contains 10,366 frames from 146 Rush entries. In live-23 through
live-38 the patch matched 186 of 342 missing pre-jump faces on
frames with at least 95% Rush and 12 visible gold coins. It matched
none of 1,129 frames in the same gauge and coin range starting five
frames after a recorded jump. These are checks against timing labels,
not independent ground truth for every pose.

This is a supplemental Rust check on CUDA-normalized pixels. Raw CUDA
detections, object counts and historical scene digests stay unchanged.
Cached replay reads the original candidate frames and verifies both
clocks. The batch validation tape retains the supplemental observation.
In the learning CSV, `rush_face` indicates this pixel match. The action
reason identifies the winning route, which can differ from that flag.

### P4 validation

The [paired regression](../../tests/unit/control/rush_replay.rs) covers
97 full attempts and 945,055 frames. Count a sustained Rush from the
first positive reading through the positive interval lasting at least
five seconds. Report the first jump, using the gauge on that frame.
The controller receives only the current scene, supplemental observation,
focus and clocks. Recorded actions are used for comparison afterward.

| Variant | 100% | 99% | Below 99% | No jump |
| --- | ---: | ---: | ---: | ---: |
| Schema 21 | 128 | 2 | 14 | 2 |
| P0 only | 128 | 4 | 12 | 2 |
| P1 only | 139 | 7 | 0 | 0 |
| P2 only | 138 | 6 | 2 | 0 |
| P3 only | 128 | 2 | 14 | 2 |
| Schema 22 combined | 139 | 7 | 0 | 0 |

| Attempt and Rush | Original | Combined | Reason |
| --- | ---: | ---: | --- |
| Live-51 run 01, first | 4068 · 84% | 4015 · 100% | `rush-entry-lane` |
| Live-51 run 01, second | 9432 · 72% | 9339 · 100% | `rush-entry-lane` |
| Live-52 run 01, first | No jump | 3935 · 100% | `rush-entry-face` |

The combined online replay preserved all 130 original jumps at 99–100%
on their original frames. The comparison flags 14 displaced presses
because those late Rush jumps moved earlier. Two more jumps appeared
in entries with no original jump. All 8,454 attachment presses, 8,384
confirmed catches and 1,946 optional collection presses were preserved.
No extra opening taps or changed stops appeared. The 10 failed
protected checks also fail with the previous profile.

The [event table](../../recordings/phase6-rush-97/review/jump-comparison.csv)
and [per-run checks](../../recordings/phase6-rush-97/review/rush-checks.csv)
are local. The archived trajectory cannot respond to a newly proposed
jump. In particular live-52 run 01's first Rush contains no subsequent
recorded grapple. Live takeoff, first-lamp capture and gold yield still
need a separate live measurement.

## Schema 21 timing and landing

The controller still needs a released, owned swing, measured face and
feet, advancing world motion, a descending pose and a clear landing.
The two new switches live under `physics.collection.timing`. With
`weighted_wait` and `trajectory` both false, the paired online replay
reproduces all schema 20 opportunity rows. Explicit pins for schemas
19 and 20 retain their previous behavior.

### Probability-weighted WAIT

The old decision assumed another usable observation one tick later.
The [timing calculation](../../src/control/flight/collection/window.rs)
uses the current cadence distribution for one, two or three advances.
A repeated frame consumes wall time before the next advance. Each
branch uses the transfer response distribution for its step count.
Travel uses world steps. The time charged to the deadline is the
larger of nominal step time and modeled observation latency.

The [offline fit](../../recordings/phase6-timing-94/calibrate.py) samples
901 positive quotes in 16 live-34 through live-38 attempts. A usable
observation has measured progress, the two landmarks, descent and no
damage blink. The following fractions describe the next distinct
observation. They are estimates from correlated frames.

| Observed face drop | Immediate advance | After a repeat |
| --- | ---: | ---: |
| One pixel | 25 / 103 | 7 / 16 |
| At least two pixels | 652 / 698 | 75 / 84 |
| Missing or other | 677 / 801 | 82 / 100 |

Each latency distribution uses five equally weighted samples at the
10th through 90th percentiles. Multiple advances share the two-step
latency fit. The one-pixel case often occurs near a reversal. After a
lost observation, 111 of 124 direct cases and 10 of 18 repeat cases
recovered a usable pose within 80 ms. Price that recovery once at the
pooled median of four ticks. During recent healing, use the separate
35 / 52 availability estimate and omit speculative recovery. This
small sample used the first nine recorded frames after a heal.

For each possible advance and elapsed time, project the face band,
remaining reach and item geometry. A branch past the deadline, outside
the pose band or worth less than a gold coin contributes zero. Keep
that lost probability in the denominator. Let $w_j$ be the remaining
branch mass and $R_j$ its projected reward.

$$
\begin{aligned}
P_{\mathrm{usable}}&=\sum_j w_j,\\
W_{\mathrm{expected}}&=\sum_j w_j R_j,\\
W_{\mathrm{decision}}&=\min(W_{\mathrm{one}},W_{\mathrm{expected}}).
\end{aligned}
$$

The controller defers a qualifying shot only if **both** the ordinary
one-step alternative and the weighted forecast beat it. The initial
uncapped expectation missed four previously selected swings in the
combined online replay. A profitable skip had outweighed a favorable
press on the current frame. The final comparison preserved all four.

### Trajectory and release

The [landing check](../../src/control/flight/collection.rs) requires
one measured floor span covering the entire touchdown interval plus
60 ms of travel for a subsequent tap. Let $L_{\min}$ and $L_{\max}$
be the early and late predictions, $v_-$ and $v_+$ the smaller and
larger of measured and corrected speeds, and $\sigma_x$ scroll error.

$$
\begin{aligned}
x_{\mathrm{near}}&=287+\lfloor\max(0,v_-L_{\min}-\sigma_x)\rfloor,\\
x_{\mathrm{far}}&=287+\lceil v_+(L_{\max}+0.060)+\sigma_x\rceil .
\end{aligned}
$$

A detected gap can precede contact only when it ends at or before
$x_{\mathrm{near}}$. The current feet and the fitted early descent at
the far lip must both clear its top. The test assumes an unattached
press follows the released swing. A forward lamp, obstacle or laser
still vetoes the shot. Recheck support and hazards while holding.

$$
N=\min(9,\lfloor 60L_{\min}\rfloor),\qquad \tau=N/60.
$$

Require at least three ticks for the response delays. The landing
margin already includes a callback allowance. End both the rope and
magnet predictions at tick $N$ and request key-up on the first callback
at or beyond $\tau$. While a full sweep fits, WAIT values only future
full sweeps. Shorter sweeps become a fallback when fewer than nine
ticks remain. A zero WAIT can therefore coexist with reachable items.

A full measured pose remains mandatory for entry. During an existing
hold only, recent healing can bridge a missing landmark for up to
80 ms of pose age using the estimated foot height plus spread.
Ground contact, uncertain terrain, damage blink during the bridge,
Rush or a new forward hazard can still end the hold. The deadline
never extends.

### Live-50 run 01

These are batch replay decisions at the selected press, which can
precede or follow the screenshot. SHOT and WAIT are estimated extra
points. The probability column is the modeled chance of retaining a
qualifying future option, before applying the one-step comparison.

| Case | Scene | Press | SHOT | WAIT | Usable | Ticks | Release |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Magnet at 535 m | 2314 | 325.882 | 323.390 | 93.40% | 9 | 2323 |
| 2 | Shield at 694 m | 2870 | 281.948 | 261.898 | 99.31% | 8 | 2879 |
| 3 | Healing at 788 m | 3183 | 525.728 | 428.670 | 67.31% | 9 | 3192 |
| 4 | Gold triangle at 831 m | 3339 | 1,039.720 | 0.000 | 0.00% | 9 | 3349 |
| 5 | Gold block at 901 m | 3585 | 394.000 | 139.560 | 33.00% | 9 | 3595 |

Frame 2870 had 149.726 ms of conservative airtime. Eight ticks fit.
Frame 3339 had 163.317 ms, enough for a full sweep now but insufficient
to defer another full sweep. Frame 3183 fired on a visible pose before
the healing effect hid the feet. All five release reasons were
`pickup-complete`. At 694 m the forecast came from coins alone. The
shield's presence does not imply the rope reached it.

### Matched replay through live-50

The 94 original attempts contain 908,855 frames. Each intervention
uses the same schema 20 prop pricing. Count a window as resolved when
the press and planned release both occur before recorded ground contact.

| Online variant | Five windows resolved | Collection presses | Interrupted | Mean coin points | Mean prop value |
| --- | ---: | ---: | ---: | ---: | ---: |
| Schema 20 | 0 | 1,430 | 24 | 4,248.67 | 3,549.56 |
| Weighted WAIT only | 1 | 1,497 | 17 | 4,265.26 | 3,875.84 |
| Trajectory only | 4 | 1,868 | 23 | 5,899.41 | 5,621.43 |
| Both | 5 | 1,880 | 12 | 5,549.31 | 5,455.69 |

Online and batch preserved 5,854 jump presses, 8,118 attachment presses
and 8,049 confirmations. Frozen preserved 5,854, 8,115 and 8,047
respectively. The four batch journals reproduced all attempts.
The 10 existing failed protected checks were identical across all four
variants. The combined online replay retained every original collection
swing and added 450. Of the 508 retimed swings, 370 had lower forecast
reward. Trajectory alone had the larger aggregate coin forecast.
Only a new live run can establish the effect on actual pickups or safety.

Use the [four-way comparison](../../recordings/phase6-timing-94/final/comparison.csv),
[matched swings](../../recordings/phase6-timing-94/final/swings.csv),
[case decisions](../../recordings/phase6-timing-94/final/live-50-cases.csv)
and [frame timeline](../../recordings/phase6-timing-94/final/live-50-timeline.csv).
For the same source data, use the [replay commands](../phase-6.md#complete-history-comparison).
Pass the same pin to `--model` and `RUSH_COLLECTION_PROFILE` when
testing an isolated variant. The original live-50 recording used schema
20. The additional actions are counterfactual.

### Reading schema 21 logs

| Learning field | Meaning |
| --- | --- |
| `collect_reward` | Current SHOT value |
| `collect_next` | WAIT used for the actual decision |
| `collect_wait_one` | Ordinary one-tick projection |
| `collect_wait_expected` | Weighted expectation before the one-tick cap |
| `collect_wait_probability` | Usable branch mass with weighting, or the nominal timing indicator when disabled |
| `collect_earliest_ms` | Conservative time remaining to touchdown |
| `collect_hold_ticks` | Planned outward reach and release horizon |

The remaining sections describe the shared geometry and the original
schema 20 study. Use the schema 21 changes above for the current timing,
landing requirements and key lifetime.

## Controller and safety checks

[Model selection](../../src/model/mod.rs) enables collection with
`--phase6 online`, `frozen`, `batch` or `shadow`. It promotes the
[built-in schema 18 profile](../../src/model/default.json) to schema 27
in memory or accepts a pinned schema 19 through 27 snapshot. Older schemas are
ineligible. The standard controller and the Phase 5.7 default remain
unchanged. Online adapts within an attempt, frozen keeps the calibration
fixed, and batch can carry validated changes to the next attempt. Shadow
keeps Phase 5.5 in control and records the candidate separately. See the
[mode and journal workflow](../phase-5.6/workflow.md).

### Entry conditions

[Flight control](../../src/control/flight.rs) checks collection before
the ordinary transfer decision. [Collection eligibility](../../src/control/flight/collection.rs)
requires all of the following.

| Check | Required observation |
| --- | --- |
| Input | The controller owned the swing and released Space at or after the latch. At least 60 ms have passed since release. No key is held and the airborne attempt is unused. |
| Motion | Active, airborne, descending, off the ground, with at least one world step of progress. Both face and feet are visible. Only schemas 19–24 require face Y in $[250,420]$. |
| Speed | Measured speed in $[400,1150]$ px/s and positive corrected speed. A fitted swing prediction and transfer response probabilities are available. |
| Visibility | No visible hook, selected anchor, tracked target, ambiguous target, latch or projectile. |
| Player | Positive scene HP, no damage blink or healing marker. No Rush, Rush exit or swing started during Rush. |
| Terrain | The ordinary landing forecast is clear and the full interval below has measured support. |

A ground jump alone cannot qualify. If a check fails or the reward
comparison declines the press, normal flight logic continues. The
[Phase 5.7](../phase-5.7/README.md) grapple and transfer policies still
handle shots that need a lamp. In particular, `collect_next` measures
the value of delaying a pickup, whereas SHOT/WAIT fatal probabilities
measure survival when considering an attachment.

### Landing interval

Coordinates use a $960 \times 740$ reference frame with positive Y
downward. Ade's horizontal position is $x_0=287$ px. Objects move left
at positive scroll speed. Times are in seconds unless given in ticks.

Let $e$ be elapsed time since the swing fit, $T$ the fitted time from
that fit to landing, and $m$ the timing margin. The remaining flight
time $L$ and its bounds are

$$
\begin{aligned}
e &= t_{\mathrm{obs}}-t_{\mathrm{fit}}, & L &= T-e,\\
L_{\min} &= L-m, & L_{\max} &= L+m.
\end{aligned}
$$

In schemas 19 and 20 the earliest landing must allow the full hold time
$\tau=\frac{9}{60}=0.150$ s. To bound the far edge of the required
floor, use the larger of the corrected speed $v$ and measured speed
$v_{\mathrm{raw}}$, plus the scroll uncertainty $\sigma_x$ in pixels.

$$
x_{\mathrm{far}}=x_0+
\left\lceil
\max(v,v_{\mathrm{raw}})(L_{\max}+0.060)+\sigma_x
\right\rceil
$$

One floor detection with positive quality must cover the entire
interval. The entry checks are

$$
L_{\min}\ge\tau,\qquad
x_{\mathrm{left}}\le x_0,\qquad
x_{\mathrm{far}}<x_{\mathrm{right}}.
$$

The extra 60 ms protects the interval before the next tap. The
controller rejects **any** lamp whose center is ahead of $x_0$ and
any gap, laser or obstacle with its right edge beyond $x_0$, including
hazards beyond the predicted landing. It cannot join two partial
floor detections to pass this test.

For example, with 240 ms remaining, a 30 ms margin, maximum speed
800 px/s and 4 px of scroll uncertainty, the earliest landing is
210 ms away. The required floor reaches

$$
x_{\mathrm{far}}=287+\left\lceil 800\times 0.330+4\right\rceil=555.
$$

A floor ending at 555 fails. One ending at 556 covers the required interval.

### Key lifetime

The table gives the original schedule. Schema 21 uses the
[adaptive schedule](#trajectory-and-release) for both the hold and key-up.

| Trace reason | Action | Controller effect |
| --- | --- | --- |
| `pickup-hook` | `Collect` | Press Space, enter Grappling, spend the attempt, clear the pending latch and store a shot with no target. |
| `pickup-flight` | `Hold` | Continue holding while the elapsed time is below 150 ms and the continuation checks pass. |
| `pickup-complete` | `Release` | Request key-up on the first callback at or after 150 ms and return to Falling. |
| `pickup-interrupted` | `Release` | Release early on grounding, missing face or feet, depleted HP, Rush, loss of floor under Ade, or a new forward lamp or hazard. |

The [controller](../../src/control/mod.rs) applies global stop conditions
before processing a held collection shot. The continuation check looks
for floor under $x_0=287$. The longer floor check applies on entry.
Elapsed time drives key-up, so a delayed callback can extend the actual
hold. Releasing does not refund the attempt or queue a jump.

## Pickup probability

[Cast::reward and Cast::contact](../../src/physics/collection.rs)
use only the current view, swing curve, response forecast and player
state. Write $v$ for corrected speed and $w$ for the proposed delay
before pressing. The controller compares $w=0$ with $w=1/60$ s.

### Exclude likely body pickups

Only visible pickups with positive detection quality are eligible.
For a center $(x_i,y_i)$, let $f(t)$ be the fitted foot height at time
$t$ after the swing fit. Compute the horizontal distance remaining at
press time, the time to cross Ade's position, and the vertical offset
at that crossing.

$$
\begin{aligned}
\Delta x_i(w)&=x_i-x_0-vw,\\
t_i^{\mathrm{cross}}&=\frac{x_i-x_0}{v},\\
\Delta y_i&=f(e+t_i^{\mathrm{cross}})-y_i.
\end{aligned}
$$

Exclude the mark from **direct rope credit** if either condition holds,
given pickup radius $\rho$
and measured body band $[y_{\min},y_{\max}]$.

$$
\Delta x_i(w)\le\rho
\quad\text{or}\quad
\min(y_{\min},-18)\le\Delta y_i\le\max(y_{\max},74).
$$

The built-in radius is $\rho=56$ px. The measured band $[-49,41]$ and
ordinary band $[-18,74]$ give the inclusive interval $[-49,74]$.
Crossing time is measured from the observation, so the second test
uses the same time for either proposed press. The filter approximates
what Ade would collect on her existing path. The [coast calculation](#schema-20-reward-model)
also considers the width of the contact window. A magnet or shield
expected on the coast can affect the value of other items even when
it earns no direct rope credit.

### Response delay

A press may first produce a visible hook after one, two or three world
ticks. Collection borrows the [automatic transfer timing model](../../src/physics/projectile/probability.rs).
These weights describe response latency. Lamp contact probability
does not enter the pickup calculation.

For counts $c_1,c_2,c_3$ of one-, two- and three-tick responses, the
smoothed frequency of delay $d$ is

$$
b_d=\frac{c_d+0.5}{\sum_{j=1}^{3}c_j+1.5},
\qquad d\in\{1,2,3\}.
$$

With usable timing, the current press uses a logistic model for a
one-tick response and splits the remaining mass in the pooled
two-to-three-tick ratio. Let $\boldsymbol{\beta}$ be the `shots.first`
coefficients in the [profile](../../src/model/default.json) and
$\mathbf{z}$ the feature vector.

$$
\begin{aligned}
p_1&=\frac{1}{1+\exp(-\boldsymbol{\beta}^{\mathsf T}\mathbf{z})},\\
p_3&=(1-p_1)\frac{b_3}{b_2+b_3},\\
p_2&=1-p_1-p_3.
\end{aligned}
$$

For an automatic collection press, the model uses the transfer flag.
The manual and Rush flags are both zero. Write $g$ and $g'$ for current
and previous world-step progress, $o$ for the capture offset and
$u_o,u_c$ for observation and capture intervals. Clock inputs are in
microseconds. The normalized interval and feature vector are

$$
J(u)=\operatorname{clamp}\left(\frac{60u}{10^6}-1,-1,2\right).
$$

$$
\mathbf{z}=
\begin{pmatrix}
1\\ 0\\ 1\\ 0\\
\operatorname{clamp}\left((v-800)/200,-2,2\right)\\
\mathbf{1}[g=0]\\
\mathbf{1}[g\ge 2]\\
\mathbf{1}[g'=0]\\
\mathbf{1}[g'\ge 2]\\
\operatorname{clamp}\left(60o/10^6,-1,1\right)\\
J(u_o)-J(u_c)
\end{pmatrix}.
$$

Each comparison contributes 1 if true and 0 otherwise. Missing
previous progress sets both previous indicators to zero. For example,
at 800 px/s with two successive one-step advances, zero offset and
matching intervals, only the intercept and transfer flag contribute.
The logit is approximately $-1.66403$, so the response distribution is
$(15.92\%,83.78\%,0.30\%)$. This illustrates why a particular frame can
differ from the pooled fallback. The future observation's timing is
unknown, so the delayed forecast uses the one-step advance distribution
directly.

| Response source | Profile counts | One tick | Two ticks | Three ticks |
| --- | ---: | ---: | ---: | ---: |
| Current fallback when timing is unavailable | 1196, 417, 1 | 74.0638% | 25.8434% | 0.0929% |
| One step later, `timing.future[0]` | 672, 341, 1 | 66.2235% | 33.6288% | 0.1477% |

### Moving rope and tip

For schemas 19–25, project the observed face height $F_{\mathrm{obs}}$
to the proposed press using the fitted swing and select the launch
band at that height. Schema 26 uses the
[continuous fit](#continuous-geometry) for the candidate.

$$
F=F_{\mathrm{obs}}+f(e+w)-f(e)
$$

| Face Y at press | Origin offset $a$ | Extra offset $b$ per delayed tick | Initial rise $r$ per tick |
| --- | ---: | ---: | ---: |
| $F<300$ | −46 | 14 | 32 |
| $300\le F<355$ | −54 | 16 | 30 |
| $F\ge355$ | −60 | 16 | 25 |

For each response lag $d\in\{1,2,3\}$, sample integer ticks
$t=d,\ldots,9$ from the press. The hook has advanced $s=t-d$ steps.
The profile sets `launch_dx` to 76 px and `hook_dx` to 38 px. At each
tick the item, hand and tip positions are

$$
\begin{aligned}
\mathbf{I}_i &=
\begin{pmatrix}x_i-v(w+t/60)\\y_i\end{pmatrix},\\[4pt]
\mathbf{H} &=
\begin{pmatrix}
x_0+38\\
F-18+(10+0.08(F-280))t+\tfrac12 t^2
\end{pmatrix},\\[4pt]
\mathbf{T} &=
\begin{pmatrix}
x_0+76+38s\\
F+a+b(d-1)-rs+\tfrac12 s(s-1)
\end{pmatrix}.
\end{aligned}
$$

Project the item onto the finite rope. Clamping the projection
parameter $u_i$ to $[0,1]$ includes both the hand and the tip.

$$
\begin{aligned}
\mathbf{A}&=\mathbf{T}-\mathbf{H},\\
u_i&=\operatorname{clamp}\left(
\frac{(\mathbf{I}_i-\mathbf{H})\cdot\mathbf{A}}
{\max(\mathbf{A}\cdot\mathbf{A},1)},0,1\right).
\end{aligned}
$$

For schemas 19–22 and the schema 23 timing fallback, keep the smallest distance in pixels over the cast for each lag.
The distance function $q$ assigns credit once per mark per lag.

$$
D_{i,d}(w)=\min_{t=d,\ldots,9}
\left\lVert\mathbf{I}_i-(\mathbf{H}+u_i\mathbf{A})\right\rVert_2
$$

$$
q(D)=
\begin{cases}
0.94 & D<15,\\
0.36 & 15\le D<25,\\
0 & D\ge25.
\end{cases}
$$

The three delays are mutually exclusive outcomes of one press.
Weight their distance scores by the appropriate response probabilities
for the proposed press time.

$$
P_i(w)=\sum_{d=1}^{3}p_d(w)\,q\bigl(D_{i,d}(w)\bigr)
$$

For example, distances of 10, 19 and 32 px with weights 0.70, 0.25 and
0.05 give

$$
P_i=0.70\times0.94+0.25\times0.36+0.05\times0=0.748.
$$

Before the coast adjustment that gold is worth 37.40 points. A magnet
with the same probability earns value only through items it can pull.

## Schema 20 reward model

The [value functions](../../src/physics/collection/value.rs) and
[coast comparison](../../src/physics/collection/marginal.rs) operate on
the same pre-press scene for both candidate times. The landing gates,
response law, rope paths, threshold, tie rule and hold deadline stay
fixed. Each component can be isolated with the serialized
`physics.collection` flags `health`, `shield`, `magnet`, `rush` and
`coast`. A pinned schema 19 profile still runs the original arithmetic.

The [offline measurements](../../recordings/phase6-value/fit.py) cover
all 93 attempts. The fitted constants use 63 attempts through live-38.
The 30 later attempts are excluded from coefficient fitting.
They were inspected during the earlier exploratory
study, so this is a chronological check with previously seen recordings.
The [aggregate observations](../../recordings/phase6-value/raw.json)
are offline inputs only. Live decisions never read a recording.

### How the components interact

The P numbers name the changes used in the comparison. The controller
evaluates the whole scene twice, once for each proposed press time.
For each evaluation it follows this order.

1. Predict which marks the body will reach without an extra press (P4).
   Find the earliest certain shield replacement and the strongest
   magnet likely to activate on that path.
2. Price one successful heal, shield and fragment using current speed,
   HP, protection and fragment count (P0, P1 and P3).
3. For each response delay, find the best reachable magnet and evaluate
   the rope and magnet against the **same** remaining items (P2).
4. Subtract overlap with the coast, average over delays and combine
   per-item probabilities into a [single reward](#coin-and-prop-valuation).
   Compare the two candidate rewards [before pressing](#press-now-or-wait).

Let $h$ denote the HP estimate from controller evidence, falling back
to the scene reading, and $n$ the observed fragment count. Below,
$U_k$ is the value **conditional on obtaining** prop type $k$. The
aggregation step applies pickup probability exactly once.

### P0 · Useful HP

For each window between six consecutive one-point HP drops, compute the
gross points and time per HP. Use the HUD changes in metres, gold and
silver. Exclude Rush, healing, damage, missing readings and implausible
counter changes.

$$
g_{\mathrm{window}}=
\frac{100\Delta M+50\Delta G+5\Delta S}{5},
\qquad t_{\mathrm{window}}=\frac{\Delta t}{5}.
$$

These are medians from 879 training windows. The controller interpolates
$g(v)$ and $t(v)$ linearly between speed knots and clamps outside the
table. The distance column explains why the value changes with speed.
It is already included in the score measurement.

| Speed (px/s) | Windows | Metres per HP | Gross points per HP $g(v)$ | Seconds per HP $t(v)$ |
| ---: | ---: | ---: | ---: | ---: |
| 596 | 227 | 27.8 | 3,779 | 1.677 |
| 702 | 350 | 28.8 | 3,887 | 1.526 |
| 810 | 103 | 30.8 | 4,157 | 1.400 |
| 864 | 148 | 31.6 | 4,304 | 1.328 |
| 977 | 51 | 33.4 | 4,493 | 1.310 |

Ade covers more distance per HP in the faster windows even though
each HP lasts fewer seconds. Extra HP only extends play if health
would otherwise run out. As a proxy, label a run as ending near
depletion when the last positive ordinary HP reading is at most two.
Sample eligible states every 60 recorded frames. The fitted $u(h)$
is the fraction of samples in that HP band whose run ends near depletion.
Repeated samples from one run are correlated.

| HP | Training samples | Fitted $u(h)$ | Later samples | Later fraction |
| --- | ---: | ---: | ---: | ---: |
| 0–24 | 852 | 0.8498 | 686 | 0.8294 |
| 25–49 | 1,546 | 0.5162 | 917 | 0.6434 |
| 50–74 | 2,291 | 0.3736 | 1,368 | 0.5943 |
| 75–100 | 3,242 | 0.3112 | 1,714 | 0.5403 |

For a chocolate, cap the immediate heal at the missing HP. Later
heals can consume some of the remaining capacity. In the highest
band, interpolate $u_{\mathrm{heal}}$ between the measured useful
fractions 0.3112, 0.2759 and 0.2425 at 1, 5 and 10 HP respectively.
In other bands use $u(h)$.

$$
\begin{aligned}
H &= \min(10,\max(0,100-h)),\\
V_{\mathrm{HP}} &= g(v)u(h),\\
U_{\mathrm{choc}} &= H\,g(v)u_{\mathrm{heal}}(h,H).
\end{aligned}
$$

`collect_hp_value` records $V_{\mathrm{HP}}$. At full HP chocolate
earns zero. The later runs ended near depletion more often in the
upper bands. This limits how confidently we can apply the fitted
fractions to a stronger controller.

### P1 · Shield effectiveness

The landing gate rejects visible forward hazards. Estimate residual
exposure beyond the visible 464 px using unshielded samples. A positive
label requires a recorded 5–12 HP damage event before the next observed
bubble, Rush or end of the window. Exclude events inside the initial
clear travel time. The 6.33 s horizon comes from observed bubble
durations. Ending a bubble alone does not prove a hit.

| Speed (px/s) | Training hits / samples | Smoothed $p_T$ | Later hits / samples |
| --- | ---: | ---: | ---: |
| Below 700 | 14 / 3,310 | 0.438% | 5 / 1,538 |
| 700 to under 850 | 18 / 2,001 | 0.924% | 0 / 1,072 |
| 850 and higher | 11 / 1,411 | 0.814% | 0 / 1,396 |

Let $c=464/v$ and $T=6.33$. Stop exposure at the earlier of the
predicted replacement shield on the coast, the passive HP horizon or
expiry. A replacement counts when its body pickup probability is one.
Use the earliest such crossing time minus the proposed wait, floored
at zero. With no such mark, $t_{\mathrm{replacement}}=\infty$.
Assume a constant hazard over the remaining unseen interval.

$$
\begin{aligned}
p_T&=\frac{N_{\mathrm{hit}}+0.5}{N_{\mathrm{samples}}+1},\\
E&=\max(0,\min(T,t_{\mathrm{replacement}},h\,t(v))-c),\\
p_{\mathrm{effect}}&=1-(1-p_T)^{E/(T-c)},\\
U_{\mathrm{shield}}&=p_{\mathrm{effect}}\cdot10V_{\mathrm{HP}}.
\end{aligned}
$$

Set `collect_shield_effect` to zero when already protected or when
there is no exposure, including $c\ge T$. The value is zero in either
case. Otherwise $p_{\mathrm{effect}}$ estimates the chance of preventing
a hit **given pickup**. The small number of later hits makes this
estimate uncertain. The damage windows cannot confirm which new
shields would have been consumed.

### P2 · Magnet attraction

The [local track analysis](../../recordings/phase6-value/magnet.py)
compares item motion with an anchor just after a nearby magnet
disappears. An attraction proxy requires 8–25 px of extra leftward
motion and no more than 2 px of additional vertical separation.
Training yielded 603 positives among 849 matched tracks across 98
events. The farthest positive was 466 px. Later attempts yielded
310 of 450. This measures initial attraction. Arrival, the exact game
radius and prop-specific rates remain uncertain.

For response lag $d$, let $q_{j,d}$ be magnet $j$'s rope credit
and $B_j$ its body pickup probability from P4. The controller keeps
one hook pulse per lag and one coast pulse for the whole scene.

$$
m_d=\max_j\{q_{j,d}(1-B_j)\},\qquad m_{\mathrm{coast}}=\max_j B_j.
$$

Use zero if the candidate set is empty. The hook pulse occurs at
$u=w+t/60$, where $t$ is the first tick in the winning magnet's best
clearance bin. The coast pulse uses the selected magnet's body crossing time.
For either pulse, project target $i$ and the torso to that time.

$$
\begin{aligned}
X_i(u)&=x_i-x_0-vu,\\
Y(u)&=f(e+u)-\tfrac12\bigl(f(e)-F_{\mathrm{obs}}\bigr),\\
D_i(u)&=\sqrt{X_i(u)^2+(y_i-Y(u))^2},\\
a_i(m,u)&=m\,\frac{603}{849}\,
\mathbf{1}[X_i(u)\ge0]\,\mathbf{1}[D_i(u)\le466].
\end{aligned}
$$

Write $a_{i,d}$ for the hook pulse's contribution and $A_i$ for the
coast pulse's contribution. Both use the **projected** position.
A pulse can reach coins, chocolate, shields and fragments. There
is no chain of magnet pickups, persistent field or credit for unseen
objects. A magnet with no extra reachable items is worth zero.

### P3 · Marginal Rush completion

An additional fragment can complete a new set or merely advance the
same set sooner. Let $K$ be future ordinary fragment pickups estimated
offline from remaining Rush entries and the last fragment counter.
For current count $n$, an additional completed set requires
$(n+K)\bmod 4=3$. Pool the empirical distribution of $K$ by HP band.

$$
p_{\mathrm{extra}}(h,n)=
\Pr\left(\left\lfloor\frac{n+K+1}{4}\right\rfloor >
\left\lfloor\frac{n+K}{4}\right\rfloor\ \middle|\ h\right).
$$

At $n=3$ a pickup starts Rush immediately. It adds a whole Rush to
the run only if the original path would finish one fragment short.
This assumes a fixed future pickup sequence and gives no separate
value to earlier activation of the same Rush.

| HP | $n=0$ | $n=1$ | $n=2$ | $n=3$ |
| --- | ---: | ---: | ---: | ---: |
| 0–24 | 0.0364 | 0.1491 | 0.1538 | 0.6608 |
| 25–49 | 0.1300 | 0.1973 | 0.3655 | 0.3072 |
| 50–74 | 0.2152 | 0.2065 | 0.2724 | 0.3060 |
| 75–100 | 0.2039 | 0.2579 | 0.2323 | 0.3060 |

`collect_extra_rush` is this conditional probability, zero for an
invalid or complete inventory. For 72 training Rush intervals compare
distance and coin gains with the immediately preceding ordinary interval
of equal duration. Reject unstable distance readings and invalid counter
changes. For each interval, let $\delta M,\delta G,\delta S$ be the
Rush gains minus the ordinary gains. Interpolate the median score
difference and duration by speed.

$$
B(v)=\operatorname{median}_{v}\bigl(100\delta M+50\delta G+5\delta S\bigr).
$$

| Entry speed (px/s) | Pairs | Net score $B(v)$ | Duration $T_R(v)$ in seconds |
| ---: | ---: | ---: | ---: |
| 664.5 | 27 | 14,545 | 6.868 |
| 746 | 33 | 12,705 | 6.910 |
| 864.75 | 12 | 8,665 | 6.934 |

$$
U_{\mathrm{frag}}=
p_{\mathrm{extra}}(h,n)
\left(B(v)+\frac{T_R(v)}{t(v)}V_{\mathrm{HP}}\right).
$$

The second term values paused passive drain. It assumes HP is preserved
during Rush. In the exploratory history 132 of 136 readable events had
unchanged HP. The paired intervals can differ in layout and difficulty.

### P4 · Incremental pickup probability

The ordinary body band gives $B_i=1$ when it contains the item at
the center crossing. Otherwise sweep the whole horizontal pickup
diameter. For timing shift $s$, evaluate the vertical offset at both
ends of the contact interval.

$$
y_i^\pm(s)=f\left(e+\max\left(0,t_i^{\mathrm{cross}}\pm\frac{\rho}{v}+s\right)\right)-y_i.
$$

Let $b_i(s)=1$ if the interval between those offsets intersects
$[-49,74]$ px, and zero otherwise. With swing error $\epsilon$ from
the profile, estimate the chance of body pickup as

$$
B_i=\frac{b_i(-\epsilon)+2b_i(0)+b_i(\epsilon)}{4}.
$$

The weights are a sensitivity estimate. For an eligible item, discount
both ways the original coast could collect it. First remove body overlap,
then the chance of attraction by a magnet on that path. Within each
response lag, let the hook magnet earn credit only on a rope miss.

$$
\begin{aligned}
L_i&=(1-B_i)(1-A_i),\\
P_i^{\mathrm{rope}}&=L_i\sum_{d=1}^3 p_d\,q_{i,d},\\
P_i^{\mathrm{pull}}&=L_i\sum_{d=1}^3 p_d(1-q_{i,d})a_{i,d},\\
P_i^{+}&=P_i^{\mathrm{rope}}+P_i^{\mathrm{pull}}.
\end{aligned}
$$

The model averages **after** combining the two pickup routes within
each lag. It assumes a cast preserves existing body pickups. It cannot
price a loss caused by a changed future trajectory.

## Coin and prop valuation

At a given proposed press time $w$, let $\mathcal I_k$ be the
eligible marks of type $k$. Every coin can earn credit. Expected
counts can be fractional.

$$
\widehat G=\sum_{i\in\mathcal I_{\mathrm{gold}}}P_i^+,\qquad
\widehat S=\sum_{i\in\mathcal I_{\mathrm{silver}}}P_i^+,\qquad
C=50\widehat G+5\widehat S.
$$

For each of chocolate, shield and fragment, the controller prices at
most one mark of that type. It calculates the largest direct chance
and the largest combined chance **separately**, with zero for an empty
set. Different marks may win those two comparisons.

$$
D_k=\max_{i\in\mathcal I_k}P_i^{\mathrm{rope}},\qquad
Q_k=\max_{i\in\mathcal I_k}P_i^+.
$$

Using the conditional values $U_k$ above, the combined model assigns
direct credit to each prop and only the increase in credit to the magnet.

$$
\begin{aligned}
V_k &= D_k U_k,\\
V_{\mathrm{magnet}} &= \sum_k (Q_k-D_k)U_k,\\
V &= \sum_k V_k + V_{\mathrm{magnet}}=\sum_k Q_k U_k,\\
R(w)&=C+V.
\end{aligned}
$$

**Do not add magnet coins twice.** The magnet's coin contribution is
already in $C$. The `collect_magnet_value` field holds only the extra
prop value. To inspect the magnet's total contribution to the decision,
add `collect_magnet_coins` and `collect_magnet_value`. Neither field
should be added to `collect_reward`.

## Press now or wait

This section describes the schema 20 comparison. Schema 21 retains
the same threshold and tie rule with [weighted WAIT](#probability-weighted-wait).

The [collection decision](../../src/control/flight/collection.rs)
uses a one-tick comparison on the **same visible objects**.

Compute $R_{\mathrm{now}}=R(0)$ with `timing.now`. If the total is
zero, return to ordinary flight logic without recording a priced
opportunity. For a one-tick delay $\delta=1/60$ s, recompute positions,
face band, distance and reward using `timing.future[0]` only if the
earliest landing leaves enough time for the full hold.

$$
R_{\mathrm{next}}=
\begin{cases}
R(\delta) & L_{\min}\ge\tau+\delta,\\
0 & L_{\min}<\tau+\delta.
\end{cases}
$$

The controller logs this value as `collect_next`. Once the safety
checks pass, the decision is

$$
\mathrm{Collect}\iff
R_{\mathrm{now}}\ge 50
\quad\text{and}\quad
R_{\mathrm{now}}\ge R_{\mathrm{next}}.
$$

Ties favor the current press. Every subsequent callback must establish
eligibility again.

One gold reached by the rope alone earns at most 47 points, below the
threshold. Two such coins can earn 94 and trigger a press. A positive prop value
can also take a cast over 50. The policy compares total values and
never adds the forecasts from adjacent frames.

### Worked decisions

These are actual schema 20 **online replay decisions** from the
[paired trace](../../recordings/phase6-value/final/all-pair.csv). The
forecasts use the original observations. The recorded game never
received the added presses. Each row was rounded independently.

| Live run | Frame | Coin points | Prop value | Now | Next | Action |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| 23-01 | 1741 | 83.000 | 0.000 | 83.000 | 141.000 | Wait |
| 23-01 | 1742 | 141.000 | 0.000 | 141.000 | 272.205 | Wait |
| 23-01 | 1743 | 281.934 | 0.000 | 281.934 | 0.000 | Collect |
| 31-02 | 5516 | 0.000 | 1,331.072 | 1,331.072 | 0.000 | Collect |
| 42-06 | 5478 | 363.256 | 6,887.419 | 7,250.675 | 7,210.200 | Collect |
| 42-10 | 6625 | 1,015.392 | 3,073.045 | 4,088.437 | 0.000 | Collect |
| 48-01 | 6202 | 284.308 | 11,867.706 | 12,152.013 | 12,144.091 | Collect |
| 49-03 | 5589 | 306.418 | 106.954 | 413.372 | 389.070 | Collect |

**Waiting.** On live-23 run 01, frames 1741 and 1742 both clear the
50-point threshold. Each has a better one-tick forecast. Only the
281.934 points from frame 1743 enter the run total.

**A prop alone.** Live-31 run 02 frame 5516 is the only selected
online cast with zero coin credit. At 66 HP, the expected benefit
of chocolate alone clears the threshold.

**Magnet and fragment.** On live-42 run 10 at frame 6625, the magnet
accounts for 120.133 of the 1,015.392 coin points. Direct fragment
credit is 2,859.261 and the magnet adds 213.784 in prop credit.
The reward reconciles as

$$
R=1{,}015.392+(2{,}859.261+213.784)=4{,}088.437.
$$

**Chocolate.** On live-48 run 01 at frame 6202, the estimated advantage
of pressing now is only $12{,}152.013-12{,}144.091=7.922$. The original
[event log](../../recordings/live-48/run-01/clips.csv) shows HP rising
from 55 to 65 at frame 6235. A later heal on the original path may
reduce the actual benefit. The trace cannot identify whether both
observations refer to the same chocolate.

**Shield.** On live-49 run 03 at frame 5589, the pickup chance is about
94%, while the conditional chance of preventing damage is about 0.924%.
With `collect_hp_value` of 1,231.963, the shield earns 106.954 points
of planning credit. The [schema 19 trace](../../recordings/phase6-value/final/legacy-pair.csv)
gave this shield 29,667.525. The coin term alone still clears the
minimum threshold.

## Manual calibration and validation

The five [manual recordings](../../recordings/manual-for-calibration-20261220-221949/)
contain 84 non-Rush casts without a forward lamp. Of those, 82 followed
a swing and two followed a ground jump. The analysis retained 79
post-swing examples with suitable pose, speed and return-to-floor
observations. There were 553 usable gold tracks across 75 presses.
The two ground-jump examples give little evidence for extending the
policy to that flight type.

The [local extraction](../../recordings/phase6-hook/manual.py) follows
elevated gold seen before and at the press. It checks whether the
track or a matching coin at the projected position survives before
the body arrives. Disappearance accompanied by a rising gold counter
is a positive proxy. A surviving coin is a negative proxy. Occlusion,
magnet activity and simultaneous body pickups can confound either
interpretation.

### Fitting and held-out check

Manual runs 1–4 supply 398 tracks from 55 presses. The fit uses the
observed outward response lag when available, falling back to two
ticks, and cuts the observation window short near body arrival.
The [validation calculation](../../recordings/phase6-hook/validation.py)
uses the following bins.

| Closest separation | Positive proxies / tracks | Observed fraction | Credit used |
| --- | ---: | ---: | ---: |
| $D<15$ px | $312/331$ | 94.26% | 0.94 |
| $15\le D<25$ px | $9/25$ | 36.00% | 0.36 |
| $D\ge25$ px | $8/42$ | 19.05% | 0 |

The outer bin receives zero credit as a policy choice. Eight tracks
still met the proxy, so this cutoff cannot establish that a more
distant pickup is physically impossible.

Manual run 5 was held out for the clearance check. Using the predicted
delay mixture over nine ticks gives the following results on 155 tracks
from 20 presses. The 0.50 threshold is for evaluating individual tracks.
The controller uses the expected reward instead of thresholding each
track.

| Forecast | Positive proxy | Negative proxy | Total |
| --- | ---: | ---: | ---: |
| $P_i\ge0.50$ | 127 | 5 | 132 |
| $P_i<0.50$ | 7 | 16 | 23 |
| Total | 134 | 21 | 155 |

For the $N=155$ tracks, let $\ell_i$ be the binary proxy label.
The expected pickup count and mean squared probability error are

$$
\begin{aligned}
\sum_{i=1}^{N}P_i&\approx126.73,\\
\mathrm{Brier}&=\frac{1}{N}\sum_{i=1}^{N}(P_i-\ell_i)^2\approx0.0639.
\end{aligned}
$$

This check covers gold tracks. Silver and props currently reuse the
gold geometry and distance weights.

### Manual run 1, frame 1496

The [unit fixture](../../tests/unit/physics/collection.rs) uses face
height $F=281$ px, speed $v=606$ px/s, 248 ms to landing and response
weights $(0.2,0.7,0.1)$. For the gold at $(495,226)$, lag $d=2$ and
tick $t=6$ give $s=4$ and the following positions in pixels.

$$
\mathbf{I}_i=(434.4,226),\quad
\mathbf{H}=(325,341.48),\quad
\mathbf{T}=(515,127)
$$

The nearest point is at $u_i\approx0.55485$, 5.31 px away. This coin
is near the middle of the rope even though the tip has passed it.

| Gold center Y | $x=495$ | $x=533$ | $x=572$ |
| ---: | ---: | ---: | ---: |
| 226 | 0.94 | 0.94 | 0.94 |
| 265 | 0.94 | 0.94 | 0 |
| 303 | 0.94 | 0 | 0 |

For this block, all three lag hypotheses agree on the six close
positions. The rope-only fixture estimates $6\times0.94=5.64$ gold,
or **282 points** before the additional schema 20 coast adjustment.
Compare [the press](../../recordings/phase6-hook/m1-1496.png),
[extension](../../recordings/phase6-hook/m1-1499.png),
[rope crossing](../../recordings/phase6-hook/m1-1502.png) and
[the remaining coins](../../recordings/phase6-hook/m1-1506.png).
Six positions disappear. The HUD rises from 115 to 125 gold during
that interval, which also includes coins outside the block.

### Observed Rush distance and coins

Across the full history the Rush gauge stayed positive for a median
6.901 seconds over 137 sustained events. Measure from the first positive
reading to the first nonpositive reading. Restrict each column to valid
counters, which leaves 125 distance readings and 135 gold readings.
These are gross gains, including distance that ordinary play would
also have earned.

| Entry speed (px/s) | Events | Median seconds | Median metres | Median gold | Mean gold |
| --- | ---: | ---: | ---: | ---: | ---: |
| Below 700 | 52 | 6.866 | 164.5 | 296 | 279.61 |
| 700 to under 850 | 55 | 6.910 | 168 | 298.5 | 280.54 |
| 850 and higher | 30 | 6.937 | 176 | 300 | 288.27 |

The median gold gain was 298, with a mean of 281.9 and a median
silver gain of zero. Rush distance increases with entry speed. The
extra distance over ordinary play can shrink at the same time. In
the fastest band the median extra distance was 14.5 m in 12 training
pairs and −1 m in 12 later pairs. The [Rush values](#schema-20-reward-model)
use the paired score difference, including coin changes.

## Schema 20 replay results

### P5 · Individual and combined comparisons

Every row uses all 93 runs and 895,409 frames. Each individual row
enables just the named flag. In particular, P1 alone still uses the
old HP price, while the combined model uses P0 when valuing shield
saves and paused drain. All flags off reproduced the 1,525 original
online casts and their rounded reward components. The following columns
show estimated additions per run in online mode, averaged over all
attempts. Every row's best planning total comes from live-42 run 06.

| Variant | Collection presses | Mean extra coin points | Mean prop value | Best planning total |
| --- | ---: | ---: | ---: | ---: |
| Schema 19 | 1,525 | 5,162.45 | 11,032.62 | 790,660 |
| P0 health | 1,523 | 5,158.02 | 5,452.24 | 770,159 |
| P1 shield | 1,523 | 5,157.01 | 6,466.74 | 790,660 |
| P2 magnet | 1,525 | 5,190.29 | 10,958.91 | 790,660 |
| P3 Rush | 1,525 | 5,162.45 | 12,430.52 | 790,660 |
| P4 coast | 1,415 | 4,247.29 | 8,853.32 | 781,709 |
| Schema 20 combined | 1,410 | 4,230.89 | 3,587.73 | 766,333 |

The combined online model removed 242 original collection press frames
and added 127 across 82 attempts. The later 30 attempts account for 488
of the new model's 1,410 presses. The 24 interrupted casts retain their
press-time estimate. The original fixed shield credit of 426,925 points
across the corpus fell to 762 after repricing and reselection. This
change measures how the model prices risk. It cannot establish an
increase or decrease in actual game score.

The [paired history check](../../tests/unit/control/collection_replay.rs)
compares each configuration against the same schema 18 controller.
All 5,773 jumps, 7,982 grapple or transfer presses and 7,913 confirmed
catches were preserved online. Frozen preserved 5,773 jumps, 7,979
attachment presses and 7,911 catches. Batch matched the online counts.
All seven batch journals reproduced exactly. The [independent check
against the recordings](../../recordings/phase6-value/final/recorded-press-check.csv)
found only WAIT frames with the key up at every changed action and
no new release within 60 ms before a recorded jump or shot. Recorded
actions were used for this after-the-fact comparison only.

Strict evaluation still fails the same ten protected checks as the
incumbent, five each in online and batch mode. They cover live-33 run 03,
live-34 run 03 and live-42 run 06. Compare the
[original checks](../../recordings/phase6-hook/baseline/protected-cases.json)
with the [combined checks](../../recordings/phase6-value/final/all/protected-cases.json).
The broader regression suites retain the three previous historical
transfer failures and seven integration failures, including the CLI
expectation of 503 ms where both builds predict 501 ms.

## Full history replay

The corpus covers live-23 through live-42 and live-45 through live-49.
Compare changes in optional shots against schema 19. Separately check
the input sequence, successful attachments and stops against schema 18,
which has no optional presses. Every controller receives the original
scenes, focus and both timestamps.

| Schema 20 mode | Presses | Interrupted | Mean coin points | Mean prop value | Best with coins | Best with props |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Online | 1,410 | 24 | 4,230.89 | 3,587.73 | 759,446.04 | 766,333.45 |
| Frozen | 1,415 | 24 | 4,257.91 | 3,619.06 | 759,434.37 | 766,376.72 |
| Batch | 1,410 | 24 | 4,230.90 | 3,587.45 | 759,446.04 | 766,333.45 |

The online trace has 4,973 opportunities with positive reward.
Of those, 1,410 became presses and 3,563 stayed at WAIT. Of the
selected presses, 68 earned prop credit. In the table below the two
magnet rows belong to different subtotals.

| Schema 20 online component | Positive presses | Aggregate credit | Included in |
| --- | ---: | ---: | --- |
| All additional coins | 1,409 | 393,472.50 | Coin points |
| Of which attracted by a magnet | 26 | 1,111.37 | Already in the row above |
| Chocolate | 16 | 157,097.83 | Prop value |
| Shield | 13 | 761.72 | Prop value |
| Fragment | 41 | 175,217.76 | Prop value |
| Extra props attracted by a magnet | 2 | 581.34 | Prop value |
| All prop types | 68 distinct | 333,658.65 | Prop value |

Counts can overlap when a press reaches more than one type. Components
use rounded frame logs. Totals use full precision before display.

## Best run and historical ranking

Use each run's recorded score as a fixed baseline. Add the expected
extra coins from each selected press once. The optional third term
expresses how the controller values the props on that same path.

Let $\mathcal{A}$ be the selected collection presses, and let $C_j$
and $V_j$ denote the coin and prop credits at press $j$. For recorded
distance $M$ and coin counts $G,S$, the three totals are

$$
\begin{aligned}
S_{\mathrm{verified}}&=100M+50G+5S,\\
S_{\mathrm{coins}}&=S_{\mathrm{verified}}+\sum_{j\in\mathcal{A}}C_j,\\
S_{\mathrm{plan}}&=S_{\mathrm{coins}}+\sum_{j\in\mathcal{A}}V_j.
\end{aligned}
$$

For [live-42 run 06](../play/results.md#training-record), the result
card shows 5,426 metres, 4,054 gold and 1,588 silver. The twenty online
casts contribute 6,206.035 coin points. The sole prop credit comes
from chocolate at [frame 5478](../../recordings/phase6-hook/live-42-06-5478.png).
With 83 HP, the gross value of one HP at 758.65 px/s is approximately
4,029 points. The estimated retained fraction for ten HP is 0.2425.
The rope forecast of 0.94 is reduced by the coast overlap to
$0.94(1-0.25)=0.705$. The 363.256 coin points at this frame are
already in the twenty-cast subtotal.

$$
\begin{aligned}
V_{\mathrm{choc}}&\approx0.705\times10\times4{,}028.614\times0.2425
\approx 6{,}887,\\
S_{\mathrm{coins}}&\approx753{,}240+6{,}206.035=759{,}446.035,\\
S_{\mathrm{plan}}&\approx759{,}446.035+6{,}887.419=766{,}333.454.
\end{aligned}
$$

Batch rounds to the same total. Frozen has the highest planning estimate
of the three modes at 766,376.72, with 759,434.37 from the verified
baseline plus forecast coins. Three attempts reach 700,000 in each
mode with the combined model. The verified record remains 753,240.

### Schema 20 online ranking

These are the seven highest planning totals, rounded to whole points
after addition. All three modes have the same best run. The new model
puts only the three already verified runs over the 700,000 target.

| Live run | Verified | Presses | Extra coins | With coins | Prop value | Planning total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 42-06 | 753,240 | 20 | 6,206.04 | 759,446 | 6,887.42 | 766,333 |
| 42-05 | 716,960 | 24 | 7,441.59 | 724,402 | 7,194.80 | 731,596 |
| 47-01 | 703,120 | 16 | 4,299.95 | 707,420 | 0.00 | 707,420 |
| 49-02 | 694,705 | 15 | 5,064.87 | 699,770 | 0.00 | 699,770 |
| 45-02 | 681,570 | 20 | 6,867.45 | 688,437 | 10,338.32 | 698,776 |
| 49-03 | 684,435 | 17 | 4,419.63 | 688,855 | 106.95 | 688,962 |
| 30-03 | 671,975 | 16 | 4,643.48 | 676,618 | 8,780.26 | 685,399 |

## Reproduction and diagnostics

Run [one recording](../phase-6.md#replay) or the
[complete history](../phase-6.md#complete-history-comparison) offline
from the repository root. Keep the original archives, focus and both
timestamps. Local reports under `recordings/phase6-value/final/` and
the older `recordings/phase6-hook/` are absent on a clean checkout.

### Reading the reward trace

The [learning CSV](../../src/session/csv.rs) uses the field names
below. The [paired replay](../../tests/unit/control/collection_replay.rs)
uses shorter names. Its `decision` column records the action actually
selected. The two logs differ in coverage. The paired CSV includes
only eligible opportunities with positive reward.

| Learning CSV | Paired CSV | Interpretation in the combined model |
| --- | --- | --- |
| `collect_gold`, `collect_silver` | `gold`, `silver` | Expected additional coin counts after removing overlap |
| `collect_coin_points` | `coin_points` | Coin points including magnet pulls |
| `collect_magnet_coins` | `magnet_coins` | Portion of coin points due to magnetic attraction |
| `collect_hp_value` | `hp_value` | Expected value per useful HP before chocolate-specific capacity loss |
| `collect_shield_effect` | `shield_effect` | Chance a new shield would prevent damage, conditional on obtaining it |
| `collect_extra_rush` | `extra_rush` | Chance a new fragment would add one completed Rush |
| `collect_heal_value`, `collect_shield_value`, `collect_fragment_value` | `heal_value`, `shield_value`, `fragment_value` | Probability-weighted direct prop credit |
| `collect_magnet_value` | `magnet_value` | Extra prop credit due to magnetic attraction |
| `collect_prop_value` | `prop_value` | Sum of the four prop credits |
| `collect_reward`, `collect_next` | `reward`, `wait` | Current and one-tick rewards |
| `collect_fire` | `decision` | Whether the controller selects `Collect` |

The three state-dependent diagnostics can be positive even if the
scene contains no corresponding prop. For example, `extra_rush` at
frame 5478 of live-42 run 06 is 0.2039, but `fragment_value` is zero.
The fragment count and HP determine the conditional probability. A
fragment must also be reachable to contribute to the reward.

Blank collection columns mean no positive eligible reward was recorded.
A zero next value can mean that waiting would leave too little airtime.
Sum only `Collect` rows. The comparison uses full precision. At
live-42 run 06 frame 5345 the displayed current and next values both
round to 152.750, yet the controller chooses WAIT.

### Replay inputs and checks

The [comparison](../../recordings/phase6-value/final/comparison.csv)
and [ranking](../../recordings/phase6-value/final/runs.csv) use the
evaluator's full precision. The [component breakdown](../../recordings/phase6-value/final/components.csv)
uses rounded per-press logs. Review the [first differences](../../recordings/phase6-value/final/first-changes.csv),
[all collection frame changes](../../recordings/phase6-value/final/cast-changes.csv)
and [combined opportunity log](../../recordings/phase6-value/final/all-pair.csv)
for the exact frame decisions.

The [combined evaluation](../../recordings/phase6-value/final/all/metrics.json)
and [batch reproduction log](../../recordings/phase6-value/final/all-journal.log)
provide the unrounded run metrics and chronological check. The
[controller tests](../../tests/unit/control/collection.rs) exercise
eligibility and release. The [physics tests](../../tests/unit/physics/collection.rs)
cover each reward component and preservation of ties when all changes
are disabled. The [manual gold tracks](../../recordings/phase6-hook/pickup-proxies.csv)
supply the independent rope calibration check.

To reproduce a single configuration, use the
[offline comparison commands](../phase-6.md#complete-history-comparison).
For an individual ablation, pass the corresponding schema 20 JSON file
via `--model` to `evaluate-model` and set `RUSH_COLLECTION_PROFILE`
to the same file for the paired test. For example, the
[P2 pin](../../recordings/phase6-value/final/P2.json) enables only
`magnet`. Omit both overrides to use the combined profile.
Keep each output directory separate and verify the batch journal
even when strict evaluation reports the historical failures.

To reproduce the ranking, select one mode from the
[evaluator](../../src/calibration/evaluate.rs) output. Join its
`(session, run)` to `recordings/live-<session>/runs.csv` by attempt.
Use `verified_score` and the two recovered result-card scores for
live-28 run 03 (589,045) and live-38 run 06 (110,550) from the
[results log](../play/results.md) where the CSV field is empty. Check that all 93 keys appear once. Use
`collection_shots`, `expected_coin_points` and `expected_prop_value`
from the metrics to avoid accumulating per-frame rounding error.
Keep the modes separate.

### Limits of the estimate

The recorded path includes the original body pickups, HP changes
and terrain. The body exclusion band cannot account for every later
pickup. A real cast may also change the next pose, interact with a
new lamp or lose part of its sweep on early release. The replay checks
decision compatibility, while actual pickup yield and survival after
a new press remain unmeasured.

Schema 20 estimates these differences using the visible scene and
historical frequencies. Neither replay can establish the score earned
after dispatching a new shot in the game.

## Schema 19 reference

This appendix documents the original optional collection policy for
replaying a pinned schema 19 snapshot. Its fixed prop prices and
historical rankings are retained for comparison. Use the
[schema 20 ranking](#best-run-and-historical-ranking) for current
estimates.

<details>
<summary>Original valuation, examples and 93-run comparison</summary>

The result card awards $100M+50G+5S$ points for $M$ metres, $G$ gold
and $S$ silver. Distance is held fixed in the collection comparison.
At a given press time, let $\mathcal{I}_k$ contain the eligible marks
of type $k$. Expected coin counts are fractional because each mark
contributes its pickup probability.

$$
\begin{aligned}
\widehat G(w)&=\sum_{i\in\mathcal{I}_{\mathrm{gold}}}P_i(w),\\
\widehat S(w)&=\sum_{i\in\mathcal{I}_{\mathrm{silver}}}P_i(w),\\
C(w)&=50\widehat G(w)+5\widehat S(w).
\end{aligned}
$$

The learning CSV stores these as `collect_gold`, `collect_silver`
and `collect_coin_points`. For each prop type, use the **largest**
eligible pickup probability, with zero credit for an empty set.

$$
P_k(w)=\max\bigl(\{0\}\cup\{P_i(w)\mid i\in\mathcal{I}_k\}\bigr)
$$

Two overlapping shields with chances 0.94 and 0.36 therefore contribute
a single 0.94. Different types can earn credit together. The maximum
is a conservative way to avoid pricing duplicates. It does not calculate
the probability of catching at least one of several distinct props.

### How the profile prices props

The [calibration fit](../../src/calibration/fit.rs) converts payouts
to silver-coin equivalents. One gold is worth ten silver. The current
profile's training cutoff for this calibration is live-29. The 93-run
comparison below evaluates those values without refitting them. The
median selects the sorted value at zero-based index
$\operatorname{round}((n-1)/2)$.

| Profile field | Sample used by the fit | Silver equivalents | Point equivalents |
| --- | --- | ---: | ---: |
| `hp_silver` | Median of $\mathrm{score}/(5\times100)$ per HP | 631.57 per HP | 3,157.85 per HP |
| `magnet_silver` | Median of $10\Delta G+\Delta S$ during the sampled magnet interval | 64 | 320 |
| `rush_silver` | Median of $10\Delta G+\Delta S$ across a Rush | 2,990 | 14,950 |

For a detected magnet spanning $x_0=287$ outside Rush, the fit waits one
screen of travel, $(751-287)/v$, before reading the initial counters.
It samples the change over the following screen of travel. For Rush it
uses the counters at entry and exit. The fit requires valid counters
that do not decrease. Both samples include ordinary coin collection.
The HP conversion amounts to valuing a full health bar at 315,785
points. It assumes each additional HP is equally valuable throughout
the run.

### Per-cast formulas

For a fixed press time, omit $w$ from the notation. Let $h$ be the
controller's HP estimate, using scene HP as fallback. Let $n$ be the
observed fragment count. The credited heal $H$ and shield absorption
$A$ are measured in HP. Fragment progress $B$ is in silver equivalents.

$$
\begin{aligned}
H &= \min\bigl(10,\max(100-h,0)\bigr),\\
A &=
\begin{cases}
0 & \text{if a shield is active},\\
10 & \text{otherwise},
\end{cases}\\[4pt]
B &=
\begin{cases}
2990/4 & n\in\{0,1,2,3\},\\
0 & \text{otherwise}.
\end{cases}
\end{aligned}
$$

Multiply each probability by the corresponding benefit and convert
from silver equivalents at five points per silver. The resulting prop
values are in the same order as `collect_heal_value`,
`collect_shield_value`, `collect_magnet_value` and `collect_fragment_value`.

$$
\begin{aligned}
V_{\mathrm{heal}}&=5P_{\mathrm{choc}}\,H\cdot631.57,\\
V_{\mathrm{shield}}&=5P_{\mathrm{shield}}\,A\cdot631.57,\\
V_{\mathrm{magnet}}&=5P_{\mathrm{magnet}}\cdot64,\\
V_{\mathrm{fragment}}&=5P_{\mathrm{frag}}\,B.
\end{aligned}
$$

The CSV stores the combined prop value $V$ in `collect_prop_value`
and the total reward $R$ in `collect_reward`.

$$
\begin{aligned}
V&=V_{\mathrm{heal}}+V_{\mathrm{shield}}+V_{\mathrm{magnet}}+V_{\mathrm{fragment}},\\
R&=C+V.
\end{aligned}
$$

The table shows the value before probability weighting and at the
highest probability the current clearance model can assign.

| Item and state | At 100% for reference | At 94% |
| --- | ---: | ---: |
| Gold | 50.00 | 47.00 |
| Silver | 5.00 | 4.70 |
| Chocolate at $h\le90$ | 31,578.50 | 29,683.79 |
| Chocolate at HP 95 | 15,789.25 | 14,841.90 |
| Chocolate at HP 99 | 3,157.85 | 2,968.38 |
| Chocolate at HP 100 | 0.00 | 0.00 |
| Shield with no active shield | 31,578.50 | 29,683.79 |
| Shield with an active shield | 0.00 | 0.00 |
| Magnet | 320.00 | 300.80 |
| Fragment with a valid incomplete counter | 3,737.50 | 3,513.25 |

The shield calculation assumes one full hit will be absorbed. A first
fragment and a fourth fragment get the same credit, even if there is
little time left to complete Rush. Only the direct coin term maps
immediately to points on the result card.

### Schema 19 worked decisions

The following rows come from the [local online opportunity log](../../recordings/phase6-hook/study2.csv).
Frame numbers refer to the original recordings. All amounts are
expected points or point equivalents at decision time.

| Live run | Frame | Props credited | Coins | Props | Now | Next | Now − next | Action |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |
| 23-01 | 1034 | None | 94.000 | 0 | 94.000 | 94.000 | 0 | Collect |
| 23-01 | 1742 | None | 141.000 | 0 | 141.000 | 272.205 | −131.205 | Wait |
| 23-01 | 1743 | None | 281.934 | 0 | 281.934 | 0 | 281.934 | Collect |
| 42-06 | 5478 | Chocolate | 375.006 | 29,683.790 | 30,058.796 | 29,997.544 | 61.252 | Collect |
| 48-01 | 6202 | Chocolate and magnet | 328.957 | 29,984.590 | 30,313.547 | 30,297.672 | 15.875 | Collect |

In live-23 run 01, the forecast at frame 1742 favors waiting. The
next observation at frame 1743 supports 281.934 coin points, slightly
above the prior one-step forecast of 272.205. Only 281.934 enters
the run total.

In live-48 run 01, HP was 56. Both props had a 0.94 pickup forecast.
The two prop values and the current reward are

$$
\begin{aligned}
V_{\mathrm{heal}}&=0.94\times10\times3{,}157.85=29{,}683.79,\\
V_{\mathrm{magnet}}&=0.94\times320=300.80,\\
R_{\mathrm{now}}&=328.957+29{,}683.79+300.80=30{,}313.547.
\end{aligned}
$$

The advantage of pressing immediately is only
$R_{\mathrm{now}}-R_{\mathrm{next}}=15.875$.
The original [event log](../../recordings/live-48/run-01/clips.csv)
records a heal from 55 to 65 at frame 6235 without this added press.
That later heal illustrates why the full chocolate value cannot be
assumed to be incremental. The trace alone cannot identify whether
the same chocolate caused it.

### Schema 19 full history replay

The paired comparison covers **93 complete attempts and 895,409
frames** from live-23 through live-42 and live-45 through live-49.
It feeds both controllers the same recorded scenes, focus and timing.
It compares schema 18 against schema 19 with collection enabled. It cannot
simulate the changes in later scenes, HP or score after a new press.

| Mode | Collection presses | Interrupted | Coin points per run | Prop value per run | Displaced presses | Lost latches | Changed stops |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Online | 1,525 | 26 | 5,162.45 | 11,032.62 | 0 | 0 | 0 |
| Frozen | 1,529 | 25 | 5,202.20 | 11,656.67 | 0 | 0 | 0 |
| Batch | 1,523 | 26 | 5,159.44 | 11,032.62 | 0 | 0 | 0 |

The [paired replay test](../../tests/unit/control/collection_replay.rs)
passed. It permits the added collection press, hold and release
sequence on former WAIT frames and checks the release deadline,
attachment evidence and stops. Both [baseline](../../recordings/phase6-hook/baseline-journal.log)
and [candidate](../../recordings/phase6-hook/pickup-journal.log)
journals reproduced all 93 attempts. **Strict evaluation still failed**.
The [baseline](../../recordings/phase6-hook/baseline/protected-cases.json)
and [candidate](../../recordings/phase6-hook/pickup/protected-cases.json)
have identical results on 280 protected checks, including 10 failures.

### What drove the schema 19 online estimate

The online trace contains 4,916 positive opportunities. Of these,
1,525 became presses and 3,391 did not. Only the presses enter the
totals. Their forecasts include the 26 later interruptions at full
press-time value. The evaluator applies no discount for interruption.

| Component | Presses with positive value | Estimated contribution across 93 runs |
| --- | ---: | ---: |
| Direct coins | 1,524 | 480,107.93 |
| Chocolate | 16 | 438,274 |
| Shield | 15 | 426,925 |
| Magnet | 27 | 8,120 |
| Fragment | 44 | 152,715 |
| All props | 98 distinct presses | 1,026,033.74 |

Prop types can overlap on a single press. In 82 of the 98 casts with
a prop, its combined value exceeded the coin term. Five casts had
less than 50 coin points and needed prop credit to clear the
threshold. Props account for **68.1%** of the total forecast. This
makes the estimate especially sensitive to the value assigned to HP
and shield absorption.

### Schema 19 historical ranking

For [live-42 run 06](../play/results.md#training-record), the verified
result card shows 5,426 metres, 4,054 gold and 1,588 silver. Online
selected 22 presses. Only [frame 5478](../../recordings/phase6-hook/live-42-06-5478.png)
has prop credit, for a chocolate at HP 83.

$$
\begin{aligned}
S_{\mathrm{verified}}
&=100\times5{,}426+50\times4{,}054+5\times1{,}588\\
&=753{,}240,\\[4pt]
S_{\mathrm{coins}}
&=753{,}240+7{,}735.83436\\
&=760{,}975.83436,\\[4pt]
S_{\mathrm{plan}}
&=760{,}975.83436+0.94\times10\times3{,}157.85\\
&=790{,}659.62436.
\end{aligned}
$$

The 375.006 coin points for frame 5478 are already in the 7,735.83436.
Adding the full frame reward again would double-count them. Batch
produces the same rounded total. Frozen selects 23 presses on this run
and gives the largest planning total of any mode, **790,959.64**.

These are the seven online runs reaching 700,000 by planning total.
Calculations use full precision before rounding the displayed columns.

| Live run | Verified | Presses | Extra coins | With coins | Prop value | Planning total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 42-06 | 753,240 | 22 | 7,735.83 | 760,976 | 29,683.79 | 790,660 |
| 42-05 | 716,960 | 25 | 8,552.19 | 725,512 | 3,513.25 | 729,025 |
| 49-03 | 684,435 | 20 | 5,446.48 | 689,881 | 30,268.99 | 720,150 |
| 47-01 | 703,120 | 16 | 5,191.37 | 708,311 | 0.00 | 708,311 |
| 45-02 | 681,570 | 22 | 8,276.64 | 689,847 | 18,394.76 | 708,241 |
| 30-03 | 671,975 | 16 | 4,908.78 | 676,884 | 29,683.79 | 706,568 |
| 49-02 | 694,705 | 18 | 6,231.91 | 700,937 | 0.00 | 700,937 |

Across each of the three modes, three runs have verified scores of at
least 700,000, four reach that threshold in the coin forecast and seven
reach it with prop credit. The verified training record stays at 753,240.

The [schema 19 run forecasts](../../recordings/phase6-hook/run-forecasts.csv)
and [illustrated report](../../recordings/phase6-hook/index.html) use the
older estimator.

</details>
