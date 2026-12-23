#pragma once

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace valkyrie {

using ra_arena::MatchCache;
using ra_arena::TerrainGrid;
using ra_arena::Value;

enum class GameMode {
    Unknown,
    Battle,
    Meatgrind,
    Navalwar,
    Megawealth,
};

struct Point {
    int x = 0;
    int y = 0;
    bool valid() const { return x > 0 || y > 0; }
    bool operator==(const Point& o) const { return x == o.x && y == o.y; }
    bool operator!=(const Point& o) const { return !(*this == o); }
};

inline int dist2(Point a, Point b) {
    int dx = a.x - b.x;
    int dy = a.y - b.y;
    return dx * dx + dy * dy;
}

inline int dist2(int ax, int ay, int bx, int by) {
    int dx = ax - bx;
    int dy = ay - by;
    return dx * dx + dy * dy;
}

inline double dist(Point a, Point b) {
    return std::sqrt(static_cast<double>(dist2(a, b)));
}

inline int chebyshev(Point a, Point b) {
    return std::max(std::abs(a.x - b.x), std::abs(a.y - b.y));
}

struct UnitInfo {
    std::string id;
    std::string type;
    std::string category;
    std::string mode;
    std::string owner;
    std::string mission;
    std::string target;
    int x = 0;
    int y = 0;
    int health = 100;
    int cargo = -1;
    int occupants = -1;
    int capacity = -1;
    int passenger_size_used = -1;
    int veterancy = 0;
    int ammo = -1;
    int max_ammo = -1;
    int dest_x = -1;
    int dest_y = -1;
    bool moving = false;
    bool reloading = false;
    bool weapon_ready = false;
    bool target_in_range = false;
    bool can_fire_at_target = false;
    bool online = true;
    bool under_construction = false;
    bool deployed = false;
    bool cloaked = false;
    bool parasite = false;
    std::vector<std::string> capabilities;
    std::vector<std::string> passengers;

    Point pos() const { return {x, y}; }

    bool has_cap(std::string_view cap) const {
        for (const auto& c : capabilities) {
            if (c == cap) return true;
        }
        return false;
    }

    int free_slots() const {
        if (capacity < 0) return -1;
        int used = passenger_size_used >= 0 ? passenger_size_used : std::max(0, occupants);
        return std::max(0, capacity - used);
    }
};

struct ActionInfo {
    std::string id;
    std::string kind;
    std::string unit;
    std::string type;
    std::string category;
    std::string target;
    int x = -1;
    int y = -1;
    bool has_xy = false;
};

struct ProdInfo {
    std::string category;
    std::string type;
    std::string state;
    int progress = 0;
    int queued = 0;
};

struct SuperWeaponInfo {
    std::string type;
    std::string target;
};

struct SuperWeaponTimer {
    std::string type;
    std::string state;
    int frames_remaining = 0;
};

struct EnemySwTimer {
    std::string player;
    std::string type;
    int seconds_remaining = 0;
};

struct RememberedEnemy {
    Point pos;
    std::string type;
    std::string category;
    int last_seen_frame = 0;
    int health = 100;
    bool is_building = false;
};

struct KnownOil {
    Point pos;
    std::string last_owner;  // "neutral", "own", "enemy"
    int last_seen_frame = 0;
};

// Map knowledge: 256x256 is enough for all 4 RA2 maps (max coord ~180),
// but protocol allows 0..511 so we keep compact 512x512 byte arrays (256 KiB each, well under 256 MiB).
struct MapMemory {
    static constexpr int kSide = 512;
    // explored kind: -1 unknown, 0..11 terrain kind (2=water, 5=ore/gem)
    std::vector<int8_t> kind;
    std::vector<uint8_t> visible;
    std::vector<uint8_t> gems;
    std::vector<uint8_t> passable;
    std::vector<uint8_t> obstructed;
    std::vector<int32_t> last_seen_frame;

    int min_x = 512, max_x = -1, min_y = 512, max_y = -1;
    int water_cells = 0;
    int land_cells = 0;
    int ore_cells = 0;

    std::vector<Point> ore_samples;
    std::vector<Point> gem_samples;

    MapMemory() {
        kind.assign(kSide * kSide, -1);
        visible.assign(kSide * kSide, 0);
        gems.assign(kSide * kSide, 0);
        passable.assign(kSide * kSide, 0);
        obstructed.assign(kSide * kSide, 0);
        last_seen_frame.assign(kSide * kSide, -1);
    }

    static bool in_bounds(int x, int y) {
        return x >= 0 && x < kSide && y >= 0 && y < kSide;
    }

    int8_t kind_at(int x, int y) const {
        if (!in_bounds(x, y)) return -1;
        return kind[y * kSide + x];
    }

    bool is_water(int x, int y) const {
        return kind_at(x, y) == 2;
    }

    bool is_land(int x, int y) const {
        int8_t k = kind_at(x, y);
        return k >= 0 && k != 2;
    }

    bool is_visible(int x, int y) const {
        if (!in_bounds(x, y)) return false;
        return visible[y * kSide + x] != 0;
    }
};

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used_actor;
    std::unordered_set<std::string> used_lane;
    std::unordered_set<std::string> used_target;
    bool used_superweapon = false;
    int cap = 128;

    bool full() const { return static_cast<int>(orders.size()) >= cap; }

    bool actor_free(const std::string& id) const {
        return !id.empty() && used_actor.find(id) == used_actor.end();
    }

    bool lane_free(const std::string& lane) const {
        return !lane.empty() && used_lane.find(lane) == used_lane.end();
    }

    bool push_raw_actor(const std::string& actor, std::string cmd) {
        if (full() || actor.empty() || !actor_free(actor) || cmd.empty() || cmd.size() > 96) return false;
        used_actor.insert(actor);
        orders.push_back(std::move(cmd));
        return true;
    }

    bool push_candidate_actor(const ActionInfo& act) {
        if (full() || act.id.empty()) return false;
        if (!act.unit.empty() && !actor_free(act.unit)) return false;
        if (!act.unit.empty()) used_actor.insert(act.unit);
        orders.push_back(act.id);
        return true;
    }

    bool push_candidate_lane(const ActionInfo& act) {
        if (full() || act.id.empty() || act.category.empty()) return false;
        if (!lane_free(act.category)) return false;
        used_lane.insert(act.category);
        orders.push_back(act.id);
        return true;
    }

    bool push_superweapon(std::string cmd) {
        if (full() || used_superweapon || cmd.empty() || cmd.size() > 96) return false;
        used_superweapon = true;
        orders.push_back(std::move(cmd));
        return true;
    }
};

