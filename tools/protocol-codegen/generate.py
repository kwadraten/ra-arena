"""Generate Arena protocol bindings. Requires Python 3.11+."""
import argparse
from pathlib import Path
import re
import sys
import tomllib

import messages
import cpp_messages
import match_cache
import scenario
import transport
import vr1
import package_cpp
import wasm_abi
from types_model import declarations, fields_for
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


def binary_formats(msg, view, grid, profile):
    flags = profile.get("binary_options")
    names = msg["formats"]
    versions = view["versions"]
    if (names != ["grid-v1", *(f"view-v{n}" for n in versions)]
            or versions != list(range(1, len(names)))
            or not isinstance(flags, list) or len(flags) != len(names)
            or any(not isinstance(flag, str) or not re.fullmatch(r"binary_[a-z_]+", flag) for flag in flags)
            or len(set(flags)) != len(flags)):
        raise ValueError("invalid C++ binary negotiation")
    prefixes = [grid["header"].split()[0], *(view["header"].split()[0].format(version=n) for n in versions)]
    return [
        'inline constexpr std::string_view kBinaryNames[] = {' + ', '.join(f'"{n}"' for n in names) + '};',
        'inline constexpr std::string_view kBinaryPrefixes[] = {' + ', '.join(f'"{p} "' for p in prefixes) + '};',
        'inline constexpr int binary_format(const auto& options) {',
        *(f'    if (options.{flags[i]}) return {i};' for i in reversed(range(len(flags)))),
        '    return -1;',
        '}',
    ]


