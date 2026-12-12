"""Render validated action definitions into production code."""
from collections import defaultdict

from action_model import BATCH, CANDIDATE, CHANNEL, TARGETS


def alternatives(names):
    return " or ".join(f'"{n}"' for n in names)


def switch(signature, pairs, fallback):
    groups = defaultdict(list)
    for name, expression in pairs:
        groups[expression].append(name)
    lines = [f"    internal static {signature} => kind switch", "    {"]
    for expr, names in groups.items():
        lines.append(f"        {alternatives(names)} => {expr},")
    lines.extend([f"        _ => {fallback},", "    };", ""])
    return lines


def csharp(data, wire, kinds, candidates, params):
    lines = ["#nullable enable", "namespace RaArena;", "", "internal static partial class BotProtocol", "{",
             f'    internal const int CapabilitiesPerActor = {wire["capabilities_per_actor"]};', ""]
    for label, names in [
        ("ProductionCategory", data["categories"]),
        ("BuildingParameter", [n for n, p in params.items() if p["actor"] == "building"]),
        ("RequiresTerrain", [n for n, p in params.items() if "terrain" in p]),
        ("IsObjectCandidate", [n for n in candidates if kinds[n]["scope"] in ("Target", "TransportTarget", "WorldTarget")]),
    ]:
        condition = "kind is " + alternatives(names) if names else "false"
        lines.extend([f"    internal static bool {label}(string kind) =>", f"        {condition};", ""])
    lines += switch("string? ParameterShape(string kind)", [(n, f'"{p["shape"]}"') for n, p in params.items()], "null")
    lines += switch("string PublicKind(string kind)",
                    [(n, f'"{c["public"]}"') for n, c in candidates.items() if "public" in c], "kind")
    lines += switch("bool TargetAllowed(string kind, BotUnit? friendly, BotUnit? enemy, BotUnit? neutral)",
                    [(n, TARGETS[p["target"]]) for n, p in params.items() if "target" in p], "false")
    lines += switch("bool ValidCandidate(string kind, int subject, int a, int b, string? category, int fields, int sdk)",
                    [(n, CANDIDATE[kinds[n]["scope"]]) for n in candidates], "false")
    lines += ["    internal static string BatchKey(BotAction action) => action.Kind switch", "    {"]
    for channel, op in data["batch"].items():
        if channel != "actor":
            names = [n for n, k in kinds.items() if CHANNEL.get(k["scope"]) == channel]
            lines.append(f"        {alternatives(names)} => {BATCH[op][0]},")
    lines += [f'        _ => {BATCH[data["batch"]["actor"]][0]},', "    };", "}", ""]
    return lines


def rust(data, wire, kinds, params):
    lanes = wire["lane_variants"]
    lines = [f"pub const LANES: [ProductionCategory; {len(lanes)}] = ["]
    lines.extend(f"    ProductionCategory::{v}," for v in lanes)
    lines += ["];", "pub const MOBILE_LANES: &[ProductionCategory] = LANES.split_at(2).1;", "",
              "pub const fn lane_name(lane: ProductionCategory) -> &'static str {", "    match lane {"]
    lines.extend(f'        ProductionCategory::{v} => "{n}",' for v, n in zip(lanes, data["categories"], strict=True))
    lines += ["    }", "}", "", "pub const fn is_building(lane: ProductionCategory) -> bool {",
              "    matches!(", "        lane,", "        " + " | ".join(f"ProductionCategory::{v}" for v in lanes[:2]),
              "    )", "}", "", "action_kinds! {"]
    lines.extend(f'    {k["variant"]}: "{n}" => {k["scope"]},' for n, k in kinds.items())
    lines += ["}", "", "impl Kind {"]
    for label, actor in [("PARAMETERIZED", None), ("BUILDING_PARAMETERS", "building")]:
        lines.append(f"    pub const {label}: &[Self] = &[")
        lines.extend(f'        Self::{kinds[n]["variant"]},' for n, p in params.items() if not actor or p["actor"] == actor)
        lines.append("    ];")
    march = " | ".join(f'Self::{kinds[n]["variant"]}' for n, p in params.items() if "terrain" in p)
    lines += ["", "    pub fn march(self) -> bool {", f"        matches!(self, {march})" if march else "        false",
              "    }", "}", "", "impl Order {", "    pub fn key(&self) -> OrderKey {",
              "        if let Some((_, lane)) = self.product.as_ref() {",
              f'            return {BATCH[data["batch"]["product"]][1]};', "        }", "        match self.kind {"]
    for k in kinds.values():
        channel = CHANNEL.get(k["scope"])
        if channel and channel != "product":
            lines.append(f'            Kind::{k["variant"]} => {BATCH[data["batch"][channel]][1]},')
    lines += [f'            _ => {BATCH[data["batch"]["actor"]][1]},', "        }", "    }", "}", ""]
    return lines
