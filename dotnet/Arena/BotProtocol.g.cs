// Generated from protocol/actions.toml by tools/protocol-codegen/generate.py. Do not edit.
#nullable enable
namespace RaArena;

internal static partial class BotProtocol
{
    internal static string? ParameterShape(string kind) => kind switch
    {
        "stop" => "self",
        "scatter" => "self",
        "guard" => "self",
        "guard_cell" => "cell",
        "guard_target" => "object",
        "move" => "cell",
        "attack_move" => "cell",
        "march" => "cell",
        "attack_march" => "cell",
        "move_target" => "object",
        "attack_move_target" => "object",
        "set_rally" => "cell",
        "primary_factory" => "self",
        "enter" => "object",
        "garrison" => "object",
        "plant_c4" => "object",
        "recycle" => "object",
        "power_toggle" => "self",
        "set_archive" => "object",
        _ => null,
    };

    internal static bool BuildingParameter(string kind) => kind is "set_rally" or "primary_factory" or "power_toggle" or "set_archive";
}