def generate(data, wire, header, types, msg, view, grid, profile):
    if profile.get("binary_options") != re.findall(r"^    bool (binary_[a-z_]+) = false;", header, re.M):
        raise ValueError("C++ binary option order differs from the SDK")
    kinds, candidates, params = validate(data, wire)
    cs = [NOTICE, *csharp(data, wire, kinds, candidates, params)]
    rs = [NOTICE, *rust(data, wire, kinds, params)]
    limits = msg["limits"]
    if type(profile.get("json_depth")) is not int or not 1 <= profile["json_depth"] <= 64:
        raise ValueError("invalid C++ JSON recursion limit")
    cpp = [BEGIN, "// Generated from protocol/actions.toml. Do not edit.", messages.NOTICE, f'inline constexpr std::size_t kMaxObservationBytes = {limits["observation_bytes"]};',
           f'inline constexpr std::size_t kMaxReplyBytes = {limits["reply_bytes"]};',
           f'inline constexpr int kMaxOrders = {limits["max_orders"]};',
           f'inline constexpr int kMaxJsonDepth = {profile["json_depth"]};',
           f'inline constexpr int kProtocolVersion = {msg["version"]};',
           f'inline constexpr std::string_view kBoot = "{msg["boot"]}";',
           'inline constexpr std::string_view kStockTypes[] = {' +
           ', '.join(f'"{code}"' for code in msg["match_info"]["stock_types"]) + '};',
           f'inline constexpr std::size_t kMaxPublicTypes = {msg["match_info"]["max_types"]};',
           f'inline constexpr std::string_view kMatchCapability = "{msg["match_info"]["capability"]}";',
           f'inline constexpr std::string_view kChunkCapability = "{msg["observation_chunks"]["capability"]}";',
           f'inline constexpr std::size_t kObservationPartBytes = {msg["observation_chunks"]["chunk_bytes"]};',
           f'inline constexpr std::string_view kObservationPrefix = "{msg["observation_chunks"]["header"].split()[0]} ";',
           f'inline constexpr std::string_view kPartPrefix = "{msg["observation_chunks"]["part"].split()[0]} ";',
           *binary_formats(msg, view, grid, profile),
           "", declarations(types, "cpp"), "", "namespace request {"]
    for name, row in params.items():
        if row["shape"] == "path":
            cpp.extend([f"inline std::string {name}(int tick, std::string_view actor, const std::vector<std::pair<int, int>>& points) {{",
                        f'    std::string out = "r:" + std::to_string(tick) + ":{name}:" + std::string(actor);',
                        '    for (auto [x, y] : points) out += ":" + std::to_string(x) + ":" + std::to_string(y);',
                        '    return out;', "}"])
            continue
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
    kits = parser.add_mutually_exclusive_group()
    kits.add_argument("--package-moonbit", type=Path, metavar="DIR", help="write the experimental MoonBit kit")
    kits.add_argument("--package-cpp", type=Path, metavar="DIR", help="write the verified C++ kit to an empty folder")
    args = parser.parse_args()
    verify = args.check or args.package_cpp or args.package_moonbit
    sdk = ROOT / "examples/cpp-sdk/ra_arena_bot.hpp"
    paths = [ROOT / "dotnet/Arena/BotProtocol.g.cs", HOST / "actions.gen.rs", sdk]
    data = tomllib.loads((ROOT / "protocol/actions.toml").read_text(encoding="utf-8"))
    wire = tomllib.loads((ROOT / "protocol/transport/vr1.toml").read_text(encoding="utf-8"))
    model = tomllib.loads((ROOT / "protocol/types.toml").read_text(encoding="utf-8"))
    types = fields_for(model)
    profile = tomllib.loads((ROOT / "protocol/profiles/cpp.toml").read_text(encoding="utf-8"))
    msg = tomllib.loads((ROOT / "protocol/messages.toml").read_text(encoding="utf-8"))
    messages.validate_messages(msg, types)
    chunks = tomllib.loads((ROOT / "protocol/transport/rules.toml").read_text(encoding="utf-8"))
    if chunks != dict(capability="rule-chunks-v1", header="RULESET seat bytes count sha256",
                      part="RULEPART seat index hex", chunk_bytes=2048, max_parts=128):
        raise ValueError("review rule transport change")
    view = tomllib.loads((ROOT / "protocol/transport/view.toml").read_text(encoding="utf-8"))
    grid = tomllib.loads((ROOT / "protocol/transport/grid.toml").read_text(encoding="utf-8"))
    outputs = dict(zip(paths, generate(data, wire, sdk.read_text(encoding="utf-8"), types, msg, view, grid, profile), strict=True))
    encoder, decoder = HOST / "view.rs", ROOT / "dotnet/Arena/NativeView.cs"
    outputs[encoder], outputs[decoder], limits = vr1.generate(
        wire, encoder.read_text(encoding="utf-8"), decoder.read_text(encoding="utf-8"))
    replies, outputs[HOST / "protocol.gen.rs"] = vr1.replies(wire, msg["limits"])
    outputs[paths[0]] += limits + replies
    outputs[ROOT / "protocol/generated/vr1.md"] = vr1.reference(wire, data)
    # VIEW1-4 predate the negotiated match-info-v1 JSON extension.
    legacy = {}
    def visit(name):
        if name not in types or name in legacy:
            return
        fields = dict(types[name])
        if name == "BotView":
            if fields.pop("matchInfo", None) != dict(name="matchInfo", type="MatchInfo", optional=True, default="null"):
                raise ValueError("invalid match-info-v1 envelope")
        legacy[name] = fields
        for field in fields.values():
            visit(field["type"].removesuffix("[]"))
    visit("BotView")
    binary, outputs[sdk] = transport.generate(view, grid, legacy, outputs[sdk])
    outputs[sdk] = match_cache.cpp(outputs[sdk], msg["match_info"])
    outputs[sdk] = cpp_messages.generate(outputs[sdk], msg)
    outputs.update({
        sdk.with_name("arena.toml"): package_cpp.definition(profile, model, msg, data, wire, view, grid),
        ROOT / "dotnet/Arena/BinaryBotView.g.cs": binary,
        ROOT / "dotnet/Arena/BotTypes.g.cs": declarations(types, "cs"),
        ROOT / "dotnet/Arena/PublicRuleCache.g.cs": match_cache.sender(msg, types),
        ROOT / "dotnet/Arena/BotMessages.g.cs": messages.render(msg, chunks, (ROOT / "third_party/vera20k/src/sim/command.rs").read_text(encoding="utf-8")),
        ROOT / "protocol/generated/rust/stock.rs": messages.render_stock(msg, chunks),
        ROOT / "protocol/generated/rust/model.rs": declarations(types, "rust"),
        ROOT / "examples/moonbit-sdk/model.mbt": declarations(types, "moon"),
    })
    policy = tomllib.loads((ROOT / "protocol/transport/scenario.toml").read_text(encoding="utf-8"))
    wasm = tomllib.loads((ROOT / "protocol/profiles/wasm.toml").read_text(encoding="utf-8"))
    cs, rs = scenario.generate(policy, model, msg, wasm)
    outputs[ROOT / "dotnet/Arena/ScenarioSchema.g.cs"] = cs
    outputs[ROOT / "protocol/generated/rust/scenario.rs"] = rs
    outputs.update(wasm_abi.outputs(ROOT))
    stale = False
    for path, content in outputs.items():
        if not path.exists() or path.read_text(encoding="utf-8") != content:
            stale = True
            print(path.relative_to(ROOT))
            if not verify:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(content, encoding="utf-8", newline="\n")
    if stale and verify:
        return 1
    if args.package_moonbit:
        wasm_abi.package(ROOT, args.package_moonbit)
    if args.package_cpp:
        package_cpp.package(ROOT, args.package_cpp)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError) as exc:
        sys.exit(str(exc))
