// Generated from protocol/actions.toml and protocol/transport/vr1.toml by tools/protocol-codegen/generate.py. Do not edit.
#nullable enable
using System.Globalization;
namespace RaArena;

internal static partial class BotProtocol
{
    internal const int CapabilitiesPerActor = 19;
    internal const int MaxPathPoints = 6;

    internal static bool ProductionCategory(string kind) =>
        kind is "building" or "defense" or "infantry" or "vehicle" or "aircraft" or "naval";

    internal static bool BuildingParameter(string kind) =>
        kind is "turret_fire" or "set_rally" or "primary_factory" or "power_toggle" or "set_archive";

    internal static bool RequiresTerrain(string kind) =>
        kind is "march" or "attack_march" or "march_path" or "attack_march_path" or "fire_ground" or "turret_fire";

    internal enum CandidateGuard
    {
        Unknown,
        DamagedBuilding,
        FireEnemy,
        FireSample,
        FireVisible,
        InfantryCapture,
        InfantryEnemyBuilding,
        InfantryEnemyInfantry,
        InfantryRepair,
        Mobile,
        MobileSample,
        MobileTransport,
        Offer,
        OwnBuilding,
        OwnHouse,
        QueueActive,
        QueuePaused,
        QueuePresent,
        QueueReady,
        RepairDamagedVehicle,
        Sample,
        Transport,
        Visible,
    }

    internal static CandidateGuard GuardFor(string kind) => kind switch
    {
        "move" or "attack_move" or "deploy" => CandidateGuard.Mobile,
        "harvest" => CandidateGuard.MobileSample,
        "force_attack" => CandidateGuard.FireSample,
        "attack" => CandidateGuard.FireEnemy,
        "force_attack_target" => CandidateGuard.FireVisible,
        "capture" => CandidateGuard.InfantryCapture,
        "infiltrate" => CandidateGuard.InfantryEnemyBuilding,
        "engineer_repair" => CandidateGuard.InfantryRepair,
        "disguise" => CandidateGuard.InfantryEnemyInfantry,
        "board" => CandidateGuard.MobileTransport,
        "repair_vehicle" => CandidateGuard.RepairDamagedVehicle,
        "sell_wall" => CandidateGuard.Sample,
        "detonate" => CandidateGuard.Visible,
        "unload" => CandidateGuard.Transport,
        "repair" => CandidateGuard.DamagedBuilding,
        "stop_repair" or "undeploy" or "sell" => CandidateGuard.OwnBuilding,
        "surrender" => CandidateGuard.OwnHouse,
        "produce" => CandidateGuard.Offer,
        "hold" => CandidateGuard.QueueActive,
        "resume" => CandidateGuard.QueuePaused,
        "cancel" => CandidateGuard.QueuePresent,
        "place" => CandidateGuard.QueueReady,
        _ => CandidateGuard.Unknown,
    };

    internal enum CandidateShape
    {
        Unknown,
        Cell,
        House,
        Object,
        Placement,
        Product,
        Self,
        WorldCell,
        WorldTarget,
    }

    internal static CandidateShape ShapeFor(string kind) => kind switch
    {
        "move" or "attack_move" or "harvest" or "force_attack" => CandidateShape.Cell,
        "attack" or "force_attack_target" or "capture" or "infiltrate" or "engineer_repair" or "disguise" or "board" or "repair_vehicle" => CandidateShape.Object,
        "sell_wall" => CandidateShape.WorldCell,
        "detonate" => CandidateShape.WorldTarget,
        "deploy" or "unload" or "repair" or "stop_repair" or "undeploy" or "sell" => CandidateShape.Self,
        "surrender" => CandidateShape.House,
        "produce" or "hold" or "resume" or "cancel" => CandidateShape.Product,
        "place" => CandidateShape.Placement,
        _ => CandidateShape.Unknown,
    };

    internal static bool IsObjectCandidate(string kind) =>
        ShapeFor(kind) is CandidateShape.Object or CandidateShape.WorldTarget;

