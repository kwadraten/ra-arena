#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace {

using ra_arena::Value;
using std::string;
using std::string_view;

struct Point {
    int x = 0;
    int y = 0;
};

int distance(Point a, Point b) {
    const int dx = a.x - b.x;
    const int dy = a.y - b.y;
    return static_cast<int>(std::sqrt(static_cast<double>(dx * dx + dy * dy)));
}

int manhattan(Point a, Point b) {
    return std::abs(a.x - b.x) + std::abs(a.y - b.y);
}

Point point_of(const Value& value) {
    return {static_cast<int>(value["x"].integer()), static_cast<int>(value["y"].integer())};
}

bool ends_with(string_view text, string_view suffix) {
    return text.size() >= suffix.size() && text.substr(text.size() - suffix.size()) == suffix;
}

bool is_mcv(string_view type) { return type == "AMCV" || type == "SMCV" || type == "PCV"; }
bool is_harvester(string_view type) { return type == "CMIN" || type == "HARV" || type == "SMIN"; }
bool is_engineer(string_view type) { return type == "ENGINEER"; }
bool is_construction(string_view type) { return type == "GACNST" || type == "NACNST" || type == "YACNST"; }
bool is_power(string_view type) { return ends_with(type, "POWR") || type == "YAPOWR"; }
bool is_refinery(string_view type) { return ends_with(type, "REFN"); }
bool is_barracks(string_view type) { return type == "GAPILE" || type == "NAHAND" || type == "YABRCK"; }
bool is_factory(string_view type) { return ends_with(type, "WEAP"); }
bool is_radar(string_view type) { return type == "GAAIRC" || type == "NARADR" || type == "NAPSIS"; }
bool is_lab(string_view type) { return type == "GATECH" || type == "NATECH" || type == "YATECH"; }
bool is_depot(string_view type) { return type == "GADEPT" || type == "NADEPT"; }
bool is_grand_cannon(string_view type) { return type == "GTGCAN"; }
bool is_prism_tower(string_view type) { return type == "ATESLA"; }
bool is_aa_defense(string_view type) { return type == "GAPAT" || type == "NASAM" || type == "YAGUN"; }
bool is_pillbox(string_view type) { return type == "GAPILL" || type == "NALASR" || type == "YAGGUN"; }
bool is_superweapon_building(string_view type) { return type == "GAWEAT" || type == "NAMISL" || type == "YAPPET"; }

bool is_defense(string_view type) {
    return is_grand_cannon(type) || is_prism_tower(type) || is_aa_defense(type) || is_pillbox(type);
}

bool is_noncombat(string_view type) {
    return is_mcv(type) || is_harvester(type) || is_engineer(type) || type == "SPY";
}

bool is_combat(const Value& unit) {
    const string_view category = unit["category"].string();
    const string_view type = unit["type"].string();
    return !is_noncombat(type) && (category == "vehicle" || category == "infantry" || category == "aircraft" || category == "naval");
}

bool is_aircraft(const Value& unit) {
    const string_view type = unit["type"].string();
    return unit["category"].string() == "aircraft" || type == "JUMPJET" || type == "ORCA" || type == "ZEP" || type == "DISK";
}

bool has_capability(const Value& unit, string_view capability) {
    for (const Value& item : unit["capabilities"].array())
        if (item.string() == capability) return true;
    return false;
}

template <typename Predicate>
int count_if(const std::vector<Value>& values, Predicate predicate) {
    int result = 0;
    for (const Value& value : values)
        if (predicate(value["type"].string())) ++result;
    return result;
}

template <typename Predicate>
bool production_has(const std::vector<Value>& production, Predicate predicate) {
    for (const Value& item : production)
        if (predicate(item["type"].string())) return true;
    return false;
}

bool lane_busy(const std::vector<Value>& production, string_view lane, int progress_limit) {
    for (const Value& item : production) {
        if (item["category"].string() != lane) continue;
        if (item["queued"].integer() > 0) return true;
        const string_view state = item["state"].string();
        if (state == "ready") return true;
        if ((state == "building" || state == "paused") && item["progress"].integer() < progress_limit) return true;
    }
    return false;
}

struct OrderBook {
    std::vector<string> orders;
    std::unordered_set<string> actors;
    std::unordered_set<string> lanes;
    std::unordered_set<string> ids;
    bool superweapon_used = false;
    int capacity = 1;
    long long tick = 0;

    bool push(const Value& action) {
        if (static_cast<int>(orders.size()) >= capacity) return false;
        const string id(action["id"].string());
        const string kind(action["kind"].string());
        if (id.empty() || id == "wait" || ids.contains(id)) return false;
        const string actor(action["unit"].string());
        if (!actor.empty() && actors.contains(actor)) return false;
        string lane;
        if (kind == "produce" || kind == "hold" || kind == "resume" || kind == "cancel")
            lane = string(action["category"].string());
        if (!lane.empty() && lanes.contains(lane)) return false;
        if (kind == "superweapon") {
            if (superweapon_used) return false;
            superweapon_used = true;
        }
        orders.push_back(id);
        ids.insert(id);
        if (!actor.empty()) actors.insert(actor);
        if (!lane.empty()) lanes.insert(std::move(lane));
        return true;
    }

    bool request(const Value& unit, string_view kind, Point target) {
        const string actor(unit["id"].string());
        if (actor.empty() || actors.contains(actor) || static_cast<int>(orders.size()) >= capacity) return false;
        if (!has_capability(unit, kind)) return false;
        if (target.x < 0 || target.x > 511 || target.y < 0 || target.y > 511) return false;
        string id = "r:" + std::to_string(tick) + ":" + string(kind) + ":" + actor + ":" +
                    std::to_string(target.x) + ":" + std::to_string(target.y);
        orders.push_back(id);
        actors.insert(actor);
        return true;
    }

