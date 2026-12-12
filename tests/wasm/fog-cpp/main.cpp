// Match the minimal MoonBit opening on a single-MCV map.
#include "ra_arena_bot.hpp"

int main() {
    ra_arena::MatchCache cache;
    return ra_arena::run([&](const ra_arena::Value& view) -> std::vector<std::string> {
        if (cache.info()["mode"]["id"].string() != "battle") throw 1;
        if (view["frame"].integer() == 0) {
            for (const auto& action : view["actions"].array())
                if (action["kind"].string() == "deploy")
                    return {std::string(action["id"].string())};
        }
        return {};
    }, {.name="fog-cpp", .version="1.0.0", .cache=&cache, .match_chunks=true});
}
