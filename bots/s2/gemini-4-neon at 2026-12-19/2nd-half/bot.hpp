#pragma once

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace kb {

using ra_arena::MatchCache;
using ra_arena::TerrainGrid;
using ra_arena::Value;

enum class GameMode {
    Unknown,
    Battle,
    Meatgrind,
    NavalWar,
    MegaWealth
};

struct Point {
    int x = 0;
    int y = 0;
    bool valid() const { return x > 0 || y > 0; }
};

inline int dist2(int x1, int y1, int x2, int y2) {
    int dx = x1 - x2;
    int dy = y1 - y2;
    return dx * dx + dy * dy;
}

inline double dist(int x1, int y1, int x2, int y2) {
    return std::sqrt(static_cast<double>(dist2(x1, y1, x2, y2)));
}

inline int manhattan(int x1, int y1, int x2, int y2) {
    return std::abs(x1 - x2) + std::abs(y1 - y2);
}

inline bool has_cap(const Value& obj, std::string_view cap) {
    for (const auto& c : obj["capabilities"].array()) {
        if (c.string() == cap) return true;
    }
    return false;
}

// Fast per-tick parsed data structures (avoids repeated O(N) Value["key"] linear lookups)
struct UnitInfo {
    std::string id;
    std::string type;
    std::string category;
    std::string mode;
    std::string owner;
    int x = 0;
    int y = 0;
    int health = 100;
    int cargo = 0;
    int occupants = 0;
    int capacity = 0;
    int veterancy = 0;
    bool can_move = false;
    bool can_attack_move = false;
    bool can_march = false;
    bool can_attack_march = false;
    bool can_guard = false;
    bool can_guard_cell = false;
    bool can_stop = false;
    bool can_scatter = false;
    bool can_enter = false;
    bool can_garrison = false;
    bool can_move_target = false;
    bool can_attack_move_target = false;
    bool can_plant_c4 = false;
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
};

struct ProdInfo {
    std::string category;
    std::string type;
    std::string state;
    int progress = 0;
    int queued = 0;
};

struct RememberedEnemy {
    int x = 0;
    int y = 0;
    std::string type;
    std::string category;
    int last_seen_frame = 0;
    bool is_building = false;
    bool is_base_core = false;
};

// Strict order book: prevents protocol_error / invalid_action forfeits.
struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used_actors;
    std::unordered_set<std::string> used_lanes;
    std::unordered_set<std::string> used_targets;
    bool used_superweapon = false;
    int cap = 128;
    std::size_t approx_bytes = 64;

    bool full() const {
        return static_cast<int>(orders.size()) >= cap || approx_bytes >= 15200;
    }

    bool actor_used(std::string_view actor) const {
        if (actor.empty()) return false;
        return used_actors.find(std::string(actor)) != used_actors.end();
    }

    bool lane_used(std::string_view lane) const {
        if (lane.empty()) return false;
        return used_lanes.find(std::string(lane)) != used_lanes.end();
    }

    bool push_raw(const std::string& order_id, std::string_view actor = {},
                  std::string_view lane = {}, bool is_sw = false) {
        if (order_id.empty() || order_id == "wait" || full()) return false;
        if (approx_bytes + order_id.size() + 6 > 15800) return false;
        if (is_sw && used_superweapon) return false;
        if (!actor.empty() && actor_used(actor)) return false;
        if (!lane.empty() && lane_used(lane)) return false;
        orders.push_back(order_id);
        approx_bytes += order_id.size() + 3;
        if (is_sw) used_superweapon = true;
        if (!actor.empty()) used_actors.insert(std::string(actor));
        if (!lane.empty()) used_lanes.insert(std::string(lane));
        return true;
    }

    bool push_action(const ActionInfo& a) {
        if (a.kind == "produce" || a.kind == "hold" || a.kind == "resume" ||
            a.kind == "cancel" || a.kind == "place") {
            return push_raw(a.id, {}, a.category, false);
        }
        if (a.kind == "detonate") {
            if (!a.target.empty() && used_targets.count(a.target)) return false;
            if (push_raw(a.id)) {
                if (!a.target.empty()) used_targets.insert(a.target);
                return true;
            }
            return false;
        }
        return push_raw(a.id, a.unit, {}, false);
    }
};

