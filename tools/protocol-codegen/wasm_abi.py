"""Read VERA20K's canonical tables. Fail closed when the upstream shape changes."""
import match_cache
import moon_bindings
import wasm_support
import package_cpp
import json
import re
import tomllib


def one(pattern, text):
    match = re.search(pattern, text, re.S)
    if not match:
        raise ValueError(f"unrecognized VERA20K ABI: {pattern}")
    return match[1]


def number(source, name):
    value = one(rf"\bconst {name}: \w+ = ([\d_]+(?: << \d+)?);", source)
    n, *shift = map(int, value.split(" << "))
    return n << (shift[0] if shift else 0)


def caps(name):
    name = name.replace(".", "_")
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).upper()


def collect(base):
    root = base / "third_party/vera20k"
    read = lambda path: (root / path).read_text(encoding="utf-8")
    abi = read("crates/wasm-ext/abi/src/lib.rs")
    state = read("src/sim/ext_state/mod.rs")
    host = read("src/sim/ext_modules/mod.rs")
    commands = read("src/sim/ext_modules/orders.rs")
    loader = read("crates/wasm-ext/src/module.rs")
    policy = tomllib.loads((base / "protocol/profiles/wasm.toml").read_text(encoding="utf-8"))
    identity = (base / "engines/vera/live-replay/src/engine.rs").read_text(encoding="utf-8")
    source_match = re.search(
        r'pub const IDENTITY: &str =\s*"(vera=[\d.]+ upstream=[0-9a-f]{40} patch=[\w.-]+)"',
        identity,
        re.S,
    )
    if not source_match and re.search(r'\bpub const IDENTITY: &str =\s*BASELINE\b', identity):
        source = one(r'const BASELINE: &str =\s*"(vera=[\d.]+ upstream=[0-9a-f]{40} patch=[\w.-]+)"', identity)
    elif source_match:
        source = source_match[1]
    else:
        raise ValueError(r'unrecognized VERA20K ABI: pub const IDENTITY: &str =\s*"(vera=[\d.]+ upstream=[0-9a-f]{40} patch=[\w.-]+)"')
    source = dict(part.split("=") for part in source.split())
    if set(policy) != {"imports", "properties", "orders", "scopes", "callbacks", "worker_ops", "page_capacity",
                       "room_strings", "type_strings", "cell_strings", "objective_strings", "super_strings", "visual_strings"}:
        raise ValueError("unknown or missing WASM profile section")
    imports = re.findall(r'\(\s*"(\w+)",\s*"([^"]+)",?\s*\)', one(r"pub const IMPORTS: .*?= &\[(.*?)\];", abi))
    if len(dict(imports)) != len(imports):
        raise ValueError("duplicate WASM import")
    imports = dict(imports)
    props = re.findall(r'"([^"]+)"', re.sub(r"//[^\n]*", "", one(r"pub const PROPERTIES: .*?= &\[(.*?)\];", abi)))
    status_rows = re.findall(r"(\w+) = (\d+)", one(r"pub enum Status \{(.*?)\}", abi))
    status = {name: int(n) for name, n in status_rows}
    if not status or len(status_rows) != len(status) or len(set(status.values())) != len(status):
        raise ValueError("invalid WASM status table")
    order = {name: int(n) for n, name in re.findall(r"\((\d+), [^\n]+?=> C::(\w+)", commands)}
    # The command decoder has no arm for the reserved EjectBunker record.
    reserved = int(one(r"// (\d+) EjectBunker and unknown commands", commands))
    if reserved in order.values() or "EjectBunker" in order:
        raise ValueError("review EjectBunker command support")
    order["EjectBunker"] = reserved
    scopes = {name: int(n) for name, n in re.findall(r"const SCOPE_(\w+): i32 = (\d+);", abi)}
    kinds = {name: int(n) for name, n in re.findall(r"EntityCategory::(\w+) => (\d+)", one(r"fn category_value.*?\{(.*?)\n\}", host))}
    callbacks = re.findall(r'Self::\w+ => "(\w+)"', one(r"impl Export \{.*?fn name\(.*?match self \{(.*?)\}", abi))
    for key, names in dict(imports=imports, properties=props, orders=order, scopes=scopes, callbacks=callbacks).items():
        if (not names or not isinstance(policy[key], list) or not all(isinstance(n, str) for n in policy[key])
                or set(policy[key]) - set(names) or len(names) != len(set(names))
                or len(policy[key]) != len(set(policy[key]))):
            raise ValueError(f"upstream {key} changed, review the WASM profile")
    if "Payload::StartSection" not in loader or not kinds:
        raise ValueError("review module loader and object categories")
    query = one(r"impl Query \{(.*?)pub fn scan_cost", abi)
    layout = one(r"impl Order \{(.*?)pub trait SimHost", abi)

    def fields(text):
        rows = re.findall(r"(\w+)(?: = |: )le_i(32|64)\(header, (\d+)\)", text)
        result = {}
        for name, width, offset in rows:
            wide = name in {"cell", "type_ref", "owner", "viewpoint", "after", "target", "value"}
            if name in result or width != ("64" if wide else "32"):
                raise ValueError(f"review duplicate field or changed ABI width for {name}")
            result[name] = int(offset)
        return result

    if "Self::HEADER + count * 8" not in layout or ".map(|unit| le_i64(unit, 0))" not in layout:
        raise ValueError("review WASM order actor layout")
    offsets = {"query": fields(query), "order": fields(layout)}
    if offsets["query"] != dict(scope=0, area=4, cell=8, radius=16, height=20, type_ref=24, owner=32, viewpoint=40, after=48, clause_count=56) or offsets["order"] != dict(kind=0, count=4, target=8, value=16):
        raise ValueError(f"review changed query or order layouts: {offsets}")
    if not all(check in abi for check in ("(subject, op, scope, reserved) = (bytes[0], bytes[1], bytes[2], bytes[3])",
                                            "(0, 0) if property_name(prop).is_some() => ClauseSubject::Property(prop)",
                                            "le_i32(header, 60) != 0", "let prop = le_i32(bytes, 4);", "value: le_i64(bytes, 8)",
                                            "0 => Self::Eq", "2 if radius >= 0 && height >= 0 => Area::Rect")):
        raise ValueError("review filter clause and rectangle ABI")
    offsets["clause"] = dict(subject=0, op=1, scope=2, property=4, value=8)
    module = one(r'SIM_IMPORT_MODULE: &str = "(.*?)"', abi)
    limits = dict(file_bytes=number(read("src/skirmish_launch/bot_files.rs"), "MAX_BOT_BYTES"),
                  memory_bytes=number(one(r"pub const BOT: Self = Self \{(.*?)\}", abi).replace("memory_bytes:", "const MEMORY: usize =").replace(",", ";"), "MEMORY"),
                  frame_ops=number(state, "BOT_FRAME_BUDGET"), max_units=number(layout, "MAX_UNITS"),
                  max_clauses=number(query, "MAX_CLAUSES"), max_scan=number(abi, "MAX_SCAN"))
    refs = {key: number(state, "REF_"+key) << number(state, "REF_KIND_SHIFT") for key in ("GLOBAL", "CELL", "TYPE")}
    factories = re.findall(r'"(\w+)"', one(r"pub const FACTORY_KINDS: .*?= \[(.*?)\];", abi))
    if len(factories) != 6 or "Infantry" not in factories:
        raise ValueError("review factory kinds")
    names = {key: number(abi, "NAME_"+key) for key in ("STRING", "TECHNO_TYPE", "PROPERTY", "SUPER_WEAPON", "COUNTRY")}
    all_names = {k: int(v) for k, v in re.findall(r"pub const NAME_(\w+): i32 = (\d+);",
                 abi + read("crates/wasm-ext/abi/src/triggers.rs")) if k != "KINDS"}
    names.update({k: all_names[k] for k in ("ACTION_KIND", "NOTIFY", "MODULE_ACTION")})
    if len(set(all_names.values())) != len(all_names):
        raise ValueError("duplicate WASM name ID")
    tables = {key: number(abi, "TABLE_"+key) for key in ("ACTION", "PROPERTY", "NAME_KIND", "SCOPE")}
    refs["SUPER"] = number(state, "SUPER_REF_BIT")
    refs["COUNTRY_TYPE"] = refs["TYPE"] | (names["COUNTRY"] << 32)
    refs["SUPER_TYPE"] = refs["TYPE"] | (names["SUPER_WEAPON"] << 32)
    refs["HOUSE"] = number(state, "HOUSE_REF_BIT")
    sizes = {"query": number(query, "HEADER"), "clause": number(query, "CLAUSE"), "order": number(layout, "HEADER")}
    if sizes != {"query": 64, "clause": 16, "order": 24}:
        raise ValueError("review changed ABI sizes")
    bridge = read("crates/wasm-ext/src/host.rs")
    result = one(r"let write_result = \|g: &mut dyn Guest, count: usize, next: i64\| \{(.*?)write\(g, res, &bytes\)", bridge)
    sizes["find_result"] = int(one(r"let mut bytes = \[0u8; (\d+)\];", result))
    if ("bytes[..4].copy_from_slice(&(count as i32).to_le_bytes());" not in result
            or "write(g, count_out, &(total as i32).to_le_bytes())" not in bridge
            or "write(g, len_out, &(name.len() as i32).to_le_bytes())" not in bridge):
        raise ValueError("review WASM result lengths")
    offsets["find_result"] = dict(count=0, next=int(one(r"bytes\[(\d+)\.\.\].copy_from_slice\(&next.to_le_bytes\(\)\)", result)))
    relation = {key: number(read("src/sim/ext_modules/props.rs"), "RELATION_"+key)
                for key in ("SELF", "ALLY", "ENEMY", "NEUTRAL")}
    return dict(relations=relation, source=source, module=module, name_kinds=all_names, tables=tables, imports=imports, properties=dict(zip(props, range(len(props)))),
                callbacks=callbacks, status=status, orders=order, scopes=scopes, categories=kinds,
                limits=limits, offsets=offsets, sizes=sizes, refs=refs, factories=dict(zip(factories, range(len(factories)))), names=names, allowed=policy)


