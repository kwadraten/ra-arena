"""Compile ordered VIEW layouts independently of record declaration order."""
from action_model import require
from types_model import upper, snake

NOTICE = "// Generated from protocol/transport/{view,grid}.toml and protocol/types.toml. Do not edit."
BEGIN = "    // BEGIN generated VIEW layout"
END = "    // END generated VIEW layout"


def validate(v, grid, types):
    fixed = dict(schema=1, versions=[1, 2, 3, 4, 5, 6, 7], header="VIEW{version} {payload_bytes}\n", endian="little",
                 integer="i32", optional_integer_null=-2147483648, symbol="u16", symbol_null=0,
                 symbol_order="first_use", symbol_table="u16_count_u16_utf8_bytes", row_count="u16",
                 rows_null=65535, economy_presence="u8", terrain="i32_bytes_grid1")
    dynamic = {"json_only", "unit_state", "layout", "player_flags", "since", "veterancy_since", "fallback", "max_rows"}
    require(set(v) == set(fixed) | dynamic and all(type(v[k]) is type(val) and v[k] == val for k, val in fixed.items()),
            "unsupported VIEW wire encoding")
    require(type(v["max_rows"]) is int and 0 < v["max_rows"] < v["rows_null"], "invalid row cap")
    require(grid == dict(schema=1, header="GRID1 {json_bytes} {grid_bytes}\n", json_omit="terrain",
                         endian="little", bounds=["left", "top", "width", "height"], coordinate="u16",
                         side=512, max_samples=4096, mask="row_major_lsb", payload=["flags", "object", "overlay"],
                         token="u8_length_printable_ascii_nonspace", token_max=23, max_kind=11,
                         flags=dict(kind=15, has_gems=16, gems=32, object=64, overlay=128)), "unsupported GRID1 layout")
    require(v["fallback"] == dict(always=["trace", "disabled", "unencodable_grid", "wire_too_large"],
                                  matchInfo="present", unitState="before_view6", exploredTerrain="present", superweaponTimers="nonempty",
                                  enemySuperweaponTimers="nonempty", enemyProjectiles="nonempty"), "unknown VIEW fallback")
    layouts = v["layout"]
    require(isinstance(layouts, dict) and set(layouts) == set(types) - {"TerrainCell", "OrderResult", "PlacementIndex"}, "missing VIEW layout")
    flags = v["player_flags"]
    require(isinstance(flags, dict) and all(type(b) is int and b in [1 << i for i in range(8)] for b in flags.values())
            and len(set(flags.values())) == len(flags), "invalid player bit flags")
    for name, fields in layouts.items():
        require(isinstance(fields, list) and all(isinstance(n, str) for n in fields)
                and len(fields) == len(set(fields)), f"duplicate field in {name}")
        expected = set(types[name]) - set(v["json_only"].get(name, []))
        if name == "BotPlayer":
            require(set(flags) == {n for n, f in types[name].items() if f["type"] == "bool"}, "incomplete player flags")
            expected = (expected - set(flags)) | {"flags"}
        require(expected == set(fields), f"incomplete or unknown VIEW fields in {name}")
    require(layouts["BotView"][-1] == "terrain" and layouts["BotUnit"][layouts["BotUnit"].index("veterancy")+1:] == v["unit_state"]
            and v["unit_state"] == ["passengerSizeUsed", "mission", "moving", "destinationX", "destinationY", "ammo", "maxAmmo", "reloading", "passengers"],
            "invalid versioned unit fields")
    for table in ["since", "veterancy_since"]:
        require(isinstance(v[table], dict), f"invalid {table}")
        for name, version in v[table].items():
            field = types["BotView"].get(name)
            require(field and type(version) is int and 2 <= version <= (7 if name in ("identityEvents", "productionJobs") else 5) and
                    (field.get("optional") if table == "since" else field["type"] == "BotUnit[]"),
                    f"invalid versioned field {name}")
    require(set(v["since"]) >= {"exploredTerrain", "superweaponTimers"}, "missing version gates")
    require(types["BotView"]["rally"].get("length") == 2, "invalid rally length")


