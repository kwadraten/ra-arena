// world.h — observation model, map memory, object tracking, navigation and the order book.
#pragma once

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <climits>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

namespace polaris {

using ra_arena::Value;

// ---------------------------------------------------------------- geometry
constexpr int kN = 512;
constexpr int kCells = kN * kN;
constexpr std::uint8_t kUnknown = 255;
constexpr std::uint8_t kOob = 12;  // static table: cell outside the playable map

// Playable rectangle in rotated coordinates (u = x + y, v = x - y).  It comes from each map's
// LocalSize header and was verified against the engine: a march target outside it forfeits the
// match, a target inside it is always admitted (even outside the current sight).
struct PlayRect {
    int u0 = -100000, u1 = 100000, v0 = -100000, v1 = 100000;
};

inline int cell_of(int x, int y) { return y * kN + x; }
inline bool inside(int x, int y) { return x >= 0 && y >= 0 && x < kN && y < kN; }
inline int cell_x(int c) { return c % kN; }
inline int cell_y(int c) { return c / kN; }
inline int sqdist(int ax, int ay, int bx, int by) {
    const int dx = ax - bx, dy = ay - by;
    return dx * dx + dy * dy;
}
inline int cheb(int ax, int ay, int bx, int by) {
    return std::max(std::abs(ax - bx), std::abs(ay - by));
}
inline bool ends_with(std::string_view s, std::string_view suffix) {
    return s.size() >= suffix.size() && s.compare(s.size() - suffix.size(), suffix.size(), suffix) == 0;
}
inline bool contains(std::string_view s, std::string_view sub) {
    return s.find(sub) != std::string_view::npos;
}

// -------------------------------------------------------------- cell flags
enum : std::uint8_t {
    F_NOW = 1,      // present in this step's terrain sample (safe march target)
    F_EVER = 2,     // was sampled at least once
    F_VIS = 4,      // currently visible to this seat
    F_EXP = 8,      // has exploration data
    F_GEMS = 16,    // gem ore
    F_OBJ = 32,     // tree / pole / lamp
    F_ROCK = 64,    // blocking overlay (rock, wall, fence)
    F_BLD = 128,    // under a known building footprint
};

// ------------------------------------------------------------- type tables
enum : std::uint8_t {
    TF_COMBAT = 1, TF_HARV = 2, TF_MCV = 4, TF_ENG = 8, TF_AIR = 16, TF_SIEGE = 32, TF_SCOUT = 64,
};

struct TypeInfo {
    std::uint8_t cls = 0;  // 1 infantry, 2 vehicle, 3 aircraft, 4 building
    std::uint8_t flags = 0;
    std::uint8_t vs_air = 0, vs_inf = 0, vs_armor = 0, vs_bld = 0;
    std::uint8_t speed = 2;  // 1 slow, 2 normal, 3 fast
};

enum BKind : std::uint8_t {
    BK_OTHER, BK_CONYARD, BK_POWER, BK_REFINERY, BK_BARRACKS, BK_WAR, BK_RADAR, BK_TECH,
    BK_DEFENSE, BK_SUPER, BK_DEPOT, BK_IND, BK_OIL, BK_CLON,
};

inline BKind building_kind(std::string_view t) {
    if (ends_with(t, "CNST")) return BK_CONYARD;
    if (ends_with(t, "REFN")) return BK_REFINERY;
    if (ends_with(t, "POWR") || ends_with(t, "NRCT")) return BK_POWER;
    if (ends_with(t, "PILE") || ends_with(t, "HAND") || t == "YABRCK") return BK_BARRACKS;
    if (ends_with(t, "WEAP")) return BK_WAR;
    if (ends_with(t, "ADR") || ends_with(t, "AIRC") || t == "NAPSIS") return BK_RADAR;
    if (ends_with(t, "TECH")) return BK_TECH;
    if (ends_with(t, "DEPT") || ends_with(t, "GRND")) return BK_DEPOT;
    if (ends_with(t, "INDP")) return BK_IND;
    if (ends_with(t, "CLON")) return BK_CLON;
    if (ends_with(t, "MISL") || ends_with(t, "IRON") || ends_with(t, "CSPH") || ends_with(t, "WCLS")) return BK_SUPER;
    if (t == "CAOILD") return BK_OIL;
    if (contains(t, "PILL") || contains(t, "GUN") || contains(t, "CANN") || contains(t, "PRIS") ||
        contains(t, "TSLB") || contains(t, "FLAK") || contains(t, "BNKR") || contains(t, "WALL") ||
        contains(t, "SAM") || contains(t, "PSIS") || contains(t, "TUR") || contains(t, "TESLA") ||
        contains(t, "LASR") || contains(t, "GAGAP") || contains(t, "SPYSAT")) return BK_DEFENSE;
    return BK_OTHER;
}

inline TypeInfo unit_info(std::string_view t) {
    TypeInfo i;
    auto set = [&](std::uint8_t cls, std::uint8_t flags, std::uint8_t a, std::uint8_t inf, std::uint8_t arm,
                   std::uint8_t bld, std::uint8_t spd) {
        i.cls = cls; i.flags = flags; i.vs_air = a; i.vs_inf = inf; i.vs_armor = arm; i.vs_bld = bld; i.speed = spd;
    };
    if (t == "E1") set(1, TF_COMBAT, 0, 2, 1, 1, 2);
    else if (t == "E2") set(1, TF_COMBAT, 0, 2, 0, 1, 2);
    else if (t == "DOG" || t == "ADOG") set(1, TF_COMBAT | TF_SCOUT, 0, 3, 0, 0, 3);
    else if (t == "FLAKT") set(1, TF_COMBAT, 3, 1, 0, 1, 2);
    else if (t == "SHK") set(1, TF_COMBAT, 0, 3, 1, 2, 2);
    else if (t == "IVAN") set(1, TF_COMBAT, 0, 1, 1, 3, 2);
    else if (t == "BORIS") set(1, TF_COMBAT, 1, 3, 2, 3, 2);
    else if (t == "GGI") set(1, TF_COMBAT, 2, 2, 1, 1, 2);
    else if (t == "JUMPJET") set(1, TF_COMBAT | TF_AIR, 1, 2, 1, 1, 3);
    else if (t == "DESO") set(1, TF_COMBAT, 0, 3, 0, 2, 2);
    else if (t == "INIT" || t == "YURI" || t == "BRUTE") set(1, TF_COMBAT, 0, 3, 1, 1, 2);
    else if (t == "SENGINEER" || t == "ENGINEER") set(1, TF_ENG, 0, 0, 0, 0, 2);
    else if (t == "SPY") set(1, 0, 0, 0, 0, 0, 2);
    else if (t == "TERROR" || t == "DRON") set(2, TF_COMBAT, 0, 0, 2, 0, 3);
    else if (t == "HTNK" || t == "MTNK" || t == "TTNK") set(2, TF_COMBAT, 0, 1, 3, 1, 2);
    else if (t == "HTK") set(2, TF_COMBAT | TF_SCOUT, 3, 2, 0, 0, 3);
    else if (t == "APOC") set(2, TF_COMBAT, 0, 2, 3, 2, 2);
    else if (t == "V3" || t == "SREF") set(2, TF_COMBAT | TF_SIEGE, 0, 1, 1, 3, 1);
    else if (t == "FV") set(2, TF_COMBAT, 2, 1, 1, 1, 2);
    else if (t == "MGTK") set(2, TF_COMBAT, 0, 2, 2, 1, 2);
    else if (t == "LTNK") set(2, TF_COMBAT, 0, 1, 2, 1, 2);
    else if (t == "YTNK") set(2, TF_COMBAT, 3, 2, 1, 1, 2);
    else if (t == "MIND") set(2, TF_COMBAT, 0, 3, 1, 0, 2);
    else if (t == "SCHP") set(2, TF_COMBAT | TF_SIEGE, 0, 1, 1, 3, 1);
    else if (t == "DTRUCK") set(2, TF_COMBAT | TF_SIEGE, 0, 0, 0, 3, 2);
    else if (t == "CLEG" || t == "TANY") set(1, TF_COMBAT, 0, 3, 2, 2, 2);
    else if (t == "GHOST") set(1, TF_COMBAT, 0, 3, 1, 1, 2);
    else if (t == "BFRT" || t == "GAROBO") set(2, TF_COMBAT, 0, 2, 3, 2, 2);
    else if (t == "ZEP") set(3, TF_COMBAT | TF_AIR, 0, 2, 1, 3, 1);
    else if (t == "ORCA" || t == "BEAG" || t == "SHAD") set(3, TF_COMBAT | TF_AIR, 0, 2, 2, 2, 3);
    else if (t == "DISK") set(3, TF_COMBAT | TF_AIR, 0, 2, 1, 2, 2);
    else if (t == "HARV" || t == "CMIN" || t == "SMIN") set(2, TF_HARV, 0, 0, 0, 0, 2);
    else if (t == "SMCV" || t == "AMCV" || t == "PCV") set(2, TF_MCV, 0, 0, 0, 0, 1);
    else if (t == "TRUCK" || t == "DTRUCK" || t == "CRAB" || t == "CAPD") set(2, 0, 0, 0, 0, 0, 2);
    else set(0, TF_COMBAT, 1, 1, 1, 1, 2);  // unknown unit: assume it fights
    return i;
}

// Projectiles in flight are reported like aircraft: a V3 missile shows up as a "V3ROCKET" of
// category aircraft.  They are neither a threat nor worth a shot, so they must never make the
// bot build anti-air units.
inline bool is_projectile(std::string_view t) {
    return contains(t, "ROCKET") || contains(t, "MISSILE") || contains(t, "BOMB") ||
           t == "NAPALM" || t == "SHOCKWAVE" || t == "GASED" || t == "DEATHEYE";
}

inline TypeInfo type_info(std::string_view type, std::string_view category) {
    if (category == "building") {
        TypeInfo i;
        i.cls = 4;
        return i;
    }
    if (is_projectile(type)) return TypeInfo{};  // in flight: not a unit at all
    TypeInfo i = unit_info(type);
    if (i.cls == 0) {
        if (category == "infantry") i.cls = 1;
        else if (category == "aircraft") { i.cls = 3; i.flags |= TF_AIR; }
        else i.cls = 2;
    }
    return i;
}

struct Footprint {
    int w = 2, h = 2;
};

// Assumed footprints (the engine validates real ones; these only steer placement scoring).
inline Footprint footprint_of(std::string_view t) {
    if (ends_with(t, "CNST")) return {3, 3};
    if (ends_with(t, "REFN")) return {4, 3};
    if (ends_with(t, "WEAP")) return {4, 3};
    if (ends_with(t, "HAND") || ends_with(t, "PILE") || t == "YABRCK") return {3, 2};
    if (ends_with(t, "POWR")) return {2, 2};
    if (ends_with(t, "ADR") || ends_with(t, "AIRC") || t == "NAPSIS") return {3, 3};
    if (ends_with(t, "TECH") || ends_with(t, "DEPT") || ends_with(t, "GRND") || ends_with(t, "INDP") ||
        ends_with(t, "NRCT") || ends_with(t, "CLON") || ends_with(t, "MISL") || ends_with(t, "IRON") ||
        ends_with(t, "CSPH") || ends_with(t, "WCLS")) return {3, 3};
    if (building_kind(t) == BK_DEFENSE) return {1, 1};
    return {2, 2};
}

// -------------------------------------------------------------- capabilities
enum : std::uint32_t {
    C_MARCH = 1u << 0, C_ATTACK_MARCH = 1u << 1, C_MOVE = 1u << 2, C_ATTACK_MOVE = 1u << 3,
    C_GUARD = 1u << 4, C_STOP = 1u << 5, C_SCATTER = 1u << 6, C_SET_RALLY = 1u << 7,
    C_PRIMARY = 1u << 8, C_ENTER = 1u << 9, C_GARRISON = 1u << 10, C_ATTACK = 1u << 11,
};

inline std::uint32_t cap_bit(std::string_view s) {
    if (s == "march") return C_MARCH;
    if (s == "attack_march") return C_ATTACK_MARCH;
    if (s == "move") return C_MOVE;
    if (s == "attack_move") return C_ATTACK_MOVE;
    if (s == "guard") return C_GUARD;
    if (s == "stop") return C_STOP;
    if (s == "scatter") return C_SCATTER;
    if (s == "set_rally") return C_SET_RALLY;
    if (s == "primary_factory") return C_PRIMARY;
    if (s == "enter") return C_ENTER;
    if (s == "garrison") return C_GARRISON;
    if (s == "attack") return C_ATTACK;
    return 0;
}

// -------------------------------------------------------------- observations
struct Obj {
    std::string id;
    std::string type;
    std::string category;
    int x = 0, y = 0;
    int health = 100;
    int veterancy = 0;
    int cargo = -1;
    std::uint32_t caps = 0;
    TypeInfo info;
    BKind bk = BK_OTHER;
    bool is_building = false;
};

struct Enemy {
    std::string id;
    std::string type;
    std::string category;
    int x = 0, y = 0;
    int health = 100;
    TypeInfo info;
    BKind bk = BK_OTHER;
    bool is_building = false;
    bool is_air = false;
    bool is_combat = false;
};

struct Action {
    std::string id, kind, unit, type, category, target;
    int x = -1, y = -1;
};

struct Prod {
    std::string category, type, state;
    int progress = 0;
    int queued = 0;
};

struct Step {
    int tick = 0;
    int frame = 0;
    int max_orders = 128;
    int rally_x = 0, rally_y = 0;
    bool has_economy = false;
    long long credits = 0;
    int power_out = 0, power_drain = 0;
    std::vector<Obj> units;
    std::vector<Obj> buildings;
    std::vector<Enemy> enemies;
    std::vector<Obj> neutrals;
    std::vector<Action> actions;
    std::vector<Prod> production;
    std::vector<std::pair<std::string, std::string>> superweapons;
};

// ------------------------------------------------------------ persistent state
enum : std::uint8_t { R_NONE = 0, R_HOME = 1, R_STRIKE = 2, R_RING = 3, R_SCOUT = 4, R_ENG = 5 };

struct UnitMem {
    std::string alias;
    std::string type;
    int x = 0, y = 0;
    int prev_x = -1, prev_y = -1;
    int stuck = 0;
    int idle = 0;
    int last_order = -100000;
    int tx = -1, ty = -1;
    int health = 100;
    int seen = -1;
    std::uint8_t role = R_NONE;
    int ring_i = -1;
    int fail_cell = -1;
    int fail_until = 0;
    int fails = 0;
    bool ordered = false;
    std::string atk;  // last attack target alias, to avoid re-issuing the same shot every step
    // Where and when this unit was first seen under its current id.  The engine walks a freshly
    // built unit out of its factory by itself, and an order given while it is still on that cell
    // leaves it inside the footprint for the rest of the game.
    int born_step = -1;
    int born_x = -1, born_y = -1;
    int cargo = -1;          // last seen load (harvesters)
    int cargo_step = -100000;  // step at which the load last changed
    int harv_cell = -1;      // cell of the last harvest order
    int harv_step = -100000;
    int harv_cargo = -1;     // load when that order was given
    int harv_fails = 0;      // harvest orders in a row that raised nothing
    bool harv_march = false;  // walking to a field that still holds ore
    int harv_goal = -1;
    // Not ours: the unit first appeared where one of our own buildings had just vanished.  The
    // referee reports units that were hidden under a footprint as belonging to the seat that owns
    // the building, and in one game twenty-nine enemy riflemen joined our army that way - they
    // inflated its strength, they were ordered about and they never fought for us.
    bool foreign = false;
};

// The engine walks a freshly built unit out of its factory by itself, and an order given while
// it is still on the cell it was built on leaves it inside the footprint for the rest of the
// game: on hail-mary five of thirteen tanks sat in the war factory from the step they were
// built, and the wave they were counted in left without them.  So a unit is left alone for the
// first steps of its life, and a unit that is still on its build cell long after that is not
// counted anywhere - it cannot fight and it is not in the field.
constexpr int kFactorySteps = 10;
// Only vehicles come out of a factory footprint: infantry leaves the barracks on its own and
// was never seen stuck.
inline bool on_build_cell(const UnitMem& m, const Obj& u) {
    return m.born_step >= 0 && u.info.cls == 2 && u.x == m.born_x && u.y == m.born_y;
}
inline bool in_factory(const UnitMem& m, const Obj& u, int step) {
    return on_build_cell(m, u) && step - m.born_step < kFactorySteps;
}
inline bool factory_stuck(const UnitMem& m, const Obj& u, int step) {
    return on_build_cell(m, u) && step - m.born_step >= kFactorySteps;
}

struct BldMem {
    std::string alias;
    std::string type;
    int x = 0, y = 0;
    int health = 100;
    int seen = -1;
    bool repair_sent = false;
    int repair_step = -100000;
    int repair_health = 100;
    int rally_step = -100000;
    int rx = -1, ry = -1;
};

struct EnemyBld {
    int x = 0, y = 0;
    std::string type;
    int seen = -1;
};

// ------------------------------------------------------------------ order book
struct OrderBook {
    std::vector<std::string> out;
    std::vector<std::string> actors;
    std::vector<std::string> lanes;
    std::vector<std::string> ids;
    int cap = 128;
    int tick = 0;
    std::size_t bytes = 96;

