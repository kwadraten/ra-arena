#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Native Linux x86_64. $1 = output directory, $2 = local ini directory.
# Example: PROTOC=/usr/bin/protoc ./build.sh ../player /path/to/ra-arena/ini
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
out=$(realpath -m "$1")
ini=$(realpath "$2")
profile=$(printf '%s' "${PROFILE:-release}")
test -r "$ini/rulesmd.ini" && test -r "$ini/artmd.ini" || { echo "Missing local rulesmd.ini or artmd.ini" >&2; exit 1; }
if [[ "$out" == "$root" ]]; then echo 'Choose a separate player output folder' >&2; exit 1; fi
mkdir -p "$out"/{data,YURI,bot/ai/combat}
cd "$root/bot/rust"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
for key in path terrain combat; do
    "${CXX:-g++}" -std=c++20 -fPIC -ffp-contract=off -O2 -shared '-D__declspec(x)=' \
        "../native/${key}_kernel.cpp" -o "$out/bot/ai/combat/${key}_kernel.so"
done
cargo build --locked --profile "$profile" -j "${JOBS:-2}"
install -m 755 "$CARGO_TARGET_DIR/$profile/nexgen-arena" "$out/nexgen-arena"
cd "$root"
# Package the public draw on each install. Cargo artifacts may be shared
# with a standalone export. The table never contains the live seats.
table="$root/../../../examples/ladder/maps.json"
if [[ -f "$table" ]]; then
    install -m 644 "$table" "$out/data/duel_maps.json"
else
    echo "No public draw table in this export. Using atlas waypoints only." >&2
    install -m 644 /dev/stdin "$out/data/duel_maps.json" <<< '{}'
fi
for file in NexGen.ini SuperWeapons.ini CombatEstimate.ini UnitRoles.ini spawn.ini \
    {Defense,CounterProduction,DevMode,Maneuver,ModeSelect,SpecialTasks,UnitScore}{,_Hard}.xlsx; do
    install -m 644 "YURI/$file" "$out/YURI/$file"
done
for file in rulesmd.ini artmd.ini; do
    if [[ -e "$out/data/$file" || -L "$out/data/$file" ]]; then
        cmp -s "$ini/$file" "$out/data/$file" || { echo "Conflicting input $out/data/$file" >&2; exit 1; }
    else
        ln -s "$ini/$file" "$out/data/$file"
    fi
done
echo "Built $out/nexgen-arena. Run smoke.py to exercise the actual map-loading path."
