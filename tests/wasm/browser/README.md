# VERA20K browser opening test

Build the example with `moon -C examples/moonbit-sdk build --target wasm --release`. The ignored desktop test and this isolated crate share one scenario and check both houses for a construction yard after 96 frames. Use the sibling opening/opening.wasm file instead of minimal/minimal.wasm for a 1,600-frame production test. Both seats must place a power plant and barracks, train an infantry unit and move it at least three cells along the x axis.

Run from the RA Arena root. Set `RA2_DIR` to a local retail installation. Install the Rust wasm32-unknown-unknown target, the wasm-bindgen CLI matching this crate's lockfile, and make playwright-core available to Node. Set `$browser` to a local Chromium or Edge executable. The browser test uses a clean, nonpersistent profile. Only the generated engine code is streamed over loopback. The retail archives enter the context via a local file input.

```powershell
$env:ARENA_TEST_BOT = (Resolve-Path examples/moonbit-sdk/_build/wasm/release/build/minimal/minimal.wasm).Path
cargo test --locked --release -p ra-arena-vera --test desktop_bot -- --ignored --nocapture
$env:CARGO_TARGET_DIR = "$PWD/runtime/browser-test"
cargo build --locked --manifest-path third_party/vera20k/Cargo.toml -p vera20k-core --bin snapshot-layout --profile fast
$env:VERA20K_SNAPSHOT_LAYOUT = & "$env:CARGO_TARGET_DIR/fast/snapshot-layout.exe"
$env:CARGO_PROFILE_DEV_DEBUG = "0"
$env:CARGO_PROFILE_DEV_INCREMENTAL = "false"
cargo rustc --locked --manifest-path tests/wasm/browser/Cargo.toml --target wasm32-unknown-unknown -- -C link-arg=-zstack-size=8388608
wasm-bindgen --target web --out-dir "$env:CARGO_TARGET_DIR/pkg" "$env:CARGO_TARGET_DIR/wasm32-unknown-unknown/debug/arena_browser_probe.wasm"
node tests/wasm/browser/check.cjs "$env:CARGO_TARGET_DIR/pkg" $env:RA2_DIR $env:ARENA_TEST_BOT $browser
```

Compare the printed SHA-256 with the worker result from `python tests/protocol/check_moonbit.py --worker target/release/ra-arena-wasm-worker.exe`. The browser test calls the engine's import and retail mount functions and runs a headless session inside the browser. It does not exercise menu navigation.

## Separate opening compatibility reports

Use the same `opening.wasm` for all three probes. After building the web engine above, point `$arena` and `$hostExe` to the Arena and VERA20K host binaries and `$cpp` to a staged build of the C++ minimal example. Use an empty directory for each run. These tests use trusted local builds.

```powershell
$module = (Resolve-Path examples/moonbit-sdk/_build/wasm/release/build/opening/opening.wasm).Path
$reports = (New-Item -ItemType Directory runtime/opening-check).FullName
$env:ARENA_TEST_BOT = $module
$env:ARENA_TEST_REPORT = "$reports/desktop.json"
cargo test --locked --release -p ra-arena-vera --test desktop_bot -- --ignored --nocapture
Remove-Item Env:ARENA_TEST_REPORT
node tests/wasm/browser/check.cjs "$env:CARGO_TARGET_DIR/pkg" $env:RA2_DIR $module $browser "$reports/browser.json"
python tests/wasm/check_modes.py --arena $arena --host $hostExe --game $env:RA2_DIR --cpp $cpp --module $module --report "$reports/arena.json"
python tools/wasm-compatibility.py --module $module --desktop "$reports/desktop.json" --browser "$reports/browser.json" --arena "$reports/arena.json" --out "$reports/summary.json"
```

The desktop and browser probes record maximum horizontal displacement from each infantry unit's own initial position, grouped by seat. The Arena report covers two maps and six mode/map pairs with reversed seats and replay verification after removing the temporary module. The summary records the source report hashes. Omit a target argument to mark it untested. A supplied report for a different module, a missing seat or an incomplete suite fails the command.

These are local opening checks. They do not certify a terminal result, exercise the menu UI or authorize a rated season. Keep the original reports alongside the summary. They are unsigned and intended for the test operator.
