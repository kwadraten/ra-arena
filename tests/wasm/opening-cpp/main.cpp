// Mirror the MoonBit opening on the Battle fixture, using only the public view.
#include "ra_arena_bot.hpp"
#include <utility>

using namespace ra_arena;
using Orders = std::vector<std::string>;

static Orders opening(const Value& v) {
    const auto& actions = v["actions"].array();
    const auto& buildings = v["buildings"].array();
    const int frame = static_cast<int>(v["frame"].integer());
    if (buildings.empty()) {
        for (const auto& a : actions)
            if (!frame && a["kind"].string() == "deploy") return {std::string(a["id"].string())};
        return {};
    }
    const auto& base = buildings.front();
    const bool building = buildings.size() < 3;
    if (!building) {
        for (const auto& u : v["units"].array()) {
            if (u["category"].string() != "infantry") continue;
            if (frame % 1024) return {};
            int x = static_cast<int>(u["x"].integer());
            int y = static_cast<int>(u["y"].integer());
            for (int dx : {5, 4, 3, 2, -5, -4, -3, -2}) {
                const int land = explored_cell_at(v, x + dx, y).kind;
                if (land != 0 && land != 1 && land != 7) continue;
                for (const auto& a : actions)
                    if (a["kind"].string() == "move" && a["unit"].string() == u["id"].string() &&
                        a["x"].integer() == x + dx && a["y"].integer() == y)
                        return {std::string(a["id"].string())};
                return {request::march(static_cast<int>(v["tick"].integer()), u["id"].string(), x + dx, y)};
            }
            return {};
        }
    }
    for (const auto& p : v["production"].array()) {
        if (p["category"].string() != (building ? "building" : "infantry") ||
            p["state"].string() == "queued") continue;
        if (!building || p["state"].string() != "ready") return {};
        // The WASM placement query scans its bounded rectangle in row-major order.
        std::pair<int, int> best{512, 512};
        Orders result;
        for (const auto& a : actions) {
            if (a["kind"].string() != "place" || a["type"].string() != p["type"].string()) continue;
            int x = static_cast<int>(a["x"].integer()), y = static_cast<int>(a["y"].integer());
            auto dx = x - base["x"].integer(), dy = y - base["y"].integer();
            if (dx < -6 || dx > 8 || dy < -6 || dy > 8 || std::pair{y, x} >= best) continue;
            best = {y, x};
            result = {std::string(a["id"].string())};
        }
        return result;
    }
    const auto product = !building ? "E1" : buildings.size() == 1 ? "GAPOWR" : "GAPILE";
    for (const auto& a : actions)
        if (a["kind"].string() == "produce" && a["type"].string() == product)
            return {std::string(a["id"].string())};
    return {};
}

int main() {
    MatchCache cache;
    return run(opening, {.name="opening-cpp", .version="1.0.0", .cache=&cache, .match_chunks=true});
}
