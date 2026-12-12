"""Generate the SDK side of the v2 JSON Lines exchange."""
from action_model import require
from messages import NOTICE


def generate(header, spec):
    ready = spec["ready"]
    act = spec["act"]
    for name, required in (
        ("ready", {"type", "protocolVersion", "name", "version", "observationFormat", "capability"}),
        ("act", {"type", "tick", *act["exclusive"]}),
        ("error", {"type", "category", "message"}),
    ):
        require(required <= set(spec[name]["allow"]), f"C++ SDK emits unsupported {name} fields")
    require({"protocol_error", "runtime_error"} <= set(spec["categories"]), "missing C++ SDK error categories")
    require(ready["require"] == ["protocolVersion"], "unsupported C++ handshake")
    limit = spec["limits"]["reply_bytes"]
    tokens = {"LIMIT": act["order_limit"], "MAX": str(spec["limits"]["max_orders"]),
              "BYTES": f"{limit // 1024} KiB" if limit % 1024 == 0 else f"{limit} bytes",
              "SINGLE": act["exclusive"][0], "BATCH": act["exclusive"][1], "WAIT": act["single_wait"]}
    for name, template, spaces in (("error", ERROR, 0), ("act", ACT, 0), ("ready", READY, 4),
                                   ("input", INPUT, 8), ("output", OUTPUT, 8)):
        begin = f"// BEGIN generated {name} message"
        end = f"// END generated {name} message"
        require(header.count(begin) == header.count(end) == 1 and header.index(begin) < header.index(end),
                f"missing or ambiguous C++ {name} message")
        indent = " " * spaces
        for key, value in tokens.items():
            template = template.replace(f"@{key}@", value)
        header = (header.split(begin)[0] + begin + "\n" + indent + NOTICE + template +
                  indent + end + header.split(end)[1])
    return header


ERROR = r"""
inline int fail(std::string_view category, std::string_view message = {}) {
    std::string out = "{\"type\":\"error\",\"category\":";
    append_json_string(out, category);
    if (!message.empty()) {
        out += ",\"message\":";
        append_json_string(out, message);
    }
    out += '}';
    write_line(out);
    return 2;
}
"""

ACT = r"""
inline std::string build_act(const Value& view,
                             const std::vector<std::string>& orders) {
    std::string out = "{\"type\":\"act\",\"tick\":";
    out += std::to_string(view["tick"].integer());
    if (orders.empty()) {
        out += ",\"@SINGLE@\":\"@WAIT@\"}";
        return out;
    }
    out += ",\"@BATCH@\":[";
    bool first = true;
    for (const std::string& id : orders) {
        std::string esc;
        append_json_string(esc, id);
        if (!first) out += ',';
        out += esc;
        first = false;
    }
    out += "]}";
    return out;
}
"""

READY = r"""
    const int format = binary_format(options);
    {
        std::string ready = "{\"type\":\"ready\",\"protocolVersion\":" + std::to_string(kProtocolVersion);
        if (!options.name.empty()) {
            ready += ",\"name\":";
            detail::append_json_string(ready, options.name);
        }
        if (!options.version.empty()) {
            ready += ",\"version\":";
            detail::append_json_string(ready, options.version);
        }
        if (options.cache) *options.cache = MatchCache{};
        if (options.cache || options.match_info || options.match_chunks) {
            ready += ",\"capability\":";
            detail::append_json_string(ready, options.match_chunks ? kChunkCapability : kMatchCapability);
        }
        if (format >= 0) {
            ready += ",\"observationFormat\":";
            detail::append_json_string(ready, kBinaryNames[format]);
        }
        ready += '}';
        detail::write_line(ready);
    }
"""

INPUT = r"""
        const Value& tick_v = view["tick"];
        if (tick_v.kind() != Value::Kind::Int || tick_v.integer() < 0)
            return detail::fail("protocol_error", "tick is not a non-negative integer");
        const std::int64_t max_orders = view["@LIMIT@"].integer(-1);
        if (max_orders < 1 || max_orders > kMaxOrders)
            return detail::fail("protocol_error",
                                "@LIMIT@ out of range 1..@MAX@");
"""

OUTPUT = r"""
        if (!orders.empty()) {
            if (orders.size() > static_cast<std::size_t>(max_orders))
                return detail::fail("runtime_error",
                                    "orders exceed @LIMIT@");
            for (const std::string& id : orders) {
                if (id.empty())
                    return detail::fail("runtime_error", "empty order string");
                if (id == "@WAIT@")
                    return detail::fail(
                        "runtime_error",
                        "\"@WAIT@\" must not appear inside orders; return {} instead");
            }
        }

        const std::string act = detail::build_act(view, orders);
        if (act.size() > kMaxReplyBytes)
            return detail::fail("runtime_error", "act reply exceeds @BYTES@");
        detail::write_line(act);
"""