    bool request(const Value& unit, string_view kind) {
        const string actor(unit["id"].string());
        if (actor.empty() || actors.contains(actor) || static_cast<int>(orders.size()) >= capacity) return false;
        if (!has_capability(unit, kind)) return false;
        string id = "r:" + std::to_string(tick) + ":" + string(kind) + ":" + actor;
        orders.push_back(id);
        actors.insert(actor);
        return true;
    }

    bool fire_superweapon(string_view type, Point target, bool cell) {
        if (superweapon_used || static_cast<int>(orders.size()) >= capacity) return false;
        string id = "r:" + std::to_string(tick) + ":superweapon:" + string(type);
        if (cell) id += ":" + std::to_string(target.x) + ":" + std::to_string(target.y);
        orders.push_back(std::move(id));
        superweapon_used = true;
        return true;
    }
};

struct UnitMemory {
    Point position{};
    Point goal{};
    long long last_move = -1000;
    long long last_remote = -1000;
    long long last_attack = -1000;
    long long last_guard = -1000;
    long long last_deploy = -1000;
    long long last_capture = -1000;
    long long stationary_since = 0;
    Point strategic_goal{};
    long long goal_since = -1000;
    Point local_goal{};
    long long local_goal_since = -1000;
    int local_phase = 0;
    int scout_phase = 0;
    int visits = 0;
};

struct StrategyState {
    long long tick = 0;
    bool initialized = false;
    bool have_home = false;
    bool enemy_base_known = false;
    bool attack_mode = false;
    bool deployment_pending = false;
    long long deployment_tick = -1000;
    Point origin{};
    Point home{};
    Point enemy_base{};
    Point assault_target{};
    long long assault_tick = -1000;
    int assault_phase = 0;
    Point last_enemy{};
    long long enemy_base_tick = -10000;
    long long last_enemy_tick = -10000;
    bool neutral_known = false;
    bool capture_disabled = false;
    int capture_attempts = 0;
    int engineers_built = 0;
    Point neutral{};
    long long neutral_tick = -10000;
    bool staging_valid = false;
    Point staging{};
    std::unordered_set<string> rally_set;
    std::array<std::int8_t, 512 * 512> terrain{};
    std::array<std::uint8_t, 512 * 512> gems{};
    std::unordered_map<string, UnitMemory> memory;
    std::unordered_map<string, long long> repair_last;

    StrategyState() { terrain.fill(-1); }

    int kind_at(int x, int y) const {
        if (x < 0 || y < 0 || x >= 512 || y >= 512) return -1;
        return terrain[static_cast<std::size_t>(y * 512 + x)];
    }

    bool gem_at(int x, int y) const {
        if (x < 0 || y < 0 || x >= 512 || y >= 512) return false;
        return gems[static_cast<std::size_t>(y * 512 + x)] != 0;
    }

    void update_map(const Value& view) {
        for (const Value& row : view["exploredTerrain"].array()) {
            const int y = static_cast<int>(row["y"].integer(-1));
            const int start = static_cast<int>(row["x"].integer(0));
            const string_view cells = row["cells"].string();
            if (y < 0 || y >= 512) continue;
            for (std::size_t i = 0; i < cells.size() && start + static_cast<int>(i) < 512; ++i) {
                const int x = start + static_cast<int>(i);
                if (x < 0) continue;
                const auto cell = ra_arena::decode_explored_cell(cells[i]);
                if (cell.kind >= 0) terrain[static_cast<std::size_t>(y * 512 + x)] = static_cast<std::int8_t>(cell.kind);
            }
        }
        for (const Value& tile : view["terrain"].array()) {
            const int x = static_cast<int>(tile["x"].integer(-1));
            const int y = static_cast<int>(tile["y"].integer(-1));
            if (x < 0 || y < 0 || x >= 512 || y >= 512) continue;
            const std::size_t at = static_cast<std::size_t>(y * 512 + x);
            const int kind = static_cast<int>(tile["kind"].integer(-1));
            if (kind >= 0 && kind <= 11) terrain[at] = static_cast<std::int8_t>(kind);
            if (tile["gems"].is_boolean()) gems[at] = tile["gems"].boolean() ? 1 : 0;
        }
    }

    UnitMemory& unit_memory(const Value& unit) {
        const string id(unit["id"].string());
        auto [it, inserted] = memory.try_emplace(id);
        UnitMemory& result = it->second;
        const Point current = point_of(unit);
        if (inserted) {
            result.position = current;
            result.stationary_since = tick;
        } else if (manhattan(result.position, current) > 0) {
            result.position = current;
            result.stationary_since = tick;
            result.visits = 0;
        }
        return result;
    }

    void update_intelligence(const Value& view) {
        have_home = false;
        for (const Value& building : view["buildings"].array()) {
            if (is_construction(building["type"].string())) {
                home = point_of(building);
                have_home = true;
            }
        }
        int best_rank = -1;
        for (const Value& enemy : view["enemies"].array()) {
            last_enemy = point_of(enemy);
            last_enemy_tick = tick;
            if (enemy["category"].string() != "building") continue;
            const string_view type = enemy["type"].string();
            int rank = 1;
            if (is_construction(type)) rank = 5;
            else if (is_factory(type)) rank = 4;
            else if (is_refinery(type)) rank = 3;
            else if (is_lab(type) || is_radar(type)) rank = 2;
            if (rank > best_rank || (rank == best_rank && have_home && distance(point_of(enemy), home) < distance(enemy_base, home))) {
                best_rank = rank;
                enemy_base = point_of(enemy);
                enemy_base_known = true;
                enemy_base_tick = tick;
            }
        }
        if (neutral_known) {
            for (const Value& building : view["buildings"].array()) {
                if (distance(point_of(building), neutral) <= 2) {
                    neutral_known = false;
                    break;
                }
            }
        }
        if (!capture_disabled && !view["neutralBuildings"].array().empty()) {
            const Value* best = nullptr;
            int best_distance = std::numeric_limits<int>::max();
            for (const Value& neutral : view["neutralBuildings"].array()) {
                const int d = have_home ? distance(point_of(neutral), home) : distance(point_of(neutral), origin);
                if (d < best_distance) {
                    best_distance = d;
                    best = &neutral;
                }
            }
            if (best) {
                neutral = point_of(*best);
                neutral_known = true;
                neutral_tick = tick;
            }
        }
    }
};

