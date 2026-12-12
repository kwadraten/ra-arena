use std::process::Command;

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn standalone_replays_verify_at_both_tick_rates() {
    for hz in ["15", "45"] {
        let output = Command::new(env!("CARGO_BIN_EXE_vera-p0-spike"))
            .args(["XMP02T2.MAP", hz])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{hz} Hz: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("verified hashes=421 final_tick=421 hash=")
        );
    }
}
