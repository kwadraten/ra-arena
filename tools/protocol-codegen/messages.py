"""Compile the Bot v2 handshake, reply discriminators and framing limits."""
import re

from action_model import require
from render_actions import alternatives
from types_model import upper

NOTICE = "// Generated from protocol/messages.toml by tools/protocol-codegen/generate.py. Do not edit."
LIMITS = {"observation_bytes": "ObservationBytes", "ready_bytes": "ReadyBytes", "reply_bytes": "ReplyBytesV2",
          "max_orders": "MaxOrders", "request_chars": "RequestChars",
          "coordinate_min": "MinCoordinate", "coordinate_max": "MaxCoordinate"}
TYPES = {"i32": "int?", "string": "string?", "raw": "JsonElement"}


def validate_messages(m, types):
    require(set(m) == {"schema", "version", "encoding", "send_delimiter", "accept_delimiters", "length_excludes",
                       "unknown_reply_fields", "eof_pending", "unterminated", "boot", "observation", "categories",
                       "formats", "metadata", "limits", "states", "reply_fields", "ready", "act", "error", "match_info", "match_delivery", "observation_chunks"},
            "unexpected or missing message section")
    require(type(m["schema"]) is int and m["schema"] == 1 and type(m["version"]) is int and m["version"] == 2
            and m["encoding"] == "utf8" and m["send_delimiter"] == m["length_excludes"] == "LF"
            and m["accept_delimiters"] == ["LF", "CRLF"] and m["boot"] == "BOOT"
            and m["unknown_reply_fields"] == m["unterminated"] == "protocol_error"
            and m["eof_pending"] == "crashed" and m["observation"] == "BotView" and "BotView" in types,
            "unsupported v2 framing")
    require(m["states"] == {"startup": {"send": "boot", "expect": ["ready", "error"]},
                            "decision": {"send": "observation", "expect": ["act", "error"]},
                            "ready": "decision", "act": "decision", "error": "terminal"}, "invalid v2 lifecycle")
    require(m["metadata"] == dict(name_pattern="^[A-Za-z0-9_-]{1,32}$", version_utf16_min=1,
                                  version_utf16_max=64, version_utf8_max=256, version_control_chars=False),
            "unsupported metadata constraints")
    extension = m["match_info"]
    stock = extension.get("stock_types")
    require(isinstance(stock, list) and 0 < len(stock) <= 64 and
            all(isinstance(code, str) and re.fullmatch("[A-Z0-9_]{1,24}", code) for code in stock) and
            stock == sorted(set(stock)), "invalid stock type list")
    require(type(extension.get("first_revision")) is int and extension == dict(stock_types=stock, prerequisites_scope="stock_types_own_buildings",
            objective_deadline_string=4096, access_scope="base_tech_vs_room_limit", capability=m["ready"]["capability"], version=1, field="matchInfo", transport="json",
            max_types=1024, max_update_bytes=65536, revision="seat_local_contiguous", first_revision=1,
            reset="absent_base", type_rules="append_once", price="base_credits", build_frames="base_logic_frames",
            access=["allowed", "banned", "unknown"], rules_state=["unknown", "partial", "complete"],
            objective_state=["none", "unknown", "unpublished", "available"]), "invalid match metadata lifecycle")
    transport = m["observation_chunks"]
    require(transport == dict(capability="match-info-chunks-v1", header="OBS1 bytes count sha256",
            part="PART1 index raw", chunk_bytes=2048, max_parts=512)
            and transport["chunk_bytes"] * transport["max_parts"] == m["limits"]["observation_bytes"],
            "invalid observation chunk framing")
    limits = m["limits"]
    require(isinstance(limits, dict) and set(limits) == set(LIMITS) and
            all(type(v) is int and 0 <= v < 2**31 - 1 for v in limits.values()) and
            limits["coordinate_min"] == 0 and limits["coordinate_max"] == 511 and
            all(v > 0 for k, v in limits.items() if k != "coordinate_min"), "bad v2 limits")
    require(m["formats"] == ["grid-v1", "view-v1", "view-v2", "view-v3", "view-v4", "view-v5", "view-v6", "view-v7"], "unsupported format")
    categories = m["categories"]
    require(isinstance(categories, list) and all(isinstance(c, str) and re.fullmatch("[a-z_]+", c)
            for c in categories) and len(categories) == len(set(categories)), "invalid categories")
    fields = m["reply_fields"]
    require(isinstance(fields, dict) and all(re.fullmatch("[a-z][a-zA-Z0-9]*", n) and
            isinstance(t, str) and t in TYPES for n, t in fields.items()), "invalid reply fields")
    require(all(fields.get(n) == "raw" for n in ("actionId", "actionIds", "log")) and
            all(fields.get(n) == "i32" for n in ("tick", "protocolVersion")) and
            all(fields.get(n) == "string" for n in ("type", "message", "category", "name", "version", "observationFormat")),
            "incompatible reply field types")
    allowed = set()
    for name, properties in [("ready", {"require", "metadata", "format_gate", "capability"}),
                             ("act", {"exclusive", "tick", "order_limit", "single_null", "batch_null", "empty_array", "single_wait", "log", "refused", "protocol_error"}),
                             ("error", {"default_category"})]:
        spec = m[name]
        require(isinstance(spec, dict) and set(spec) == {"allow"} | properties, f"unexpected {name} rule")
        names = spec["allow"]
        require(isinstance(names, list) and all(isinstance(n, str) and n in fields for n in names)
                and "type" in names and len(names) == len(set(names)), f"invalid {name} fields")
        allowed.update(names)
    require(allowed == set(fields), "unreachable reply field")
    require(m["ready"]["require"] == ["protocolVersion"] and m["ready"]["metadata"] == "metadata"
            and m["ready"]["capability"] == "match-info-v1" and fields.get("capability") == "string"
            and m["ready"]["format_gate"] == "cpp" and m["error"]["default_category"] in categories,
            "invalid handshake or error rule")
    act = m["act"]
    require(act["tick"] == "current_observation" and act["order_limit"] == "maxOrdersPerStep"
            and types["BotView"].get(act["order_limit"], {}).get("type") == "i32"
            and act["single_null"] == "refused" and act["batch_null"] == "protocol_error",
            "unsupported order envelope")
    require(act["exclusive"] == ["actionId", "actionIds"] and act["log"] == "string[]"
            and act["empty_array"] == act["single_wait"] == "wait" and act["refused"] ==
            ["missing_order", "single_null", "non_string_order", "array_wait", "wrong_tick", "too_many",
             "unauthorized", "duplicate_channel"] and act["protocol_error"] ==
            ["both_order_fields", "non_array_batch", "malformed_log"], "unsupported act rule")