// Classification helpers for Korea / Allied + enemy units
inline bool is_building_type(std::string_view t) {
    if (t.size() < 4) return false;
    // Common building prefixes
    if (t.starts_with("GA") || t.starts_with("NA") || t.starts_with("YA") ||
        t.starts_with("AM") || t.starts_with("CA") || t.starts_with("GT")) {
        // Exclude vehicles that start with AM/GA/NA/YA/CA
        if (t == "AMCV" || t == "CAOS") return false;
        return true;
    }
    if (t == "TESLA" || t == "ATESLA") return true;
    return false;
}

inline bool is_mcv(std::string_view t) {
    return t == "AMCV" || t == "SMCV" || t == "PCV";
}

inline bool is_conyard(std::string_view t) {
    return t == "GACNST" || t == "NACNST" || t == "YACNST";
}

inline bool is_harvester(std::string_view t) {
    return t == "CMIN" || t == "HARV" || t == "SMIN" || t == "SLAV";
}

inline bool is_refinery(std::string_view t) {
    return t == "GAREFN" || t == "NAREFN" || t == "YAREFN";
}

inline bool is_power(std::string_view t) {
    return t == "GAPOWR" || t == "NAPOWR" || t == "NANRCT" || t == "YAPOWR";
}

inline bool is_barracks(std::string_view t) {
    return t == "GAPILE" || t == "NAHAND" || t == "YABRCK";
}

inline bool is_war_factory(std::string_view t) {
    return t == "GAWEAP" || t == "NAWEAP" || t == "YAWEAP";
}

inline bool is_radar(std::string_view t) {
    return t == "GAAIRC" || t == "AMRADR" || t == "NARADR" || t == "NAPSIS";
}

inline bool is_tech_lab(std::string_view t) {
    return t == "GATECH" || t == "NATECH" || t == "YATECH";
}

inline bool is_shipyard(std::string_view t) {
    return t == "GAYARD" || t == "NAYARD" || t == "YAYARD";
}

inline bool is_superweapon_building(std::string_view t) {
    return t == "GAWEAT" || t == "GACSPH" || t == "NAMISL" ||
           t == "NAIRON" || t == "YAPPET" || t == "YAGNTC";
}

inline bool is_aa_defense(std::string_view t) {
    return t == "NASAM" || t == "NAFLAK" || t == "YAGGUN";
}

inline bool is_ground_defense(std::string_view t) {
    return t == "GAPILL" || t == "ATESLA" || t == "GTGCAN" ||
           t == "NALASR" || t == "TESLA" || t == "NABNKR" ||
           t == "YAGGUN" || t == "YAPSYT" || t == "NATBNK";
}

inline bool is_naval_unit(std::string_view t) {
    return t == "DEST" || t == "CARRIER" || t == "DLPH" || t == "AEGIS" || t == "LCRF" ||
           t == "SUB" || t == "DRED" || t == "HYD" || t == "SQD" || t == "SAPC" ||
           t == "BSUB" || t == "YHVR";
}

inline bool is_underwater_unit(std::string_view t) {
    return t == "BSUB" || t == "SUB" || t == "SQD" || t == "DLPH";
}

inline bool is_aircraft_unit(std::string_view t) {
    return t == "BEAG" || t == "ORCA" || t == "SHAD" || t == "JUMPJET" ||
           t == "ZEP" || t == "SCHP" || t == "DISK" || t == "HORNET" || t == "ASW";
}

inline bool is_aa_capable(std::string_view t) {
    return t == "FV" || t == "GGI" || t == "AEGIS" || t == "NASAM" ||
           t == "FLAKT" || t == "HTK" || t == "HYD" || t == "NAFLAK" ||
           t == "YTNK" || t == "YAGGUN" || t == "APOC" || t == "JUMPJET";
}

inline bool is_amphibious_unit(std::string_view t) {
    return t == "ROBO" || t == "LCRF" || t == "TANY" || t == "GHOST" ||
           t == "SAPC" || t == "YHVR" || t == "YURIPR";
}

inline bool is_enemy_mind_controller(std::string_view t) {
    return t == "YURI" || t == "YURIPR" || t == "MIND" || t == "YAPSYT";
}