def row(v, types, name):
    cs, cpp = [], []
    for field in v["layout"][name]:
        if field == "flags":
            flags = v["player_flags"]
            bits = " | ".join(f"(row.{upper(k)} ? {b} : 0)" for k, b in flags.items())
            cs.append(f"Byte({bits});")
            cpp += ["const auto flags = little(1);", f"if (flags & ~{sum(flags.values())}u) throw parse_error{{}};"]
            for k, b in flags.items():
                cpp += [f'auto {k} = value(Value::Kind::Bool);', f'{k}.bool_ = (flags & {b}) != 0;',
                        f'set(row, "{k}", std::move({k}));']
            continue
        f = types[name][field]
        if f["type"] == "bool":
            write = f"Byte(row.{upper(field)} switch {{ true => 1, false => 0, null => 2 }});"
            read = "optional_bool()"
        elif f["type"] == "string[]":
            write, read = f"Rows(row.{upper(field)}, Symbol);", "rows([&] { return symbol(); })"
        else:
            require(f["type"] in ("i32", "string"), f"unsupported VIEW scalar {name}.{field}")
            method, read = ("Symbol", "symbol()") if f["type"] == "string" else (
                ("Optional", "integer(true)") if f.get("optional") else ("Int", "integer()"))
            write = f"{method}(row.{upper(field)});"
        gate = "if (veterancy) " if field == "veterancy" else ""
        if name == "BotUnit" and field in v["unit_state"]:
            gate = "if (unitState) "
        cs.append(gate + write)
        cpp.append(gate + f'set(row, "{field}", {read});')
    arg = ", bool veterancy, bool unitState" if name == "BotUnit" else ""
    return ([f"    private void Write{name}({name} row{arg})", "    {", *["        " + s for s in cs], "    }", ""],
            [f'    Value read_{snake(name)}({"bool veterancy, bool unitState" if arg else ""}) {{',
             "        auto row = value(Value::Kind::Object);", *["        " + s for s in cpp],
             "        return row;", "    }"])


def body(v, types):
    cs, cpp = [], []
    for n in v["layout"]["BotView"]:
        field = types["BotView"][n]
        t = field["type"]
        prop = f"view.{upper(n)}"
        left, right = [], []
        if n == "terrain":
            left = ["Int(terrain.Length);", "_body.Write(terrain);"]
            right = ["const auto bytes = little(4);", "if (bytes < 8 || remaining_.size() != bytes) throw parse_error{};",
                     "grid_decoder::unpack(view, remaining_, grid);"]
        elif t == "i32":
            left = [f"Int({prop});"]
            right = [f'set(view, "{n}", integer());']
        elif t == "i32[]":
            left = [f"Int({prop}[{i}]);" for i in range(field["length"])]
            right = [f"auto {n} = value(Value::Kind::Array);", *[f"{n}.arr_.push_back(integer());"] * field["length"],
                     f'set(view, "{n}", std::move({n}));']
        elif t == "Economy":
            left = [f"Byte({prop} is null ? 0 : 1);", f"if ({prop} is {{ }} eco) WriteEconomy(eco);"]
            right = ["const auto economy = little(1);", "if (economy > 1) throw parse_error{};",
                     f'if (economy) set(view, "{n}", read_economy());']
        else:
            require(t.endswith("[]") and t[:-2] in types, f"unhandled VIEW field {n}")
            name = t[:-2]
            arg = ""
            write = f"Write{name}"
            if name == "BotUnit":
                since = v["veterancy_since"].get(n)
                arg = f"version >= {since}" if since else "false"
                arg += ", version >= 6" if n == "units" else ", version >= 7" if n == "buildings" else ", false"
                write = f"row => WriteBotUnit(row, {arg})"
            left = [f"Rows({prop}, {write});"]
            right = [f'set(view, "{n}", rows([&] {{ return read_{snake(name)}({arg}); }}));']
        if n in v["since"]:
            gate = f'if (version >= {v["since"][n]}) '
            require(len(left) == len(right) == 1, f"cannot gate multi-column field {n}")
            left[0] = gate + left[0]
            right[0] = gate + right[0]
        cs.extend(left)
        cpp.extend(right)
    return cs, cpp