class Versailles {
public:
    std::vector<string> decide(const Value& view) {
        state.tick = view["tick"].integer();
        state.update_map(view);
        if (!state.initialized && !view["units"].array().empty()) {
            state.origin = point_of(view["units"][0]);
            for (const Value& unit : view["units"].array())
                if (is_mcv(unit["type"].string())) state.origin = point_of(unit);
            state.home = state.origin;
            state.initialized = true;
        }
        state.update_intelligence(view);

        OrderBook book;
        book.capacity = static_cast<int>(view["maxOrdersPerStep"].integer(1));
        book.tick = state.tick;

        deploy_mcvs(view, book);
        place_buildings(view, book);
        set_production_rallies(view, book);
        repair_buildings(view, book);
        produce_buildings(view, book);
        produce_defenses(view, book);
        produce_army(view, book);
        command_harvesters(view, book);
        command_engineers(view, book);
        command_army(view, book);
        fire_superweapons(view, book);

        if (state.tick % 200 == 0) {
            std::unordered_set<string> live;
            for (const Value& unit : view["units"].array()) live.emplace(unit["id"].string());
            for (auto it = state.memory.begin(); it != state.memory.end();) {
                if (!live.contains(it->first)) it = state.memory.erase(it);
                else ++it;
            }
        }
        return std::move(book.orders);
    }

private:
    StrategyState state;

    const Value* find_unit(const Value& view, string_view id, bool enemy = false) const {
        const auto& values = enemy ? view["enemies"].array() : view["units"].array();
        for (const Value& unit : values)
            if (unit["id"].string() == id) return &unit;
        return nullptr;
    }

    int openness(Point center) const {
        int score = 0;
        for (int dy = -4; dy <= 4; ++dy) {
            for (int dx = -4; dx <= 4; ++dx) {
                const int kind = state.kind_at(center.x + dx, center.y + dy);
                const int weight = 5 - std::max(std::abs(dx), std::abs(dy));
                if (kind == 0) score += 3 * weight;
                else if (kind == 7) score += weight;
                else if (kind == 5) score -= 4 * weight;
                else if (kind < 0) score -= 3 * weight;
                else score -= weight;
            }
        }
        return score;
    }

    int resource_distance(Point center, int radius = 12) const {
        int best = radius + 1;
        for (int dy = -radius; dy <= radius; ++dy) {
            for (int dx = -radius; dx <= radius; ++dx) {
                if (state.kind_at(center.x + dx, center.y + dy) != 5) continue;
                best = std::min(best, static_cast<int>(std::sqrt(static_cast<double>(dx * dx + dy * dy))));
            }
        }
        return best;
    }

    void deploy_mcvs(const Value& view, OrderBook& book) {
        if (state.have_home) {
            state.deployment_pending = false;
            return;
        }
        if (state.deployment_pending && state.tick - state.deployment_tick < 16) return;
        state.deployment_pending = false;
        for (const Value& unit : view["units"].array()) {
            if (!is_mcv(unit["type"].string())) continue;
            const string id(unit["id"].string());
            const Value* deploy = nullptr;
            std::vector<const Value*> moves;
            for (const Value& action : view["actions"].array()) {
                if (action["unit"].string() != id) continue;
                if (action["kind"].string() == "deploy") deploy = &action;
                else if (action["kind"].string() == "move") moves.push_back(&action);
            }
            const int site_ore_distance = resource_distance(point_of(unit));
            const bool site_ready = site_ore_distance > 12 || (site_ore_distance >= 2 && site_ore_distance <= 4);
            if (deploy && site_ready) {
                if (book.push(*deploy)) {
                    state.deployment_pending = true;
                    state.deployment_tick = state.tick;
                }
                continue;
            }
            UnitMemory& memory = state.unit_memory(unit);
            if (state.tick - memory.last_move < 7 && distance(memory.position, memory.goal) > 1) continue;
            const Value* best = nullptr;
            int best_score = std::numeric_limits<int>::min();
            for (const Value* move : moves) {
                const Point target = point_of(*move);
                const int move_distance = manhattan(point_of(unit), target);
                const int ore_distance = resource_distance(target);
                int score = openness(target) - 30 * move_distance;
                if (ore_distance <= 12) score -= 400 * std::abs(ore_distance - 3);
                else score -= 1000 * move_distance;
                if (state.kind_at(target.x, target.y) == 5) score -= 10000;
                if (score > best_score) {
                    best_score = score;
                    best = move;
                }
            }
            if (best && book.push(*best)) {
                memory.goal = point_of(*best);
                memory.last_move = state.tick;
                continue;
            }
        }
    }