inline bool is_infantry_type(std::string_view t) {
    return t == "E1" || t == "E2" || t == "GGI" || t == "ADOG" || t == "DOG" ||
           t == "ENGINEER" || t == "SENGINEER" || t == "YENGINEER" ||
           t == "TANY" || t == "GHOST" || t == "SPY" || t == "SNIPE" ||
           t == "CLEG" || t == "JUMPJET" || t == "FLAKT" || t == "SHK" ||
           t == "DESO" || t == "TERROR" || t == "IVAN" || t == "BORIS" ||
           t == "INIT" || t == "BRUTE" || t == "VIRUS" || t == "YURI" || t == "YURIPR";
}

// Persistent cross-tick memory for our bot
struct BotState {
    // Mode & map metadata
    GameMode mode = GameMode::Unknown;
    std::string map_name;
    int map_width = 200;
    int map_height = 200;
    int iso_w = 90;
    int iso_h = 110;
    // Playable isometric diamond bounds in rx-ry coords (s = x+y, d = x-y)
    // Strictly guaranteed inside VERA20K LocalSize so march/attack_march NEVER forfeits!
    int diag_s_min = 104;
    int diag_s_max = 276;
    int diag_d_min = -80;
    int diag_d_max = 80;
    bool is_island_map = false;

    // Base & spawn intelligence
    bool initialized = false;
    Point home{0, 0};
    Point rally{100, 100};
    int my_waypoint_idx = -1;
    std::vector<Point> candidate_enemy_spawns;
    std::vector<Point> known_oils;
    std::vector<Point> known_pyramids;
    std::vector<Point> water_rally_points;
    int next_scout_spawn_idx = 0;

    // Persistent enemy intel
    std::vector<RememberedEnemy> remembered_enemies;
    Point primary_enemy_base{0, 0};
    bool enemy_base_confirmed = false;
    std::string enemy_faction; // "allies", "soviet", "yuri", or ""
    bool enemy_has_air = false;
    bool enemy_has_naval = false;
    bool enemy_has_subs = false;
    bool enemy_has_yuri_mc = false;
    bool enemy_has_superweapon = false;
    bool enemy_has_deso = false;
    bool enemy_inf_rush = false;
    int enemy_inf_seen_near_home = 0;
    int enemy_eng_seen_near_home = 0;
    int enemy_tank_seen = 0;
    int last_enemy_seen_frame = -10000;
    // Track which E1/GGI have already been deployed so we don't spam-toggle deploy!
    std::unordered_set<std::string> deployed_infantry;

    // Terrain memory (0..11 kind, -1 unknown; flat 256x256 since maps <= 200x200)
    static constexpr int kGridDim = 256;
    std::array<int8_t, kGridDim * kGridDim> terrain_kind{};
    std::array<uint8_t, kGridDim * kGridDim> ore_grid{}; // 0 none, 1 ore, 2 gems
    int total_ore_seen = 0;
    Point nearest_ore{0, 0};

    // Wave & economy tracking
    int last_wave_frame = -10000;
    bool attack_wave_active = false;
    int wave_start_frame = 0;
    int last_beag_strike_frame = -10000;
    int last_harv_check_frame = -1000;
    int peak_credits = 10000;
    int mcv_move_attempts = 0;
    int last_base_under_attack_frame = -10000;
    Point last_threat_pos{0, 0};
    int initial_oil_engineers_built = 0;
    int oil_derricks_owned = 0;
    int spysat_built_frame = -1;
    bool has_ever_deployed = false;

    // Anti-spam per-unit command cooldowns (CRITICAL for VERA20K: CMIN/BEAG/AMCV/LCRF!)
    std::unordered_map<std::string, int> last_harvest_frame;
    std::unordered_map<std::string, int> last_beag_attack_frame;
    std::unordered_map<std::string, int> last_beag_land_frame;
    std::unordered_map<std::string, Point> last_unit_pos;
    std::unordered_map<std::string, int> unit_stuck_ticks;
    int last_mcv_deploy_frame = -1000;
    int last_lcrf_cmd_frame = -1000;
    int last_board_frame = -1000;
    int last_capture_frame = -1000;

    // Per-tick parsed snapshot (cleared & filled every step)
    int tick = 0;
    int frame = 0;
    int credits = 10000;
    int power_out = 0;
    int power_drain = 0;
    bool has_explored_terrain = false;

    std::vector<UnitInfo> units;
    std::vector<UnitInfo> buildings;
    std::vector<UnitInfo> enemies;
    std::vector<UnitInfo> neutrals;
    std::vector<ActionInfo> actions;
    std::vector<ProdInfo> production;

