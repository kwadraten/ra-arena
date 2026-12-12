// Synthetic Short Game terminal fixture. Deploy and sell the only yard.
#include "ra_arena_bot.hpp"

std::vector<std::string> decide(const ra_arena::Value& view) {
    for (const auto& action : view["actions"].array()) {
        const auto kind = action["kind"].string();
        if (kind == "deploy" || kind == "sell")
            return {std::string(action["id"].string())};
    }
    return {};
}

int main() {
    return ra_arena::run(decide, {.name="sell-cpp", .version="1.0.0", .match_chunks=true});
}