def generate(v, grid, types, header):
    validate(v, grid, types)
    constants = {"Side": grid["side"], "MaxSamples": grid["max_samples"], "TokenMax": grid["token_max"],
                 "MaxKind": grid["max_kind"], **{upper(k.replace("has_gems", "hasGems")): val
                                                for k, val in grid["flags"].items()}}
    cs = [NOTICE, "using System.Buffers;", "", "namespace RaArena;", "", "internal static partial class TerrainBitmap", "{"]
    cs.extend(f"    private const int {n} = {val};" for n, val in constants.items())
    cs += ["}", "", "internal sealed partial class BinaryBotView", "{"]
    first, last = "    // BEGIN generated GRID constants", "    // END generated GRID constants"
    require(header.count(first) == header.count(last) == 1 and header.index(first) < header.index(last),
            "missing GRID constants region")
    block = [first, "    " + NOTICE]
    block.extend(f"    static constexpr int {n} = {val};" for n, val in constants.items())
    header = header.split(first)[0] + "\n".join([*block, last]) + header.split(last)[1]
    cpp = [BEGIN, "    " + NOTICE]
    for name in v["layout"]:
        if name == "BotView":
            continue
        left, right = row(v, types, name)
        cs.extend(left)
        cpp.extend(right)
    left, right = body(v, types)
    cs += ["    internal static bool RequiresJson(BotView view) =>",
           "        view.MatchInfo is not null || view.OrderResults is not null || view.Placeable is not null || view.TerrainStatus is not null || view.Obstacles is not null ||",
           "        view.Terrain.Any(c => " + " || ".join("c." + upper(n) + " is not null" for n in v["json_only"]["TerrainCell"]) + ") ||",
           "        view.Units.Concat(view.Buildings).Concat(view.Enemies).Concat(view.NeutralBuildings).Concat(view.Allies ?? []).Any(u => " + " || ".join("u." + upper(n) + " is not null" for n in v["json_only"]["BotUnit"]) + ");", "",
           "    internal static bool Supports(BotView view, int version) =>",
           "        (version >= 7 || view.IdentityEvents is null && view.ProductionJobs is null && !view.Buildings.Any(u => u.Passengers is not null)) &&",
           "        (version >= 6 || !view.Units.Any(u => " +
           " || ".join("u." + upper(n) + " is not null" for n in v["unit_state"]) + ")) &&",
           f'        (view.ExploredTerrain is null || version >= {v["since"]["exploredTerrain"]}) &&',
           f'        (view.EnemyProjectiles is not {{ Length: > 0 }} || version >= {v["since"]["enemyProjectiles"]}) &&',
           f'        (view.EnemySuperweaponTimers is not {{ Length: > 0 }} || version >= {v["since"]["enemySuperweaponTimers"]}) &&',
           f'        (view.SuperweaponTimers is not {{ Length: > 0 }} || version >= {v["since"]["superweaponTimers"]});', "",
           "    private void WriteBody(BotView view, byte[] terrain, int version)", "    {",
           *["        " + s for s in left], "    }", "}", ""]
    cpp += ["    Value decode(TerrainGrid* grid, int version) {",
            "        const auto count = little(2);", "        if (count > remaining_.size() / 2) throw parse_error{};",
            "        symbols_.reserve(count);",
            "        for (std::uint32_t i = 0; i < count; ++i) symbols_.push_back(take(little(2)));",
            "        auto view = value(Value::Kind::Object);", *["        " + s for s in right],
            "        return view;", "    }", f'    static constexpr unsigned max_rows = {v["max_rows"]};', END]
    require(header.count(BEGIN) == header.count(END) == 1 and header.index(BEGIN) < header.index(END),
            "missing or ambiguous VIEW layout region")
    return "\n".join(cs), header.split(BEGIN)[0] + "\n".join(cpp) + header.split(END)[1]
