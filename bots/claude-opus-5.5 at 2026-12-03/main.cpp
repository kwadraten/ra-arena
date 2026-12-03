// redhammer - RA Arena C++20 bot (Soviet / Russia).
// Protocol loop adapted from the SDK so that act.log can be attached and any
// strategy exception degrades to a harmless "wait" instead of a forfeit.

#include "bot.hpp"

#include <iostream>

namespace {

constexpr const char* kName = "redhammer";
constexpr const char* kVersion = "1.0.0";

std::string build_act(long long tick, const std::vector<std::string>& orders, const std::vector<std::string>& logs) {
    std::string out = "{\"type\":\"act\",\"tick\":";
    out += std::to_string(tick);
    if (orders.empty()) {
        out += ",\"actionId\":\"wait\"";
    } else {
        out += ",\"actionIds\":[";
        for (size_t i = 0; i < orders.size(); ++i) {
            if (i) out += ',';
            ra_arena::detail::append_json_string(out, orders[i]);
        }
        out += ']';
    }
    if (!logs.empty() && !orders.empty()) {
        // log is only accepted alongside v2 replies; keep it small.
        std::string lg = ",\"log\":[";
        size_t budget = 3000;
        bool first = true;
        for (const auto& l : logs) {
            std::string piece;
            ra_arena::detail::append_json_string(piece, l.substr(0, 400));
            if (piece.size() + 1 > budget) break;
            budget -= piece.size() + 1;
            if (!first) lg += ',';
            lg += piece;
            first = false;
        }
        lg += ']';
        if (!first) out += lg;
    }
    out += '}';
    return out;
}

}  // namespace

int main() {
    using namespace ra_arena;
    detail::platform_binary_stdio();
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    std::string line;
    for (;;) {
        const auto st = detail::read_line(std::cin, line, kMaxObservationBytes);
        if (st == detail::line_status::eof) return 0;
        if (st == detail::line_status::truncated) return detail::fail("protocol_error", "incomplete final line");
        if (st == detail::line_status::too_long) return detail::fail("protocol_error", "oversized line before BOOT");
        if (line.empty()) continue;
        if (line == "BOOT") break;
        return detail::fail("protocol_error", "expected BOOT");
    }
    static rh::Bot bot;  // construct before ready (allocations happen here)
    {
        std::string ready = "{\"type\":\"ready\",\"protocolVersion\":2,\"name\":\"";
        ready += kName;
        ready += "\",\"version\":\"";
        ready += kVersion;
        ready += "\"}";
        detail::write_line(ready);
    }
    for (;;) {
        const auto st = detail::read_line(std::cin, line, kMaxObservationBytes);
        if (st == detail::line_status::eof) return 0;
        if (st == detail::line_status::truncated) return detail::fail("protocol_error", "incomplete final line");
        if (st == detail::line_status::too_long) return detail::fail("protocol_error", "observation exceeds 1 MiB");
        if (line.empty()) continue;
        Value view;
        try {
            view = detail::parser(line).run();
        } catch (...) {
            return detail::fail("protocol_error", "invalid observation");
        }
        const Value& tick_v = view["tick"];
        if (tick_v.kind() != Value::Kind::Int || tick_v.integer() < 0)
            return detail::fail("protocol_error", "tick is not a non-negative integer");
        long long tick = tick_v.integer();
        long long max_orders = view["maxOrdersPerStep"].integer(1);
        if (max_orders < 1) max_orders = 1;

        std::vector<std::string> orders, logs;
        try {
            bot.step(view, orders, logs);
        } catch (const std::exception& ex) {
#ifdef RH_DEBUG
            std::cerr << "step " << tick << " exception: " << ex.what() << "\n";
#endif
            (void)ex;
            orders.clear();
            logs.clear();
        } catch (...) {
            orders.clear();
            logs.clear();
        }
        // final safety filtering
        std::vector<std::string> clean;
        for (auto& o : orders) {
            if (o.empty() || o == "wait") continue;
            if (static_cast<long long>(clean.size()) >= max_orders) break;
            clean.push_back(std::move(o));
        }
        std::string act = build_act(tick, clean, logs);
        if (act.size() > kMaxReplyBytes) act = build_act(tick, clean, {});
        while (act.size() > kMaxReplyBytes && !clean.empty()) {
            clean.pop_back();
            act = build_act(tick, clean, {});
        }
        detail::write_line(act);
    }
}
