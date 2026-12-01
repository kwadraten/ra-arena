// CnCNet/VERA live fixture: choose only offered actions, at most one per unit.
#include "ra_arena_bot.hpp"

#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

static std::vector<std::string> decide(const ra_arena::Value& view) {
    constexpr std::string_view kinds[] = {"scatter", "guard", "stop"};
    const auto kind = kinds[view["tick"].integer() % 3];
    std::unordered_map<std::string_view, std::string_view> offered;
    for (const auto& action : view["actions"].array()) {
        if (action["kind"].string() == kind && !action["id"].string().empty())
            offered.try_emplace(action["unit"].string(), action["id"].string());
    }
    std::vector<std::string> batch;
    const auto cap = view["maxOrdersPerStep"].integer(1);
    for (const auto& unit : view["units"].array()) {
        if (static_cast<long long>(batch.size()) >= cap) break;
        const auto id = unit["id"].string();
        if (const auto it = offered.find(id); !id.empty() && it != offered.end()) {
            batch.emplace_back(it->second);
            offered.erase(it);
        }
    }
    return batch;
}

int main() {
    return ra_arena::run(decide, {"cpp-live-batch", "1.0.0"});
}
