// Trusted local v2 opponent for check-scrimmage.py. Only packaged C++
// seats can request binary observations. Deploy so the review covers p2.
#include "ra_arena_bot.hpp"

#include <string>
#include <vector>

static std::vector<std::string> decide(const ra_arena::Value& view) {
    for (const auto& action : view["actions"].array()) {
        if (action["kind"].string() == "deploy")
            return {std::string(action["id"].string())};
    }
    return {};
}

int main() {
    return ra_arena::run(decide, {"json-opponent", "1.0.0"});
}