    double placement_score(const Value& action) const {
        const Point target = point_of(action);
        const string_view type = action["type"].string();
        const Point anchor = state.have_home ? state.home : state.origin;
        double score = -2.0 * distance(target, anchor);
        if (is_refinery(type)) {
            double resources = 0;
            for (int dy = -12; dy <= 12; ++dy) {
                for (int dx = -12; dx <= 12; ++dx) {
                    const int x = target.x + dx;
                    const int y = target.y + dy;
                    if (state.kind_at(x, y) != 5) continue;
                    const int d = std::max(1, static_cast<int>(std::sqrt(static_cast<double>(dx * dx + dy * dy))));
                    resources += (state.gem_at(x, y) ? 2.2 : 1.0) * (14.0 - d) / d;
                }
            }
            score += 90.0 * resources - 3.0 * distance(target, anchor);
        } else if (is_defense(type)) {
            if (state.enemy_base_known) {
                const int toward_enemy = distance(anchor, state.enemy_base) - distance(target, state.enemy_base);
                score += 8.0 * toward_enemy + 2.0 * distance(target, anchor);
            } else {
                score += distance(target, anchor);
            }
        } else if (state.enemy_base_known) {
            score += 2.0 * distance(target, state.enemy_base);
        }
        for (int dy = -2; dy <= 2; ++dy)
            for (int dx = -2; dx <= 2; ++dx)
                if (state.kind_at(target.x + dx, target.y + dy) == 5) score -= 40.0;
        return score;
    }

    void place_buildings(const Value& view, OrderBook& book) {
        std::unordered_set<string> placed_types;
        for (;;) {
            const Value* best = nullptr;
            double best_score = -std::numeric_limits<double>::infinity();
            for (const Value& action : view["actions"].array()) {
                if (action["kind"].string() != "place") continue;
                const string type(action["type"].string());
                if (placed_types.contains(type) || type == "GAWALL" || book.ids.contains(string(action["id"].string()))) continue;
                const double score = placement_score(action);
                if (score > best_score) {
                    best_score = score;
                    best = &action;
                }
            }
            if (!best) break;
            const string type((*best)["type"].string());
            if (book.push(*best)) placed_types.insert(type);
            else break;
        }
    }

    void set_production_rallies(const Value& view, OrderBook& book) {
        if (!state.have_home) return;
        if (!state.staging_valid) {
            double best_score = -std::numeric_limits<double>::infinity();
            for (const Value& tile : view["terrain"].array()) {
                if (tile["kind"].integer(-1) != 0 || tile["gems"].boolean()) continue;
                const Point candidate = point_of(tile);
                const int home_distance = distance(candidate, state.home);
                if (home_distance < 7 || home_distance > 12) continue;
                bool clear = true;
                int clearance = 20;
                for (const Value& building : view["buildings"].array()) {
                    const int d = manhattan(candidate, point_of(building));
                    if (d <= 4) clear = false;
                    clearance = std::min(clearance, d);
                }
                for (const Value& unit : view["units"].array()) {
                    const int d = manhattan(candidate, point_of(unit));
                    if (d <= 1) clear = false;
                    clearance = std::min(clearance, d);
                }
                if (!clear || resource_distance(candidate, 3) <= 2) continue;
                const Point offensive = state.enemy_base_known ? state.enemy_base :
                    Point{std::clamp(100 - state.origin.x, 4, 124), std::clamp(100 - state.origin.y, 4, 124)};
                const int forward = distance(state.home, offensive) - distance(candidate, offensive);
                const double score = clearance * 12.0 + openness(candidate) * 0.08 - home_distance + 40.0 * forward;
                if (score > best_score) {
                    best_score = score;
                    state.staging = candidate;
                    state.staging_valid = true;
                }
            }
        }
        if (!state.staging_valid) return;
        for (const Value& building : view["buildings"].array()) {
            const string id(building["id"].string());
            if (state.rally_set.contains(id) || !has_capability(building, "set_rally")) continue;
            if (book.request(building, "set_rally", state.staging)) state.rally_set.insert(id);
        }
    }

    void repair_buildings(const Value& view, OrderBook& book) {
        bool home_threat = false;
        if (state.have_home) {
            for (const Value& enemy : view["enemies"].array())
                if (distance(point_of(enemy), state.home) <= 20) home_threat = true;
        }
        for (const Value& action : view["actions"].array()) {
            if (action["kind"].string() != "repair") continue;
            const Value* building = nullptr;
            const string actor(action["unit"].string());
            for (const Value& candidate : view["buildings"].array())
                if (candidate["id"].string() == actor) building = &candidate;
            if (!building || state.tick - state.repair_last[actor] < 80) continue;
            const int health = static_cast<int>((*building)["health"].integer(100));
            if (health <= 30 || (health <= 65 && home_threat)) {
                if (book.push(action)) state.repair_last[actor] = state.tick;
            }
        }
    }

    template <typename Predicate>
    bool queue_building(const Value& view, OrderBook& book, Predicate predicate) {
        if (production_has(view["production"].array(), predicate)) return false;
        for (const Value& action : view["actions"].array()) {
            if (action["kind"].string() != "produce" || action["category"].string() != "building") continue;
            if (predicate(action["type"].string())) return book.push(action);
        }
        return false;
    }

    void produce_buildings(const Value& view, OrderBook& book) {
        const auto& buildings = view["buildings"].array();
        const auto& production = view["production"].array();
        const long long credits = view["economy"]["credits"].integer(10000);
        const int output = static_cast<int>(view["economy"]["powerOutput"].integer());
        const int drain = static_cast<int>(view["economy"]["powerDrain"].integer());
        const int powers = count_if(buildings, is_power);
        const int refineries = count_if(buildings, is_refinery);
        const bool power_queued = production_has(production, is_power);
        const bool low_power = !buildings.empty() && output < drain + 75;
        if (lane_busy(production, "building", 101) || book.lanes.contains("building")) return;

        if ((powers == 0 || (low_power && !power_queued)) && queue_building(view, book, is_power)) return;
        if (refineries == 0 && queue_building(view, book, is_refinery)) return;
        if (count_if(buildings, is_barracks) == 0 && queue_building(view, book, is_barracks)) return;
        if (count_if(buildings, is_factory) == 0 && queue_building(view, book, is_factory)) return;
        if (refineries < 2 && queue_building(view, book, is_refinery)) return;
        if (low_power && !power_queued && queue_building(view, book, is_power)) return;
        if (count_if(buildings, is_radar) == 0 && queue_building(view, book, is_radar)) return;
        const bool cannon_reserved = count_if(buildings, is_radar) > 0 && count_if(buildings, is_grand_cannon) == 0;
        if (!cannon_reserved && count_if(buildings, is_lab) == 0 && refineries >= 2 && credits >= 1200 && queue_building(view, book, is_lab)) return;
        if (!cannon_reserved && refineries < 3 && state.tick > 260 && credits >= 1200 && queue_building(view, book, is_refinery)) return;
        if (count_if(buildings, is_depot) == 0 && state.tick > 500 && credits >= 2200 && queue_building(view, book, is_depot)) return;
        if (count_if(buildings, is_superweapon_building) == 0 && count_if(buildings, is_lab) > 0 && credits >= 6500)
            queue_building(view, book, is_superweapon_building);
    }

