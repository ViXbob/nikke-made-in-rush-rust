use super::*;

#[test]
fn gate_transitions_are_deduplicated_and_censored_without_a_matching_time() {
    let mut k = Keys::default();
    assert_eq!(k.observe(false, None, false, 9, 11), None);
    assert_eq!(
        k.observe(true, Some(12), true, 11, 15),
        Some(Edge::Down(12))
    );
    assert_eq!(k.observe(true, Some(12), true, 15, 16), None);
    assert_eq!(k.observe(false, Some(19), true, 17, 20), Some(Edge::Up(19)));
    assert_eq!(
        k.observe(true, Some(19), true, 21, 25),
        Some(Edge::Censored)
    );
    assert_eq!(
        k.observe(false, Some(31), true, 26, 30),
        Some(Edge::Censored)
    );
    assert_eq!(
        k.observe(true, Some(33), false, 32, 34),
        Some(Edge::Censored)
    );
    assert_eq!((k.accepted, k.censored), (2, 3));
}

#[test]
fn missing_numbers_never_become_zero_measurements() {
    assert_eq!(number("").unwrap(), None);
    assert_eq!(number("0").unwrap(), Some(0));
    assert!(number("nan").is_err());
}

#[test]
fn archive_reader_count_is_bounded_before_opening_the_corpus() {
    for n in [0, 6, u8::MAX] {
        let error = import(36, true, n).unwrap_err();
        assert!(error.to_string().contains("one to five readers"));
    }
}
