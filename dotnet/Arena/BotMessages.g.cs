// Generated from protocol/messages.toml by tools/protocol-codegen/generate.py. Do not edit.
#nullable enable
using System.Text.Json;

namespace RaArena;

internal static partial class BotProtocol
{
    public const int Version = 2;
    internal const string Boot = "BOOT\n";
    internal const string DefaultError = "runtime_error";
    internal const string GridFormat = "grid-v1";
    internal static int ViewVersion(string? format) => format switch
    {
        "view-v1" => 1,
        "view-v2" => 2,
        "view-v3" => 3,
        "view-v4" => 4,
        "view-v5" => 5,
        "view-v6" => 6,
        "view-v7" => 7,
        _ => 0,
    };
    internal const string ObservationPrefix = "OBS1 ";
    internal const string PartPrefix = "PART1 ";
    internal const string ChunkCapability = "match-info-chunks-v1";
    internal const int ObservationPartBytes = 2048;
    internal static readonly string[] StockTypes = ["ADOG", "CARRIER", "DEST", "DOG", "E1", "E2", "GGI", "HTNK", "INIT", "LTNK", "MTNK", "ORCA"];
    internal const string MatchCapability = "match-info-v1";
    internal static (bool Metadata, bool Chunks) NegotiateMatch(string? capability) =>
        (capability is MatchCapability or ChunkCapability, capability == ChunkCapability);
    internal const int MaxPublicTypes = 1024;
    internal const int RuleChunkBytes = 2048;
    internal const int MaxRuleParts = 128;
    internal const int MaxRuleBytes = 65536;
    public const int ObservationBytes = 1048576;
    public const int ReadyBytes = 4096;
    public const int ReplyBytesV2 = 16384;
    public const int MaxOrders = 128;
    public const int RequestChars = 96;
    public const int MinCoordinate = 0;
    public const int MaxCoordinate = 511;

    internal static string ReceiverRefusal(char code) => code switch
    {
        '0' => "Other",
        '1' => "Gone",
        '2' => "IgnoresOrders",
        '3' => "IllegalTarget",
        '4' => "Prerequisite",
        '6' => "QueueFull",
        '7' => "CannotPlace",
        '8' => "NotReady",
        '9' => "Vetoed",
        _ => throw new InvalidDataException("Unknown VERA receiver result")
    };

    public static bool IsCategory(string? value) =>
        value is "runtime_error" or "timeout" or "cpu_limit" or "invalid_action" or "protocol_error" or "crashed";

    internal static bool IsFormat(string value) =>
        value is "grid-v1" or "view-v1" or "view-v2" or "view-v3" or "view-v4" or "view-v5" or "view-v6" or "view-v7";
}

internal sealed record BotReply(
    string? Type,
    int? Tick,
    JsonElement ActionId,
    string? Message,
    string? Category,
    int? ProtocolVersion,
    JsonElement ActionIds,
    string? Name,
    string? Version,
    JsonElement Log,
    string? ObservationFormat,
    string? Capability,
    string? Extensions)
{
    internal bool ValidReady(bool cpp) =>
        Type == "ready" &&
        Tick is null &&
        ActionId.ValueKind == JsonValueKind.Undefined &&
        Message is null &&
        Category is null &&
        ActionIds.ValueKind == JsonValueKind.Undefined &&
        Log.ValueKind == JsonValueKind.Undefined &&
        ProtocolVersion == BotProtocol.Version &&
        (Name is null || BotMetadata.ValidName(Name)) &&
        BotMetadata.ValidVersion(Version) &&
        (Capability is null || BotProtocol.NegotiateMatch(Capability).Metadata) &&
        Extensions is (null or "placeable-v1" or "command-events-v1" or "placeable-v1,command-events-v1" or "identity-v1" or "placeable-v1,identity-v1" or "command-events-v1,identity-v1" or "placeable-v1,command-events-v1,identity-v1") &&
        (ObservationFormat is null || cpp && BotProtocol.IsFormat(ObservationFormat));

    internal bool ValidAct() =>
        Type == "act" &&
        Message is null &&
        Category is null &&
        ProtocolVersion is null &&
        Name is null &&
        Version is null &&
        ObservationFormat is null &&
        Capability is null &&
        Extensions is null &&
        (ActionIds.ValueKind == JsonValueKind.Undefined ||
         ActionId.ValueKind == JsonValueKind.Undefined && ActionIds.ValueKind == JsonValueKind.Array);

    internal bool ValidError() =>
        Type == "error" &&
        Tick is null &&
        ActionId.ValueKind == JsonValueKind.Undefined &&
        ProtocolVersion is null &&
        ActionIds.ValueKind == JsonValueKind.Undefined &&
        Name is null &&
        Version is null &&
        Log.ValueKind == JsonValueKind.Undefined &&
        ObservationFormat is null &&
        Capability is null &&
        Extensions is null &&
        (Category is null || BotProtocol.IsCategory(Category));

    internal string[] ResolveOrders(BotView view, out OrderResult[] results)
    {
        if (!ValidAct()) throw BotFault.Create("protocol_error");
        bool batch = ActionIds.ValueKind != JsonValueKind.Undefined;
        var keys = new HashSet<string>(StringComparer.Ordinal);
        BotProtocol.PathBatch? paths = null;
        var accepted = new List<string>();
        var feedback = new List<OrderResult>();
        int index = 0;
        IEnumerable<JsonElement> ids = batch ? ActionIds.EnumerateArray() : [ActionId];
        foreach (var value in ids)
        {
            if (index >= view.MaxOrdersPerStep)
            {
                feedback.Add(new(view.Tick, index, "refused", "order_limit"));
                break;
            }
            var id = value.ValueKind == JsonValueKind.String ? value.GetString() : null;
            if (!batch && id == "wait" && Tick == view.Tick) break;
            var action = string.IsNullOrEmpty(id) ? null :
                view.Actions.FirstOrDefault(a => a.Id == id) ?? BotProtocol.ResolveRequest(view, id);
            string? reason = Tick != view.Tick ? "wrong_tick" :
                string.IsNullOrEmpty(id) ? "invalid_id" :
                id == "wait" ? "wait_in_batch" :
                action is null ? "unknown_action" :
                keys.Contains(BotProtocol.BatchKey(action)) ? "duplicate_channel" :
                BotProtocol.ParameterShape(action.Kind) == "path" && !(paths ??= new()).Include(action)
                    ? "path_conflict" : null;
            if (reason is null)
            {
                keys.Add(BotProtocol.BatchKey(action!));
                accepted.Add(id!);
            }
            feedback.Add(new(view.Tick, index++, reason is null ? "submitted" : "refused", reason));
        }
        if (index == 0 && Tick != view.Tick) feedback.Add(new(view.Tick, 0, "refused", "wrong_tick"));
        results = feedback.ToArray();
        return accepted.ToArray();
    }

    internal bool ValidLog() => Log.ValueKind == JsonValueKind.Undefined ||
        Type == "act" && Log.ValueKind == JsonValueKind.Array &&
        Log.EnumerateArray().All(l => l.ValueKind == JsonValueKind.String);
}
