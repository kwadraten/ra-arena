#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# After build.sh, use ./test.sh /path/to/player /path/to/maps
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
player=$(realpath "$1")
maps=$(realpath "$2")
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
export RAYON_NUM_THREADS="${RAYON_NUM_THREADS:-1}"
cd "$root"
if [[ -f ../../../examples/ladder/maps.json ]]; then
    cmp ../../../examples/ladder/maps.json "$player/data/duel_maps.json"
fi
PYTHONPATH=readers python3 -B -m unittest -q test_verdict test_cliff_terrain
for script in smoke exercise technology; do
    python3 -B "$script.py" --nexgen "$player/nexgen-arena" --maps "$maps"
done
python3 -B smoke.py --nexgen "$player/nexgen-arena" --maps "$maps" --books hard
python3 -B smoke.py --nexgen "$player/nexgen-arena" --maps "$maps" --books hard-legal
# The upstream tests resolve ../../YURI relative to Cargo.toml. Build a
# disposable source tree with the local, authorized rule files linked in.
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cp -R "$root/bot" "$root/YURI" "$tmp/"
mkdir -p "$tmp/bot/ai/combat"
for key in path terrain combat; do
    ln -sf "$player/bot/ai/combat/${key}_kernel.so" "$tmp/bot/ai/combat/${key}_kernel.so"
done
ln -s "$player/data" "$tmp/data"
for test in "$tmp"/bot/native/tests/*.cpp; do
    echo "Testing $(basename "$test")"
    "${CXX:-g++}" -O2 -std=c++20 -ffp-contract=off -I"$tmp/bot/native" "$test" -o "$tmp/contracts"
    "$tmp/contracts"
done
filters=()
if [[ -z "${NX_EVIDENCE:-}" ]]; then
    echo 'NX_EVIDENCE absent. Nine tests require external recordings. Some other upstream tests return early without fixtures.'
    for unavailable in drain26_live_sequence screen26_previous_assignment_needs_the_same_owned_unit captive26_plan \
        task26_factory_readers task26_natural_readers task26_overlapping_reads task26_seat_readers \
        perception26_assess_bits ore26_order_limits_and_centroids; do
        filters+=(--skip "$unavailable")
    done
fi
export NX_TEST_GAME="$tmp/YURI"
# The original building-chain regressions use a 350 ms wall budget and
# need an optimized test binary. Keep every search bound and assertion.
export CARGO_INCREMENTAL=0
cargo test --profile play --locked --manifest-path "$tmp/bot/rust/Cargo.toml" -j "${JOBS:-2}" -- --test-threads=1 "${filters[@]}"
