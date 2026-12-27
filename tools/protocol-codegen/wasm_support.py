"""Join the vendored ABI, Arena profile and public observation model."""
import re
import tomllib

from action_model import require


def unavailable_reason(group, name):
    if group == "orders":
        return "no_upstream_command_spec"
    if group == "imports":
        if name in {"rules_get", "rules_set", "ini_register"}:
            return "no_rules_phase"
        if name in {"var_get", "var_set"}:
            return "no_scenario_variable_access"
        if name == "send_notify":
            return "no_client_channel"
        return "outside_player_order_api"
    if group == "callbacks":
        return {"on_rules": "no_rules_phase", "on_events": "no_event_stream",
                "on_decide": "decision_uses_on_frame", "on_message": "no_client_channel"}[name]
    if group == "properties":
        if name in {"Health", "Strength"}:
            return "public_health_bar_only"
        if name in {"X", "Y", "Z"}:
            return "cell_precision_only"
        if name in {"Buildable", "Engage", "LowPower"}:
            return "no_exact_public_predicate"
    return "not_in_seat_projection"


def load(base, name):
    return tomllib.loads((base / "protocol" / name).read_text(encoding="utf-8"))


def query_map(profile, fields, caps):
    info, options = {}, {}
    for path in profile["room_strings"]:
        fn = caps(path.replace("Options.", "_")).lower()
        group = options if path.startswith(("initialOptions.", "currentOptions.")) else info
        group[path] = [fn]
    info["role"] = ["role"]
    for group, record in [("mode", "GameModeInfo"), ("map", "MapInfo")]:
        for name, field in fields[record].items():
            if not field.get("optional") or group == "mode":
                require(f"{group}.{name}" in info, f"unmapped match field {group}.{name}")
    require({"revision", "effectiveFrame", "competitorSeats", "rulesState", "objectiveState"} <= info.keys(),
            "incomplete room fields")
    require("mode.modeClass" in info, "missing game mode class")
    info["mode.modeClass"].append("game_mode_class")
    rules = {"code": ["technology"], "price": ["get:Cost"], "power": ["get:Power"],
             "access": ["tech_allowed"], "startingUnit": ["starting_unit"]}
    for name in profile["type_strings"].keys() - {"base", "stride"}:
        fn = "rule_" + caps(name).lower()
        rules[name] = [fn + "_count", fn + "_at"] if fields["PublicTypeRule"][name]["type"].endswith("[]") else [fn]
    for name in ['speed', 'sight', 'primaryDamage', 'primaryRange', 'primaryRof', 'secondaryDamage', 'secondaryRange', 'secondaryRof']:
        rules[name] = ["get:" + name.capitalize()] if name in ("speed", "sight") else [
            "get:" + ("PrimaryWeapon" if name.startswith("primary") else "SecondaryWeapon"),
            "get:" + ("ROF" if name.endswith("Rof") else "Range" if name.endswith("Range") else "Damage")]
    require(rules.keys() == fields["PublicTypeRule"].keys(), "unmapped type rule")
    rules = dict(sorted(rules.items()))
    rules["stockPrerequisitesMet"] = ["prerequisites_met"]
    objectives = {key: ["objective_" + caps(key).lower()] for key in fields["Objective"]}
    objectives["objectiveState"] = info.pop("objectiveState")
    knowledge = {"exploredTerrain": ["get:Revealed", "get:LandType", "known_land", "survey_water"],
                 "terrain": ["cell_sample", "bridge_deck", "deck_zone", "site_flags", "slope", "build_blocked"],
                 "terrainStatus": ["terrain_status"], "obstacles": ["obstacle_at"]}
    return dict(match_info=info, match_options=options, rules_type=rules, objectives_current=objectives,
                map_knowledge=knowledge)