    internal static string? ParameterShape(string kind) => kind switch
    {
        "stop" or "scatter" or "guard" or "primary_factory" or "power_toggle" => "self",
        "guard_cell" or "move" or "attack_move" or "march" or "attack_march" or "fire_ground" or "turret_fire" or "set_rally" => "cell",
        "guard_target" or "board" or "move_target" or "attack_move_target" or "enter" or "garrison" or "plant_c4" or "recycle" or "set_archive" => "object",
        "march_path" or "attack_march_path" => "path",
        _ => null,
    };

    internal static string PublicKind(string kind) => kind switch
    {
        "force_attack_target" => "force_attack",
        _ => kind,
    };

    internal static bool TargetAllowed(string kind, BotUnit? friendly, BotUnit? enemy, BotUnit? neutral) => kind switch
    {
        "guard_target" => friendly is not null,
        "board" => friendly is { Category: "vehicle" or "naval" or "aircraft", Capacity: > 0 },
        "move_target" or "set_archive" => (friendly ?? enemy ?? neutral) is not null,
        "attack_move_target" => enemy is not null,
        "enter" or "recycle" => friendly?.Category == "building",
        "garrison" => (friendly ?? neutral)?.Category == "building",
        "plant_c4" => enemy?.Category == "building",
        _ => false,
    };

    private static bool ValidCell(int x, int y) =>
        x is >= MinCoordinate and <= MaxCoordinate && y is >= MinCoordinate and <= MaxCoordinate;

    // Request tokens carry only public aliases. Resolve against this exact view,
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
        if (kind == "superweapon")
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
    }

    internal static bool ValidCandidate(string kind, int subject, int a, int b, string? category, int fields, int sdk) => kind switch
    {
        "move" or "attack_move" or "harvest" or "force_attack" => subject > 0 && ValidCell(a, b) && fields == 5,
        "attack" or "force_attack_target" or "capture" or "infiltrate" or "engineer_repair" or "disguise" or "board" or "repair_vehicle" => subject > 0 && a > 0 && subject != a && b == 0 && fields == 5,
        "sell_wall" => sdk == 6 && subject == 0 && ValidCell(a, b) && fields == 5,
        "detonate" => sdk == 6 && subject == 0 && a > 0 && b == 0 && fields == 5,
        "deploy" or "unload" or "repair" or "stop_repair" or "undeploy" or "sell" => subject > 0 && a == 0 && b == 0 && fields == 5,
        "surrender" => sdk == 6 && subject == 0 && a == 0 && b == 0 && fields == 5,
        "produce" or "hold" or "resume" or "cancel" => subject == 0 && a == 0 && b == 0 && fields == 7 && category is not null && ProductionCategory(category),
        "place" => subject == 0 && ValidCell(a, b) && (a != 0 || b != 0) && fields == 7 && category is "building" or "defense",
        _ => false,
    };

    internal static string BatchKey(BotAction action) => action.Kind switch
    {
        "detonate" => $"object:{action.Target}",
        "sell_wall" => $"wall:{action.X}:{action.Y}",
        "surrender" => "surrender",
        "superweapon" => "superweapon",
        "produce" or "hold" or "resume" or "cancel" or "place" => $"production:{action.Category}",
        _ => $"object:{action.Unit}",
    };
}

internal static class Vr1Limits
{
    internal const int Bytes = 1048576;
    internal const int Own = 1024;
    internal const int Terrain = 4096;
    internal const int Contact = 512;
    internal const int Production = 1024;
    internal const int Order = 1800;
    internal const int Target = 384;
    internal const int Transport = 64;
    internal const int Place = 128;
    internal const int ForceCell = 256;
    internal const int Ally = 1024;
}

internal static class Vr1Orders
{
    internal static string Wait(int seat) => $"WAIT {seat}";
    internal static string Reply(int version, int seat, int seq, string[] fields) =>
        FormattableString.Invariant($"{(version == 6 ? "BATCH" : "ORDER")} {seat} {seq}\t") +
        string.Join("\t\t", fields);

    internal static string Encode(NativeOrder order)
    {
        var text = FormattableString.Invariant($"{order.Kind}\t{order.Subject}\t{order.Arg1}\t{order.Arg2}");
        if (order.Type is not null) text += $"\t{order.Type}";
        if (order.Category is not null) text += $"\t{order.Category}";
        if (order.Waypoints is { } points)
            foreach (var (x, y) in points) text += FormattableString.Invariant($"\t{x}\t{y}");
        return text;
    }
}