    void queue_defense(const Value& view, OrderBook& book, bool (*predicate)(string_view)) {
        if (production_has(view["production"].array(), predicate)) return;
        for (const Value& action : view["actions"].array()) {
            if (action["kind"].string() == "produce" && action["category"].string() == "defense" && predicate(action["type"].string())) {
                book.push(action);
                return;
            }
        }
    }

    void produce_defenses(const Value& view, OrderBook& book) {
        if (lane_busy(view["production"].array(), "defense", 101) || book.lanes.contains("defense")) return;
        const auto& buildings = view["buildings"].array();
        const long long credits = view["economy"]["credits"].integer();
        const bool threatened = state.have_home && state.last_enemy_tick + 30 >= state.tick;
        const int cannons = count_if(buildings, is_grand_cannon);
        const int towers = count_if(buildings, is_prism_tower);
        const int guns = count_if(buildings, is_pillbox);
        const int aa = count_if(buildings, is_aa_defense);
        bool air_threat = false;
        for (const Value& enemy : view["enemies"].array())
            if (is_aircraft(enemy) && (!state.have_home || distance(point_of(enemy), state.home) < 30)) air_threat = true;
        if (air_threat && aa < 3 && credits >= 500) queue_defense(view, book, is_aa_defense);
        else if (cannons == 0 && count_if(buildings, is_radar) > 0 && count_if(buildings, is_refinery) >= 2 && credits < 2500) {
        } else if (cannons < 3 && count_if(buildings, is_factory) > 0 && (credits >= 2500 || (threatened && credits >= 1500)))
            queue_defense(view, book, is_grand_cannon);
        else if (threatened && guns < 2 && credits >= 500) queue_defense(view, book, is_pillbox);
        else if (towers < 2 && count_if(buildings, is_lab) > 0 && credits >= 3500) queue_defense(view, book, is_prism_tower);
        else if (count_if(buildings, is_lab) > 0 && count_if(buildings, is_refinery) >= 3 && credits >= 4500)
            queue_defense(view, book, is_superweapon_building);
    }

    template <typename Predicate>
    bool queue_unit(const Value& view, OrderBook& book, string_view lane, Predicate predicate, int progress_limit = 101) {
        if (book.lanes.contains(string(lane)) || lane_busy(view["production"].array(), lane, progress_limit)) return false;
        if (production_has(view["production"].array(), predicate)) return false;
        for (const Value& action : view["actions"].array()) {
            if (action["kind"].string() == "produce" && action["category"].string() == lane && predicate(action["type"].string())) {
                if (!production_has(view["production"].array(), [&](string_view type) { return type == action["type"].string(); }))
                    return book.push(action);
            }
        }
        return false;
    }

    void produce_army(const Value& view, OrderBook& book) {
        const auto& units = view["units"].array();
        const auto& buildings = view["buildings"].array();
        const long long credits = view["economy"]["credits"].integer();
        const int refs = count_if(buildings, is_refinery);
        const int harvesters = count_if(units, is_harvester);
        const int factories = count_if(buildings, is_factory);
        const int barracks = count_if(buildings, is_barracks);
        const bool lab = count_if(buildings, is_lab) > 0;
        const bool save_for_cannon = refs >= 2 && count_if(buildings, is_radar) > 0 && count_if(buildings, is_grand_cannon) == 0;
        const int miners_wanted = std::min(5, refs + (refs >= 2 && (state.tick > 650 || credits > 6000) ? 1 : 0));
        bool enemy_air = false;
        for (const Value& enemy : view["enemies"].array()) if (is_aircraft(enemy)) enemy_air = true;

        if (factories > 0) {
            if (refs > 0 && harvesters < miners_wanted) {
                queue_unit(view, book, "vehicle", [](string_view type) { return type == "CMIN"; });
            } else if (save_for_cannon && credits < 2600) {
            } else if (enemy_air && count_if(units, [](string_view type) { return type == "FV"; }) < 4) {
                queue_unit(view, book, "vehicle", [](string_view type) { return type == "FV"; });
            } else if (lab) {
                const int prism = count_if(units, [](string_view type) { return type == "SREF"; });
                const int mirage = count_if(units, [](string_view type) { return type == "MGTK"; });
                const int grizzly = count_if(units, [](string_view type) { return type == "MTNK"; });
                if (prism * 4 < (mirage + grizzly + 1) && credits >= 1000)
                    queue_unit(view, book, "vehicle", [](string_view type) { return type == "SREF"; });
                else if (mirage * 3 < (grizzly + prism + 3) && credits >= 900)
                    queue_unit(view, book, "vehicle", [](string_view type) { return type == "MGTK"; });
                else
                    queue_unit(view, book, "vehicle", [](string_view type) { return type == "MTNK"; });
            } else {
                const int ifv = count_if(units, [](string_view type) { return type == "FV"; });
                const int grizzlies = count_if(units, [](string_view type) { return type == "MTNK"; });
                if (ifv < 1 && grizzlies >= 2)
                    queue_unit(view, book, "vehicle", [](string_view type) { return type == "FV"; });
                else
                    queue_unit(view, book, "vehicle", [](string_view type) { return type == "MTNK"; });
            }
        }

        if (!save_for_cannon && barracks > 0 && (factories == 0 || credits >= 1300 || state.last_enemy_tick + 25 >= state.tick)) {
            const int engineers = count_if(units, is_engineer);
            const int gi = count_if(units, [](string_view type) { return type == "E1"; });
            const int ggi = count_if(units, [](string_view type) { return type == "GGI"; });
            const int dogs = count_if(units, [](string_view type) { return type == "ADOG"; });
            if (!state.capture_disabled && state.neutral_known && state.neutral_tick + 300 > state.tick && engineers < 1 &&
                state.engineers_built < 2 && credits >= 700) {
                if (queue_unit(view, book, "infantry", is_engineer)) ++state.engineers_built;
            }
            else if (dogs < 1 && factories == 0 && !state.enemy_base_known)
                queue_unit(view, book, "infantry", [](string_view type) { return type == "ADOG"; });
            else if (ggi < 5)
                queue_unit(view, book, "infantry", [](string_view type) { return type == "GGI"; });
            else if (gi < 7)
                queue_unit(view, book, "infantry", [](string_view type) { return type == "E1"; });
            else if (credits >= 3000 && count_if(units, [](string_view type) { return type == "JUMPJET"; }) < 1)
                queue_unit(view, book, "infantry", [](string_view type) { return type == "JUMPJET"; });
        }
    }