    bool full() const { return static_cast<int>(out.size()) >= cap; }
    bool actor_used(std::string_view a) const {
        for (const auto& s : actors) if (s == a) return true;
        return false;
    }
    bool lane_used(std::string_view l) const {
        for (const auto& s : lanes) if (s == l) return true;
        return false;
    }
    bool push(std::string id, std::string_view actor, std::string_view lane) {
        if (id.empty() || id == "wait" || full()) return false;
        if (!actor.empty() && actor_used(actor)) return false;
        if (!lane.empty() && lane_used(lane)) return false;
        for (const auto& s : ids) if (s == id) return false;
        const std::size_t add = id.size() + 3;
        if (bytes + add > 15800) return false;
        bytes += add;
        if (!actor.empty()) actors.emplace_back(actor);
        if (!lane.empty()) lanes.emplace_back(lane);
        ids.emplace_back(id);
        out.push_back(std::move(id));
        return true;
    }
    bool candidate(const Action& a, std::string_view lane = {}) {
        if (a.id.empty() || a.id == "wait") return false;
        return push(a.id, a.unit, lane);
    }
    bool request(std::string_view kind, std::string_view actor, int x, int y) {
        std::string s = "r:" + std::to_string(tick) + ":" + std::string(kind) + ":" + std::string(actor) +
                        ":" + std::to_string(x) + ":" + std::to_string(y);
        return push(std::move(s), actor, {});
    }
};

// ----------------------------------------------------------------- navigation
// Reverse Dijkstra from a goal cell: dist[c] is the cost of the cheapest known route from c
// to the goal and next[c] is the following cell on that route.  Unknown cells are passable at a
// high cost so that paths may leave the explored area; the unit is only ever ordered to cells
// that are sampled in the current step.
struct NavField {
    int goal = -1;
    int built = -100000;
    std::vector<int> dist;
    std::vector<int> next;
    std::vector<int> touched;
    std::array<std::vector<int>, 8> buckets;

