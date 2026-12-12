"""Generate the parameterized action tables. Requires Python 3.11+."""
import argparse
from pathlib import Path
import re
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
HOST = ROOT / "engines/vera/host/src"
NOTICE = "// Generated from protocol/actions.toml by tools/protocol-codegen/generate.py. Do not edit."
BEGIN = "// BEGIN generated parameterized requests"
END = "// END generated parameterized requests"
ARGS = {
    "self": ("", ""),
    "cell": (", int x, int y", ' + ":" + std::to_string(x) + ":" + std::to_string(y)'),
    "object": (", std::string_view target", ' + ":" + std::string(target)'),
}


def actions(data, host):
    if set(data) != {"schema", "parameterized"} or type(data["schema"]) is not int or data["schema"] != 1:
        raise ValueError("expected schema 1 and parameterized")
    rows = data["parameterized"]
    if not isinstance(rows, list) or not rows:
        raise ValueError("empty or invalid action list")
    # Until ordinary candidates migrate, verify references against the host's Kind declarations.
    kinds = {name: (kind, scope) for kind, name, scope in re.findall(
        r'^\s*(\w+): "(\w+)" => (\w+),', host, re.M)}
    seen = set()
    result = []
    for row in rows:
        if not isinstance(row, dict) or set(row) != {"name", "actor", "shape"}:
            raise ValueError(f"invalid action row {row!r}")
        name, actor, shape = row["name"], row["actor"], row["shape"]
        if not isinstance(name, str) or name not in kinds or name == "superweapon":
            raise ValueError(f"unknown or reserved kind {name!r}")
        kind, scope = kinds[name]
        if kind in seen or not re.fullmatch(r"[a-z][a-z0-9]*(_[a-z0-9]+)*", name):
            raise ValueError(f"duplicate or invalid identifier {name}")
        seen.add(kind)
        if actor not in ("unit", "building") or shape not in ("self", "cell", "object"):
            raise ValueError(f"invalid actor or shape for {name}")
        if scope != {"self": actor.title(), "cell": "Cell", "object": "Target"}[shape]:
            raise ValueError(f"{name} conflicts with host scope {scope}")
        result.append((name, kind, actor, shape))
    return result


def generate(rows, header):
    cs = [NOTICE, "#nullable enable", "namespace RaArena;", "", "internal static partial class BotProtocol", "{",
          "    internal static string? ParameterShape(string kind) => kind switch", "    {"]
    rust = [NOTICE, "impl Kind {"]
    cpp = [BEGIN, NOTICE, "namespace request {"]
    for name, _, _, shape in rows:
        cs.append(f'        "{name}" => "{shape}",')
        args, tail = ARGS[shape]
        cpp.extend([f"inline std::string {name}(int tick, std::string_view actor{args}) {{",
                    f'    return "r:" + std::to_string(tick) + ":{name}:" + std::string(actor){tail};', "}"])
    buildings = " or ".join(f'"{n}"' for n, _, a, _ in rows if a == "building")
    predicate = "kind is " + buildings if buildings else "false"
    cs.extend(["        _ => null,", "    };", "",
               f"    internal static bool BuildingParameter(string kind) => {predicate};", "}", ""])
    for label, actor in [("PARAMETERIZED", None), ("BUILDING_PARAMETERS", "building")]:
        rust.append(f"    pub const {label}: &[Self] = &[")
        rust.extend(f"        Self::{k}," for _, k, a, _ in rows if actor is None or a == actor)
        rust.append("    ];")
    rust.extend(["}", ""])
    if header.count(BEGIN) != 1 or header.count(END) != 1 or header.index(BEGIN) >= header.index(END):
        raise ValueError("missing or ambiguous generated region in SDK")
    cpp.extend(["}  // namespace request", END])
    return ("\n".join(cs), "\n".join(rust),
            header.split(BEGIN)[0] + "\n".join(cpp) + header.split(END)[1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail on stale outputs without writing")
    args = parser.parse_args()
    sdk = ROOT / "examples/cpp-sdk/ra_arena_bot.hpp"
    paths = [ROOT / "dotnet/Arena/BotProtocol.g.cs", HOST / "parameterized.gen.rs", sdk]
    data = tomllib.loads((ROOT / "protocol/actions.toml").read_text(encoding="utf-8"))
    rows = actions(data, (HOST / "actions.rs").read_text(encoding="utf-8"))
    stale = False
    for path, content in zip(paths, generate(rows, sdk.read_text(encoding="utf-8")), strict=True):
        if not path.exists() or path.read_text(encoding="utf-8") != content:
            stale = True
            print(path.relative_to(ROOT))
            if not args.check:
                path.write_text(content, encoding="utf-8", newline="\n")
    return int(args.check and stale)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError) as exc:
        sys.exit(str(exc))
