#include "ra_arena_bot.hpp"

int main(int argc, char** argv) {
    using namespace ra_arena;
#ifndef RA_ARENA_LEGACY_PROBE
    [[maybe_unused]] model::BotView old{{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},std::vector<model::OrderResult>{}};
    const auto survey = detail::parser(R"({"terrain":[{"x":3,"y":4,"kind":0,"siteFlags":1280,"deckZone":2,"height":4,"ore":0,"zones":[3]}]})").run();
    TerrainGrid g;
    detail::grid_decoder::from_json(survey, g);
    const auto* tile = g.ground_at(3,4);
    if (!tile || tile->build_blocked() != true || tile->object_blocks_build() != true ||
        tile->height != 4 || tile->deck_zone != 2 || tile->zones.size() != 1 || g.ground_at(3,5) ||
        GroundSample{}.build_blocked().has_value() || request::fire_ground(4,"u1",10,11) != "r:4:fire_ground:u1:10:11" ||
        request::turret_fire(4,"b2",10,11) != "r:4:turret_fire:b2:10:11") return 2;
    GroundSample site;
    if (site.land_site(survey, 3, 4) != LandSite::Unknown) return 2;
    site.site_flags = 256;
    if (site.land_site(survey, 3, 4, false) != LandSite::OutOfRange) return 2;
    site.site_flags = 256 | 2048;
    site.ore = 100;
    if (site.land_site(survey, 3, 4) != LandSite::Resource) return 2;
    MoveProgress progress;
    const auto stopped = detail::parser(R"({"id":"u1","x":3,"y":4,"mission":"Move","moving":false,"destinationX":9,"destinationY":8})").run();
    const auto receipts = detail::parser(R"([{"tick":1,"status":"admitted"},{"tick":2,"status":"admitted"},{"tick":3,"status":"admitted"},{"tick":4,"status":"admitted","event":"OrderRefused"}])").run();
    for (int i = 0; i < 4; ++i)
        if (progress.stalled(stopped, 9, 8, receipts[i]) != (i == 2)) return 2;
    if (progress.stalled(stopped, 8, 8, receipts[3])) return 2;
    const auto indexed = detail::parser(R"({"tick":8,"production":[{"type":"PWR","state":"ready"}],"actions":[{"kind":"place","id":"a8_0","x":3,"y":4,"type":"PWR","category":"building"}],"placeable":[{"type":"PWR","category":"building","keys":[2052,2054]}]})").run();
    const auto preview = detail::parser(R"({"tick":8,"placeable":[{"type":"PWR","category":"building","keys":[2051]}]})").run();
    const auto planned = find_placeable(preview, "PWR", 3, 4, 0);
    if (planned.cells.size() != 1 || !planned.cells.front().id.empty()) return 2;
    const auto first = find_placeable(indexed, "PWR", 3, 4, 256, 0, 1);
    const auto last = find_placeable(indexed, "PWR", 3, 4, 256, first.next, 1);
    if (!first.indexed || first.next == 0 || first.cells.size() != 1 ||
        first.cells[0].id != "a8_0" || last.cells.size() != 1 ||
        last.cells[0].id != "r:8:place:PWR:4:4" || last.next != 0 ||
        !find_placeable(indexed, "OTHER", 3, 4, 256).cells.empty()) return 2;
    if (model::BotView{}.max_orders_per_step != 1) return 2;
    if (request::superweapon(2, "S") != "r:2:superweapon:S" ||
        request::superweapon(2, "C", 9, 10) != "r:2:superweapon:C:9:10" ||
        request::board(2, "u1", "u2") != "r:2:board:u1:u2" ||
        request::stop(2, "u1") != "r:2:stop:u1" ||
        request::march_path(2, "u1", {{3, 4}, {10, 12}}) != "r:2:march_path:u1:3:4:10:12" ||
        request::attack_march_path(2, "u1", {{0, 7}, {511, 10}, {8, 6}}) != "r:2:attack_march_path:u1:0:7:511:10:8:6" ||
        request::guard_target(2, "u1", "u2") != "r:2:guard_target:u1:u2" ||
        request::set_rally(2, "b1", 0, 511) != "r:2:set_rally:b1:0:511")
        return 2;
    if (argc == 2 && std::string_view(argv[1]) == "extensions")
        return run([](const Value&) { return std::vector<std::string>{}; },
                   {.placeable = true, .command_events = true});
    if (argc == 3) {
        return run([&](const Value&) -> std::vector<std::string> {
            return std::vector<std::string>(std::stoi(argv[1]), argv[2]);
        });
    }
    if (argc == 2) {
        const int mask = std::stoi(argv[1]);
        return run([](const Value& v) -> std::vector<std::string> {
            if (v["tick"].integer() == 7) {
                const auto& job = v["productionJobs"][0];
                if (job["jobId"].string() != "j1" || job["products"][0].string() != "u7" ||
                    job["tick"].integer() != 5 || job["index"].integer() != 2) throw 1;
                const auto& event = v["identityEvents"][1];
                if (v["identityEvents"][0]["frame"].integer() != 96 || event["kind"].string() != "transformed" ||
                    event["fromId"].string() != "u4" || event["toId"].string() != "u5" ||
                    event["cause"].string() != "deploy" || event["frame"].integer() != 101 ||
                    v["buildings"][1]["passengers"][0].string() != "u7") throw 1;
            }
            if (v["tick"].integer() == 6) {
                const auto& ship = v["units"][0];
                const auto& plane = v["units"][1];
                if (ship["passengers"][0].string() != "u2" || ship["mission"].string() != "Move" ||
                    ship["passengerSizeUsed"].integer() != 3 || !ship["moving"].boolean() ||
                    ship["destinationX"].integer() != 7 || ship["destinationY"].integer() != 8 ||
                    !ship["reloading"].is_null() || plane["moving"].boolean(true) ||
                    !plane["reloading"].boolean() || plane["ammo"].integer(-1) != 0 ||
                    plane["maxAmmo"].integer() != 1 || !plane["passengers"].is_null()) throw 1;
            }
            return {};
        },
            {.binary_grid = bool(mask & 1), .binary_view = bool(mask & 2),
             .binary_veterancy = bool(mask & 4), .binary_map_knowledge = bool(mask & 8),
             .binary_superweapon_timers = bool(mask & 16), .binary_visuals = bool(mask & 32),
             .binary_unit_state = bool(mask & 64), .binary_identity = bool(mask & 128)});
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
