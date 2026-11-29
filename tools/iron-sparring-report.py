"""Behavioral evidence for a retained VERA / own bot JSONL trace.

Reads trace v1 JSONL in one pass (large files are fine), then reports miner
counts and, more importantly, whether selected tactics actually happened:
JUMPJET raids on miners, attacks and damage on targets, board/unload,
MCV deployment and yard formation, transport/dock proximity, and first
counters.  Public per-step aliases (u/e/n/a<step>_<n>) are kept in the
evidence.  admitted/executed receipts are never treated as an effect; effects
come from later observed state (health, visibility, position, buildings).

Usage:
  python tools/iron-sparring-report.py runs/.../p1-iron.jsonl
  python tools/iron-sparring-report.py trace.jsonl --examples 8 --window 600

No files are written.
"""
import argparse
from collections import Counter
from pathlib import Path

from trace_evidence import (
    MCV_TYPES,
    MINER_TYPES,
    REFINERY_TYPES,
    YARD_TYPES,
    Observation,
    PausedHeadTracker,
    distance,
    iter_trace,
    pos,
    selected_actions,
)

ATTACK_KINDS = frozenset(("attack", "force_attack", "attack_move"))
AIR_TYPES = frozenset(("JUMPJET", "COSMO", "ORCA", "BEAG", "SHAD", "DISK", "ZEP"))
AA_TYPES = frozenset(("GGI", "NASAM", "FV", "FLAKT", "SHK", "AEGIS", "HOVR"))
FOCUS_TYPES = ("DRON", "DESO", "TELE")


def brief(row):
    if not row:
        return "?"
    h = row.get("health")
    where = ""
    if row.get("x") is not None and row.get("y") is not None:
        where = "@(%s,%s)" % (row.get("x"), row.get("y"))
    return "%s %s%s%s" % (
        row.get("type", "?"),
        row.get("id", "?"),
        where,
        "" if h is None else " h%s" % h,
    )