def compile_support(base, table, model, caps, rust, moon):
    profile = table["allowed"]
    spec = load(base, "wasm/arena.toml")
    actions = load(base, "actions.toml")
    fields = {k: {f["name"]: f for f in v["fields"]} for k, v in model["types"].items()}
    groups = ("imports", "callbacks", "properties", "orders", "scopes")
    require(set(spec) == {*groups, "schema", "factory"} and type(spec["schema"]) is int
            and spec["schema"] == 1 and all(isinstance(spec[k], dict) for k in (*groups, "factory")),
            "invalid WASM bindings")
    require(set(spec["factory"]) == {"Type", "Progress", "Ready", "Queued"}, "missing factory fields")
    properties = spec["properties"]
    for category in table["factories"]:
        require(category.lower() in actions["categories"], f"unknown factory category {category}")
        for field, paths in spec["factory"].items():
            require(isinstance(paths, list), "invalid production sources")
            key = f"Factory.{category}.{field}"
            require(key not in properties, f"duplicate generated property {key}")
            properties[key] = dict(reference="house", source=["Production.category", *paths],
                                   access="queue_total" if field == "Queued" else "current_product")
    for group in groups:
        require(set(spec[group]) == set(profile[group]), f"WASM {group} differs from worker bindings")
    for group in ("imports", "callbacks", "scopes"):
        for value in spec[group].values():
            require(isinstance(value, str) and re.fullmatch("[a-z_]+", value), f"invalid {group} binding")
    require(spec["callbacks"] == {"vera_init": "optional_first_snapshot",
                                  "on_scenario_start": "optional_first_snapshot",
                                  "on_frame": "required_each_decision"}, "invalid worker lifecycle")
    for name, rule in properties.items():
        require(isinstance(rule, dict) and set(rule) <= {"reference", "source", "access"}
                and rule.get("reference") in ("global", "object", "cell", "type", "house", "super", "weapon")
                and rule.get("access") in (None, "seat_reference", "class_string_id", "own_only",
                    "public_roster", "seat_filter", "current_handle", "quantized_percent", "base_credits", "fully_charged_only", "known_static_kind", "explored_not_current_sight",
                    "positive_place_filter_only", "queue_total", "current_product")
                and isinstance(rule.get("source"), list) and rule["source"], f"bad property {name}")
        for path in rule["source"]:
            require(isinstance(path, str), "invalid property source")
            record, _, field = path.partition(".")
            require(path == "BotView" or field in fields.get(record, {}), f"unknown property source {path}")
    require(properties.get("HealthPercent") == dict(reference="object", source=["BotUnit.health"],
                                                     access="quantized_percent")
            and fields["BotUnit"].get("health", {}).get("unit") == "percent",
            "invalid public health semantics")
    require(properties["GameMode"]["source"] == ["GameModeInfo.modeClass"]
            and properties["GameMode"].get("access") == "class_string_id"
            and properties["Placeable"].get("access") == "positive_place_filter_only",
            "invalid mode or placement semantics")
    candidates = {row["name"]: row.get("public", row["name"]) for row in actions["candidates"]}
    alternatives = {}
    requests = {row["name"] for row in actions["parameterized"]}
    requests.add(actions["superweapon"]["name"])
    require(set(table["orders"]) - set(spec["orders"]) == {"GuardArea", "EjectBunker"}
            and table["orders"]["Guard"] == table["orders"]["GuardArea"], "review unbound WASM orders")
    for name, rule in spec["orders"].items():
        require(isinstance(rule, dict) and rule, f"missing order mapping {name}")
        if name == "TakeProduct":
            require(rule.get("automatic") is True and len(rule) == 1, "invalid product collection")
            continue
        require(set(rule) <= {"candidate", "request", "strategic", "cell", "object", "resume", "alternatives"}
                and ("candidate" in rule or "request" in rule), f"invalid order {name}")
        for key, value in rule.items():
            if key == "alternatives":
                require(isinstance(value, list) and value and "candidate" in rule and
                        all(isinstance(v, str) and v in candidates for v in value),
                        f"invalid candidate alternatives {name}")
                alternatives[name] = [candidates[v] for v in value]
                continue
            require(isinstance(value, str) and value in (candidates if key in ("candidate", "resume") else requests),
                    f"unknown order binding {name}.{key}")
    require(len({table["orders"][k] for k in spec["orders"]}) == len(spec["orders"]),
            "duplicate active order number")
    rust.append("// Generated from protocol/wasm/arena.toml. Do not edit.")
    rust.extend(["pub fn supports_kind(table: i32, id: i32) -> bool {", "    match table {"])
    for kind, names in [("PROPERTY", ["PROP_"+caps(p) for p in profile["properties"]]),
                        ("SCOPE", ["SCOPE_"+s for s in profile["scopes"]]),
                        ("NAME_KIND", ["NAME_"+n for n in table["names"]])]:
        rust.append(f"        TABLE_{kind} => matches!(id, " + " | ".join(names) + "),")
    rust.extend(["        _ => false,", "    }", "}"])
    obj = [f"PROP_{caps(n)}" for n, rule in properties.items() if rule["reference"] == "object"]
    rust.extend(["pub fn object_filter(id: i32) -> bool {", "    matches!(id, " + " | ".join(obj) + ")", "}"])
    rust.extend(["pub fn alternate_candidate(id: i32, kind: &str) -> bool {", "    match id {"])
    for name, kinds in alternatives.items():
        options = " | ".join(f'"{k}"' for k in kinds)
        rust.append(f"        CMD_{caps(name)} => matches!(kind, {options}),")
    rust.extend(["        _ => false,", "    }", "}"])
    for label in ("candidate", "request", "strategic", "cell", "object", "resume"):
        rust.extend([f"pub fn {label}_kind(id: i32) -> Option<&'static str> {{", "    match id {"])
        for name, rule in spec["orders"].items():
            if label in rule:
                rust.append(f'        CMD_{caps(name)} => Some("{rule[label]}"),')
        rust.extend(["        _ => None,", "    }", "}"])

    inactive = {"imports": "blocked", "callbacks": "not_called", "properties": "unsupported",
                "orders": "refused", "scopes": "unsupported"}
    support = {}
    for group in groups:
        rows = {}
        for name in table[group]:
            rule = spec[group].get(name)
            if group == "orders" and name == "GuardArea":
                rows[name] = dict(status="alias", alias="Guard", request="guard_cell")
            elif rule is None:
                rows[name] = dict(status=inactive[group], reason=unavailable_reason(group, name))
            elif group == "properties":
                rows[name] = dict(status="filter_only" if name == "Placeable" or rule.get("access") == "seat_filter" else "read", **rule)
            elif group == "orders":
                rows[name] = dict(status="automatic" if name == "TakeProduct" else "conditional", **rule)
            else:
                rows[name] = dict(status="enabled", binding=rule)
        support[group] = rows
    name_source = {"COUNTRY": "public_roster", "SUPER_WEAPON": "own_grants", "STRING": "seat_public", "TECHNO_TYPE": "seat_public", "PROPERTY": "abi",
                   "ACTION_KIND": "abi", "NOTIFY": "module_section", "MODULE_ACTION": "module_section"}
    require(name_source.keys() <= table["name_kinds"].keys(), "missing upstream name kinds")
    support["name_kinds"] = {name: dict(status=name_source[name]) if name in name_source else
                                    dict(status="unsupported", reason=unavailable_reason("name_kinds", name))
                             for name in table["name_kinds"]}
    table["support"] = support
    queries = query_map(profile, fields, caps)
    text = "\n".join(moon)
    for query in queries.values():
        for names in query.values():
            for name in names:
                if name.startswith("get:"):
                    require(name[4:] in properties, f"unknown query property {name}")
                else:
                    require(f"pub fn {name}(" in text, f"missing MoonBit query {name}")
    table["queries"] = queries
    admitted = {g: {n: support[g][n] for n in profile[g]} for g in groups}
    admitted["name_kinds"] = {n: support["name_kinds"][n] for n in table["names"]}
    return admitted, queries