def room_accessors(base, slots, rust, moon, extension):
    model = tomllib.loads((base / "protocol/types.toml").read_text(encoding="utf-8"))["types"]
    fields = {name: {row["name"]: row for row in item["fields"]} for name, item in model.items()}
    if not slots or any(type(n) is not int or not extension["objective_deadline_string"] + 64 <= n < 4998 for n in slots.values()):
        raise ValueError("invalid room string slot")
    if len(set(slots.values())) != len(slots) or min(slots.values()) <= max(
            extension["objective_deadline_string"] + 10 + len(extension["stock_types"]),
            2 + 2 * extension["max_types"]):
        raise ValueError("overlapping public string slots")
    for group in ("initialOptions", "currentOptions"):
        if not all(f"{group}.{key}" in slots for key in fields["GameOptions"]):
            raise ValueError("unmapped room option")
    rust.append("pub fn room_strings(info: &crate::model::MatchInfo, out: &mut std::collections::BTreeMap<i32, String>) {")
    for path, slot in slots.items():
        kind = "MatchInfo"
        for part in path.split("."):
            if part not in fields.get(kind, {}):
                raise ValueError(f"unknown room field {path}")
            field = fields[kind][part]
            kind = field["type"]
        value = "info." + ".".join(caps(p).lower() for p in path.split("."))
        fn = caps(path.replace("Options.", "_")).lower()
        prefix = f"ra-arena/match-info-v1/{path}/"
        expr = "v" if field.get("optional") else value
        if field.get("optional"):
            rust.append(f"    if let Some(v) = {value} {{")
        indent = "        " if field.get("optional") else "    "
        rust.append(f'{indent}out.insert({slot}, format!("{prefix}{{}}", {expr}));')
        if field.get("optional"):
            rust.append("    }")
        if kind == "string":
            moon.append(f'pub fn {fn}() -> Bytes? {{ named_bytes({slot}, b"{prefix}") }}')
            moon.append(f'pub fn {fn}_is(value : Bytes) -> Bool {{ has_public_string(b"{prefix}" + value) }}')
        elif kind == "bool":
            moon.extend([f"pub fn {fn}() -> Bool? {{",
                         f'  if has_public_string(b"{prefix}true") {{ return Some(true) }}',
                         f'  if has_public_string(b"{prefix}false") {{ return Some(false) }}',
                         "  None", "}"])
        elif kind == "i32":
            moon.append(f'pub fn {fn}() -> Int? {{ room_number({slot}, b"{prefix}") }}')
        else:
            raise ValueError(f"unsupported room field {path}")
    rust.append("}")