struct TransportMission {
    enum class Phase { Loading, Sailing, Unloading, Returning };
    Phase phase = Phase::Loading;
    Point target{0, 0};
    int last_progress_frame = 0;
    int assigned_eng_count = 0;
    bool for_oil = false;
};

struct BotState {
    // Persistent across ticks
    GameMode mode = GameMode::Unknown;
    std::string map_name;
    int map_width = 0;
    int map_height = 0;
    std::string enemy_country;
    std::string own_player_name;
    std::string enemy_player_name;
    bool enemy_is_yuri = false;
    bool enemy_is_soviet = false;
    bool enemy_is_allied = false;
    bool enemy_is_korea = false;

    Point home_base{0, 0};
    Point initial_spawn{0, 0};
    Point predicted_enemy_base{0, 0};
    Point confirmed_enemy_base{0, 0};
    std::vector<Point> candidate_enemy_starts;
    int active_scout_target_idx = 0;
    bool enemy_base_found = false;
    bool island_map = false;

    MapMemory map;

    // Remembered enemy buildings/units (keyed by grid cell x*512+y for buildings)
    std::map<int, RememberedEnemy> remembered_enemy_buildings;
    std::vector<RememberedEnemy> remembered_enemy_units;
    std::vector<KnownOil> known_oils;

    // Per-unit persistent tracking (by id; note aliases may change if unit dies or boards)
    std::unordered_map<std::string, int> last_order_tick;
    std::unordered_map<std::string, Point> last_unit_pos;
    std::unordered_map<std::string, int> stuck_ticks;
    std::unordered_map<std::string, Point> scout_waypoint;
    std::unordered_map<std::string, int> assigned_oil_idx;  // engineer id -> known_oils index
    std::unordered_map<std::string, TransportMission> transports;
    std::unordered_map<std::string, int> beag_strike_tick;
    std::unordered_map<std::string, std::string> beag_target_id;
    std::unordered_map<std::string, int> ifv_load_retry;

    // Strategic counters & timers
    int last_attack_wave_frame = -10000;
    int wave_active_until_frame = 0;
    Point wave_target{0, 0};
    int last_mcv_expand_frame = 0;
    int last_chronosphere_frame = -10000;
    int last_beag_salvo_frame = -10000;
    int yard_ready_since_frame = -1;
    bool yard_cancelled_need_expand = false;
    int coast_scout_angle = 0;
    bool early_rush_defense = false;
    int threat_near_base = 0;
    int enemy_air_threat = 0;
    int enemy_naval_threat = 0;
    int enemy_tank_threat = 0;
    int enemy_inf_threat = 0;
    int enemy_superweapon_seen_frame = -1;
    int peak_credits = 10000;
    int credits_history[8]{};
    int credits_hist_idx = 0;
    int last_rally_set_frame = -1000;
    int total_beags_lost = 0;
    int prev_beag_count = 0;

