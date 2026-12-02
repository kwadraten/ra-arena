#pragma once

#include "ra_knowledge.hpp"
#include "ra_shared.hpp"

#include <cmath>

namespace ra_sparring {

inline int stars(const Value& unit) { return num(unit, "veterancy"); }

inline const Facts& combat_facts(const Value& row) {
    const auto type = text(row, "type"), category = text(row, "category");
    if (category == "building") return building_facts(type);
    if (category == "naval") return naval_facts(type);
    return facts(type);
}

inline bool armed(const Facts& f) {
    return std::any_of(f.vs.begin(), f.vs.end(), [](int vs) { return vs > 0; });
}

class Veterans {
    struct Service {
        std::string depot;
        int sent;
        int progress;
        int distance;
        int health;
    };
    std::unordered_map<std::string, Service> service_;
    int lastFrame_ = -1;

    static bool combatant(const Value& unit) {
        const auto& f = combat_facts(unit);
        return armed(f) && !one_of(f.role, {"miner", "agent", "transport", "mcv"}) &&
            !one_of(text(unit, "mode"), {"deployed", "repair"});
    }

    static int armor(const Value& row) {
        return static_cast<int>(target_class(text(row, "type"), text(row, "category")));
    }

    static bool exposed(Point pos, int targetClass, const std::vector<Value>& enemies) {
        return std::any_of(enemies.begin(), enemies.end(), [&](const Value& enemy) {
            const auto& weapon = combat_facts(enemy);
            const double reach = weapon.range + 2;
            return weapon.vs[targetClass] > 0 && dist2(pos, point(enemy)) <= reach * reach;
        });
    }

    static Point offset(Point from, Point toward, double tiles) {
        const double gap = std::sqrt(dist2(from, toward));
        if (gap == 0) return from;
        return {from.x + static_cast<int>(std::lround((toward.x - from.x) * tiles / gap)),
                from.y + static_cast<int>(std::lround((toward.y - from.y) * tiles / gap))};
    }

