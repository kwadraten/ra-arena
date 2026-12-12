"""Validate the logical model and render declarations for the four bindings."""
import re

from action_model import require, unique

NOTICE = "// Generated from protocol/types.toml by tools/protocol-codegen/generate.py. Do not edit."
SCALARS = {
    "cs": {"i32": "int", "bool": "bool", "string": "string"},
    "cpp": {"i32": "std::int32_t", "bool": "bool", "string": "std::string"},
    "rust": {"i32": "i32", "bool": "bool", "string": "String"},
    "moon": {"i32": "Int", "bool": "Bool", "string": "String"},
}
ARRAY = {"cs": "{}[]", "cpp": "std::vector<{}>", "rust": "Vec<{}>", "moon": "Array[{}]"}
OPTION = {"cs": "{}?", "cpp": "std::optional<{}>", "rust": "Option<{}>", "moon": "{}?"}


def upper(name):
    return name[0].upper() + name[1:]


def snake(name):
    name = re.sub(r"([A-Z])", r"_\1", name).lower().lstrip("_")
    return name + "_" if name in {"type", "object", "match", "ref", "self", "mod", "fn", "struct"} else name


UNITS = dict(frame="logic_frame", decision="decision_index", cell="rx_ry_cell",
             credit="integer_credit", power="integer_power", percent="integer_0_to_100",
             unit="item_count", bale="harvester_bale", order="order_count")


STATE_FIELDS = {("PublicTypeRule", "access"): "access", ("MatchInfo", "rulesState"): "rules_state",
                ("MatchInfo", "objectiveState"): "objective_state", ("Objective", "status"): "objective_status"}


def fields_for(model):
    require(set(model) == {"schema", "types", "root", "optional_encoding", "unknown_fields",
                           "match_info_version", "units", "states", "default_scope", "optional_absence"}
            and type(model["match_info_version"]) is int and model["units"] == UNITS
            and model["default_scope"] == "model_construction"
            and model["optional_absence"] == "unknown_unless_specified"
            and type(model["schema"]) is int and model["schema"] == 1 and model["root"] == "BotView"
            and model["optional_encoding"] == "omit_null" and model["unknown_fields"] == "ignore",
            "invalid logical schema")
    states = model["states"]
    require(isinstance(states, dict) and set(states) == set(STATE_FIELDS.values())
            and states["objective_status"] == ["active", "unknown"], "invalid public states")
    types = model["types"]
    require(isinstance(types, dict) and "BotView" in types, "missing BotView")
    ordered, active = {}, set()

    def visit(name):
        if name in ordered:
            return
        require(name in types and name not in active and re.fullmatch("[A-Z][a-zA-Z0-9]*", name),
                f"unknown, recursive or invalid type {name}")
        active.add(name)
        row = types[name]
        require(isinstance(row, dict) and set(row) == {"fields"}, f"invalid record {name}")
        fields = unique(row["fields"], "name")
        defaults = False
        names = set()
        for n, f in fields.items():
            require(re.fullmatch("[a-z][a-zA-Z0-9]*", n) and snake(n) not in names and upper(n) != name,
                    f"invalid or colliding field {name}.{n}")
            names.add(snake(n))
            require(set(f) <= {"name", "type", "optional", "default", "length", "unit", "states"}
                    and type(f.get("optional", False)) is bool and isinstance(f.get("type"), str),
                    f"invalid field {name}.{n}")
            t = f["type"].removesuffix("[]")
            if t not in SCALARS["cs"]:
                visit(t)
            if "length" in f:
                require(f["type"].endswith("[]") and type(f["length"]) is int and f["length"] > 0,
                        f"bad length on {n}")
            state = STATE_FIELDS.get((name, n))
            require(f.get("states") == state and (not state or f["type"] == "string"),
                    f"bad state reference on {name}.{n}")
            if "unit" in f:
                require(t == "i32" and isinstance(f["unit"], str) and f["unit"] in model["units"],
                        f"bad unit on {n}")
            if "default" in f:
                defaults = True
                value = f["default"]
                require((value == "null" and f.get("optional")) or
                        (f["type"] == "i32" and type(value) is int and -(2**31) <= value < 2**31),
                        f"bad constructor default on {n}")
            else:
                require(not defaults, f"non-trailing default in {name}")
        ordered[name] = fields
        active.remove(name)

    visit(model["root"])
    require(len(ordered) == len(types), "unreachable observation type")
    return ordered


def typename(f, lang):
    base = f["type"].removesuffix("[]")
    t = SCALARS[lang].get(base, base)
    if base != f["type"]:
        t = ARRAY[lang].format(t)
    if f.get("optional"):
        t = OPTION[lang].format(t)
    return t


def declarations(types, lang):
    lines = [NOTICE]
    if lang == "cs":
        lines += ["#nullable enable", "namespace RaArena;", ""]
    if lang == "cpp":
        lines += ["namespace model {"]
    for name, fields in types.items():
        if lang == "cs":
            args = [f'    {typename(f, lang)} {upper(n)}' + (f' = {f["default"]}' if "default" in f else "")
                    for n, f in fields.items()]
            lines += [f"internal sealed record {name}(", ",\n".join(args) + ");", ""]
        elif lang == "cpp":
            lines += [f"struct {name} {{"]
            for n, f in fields.items():
                default = f.get("default")
                value = default if type(default) is int else ""
                lines.append(f"    {typename(f, lang)} {snake(n)}{{{value}}};")
            lines += ["};", ""]
        elif lang == "rust":
            lines += ["#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]",
                      f"pub struct {name} {{"]
            for n, f in fields.items():
                omit = ', skip_serializing_if = "Option::is_none"' if f.get("optional") else ""
                lines += [f'    #[serde(rename = "{n}"{omit})]', f"    pub {snake(n)}: {typename(f, lang)},"]
            lines += ["}", ""]
        else:
            lines += ["///|", f"pub(all) struct {name} {{"]
            lines.extend(f"  {snake(n)} : {typename(f, lang)}" for n, f in fields.items())
            lines += ["}", ""]
    if lang == "cpp":
        lines += ["}  // namespace model"]
    if lang in ("rust", "moon"):
        for record, fields in types.items():
            for key, field in fields.items():
                if type(field.get("default")) is int:
                    label = f"DEFAULT_{snake(record)}_{snake(key)}".upper()
                    value = field["default"]
                    if lang == "rust":
                        lines.extend(["#[allow(dead_code)]", f"pub const {label}: i32 = {value};"])
                    else:
                        lines.extend(["///|", f"pub const {label} : Int = {value}"])
    return "\n".join(lines)
