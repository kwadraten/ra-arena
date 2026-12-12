// Generated from protocol/actions.toml and protocol/transport/vr1.toml by tools/protocol-codegen/generate.py. Do not edit.
#nullable enable
namespace RaArena;

internal static partial class BotProtocol
{
    internal const int CapabilitiesPerActor = 17;

    internal static bool ProductionCategory(string kind) =>
        kind is "building" or "defense" or "infantry" or "vehicle" or "aircraft" or "naval";

    internal static bool BuildingParameter(string kind) =>
        kind is "set_rally" or "primary_factory" or "power_toggle" or "set_archive";

    internal static bool RequiresTerrain(string kind) =>
        kind is "march" or "attack_march";

    internal static bool IsObjectCandidate(string kind) =>
        kind is "attack" or "force_attack_target" or "capture" or "infiltrate" or "engineer_repair" or "disguise" or "board" or "repair_vehicle" or "detonate";

    internal static string? ParameterShape(string kind) => kind switch
    {
        "stop" or "scatter" or "guard" or "primary_factory" or "power_toggle" => "self",
        "guard_cell" or "move" or "attack_move" or "march" or "attack_march" or "set_rally" => "cell",
        "guard_target" or "move_target" or "attack_move_target" or "enter" or "garrison" or "plant_c4" or "recycle" or "set_archive" => "object",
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
        "move_target" or "set_archive" => (friendly ?? enemy ?? neutral) is not null,
        "attack_move_target" => enemy is not null,
        "enter" or "recycle" => friendly?.Category == "building",
        "garrison" => (friendly ?? neutral)?.Category == "building",
        "plant_c4" => enemy?.Category == "building",
        _ => false,
    };

    internal static bool ValidCandidate(string kind, int subject, int a, int b, string? category, int fields, int sdk) => kind switch
    {
        "move" or "attack_move" or "harvest" or "force_attack" => subject > 0 && a <= 511 && b <= 511 && fields == 5,
        "attack" or "force_attack_target" or "capture" or "infiltrate" or "engineer_repair" or "disguise" or "board" or "repair_vehicle" => subject > 0 && a > 0 && subject != a && b == 0 && fields == 5,
        "sell_wall" => sdk == 6 && subject == 0 && a <= 511 && b <= 511 && fields == 5,
        "detonate" => sdk == 6 && subject == 0 && a > 0 && b == 0 && fields == 5,
        "deploy" or "unload" or "repair" or "sell" => subject > 0 && a == 0 && b == 0 && fields == 5,
        "produce" or "hold" or "resume" or "cancel" => subject == 0 && a == 0 && b == 0 && fields == 7,
        "place" => subject == 0 && a <= 511 && b <= 511 && (a != 0 || b != 0) && fields == 7 && category is "building" or "defense",
        _ => false,
    };

    internal static string BatchKey(BotAction action) => action.Kind switch
    {
        "detonate" => $"object:{action.Target}",
        "sell_wall" => $"wall:{action.X}:{action.Y}",
        "superweapon" => "superweapon",
        "produce" or "hold" or "resume" or "cancel" or "place" => $"production:{action.Category}",
        _ => $"object:{action.Unit}",
    };
}
