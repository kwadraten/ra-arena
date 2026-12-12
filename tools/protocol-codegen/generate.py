"""Generate the Arena action tables. Requires Python 3.11+."""
import argparse
from pathlib import Path
import sys
import tomllib

from action_model import validate
from render_actions import csharp, rust

ROOT = Path(__file__).resolve().parents[2]
HOST = ROOT / "engines/vera/host/src"
NOTICE = "// Generated from protocol/actions.toml and protocol/transport/vr1.toml by tools/protocol-codegen/generate.py. Do not edit."
BEGIN = "// BEGIN generated parameterized requests"
END = "// END generated parameterized requests"
ARGS = {
    "self": ("", ""),
    "cell": (", int x, int y", ' + ":" + std::to_string(x) + ":" + std::to_string(y)'),
    "object": (", std::string_view target", ' + ":" + std::string(target)'),
}


def generate(data, wire, header):
    kinds, candidates, params = validate(data, wire)
    cs = [NOTICE, *csharp(data, wire, kinds, candidates, params)]
    rs = [NOTICE, *rust(data, wire, kinds, params)]
    cpp = [BEGIN, NOTICE, "namespace request {"]
    for name, row in params.items():
        args, tail = ARGS[row["shape"]]
        cpp.extend([f"inline std::string {name}(int tick, std::string_view actor{args}) {{",
                    f'    return "r:" + std::to_string(tick) + ":{name}:" + std::string(actor){tail};', "}"])
    for mode in data["superweapon"]["targets"]:
        args, tail = ARGS["self" if mode == "none" else mode]
        cpp.extend([f"inline std::string superweapon(int tick, std::string_view type{args}) {{",
                    f'    return "r:" + std::to_string(tick) + ":superweapon:" + std::string(type){tail};', "}"])
    if header.count(BEGIN) != 1 or header.count(END) != 1 or header.index(BEGIN) >= header.index(END):
        raise ValueError("missing or ambiguous generated region in SDK")
    cpp.extend(["}  // namespace request", END])
    return ("\n".join(cs), "\n".join(rs),
            header.split(BEGIN)[0] + "\n".join(cpp) + header.split(END)[1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail on stale outputs without writing")
    args = parser.parse_args()
    sdk = ROOT / "examples/cpp-sdk/ra_arena_bot.hpp"
    paths = [ROOT / "dotnet/Arena/BotProtocol.g.cs", HOST / "actions.gen.rs", sdk]
    data = tomllib.loads((ROOT / "protocol/actions.toml").read_text(encoding="utf-8"))
    wire = tomllib.loads((ROOT / "protocol/transport/vr1.toml").read_text(encoding="utf-8"))
    stale = False
    for path, content in zip(paths, generate(data, wire, sdk.read_text(encoding="utf-8")), strict=True):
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
