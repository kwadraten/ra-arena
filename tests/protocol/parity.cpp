#include "ra_arena_bot.hpp"
#include <chrono>
#include <iostream>

using namespace ra_arena;

// Return a compact observation through a synthetic move. No simulation is run.
static std::pair<int, int> query(const Value& view, const MatchCache& cache) {
    if (view["units"].array().at(0)["health"].integer() != 60 ||
        (!view["enemies"].array().empty() && view["enemies"].array().at(0)["health"].integer() != 55))
        throw 3;
    const auto tank = cache.tech_allowed("MTNK");
    const auto grid = explored_cell_at(view, 12, 9);
    const auto tile = cell_sample(view, 12, 9).value_or(CellSample{});
    int x = cache.revision()
        + 8 * (cache.info()["mode"]["id"].string() == "navalwar")
        + 16 * cache.options()["mcvRedeploy"].boolean()
        + 32 * (tank == true) + 64 * (tank == false)
        + 128 * (cache.tech_allowed("ADOG") == true)
        + 256 * !view["enemies"].array().empty();
    int y = (grid.kind == 2)
        + 2 * (tile.visible == true) + 4 * (tile.visible == false)
        + 8 * (tile.live_kind == 5) + 16 * tile.gems_marked
        + 32 * (tile.object_name == "TREE") + 64 * (tile.overlay_name == "BRIDGE")
        + 128 * (cache.info()["effectiveFrame"].integer(-1) == view["frame"].integer())
        + 256 * tile.live_kind.has_value();
    return {x, y};
}

int main() {
    MatchCache cache;
    int calls = 0;
    return run([&](const Value& v) -> std::vector<std::string> {
        if (v["tick"].integer() != calls++) throw 1;
        auto start = std::chrono::steady_clock::now();
        auto result = query(v, cache);
        for (int i = 1; i < v["economy"]["credits"].integer(); ++i)
            if (query(v, cache) != result) throw 2;
        const auto elapsed = std::chrono::steady_clock::now() - start;
        std::cerr << std::chrono::duration_cast<std::chrono::nanoseconds>(elapsed).count() << '\n';
        return {request::move(calls-1, "u1", result.first, result.second)};
    }, {.cache=&cache, .match_chunks=true});
}