    void repair(const Value& view, Orders& orders, const std::vector<const Value*>& elites, int frame) {
        const auto& enemies = view["enemies"].array();
        std::vector<const Value*> depots;
        for (const auto& building : view["buildings"].array()) {
            if (combat_facts(building).kind == "repair") depots.push_back(&building);
        }
        bool needDepot = false;
        std::unordered_set<SV> occupied;
        for (const auto* elite : elites) {
            const auto& unit = *elite;
            if (text(unit, "category") != "vehicle" || !has_cap(unit, "enter")) continue;
            const SV id = text(unit, "id");
            const int health = num(unit, "health", 100);
            auto previous = service_.find(std::string(id));
            if (health >= 95 || (health > 75 && previous == service_.end())) {
                if (previous != service_.end()) service_.erase(previous);
                continue;
            }
            needDepot = true;
            if (previous != service_.end()) {
                auto& trip = previous->second;
                const auto* depot = object(view["buildings"], trip.depot);
                const int gap = depot ? dist2(point(unit), point(*depot)) : trip.distance;
                if (gap < trip.distance || health > trip.health) trip.progress = frame;
                trip.distance = gap;
                trip.health = health;
                if (depot && frame - trip.progress < 320 && !exposed(point(*depot), armor(unit), enemies) &&
                    !occupied.contains(trip.depot)) {
                    occupied.insert(trip.depot);
                    if (frame - trip.sent < 96 || gap <= 16) orders.reserve(id);
                    else if (orders.request("enter", unit, trip.depot)) trip.sent = frame;
                    continue;
                }
            }
            const Value* best = nullptr;
            int bestGap = 48 * 48 + 1;
            for (const auto* depot : depots) {
                const SV depotId = text(*depot, "id");
                if (occupied.contains(depotId) || exposed(point(*depot), armor(unit), enemies)) continue;
                if (previous != service_.end() && previous->second.depot == depotId &&
                    frame - previous->second.progress < 640) continue;
                const int gap = dist2(point(unit), point(*depot));
                if (gap < bestGap) { best = depot; bestGap = gap; }
            }
            if (best && orders.request("enter", unit, text(*best, "id"))) {
                const SV depotId = text(*best, "id");
                occupied.insert(depotId);
                service_.insert_or_assign(std::string(id), Service{std::string(depotId), frame, frame, bestGap, health});
            }
        }
        if (!needDepot || !depots.empty() || num(view["economy"], "credits") < 1600) return;
        for (const auto& p : view["production"].array()) {
            if (building_facts(text(p, "type")).kind == "repair") return;
        }
        for (const auto& action : view["actions"].array()) {
            if (text(action, "kind") == "produce" && text(action, "category") == "building" &&
                building_facts(text(action, "type")).kind == "repair" && orders.offer(action)) break;
        }
    }

public:
    void plan(const Value& view, Orders& orders) {
        const int frame = num(view, "frame", num(view, "tick") * 16);
        if (frame < lastFrame_) service_.clear();
        lastFrame_ = frame;
        std::erase_if(service_, [&](const auto& entry) { return !object(view["units"], entry.first); });
        std::vector<const Value*> elites;
        for (const auto& unit : view["units"].array()) {
            if (stars(unit) == 3 && combatant(unit)) elites.push_back(&unit);
        }
        if (elites.empty()) return;
        std::stable_sort(elites.begin(), elites.end(), [](const Value* a, const Value* b) {
            return num(*a, "health", 100) < num(*b, "health", 100);
        });
        repair(view, orders, elites, frame);

        const auto& enemies = view["enemies"].array();
        for (const auto* elite : elites) {
            const auto& unit = *elite;
            const auto& weapon = combat_facts(unit);
            if (!orders.remaining() || orders.busy(text(unit, "id")) || weapon.pad) continue;
            const Point here = point(unit);
            const Value* contact = nullptr;
            const Value* shot = nullptr;
            int closest = 20 * 20 + 1;
            int shotScore = -1;
            for (const auto& action : view["actions"].array()) {
                if (text(action, "kind") != "attack" || text(action, "unit") != text(unit, "id")) continue;
                const auto* enemy = object(view["enemies"], text(action, "target"));
                if (!enemy) continue;
                const int gap = dist2(here, point(*enemy));
                if (gap < closest && (gap <= weapon.range * weapon.range ||
                    combat_facts(*enemy).vs[armor(unit)] > 0)) {
                    contact = enemy;
                    closest = gap;
                }
                const int score = 100 - num(*enemy, "health", 100) + 35 * weapon.vs[armor(*enemy)];
                if (gap <= weapon.range * weapon.range && score > shotScore) {
                    shot = &action;
                    shotScore = score;
                }
            }
            if (!contact) continue;
            const Point enemy = point(*contact);
            const bool danger = exposed(here, armor(unit), enemies);
            const bool damaged = num(unit, "health", 100) <= 55;
            const Value* screen = nullptr;
            int screenGap = 9 * 9 + 1;
            for (const auto& ally : view["units"].array()) {
                if (stars(ally) == 3 || !combatant(ally) || combat_facts(ally).pad ||
                    orders.busy(text(ally, "id")) || num(ally, "health", 100) < 50 ||
                    (armor(unit) == 3) != (armor(ally) == 3) ||
                    (text(unit, "category") == "naval") != (text(ally, "category") == "naval") ||
                    combat_facts(ally).vs[armor(*contact)] == 0) continue;
                const int gap = dist2(here, point(ally));
                if (gap < screenGap) { screen = &ally; screenGap = gap; }
            }
            const bool screened = screen && dist2(point(*screen), enemy) + 4 < closest;
            if (screen && !screened) {
                const auto post = offset(here, enemy, std::min(4.0, std::sqrt(closest)));
                orders.request("attack_move", *screen, post);
            }
            if (!damaged && shot && (!danger || screened) && orders.offer(*shot)) {
                if (screened && danger && !orders.attack(*screen, text(*contact, "id")))
                    orders.reserve(text(*screen, "id"));
                continue;
            }
            if (danger || damaged) {
                const auto back = offset(here, enemy, -5);
                if (orders.request("move", unit, back)) continue;
            }
            if (screened && !danger && !damaged) {
                const Point post = offset(point(*screen), enemy, -3);
                if (dist2(post, enemy) < closest && !exposed(post, armor(unit), enemies) &&
                    orders.request("move", unit, post)) continue;
            }
            if (!orders.request("guard", unit)) orders.reserve(text(unit, "id"));
        }
    }
};

} // namespace ra_sparring
