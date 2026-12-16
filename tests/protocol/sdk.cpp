#include "ra_arena_bot.hpp"

int main(int argc, char** argv) {
    using namespace ra_arena;
#ifndef RA_ARENA_LEGACY_PROBE
    if (model::BotView{}.max_orders_per_step != 1) return 2;
    if (request::superweapon(2, "S") != "r:2:superweapon:S" ||
        request::superweapon(2, "C", 9, 10) != "r:2:superweapon:C:9:10" ||
        request::stop(2, "u1") != "r:2:stop:u1" ||
        request::march_path(2, "u1", {{3, 4}, {10, 12}}) != "r:2:march_path:u1:3:4:10:12" ||
        request::attack_march_path(2, "u1", {{0, 7}, {511, 10}, {8, 6}}) != "r:2:attack_march_path:u1:0:7:511:10:8:6" ||
        request::guard_target(2, "u1", "u2") != "r:2:guard_target:u1:u2" ||
        request::set_rally(2, "b1", 0, 511) != "r:2:set_rally:b1:0:511")
        return 2;
    if (argc == 3) {
        return run([&](const Value&) -> std::vector<std::string> {
            return std::vector<std::string>(std::stoi(argv[1]), argv[2]);
        });
    }
    if (argc == 2) {
        const int mask = std::stoi(argv[1]);
        return run([](const Value&) -> std::vector<std::string> { return {}; },
            {.binary_grid = bool(mask & 1), .binary_view = bool(mask & 2),
             .binary_veterancy = bool(mask & 4), .binary_map_knowledge = bool(mask & 8),
             .binary_superweapon_timers = bool(mask & 16), .binary_visuals = bool(mask & 32)});
    }
#endif
    int frame = 0;
    return run([&](const Value& v) -> std::vector<std::string> {
        ++frame;
#ifndef RA_ARENA_LEGACY_PROBE
        if (frame == 5 && (v["enemySuperweaponTimers"][0]["displaySecondsRemaining"].integer() != 17 ||
                v["enemyProjectiles"][0]["y"].integer() != 240)) throw 1;
#endif
        const auto& u = v["units"][0];
        if (v["frame"].integer() != 32 || v["rally"][1].integer() != 10 ||
            v["economy"]["credits"].integer() != 500 || u["veterancy"].integer(-1) != (frame == 1 ? -1 : 3) ||
            u["capabilities"][1].string() != "attack_march" || !u["cargo"].is_null() ||
            v["buildings"][0]["capacity"].integer() != 4 || v["enemies"][0]["owner"].string() != "red" ||
            v["neutralBuildings"][0]["id"].string() != "n1" || v["actions"][1]["target"].string() != "e1" ||
            v["production"][0]["progress"].integer() != 10 || !v["players"][0]["own"].boolean() ||
            v["superweapons"][0]["target"].string() != "cell" || v["allies"][0]["veterancy"].integer(-1) != (frame < 3 ? -1 : 1) ||
            v["exploredTerrain"][0]["cells"].string() != (frame < 3 ? "" : "lf2") || !v["terrain"][0]["gems"].boolean() ||
            v["superweaponTimers"][0]["framesRemaining"].integer(-1) != (frame < 4 ? -1 : 0))
            throw 1;
#ifdef RA_ARENA_LEGACY_PROBE
        return {"r:2:march:" + std::string(u["id"].string()) + ":9:10"};
#else
        return {request::march(2, u["id"].string(), 9, 10)};
#endif
#ifdef RA_ARENA_LEGACY_PROBE
    }, {.binary_superweapon_timers = true});
#else
    }, {.binary_visuals = true});
#endif
}