def objective_accessors(base, layout, room, rust, moon):
    model = tomllib.loads((base / "protocol/types.toml").read_text(encoding="utf-8"))["types"]
    fields = model["Objective"]["fields"]
    start, stride, count = (layout.get(k) for k in ("base", "stride", "entries"))
    if (start, stride, count) != (4400, 8, 9) or any(start <= v < start + stride * count for v in room.values()):
        raise ValueError("overlapping objective slots")
    offsets = {k: v for k, v in layout.items() if k not in ("base", "stride", "entries")}
    if set(offsets) != {f["name"] for f in fields} or len(set(offsets.values())) != len(fields) or any(
            type(v) is not int or not 0 <= v < stride for v in offsets.values()):
        raise ValueError("review objective ABI")
    rust.extend(["pub fn objective_strings(info: &crate::model::MatchInfo, out: &mut std::collections::BTreeMap<i32, String>) {",
                 "    for (i, row) in info.objectives.iter().enumerate() {",
                 f"        let slot = {start} + i as i32 * {stride};"])
    for field in fields:
        name = field["name"]
        offset = offsets[name]
        ident = caps(name).lower()
        prefix = f"ra-arena/objective-v1/{{i}}/{name}/"
        value = f"row.{ident}"
        optional = field.get("optional")
        if optional:
            rust.append(f"        if let Some(v) = &{value} {{")
        indent = "            " if optional else "        "
        expr = "v" if optional else value
        rust.append(f'{indent}out.insert(slot + {offset}, format!("{prefix}{{}}", {expr}));')
        if optional:
            rust.append("        }")
        typ, func = {"i32": ("Int", "room_number"), "string": ("Bytes", "named_bytes")}[field["type"]]
        moon.extend([f"pub fn objective_{ident}(index : Int) -> {typ}? {{",
                     f'  guard index >= 0 && index < {count} && has_public_string(b"ra-arena/match-info-v1/objectives/available") else {{ return None }}',
                     f'  {func}({start + offset} + index * {stride}, b"ra-arena/objective-v1/" + Bytes::make(1, (48 + index).to_byte()) + b"/{name}/")',
                     "}"])
    rust.extend(["    }", "}"])