    // --- Current tick snapshot ---
    int tick = 0;
    int frame = 0;
    int max_orders = 128;
    int credits = 10000;
    int power_output = 0;
    int power_drain = 0;
    bool low_power = false;

    std::vector<UnitInfo> units;
    std::vector<UnitInfo> buildings;
    std::vector<UnitInfo> enemies;
    std::vector<UnitInfo> neutral_buildings;
    std::vector<ActionInfo> actions;
    std::vector<ProdInfo> production;
    std::vector<SuperWeaponInfo> superweapons;
    std::vector<SuperWeaponTimer> sw_timers;
    std::vector<EnemySwTimer> enemy_sw_timers;

    // Fast indices built each tick
    std::unordered_map<std::string, int> unit_by_id;
    std::unordered_map<std::string, int> building_by_id;
    std::unordered_map<std::string, int> enemy_by_id;
    std::unordered_map<std::string, int> neutral_by_id;
    std::unordered_map<std::string, std::vector<int>> actions_by_kind;
    std::unordered_map<std::string, std::vector<int>> actions_by_unit;
    std::unordered_map<std::string, int> produce_action_by_type;
    std::unordered_map<std::string, int> own_building_count;
    std::unordered_map<std::string, int> own_unit_count;
    std::unordered_map<std::string, int> enemy_type_count;

    // Helpers
    int count_building(std::string_view type) const {
        auto it = own_building_count.find(std::string(type));
        return it == own_building_count.end() ? 0 : it->second;
    }
    int count_unit(std::string_view type) const {
        auto it = own_unit_count.find(std::string(type));
        return it == own_unit_count.end() ? 0 : it->second;
    }
    int count_enemy(std::string_view type) const {
        auto it = enemy_type_count.find(std::string(type));
        return it == enemy_type_count.end() ? 0 : it->second;
    }
    bool is_producing(std::string_view type) const {
        for (const auto& p : production) {
            if (p.type == type) return true;
        }
        return false;
    }
    bool lane_busy(std::string_view category) const {
        for (const auto& p : production) {
            if (p.category == category) return true;
        }
        return false;
    }
    const ProdInfo* find_prod_category(std::string_view category) const {
        for (const auto& p : production) {
            if (p.category == category) return &p;
        }
        return nullptr;
    }
    bool can_produce_type(std::string_view type) const {
        return produce_action_by_type.find(std::string(type)) != produce_action_by_type.end();
    }
    const ActionInfo* get_produce_action(std::string_view type) const {
        auto it = produce_action_by_type.find(std::string(type));
        if (it == produce_action_by_type.end()) return nullptr;
        return &actions[it->second];
    }
    Point primary_enemy_target() const;
    Point rally_point() const;
    Point clear_approach_cell(Point target, Point from, bool water_only = false) const;
    bool has_building(std::string_view type) const { return count_building(type) > 0; }
};

// Unit classification helpers
bool is_mcv(std::string_view type);
bool is_conyard(std::string_view type);
bool is_harvester(std::string_view type);
bool is_refinery(std::string_view type);
bool is_power_plant(std::string_view type);
bool is_war_factory(std::string_view type);
bool is_barracks(std::string_view type);
bool is_radar(std::string_view type);
bool is_tech_lab(std::string_view type);
bool is_shipyard(std::string_view type);
bool is_superweapon_building(std::string_view type);
bool is_base_defense(std::string_view type);
bool is_anti_air_unit(std::string_view type);
bool is_anti_air_building(std::string_view type);
bool is_aircraft_unit(std::string_view type);
bool is_naval_unit(std::string_view type);
bool is_amphibious_unit(std::string_view type);
bool is_engineer(std::string_view type);
bool is_oil_derrick(std::string_view type);
bool is_combat_ground_unit(const UnitInfo& u);
int enemy_priority_score(const UnitInfo& e, bool for_air, bool for_naval);

// Module entry points
void update_intel(BotState& s, const Value& view, const TerrainGrid& grid, const MatchCache& cache);
void run_economy_and_production(BotState& s, OrderBook& book);
void run_air_and_naval(BotState& s, OrderBook& book);
void run_ground_combat_and_support(BotState& s, OrderBook& book);
void run_superweapons(BotState& s, OrderBook& book);

}  // namespace valkyrie