    bool remote_waypoint(const Value& view, const Value& unit, Point goal, Point& waypoint) const {
        const Point position = point_of(unit);
        int best_score = std::numeric_limits<int>::max();
        bool found = false;
        for (const Value& tile : view["terrain"].array()) {
            const int kind = static_cast<int>(tile["kind"].integer(-1));
            if (kind != 0 && kind != 1) continue;
            const Point candidate = point_of(tile);
            if (manhattan(position, candidate) < 2) continue;
            const int progress = distance(position, goal) - distance(candidate, goal);
            if (progress <= 0 && !(candidate.x == goal.x && candidate.y == goal.y)) continue;
            const int score = 20 * distance(candidate, goal) + distance(position, candidate);
            if (score < best_score) {
                best_score = score;
                waypoint = candidate;
                found = true;
            }
        }
        return found;
    }

    bool move_toward(const Value& view, OrderBook& book, const Value& unit, Point goal,
                     bool combat, UnitMemory& memory) {
        const string_view id = unit["id"].string();
        const Value* best = nullptr;
        int best_score = std::numeric_limits<int>::max();
        for (const Value& action : view["actions"].array()) {
            if (action["unit"].string() != id) continue;
            const string_view kind = action["kind"].string();
            if (combat ? (kind != "attack_move" && kind != "move") : kind != "move") continue;
            int score = 20 * distance(point_of(action), goal) + distance(point_of(unit), point_of(action));
            if (combat && kind == "move") score += 5;
            if (score < best_score) {
                best_score = score;
                best = &action;
            }
        }
        if (!best || !book.push(*best)) return false;
        memory.goal = point_of(*best);
        memory.last_move = state.tick;
        return true;
    }

    void command_harvesters(const Value& view, OrderBook& book) {
        for (const Value& unit : view["units"].array()) {
            if (!is_harvester(unit["type"].string())) continue;
            UnitMemory& memory = state.unit_memory(unit);
            const Point position = point_of(unit);
            bool danger = false;
            for (const Value& enemy : view["enemies"].array()) {
                if (enemy["category"].string() != "building" && distance(position, point_of(enemy)) <= 7) {
                    danger = true;
                    break;
                }
            }
            if (danger && state.have_home && state.tick - memory.last_move >= 15) {
                move_toward(view, book, unit, state.home, false, memory);
                continue;
            }
            if (unit["cargo"].integer(0) > 0 || state.tick - memory.stationary_since < 12 || state.tick - memory.last_move < 15) continue;
            const Value* best = nullptr;
            double best_score = -std::numeric_limits<double>::infinity();
            for (const Value& action : view["actions"].array()) {
                if (action["kind"].string() != "harvest" || action["unit"].string() != unit["id"].string()) continue;
                const Point target = point_of(action);
                double score = -distance(position, target);
                if (state.gem_at(target.x, target.y)) score += 8;
                if (state.enemy_base_known) score += std::min(15, distance(target, state.enemy_base)) * 0.2;
                if (score > best_score) {
                    best_score = score;
                    best = &action;
                }
            }
            if (best && book.push(*best)) {
                memory.goal = point_of(*best);
                memory.last_move = state.tick;
            }
        }
    }

    void command_engineers(const Value& view, OrderBook& book) {
        for (const Value& unit : view["units"].array()) {
            if (!is_engineer(unit["type"].string())) continue;
            UnitMemory& memory = state.unit_memory(unit);
            const Value* capture = nullptr;
            int best_distance = std::numeric_limits<int>::max();
            for (const Value& action : view["actions"].array()) {
                if (action["kind"].string() != "capture" || action["unit"].string() != unit["id"].string()) continue;
                const Value* target = find_unit(view, action["target"].string(), true);
                const int d = target ? distance(point_of(unit), point_of(*target)) : 0;
                if (d < best_distance) {
                    best_distance = d;
                    capture = &action;
                }
            }
            if (capture) {
                if (!state.capture_disabled && state.tick - memory.last_capture >= 30) {
                    if (book.push(*capture)) {
                        memory.last_capture = state.tick;
                        ++state.capture_attempts;
                        if (state.capture_attempts >= 12) {
                            state.capture_disabled = true;
                            state.neutral_known = false;
                        }
                    }
                }
                continue;
            }
            if (state.capture_disabled) continue;
            if (state.neutral_known && state.tick - memory.last_move >= 12)
                move_toward(view, book, unit, state.neutral, false, memory);
        }
    }

