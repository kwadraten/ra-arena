"""Closed schema for public actions and their VR1 v6 representation."""
import re

TARGETS = {
    "own": "friendly is not null",
    "own_transport": 'friendly is { Category: "vehicle" or "naval" or "aircraft", Capacity: > 0 }',
    "own_building": 'friendly?.Category == "building"',
    "enemy": "enemy is not null",
    "enemy_building": 'enemy?.Category == "building"',
    "own_or_neutral_building": '(friendly ?? neutral)?.Category == "building"',
    "visible": "(friendly ?? enemy ?? neutral) is not null",
}
CELL = "subject > 0 && ValidCell(a, b) && fields == 5"
OBJECT = "subject > 0 && a > 0 && subject != a && b == 0 && fields == 5"
SELF = "subject > 0 && a == 0 && b == 0 && fields == 5"
CANDIDATE = {
    "Cell": CELL, "ForceCell": CELL, "Target": OBJECT, "TransportTarget": OBJECT,
    "House": "sdk == 6 && subject == 0 && a == 0 && b == 0 && fields == 5",
    "Unit": SELF, "Building": SELF,
    "WorldCell": "sdk == 6 && subject == 0 && ValidCell(a, b) && fields == 5",
    "WorldTarget": "sdk == 6 && subject == 0 && a > 0 && b == 0 && fields == 5",
    "Product": "subject == 0 && a == 0 && b == 0 && fields == 7 && category is not null && ProductionCategory(category)",
    "Placement": 'subject == 0 && ValidCell(a, b) && (a != 0 || b != 0) && fields == 7 && category is "building" or "defense"',
}
SHAPES = {"House": "house", "Target": "object", "TransportTarget": "object", "Cell": "cell", "ForceCell": "cell",
          "Building": "self", "Unit": "self", "Product": "product", "Placement": "placement",
          "WorldCell": "world_cell", "WorldTarget": "world_target"}
GUARDS = {
    "House": {"own_house"},
    "Cell": {"mobile", "mobile_sample"},
    "ForceCell": {"fire_sample"},
    "Target": {"infantry_capture", "infantry_enemy_building", "infantry_enemy_infantry", "infantry_repair", "fire_enemy", "fire_visible"},
    "TransportTarget": {"mobile_transport", "repair_damaged_vehicle"},
    "WorldCell": {"sample"},
    "WorldTarget": {"visible"},
    "Unit": {"mobile", "transport"},
    "Building": {"damaged_building", "own_building"},
    "Product": {"offer", "queue_active", "queue_paused", "queue_present"},
    "Placement": {"queue_ready"},
}
CHANNEL = {"House": "house", "Product": "product", "Placement": "product", "WorldCell": "world_cell",
           "WorldTarget": "world_target", "SuperWeapon": "superweapon"}
BATCH = {
    "surrender": ('"surrender"', "OrderKey::Surrender"),
    "object": ('$"object:{action.Unit}"', "OrderKey::Object(self.subject)"),
    "target": ('$"object:{action.Target}"', "OrderKey::Object(self.arg1)"),
    "wall": ('$"wall:{action.X}:{action.Y}"', "OrderKey::Wall(self.arg1, self.arg2)"),
    "seat": ('"superweapon"', "OrderKey::SuperWeapon"),
    "category": ('$"production:{action.Category}"', "OrderKey::Production(lane_name(*lane))"),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique(rows, key):
    require(isinstance(rows, list) and rows, f"missing rows for {key}")
    result = {}
    for row in rows:
        require(isinstance(row, dict) and isinstance(row.get(key), str), f"invalid {key}: {row}")
        value = row[key]
        require(value not in result, f"duplicate {key} {value}")
        result[value] = row
    return result


def validate(data, wire):
    require(set(data) == {"schema", "categories", "parameterized", "candidates", "superweapon", "batch", "authorization"}
            and type(data["schema"]) is int and data["schema"] == 1, "invalid actions schema")
    require(data["authorization"] == dict(visibility="current_seat", alias_lifetime="current_tick",
            candidate="current_action_id", parameterized="actor_capabilities", superweapon="superweapons",
            coordinates="message_limits"), "incompatible action authorization")
    require(set(wire) == {"schema", "version", "lane_variants", "kinds", "capabilities_per_actor", "limits", "rows", "tails", "values", "reply"}
            and type(wire["schema"]) is int and wire["schema"] == 1 and type(wire["version"]) is int
            and wire["version"] == 6, "expected VR1 v6")
    require(type(wire["capabilities_per_actor"]) is int and 0 < wire["capabilities_per_actor"] <= 65534,
            "invalid VR1 capability limit")
    require(data["categories"] == ["building", "defense", "infantry", "vehicle", "aircraft", "naval"]
            and wire["lane_variants"] == ["Building", "Defense", "Infantry", "Vehicle", "Aircraft", "Ship"],
            "production lane order is fixed in v6")
    require(data["batch"] == {"actor": "object", "world_target": "target", "world_cell": "wall",
                              "house": "surrender", "superweapon": "seat", "product": "category"}, "incompatible batch keys")
    require(data["superweapon"] == {"name": "superweapon", "targets": ["none", "cell"]},
            "invalid superweapon branch")
    kinds = unique(wire["kinds"], "name")
    unique(wire["kinds"], "variant")
    for name, row in kinds.items():
        require(set(row) == {"name", "variant", "scope"}
                and re.fullmatch(r"[a-z][a-z0-9]*(_[a-z0-9]+)*", name)
                and re.fullmatch(r"[A-Z][A-Za-z0-9]*", row["variant"])
                and isinstance(row["scope"], str) and row["scope"] in {*CANDIDATE, "SuperWeapon"},
                f"invalid VR1 kind {name}")
    candidates = unique(data["candidates"], "name")
    params = unique(data["parameterized"], "name")
    require(set(kinds) == set(candidates) | set(params) | {"superweapon"}
            and kinds["superweapon"]["scope"] == "SuperWeapon", "unresolved action or VR1 binding")
    for name, row in candidates.items():
        require(set(row) <= {"name", "public", "guard"} and kinds[name]["scope"] in CANDIDATE
                and isinstance(row.get("guard"), str) and row["guard"] in GUARDS[kinds[name]["scope"]] and
                ("public" not in row or (name == "force_attack_target" and row["public"] == "force_attack"
                                         and row["public"] in candidates)), f"invalid candidate {name}")
    for name, row in params.items():
        require(set(row) >= {"name", "shape", "actor"} and
                set(row) <= {"name", "shape", "actor", "target", "terrain"}, f"invalid parameter {name}")
        actor, shape = row["actor"], row["shape"]
        require(actor in ("unit", "building") and shape in ("self", "object", "cell", "path")
                and kinds[name]["scope"] == {"self": actor.title(), "object": "TransportTarget" if name == "board" else "Target", "cell": "Cell", "path": "Cell"}[shape],
                f"inconsistent shape for {name}")
        require(("target" in row) == (shape == "object") and
                (shape != "object" or isinstance(row["target"], str) and row["target"] in TARGETS),
                f"invalid target for {name}")
        require((shape != "path" or actor == "unit" and "terrain" in row) and
                ("terrain" not in row or shape in ("cell", "path") and row["terrain"] == "sample_or_map"),
                f"invalid terrain rule for {name}")
    return kinds, candidates, params
