#include "ra_arena_bot.hpp"

int main() {
    using namespace ra_arena;
    MatchCache cache;
    return run([&](const Value& v) -> std::vector<std::string> {
        if (!cache.info()["map"].is_null()) {
            const auto* tank = cache.type("MTNK");
            const auto* dog = cache.type("ADOG");
            auto mode = cache.info()["mode"]["id"].string();
            if (mode == "custom") {
                if (tank || dog || cache.info()["objectiveState"].string() != "unknown") throw 3;
            } else if (!tank || !dog ||
                (*tank)["access"].string() != (mode == "navalwar" ? "banned" : "allowed") ||
                (*dog)["startingUnit"].boolean() != (mode == "duel")) throw 4;
            return {};
        }
        const auto* rule = cache.type("PWR");
        const auto tick = v["tick"].integer();
        if (tick < 3) {
            if (!rule || (*rule)["price"].integer() != 500 ||
                cache.info()["mode"]["id"].string() != "navalwar" ||
                cache.options()["techLevel"].integer() != 10 ||
                (cache.type("FACT") != nullptr) != (tick == 2)) throw 1;
        } else if (rule || cache.type("FACT")) throw 2;
        return {};
    }, {.binary_superweapon_timers=true, .cache=&cache});
}
