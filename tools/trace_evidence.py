"""Streaming helpers shared by Iron trace reports.

Trace v1 lines are header, step, result.  A step's observation is the exact
JSON sent to the bot, ``reply`` selects ids from ``observation.actions`` and
``outcomes`` are receipts. Action IDs are per-step; contact aliases expire
when vision is lost. Use only the public alias available in that observation.
"""
from __future__ import annotations

import json
from pathlib import Path

MINER_TYPES = frozenset(("CMIN", "HARV", "SMIN"))
REFINERY_TYPES = frozenset(("GAREFN", "NAREFN", "YAREFN"))
YARD_TYPES = frozenset(("GACNST", "NACNST", "YACNST"))
MCV_TYPES = frozenset(("AMCV", "SMCV", "PCV", "YMCV"))


def iter_trace(path):
    """Yield decoded records without loading the whole JSONL file."""
    with Path(path).open(encoding="utf-8") as f:
        for number,line in enumerate(f,1):
            line = line.strip()
            if not line:
                continue
            try:
                yield json.loads(line)
            except json.JSONDecodeError as exc:
                raise ValueError(f'{path}:{number}: invalid trace record') from exc


class Observation:
    """Indexed view of one observation, keeping aliases for later evidence."""

    def __init__(self, obs):
        self.raw = obs or {}
        self.frame = self.raw.get("frame")
        self.tick = self.raw.get("tick")
        self.units = self.raw.get("units") or []
        self.buildings = self.raw.get("buildings") or []
        self.enemies = self.raw.get("enemies") or []
        self.neutral = self.raw.get("neutralBuildings") or []
        self.production = self.raw.get("production") or []
        self.actions = self.raw.get("actions") or []
        self.own = {u.get("id"): u for u in self.units}
        self.own_buildings = {b.get("id"): b for b in self.buildings}
        self.enemy = {u.get("id"): u for u in self.enemies}
        self.neutral_by_id = {u.get("id"): u for u in self.neutral}
        self.side = {}
        self.entities = {}
        for side, rows in (
            ("own", self.units),
            ("own", self.buildings),
            ("enemy", self.enemies),
            ("neutral", self.neutral),
        ):
            for row in rows:
                alias = row.get("id")
                if alias is None:
                    continue
                self.entities.setdefault(alias, row)
                self.side.setdefault(alias, side)

    def resolve(self, alias, prefer="enemy"):
        """Resolve a public alias, preferring the side an order expects."""
        tables = (
            (self.enemy, self.neutral_by_id, self.own, self.own_buildings)
            if prefer == "enemy"
            else (self.own, self.own_buildings, self.enemy, self.neutral_by_id)
        )
        for table in tables:
            if alias in table:
                return table[alias]
        return self.entities.get(alias)

    def miner_count(self):
        # Objective report convention: mobile miners plus YAREFN's slave miner.
        return sum(u.get("type") in MINER_TYPES for u in self.units) + sum(
            b.get("type") == "YAREFN" for b in self.buildings
        )

    def paused_head_key(self):
        """Visible paused non-miner vehicle head with a miner queued behind it."""
        vehicle = [p for p in self.production if p.get("category") == "vehicle"]
        head = next(
            (
                p
                for p in vehicle
                if p.get("state") == "paused" and p.get("type") not in MINER_TYPES
            ),
            None,
        )
        if head and any(
            p.get("type") in MINER_TYPES and p.get("state") == "queued"
            for p in vehicle
        ):
            return (head.get("type"), head.get("progress"))
        return None


class PausedHeadTracker:
    """Longest run of the same paused production head blocking a miner."""

    def __init__(self):
        self.longest = None
        self.current = None

    def update(self, frame, obs):
        key = obs.paused_head_key()
        if key is None:
            self.current = None
            return
        if self.current is None or self.current[0] != key:
            self.current = (key, frame)
        duration = frame - self.current[1]
        if self.longest is None or duration > self.longest[0]:
            self.longest = (duration, self.current[1], frame, *key)


def reply_ids(reply):
    """Normalize a reply (id string, array, or object) to selected ids."""
    if not reply:
        return []
    if isinstance(reply, str):
        return [reply]
    if isinstance(reply, dict):
        if "id" in reply:
            return [reply["id"]]
        for key in ("orders", "actions", "reply"):
            if key in reply:
                return reply_ids(reply[key])
        return []
    if isinstance(reply, list):
        out = []
        for item in reply:
            out.extend(reply_ids(item))
        return out
    return []


def selected_actions(record, obs=None):
    """Return (action, outcome) pairs selected by this step's reply.

    Actions are the per-step public candidates keyed by a<step>_<n>; an
    outcome only says the order was admitted/executed, never that it worked.
    """
    obs = obs or Observation(record.get("observation"))
    by_id = {a.get("id"): a for a in obs.actions}
    outcomes = {o.get("id"): o for o in (record.get("outcomes") or [])}
    pairs = []
    for alias in reply_ids(record.get("reply")):
        action = by_id.get(alias)
        outcome = outcomes.get(alias)
        if action is None:
            action = {"id": alias, "kind": (outcome or {}).get("kind")}
        pairs.append((action, outcome))
    return pairs


def _xy(value):
    if value is None:
        return None
    if isinstance(value, (tuple, list)):
        return (value[0], value[1])
    return (value.get("x", 0), value.get("y", 0))


def distance(a, b):
    """Euclidean distance between rows, positions, or (x, y) tuples."""
    a, b = _xy(a), _xy(b)
    if a is None or b is None:
        return float("inf")
    return ((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2) ** 0.5


def pos(row):
    if row is None:
        return None
    return (row.get("x"), row.get("y"))
