// Synthetic fixture probe. Deploy only when every expected query succeeds.
#include "ra_arena_bot.hpp"

using namespace ra_arena;

bool matches_fixture(const MatchCache& cache, const Value& view) {
    const auto& info = cache.info();
    const auto mode = info["mode"]["id"].string();
    const auto state = info["objectiveState"].string();
    if (state == "available") {
        if (cache.objectives().array().empty()) return false;
        const auto& goal = cache.objectives().array().front();
        const bool first = view["frame"].integer() == 0;
        return goal["kind"].string() == (first ? "phase_transition" : "hold") &&
               goal["stage"].integer() == (first ? 1 : 2) &&
               goal["deadlineFrame"].integer() == (first ? 16 : 64);
    }
    const auto allowed = cache.tech_allowed("MTNK");
    const auto met = cache.prerequisites_met("MTNK");
    const auto affordable = cache.covers_base_price(view, "MTNK");
    if (mode == "custom")
        return state == "unknown" && !allowed.has_value() && !met.has_value() && !affordable.has_value();
    const auto* dog = cache.type("ADOG");
    return (mode == "battle" || mode == "duel" || mode == "navalwar") &&
           state == "none" && allowed == (mode != "navalwar") && met == false &&
           affordable == (mode != "battle") && dog && (*dog)["startingUnit"].is_boolean() &&
           (*dog)["startingUnit"].boolean() == (mode == "duel");
}

int main() {
    MatchCache cache;
    return run([&](const Value& view) -> std::vector<std::string> {
        if (matches_fixture(cache, view))
            for (const auto& candidate : view["actions"].array())
                if (candidate["kind"].string() == "deploy")
                    return {std::string(candidate["id"].string())};
        return {};
    }, Options::all(cache));
}
