"""Run selected VERA20K library tests on a locally built, trusted test binary."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

GROUPS = {
    "economy": ("refinery_dock_cycle_tests", "time_to_build_matches_the_native_oracle",
                "retail_planned_capture_consumes", "captured_building_sale_matches_original_tail",
                "cash_uses_shared_powered", "ra2_cloning_vat_refuses_a_vehicle"),
    "energy": ("spy_infiltration_tests", "stock_spy_blackout_preserves",
               "house_power_rate_rewrite_matches_native", "charged_super_held_by_low_power",
               "low_power_speed_floor_and_overrides"),
    "movement": ("gsi_08_05_rearm_frames_match", "a_teleport_unit_retarget_releases_or_rearms",
                 "a_battle_fortress_crushing_a_tank", "retail_crush_releases_captives",
                 "computer_crusher_heads_for_a_crushable"),
    "occupation": ("a_retail_battle_bunker_admits", "a_splash_killing_the_bunker",
                   "retail_bunker_splash_at_the_target_coord", "stock_tank_bunker_entry_contacts"),
    "control": ("native_overload_update_corpus", "control_link_timer_selection_ports_cleanup",
                "a_released_captive_resumes", "mind_control_state_round_trips"),
}


def classify(code, log):
    if "SKIPPED" in log or (code == 0 and "1 passed;" not in log):
        return "unchecked"
    if code == 0:
        return "pass"
    if "cannot read" in log or "not found" in log.lower() or "Hills.mmx" in log:
        return "inspect_fixture"
    return "fail"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary", type=Path)
    p.add_argument("--game", required=True, type=Path)
    p.add_argument("--out", required=True, type=Path)
    args = p.parse_args()
    args.out.mkdir(parents=True,exist_ok=False)
    env = dict(os.environ, RA2_DIR=str(args.game.resolve()),
               VERA20K_REQUIRE_RETAIL_ASSETS="1", VERA20K_REQUIRE_RETAIL_INI="1")
    binary = str(args.binary.resolve())
    listing = subprocess.check_output([binary,"--list"],env=env,text=True,encoding="utf8")
    names = [s.removesuffix(": test") for s in listing.splitlines() if s.endswith(": test")]
    with open(binary,"rb") as f:
        digest = hashlib.file_digest(f,"sha256").hexdigest()
    report = {"binary_sha256":digest, "cases":{}, "unmatched":[]}
    for group, selectors in GROUPS.items():
        for selector in selectors:
            matches = [n for n in names if selector in n]
            if not matches:
                report["unmatched"].append(selector)
            for n in matches:
                if n in report["cases"]:
                    continue
                log = args.out / f"{group}-{len(report['cases']):03}.txt"
                try:
                    proc = subprocess.run([binary,"--exact",n,"--include-ignored","--nocapture"],
                                          env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,
                                          encoding="utf8",errors="replace",timeout=360)
                    data, status = proc.stdout, classify(proc.returncode,proc.stdout)
                except subprocess.TimeoutExpired:
                    data,status="timeout","timeout"
                log.write_text(data,encoding="utf8")
                report["cases"][n] = {"group":group,"log":log.name,"status":status}
                if status != "pass":
                    print(status, n, log.name, flush=True)
    (args.out/"report.json").write_text(json.dumps(report,indent=2),encoding="utf8")
    n = sum(r["status"] == "pass" for r in report["cases"].values())
    print("passed",n,"selected",len(report["cases"]),"missing selectors",report["unmatched"])
    return int(bool(report["unmatched"]) or n != len(report["cases"]))


if __name__ == "__main__":
    raise SystemExit(main())