    // Quick indices into actions
    std::vector<int> act_deploy;
    std::vector<int> act_place;
    std::vector<int> act_produce;
    std::vector<int> act_attack;
    std::vector<int> act_attack_move;
    std::vector<int> act_move;
    std::vector<int> act_harvest;
    std::vector<int> act_capture;
    std::vector<int> act_repair;
    std::vector<int> act_board;
    std::vector<int> act_unload;
    std::vector<int> act_sell;
    std::vector<int> act_hold;
    std::vector<int> act_resume;
    std::vector<int> act_cancel;

    // Quick unit/building counts
    std::unordered_map<std::string, int> bld_count;
    std::unordered_map<std::string, int> unit_count;
    std::unordered_map<std::string, bool> prod_active; // category -> has active item
    std::unordered_map<std::string, std::string> prod_type; // category -> active type
    std::unordered_map<std::string, std::string> prod_state; // category -> state
    std::unordered_set<std::string> offered_produce; // type -> offered this tick
    std::unordered_map<std::string, int> unit_idx_by_id;
    std::unordered_map<std::string, int> bld_idx_by_id;
    std::unordered_map<std::string, int> enemy_idx_by_id;

    // Superweapons available this tick: (type, target_shape)
    std::vector<std::pair<std::string, std::string>> ready_superweapons;

    BotState() {
        terrain_kind.fill(-1);
        ore_grid.fill(0);
    }

    int count_bld(const std::string& t) const {
        auto it = bld_count.find(t);
        return it == bld_count.end() ? 0 : it->second;
    }

    int count_unit(const std::string& t) const {
        auto it = unit_count.find(t);
        return it == unit_count.end() ? 0 : it->second;
    }

    bool is_producing(const std::string& t) const {
        for (const auto& p : production) {
            if (p.type == t) return true;
        }
        return false;
    }

    bool lane_busy(const std::string& cat) const {
        auto it = prod_active.find(cat);
        return it != prod_active.end() && it->second;
    }

    bool can_produce_type(const std::string& t) const {
        return offered_produce.count(t) > 0;
    }

    int8_t cell_kind(int x, int y) const {
        if (x < 0 || y < 0 || x >= kGridDim || y >= kGridDim) return -1;
        return terrain_kind[y * kGridDim + x];
    }

    bool is_water(int x, int y) const {
        return cell_kind(x, y) == 2;
    }

    bool is_passable_land(int x, int y) const {
        int8_t k = cell_kind(x, y);
        return k == 0 || k == 1 || k == 4 || k == 5;
    }

    // Clamp ANY (x, y) strictly inside the playable isometric diamond!
    // Prevents EVERY single out-of-diamond march/attack_march invalid_action forfeit!
    Point clamp_playable(int x, int y) const {
        int s = std::clamp(x + y, diag_s_min, diag_s_max);
        int d = std::clamp(x - y, diag_d_min, diag_d_max);
        if (((s ^ d) & 1) != 0) {
            if (s < diag_s_max) ++s;
            else --s;
        }
        int cx = (s + d) / 2;
        int cy = (s - d) / 2;
        cx = std::clamp(cx, 1, std::max(1, std::min(510, map_width - 2)));
        cy = std::clamp(cy, 1, std::max(1, std::min(510, map_height - 2)));
        return {cx, cy};
    }

    bool in_playable_diamond(int x, int y) const {
        int s = x + y;
        int d = x - y;
        return x >= 1 && y >= 1 && x < map_width - 1 && y < map_height - 1 &&
               s >= diag_s_min && s <= diag_s_max && d >= diag_d_min && d <= diag_d_max;
    }
};

// Module entry points
void update_intel(BotState& st, const Value& view, const TerrainGrid& grid, const MatchCache& cache);
void run_macro(BotState& st, OrderBook& book, const Value& view, const MatchCache& cache);
void run_combat(BotState& st, OrderBook& book, const Value& view);

// Shared tactical helpers
Point pick_enemy_target_point(const BotState& st);
int score_enemy_target(const BotState& st, const UnitInfo& e, std::string_view attacker_type, int ax, int ay);
bool issue_move_or_march(const BotState& st, OrderBook& book, const UnitInfo& u, int tx, int ty, bool attack_move);

} // namespace kb