def rule_accessors(base, slots, rust, moon):
    model = tomllib.loads((base / "protocol/types.toml").read_text(encoding="utf-8"))
    fields = {row["name"]: row["type"] for row in model["types"]["PublicTypeRule"]["fields"]}
    if slots != dict(base=1000000, stride=128, buildFrames=0, buildLimit=1, techLevel=2,
                     prerequisites=3, factories=68, capabilities=77, speedType=94, movementZone=95, adjacent=96,
                     baseProvider=97, landCosts=98, foundation=111):
        raise ValueError("review type string ranges")
    for name, slot in slots.items():
        label = "RULE_" + caps(name)
        rust.append(f"pub const {label}: i32 = {slot};")
        moon.append(f"pub const {label} : Int = {slot}")
        if name in ("base", "stride"):
            continue
        fn = caps(name).lower()
        if fields[name] == "i32[]":
            moon.append(f'pub fn rule_{fn}_count(code : Bytes) -> Int? {{ rule_number(code, {label}) }}')
            moon.append(f'pub fn rule_{fn}_at(code : Bytes, index : Int) -> Int? {{ rule_integer_at(code, {label}, index) }}')
        elif fields[name] in ("i32", "bool"):
            moon.append(f'pub fn rule_{fn}(code : Bytes) -> Int? {{ rule_number(code, {label}) }}')
        elif fields[name] == "string[]":
            moon.append(f'pub fn rule_{fn}_count(code : Bytes) -> Int? {{ rule_number(code, {label}) }}')
            moon.append(f'pub fn rule_{fn}_at(code : Bytes, index : Int) -> Bytes? {{ rule_element(code, {label}, index) }}')
        else:
            raise ValueError("unsupported type rule accessor")


