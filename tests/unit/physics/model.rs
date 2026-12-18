use super::reference::CALIBRATED;

#[test]
fn forecast_uses_fractional_elapsed_time_and_known_contact_limits() {
    let m = CALIBRATED;
    let j = m.predict(None, None).unwrap();
    assert_eq!(m.feet_y(j, 0.), m.floor_y);
    assert!((m.feet_y(j, j.seconds) - m.floor_y).abs() < 1e-6);
    let apex = (m.delay + j.seconds) * 0.5;
    assert!((m.feet_y(j, apex) - 440.).abs() < 1.);
    assert!((m.feet_y(j, apex - 0.11) - m.feet_y(j, apex + 0.11)).abs() < 1e-6);
    assert!(m.predict(None, Some(430.)).is_none());
    assert!(m.predict(Some(0.), Some(430.)).is_none());
    let g = m.predict(Some(740.), Some(430.)).unwrap();
    let fast = m.predict(Some(860.), Some(430.)).unwrap();
    assert!(fast.seconds < g.seconds);
    assert_eq!(m.feet_y(g, g.seconds + 0.05), 589.);
}
