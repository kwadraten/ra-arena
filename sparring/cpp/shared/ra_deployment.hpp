#ifndef RA_SPARRING_DEPLOYMENT_HPP
#define RA_SPARRING_DEPLOYMENT_HPP

#include "ra_knowledge.hpp"
#include "ra_shared.hpp"

#include <unordered_map>

namespace ra_sparring {

class Deployment {
    struct Station {
        Point at;
        int changed;
        int contact;
    };

    std::unordered_map<std::string, Station> stations_;
    std::unordered_map<std::string, int> nextDeploy_;
    int frame_ = -1;

public:
    bool stationed(SV id) const { return stations_.contains(std::string(id)); }

    void plan(const Value& view, Orders& orders, const ra_arena::TerrainGrid& grid) {
        const int frame = num(view, "frame", num(view, "tick") * 16);
        if (frame < frame_) {
            stations_.clear();
            nextDeploy_.clear();
        }
        frame_ = frame;
        const auto& own = view["units"].array();
        const auto& enemies = view["enemies"].array();
        std::unordered_map<SV, const Value*> units, offers;
        for (const auto& u : own) units.emplace(text(u, "id"), &u);
        for (const auto& a : view["actions"].array()) {
            if (text(a, "kind") == "deploy") offers.emplace(text(a, "unit"), &a);
        }
        std::erase_if(nextDeploy_, [&](const auto& entry) { return !units.contains(entry.first); });
        std::erase_if(stations_, [&](const auto& entry) {
            auto it = units.find(entry.first);
            return it == units.end() || (text(*it->second, "type") != "SCHD" &&
                dist2(point(*it->second), entry.second.at) > 2);
        });

        for (const auto& u : own) {
            const SV type = text(u, "type"), id = text(u, "id");
            if (!one_of(type, {"E1", "GGI", "DESO", "SCHP", "SCHD", "YURI", "YURIPR", "CAOS", "SMIN"})) continue;
            const std::string key(id);
            const auto offer = offers.find(id);
            const Point at = point(u);
            const auto next = nextDeploy_.find(key);
            const bool ready = next == nextDeploy_.end() || frame >= next->second;
            const auto targetCount = [&](int radius, auto eligible) {
                return std::count_if(enemies.begin(), enemies.end(), [&](const Value& e) {
                    return dist2(at, point(e)) <= radius * radius && eligible(e);
                });
            };
            const auto infantry = [](const Value& e) { return text(e, "category") == "infantry" && facts(text(e, "type")).vs[0] > 0; };
            const auto armor = [](const Value& e) { return text(e, "category") == "vehicle" && target_class(text(e, "type"), "vehicle") != Target::Air; };
            const auto air = [](const Value& e) { return target_class(text(e, "type"), text(e, "category")) == Target::Air; };

            if (one_of(type, {"YURI", "YURIPR", "CAOS", "SMIN"})) {
                if (offer == offers.end()) continue;
                if (!ready) continue;
                bool useful = false;
                if (type == "CAOS") useful = targetCount(3, armor) + targetCount(3, infantry) >= 2;
                else if (type == "SMIN") {
                    for (int dy = -4; dy <= 4 && !useful; ++dy)
                        for (int dx = -4; dx <= 4 && !useful; ++dx)
                            useful = grid.kind_at(at.x + dx, at.y + dy) == 5;
                    useful = useful && targetCount(8, [&](const Value& e) { return infantry(e) || armor(e); }) == 0;
                } else useful = targetCount(2, infantry) >= 2;
                if (type != "SMIN") {
                    useful = useful && std::none_of(own.begin(), own.end(), [&](const Value& ally) {
                        return &ally != &u && dist2(at, point(ally)) <= (type == "CAOS" ? 16 : 9) &&
                            (type == "CAOS" || text(ally, "category") == "infantry");
                    });
                }
                if (useful && orders.offer(*offer->second)) nextDeploy_[key] = frame + 150;
                continue;
            }

            auto held = stations_.find(key);
            if (type == "SCHD" && held == stations_.end()) {
                if (!ready) {
                    orders.reserve(id);
                    continue;
                }
                held = stations_.emplace(key, Station{at, frame, frame}).first;
            }
            const bool deployed = held != stations_.end();
            bool unsafe = false;
            bool contact = false;
            if (type == "E1") {
                contact = targetCount(5, infantry) > 0;
                unsafe = targetCount(2, armor) > 0;
            } else if (type == "GGI") {
                contact = targetCount(8, armor) + targetCount(8, air) > 0;
                unsafe = targetCount(3, infantry) >= 2 && !contact;
            } else if (type == "DESO") {
                contact = targetCount(7, infantry) >= 2 || (deployed && targetCount(7, infantry) > 0);
                unsafe = std::any_of(own.begin(), own.end(), [&](const Value& ally) {
                    return &ally != &u && dist2(at, point(ally)) <= 100 &&
                        (text(ally, "category") == "infantry" ||
                         one_of(facts(text(ally, "type")).role, {"miner", "mcv"}));
                });
            } else {
                contact = targetCount(12, [](const Value& e) { return text(e, "category") == "building"; }) > 0;
                unsafe = targetCount(5, armor) + targetCount(6, air) > 0;
            }
            if (num(u, "health", 100) <= 20) unsafe = true;
            if (deployed && contact && !unsafe) held->second.contact = frame;
            const bool toggle = deployed
                ? unsafe || (frame - held->second.contact >= 160 && frame - held->second.changed >= 160)
                : ready && contact && !unsafe;
            if (toggle && offer != offers.end() && orders.offer(*offer->second)) {
                if (deployed) {
                    stations_.erase(held);
                    nextDeploy_[key] = frame + 75;
                } else {
                    stations_.emplace(key, Station{at, frame, frame});
                }
            } else if (deployed) {
                orders.reserve(id);
            }
        }
    }
};

} // namespace ra_sparring
#endif
