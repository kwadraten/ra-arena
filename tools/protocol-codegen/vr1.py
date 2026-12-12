"""Generate the VR1 row formats and list patterns, keeping engine state checks local."""
import json
import re

from action_model import require

BUDGETS = "own terrain contact production order target transport place force_cell ally".split()
NAMES = set("unit own economy terrain remove production ally explored span enemy neutral player action capabilities request timer".split())
NOTICE = "// VR1 fields generated from protocol/transport/vr1.toml. Do not edit marked fields."
RS = {"production": {"category": "name", "queued": "count"}, "span": {"x": "start"},
      "terrain": {"kind": "row"}, "capabilities": {"id": ""}}
CS = {"own": {"max": "maxHp"}, "ally": {"health": "hp"}, "timer": {"code": "timerCode"},
      "player": {key: "p" + key.title() for key in ("name", "country", "kind", "state", "own")},
      "capabilities": {"names": "raw"}}


def validate(wire):
    limits, rows, tails, values = (wire[k] for k in ("limits", "rows", "tails", "values"))
    require(all(type(v) is dict for v in (limits, rows, tails, values)), "expected VR1 tables")
    require(limits.keys() == {"bytes", *BUDGETS} and
            all(type(n) is int and 0 < n <= 2**31 - 1 for n in limits.values()), "invalid VR1 limits")
    require(rows.keys() == NAMES and tails.keys() == {"own", "contact", "terrain", "product"}
            and values.keys() == {"shape", "timer"}, "unknown VR1 row, tail or enum")
    for group in (rows, tails, values):
        for key, words in group.items():
            require(type(words) is list and words and all(type(w) is str and re.fullmatch("[a-zA-Z_]+", w)
                    for w in words), f"invalid VR1 tokens for {key}")
            fields = words[1:] if group is rows else words
            require(len(set(fields)) == len(fields), f"duplicate VR1 field in {key}")
    tags = [r[0] for r in rows.values()]
    require(all(len(t) == 1 for t in tags) and len(set(tags + ["v", "s"])) == len(tags) + 2,
            "invalid or duplicate VR1 tag")
    require(rows["enemy"][1:] == rows["neutral"][1:] and tails["terrain"] == ["marks"]
            and rows["action"][1:] == ["kind", "id", "a", "b"] and tails["product"] == ["ty", "category"],
            "incompatible VR1 contact, terrain or order layout")
    # Runtime code binds these locals and accepts only the current extension grammar.
    require(tails["own"] == ["mode", "cargo", "garrison", "veterancy"]
            and tails["contact"] == ["garrison", "owner_field"], "unknown VR1 row extension")
    return limits, rows, tails, values


def replace_marked(source, pattern, outputs):
    require(source.count(NOTICE) == 1, "missing VR1 generation notice")
    seen = {}

    def replace(match):
        key = match[2]
        require(key in outputs, f"unknown VR1 marker {key}")
        seen[key] = seen.get(key, 0) + 1
        return match[1] + outputs[key]

    result = re.sub(pattern, replace, source)
    for key in outputs:
        expected = 2 if key == "terrain" and "controlled" in outputs else 1
        require(seen.get(key) == expected, f"missing or duplicated VR1 marker {key}")
    return result


def generate(wire, rust, cs):
    limits, rows, tails, values = validate(wire)

    def row(name):
        tag, *fields = rows[name]
        if name == "enemy":
            tag = "{row}"
        parts = ["{" + RS.get(name, {}).get(f, f) + "}" for f in fields]
        # The terrain memory already holds kind and the negotiated suffix.
        suffix = tails.get("contact" if name == "enemy" else name, []) if name != "terrain" else []
        return "\t".join([tag, *parts]) + "".join("{" + f + "}" for f in suffix) + "\n"

    formats = {name: row(name) for name in rows if name not in ("unit", "neutral")}
    formats["controlled"] = row("own") + row("unit")
    formats["product"] = row("action")[:-1] + "".join("\t{" + f + "}" for f in tails["product"]) + "\n"
    formats["header"] = "VR1\t{frame}\t{phase}\t{ack}\nv\t" + str(wire["version"]) + "\n"
    rust = replace_marked(rust, r'(/\* VR1:(\w+) \*/ )"[^"\n]*"',
                          {k: json.dumps(v) for k, v in formats.items()})
    rust = replace_marked(rust, r"(/\* tag:(\w+) \*/ )'[^'\n]*'",
                          {k: repr(rows[k][0]) for k in ("enemy", "neutral")})
    rust = replace_marked(rust, r"(/\* limits:(\w+) \*/ )[^;\n]+",
                          {"bytes": str(limits["bytes"]), "caps": str([limits[k] for k in BUDGETS])})

    def either(options):
        return " or ".join(map(json.dumps, options))

    def pattern(name):
        tag, *fields = rows[name]
        parts = [either([tag, rows["neutral"][0]]) if name == "enemy" else json.dumps(tag)]
        if name == "action":
            return f"[{parts[0]}, ..]"
        for field in fields:
            enum = {("request", "shape"): "shape", ("timer", "state"): "timer"}.get((name, field))
            parts.append(either(values[enum]) if enum else "var " + CS.get(name, {}).get(field, field))
        extra = {"own": "tail", "terrain": "extra", "enemy": "more"}.get(name)
        if extra:
            parts.append(".. var " + extra)
        return "[" + ", ".join(parts) + "]"

    cs = replace_marked(cs, r"(/\* VR1:(\w+) \*/ )\[[^\]\n]*\]",
                        {k: pattern(k) for k in rows if k != "neutral"})
    cs = replace_marked(cs, r'(/\* tag:(\w+) \*/ )"[^"\n]*"', {"neutral": json.dumps(rows["neutral"][0])})
    constants = ["", "internal static class Vr1Limits", "{"]
    for key in ["bytes", *BUDGETS]:
        name = key.title().replace("_", "")
        constants.append(f"    internal const int {name} = {limits[key]};")
    return rust, cs, "\n".join([*constants, "}", ""])
