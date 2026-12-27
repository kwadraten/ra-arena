"""Render validated action definitions into production code."""
from collections import defaultdict

from action_model import BATCH, CANDIDATE, CHANNEL, GUARDS, SHAPES, TARGETS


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
    lines = ["#nullable enable", "using System.Globalization;", "namespace RaArena;", "", "internal static partial class BotProtocol", "{",
             f'    internal const int CapabilitiesPerActor = {wire["capabilities_per_actor"]};',
             f'    internal const int MaxPathPoints = {wire["reply"]["max_path_points"]};', ""]
    for label, names in [
        ("ProductionCategory", data["categories"]),
        ("BuildingParameter", [n for n, p in params.items() if p["actor"] == "building"]),
        ("RequiresTerrain", [n for n, p in params.items() if "terrain" in p]),
    ]:
        condition = "kind is " + alternatives(names) if names else "false"
        lines.extend([f"    internal static bool {label}(string kind) =>", f"        {condition};", ""])

    def variant(name):
        return "".join(part.title() for part in name.split("_"))

    def candidate_enum(label, values, selected):
        enum = "Candidate" + label
        lines.extend([f"    internal enum {enum}", "    {", "        Unknown,",
                      *(f"        {variant(v)}," for v in sorted(values)), "    }", ""])
        lines.extend(switch(f"{enum} {label}For(string kind)",
                            [(n, f"{enum}.{variant(selected(n))}") for n in candidates], f"{enum}.Unknown"))

    candidate_enum("Guard", set().union(*GUARDS.values()), lambda n: candidates[n]["guard"])
    candidate_enum("Shape", set(SHAPES.values()), lambda n: SHAPES[kinds[n]["scope"]])
    lines += ["    internal static bool IsObjectCandidate(string kind) =>",
              "        ShapeFor(kind) is CandidateShape.Object or CandidateShape.WorldTarget;", ""]
    lines += switch("string? ParameterShape(string kind)", [(n, f'"{p["shape"]}"') for n, p in params.items()], "null")
    lines += switch("string PublicKind(string kind)",
                    [(n, f'"{c["public"]}"') for n, c in candidates.items() if "public" in c], "kind")
    lines += switch("bool TargetAllowed(string kind, BotUnit? friendly, BotUnit? enemy, BotUnit? neutral)",
                    [(n, TARGETS[p["target"]]) for n, p in params.items() if "target" in p], "false")
    lines += ["    private static bool ValidCell(int x, int y) =>",
              "        x is >= MinCoordinate and <= MaxCoordinate && y is >= MinCoordinate and <= MaxCoordinate;", "",
              REQUEST.replace("@SPECIAL@", data["superweapon"]["name"]), ""]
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
    paths = " | ".join(f'Self::{kinds[n]["variant"]}' for n, p in params.items() if p["shape"] == "path")
    lines += ["", "    pub fn path(self) -> bool {", f"        matches!(self, {paths})" if paths else "        false",
              "    }"]
    march = " | ".join(f'Self::{kinds[n]["variant"]}' for n, p in params.items() if "terrain" in p and n not in ("fire_ground", "turret_fire"))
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


REQUEST = """    // Request tokens carry only public aliases. Resolve against this exact view,
    // never the seat's historical alias map; actual cell legality belongs to core.
    internal static BotAction? ResolveRequest(BotView view, string token)
    {
        if (token.Length > BotProtocol.RequestChars) return null;
        string[] f = token.Split(':');
        if (f.Length < 4 || f[0] != "r" || f[1] != view.Tick.ToString(CultureInfo.InvariantCulture)) return null;
        string kind = f[2], actor = f[3];
        static bool Cell(string n, out int value) =>
            int.TryParse(n, NumberStyles.None, CultureInfo.InvariantCulture, out value) &&
            value is >= MinCoordinate and <= MaxCoordinate;
        if (kind == "place" && f.Length == 6 && Cell(f[4], out int px) && Cell(f[5], out int py))
            return PlacementSites.Resolve(view, token, actor, px, py);
        if (kind == "@SPECIAL@")
        {
            var sw = view.Superweapons?.FirstOrDefault(w => w.Type == actor);
            if (sw?.Target == "none" && f.Length == 4) return new(token, kind, Type: actor);
            if (sw?.Target == "cell" && f.Length == 6 && Cell(f[4], out int x) && Cell(f[5], out int y))
                return new(token, kind, X: x, Y: y, Type: actor);
            return null;
        }
        var actors = BuildingParameter(kind) ? view.Buildings : view.Units;
        var own = actors.FirstOrDefault(u => u.Id == actor);
        if (own?.Capabilities?.Contains(kind) != true) return null;
        return ParameterShape(kind) switch
        {
            "self" when f.Length == 4 => new(token, kind, actor),
            "path" => ResolvePath(view, token, f),
            "cell" when f.Length == 6 && Cell(f[4], out int x) && Cell(f[5], out int y) &&
                (!BotProtocol.RequiresTerrain(kind) || view.ExploredTerrain is not null ||
                 view.Terrain.Any(t => t.X == x && t.Y == y))
                => new(token, kind, actor, x, y),
            "object" when f.Length == 5 && f[4] != actor && AllowsAlias(f[4]) => new(token, kind, actor, Target: f[4]),
            _ => null,
        };

        bool AllowsAlias(string alias)
        {
            var friendly = view.Units.Concat(view.Buildings).FirstOrDefault(u => u.Id == alias);
            var enemy = view.Enemies.FirstOrDefault(u => u.Id == alias);
            var neutral = view.NeutralBuildings.FirstOrDefault(u => u.Id == alias);
            return BotProtocol.TargetAllowed(kind, friendly, enemy, neutral);
        }
    }"""
