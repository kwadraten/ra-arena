#ifndef VOLK_UTIL_H
#define VOLK_UTIL_H

#include "ra_arena_bot.hpp"

#include <array>
#include <cstdint>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace volk {

using ra_arena::Value;
using SV = std::string_view;

constexpr int kMapSize = 512;

inline bool ends_with(SV s, SV suf) {
    return s.size() >= suf.size() && s.substr(s.size() - suf.size()) == suf;
}
inline int dist2(int x1, int y1, int x2, int y2) {
    const int dx = x1 - x2, dy = y1 - y2;
    return dx * dx + dy * dy;
}
inline int manhattan(int x1, int y1, int x2, int y2) {
    return std::abs(x1 - x2) + std::abs(y1 - y2);
}

// ---- Rule-ID classification (Soviet/Russia side 8, but generic enough) ----
bool is_power(SV t);
bool is_refinery(SV t);
bool is_barracks(SV t);
bool is_war_factory(SV t);
bool is_radar(SV t);
bool is_lab(SV t);
bool is_repair_depot(SV t);
bool is_construction(SV t);
bool is_harvester(SV t);
bool is_mcv(SV t);
bool is_combat_vehicle(SV t);
bool is_antiair(SV t);
bool is_tesla(SV t);
bool is_defense(SV t);
bool is_dog(SV t);
bool is_engineer(SV t);
bool is_infantry(SV category, SV type);

// A lightweight copy of an observed object (own/enemy/neutral).
struct Obj {
    std::string id;
    std::string type;
    std::string category;
    std::string mode;
    std::string owner;
    int x = 0, y = 0;
    int health = 0;       // quantized percent (5% units)
    int cargo = -1;
    int occupants = -1;
    int capacity = -1;
    int veterancy = 0;
    std::vector<std::string> caps;

    bool has_cap(SV c) const {
        for (const auto& s : caps) if (s == c) return true;
        return false;
    }
};

struct ProdItem {
    std::string category;
    std::string type;
    std::string state;   // building | paused | ready | queued
    int progress = 0;
    int queued = 0;
};

struct Act {
    std::string id;
    std::string kind;
    std::string unit;
    std::string type;
    std::string category;
    std::string target;
    int x = -1, y = -1;
};

// Remembered enemy contact (aliases are per-step, so track by type+cell region).
struct Contact {
    std::string type;
    std::string category;
    int x = 0, y = 0;
    int health = 0;
    long long last_tick = -1;
    int seen_count = 0;
};

// Persistent, cross-tick bot brain.
struct Brain {
    long long tick = 0;
    long long frame = 0;
    int max_orders = 128;
    long long credits = 0;
    long long power_out = 0;
    long long power_drain = 0;
    bool have_economy = false;

    std::vector<Obj> units;
    std::vector<Obj> buildings;
    std::vector<Obj> enemies;
    std::vector<Obj> neutrals;
    std::vector<ProdItem> prod;
    std::vector<Act> actions;
    std::array<int, 2> rally{0, 0};

    // ---- persistent memory ----
    bool deployed = false;
    long long mcv_stop_tick = -100;
    long long mcv_move_tick = -100;
    bool mcv_moving = false;
    int mcv_idle_steps = 0;

    int base_x = -1, base_y = -1;           // construction yard position
    int rally_x = -1, rally_y = -1;         // army mustering point
    int enemy_base_x = -1, enemy_base_y = -1;
    long long enemy_base_tick = -100000;

    std::unordered_map<long long, Contact> contacts;  // key = y*512+x
    long long last_scout_tick = -100;

    // per-actor command throttling: alias -> last tick we ordered it
    std::unordered_map<std::string, long long> last_order;
    // alias -> position & tick when we last issued a movement order
    std::unordered_map<std::string, int> move_order_x;
    std::unordered_map<std::string, int> move_order_y;
    std::unordered_map<std::string, long long> move_order_tick;

    // remembered resource (ore) cells from terrain samples: cell -> gems flag
    std::unordered_map<long long, int> ore_cells;

    // explored (revealed) terrain, keyed y*512+x -> terrain kind (0..11).
    // Explored cells never re-fog; this is safe for march/attack_march targets.
    std::unordered_map<long long, int> terrain_kinds;
    bool explored_available = false;

    bool is_explored(int x, int y) const {
        if (x < 0 || y < 0 || x >= kMapSize || y >= kMapSize) return false;
        return terrain_kinds.count(static_cast<long long>(y) * kMapSize + x) > 0;
    }
    int terrain_kind_at(int x, int y) const {
        auto it = terrain_kinds.find(static_cast<long long>(y) * kMapSize + x);
        return it == terrain_kinds.end() ? -1 : it->second;
    }

    long long next_harvester_check = 0;
    long long last_attack_wave_tick = -1000;
    int attack_wave_count = 0;

    // A ready building that has had no place candidate for these ticks is
    // stuck (no buildable footprint); drives aggressive scouting.
    long long placement_stuck_since = -1;
    std::string stuck_building_type;
    // Types we cancelled because they could not be placed; do not rebuild until
    // enough bridging structures have expanded the buildable footprint.
    std::unordered_map<std::string, long long> cancelled_until_tick;

    // Harvesters that already received a harvest order this game. Re-issuing
    // harvest every step cancels their trip; the engine keeps them harvesting
    // automatically until they are destroyed or idle without a target.
    std::unordered_set<std::string> harvest_assigned;
    // alias -> last observed position and tick, to detect a stuck full hauler.
    std::unordered_map<std::string, int> harv_last_x;
    std::unordered_map<std::string, int> harv_last_y;
    std::unordered_map<std::string, long long> harv_stuck_tick;

    // counts derived each tick
    int count_building(bool (*pred)(SV)) const;
    int count_unit_type(SV type) const;
    int count_units(bool (*pred)(SV)) const;
    bool building_present_or_queued(bool (*pred)(SV)) const;
    bool type_in_production(SV type) const;
    const Act* find_action(SV kind) const;
    std::vector<const Act*> actions_of(SV kind) const;
    const Act* find_produce(SV category, SV type) const;
    const Obj* unit_by_id(SV id) const;
    const Obj* building_by_id(SV id) const;
};

// ---- Order book: enforces per-step protocol constraints ----
class OrderBook {
public:
    explicit OrderBook(int cap) : cap_(cap) {}

    bool add_id(std::string id);
    bool add_action(const Act& a);                       // by actor alias
    bool add_action_target(const Act& a);                // by target alias
    bool add_lane(const Act& a, const std::string& lane);

    const std::vector<std::string>& orders() const { return orders_; }
    int size() const { return static_cast<int>(orders_.size()); }
    bool actor_used(const std::string& a) const { return used_actors_.count(a) > 0; }
    bool lane_used(const std::string& l) const { return used_lanes_.count(l) > 0; }

private:
    int cap_;
    std::vector<std::string> orders_;
    std::unordered_set<std::string> used_actors_;
    std::unordered_set<std::string> used_lanes_;
};

void parse_view(Brain& b, const Value& view);

// r: parameterized request builders (return full request strings)
std::string req_move(long long tick, SV actor, int x, int y);
std::string req_attack_move(long long tick, SV actor, int x, int y);
std::string req_march(long long tick, SV actor, int x, int y);
std::string req_attack_march(long long tick, SV actor, int x, int y);
std::string req_guard(long long tick, SV actor, int x, int y);
std::string req_stop(long long tick, SV actor);
std::string req_simple(long long tick, SV kind, SV actor);

}  // namespace volk

#endif
