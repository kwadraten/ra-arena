"""Generate the VR1 row formats and list patterns, keeping engine state checks local."""
import json
import re

from action_model import SHAPES, require

BUDGETS = "own terrain contact production order target transport place force_cell ally".split()
NAMES = set("unit own economy terrain remove production sites survey ally explored span enemy neutral player action capabilities request timer projectile publicTimer".split())
NOTICE = "// VR1 fields generated from protocol/transport/vr1.toml. Do not edit marked fields."
RS = {"production": {"category": "name", "queued": "count"}, "span": {"x": "start"},
      "terrain": {"kind": "row"}, "capabilities": {"id": ""}}
CS = {"sites": {"row": "rowSites"}, "own": {"max": "maxHp"}, "ally": {"health": "hp"}, "timer": {"code": "timerCode"},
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
    require(tails["own"] == ["mode", "cargo", "garrison", "transport", "state", "combat", "veterancy"]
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


REPLY = r"""
fn parse_reply(line: &str, seat: usize) -> Result<Reply> {
    if line
        .strip_prefix("@WAIT@ ")
        .is_some_and(|s| s == seat.to_string())
    {
        return Ok(Reply::Wait);
    }
    let (prefix, payload) = line.split_once('\t').unwrap_or((line, ""));
    let mut header = prefix.split(' ');
    let batch = match header.next() {
        Some("@ORDER@") => false,
        Some("@BATCH@") => true,
        _ => bail!("expected WAIT, ORDER or BATCH for seat {seat}"),
    };
    if header
        .next()
        .and_then(|s| parse_unsigned(s, MAX_SEATS as u64 - 1))
        != Some(seat as u64)
    {
        bail!("unexpected seat {seat}");
    }
    let seq = header
        .next()
        .and_then(|s| parse_unsigned(s, WIRE_MAX))
        .filter(|&seq| seq != 0)
        .ok_or_else(|| anyhow::anyhow!("invalid order sequence"))?;
    ensure!(
        header.next().is_none(),
        "unexpected trailing reply header fields"
    );
    if batch {
        let mut orders = Vec::new();
        for body in payload.split(@SEP@) {
            ensure!(orders.len() < MAX_ORDERS_PER_STEP, "oversized order batch");
            orders
                .push(parse_order(body).ok_or_else(|| anyhow::anyhow!("invalid order in batch"))?);
        }
        return Ok(Reply::Batch { seq, orders });
    }
    Ok(Reply::Order {
        seq,
        order: parse_order(payload),
    })
}

fn parse_order(payload: &str) -> Option<Order> {
    let mut fields = payload.split('\t');
    let kind = Kind::from_name(fields.next()?)?;
@READ@
    let valid = match kind.scope() {
@RULES@
    };
    if !valid {
        return None;
    }
    let product = if matches!(kind.scope(), Scope::Product | Scope::Placement) {
        let ty = fields.next().filter(|s| type_token(s))?;
        let name = fields.next()?;
        let lane = LANES.into_iter().find(|&lane| lane_name(lane) == name)?;
        Some((ty.into(), lane))
    } else {
        None
    };
    let superweapon = if kind.scope() == Scope::SuperWeapon {
        Some(fields.next().filter(|s| type_token(s))?.to_owned())
    } else {
        None
    };
    let mut waypoints = Vec::new();
    if kind.path() {
        while let Some(field) = fields.next() {
            if waypoints.len() + 1 >= MAX_PATH_POINTS {
                return None;
            }
            let point = (parse_unsigned(field, @COORD@)? as u16,
                         parse_unsigned(fields.next()?, @COORD@)? as u16);
            if point == (arg1 as u16, arg2 as u16) || waypoints.contains(&point) {
                return None;
            }
            waypoints.push(point);
        }
        if waypoints.is_empty() {
            return None;
        }
    }
    fields.next().is_none().then_some(Order {
        waypoints,
        kind,
        subject,
        arg1,
        arg2,
        product,
        superweapon,
    })
}
"""


def replies(wire, limits):
    spec = wire["reply"]
    require(type(spec) is dict and set(spec) == {"input_bytes", "commands", "fields", "product_tail",
                                                  "special_tail", "separator", "max_path_points"}
            and type(spec["max_path_points"]) is int and 2 <= spec["max_path_points"] <= 6
            and type(spec["input_bytes"]) is int and 1 <= spec["input_bytes"] <= 2**31 - 1
            and spec["commands"] == ["WAIT", "ORDER", "BATCH"] and spec["separator"] == "\t\t"
            and spec["fields"] == ["kind", "subject", "arg1", "arg2"]
            and spec["product_tail"] == ["type", "category"] and spec["special_tail"] == ["type"],
            "invalid VR1 reply grammar")
    wait, single, batch = spec["commands"]
    sep = json.dumps(spec["separator"])
    text = r"\t".join("{order." + key.title() + "}" for key in spec["fields"])
    cs = ["", "internal static class Vr1Orders", "{",
          f'    internal static string Wait(int seat) => $"{wait} {{seat}}";',
          "    internal static string Reply(int version, int seat, int seq, string[] fields) =>",
          f'        FormattableString.Invariant($"{{(version == 6 ? "{batch}" : "{single}")}} {{seat}} {{seq}}\\t") +',
          f'        string.Join({sep}, fields);', "",
          "    internal static string Encode(NativeOrder order)", "    {",
          f'        var text = FormattableString.Invariant($"{text}");']
    for field in spec["product_tail"]:
        prop = "order." + field.title()
        cs.append(f'        if ({prop} is not null) text += $"\\t{{{prop}}}";')
    cs += ['        if (order.Waypoints is { } points)',
           '            foreach (var (x, y) in points) text += FormattableString.Invariant($"\\t{x}\\t{y}");',
           "        return text;", "    }", "}", ""]

    cells = " && ".join(f'{k} <= {limits["coordinate_max"]}' for k in ("arg1", "arg2"))
    gates = {
        "cell": "subject != 0 && " + cells,
        "object": "subject != 0 && arg1 != 0 && subject != arg1 && arg2 == 0",
        "self": "subject != 0 && arg1 == 0 && arg2 == 0",
        "product": "subject == 0 && arg1 == 0 && arg2 == 0",
        "placement": "subject == 0 && (arg1, arg2) != (0, 0) && " + cells,
        "house": "subject == 0 && arg1 == 0 && arg2 == 0",
        "world_cell": "subject == 0 && " + cells,
        "world_target": "subject == 0 && arg1 != 0 && arg2 == 0",
    }
    shapes = {**SHAPES, "SuperWeapon": "world_cell"}
    require({k["scope"] for k in wire["kinds"]} == shapes.keys(), "missing VR1 reply scope")
    rules = []
    for shape, gate in gates.items():
        scopes = " | ".join(f"Scope::{k}" for k, v in shapes.items() if v == shape)
        rules.append(f"        {scopes} => {gate},")
    read = "\n".join(f"    let {k} = parse_unsigned(fields.next()?, WIRE_MAX)?;" for k in spec["fields"][1:])
    rust = ("// Generated from protocol/transport/vr1.toml and protocol/messages.toml. Do not edit.\n"
            f'pub const MAX_ORDERS_PER_STEP: usize = {limits["max_orders"]};\n'
            f'pub const MAX_PATH_POINTS: usize = {spec["max_path_points"]};\n'
            f'const INPUT_CAP: u64 = {spec["input_bytes"]};\n')
    rust += (REPLY.replace("@WAIT@", wait).replace("@ORDER@", single).replace("@BATCH@", batch)
             .replace("@COORD@", str(limits["coordinate_max"]))
             .replace("@SEP@", sep).replace("@READ@", read).replace("@RULES@", "\n".join(rules)))
    return "\n".join(cs), rust


def reference(wire, actions):
    rows = wire["rows"]
    lines = [f'# RA Arena 内部 VR1 v{wire["version"]} 速查',
             "", "由 [VR1 定义](../transport/vr1.toml)和[动作定义](../actions.toml)生成。请勿手改。",
             "", "字段按制表符分隔。扩展列按协商结果发送。语义和适用条件见[主机说明](../../docs/vera-protocol.md)。",
             "", "## 观测", "", "| 行 | 固定字段 | 扩展 |", "| --- | --- | --- |"]
    for name, (tag, *fields) in rows.items():
        extra = {"enemy": "contact", "neutral": "contact", "action": "product"}.get(name, name)
        tail = wire["tails"].get(extra, [])
        lines.append(f'| `{tag}` | {" ".join(fields) or "—"} | {" ".join(tail) or "—"} |')
    lines.extend(["", "## 每席观测上限", "", "| 预算 | 上限 |", "| --- | ---: |"])
    for key, limit in wire["limits"].items():
        lines.append(f"| `{key}` | {limit} |")
    lines.extend(["", "## 控制器回复", "",
                  f'单行最多 {wire["reply"]["input_bytes"]} 字节。指令主体按 `{" ".join(wire["reply"]["fields"])}` 排列，需要时追加扩展。',
                  "", "| 内部名称 | 授权来源 | 参数形状 | 扩展 |", "| --- | --- | --- | --- |"])
    candidates = {c["name"] for c in actions["candidates"]}
    params = {p["name"] for p in actions["parameterized"]}
    for kind in wire["kinds"]:
        name, scope = kind["name"], kind["scope"]
        sources = [tag for tag, names in (("action", candidates), ("capabilities", params),
                                          ("request", {"superweapon"})) if name in names]
        require(sources, f"missing authorization source for {name}")
        tags = " / ".join(f'`{rows[key][0]}`' for key in sources)
        shape = SHAPES.get(scope, "special")
        suffix = "product_tail" if shape in ("placement", "product") else "special_tail" if shape == "special" else None
        tail = " ".join(wire["reply"][suffix]) if suffix else "—"
        if any(p["name"] == name and p["shape"] == "path" for p in actions["parameterized"]):
            tail = f'追加 1–{wire["reply"]["max_path_points"] - 1} 组 x y'
        lines.append(f"| `{name}` | {tags} | `{shape}` | {tail} |")
    return "\n".join(lines) + "\n"