    void init() {
        dist.assign(kCells, INT_MAX);
        next.assign(kCells, -1);
    }
    void clear() {
        for (int c : touched) { dist[c] = INT_MAX; next[c] = -1; }
        touched.clear();
        for (auto& b : buckets) b.clear();
    }
};

// ----------------------------------------------------------------------- world
struct World {
    // map memory
    std::vector<std::uint8_t> kind;
    std::vector<std::uint8_t> flags;
    std::vector<int> now_list;
    std::vector<int> vis_list;
    std::vector<int> bld_list;
    int min_x = kN, min_y = kN, max_x = -1, max_y = -1;

    Step step;
    int step_no = 0;
    long long start_credits = 0;
    bool sw_enabled = false;

    std::unordered_map<std::string, UnitMem> units;
    std::unordered_map<std::string, BldMem> blds;
    std::vector<EnemyBld> enemy_blds;

    // geometry
    bool spawn_known = false;
    int my_sx = 0, my_sy = 0, en_sx = 0, en_sy = 0, cen_x = 0, cen_y = 0;
    int base_x = 0, base_y = 0;
    bool have_base = false;
    int conyard_step = -1;

    // MCV opening
    bool deploy_sent = false;
    int deploy_step = -1;
    int mcv_tx = -1, mcv_ty = -1;
    int mcv_wait = 0;
    std::vector<std::pair<int, int>> deploy_tried;
    // verified deploy sites (MCV cells) of the recognised map, best first
    std::vector<std::pair<int, int>> sites;
    std::vector<int> site_dists;  // how close to each site the MCV has to be before it deploys
    int site_i = 0;
    int site_x = -1, site_y = -1;
    int site_dist = 2;
    int mcv_stall = 0;
    int mcv_jiggle = 0;
    int mcv_jiggle_wait = 0;
    int mcv_last_x = -1, mcv_last_y = -1;
    int mcv_site_steps = 0;
    int my_side = 0;  // 0 = spawn A of the map table, 1 = spawn B
    PlayRect play;
    // space reserved for the war factory, and the scratch mask of buildable cells
    std::vector<std::uint8_t> resv;
    std::vector<std::uint8_t> mask;
    int resv_anchor = -1;
    bool war_done = false;
    int no_place_steps = 0;
    bool seen_air = false;  // an enemy aircraft has been spotted at some point
    int raids = 0;            // separate attacks on the base so far
    int raid_step = -100000;  // step of the most recent one
    bool raid_open = false;
    int threat_steps = 0;     // steps on which the base was under attack
    int save_started = -100000;  // the building lane is saving up for something
    int save_until = 0;
    int army_str = 0;         // fighting value of every unit we own
    int inf_built = 0;        // combat infantry bought so far: the squad is not an endless sink
    int eng_built = 0;        // engineers bought so far
    int shk_built = 0;        // shock troopers bought so far
    int def_built = 0;        // turrets bought so far
    int enemy_army_str = 0;   // fighting value of every enemy unit we can see
    int enemy_armor_str = 0;  // ... of which vehicles
    int enemy_inf_str = 0;    // ... of which infantry
    int enemy_def_str = 0;    // what the enemy base can shoot back with
    int my_def_str = 0;        // what our own turrets are worth in a fight at the gate
    int last_scout_step = -100000;  // when the last infantry scout was sent out
    int scout_spawn_step = -1;   // when a scout first stood at the enemy spawn
    int strike_spawn_step = -1;  // when a wave first stood at the enemy spawn
    bool en_mcv_seen = false;  // the enemy's MCV has been in sight at some point
    int en_mcv_x = 0, en_mcv_y = 0;  // where it was last seen: its base is there, not at the spawn
    int en_field_x = -1, en_field_y = -1;  // the ore field the enemy's base most likely stands on
    int hold_x = -1, hold_y = -1;  // where the home army stands when it will not meet the enemy
    int en_seen_x = -1, en_seen_y = -1;  // where enemy units were last seen far from our own base
    int en_seen_step = -100000;
    std::vector<int> reveal_cells;  // cells of our own buildings that vanished in the last steps
    int reveal_step = -100000;

