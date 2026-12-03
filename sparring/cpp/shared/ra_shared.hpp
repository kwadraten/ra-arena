#ifndef RA_SPARRING_SHARED_HPP
#define RA_SPARRING_SHARED_HPP

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <initializer_list>
#include <string>
#include <string_view>
#include <unordered_set>
#include <utility>
#include <vector>

namespace ra_sparring {
using Value = ra_arena::Value;
using SV = std::string_view;

inline SV text(const Value& object, SV key) { return object[key].string(); }
inline int num(const Value& object, SV key, int fallback = 0) {
    return static_cast<int>(object[key].integer(fallback));
}
inline bool one_of(SV value, std::initializer_list<SV> choices) {
    return std::find(choices.begin(), choices.end(), value) != choices.end();
}
struct Point { int x{}, y{}; friend bool operator==(Point, Point) = default; };
inline Point point(const Value& object) { return {num(object, "x"), num(object, "y")}; }
inline int dist2(Point a, Point b) { int x = a.x - b.x, y = a.y - b.y; return x*x + y*y; }
inline Point rally(const Value& view) {
    auto& field = view["rally"];
    return {static_cast<int>(field[0].integer(52)), static_cast<int>(field[1].integer(52))};
}
inline const Value* object(const Value& v, SV key) {
    for (const auto& row : v.array()) if (text(row, "id") == key) return &row;
    return nullptr;
}
inline bool has_cap(const Value& actor, SV kind) {
    for (const auto& cap : actor["capabilities"].array()) if (cap.string() == kind) return true;
    return false;
}
inline bool production_order(SV kind) {
    return one_of(kind, {"produce", "hold", "resume", "cancel", "place"});
}

// Mirrors the public conflict/parameter checks in BotSession/NativeView.
// Construct once per decision and discard it: never retain aliases or IDs in Orders.
struct Orders {
    explicit Orders(const Value& view, const ra_arena::TerrainGrid* grid = nullptr)
        : view_(view), grid_(grid), max_(std::clamp(num(view, "maxOrdersPerStep", 1), 1, 128)),
          prefix_("r:" + std::to_string(num(view, "tick")) + ":") {}