def render(m, chunks, command_source):
    # Only the receiver's actual CommandRefusal variants can appear on VR1.
    body = command_source.split("pub enum CommandRefusal {", 1)[1].split("}", 1)[0]
    variants = [s.strip() for s in body.splitlines() if s.strip() and not s.strip().startswith("//")]
    reasons = [re.fullmatch(r"([A-Za-z]+)\s*=\s*([0-9]),?", v) for v in variants]
    require(reasons and all(reasons), "review VR1 single-digit CommandRefusal encoding")

    lines = [NOTICE, "#nullable enable", "using System.Text.Json;", "", "namespace RaArena;", "",
             "internal static partial class BotProtocol", "{", f'    public const int Version = {m["version"]};',
             f'    internal const string Boot = "{m["boot"]}\\n";',
             f'    internal const string DefaultError = "{m["error"]["default_category"]}";']
    ext = m["match_info"]
    framing = m["observation_chunks"]
    grid, *views = m["formats"]
    lines.extend([f'    internal const string GridFormat = "{grid}";',
                  '    internal static int ViewVersion(string? format) => format switch',
                  '    {',
                  *(f'        "{fmt}" => {fmt.split("-v")[1]},' for fmt in views),
                  '        _ => 0,',
                  '    };',
                  f'    internal const string ObservationPrefix = "{framing["header"].split()[0]} ";',
                  f'    internal const string PartPrefix = "{framing["part"].split()[0]} ";',
                  f'    internal const string ChunkCapability = "{framing["capability"]}";',
                  f'    internal const int ObservationPartBytes = {framing["chunk_bytes"]};'])
    codes = ", ".join(f'"{code}"' for code in ext["stock_types"])
    lines.append(f'    internal static readonly string[] StockTypes = [{codes}];')
    lines.extend([f'    internal const string MatchCapability = "{ext["capability"]}";',
                  '    internal static (bool Metadata, bool Chunks) NegotiateMatch(string? capability) =>',
                  '        (capability is MatchCapability or ChunkCapability, capability == ChunkCapability);',
                  f'    internal const int MaxPublicTypes = {ext["max_types"]};',
                  f'    internal const int RuleChunkBytes = {chunks["chunk_bytes"]};',
                  f'    internal const int MaxRuleParts = {chunks["max_parts"]};',
                  f'    internal const int MaxRuleBytes = {ext["max_update_bytes"]};'])
    lines.extend(f'    public const int {n} = {m["limits"][k]};' for k, n in LIMITS.items())
    lines += ["", "    internal static string ReceiverRefusal(char code) => code switch", "    {"]
    lines.extend(f"""        '{r[2]}' => "{r[1]}",""" for r in reasons)
    lines += ['        _ => throw new InvalidDataException("Unknown VERA receiver result")', "    };"]
    lines += ["", "    public static bool IsCategory(string? value) =>",
              f'        value is {alternatives(m["categories"])};', "",
              "    internal static bool IsFormat(string value) =>",
              f'        value is {alternatives(m["formats"])};', "}", "", "internal sealed record BotReply("]
    lines += [",\n".join(f"    {TYPES[t]} {upper(n)}" for n, t in m["reply_fields"].items()) + ")", "{"]
    for name in ["ready", "act", "error"]:
        terms = [f'Type == "{name}"']
        for n, t in m["reply_fields"].items():
            if n not in m[name]["allow"]:
                terms.append(upper(n) + (".ValueKind == JsonValueKind.Undefined" if t == "raw" else " is null"))
        if name == "ready":
            terms += ["ProtocolVersion == BotProtocol.Version", "(Name is null || BotMetadata.ValidName(Name))",
                      "BotMetadata.ValidVersion(Version)",
                      f'(Capability is null || BotProtocol.NegotiateMatch(Capability).Metadata)',
                      'Extensions is (null or "placeable-v1" or "command-events-v1" or "placeable-v1,command-events-v1" or "identity-v1" or "placeable-v1,identity-v1" or "command-events-v1,identity-v1" or "placeable-v1,command-events-v1,identity-v1")',
                      "(ObservationFormat is null || cpp && BotProtocol.IsFormat(ObservationFormat))"]
        elif name == "error":
            terms += ["(Category is null || BotProtocol.IsCategory(Category))"]
        else:
            terms += ["(ActionIds.ValueKind == JsonValueKind.Undefined ||\n"
                      "         ActionId.ValueKind == JsonValueKind.Undefined && ActionIds.ValueKind == JsonValueKind.Array)"]
        arg = "bool cpp" if name == "ready" else ""
        lines += [f"    internal bool Valid{upper(name)}({arg}) =>", "        " + " &&\n        ".join(terms) + ";", ""]
    lines += [ORDERS.replace("@LIMIT@", upper(m["act"]["order_limit"])).replace("@WAIT@", m["act"]["single_wait"]), ""]
    lines += ["    internal bool ValidLog() => Log.ValueKind == JsonValueKind.Undefined ||",
              '        Type == "act" && Log.ValueKind == JsonValueKind.Array &&',
              "        Log.EnumerateArray().All(l => l.ValueKind == JsonValueKind.String);", "}", ""]
    return "\n".join(lines)