    int bld_ready_since = -1;
    int def_ready_since = -1;

    // caches
    int stage_x = -1, stage_y = -1, stage_step = -100000;
    std::vector<int> ore;           // currently believed ore cells (explored + static hints)
    int ore_step = -100000;
    std::vector<int> static_ore;     // ore fields of the ladder maps, loaded at start-up
    std::vector<std::uint8_t> ore_static;  // cell belongs to a field of the map file
    std::vector<std::uint16_t> ore_field;  // size of the static field a cell belongs to (0: unknown)
    std::vector<std::uint8_t> ore_dead;  // static ore cells that were seen empty
    std::vector<std::pair<int, int>> derricks;  // oil derricks of the recognised map
    int map_max_x = 0, map_max_y = 0;
    int map_index = -1;
    std::vector<std::pair<int, int>> sectors;  // centres of sectors that still hold unexplored cells
    int sector_step = -100000;

    // military
    bool attack_active = false;
    int attack_start = 0;
    int attack_cool_until = 0;  // no new wave leaves before this step
    int waves = 0;
    int strike_goal = -1;
    int strike_goal_step = -100000;
    int scout_goal = -1;
    int scout_goal_step = -100000;
    std::unordered_map<int, int> sector_claim;
    std::vector<std::pair<int, int>> temp_block;  // (cell, step until which it is avoided)