    bool offer(const Value& action) {
        const SV id = text(action, "id"), kind = text(action, "kind");
        if (id.empty() || id == "wait" || kind.empty() || kind == "wait") return false;
        if (production_order(kind)) {
            const auto cat = text(action, "category");
            if (cat.empty()) return false;
            return add(std::string(id), "p:" + std::string(cat));
        }
        if (kind == "sell_wall") {
            const Point at = point(action);
            return add(std::string(id), "w:" + std::to_string(at.x) + ":" + std::to_string(at.y));
        }
        if (kind == "superweapon") return add(std::string(id), "s:");
        const SV actor = text(action, kind == "detonate" ? "target" : "unit");
        if (actor.empty()) return false;
        return add(std::string(id), key(actor));
    }
    bool request(SV kind, const Value& actor) {
        if (!one_of(kind, {"stop", "scatter", "guard", "primary_factory", "power_toggle"})) return false;
        return request_token(kind, actor, {});
    }
    bool march(bool attack, const Value& actor, Point target) {
        const SV kind = attack ? "attack_march" : "march";
        if (!has_cap(actor, kind) || target == point(actor) ||
            target.x < 0 || target.x > 511 || target.y < 0 || target.y > 511) return false;
        return (view_["exploredTerrain"].is_array() || sampled(target)) &&
            request_token(kind, actor, ":" + std::to_string(target.x) + ":" + std::to_string(target.y));
    }
    bool request(SV kind, const Value& actor, Point target) {
        if (!one_of(kind, {"move", "attack_move", "guard_cell", "set_rally"}) ||
            target.x < 0 || target.x > 511 || target.y < 0 || target.y > 511) return false;
        if (one_of(kind, {"move", "attack_move"})) {
            // A capability is not proof that a particular cell is reachable.
            // Project the proposed waypoint onto a legal offer from this step.
            const Point start = point(actor);
            const Value* chosen = nullptr;
            int score = dist2(start, target);
            for (const auto& a : view_["actions"].array()) {
                if (text(a, "kind") != kind || text(a, "unit") != text(actor, "id")) continue;
                const Point p = point(a);
                const int d = dist2(p, target);
                if (d < score || (d == score && chosen && text(a, "id") < text(*chosen, "id"))) {
                    chosen = &a;
                    score = d;
                }
            }
            return chosen && offer(*chosen);
        }
        if (!sampled(target)) return false;
        return request_token(kind, actor, ":" + std::to_string(target.x) + ":" + std::to_string(target.y));
    }
    bool request(SV kind, const Value& actor, SV target) {
        if (!one_of(kind, {"move_target", "attack_move_target", "guard_target", "enter", "garrison", "plant_c4", "recycle", "set_archive"}) ||
            target.empty() || target == text(actor, "id")) return false;
        if (kind == "attack_move_target") {
            // The same attack predicate guards this request in VERA. A
            // capability alone does not verify the selected actor/target pair.
            for (const auto& a : view_["actions"].array()) {
                if (text(a, "kind") == "attack" && text(a, "unit") == text(actor, "id") &&
                    text(a, "target") == target)
                    return request_token(kind, actor, ":" + std::string(target));
            }
            return false;
        }
        const auto* ownBuilding = object(view_["buildings"], target);
        const auto* ownUnit = object(view_["units"], target);
        const auto* enemy = object(view_["enemies"], target);
        const auto* neutral = object(view_["neutralBuildings"], target);
        const bool allowed = kind == "guard_target" ? ownBuilding || ownUnit :
            one_of(kind, {"enter", "recycle"}) ? ownBuilding && text(*ownBuilding, "category") == "building" :
            kind == "plant_c4" ? enemy && text(*enemy, "category") == "building" :
            kind == "garrison" ? (ownBuilding && text(*ownBuilding, "category") == "building") ||
                (neutral && text(*neutral, "category") == "building") : ownBuilding || ownUnit || enemy || neutral;
        return allowed && request_token(kind, actor, ":" + std::string(target));
    }
    bool attack(const Value& actor, SV target) {
        for (const auto& a : view_["actions"].array())
            if (text(a, "kind") == "attack" && text(a, "unit") == text(actor, "id") &&
                text(a, "target") == target) return offer(a);
        return false;
    }
    void plan_superweapons() {
        for (const auto& timer : view_["superweaponTimers"].array()) {
            // The timer is advisory. The host's separate offer also checks
            // online status, targeting mode and any other launch restrictions.
            if (text(timer, "state") != "ready") continue;
            const SV type = text(timer, "type");
            const auto& offers = view_["superweapons"].array();
            const auto allowed = std::find_if(offers.begin(), offers.end(), [type](const Value& offer) {
                return text(offer, "type") == type && text(offer, "target") == "cell";
            });
            if (allowed == offers.end()) continue;
            const auto& enemies = view_["enemies"].array();
            const auto near_enemy = [&enemies](Point at, int radius) {
                return std::any_of(enemies.begin(), enemies.end(), [&](const Value& enemy) {
                    return dist2(at, point(enemy)) <= radius * radius;
                });
            };
            const auto launch = [&](Point at) {
                return sampled(at) && add(prefix_ + "superweapon:" + std::string(type) + ":"
                    + std::to_string(at.x) + ":" + std::to_string(at.y), "s:");
            };
            if (type == "IronCurtainSpecial") {
                for (const auto& unit : view_["units"].array()) {
                    if (text(unit, "category") == "vehicle" && near_enemy(point(unit), 8) && launch(point(unit)))
                        return;
                }
            } else if (type == "ForceShieldSpecial") {
                for (const auto& building : view_["buildings"].array()) {
                    if (one_of(text(building, "type"), {"GACNST", "NACNST", "YACNST"}) &&
                        near_enemy(point(building), 8) && launch(point(building)))
                        return;
                }
            } else if (type == "NukeSpecial" || type == "LightningStormSpecial") {
                for (const auto& enemy : enemies) {
                    if (text(enemy, "category") == "building" && launch(point(enemy))) return;
                }
            }
        }
    }
    int size() const { return static_cast<int>(out_.size()); }
    int remaining() const { return max_ - size(); }
    bool busy(SV actor) const { return used_.contains(key(actor)); }
    void reserve(SV actor) { used_.insert(key(actor)); }
    std::vector<std::string> take() { return std::move(out_); }

private:
    const Value& view_;
    const ra_arena::TerrainGrid* grid_;
    int max_;
    std::string prefix_;
    std::unordered_set<std::string> used_;
    std::unordered_set<int> marchCells_;
    std::vector<std::string> out_;

    // Requests need a cell of this step's sample; remembered cells never count.
    bool sampled(Point target) {
        if (grid_) return grid_->present(target.x, target.y);
        if (marchCells_.empty()) {
            for (const auto& cell : view_["terrain"].array()) {
                const Point p = point(cell);
                marchCells_.insert(p.y * 512 + p.x);
            }
        }
        return marchCells_.contains(target.y * 512 + target.x);
    }

    static std::string key(SV actor) { return "o:" + std::string(actor); }
    bool add(std::string token, std::string conflict) {
        if (!remaining() || !used_.insert(std::move(conflict)).second) return false;
        out_.push_back(std::move(token));
        return true;
    }
    bool request_token(SV kind, const Value& actor, std::string suffix) {
        const SV id = text(actor, "id");
        if (id.empty() || !has_cap(actor, kind)) return false;
        auto token = prefix_ + std::string(kind) + ":" + std::string(id) + suffix;
        return token.size() <= 96 && add(std::move(token), key(id));
    }
};
}
#endif
