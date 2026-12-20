use super::*;

#[test]
fn each_historical_run_has_one_digest() {
    let mut keys = std::collections::BTreeSet::new();
    for line in REVIEWED.lines().skip(1) {
        let (path, hex) = line.split_once(',').unwrap();
        assert!(keys.insert(path));
        let audit = CoinAudit::new(Path::new("recordings").join(path).as_path()).unwrap();
        assert_eq!(audit.expected, Some(blake3::Hash::from_hex(hex).unwrap()));
    }
    assert_eq!(keys.len(), 56);
}

#[test]
fn changing_either_coin_stream_or_clock_fails_at_the_end() {
    let mut original = CoinAudit::new(Path::new("unknown")).unwrap();
    let rows = [
        (["71", "1538"], [71, 1530]),
        (["", ""], [-1, -1]),
        (["72", "1538"], [72, 1530]),
    ];
    for (i, (log, scene)) in rows.into_iter().enumerate() {
        original
            .observe(i, 10 + i as u64, 100 + i as u64, log, scene)
            .unwrap();
    }
    let digest = original.sequence.finalize();
    for case in [
        "original",
        "csv",
        "scene",
        "both",
        "missing",
        "clock",
        "short",
        "not reviewed",
    ] {
        let mut check = CoinAudit::new(Path::new("unknown")).unwrap();
        check.expected = (case != "not reviewed").then_some(digest);
        for (i, (mut log, mut scene)) in rows.into_iter().enumerate() {
            if i == 2 && case == "short" {
                break;
            }
            if i == 0 {
                if matches!(case, "csv" | "both") {
                    log[1] = "1531";
                }
                if matches!(case, "scene" | "both") {
                    scene[1] = 1531;
                }
            }
            if i == 1 && case == "missing" {
                log[0] = "0";
                scene[0] = 0;
            }
            let t = 10 + i as u64 + u64::from(i == 1 && case == "clock");
            check.observe(i, t, 100 + i as u64, log, scene).unwrap();
        }
        assert_eq!(check.finish().is_ok(), case == "original", "{case}");
    }
}
#[test]
fn new_recordings_require_matching_counts_and_canonical_numbers() {
    let new = || CoinAudit::new(Path::new("recordings/live-37/run-01")).unwrap();
    let mut valid = new();
    assert_eq!(valid.observe(0, 1, 2, ["", "0"], [-1, 0]).unwrap(), [-1, 0]);
    assert!(valid.finish().is_ok());
    assert!(new().observe(1, 2, 3, ["0", "0"], [0, 0]).is_err());
    for invalid in ["00", "0.0", "-1", " ", "+1", "100000"] {
        assert!(new().observe(0, 1, 2, [invalid, ""], [0, -1]).is_err());
    }
    let mut mismatch = new();
    mismatch.observe(0, 1, 2, ["1", "2"], [1, 3]).unwrap();
    assert!(mismatch.finish().is_err());
}
