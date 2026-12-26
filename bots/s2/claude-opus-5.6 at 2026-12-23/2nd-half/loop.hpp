// loop.hpp - protocol loop based on the SDK primitives, adds act.log lines
#pragma once
#include "ra_arena_bot.hpp"
#include <exception>
namespace loop {
using ra_arena::Value;
template <typename Decide, typename Logs>
int run(Decide&& decide, Logs&& logs, ra_arena::Options options) {
    namespace d = ra_arena::detail;
    d::platform_binary_stdio();
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);
    std::string line;
    for (;;) {
        auto st = d::read_line(std::cin, line, ra_arena::kMaxObservationBytes);
        if (st == d::line_status::eof) return 0;
        if (st != d::line_status::ok) return d::fail("protocol_error", "bad line before BOOT");
        if (line.empty()) continue;
        if (line == ra_arena::kBoot) break;
        return d::fail("protocol_error", "expected BOOT");
    }
    {
        std::string ready = "{\"type\":\"ready\",\"protocolVersion\":2,\"name\":";
        d::append_json_string(ready, options.name);
        ready += ",\"version\":";
        d::append_json_string(ready, options.version);
        ready += ",\"capability\":";
        d::append_json_string(ready, ra_arena::kMatchCapability);
        ready += '}';
        d::write_line(ready);
    }
    for (;;) {
        auto st = d::read_line(std::cin, line, ra_arena::kMaxObservationBytes);
        if (st == d::line_status::eof) return 0;
        if (st != d::line_status::ok) return d::fail("protocol_error", "bad observation line");
        if (line.empty()) continue;
        Value view;
        long long tick = 0;
        std::vector<std::string> orders;
        try {
            view = d::parser(line).run();
            tick = view["tick"].integer();
            if (options.cache) options.cache->apply(view);
            orders = decide(view);
        } catch (...) {
            if (view.is_null()) return d::fail("protocol_error", "invalid observation");
        }
        std::string act = "{\"type\":\"act\",\"tick\":" + std::to_string(tick) + ",\"actionIds\":[";
        bool first = true;
        for (auto& id : orders) {
            std::string esc;
            d::append_json_string(esc, id);
            if (act.size() + esc.size() > 15000) break;
            if (!first) act += ',';
            act += esc;
            first = false;
        }
        act += "]";
        std::string lg;
        for (auto& l : logs()) {
            std::string esc;
            d::append_json_string(esc, l);
            if (lg.size() + esc.size() > 900) break;
            if (!lg.empty()) lg += ',';
            lg += esc;
        }
        if (!lg.empty()) act += ",\"log\":[" + lg + "]";
        act += "}";
        d::write_line(act);
    }
}
}  // namespace loop