def render_stock(m, chunks):
    ext = m["match_info"]
    codes = ", ".join(f'"{code}"' for code in ext["stock_types"])
    return (NOTICE + "\n" +
            f'pub const STOCK_TYPES: &[&str] = &[{codes}];\n'
            f'pub const MAX_TYPES: usize = {ext["max_types"]};\n'
            f'pub const RULE_CHUNK_BYTES: usize = {chunks["chunk_bytes"]};\n'
            f'pub const MAX_RULE_PARTS: usize = {chunks["max_parts"]};\n'
            f'pub const MAX_RULE_BYTES: usize = {ext["max_update_bytes"]};\n')


ORDERS = """    internal string[] ResolveOrders(BotView view, out OrderResult[] results)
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
            if (index >= view.@LIMIT@)
            {
                feedback.Add(new(view.Tick, index, "refused", "order_limit"));
                break;
            }
            var id = value.ValueKind == JsonValueKind.String ? value.GetString() : null;
            if (!batch && id == "@WAIT@" && Tick == view.Tick) break;
            var action = string.IsNullOrEmpty(id) ? null :
                view.Actions.FirstOrDefault(a => a.Id == id) ?? BotProtocol.ResolveRequest(view, id);
            string? reason = Tick != view.Tick ? "wrong_tick" :
                string.IsNullOrEmpty(id) ? "invalid_id" :
                id == "@WAIT@" ? "wait_in_batch" :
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
    }"""