    double attack_score(const Value& unit, const Value& target) const {
        const string_view unit_type = unit["type"].string();
        const string_view target_type = target["type"].string();
        const bool building = target["category"].string() == "building";
        const Point up = point_of(unit);
        const Point tp = point_of(target);
        double score = 7.0 * distance(up, tp);
        score += target["health"].integer(100) * 0.15;
        if (building) {
            if (unit_type == "SREF") score -= 150;
            if (is_construction(target_type)) score -= 110;
            else if (is_factory(target_type)) score -= 85;
            else if (is_refinery(target_type)) score -= 75;
            else if (is_power(target_type)) score -= 65;
            else if (is_lab(target_type) || is_radar(target_type)) score -= 50;
            else if (is_defense(target_type)) score += unit_type == "SREF" ? -30 : 50;
        } else {
            if (is_harvester(target_type) || is_mcv(target_type)) score -= 80;
            if (is_engineer(target_type)) score -= 30;
            if (unit_type == "MGTK") score -= 35;
            if (is_aircraft(target) && unit_type == "FV") score -= 180;
            else if (is_aircraft(target)) score += 100;
        }
        if (state.have_home && distance(tp, state.home) < 18) score -= 80;
        return score;
    }

    Point scout_target(const Value& unit, UnitMemory& memory) const {
        if (state.enemy_base_known) return state.enemy_base;
        if (state.last_enemy_tick + 100 >= state.tick && (!state.have_home || distance(state.last_enemy, state.home) > 22))
            return state.last_enemy;
        const Point position = point_of(unit);
        const bool stuck = state.tick - memory.stationary_since > 45 && state.tick - memory.goal_since > 40;
        if (memory.goal_since < 0 || distance(position, memory.strategic_goal) < 6 || stuck || state.tick - memory.goal_since > 600) {
            if (memory.goal_since >= 0) memory.scout_phase = (memory.scout_phase + 1) % 4;
            const int mx = std::clamp(100 - state.origin.x, 4, 124);
            const int my = std::clamp(100 - state.origin.y, 4, 124);
            static constexpr Point alternatives[] = {{0, 0}, {64, 64}, {90, 18}, {18, 90}};
            memory.strategic_goal = memory.scout_phase == 0 ? Point{mx, my} : alternatives[memory.scout_phase];
            memory.goal_since = state.tick;
        }
        return memory.strategic_goal;
    }

    Point local_explore_target(const Value& unit, UnitMemory& memory) const {
        const Point position = point_of(unit);
        const bool stuck = state.tick - memory.stationary_since > 45 && state.tick - memory.local_goal_since > 40;
        if (memory.local_goal_since < 0 || distance(position, memory.local_goal) < 4 || stuck || state.tick - memory.local_goal_since > 120) {
            if (memory.local_goal_since >= 0) memory.local_phase = (memory.local_phase + 1) % 4;
            static constexpr int dx[] = {-9, 9, -9, 9};
            static constexpr int dy[] = {9, 9, -9, -9};
            memory.local_goal = {std::clamp(state.home.x + dx[memory.local_phase], 2, 509),
                                 std::clamp(state.home.y + dy[memory.local_phase], 2, 509)};
            memory.local_goal_since = state.tick;
        }
        return memory.local_goal;
    }

