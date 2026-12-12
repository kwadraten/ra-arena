#include "ra_arena_bot.hpp"

int main(int argc, char**) {
    using namespace ra_arena;
    MatchCache probe;
    auto apply = [&](std::string_view json) { return probe.apply(detail::parser(json).run()); };
    if (!apply(R"({"frame":0,"matchInfo":{"effectiveFrame":0,"revision":1,"typeRules":[{"code":"PWR"}]}})") ||
        apply(R"({"frame":16,"matchInfo":{"effectiveFrame":16,"revision":2,"typeRules":[{"code":"X"},{"code":"X"}]}})") ||
        apply(R"({"frame":16,"matchInfo":{"effectiveFrame":16,"revision":2,"baseRevision":1,"typeRules":[{"code":"X"},{"code":"PWR"}]}})") ||
        probe.revision() != 1 || !probe.type("PWR") || probe.type("X") ||
        !apply(R"({"frame":16,"matchInfo":{"effectiveFrame":16,"revision":2,"baseRevision":1,"typeRules":[{"code":"X"}]}})") ||
        probe.revision() != 2 || !probe.type("X")) return 9;
    MatchCache cache;
    return run([&](const Value& v) -> std::vector<std::string> {
        if (v["tick"].integer() == 40) {
            auto route = [&](int x, int height) { return survey_water(v,x,5,3,height,x,5,x+2,5).value(); };
            if (route(2,1).connected != true || route(6,1).connected != false ||
                route(10,1).connected.has_value() || route(10,1).sampled != 2 ||
                route(6,2).connected != true || route(6,2).water != 5 ||
                survey_water(v,0,0,512,512,0,0,1,1)) throw 7;
            return {};
        }
        if (cache.info()["role"].string() == "defender") {
            const auto& obj = cache.objectives().array().at(0);
            const bool start = v["tick"].integer() == 0;
            if (obj["kind"].string() != (start ? "phase_transition" : "hold") ||
                obj["deadlineFrame"].integer() != (start ? 16 : 64) ||
                obj["stage"].integer() != (start ? 1 : 2)) throw 5;
            return {};
        }
        if (!cache.info()["map"].is_null()) {
            const auto* tank = cache.type("MTNK");
            const auto* dog = cache.type("ADOG");
            auto mode = cache.info()["mode"]["id"].string();
            if (mode == "custom") {
                if (cache.covers_base_price(v, "MTNK") || cache.prerequisites_met("MTNK")) throw 6;
                if (tank || dog || cache.tech_allowed("MTNK").has_value() || cache.info()["objectiveState"].string() != "unknown") throw 3;
            } else if (!tank || !dog ||
                (*tank)["buildFrames"].integer() != 420 || (*tank)["buildLimit"].integer() != -2 ||
                (*tank)["factories"].array().at(0).string() != "vehicle" ||
                (*tank)["prerequisites"].array().at(0).string() != "POWER" ||
                !(*tank)["capabilities"].array().empty() ||
                cache.prerequisites_met("MTNK") != false ||
                cache.covers_base_price(v, "MTNK") != (mode != "battle") ||
                cache.tech_allowed("MTNK") != (mode != "navalwar") ||
                (*tank)["access"].string() != (mode == "navalwar" ? "banned" : "allowed") ||
                (*dog)["startingUnit"].boolean() != (mode == "duel")) throw 4;
            return {};
        }
        const auto* rule = cache.type("PWR");
        if (cache.tech_allowed("PWR") || cache.tech_allowed("FACT")) throw 8;
        const auto tick = v["tick"].integer();
        if (tick < 3) {
            if (!rule || (*rule)["price"].integer() != 500 ||
                cache.info()["mode"]["id"].string() != "navalwar" ||
                cache.options()["techLevel"].integer() != 10 ||
                (cache.type("FACT") != nullptr) != (tick == 2)) throw 1;
        } else if (rule || cache.type("FACT")) throw 2;
        return {};
    }, {.binary_superweapon_timers=true, .cache=&cache, .match_chunks=argc>1});
}