def outputs(base):
    table = collect(base)
    moon_bindings.validate(table)
    allowed = table["allowed"]
    banner = "// Generated from VERA20K wasm-ext and protocol/profiles/wasm.toml. Do not edit."
    messages = tomllib.loads((base / "protocol/messages.toml").read_text(encoding="utf-8"))
    extension = messages["match_info"]
    framing = messages["observation_chunks"]
    rust = [banner, f'pub const MAX_PUBLIC_TYPES: usize = {extension["max_types"]};',
            f'pub const MATCH_CAPABILITY: &str = "{extension["capability"]}";']
    rust.extend([f'pub const PROTOCOL_VERSION: u32 = {messages["version"]};',
                 f'pub const BOOT: &[u8] = b"{messages["boot"]}";',
                 f'pub const OBS_PREFIX: &str = "{framing["header"].split()[0]} ";',
                 f'pub const PART_PREFIX: &str = "{framing["part"].split()[0]} ";',
                 f'pub const CHUNK_CAPABILITY: &str = "{framing["capability"]}";',
                 f'pub const OBSERVATION_BYTES: usize = {messages["limits"]["observation_bytes"]};',
                 f'pub const PART_BYTES: usize = {framing["chunk_bytes"]};'])
    rust.append(f'pub const MAX_DECISION_ORDERS: i32 = {messages["limits"]["max_orders"]};')
    rust.append(f'pub const STOCK_TYPES: &[&str] = &{json.dumps(extension["stock_types"])};')
    deadline = extension["objective_deadline_string"]
    rust.append(f"pub const OBJECTIVE_DEADLINE_STRING: i32 = {deadline};")
    moon = [banner, f"pub const OBJECTIVE_DEADLINE_STRING : Int = {deadline}"]
    for name, value in table["limits"].items():
        rust.append(f"pub const {name.upper()}: u64 = {value};")
    for name in ("imports", "callbacks", "properties"):
        rust.append(f'pub const {name.upper()}: &[&str] = &{json.dumps(allowed[name])};')
    for group, prefix in [("relations", "RELATION"), ("tables", "TABLE"), ("factories", "FACTORY"), ("names", "NAME"), ("refs", "REF"), ("orders", "CMD"), ("properties", "PROP"), ("categories", "CATEGORY"), ("status", "STATUS"), ("scopes", "SCOPE")]:
        for name, value in table[group].items():
            if group in allowed and name not in allowed[group]:
                continue
            key = f"{prefix}_{caps(name)}"
            wide = group in ("refs", "categories", "relations")
            rust.append(f'pub const {key}: {"i64" if wide else "i32"} = {value};')
            moon.append(f'pub const {key} : {"Int64" if wide else "Int"} = {value}{"L" if wide else ""}')
    # Use named properties, so a changed upstream layout cannot silently
    # move a field into a different factory category.
    rust += ["pub enum FactoryField { Type, Progress, Ready, Queued }",
             "pub fn factory_field(id: i32) -> Option<(&'static str, FactoryField)> {",
             "    match id {"]
    for kind in table["factories"]:
        for field in ("Type", "Progress", "Ready", "Queued"):
            prop = f"Factory.{kind}.{field}"
            if prop not in allowed["properties"]:
                raise ValueError(f"missing factory field {prop}")
            rust.append(f'        PROP_{caps(prop)} => Some(("{kind.lower()}", FactoryField::{field})),')
    rust += ["        _ => None,", "    }", "}"]
    for name in moon_bindings.SIGNATURES:
        sig = table["imports"][name]
        args = one(r"^\((.*?)\)", sig)
        params = []
        borrowed = []
        for index, arg in enumerate(args.split(", ") if args else []):
            param = "a" + str(index)
            kind = arg.split(": ")[-1]
            if kind == "ptr":
                borrowed.append(param)
                typ = "Bytes" if name == "log" or name == "lookup" and index == 1 or name == "name_of" and index == 2 else "FixedArray[Int64]"
                if name == "random" or (name == "get_many" and index in (2, 5)):
                    typ = "FixedArray[Int]"
            else:
                typ = {"len": "Int", "i32": "Int", "i64": "Int64"}[kind]
            params.append(f"{param} : {typ}")
        if borrowed:
            moon.extend(["#unsafe_skip_stub_check", f'#borrow({", ".join(borrowed)})'])
        if name != "log" and not sig.endswith((" -> status", " -> i32")):
            raise ValueError(sig)
        moon.append(f'extern "wasm" fn raw_{name}({", ".join(params)}) -> {"Unit" if name == "log" else "Int"} = "{table["module"]}" "{name}"')
    public = {k: table[k] for k in ("limits", "offsets", "sizes", "relations", "tables", "refs", "names", "factories", "status", "categories")}
    ops = allowed.get("worker_ops", {})
    if (set(ops) != {"standalone", "arena"} or any(type(n) is not int for n in ops.values())
            or not table["limits"]["frame_ops"] < ops["standalone"] < ops["arena"] < 2**63):
        raise ValueError("invalid worker operation limits")
    public["worker_ops"] = ops
    for profile, value in ops.items():
        rust.append(f"pub const {profile.upper()}_OPS: u64 = {value};")
    public["match_info"] = extension
    public["match_delivery"] = messages["match_delivery"]
    model = tomllib.loads((base / "protocol/types.toml").read_text(encoding="utf-8"))
    public["units"] = model["units"]
    public["states"] = model["states"]
    public["type_strings"] = allowed.get("type_strings", {})
    cells = public["cell_strings"] = allowed["cell_strings"]
    if (cells != dict(base=100000, side=512, stride=3, explored=16, visible=32, gems=64)
            or cells["base"] + cells["side"]**2 * cells["stride"] > public["type_strings"]["base"]):
        raise ValueError("review cell string layout")
    for name, value in cells.items():
        rust.append(f"pub const GRID_{caps(name)}: i32 = {value};")
        moon.append(f"pub const GRID_{caps(name)} : Int = {value}")
    rule_accessors(base, public["type_strings"], rust, moon)
    public["visual_strings"] = allowed["visual_strings"]
    if public["visual_strings"] != dict(projectile=1000200000, timer=1000210000, receipt=1000220000, deck=1000300000,
            site=1000600000, deckZone=1000900000, survey=1001200000, obstacle=1001200001, foundation=1100000000):
        raise ValueError("review visible sample ranges")
    for key, value in public["visual_strings"].items():
        rust.append(f"pub const VISUAL_{key.upper()}: i32 = {value};")
        moon.append(f"pub const VISUAL_{key.upper()} : Int = {value}")
    public["super_strings"] = allowed["super_strings"]
    if public["super_strings"] != dict(base=1000000000, stride=2):
        raise ValueError("review superweapon string range")
    for key, value in public["super_strings"].items():
        rust.append(f"pub const SUPER_{key.upper()}: i32 = {value};")
        moon.append(f"pub const SUPER_{key.upper()} : Int = {value}")
    public["room_strings"] = allowed.get("room_strings", {})
    room_accessors(base, public["room_strings"], rust, moon, extension)
    public["objective_strings"] = allowed["objective_strings"]
    objective_accessors(base, public["objective_strings"], public["room_strings"], rust, moon)
    rust.append(match_cache.NOTICE)
    rust.append(match_cache.rust(extension, public["objective_strings"]["entries"]))
    public["profile"] = dict(language="moonbit", module=table["module"], callbacks=allowed["callbacks"],
                             target="wasm", experimental=True, page_capacity=allowed["page_capacity"])
    grid = tomllib.loads((base / "protocol/transport/grid.toml").read_text(encoding="utf-8"))
    for group in ("imports", "properties", "orders", "scopes"):
        public[group] = {key: table[group][key] for key in allowed[group]}
    sdk = moon_bindings.render(base, table, grid)
    # Derive argument positions from the engine decoder. Reserved commands
    # never receive a constructor. Keep the original SDK helpers as aliases.
    commands = (base / "third_party/vera20k/src/sim/ext_modules/orders.rs").read_text(encoding="utf-8")
    shapes = {}
    for codes, target, value, units in re.findall(
            r"([\d |]+) => \(T::(\w+), V::(\w+), (true|false)\)", commands):
        for code in codes.split("|"):
            shapes[int(code)] = (target, value, units == "true")
    if set(shapes) != set(public["orders"].values()):
        raise ValueError("review upstream order shapes")
    for name, code in public["orders"].items():
        target, value, units = shapes[code]
        fn = caps(name).lower()
        if fn in ("deploy_mcv", "move"):
            continue
        if fn == "guard":
            fn = "guard_target"
        args = ["house : Int64"]
        values = []
        for param, include in [("actor", units), ("target", target != "None"), ("value", value != "None")]:
            if include:
                args.append(param + " : Int64")
            values.append(param if include else "0L")
        sdk += (f"\n/// Target {target}, value {value}.\n"
                f"pub fn {fn}({', '.join(args)}) -> Bool {{\n"
                f"  order(house, CMD_{caps(name)}, {', '.join(values)}) == STATUS_OK\n}}\n")
    bindings, public["queries"] = wasm_support.compile_support(base, table, model, caps, rust, [*moon, sdk])
    public["support"] = {group: [dict(name=name, **row) for name, row in items.items()]
                         for group, items in bindings.items()}
    definition = "\n".join(line for group, data in public.items() for line in package_cpp.table(group, data))
    if tomllib.loads(definition) != public:
        raise ValueError("MoonBit definition round trip failed")
    return {
        base / "examples/moonbit-sdk/arena.toml": definition,
        base / "protocol/generated/wasm-abi.json": json.dumps(table, indent=2) + "\n",
        base / "protocol/generated/rust/wasm.rs": "\n".join(rust) + "\n",
        base / "examples/moonbit-sdk/sdk.mbt": sdk,
        base / "examples/moonbit-sdk/abi.mbt": "\n".join(moon) + "\n",
    }


def package(root, folder):
    sdk = root / "examples/moonbit-sdk"
    files = {name: sdk / name for name in ("moon.mod", "moon.pkg", "abi.mbt", "sdk.mbt", "arena.toml",
                                          "rules/moon.pkg", "rules/bot.mbt",
                                          "minimal/moon.pkg", "minimal/bot.mbt", "opening/moon.pkg", "opening/bot.mbt", "bot.json", "README.md")}
    files["observation.json"] = root / "tests/protocol/moon-opening.json"
    files["defense.json"] = root / "tests/protocol/defense.json"
    files["modes.json"] = root / "tests/protocol/modes.json"
    files["expected.json"] = root / "tests/protocol/moon-expected.json"
    package_cpp.write_package(folder, files)