    std::array<NavField, 3> fields;
    int field_rr = 0;

    World() {
        kind.assign(kCells, kUnknown);
        flags.assign(kCells, 0);
        ore_dead.assign(kCells, 0);
        ore_static.assign(kCells, 0);
        ore_field.assign(kCells, 0);
        resv.assign(kCells, 0);
        mask.assign(kCells, 0);
        for (auto& f : fields) f.init();
    }

    // ---- helpers
    bool is_ore(int c) const { return kind[c] == 5 || (flags[c] & F_GEMS) != 0; }
    bool known_passable(int c) const {
        const std::uint8_t k = kind[c];
        return k != kUnknown && k != kOob && k != 2 && k != 3 && k != 6 && (flags[c] & F_ROCK) == 0;
    }
    bool open_cell(int c) const {
        return known_passable(c) && (flags[c] & (F_BLD | F_OBJ)) == 0 && (flags[c] & F_NOW) != 0;
    }
    // Where the enemy's base most likely is: where its MCV was last seen, else its spawn.  The
    // enemy usually deploys well away from the spawn, and a wave that marches on the spawn walks
    // past the base it is supposed to destroy.
    int guess_x() const {
        if (en_mcv_seen) return en_mcv_x;
        return en_field_x >= 0 ? en_field_x : std::clamp(en_sx, 0, kN - 1);
    }
    int guess_y() const {
        if (en_mcv_seen) return en_mcv_y;
        return en_field_y >= 0 ? en_field_y : std::clamp(en_sy, 0, kN - 1);
    }
    bool in_playable(int x, int y) const {
        if (!inside(x, y)) return false;
        const int u = x + y, v = x - y;
        return u >= play.u0 && u <= play.u1 && v >= play.v0 && v <= play.v1;
    }
    bool march_ok(int x, int y) const {
        return in_playable(x, y) && (flags[cell_of(x, y)] & F_BLD) == 0;
    }
    bool is_foreign(const Obj& u) const {
        auto it = units.find(u.id);
        return it != units.end() && it->second.foreign;
    }
    // No cell of one of our own buildings within `margin` cells of (x, y).  Infantry that walks
    // under a building disappears from the observation until the building is destroyed: it cannot
    // be ordered, it does not shoot and it does not count in the army.  Thirteen riflemen and two
    // engineers spent half a game inside a war factory that way, so the places where the squad
    // stands are kept clear of the base's own footprints.
    bool clear_of_bld(int x, int y, int margin) const {
        for (int yy = y - margin; yy <= y + margin; ++yy) {
            for (int xx = x - margin; xx <= x + margin; ++xx) {
                if (!inside(xx, yy)) continue;
                if (flags[cell_of(xx, yy)] & F_BLD) return false;
            }
        }
        return true;
    }
    // an enemy aircraft that can actually shoot is in sight right now
    bool air_threat() const {
        for (const Enemy& e : step.enemies) {
            if (e.is_air && e.is_combat) return true;
        }
        return false;
    }
    bool enemy_near(int x, int y, int r) const {
        for (const Enemy& e : step.enemies) {
            if (e.is_building || !e.is_combat) continue;
            if (sqdist(e.x, e.y, x, y) < r * r) return true;
        }
        return false;
    }
    // A free cell on the ring around a refinery footprint, nearest to the harvester.
    bool dock_cell(const Obj& refn, const Obj& u, int& gx, int& gy) const {
        const Footprint fp = footprint_of(refn.type);
        int best = -1, bd = INT_MAX;
        for (int y = refn.y - 1; y <= refn.y + fp.h; ++y) {
            for (int x = refn.x - 1; x <= refn.x + fp.w; ++x) {
                const bool ring = x == refn.x - 1 || x == refn.x + fp.w || y == refn.y - 1 || y == refn.y + fp.h;
                if (!ring || !inside(x, y)) continue;
                const int c = cell_of(x, y);
                if (!(flags[c] & F_NOW) || !known_passable(c) || (flags[c] & F_BLD)) continue;
                const int d = sqdist(x, y, u.x, u.y);
                if (d < bd) {
                    bd = d;
                    best = c;
                }
            }
        }
        if (best < 0) return false;
        gx = cell_x(best);
        gy = cell_y(best);
        return true;
    }
    // enemy fighting units close to the base
    bool base_threat(int r) const {
        for (const Enemy& e : step.enemies) {
            if (e.is_building || !e.is_combat) continue;
            if (sqdist(e.x, e.y, base_x, base_y) < r * r) return true;
        }
        return false;
    }
    bool temp_blocked(int c, int step) const {
        for (const auto& t : temp_block) if (t.first == c && t.second > step) return true;
        return false;
    }
    int nav_cost(int c) const {
        const std::uint8_t f = flags[c];
        if (f & F_BLD) return -1;
        const std::uint8_t k = kind[c];
        if (k == kUnknown) return 4;
        if (k == kOob || k == 2 || (f & F_ROCK)) return -1;
        if (k == 3 || k == 6) return 6;  // cliffs / shore: passable in places, avoid when possible
        if (f & F_OBJ) return 3;
        return 1;
    }

    // ---- parsing
    void begin_step(const Value& view);
    void parse_obj(const Value& v, bool building);
    void update_map(const Value& view);
    void track_objects();
    void identify_spawn();

    // ---- navigation
    const NavField& field_to(int goal);
    bool waypoint(const NavField& f, int from, int max_steps, int& wx, int& wy) const;

    // ---- caches
    void refresh_ore();
    void load_static_map();
    void load_sites();
    void refresh_sectors();
    void refresh_stage();
};

}  // namespace polaris
