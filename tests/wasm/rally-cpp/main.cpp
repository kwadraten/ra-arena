// Mirror tests/wasm/rally.mbt on the tactical fixture, including exact candidates.
#include "ra_arena_bot.hpp"

std::vector<std::string> decide(const ra_arena::Value& view) {
    std::vector<std::string> ids;
    if (view["frame"].integer() % 256 != 0) return ids;
    for (const auto& actor : view["units"].array()) {
        auto id = actor["id"].string();
        auto order = ra_arena::request::attack_march(static_cast<int>(view["tick"].integer()), id, 93, 106);
        for (const auto& action : view["actions"].array()) {
            if (action["kind"].string() == "attack_move" && action["unit"].string() == id &&
                action["x"].integer() == 93 && action["y"].integer() == 106) {
                order = action["id"].string();
                break;
            }
        }
        ids.push_back(order);
    }
    return ids;
}

int main() {
    return ra_arena::run(decide, {"rally-cpp", "1.0.0"});
}
