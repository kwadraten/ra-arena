#include "ra_arena_bot.hpp"

int main() {
    ra_arena::MatchCache cache;
    return ra_arena::run([&](const ra_arena::Value& view) -> std::vector<std::string> {
        const auto mode = cache.info()["mode"]["id"].string();
        const auto* dog = cache.type("ADOG");
        if (!dog || (*dog)["startingUnit"].boolean() != (mode == "duel") ||
            cache.tech_allowed("MTNK") != (mode != "navalwar") ||
            cache.prerequisites_met("MTNK") != false ||
            cache.covers_base_price(view, "MTNK") != true ||
            cache.covers_base_price(view, "CARRIER") != false ||
            cache.tech_allowed("UNKNOWN").has_value()) throw 1;
        if (view["frame"].integer() == 0) {
            for (const auto& action : view["actions"].array())
                if (action["kind"].string() == "deploy")
                    return {std::string(action["id"].string())};
        }
        return {};
    }, {.name="access-cpp", .version="1.0.0", .cache=&cache, .match_chunks=true});
}