class Analyzer:
    def __init__(self, path, examples=5, window=480, air_radius=4.0, board_radius=3.5):
        self.path = path
        self.examples = examples
        self.window = window
        self.air_radius = air_radius
        self.board_radius = board_radius
        self.interval = 16
        self.grace = 32

        self.header = {}
        self.result = {}
        self.steps = 0
        self.first_frame = None
        self.last_frame = None

        self.first_miners = {}
        self.peak_miners = 0
        self.peak_miner_frame = None
        self.paused = PausedHeadTracker()

        self.offered_kinds = Counter()
        self.selected_kinds = Counter()
        self.statuses = Counter()

        self.own_first = {}
        self.own_building_first = {}
        self.enemy_first = {}
        self.enemy_building_first = {}
        self.own_type_steps = Counter()
        self.own_alias_examples = []
        self.enemy_alias_examples = []

        self.unit_last = {}
        self.miner_threat = {}
        self.miner_losses = []
        self.air_near_frames = 0
        self.first_air_near = None
        self.air_damage = []
        self.air_vanish = []

        self.attack_pending = []
        self.attack_results = []
        self.first_attack_on = {}
        self.first_damage_on = {}
        self.first_vanish_on = {}
        self.untargeted_attacks = Counter()
        self.coord_miner_attacks = []

        self.board_pending = []
        self.board_results = []
        self.board_issues = Counter()
        self.transport_cargo = {}
        self.unload_pending = []
        self.unload_results = []
        self.unload_issues = Counter()

        self.deploy_pending = []
        self.deploy_results = []
        self.deploy_issues = 0
        self.deployed_units = set()

        self.place_pending = []
        self.place_results = []
        self.placements = []

        self.first_yard = None
        self.yard_events = []
        self.first_dock = None
        self.dock_pairs = set()
        self.dock_frames = 0

        self.focus_offered = Counter()
        self.focus_selected = Counter()
        self.focus_first = {}

    # ---- streaming -----------------------------------------------------

    def analyze(self):
        for record in iter_trace(self.path):
            kind = record.get("type")
            if kind == "header":
                self.header = record
                self.interval = record.get("intervalFrames") or 16
                self.grace = max(self.interval * 2, 24)
            elif kind == "result":
                self.result = record
            elif kind == "step" and record.get("observation"):
                self.step(record, Observation(record.get("observation")))
        self.finish()
        self.print_report()

    def step(self, record, obs):
        frame = record.get("frame", obs.frame)
        if frame is None:
            return
        self.steps += 1
        self.first_frame = frame if self.first_frame is None else min(self.first_frame, frame)
        self.last_frame = frame if self.last_frame is None else max(self.last_frame, frame)

        self.detect_own_gone(obs, frame)
        self.update_pending(obs, frame)
        self.track_presence(obs, frame)

        for action in obs.actions:
            self.offered_kinds[action.get("kind")] += 1
            if action.get('kind') == 'produce' and action.get("type") in FOCUS_TYPES:
                self.focus_offered[action["type"]] += 1

        for action, outcome in selected_actions(record, obs):
            self.issue(action, outcome, obs, frame)

        self.unit_last = {u.get("id"): dict(u) for u in obs.units if u.get("id")}

    # ---- tracker updates ----------------------------------------------

    def detect_own_gone(self, obs, frame):
        for alias, old in self.unit_last.items():
            if alias in obs.own:
                continue
            if old.get("type") in MINER_TYPES:
                threat = self.miner_threat.get(alias)
                near_air = threat and frame - threat["frame"] <= 8 * self.interval
                event = dict(alias=alias, type=old.get("type"), frame=frame,
                             last=pos(old), health=old.get("health"), air=near_air)
                self.miner_losses.append(event)
                if near_air:
                    self.air_vanish.append(event)

    def update_pending(self, obs, frame):
        self.update_attacks(obs, frame)
        self.update_boards(obs, frame)
        self.update_unloads(obs, frame)
        self.update_deploys(obs, frame)
        self.update_places(obs, frame)

    def track_presence(self, obs, frame):
        miners = obs.miner_count()
        for n in range(1, miners + 1):
            self.first_miners.setdefault(n, frame)
        if miners > self.peak_miners:
            self.peak_miners = miners
            self.peak_miner_frame = frame
        self.paused.update(frame, obs)

        for u in obs.units:
            t = u.get("type")
            self.own_type_steps[t] += 1
            self.own_first.setdefault(t, frame)
            if len(self.own_alias_examples) < 3 and u.get("id") not in self.own_alias_examples:
                self.own_alias_examples.append(u.get("id"))
        for e in obs.enemies:
            t = e.get("type")
            if e.get("category") == "building":
                self.enemy_building_first.setdefault(t, frame)
                continue
            self.enemy_first.setdefault(t, frame)
            if len(self.enemy_alias_examples) < 3 and e.get("id") not in self.enemy_alias_examples:
                self.enemy_alias_examples.append(e.get("id"))
        for b in obs.buildings:
            self.own_building_first.setdefault(b.get("type"), frame)
            if b.get("type") in YARD_TYPES:
                self.note_yard(b, frame)

        own_miners = [u for u in obs.units if u.get("type") in MINER_TYPES]
        refineries = [b for b in obs.buildings if b.get("type") in REFINERY_TYPES]
        for miner in own_miners:
            # Enemy air close enough to be the visible threat behind damage.
            air = None
            best = self.air_radius
            for e in obs.enemies:
                if e.get("type") not in AIR_TYPES:
                    continue
                d = distance(miner, e)
                if d <= best:
                    best, air = d, e
            if air is not None:
                self.air_near_frames += 1
                if self.first_air_near is None:
                    self.first_air_near = dict(frame=frame, miner=miner, air=air, dist=best)
                self.miner_threat[miner.get("id")] = dict(
                    frame=frame, type=air.get("type"), alias=air.get("id"), dist=best)
            old = self.unit_last.get(miner.get("id"))
            if old and old.get("health") is not None and miner.get("health") is not None:
                if miner["health"] < old["health"]:
                    threat = self.miner_threat.get(miner.get("id"))
                    if threat and frame - threat["frame"] <= 2 * self.interval:
                        self.air_damage.append(dict(
                            frame=frame, miner=miner, amount=old["health"] - miner["health"],
                            threat=threat))
            if refineries:
                nearest = min(refineries, key=lambda b: distance(miner, b))
                if distance(miner, nearest) <= 2.0:
                    self.dock_frames += 1
                    self.dock_pairs.add((miner.get("id"), nearest.get("id")))
                    if self.first_dock is None:
                        self.first_dock = dict(frame=frame, miner=miner, refinery=nearest,
                                               dist=distance(miner, nearest))

    def note_yard(self, building, frame):
        if building.get("id") in {b.get("id") for b in self.yard_events}:
            return
        self.yard_events.append(dict(frame=frame, building=building))
        if self.first_yard is None:
            self.first_yard = dict(frame=frame, building=building)

    # ---- selected orders ----------------------------------------------

    def issue(self, action, outcome, obs, frame):
        kind = action.get("kind")
        if kind in (None, "wait"):
            return
        status = (outcome or {}).get("status", "unknown")
        self.selected_kinds[kind] += 1
        self.statuses[status] += 1
        if action.get('kind') == 'produce' and action.get("type") in FOCUS_TYPES:
            self.focus_selected[action["type"]] += 1
            self.focus_first.setdefault(action["type"], frame)

        if kind in ATTACK_KINDS:
            self.issue_attack(action, outcome, obs, frame)
        elif kind == "board":
            self.issue_board(action, outcome, obs, frame)
        elif kind == "unload":
            self.issue_unload(action, outcome, obs, frame)
        elif kind == "deploy":
            self.issue_deploy(action, outcome, obs, frame)
        elif kind == "place":
            self.placements.append(dict(frame=frame, action=action, outcome=outcome))
            self.place_pending.append(dict(
                frame=frame, id=action.get("id"), type=action.get("type"),
                pos=(action.get("x"), action.get("y")), status=status))

    def issue_attack(self, action, outcome, obs, frame):
        attacker_alias = action.get("unit")
        attacker = obs.own.get(attacker_alias) or {}
        attacker_type = attacker.get("type") or action.get("type")
        target_alias = action.get("target")
        target = None
        if target_alias:
            target = obs.resolve(target_alias, "enemy")
        if target is not None and obs.side.get(target_alias) == "own":
            target = None
        if target is None:
            self.untargeted_attacks[attacker_type] += 1
            # Coordinate raid still worth noting when it lands on a miner.
            if attacker_type and action.get("x") is not None:
                miners = [e for e in obs.enemies if e.get("type") in MINER_TYPES]
                near = min(miners, key=lambda e: distance(action, e), default=None) if miners else None
                if near is not None and distance(action, near) <= 1.5:
                    self.coord_miner_attacks.append(dict(
                        frame=frame, action=action, attacker_type=attacker_type,
                        target=dict(near)))
            return
        target_type = target.get("type")
        event = dict(
            frame=frame, order=action.get("id"), status=(outcome or {}).get("status", "unknown"),
            attacker=attacker_alias, attacker_type=attacker_type,
            target=target_alias, target_type=target_type,
            health0=target.get("health"), health_min=target.get("health"),
            last_seen=frame, missing_since=None, gone_frame=None, damaged=False,
            damage_frame=None, target_pos=pos(target), coord=(action.get("x"), action.get("y")))
        self.attack_pending.append(event)
        self.first_attack_on.setdefault(
            target_type, dict(frame=frame, attacker=attacker_alias,
                              attacker_type=attacker_type, target=target_alias))

    def issue_board(self, action, outcome, obs, frame):
        passenger = obs.own.get(action.get("unit")) or {}
        transport = obs.own.get(action.get("target")) or {}
        d0 = distance(passenger, transport) if passenger and transport else None
        ptype = passenger.get("type")
        ttype = transport.get("type")
        event = dict(
            frame=frame, order=action.get("id"), status=(outcome or {}).get("status", "unknown"),
            passenger=action.get("unit"), passenger_type=ptype,
            transport=action.get("target"), transport_type=ttype,
            d0=d0, last_pos=pos(passenger), last_seen=frame,
            transport_pos=pos(transport), transport_last=frame, result=None, result_frame=None)
        self.board_pending.append(event)
        self.board_issues[(ptype, ttype)] += 1

    def issue_unload(self, action, outcome, obs, frame):
        transport = obs.own.get(action.get("unit")) or {}
        passenger_alias = action.get("target")
        if passenger_alias not in obs.own:
            passenger_alias = self.transport_cargo.get(action.get("unit"))
        event = dict(
            frame=frame, order=action.get("id"), status=(outcome or {}).get("status", "unknown"),
            transport=action.get("unit"), transport_type=transport.get("type"),
            passenger=passenger_alias, transport_pos=pos(transport), result=None)
        self.unload_pending.append(event)
        self.unload_issues[(event["transport_type"],)] += 1

    def issue_deploy(self, action, outcome, obs, frame):
        unit = obs.own.get(action.get("unit")) or {}
        typ = unit.get("type") or action.get("type")
        if typ not in MCV_TYPES:
            return
        self.deploy_issues += 1
        self.deploy_pending.append(dict(
            frame=frame, order=action.get("id"), unit=action.get("unit"), type=typ,
            status=(outcome or {}).get("status", "unknown"),
            pos=pos(unit) or (action.get("x"), action.get("y")),
            gone_frame=None, result=None))

    # ---- pending confirmation -----------------------------------------

    def update_attacks(self, obs, frame):
        keep = []
        for event in self.attack_pending:
            target = obs.enemy.get(event["target"])
            if target is not None:
                event["last_seen"] = frame
                event["missing_since"] = None
                event["target_pos"] = pos(target)
                h = target.get("health")
                if h is not None:
                    if event["health0"] is None:
                        event["health0"] = h
                    event["health_min"] = h if event["health_min"] is None else min(event["health_min"], h)
                    if h < event["health0"]:
                        event["damaged"] = True
                        event["damage_frame"] = event["damage_frame"] or frame
                if frame - event["frame"] < self.window:
                    keep.append(event)
                else:
                    self.finish_attack(event)
                continue
            if event["missing_since"] is None:
                event["missing_since"] = frame
            if frame - event["missing_since"] >= self.grace:
                event["gone_frame"] = event["missing_since"]
                self.finish_attack(event)
                continue
            if frame - event["frame"] >= self.window:
                self.finish_attack(event)
                continue
            keep.append(event)
        self.attack_pending = keep

    def finish_attack(self, event):
        self.attack_results.append(event)
        if event["damaged"]:
            self.first_damage_on.setdefault(event["target_type"], event)
        if event["damaged"] and event["gone_frame"] is not None:
            self.first_vanish_on.setdefault(event["target_type"], event)

    def update_boards(self, obs, frame):
        keep = []
        for event in self.board_pending:
            passenger = obs.own.get(event["passenger"])
            transport = obs.own.get(event["transport"])
            if passenger is not None:
                event["last_pos"] = pos(passenger)
                event["last_seen"] = frame
            if transport is not None:
                event["transport_pos"] = pos(transport)
                event["transport_last"] = frame
            if passenger is not None:
                if frame - event["frame"] < self.window:
                    keep.append(event)
                else:
                    event["result"] = "not_confirmed_still_visible"
                    event["result_frame"] = frame
                    self.board_results.append(event)
                continue
            # Passenger left the public unit list. Docking is only evidenced if
            # its last visible position was next to the transport.
            d = distance(event["last_pos"], event["transport_pos"])
            if transport is not None and d <= self.board_radius:
                event["result"] = "boarded"
                self.transport_cargo[event["transport"]] = event["passenger"]
            elif transport is None:
                event["result"] = "unconfirmed_transport_gone"
            else:
                event["result"] = "left_without_boarding"
            event["result_frame"] = frame
            self.board_results.append(event)
        self.board_pending = keep

    def update_unloads(self, obs, frame):
        keep = []
        for event in self.unload_pending:
            transport = obs.own.get(event["transport"])
            if transport is not None:
                event["transport_pos"] = pos(transport)
            passenger_alias = event["passenger"]
            if passenger_alias:
                passenger = obs.own.get(passenger_alias)
                if passenger is not None:
                    d = distance(passenger, event["transport_pos"])
                    if transport is not None and d <= 5.0:
                        event["result"] = "unloaded"
                        self.transport_cargo.pop(event["transport"], None)
            if event["result"] is None and frame - event["frame"] < self.window:
                keep.append(event)
            elif event["result"] is None:
                event["result"] = "not_confirmed"
                self.unload_results.append(event)
            else:
                self.unload_results.append(event)
        self.unload_pending = keep

    def update_deploys(self, obs, frame):
        keep = []
        for event in self.deploy_pending:
            if event["unit"] not in obs.own:
                event["gone_frame"] = event["gone_frame"] or frame
            yard = next(
                (b for b in obs.buildings if b.get("type") in YARD_TYPES
                 and distance(event["pos"], b) <= 4.0),
                None,
            )
            if yard is not None and event["gone_frame"] is not None:
                if event["unit"] in self.deployed_units:
                    event["result"] = "duplicate"
                else:
                    event["result"] = "deployed"
                    self.deployed_units.add(event["unit"])
                event["yard"] = brief(yard)
                self.deploy_results.append(event)
                continue
            if frame - event["frame"] >= self.window:
                event["result"] = "not_confirmed"
                self.deploy_results.append(event)
                continue
            keep.append(event)
        self.deploy_pending = keep

    def update_places(self, obs, frame):
        keep = []
        for event in self.place_pending:
            hit = next(
                (b for b in obs.buildings if b.get("type") == event["type"]
                 and distance(event["pos"], b) <= 1.5),
                None,
            )
            if hit is not None:
                event["result"] = "observed"
                event["building"] = brief(hit)
                self.place_results.append(event)
            elif frame - event["frame"] >= self.window:
                event["result"] = "not_observed"
                self.place_results.append(event)
            else:
                keep.append(event)
        self.place_pending = keep

    def finish(self):
        for event in self.attack_pending:
            if event["damaged"] or event["missing_since"] is not None:
                event["gone_frame"] = event["missing_since"]
            self.finish_attack(event)
        self.attack_pending = []
        for event in self.board_pending:
            event["result"] = "open_at_end"
            self.board_results.append(event)
        self.board_pending = []
        for event in self.unload_pending:
            event["result"] = "open_at_end"
            self.unload_results.append(event)
        self.unload_pending = []
        for event in self.deploy_pending:
            event["result"] = "open_at_end"
            self.deploy_results.append(event)
        self.deploy_pending = []
        for event in self.place_pending:
            event["result"] = "open_at_end"
            self.place_results.append(event)
        self.place_pending = []

    # ---- report --------------------------------------------------------

    def print_report(self):
        h = self.header
        print("== %s" % self.path)
        print("header: map=%s seat=%s bot=%s interval=%s steps=%d frames=%s..%s" % (
            h.get("map"), h.get("seat"),
            (h.get("bot") or {}).get("name"), self.interval,
            self.steps, self.first_frame, self.last_frame))
        if self.result:
            print("result: %s" % ", ".join(
                "%s=%s" % (k, self.result.get(k)) for k in
                ("status", "winner", "seatResult", "finalFrame", "decisions")
                if self.result.get(k) is not None))
        print("aliases: own=%s enemy=%s; order ids are per-step a<step>_<n>" % (
            ",".join(str(a) for a in self.own_alias_examples) or "none",
            ",".join(str(a) for a in self.enemy_alias_examples) or "none"))

        first = self.first_miners
        print("miners: first2=%s first3=%s first4=%s peak=%d @%s; first=%s; first refinery=%s" % (
            first.get(2), first.get(3), first.get(4), self.peak_miners,
            self.peak_miner_frame,
            {t: f for t, f in self.own_first.items() if t in MINER_TYPES},
            {t: f for t, f in self.own_building_first.items() if t in REFINERY_TYPES}))
        print("longest paused vehicle head blocking miner: %s" % (self.paused.longest,))

        offered = sum(v for k, v in self.offered_kinds.items() if k != "wait")
        selected = sum(self.selected_kinds.values())
        print("orders: offered=%d selected=%d; receipts=%s" % (
            offered, selected,
            dict(sorted(self.statuses.items()))))
        print("note: receipts are coordinator status, not effects; effects below use later observed state")
        print("actual effect checks: attacks=%d damage=%d vanished=%d; board=%d/%d; "
              "unload=%d/%d; MCV deploy=%d/%d; place=%d/%d" % (
                  len(self.attack_results),
                  sum(e["damaged"] for e in self.attack_results),
                  sum(bool(e["damaged"] and e["gone_frame"] is not None) for e in self.attack_results),
                  sum(e["result"] == "boarded" for e in self.board_results), selected_kind(self, "board"),
                  sum(e["result"] == "unloaded" for e in self.unload_results), selected_kind(self, "unload"),
                  sum(e["result"] == "deployed" for e in self.deploy_results), self.deploy_issues,
                  sum(e["result"] == "observed" for e in self.place_results), selected_kind(self, "place")))

        print("TACTICS")
        self.print_jumpjet_miners()
        self.print_miner_attacks()
        self.print_focus()
        self.print_board()
        self.print_mcv_yard()
        self.print_first_counters()
        self.print_miner_damage()

    def print_jumpjet_miners(self):
        events = [e for e in self.attack_results
                  if e["attacker_type"] == "JUMPJET" and e["target_type"] in MINER_TYPES]
        steps = self.own_type_steps.get("JUMPJET", 0)
        if not events:
            print(" JUMPJET vs miners: no selected JUMPJET attack on a miner "
                  "(JUMPJET unit-steps=%d, untargeted JUMPJET attacks=%d)" % (
                      steps, self.untargeted_attacks.get("JUMPJET", 0)))
        else:
            attackers = {e["attacker"] for e in events}
            targets = {e["target"] for e in events}
            print(" JUMPJET vs miners: %d orders from %d JUMPJET on %d miner alias(es); "
                  "orders with target damage=%d, target vanished=%d; first: f%s %s -> %s h%s->%s%s" % (
                      len(events), len(attackers), len(targets),
                      sum(e["damaged"] for e in events),
                      sum(bool(e["damaged"] and e["gone_frame"] is not None) for e in events),
                      events[0]["frame"], brief({"type": events[0]["attacker_type"],
                                                 "id": events[0]["attacker"]}),
                      events[0]["target"], events[0]["health0"], events[0]["health_min"],
                      "" if events[0]["gone_frame"] is None else " gone f%s" % events[0]["gone_frame"]))
            for e in events[:self.examples]:
                print("   f%s %s %s -> %s %s: h%s->%s%s (%s)" % (
                    e["frame"], e["order"], e["attacker"], e["target"], e["target_type"],
                    e["health0"], e["health_min"],
                    "" if e["gone_frame"] is None else " gone f%s" % e["gone_frame"],
                    e["status"]))
        if self.air_near_frames:
            print(" enemy air near own miners: %d miner-frames; own miner damage while air near=%d; "
                  "own miners vanishing near air=%d; first f%s %s <- %s d%.1f" % (
                      self.air_near_frames, len(self.air_damage), len(self.air_vanish),
                      self.first_air_near["frame"], brief(self.first_air_near["miner"]),
                      brief(self.first_air_near["air"]), self.first_air_near["dist"]))
            for e in self.air_damage[:self.examples]:
                print("   f%s %s lost %s hp while %s near d%.1f" % (
                    e["frame"], brief(e["miner"]), e["amount"], e["threat"]["type"], e["threat"]["dist"]))
        else:
            print(" enemy air near own miners: no enemy %s within %.1f of a visible miner" % (
                "/".join(sorted(AIR_TYPES)), self.air_radius))

    def print_miner_attacks(self):
        events = [e for e in self.attack_results
                  if e["target_type"] in MINER_TYPES and e["attacker_type"] != "JUMPJET"]
        if events:
            print(" other attacks on miners: %d orders, damage=%d vanished=%d" % (
                len(events), sum(e["damaged"] for e in events),
                sum(bool(e["damaged"] and e["gone_frame"] is not None) for e in events)))
            for e in events[:self.examples]:
                print("   f%s %s %s -> %s %s h%s->%s%s" % (
                    e["frame"], e["order"], e["attacker"], e["target"], e["target_type"],
                    e["health0"], e["health_min"],
                    "" if e["gone_frame"] is None else " gone f%s" % e["gone_frame"]))
        else:
            print(" other attacks on miners: none selected")
        if self.coord_miner_attacks:
            e = self.coord_miner_attacks[0]
            print(" coordinate miner raids (no target alias): %d; first f%s %s at (%s,%s) near %s" % (
                len(self.coord_miner_attacks), e["frame"], e["attacker_type"],
                e["action"].get("x"), e["action"].get("y"), brief(e["target"])))

    def print_focus(self):
        for t in FOCUS_TYPES:
            fired = [e for e in self.attack_results if e["attacker_type"] == t]
            own_steps = self.own_type_steps.get(t, 0)
            if own_steps == 0:
                print(" %s firing: no visible own %s unit; produce offers=%d purchases=%d" % (
                    t, t, self.focus_offered.get(t, 0), self.focus_selected.get(t, 0)))
                continue
            print(" %s firing: visible=%d unit-steps first=%s; produce offers=%d purchases=%d; "
                  "attack orders=%d damage=%d" % (
                      t, own_steps, self.own_first.get(t), self.focus_offered.get(t, 0),
                      self.focus_selected.get(t, 0), len(fired), sum(e["damaged"] for e in fired)))
            for e in fired[:self.examples]:
                print("   f%s %s %s -> %s %s h%s->%s" % (
                    e["frame"], e["order"], e["attacker"], e["target"], e["target_type"],
                    e["health0"], e["health_min"]))

    def print_board(self):
        issues = sum(self.board_issues.values())
        if not issues and not self.unload_issues:
            print(" board/unload: no selected board or unload order")
            return
        print(" board/unload: board orders=%d, confirmed=%d; unload orders=%d, confirmed=%d" % (
            issues, sum(e["result"] == "boarded" for e in self.board_results),
            sum(self.unload_issues.values()),
            sum(e["result"] == "unloaded" for e in self.unload_results)))
        for pair, count in self.board_issues.most_common(self.examples):
            print("   pair %s -> %s: %d orders" % (pair[0], pair[1], count))
        for e in sorted(self.board_results, key=lambda e: e["result"] != "boarded")[:self.examples]:
            print("   f%s %s %s -> %s d%s: %s (receipt %s, end f%s)" % (
                e["frame"], e["order"], e["passenger_type"], e["transport_type"],
                "?" if e["d0"] is None else "%.1f" % e["d0"], e["result"], e["status"],
                e["result_frame"]))
        for e in sorted(self.unload_results, key=lambda e: e["result"] != "unloaded")[:self.examples]:
            print("   unload f%s %s from %s: %s (receipt %s)" % (
                e["frame"], e["order"], e["transport_type"], e["result"], e["status"]))

    def print_mcv_yard(self):
        mcvs = {t: f for t, f in self.own_first.items() if t in MCV_TYPES}
        print(" MCV/yard: MCV first=%s; deploy orders=%d confirmed=%d duplicate=%d; first yard=%s" % (
            mcvs, self.deploy_issues,
            sum(e["result"] == "deployed" for e in self.deploy_results),
            sum(e["result"] == "duplicate" for e in self.deploy_results),
            None if self.first_yard is None else "%s f%s" % (
                self.first_yard["building"].get("type"), self.first_yard["frame"])))
        for e in self.deploy_results[:self.examples]:
            print("   f%s %s %s at %s: %s %s" % (
                e["frame"], e["order"], e["type"], e["pos"], e["result"],
                e.get("yard", "")))
        anchor = self.first_yard["building"] if self.first_yard else None
        if anchor:
            near = [p for p in self.placements if distance(p["action"], anchor) <= 12.0]
            types = Counter(p["action"].get("type") for p in near)
            print(" yard formation: %d/%d placements within 12 cells of %s; types=%s" % (
                len(near), len(self.placements),
                brief(anchor), dict(types.most_common(8))))
            for p in near[:self.examples]:
                print("   f%s %s %s@(%s,%s)" % (
                    p["frame"], p["action"].get("id"), p["action"].get("type"),
                    p["action"].get("x"), p["action"].get("y")))
        transports = {}
        for e in self.board_results:
            transports.setdefault(e["transport"], e)
        if transports:
            first_key, first_event = next(iter(transports.items()))
            tp = first_event.get("transport_pos") or (None, None)
            print(" transport proximity: %d transport alias(es) targeted by board; first %s d%s" % (
                len(transports),
                brief({"type": first_event["transport_type"], "id": first_key,
                       "x": tp[0], "y": tp[1]}),
                "?" if first_event["d0"] is None
                else "%.1f" % first_event["d0"]))
        if self.first_dock:
            print(" miner docking: first f%s %s at %s d%.1f; dock frames=%d pairs=%d" % (
                self.first_dock["frame"], brief(self.first_dock["miner"]),
                brief(self.first_dock["refinery"]), self.first_dock["dist"],
                self.dock_frames, len(self.dock_pairs)))
        else:
            print(" miner docking: no miner within 2 cells of an own refinery")

    def print_first_counters(self):
        own = sorted(self.own_first.items(), key=lambda kv: (kv[1], kv[0]))
        enemy = sorted(self.enemy_first.items(), key=lambda kv: (kv[1], kv[0]))
        print(" first own unit types: %s" % ", ".join(
            "%s@%s" % (t, f) for t, f in own[:10]))
        print(" first enemy unit types: %s" % ", ".join(
            "%s@%s" % (t, f) for t, f in enemy[:10]))
        aa = [(t, f) for t, f in own if t in AA_TYPES]
        print(" first own AA: %s" % ("%s@%s" % aa[0] if aa else "none"))
        for t, f in enemy[:8]:
            hit = self.first_attack_on.get(t)
            dmg = self.first_damage_on.get(t)
            gone = self.first_vanish_on.get(t)
            if hit:
                print("   counter %s@%s: first attack f%s %s; damage=%s vanish=%s" % (
                    t, f, hit["frame"], hit["attacker_type"],
                    "no" if dmg is None else "f%s" % dmg["damage_frame"],
                    "no" if gone is None else "f%s" % gone["gone_frame"]))
            else:
                print("   counter %s@%s: no selected attack targeting it" % (t, f))

    def print_miner_damage(self):
        if not self.miner_losses:
            print(" own miner losses: none observed")
            return
        print(" own miner losses: %d; first: %s" % (
            len(self.miner_losses),
            "; ".join("f%s %s%s" % (
                e["frame"], e["type"], " near air" if e["air"] else "")
                for e in self.miner_losses[:self.examples])))


def selected_kind(analyzer, kind):
    return analyzer.selected_kinds.get(kind, 0)


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("trace", type=Path, nargs="+",
                        help="VERA/own trace JSONL (header optional; steps required)")
    parser.add_argument("--examples", type=int, default=5,
                        help="event examples printed per tactic (default 5)")
    parser.add_argument("--window", type=int, default=480,
                        help="frames allowed for attack/board/deploy/place effects (default 480)")
    parser.add_argument("--air-radius", type=float, default=4.0,
                        help="enemy air distance counted as a miner threat (default 4)")
    parser.add_argument("--board-radius", type=float, default=3.5,
                        help="passenger/transport distance counted as boarding (default 3.5)")
    args = parser.parse_args()
    for path in args.trace:
        Analyzer(path, args.examples, args.window,
                 args.air_radius, args.board_radius).analyze()


if __name__ == "__main__":
    main()
