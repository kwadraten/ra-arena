"""Join the vendored ABI, Arena profile and public observation model."""
import re
import tomllib

from action_model import require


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
    require(rules.keys() == fields["PublicTypeRule"].keys(), "unmapped type rule")
    rules = dict(sorted(rules.items()))
    rules["stockPrerequisitesMet"] = ["prerequisites_met"]
    objectives = {key: ["objective_" + caps(key).lower()] for key in fields["Objective"]}
    objectives["objectiveState"] = info.pop("objectiveState")
    knowledge = {"exploredTerrain": ["get:Revealed", "get:LandType", "known_land", "survey_water"],
                 "terrain": ["cell_sample"]}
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
                and rule.get("reference") in ("global", "object", "cell", "type", "house")
                and rule.get("access") in (None, "seat_reference", "class_string_id", "own_only",
                    "current_handle", "quantized_percent", "base_credits", "known_static_kind", "explored_not_current_sight",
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
    candidates = {row["name"] for row in actions["candidates"]}
    requests = {row["name"] for row in actions["parameterized"]}
    for name, rule in spec["orders"].items():
        require(isinstance(rule, dict) and rule, f"missing order mapping {name}")
        if name == "TakeProduct":
            require(rule.get("automatic") is True and len(rule) == 1, "invalid product collection")
            continue
        require(set(rule) <= {"candidate", "request", "strategic"}
                and ("candidate" in rule or "request" in rule), f"invalid order {name}")
        for key, value in rule.items():
            require(isinstance(value, str) and value in (candidates if key == "candidate" else requests),
                    f"unknown order binding {name}.{key}")
    require(len({table["orders"][k] for k in spec["orders"]}) == len(spec["orders"]),
            "duplicate active order number")
    rust.append("// Generated from protocol/wasm/arena.toml. Do not edit.")
    obj = [f"PROP_{caps(n)}" for n, rule in properties.items() if rule["reference"] == "object"]
    rust.extend(["pub fn object_filter(id: i32) -> bool {", "    matches!(id, " + " | ".join(obj) + ")", "}"])
    for label in ("candidate", "request", "strategic"):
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
            if rule is None:
                rows[name] = dict(status=inactive[group])
            elif group == "properties":
                rows[name] = dict(status="filter_only" if name == "Placeable" else "read", **rule)
            elif group == "orders":
                rows[name] = dict(status="automatic" if name == "TakeProduct" else "conditional", **rule)
            else:
                rows[name] = dict(status="enabled", binding=rule)
        support[group] = rows
    name_source = {"STRING": "seat_public", "TECHNO_TYPE": "seat_public", "PROPERTY": "abi",
                   "ACTION_KIND": "abi", "NOTIFY": "module_section", "MODULE_ACTION": "module_section"}
    require(name_source.keys() <= table["name_kinds"].keys(), "missing upstream name kinds")
    support["name_kinds"] = {name: dict(status=name_source.get(name, "unsupported"))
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
