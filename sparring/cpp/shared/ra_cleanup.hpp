#pragma once

#include "ra_veterans.hpp"

#include <cmath>

namespace ra_sparring {

// Commit part of the army to reachable remnants, even while other houses fight.
class Cleanup {
    struct Assets {
        int buildings = 0;
        int industry = 0;
        int fighters = 0;
    };
    struct Assignment {
        std::string target;
        Point at{};
        int distance = 0;
        int health = 0;
        int progress = 0;
        int sent = 0;
        int retry = 0;
    };
    struct Opportunity {
        const Value* action;
        const Value* target;
        int distance;
        int score;
    };

    std::unordered_map<std::string, Assignment> assignments_;
    int lastFrame_ = -1;

    static bool threatened(const Value& actor, const std::vector<const Value*>& threats) {
        const int armor = static_cast<int>(target_class(text(actor, "type"), text(actor, "category")));
        for (const auto* enemy : threats) {
            const auto& f = combat_facts(*enemy);
            const double reach = f.range + 2;
            if (f.vs[armor] > 0 && dist2(point(actor), point(*enemy)) <= reach * reach) return true;
        }
        return false;
    }

public:
    void plan(const Value& view, Orders& orders) {
        const int frame = num(view, "frame", num(view, "tick") * 16);
        if (frame < lastFrame_) assignments_.clear();
        lastFrame_ = frame;
        if (frame < 3600) return;

        std::unordered_map<SV, Assets> houses;
        std::vector<const Value*> threats;
        for (const auto& enemy : view["enemies"].array()) {
            const auto& f = combat_facts(enemy);
            const bool fighting = armed(f) && f.role != "miner";
            if (fighting) threats.push_back(&enemy);
            const SV owner = text(enemy, "owner");
            if (owner.empty()) continue;
            auto& assets = houses[owner];
            if (f.isBuilding && f.kind != "wall") {
                ++assets.buildings;
                assets.industry += one_of(f.kind, {"conyard", "production", "dock", "radar"});
            } else if (!f.isBuilding) {
                assets.fighters += fighting;
            }
        }

        std::unordered_map<SV, const Value*> remnants;
        for (const auto& enemy : view["enemies"].array()) {
            const auto house = houses.find(text(enemy, "owner"));
            if (house == houses.end()) continue;
            const auto& assets = house->second;
            if (assets.buildings > 4 || assets.fighters > 2 ||
                (assets.buildings > 2 && assets.industry > 1)) continue;
            const auto& f = combat_facts(enemy);
            if (f.kind == "wall" || (!f.isBuilding && f.role != "mcv" && assets.buildings != 0)) continue;
            remnants.emplace(text(enemy, "id"), &enemy);
        }

        std::unordered_map<SV, const Value*> attackers;
        for (const auto& unit : view["units"].array()) {
            const auto& f = combat_facts(unit);
            if (stars(unit) == 3 || !armed(f) || f.pad || one_of(f.role, {"miner", "transport", "mcv", "agent"}) ||
                num(unit, "health", 100) < 45 || one_of(text(unit, "mode"), {"deployed", "repair"})) continue;
            attackers.emplace(text(unit, "id"), &unit);
        }
        std::erase_if(assignments_, [&](const auto& entry) {
            return !attackers.contains(entry.first) || !remnants.contains(entry.second.target);
        });
        if (remnants.empty() || attackers.empty()) return;

        std::unordered_map<SV, Opportunity> best;
        for (const auto& action : view["actions"].array()) {
            if (text(action, "kind") != "attack") continue;
            const SV unitId = text(action, "unit"), targetId = text(action, "target");
            const auto actor = attackers.find(unitId), target = remnants.find(targetId);
            if (actor == attackers.end() || target == remnants.end()) continue;
            const auto& u = *actor->second;
            const auto& e = *target->second;
            const Point at = point(e);
            const int distance = static_cast<int>(std::sqrt(dist2(point(u), at)));
            const int health = num(e, "health", 100);
            auto previous = assignments_.find(std::string(unitId));
            const bool same = previous != assignments_.end() && previous->second.target == targetId &&
                (!combat_facts(e).isBuilding || previous->second.at == at);
            if (same) {
                auto& assignment = previous->second;
                if (distance < assignment.distance || health < assignment.health) {
                    assignment.progress = frame;
                    assignment.distance = distance;
                    assignment.health = health;
                }
                if (assignment.retry > frame) continue;
                if (!assignment.retry && frame - assignment.progress >= 240) {
                    assignment.retry = frame + 480;
                    continue;
                }
            }
            const auto& assets = houses.at(text(e, "owner"));
            const auto& f = combat_facts(e);
            const int score = 150 - assets.buildings * 12 - assets.fighters * 15 - distance * 2
                + (100 - health) / 4 + (f.role == "mcv" || f.kind == "conyard" ? 16 : 0)
                + (same ? 16 : 0);
            const auto existing = best.find(unitId);
            if (score > 0 && (existing == best.end() || score > existing->second.score))
                best.insert_or_assign(unitId, Opportunity{&action, &e, distance, score});
        }

        std::vector<Opportunity> opportunities;
        for (const auto& [id, candidate] : best) {
            if (!threatened(*attackers.at(id), threats) ||
                candidate.distance <= combat_facts(*attackers.at(id)).range + 1)
                opportunities.push_back(candidate);
        }
        std::sort(opportunities.begin(), opportunities.end(), [&](const Opportunity& a, const Opportunity& b) {
            const bool aVeteran = stars(*attackers.at(text(*a.action, "unit"))) == 1;
            const bool bVeteran = stars(*attackers.at(text(*b.action, "unit"))) == 1;
            if (aVeteran != bVeteran) return aVeteran;
            if (a.score != b.score) return a.score > b.score;
            return text(*a.action, "unit") < text(*b.action, "unit");
        });

        int available = std::clamp(static_cast<int>(attackers.size()) / 3, 1, 6);
        for (const auto& candidate : opportunities) {
            if (!available || !orders.remaining()) break;
            const SV id = text(*candidate.action, "unit");
            const auto& unit = *attackers.at(id);
            const auto& target = *candidate.target;
            const SV targetId = text(target, "id");
            auto previous = assignments_.find(std::string(id));
            const bool continuing = previous != assignments_.end() && previous->second.target == targetId &&
                (!combat_facts(target).isBuilding || previous->second.at == point(target)) && !previous->second.retry;
            if (continuing && frame - previous->second.sent < 64 && !orders.busy(id)) {
                orders.reserve(id);
            } else if (orders.offer(*candidate.action)) {
                const int health = num(target, "health", 100);
                if (continuing) previous->second.sent = frame;
                else assignments_.insert_or_assign(std::string(id), Assignment{
                    std::string(targetId), point(target), candidate.distance, health, frame, frame, 0});
            } else {
                continue;
            }
            --available;
        }
    }
};

} // namespace ra_sparring