    void command_army(const Value& view, OrderBook& book) {
        double army = 0;
        int tanks = 0;
        int ground_tanks = 0;
        for (const Value& unit : view["units"].array()) {
            if (!is_combat(unit)) continue;
            const string_view type = unit["type"].string();
            if (type == "MTNK" || type == "MGTK") { army += 1.0; ++tanks; ++ground_tanks; }
            else if (type == "SREF") { army += 1.6; ++tanks; ++ground_tanks; }
            else if (type == "FV") { army += 0.55; ++tanks; }
            else if (unit["category"].string() == "infantry") army += 0.25;
            else army += 0.7;
        }
        if ((state.enemy_base_known || state.tick > 500) && !state.attack_mode &&
            ((ground_tanks >= 6 && army >= 6.0) || (state.tick > 650 && ground_tanks >= 4) || (state.tick > 1500 && ground_tanks >= 3)))
            state.attack_mode = true;
        if (state.attack_mode && (ground_tanks < 2 || army < 2.5)) state.attack_mode = false;

        string scout_id;
        int scout_rank = 100;
        for (const Value& unit : view["units"].array()) {
            if (!is_combat(unit)) continue;
            const string_view type = unit["type"].string();
            int rank = 50;
            if (type == "FV") rank = 0;
            else if (type == "JUMPJET") rank = 1;
            else if (type == "ADOG") rank = 2;
            else if (type == "MTNK") rank = 3;
            if (rank < scout_rank) {
                scout_rank = rank;
                scout_id = string(unit["id"].string());
            }
        }
        bool blocked_placement = false;
        for (const Value& item : view["production"].array()) {
            if (item["state"].string() != "ready" || item["category"].string() != "building") continue;
            bool offered = false;
            for (const Value& action : view["actions"].array())
                if (action["kind"].string() == "place" && action["type"].string() == item["type"].string()) offered = true;
            if (!offered) blocked_placement = true;
        }
        string local_scout_id;
        int local_rank = 100;
        if (blocked_placement) {
            for (const Value& unit : view["units"].array()) {
                if (!is_combat(unit) || unit["id"].string() == scout_id) continue;
                const string_view type = unit["type"].string();
                int rank = 20;
                if (type == "FV") rank = 0;
                else if (type == "MTNK") rank = 1;
                else if (type == "ADOG") rank = 2;
                else if (type == "GGI") rank = 3;
                if (rank < local_rank) {
                    local_rank = rank;
                    local_scout_id = string(unit["id"].string());
                }
            }
        }

        for (const Value& unit : view["units"].array()) {
            if (!is_combat(unit)) continue;
            const string id(unit["id"].string());
            UnitMemory& memory = state.unit_memory(unit);
            const Point position = point_of(unit);
            bool nearby_threat = false;
            for (const Value& enemy : view["enemies"].array()) {
                if (distance(position, point_of(enemy)) <= 10 || (state.have_home && distance(state.home, point_of(enemy)) <= 18)) {
                    nearby_threat = true;
                    break;
                }
            }

            if ((unit["type"].string() == "E1" || unit["type"].string() == "GGI") && nearby_threat && memory.last_deploy < 0) {
                bool deployed = false;
                for (const Value& action : view["actions"].array()) {
                    if (action["kind"].string() == "deploy" && action["unit"].string() == id && book.push(action)) {
                        memory.last_deploy = state.tick;
                        deployed = true;
                        break;
                    }
                }
                if (deployed) continue;
            }

            if (state.tick - memory.last_attack >= 4) {
                const Value* best = nullptr;
                double best_score = std::numeric_limits<double>::infinity();
                for (const Value& action : view["actions"].array()) {
                    if (action["kind"].string() != "attack" || action["unit"].string() != id) continue;
                    const Value* target = find_unit(view, action["target"].string(), true);
                    if (!target) continue;
                    const int d = distance(position, point_of(*target));
                    if (!nearby_threat && !state.attack_mode && d > 10) continue;
                    const double score = attack_score(unit, *target);
                    if (score < best_score) {
                        best_score = score;
                        best = &action;
                    }
                }
                if (best && book.push(*best)) {
                    memory.last_attack = state.tick;
                    continue;
                }
            }

            const bool scouting = id == scout_id && (!state.attack_mode || !state.enemy_base_known);
            Point goal{};
            bool should_move = false;
            if (nearby_threat && state.have_home && distance(position, state.home) > 24 && !state.attack_mode) {
                goal = state.home;
                should_move = true;
            } else if (id == local_scout_id) {
                goal = local_explore_target(unit, memory);
                should_move = true;
            } else if (state.attack_mode) {
                if (state.enemy_base_known) {
                    goal = state.enemy_base;
                } else {
                    if (state.assault_tick < 0 || state.tick - state.assault_tick > 500) {
                        if (state.assault_tick >= 0) state.assault_phase = (state.assault_phase + 1) % 4;
                        const int mx = std::clamp(100 - state.origin.x, 4, 124);
                        const int my = std::clamp(100 - state.origin.y, 4, 124);
                        static constexpr Point alternatives[] = {{0, 0}, {64, 64}, {90, 18}, {18, 90}};
                        state.assault_target = state.assault_phase == 0 ? Point{mx, my} : alternatives[state.assault_phase];
                        state.assault_tick = state.tick;
                    }
                    goal = state.assault_target;
                }
                should_move = unit["category"].string() != "infantry" || distance(position, goal) < 18 || unit["type"].string() == "JUMPJET";
            } else if (scouting) {
                goal = scout_target(unit, memory);
                should_move = true;
            }
            const long long remote_interval = state.attack_mode ? 60 : 20;
            if (should_move && state.tick - memory.last_remote >= remote_interval) {
                Point waypoint{};
                if (remote_waypoint(view, unit, goal, waypoint) && book.request(unit, "attack_march", waypoint)) {
                    memory.last_remote = state.tick;
                    memory.last_move = state.tick;
                    memory.goal = waypoint;
                    continue;
                }
            }
            if (should_move && state.tick - memory.last_remote >= 60 && state.tick - memory.last_move >= 10) {
                if (move_toward(view, book, unit, goal, true, memory)) {
                    ++memory.visits;
                    continue;
                }
            }
            const bool needs_staging = !should_move && state.staging_valid && distance(position, state.staging) > 4;
            if (needs_staging && state.tick - memory.last_move >= 5) {
                if (move_toward(view, book, unit, state.staging, true, memory)) continue;
            }
            if (!should_move && !needs_staging && state.tick - memory.last_guard >= 100 && state.tick - memory.last_attack >= 12) {
                if (book.request(unit, "guard")) memory.last_guard = state.tick;
            }
            continue;
        }
    }

    void fire_superweapons(const Value& view, OrderBook& book) {
        for (const Value& action : view["actions"].array()) {
            if (action["kind"].string() == "superweapon") {
                book.push(action);
                return;
            }
        }
        if (!state.enemy_base_known) return;
        Point target{};
        int best = -1;
        for (const Value& enemy : view["enemies"].array()) {
            if (enemy["category"].string() != "building") continue;
            const int rank = is_construction(enemy["type"].string()) ? 3 : (is_factory(enemy["type"].string()) || is_lab(enemy["type"].string()) ? 2 : 1);
            if (rank > best) {
                best = rank;
                target = point_of(enemy);
            }
        }
        for (const Value& weapon : view["superweapons"].array()) {
            const string_view type = weapon["type"].string();
            const string_view mode = weapon["target"].string();
            if (type == "ChronosphereSpecial") continue;
            if (type == "ForceShieldSpecial") {
                if (state.have_home && mode == "cell") book.fire_superweapon(type, state.home, true);
            } else if (best >= 0) {
                if (mode == "cell") book.fire_superweapon(type, target, true);
                else if (mode == "none") book.fire_superweapon(type, {}, false);
            }
            if (book.superweapon_used) return;
        }
    }
};

}  // namespace

int main() {
    Versailles bot;
    return ra_arena::run([&](const Value& view) { return bot.decide(view); },
                         {"versailles", "1.0.0", false, false, false, true});
}
