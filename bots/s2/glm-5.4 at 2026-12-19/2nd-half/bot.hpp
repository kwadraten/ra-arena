// kstorm — shared header. Korea (Alliance, side 1) bot for RA Arena season 2.
#pragma once
#include "ra_arena_bot.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace kst {

constexpr int kMapSide = 512;

inline int dist(int ax, int ay, int bx, int by) {
    int dx = ax - bx, dy = ay - by;
    return static_cast<int>(std::sqrt(static_cast<double>(dx * dx + dy * dy)) + 0.5);
}
inline int dist2(int ax, int ay, int bx, int by) {
    int dx = ax - bx, dy = ay - by;
    return dx * dx + dy * dy;
}

// ---------------------------------------------------------------------------
// Type classification (rules IDs). See docs/bot-api.md.
// ---------------------------------------------------------------------------
inline bool is_harvester(std::string_view t) { return t == "CMIN" || t == "HARV" || t == "SMIN"; }
inline bool is_mcv(std::string_view t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
inline bool is_engineer(std::string_view t) { return t == "ENGINEER"; }
inline bool is_conyard(std::string_view t) { return t == "GACNST" || t == "NACNST" || t == "YACNST"; }
inline bool is_refinery(std::string_view t) { return t == "GAREFN" || t == "NAREFN" || t == "YAREFN"; }
inline bool is_power(std::string_view t) { return t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR"; }
inline bool is_oilderrick(std::string_view t) { return t == "CAOILD"; }

// ---------------------------------------------------------------------------
// Observation structs (rebuilt every tick; ids valid only this tick).
// ---------------------------------------------------------------------------
struct Obj {
    std::string id;
    std::string type;
    std::string category;
    std::string mode;
    int x = 0, y = 0, hp = 100;
    int cargo = 0, capacity = 0, occupants = 0;
    bool has_cargo = false;
    int mem_id = -1;      // index into State::umem (own units only, -1 otherwise)
    std::vector<std::string> caps;
    bool cap(std::string_view c) const {
        return std::find(caps.begin(), caps.end(), c) != caps.end();
    }
    bool is_infantry() const { return category == "infantry"; }
    bool is_building() const { return category == "building"; }
    bool is_aircraft() const { return category == "aircraft"; }
    bool is_naval() const { return category == "naval" || category == "ship"; }
};

struct Action {
    std::string id, kind, unit, type, category, target;
    int x = -1, y = -1;
};

struct Prod {
    std::string category, type, state;
    int progress = 0, queued = 0;
};

struct Player {
    std::string name, country;
    bool own = false, defeated = false;
};

// Persistent map memory (explored terrain kinds, ore, obstacles, water).
// Building footprint in observation cells (anchor = top-left cell). Source: artmd.ini Foundation.
inline bool foundation(const std::string& t, int& w, int& h) {
    struct F { const char* t; int w, h; };
    static const F tab[] = {
        {"GACNST", 4, 4}, {"NACNST", 4, 4}, {"YACNST", 4, 4},
        {"GAPOWR", 2, 2}, {"NAPOWR", 3, 2}, {"YAPOWR", 2, 2}, {"GAAPWR", 3, 3}, {"NAAPWR", 3, 3},
        {"GAPILE", 3, 2}, {"NAHAND", 2, 2}, {"YABRCK", 2, 2},
        {"GAREFN", 4, 3}, {"NAREFN", 4, 3}, {"YAREFN", 4, 3},
        {"GAWEAP", 3, 5}, {"NAWEAP", 3, 5}, {"YAWEAP", 3, 5},
        {"GAAIRC", 3, 2}, {"NARADR", 2, 2}, {"NAPSIS", 2, 2}, {"AMRADR", 3, 2},
        {"GAYARD", 4, 4}, {"NAYARD", 4, 4}, {"YAYARD", 4, 4},
        {"GADEPT", 3, 3}, {"NADEPT", 3, 3}, {"YAGRND", 3, 3},
        {"GATECH", 3, 2}, {"NATECH", 3, 3}, {"YATECH", 3, 3},
        {"GAOREP", 3, 3}, {"GAROBO", 2, 2}, {"GASPYSAT", 1, 1}, {"GAGAP", 1, 1},
        {"GAPILL", 1, 1}, {"NASAM", 1, 1}, {"PBOX", 1, 1}, {"NAFLAK", 1, 1}, {"TESLA", 1, 1},
        {"ATESLA", 1, 1}, {"GTGCAN", 2, 1}, {"PRISM", 1, 1}, {"NALASR", 1, 1}, {"YAGGUN", 1, 1},
        {"GAWALL", 1, 1}, {"NAWALL", 1, 1}, {"GAFWLL", 1, 1}, {"CAFNCE", 1, 1}, {"GALITE", 1, 1},
        {"GACSPH", 3, 3}, {"GAWEAT", 3, 3}, {"NAIRON", 2, 2}, {"NAMISL", 3, 3},
        {"CAOILD", 2, 2}, {"CAMACH", 2, 2}, {"CAHOSP", 2, 2}, {"CAAIRP", 3, 2}, {"CAPRS03", 0, 0},
    };
    for (const F& f : tab)
        if (t == f.t) { w = f.w; h = f.h; return w > 0; }
    return false;
}

struct MapMem {
    std::vector<uint8_t> kind;    // 255 = unknown
    std::vector<uint8_t> flags;   // bit0 ore(kind5) bit1 obstacle bit2 water bit3 visible-now bit4 gems
    std::vector<uint8_t> bld;     // building footprint occupancy this tick (1 = occupied)
    MapMem() : kind(kMapSide * kMapSide, 255), flags(kMapSide * kMapSide, 0), bld(kMapSide * kMapSide, 0) {}
    inline int idx(int x, int y) const { return y * kMapSide + x; }
    inline bool in(int x, int y) const { return x >= 0 && y >= 0 && x < kMapSide && y < kMapSide; }
    inline int kind_at(int x, int y) const { return in(x, y) ? kind[idx(x, y)] : 255; }
    inline bool known(int x, int y) const { return in(x, y) && kind[idx(x, y)] != 255; }
    inline bool ore(int x, int y) const { return in(x, y) && (flags[idx(x, y)] & 1); }
    inline bool obstacle(int x, int y) const { return in(x, y) && (flags[idx(x, y)] & 2); }
    inline bool water(int x, int y) const { return in(x, y) && (flags[idx(x, y)] & 4); }
    inline bool passable_land(int x, int y) const {
        if (!in(x, y)) return false;
        int k = kind[idx(x, y)];
        if (k == 255) return false;
        if (k == 2 || k == 3 || k == 4 || k == 8 || k == 9) return false;  // water/rock/wall-ish
        if (flags[idx(x, y)] & 2) return false;
        return bld[idx(x, y)] == 0;
    }
    // Mark all cells of a building footprint (anchor = top-left).
    void mark_building(int x, int y, int w, int h) {
        for (int yy = y; yy < y + h; ++yy)
            for (int xx = x; xx < x + w; ++xx)
                if (in(xx, yy)) bld[idx(xx, yy)] = 1;
    }
    void clear_buildings() { std::fill(bld.begin(), bld.end(), 0); }
    // Ground target selection helper: nearest known passable land cell to (x,y).
    bool find_land_near(int x, int y, int radius, int& ox, int& oy) const {
        if (passable_land(x, y)) { ox = x; oy = y; return true; }
        for (int r = 1; r <= radius; ++r)
            for (int dy = -r; dy <= r; ++dy)
                for (int dx = -r; dx <= r; ++dx) {
                    if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                    if (passable_land(x + dx, y + dy)) { ox = x + dx; oy = y + dy; return true; }
                }
        return false;
    }
    bool find_water_near(int x, int y, int radius, int& ox, int& oy) const {
        if (water(x, y)) { ox = x; oy = y; return true; }
        for (int r = 1; r <= radius; ++r)
            for (int dy = -r; dy <= r; ++dy)
                for (int dx = -r; dx <= r; ++dx) {
                    if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                    if (water(x + dx, y + dy)) { ox = x + dx; oy = y + dy; return true; }
                }
        return false;
    }
};

struct EnemyMem {
    std::string type, category;
    int x, y, tick, hp;
};

struct UnitMem {
    int id = 0;
    std::string type;
    int x = 0, y = 0, tick = -1;        // last position / tick seen
    int still_ticks = 0;   // consecutive ticks without moving
    int last_order_tick = -100;
    int cargo = 0;
    int role = 0;          // module-specific
    int harvest_tick = -1; // tick of active harvest loop (-1 = needs (re)issue)
    int flee_tick = -1;    // tick when a harvester last fled a threat
    int tx = -1, ty = -1;  // last order target
    int hp = 100;
    std::string last_kind;      // last order kind (repeat guard)
    std::string last_target;    // last object target
    int last_x = -1, last_y = -1;
    bool matched = false;  // scratch for this tick's matching
    int data = 0;          // module-specific
};

// Cross-tick bot state. Everything lives in memory only.
struct State {
    std::string mode;             // battle / meatgrind / navalwar / megawealth / ""
    std::string mapName;
    std::string enemyCountry;
    int mapW = 0, mapH = 0;
    bool haveMatchInfo = false;
    int myWaypoint = -1, enemyWaypoint = -1;
    std::vector<std::pair<int, int>> waypoints;
    std::vector<int> baseXs;      // unused
    int baseX = -1, baseY = -1;   // construction yard position
    int spawnX = -1, spawnY = -1; // initial MCV position
    bool enemyBaseKnown = false;
    int enemyBaseX = -1, enemyBaseY = -1;
    int enemyBaseTick = -1;
    std::vector<EnemyMem> enemiesSeen;
    std::vector<EnemyMem> neutralMem;   // remembered neutral buildings (oil derricks etc.)
    std::vector<UnitMem> umem;     // persistent per-unit memory; Obj::mem_id indexes this
    MapMem map;
    int firstEnemySeenTick = -1;
    int creditsPrev = 0, creditsTick = 0;
    int incomePerTick = 0;        // rolling estimate
    int startTick = 0;
    int deployTried = 0;
    // per-module scratch (free to use)
    int econStage = 0;
    int combatStage = 0;
    int lastAttackTick = -1;
    int attackWave = 0;
    int ticksSinceProgress = 0;
    int prodTicksIdle = 0;
    int scoutWaypointIdx = 0;
    std::vector<int> scoutVisited;
    bool scoutDone = false;
};

// ---------------------------------------------------------------------------
// Per-tick world snapshot.
// ---------------------------------------------------------------------------
struct World {
    int tick = 0, frame = 0, maxOrders = 128;
    int credits = 0, powerOut = 0, powerDrain = 0;
    std::vector<Obj> units, buildings, enemies, neutral;
    std::vector<Action> actions;
    std::vector<Prod> production;
    std::vector<Player> players;
    std::vector<int> rally;
    const ra_arena::Value* view = nullptr;

    const Prod* prod(const std::string& category) const {
        for (const Prod& p : production)
            if (p.category == category) return &p;
        return nullptr;
    }
    bool queue_active(const std::string& category) const {
        const Prod* p = prod(category);
        return p && (p->state == "building" || p->state == "paused");
    }
    // Produce candidates of a category.
    std::vector<const Action*> produce_candidates(const char* category) const {
        std::vector<const Action*> out;
        for (const Action& a : actions)
            if (a.kind == "produce" && a.category == category) out.push_back(&a);
        return out;
    }
    const Action* produce_for(std::string_view type) const {
        for (const Action& a : actions)
            if (a.kind == "produce" && a.type == type) return &a;
        return nullptr;
    }
    bool offered(std::string_view type) const { return produce_for(type) != nullptr; }
    int count_type(const std::vector<Obj>& list, std::string_view type) const {
        int n = 0;
        for (const Obj& o : list) if (o.type == type) ++n;
        return n;
    }
    int count_building(std::string_view type) const { return count_type(buildings, type); }
    // Queued-or-in-progress count of a type over all production categories.
    int queued_count(std::string_view type) const {
        int n = 0;
        for (const Prod& p : production)
            if (p.type == type && (p.state == "building" || p.state == "paused" || p.state == "ready" || p.state == "queued")) n += 1 + p.queued;
        return n;
    }
};

// ---------------------------------------------------------------------------
// Order book: channel-safe collection of this tick's orders.
// ---------------------------------------------------------------------------
struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> usedUnits;   // object channel
    std::unordered_set<std::string> usedCats;    // category channel
    std::unordered_set<std::string> usedTargets; // world target channel
    bool superweaponUsed = false;
    int tick = 0;
    size_t cap = 128;
    // Safety context (attached each tick in main): map memory with footprint occupancy and
    // the visible objects, so every order passes the engine's validation heuristics.
    const MapMem* map = nullptr;
    const World* world = nullptr;
    State* state = nullptr;
    std::unordered_map<std::string, const Obj*> byId;
    std::vector<std::string> blocked;  // diagnostics

    void attach(const World& w, State& s) {
        map = &s.map; world = &w; state = &s;
        byId.clear();
        for (const Obj& o : w.units) byId[o.id] = &o;
        for (const Obj& o : w.buildings) byId[o.id] = &o;
        for (const Obj& o : w.enemies) byId[o.id] = &o;
        for (const Obj& o : w.neutral) byId[o.id] = &o;
    }
    // A unit can be ordered only when it stands outside every building footprint/margin.
    // (Units that just spawned inside a factory reject orders, and one rejected order
    // aborts the whole batch -> forfeit.)
    bool unit_position_ok(std::string_view id) const {
        if (!map) return true;
        auto it = byId.find(std::string(id));
        if (it == byId.end()) return false;
        const Obj& o = *it->second;
        if (o.is_building()) return true;  // sell/repair candidates target own buildings
        if (is_harvester(o.type)) return true;  // may be overlapping a newly placed building
        return map->in(o.x, o.y) && map->bld[map->idx(o.x, o.y)] != 1;
    }
    // Destination cell checks for parameterized move-like requests.
    bool target_cell_ok(std::string_view unit, int x, int y, bool water = false) const {
        if (!map || x < 0 || y < 0 || x > 511 || y > 511) return false;
        const int id = map->idx(x, y);
        if (map->bld[id] == 1) return false;
        auto it = byId.find(std::string(unit));
        // Own cell or adjacent (Chebyshev <= 1): engine rejected adjacent parameterized moves.
        if (it != byId.end() && std::max(std::abs(it->second->x - x), std::abs(it->second->y - y)) <= 1) return false;
        if (world) {
            for (const Obj& o : world->units) if (o.x == x && o.y == y && o.id != unit) return false;
            for (const Obj& o : world->enemies) if (o.x == x && o.y == y) return false;
            for (const Obj& o : world->neutral) if (o.x == x && o.y == y) return false;
        }
        if (water) return map->water(x, y);
        return map->passable_land(x, y);
    }
    // Convenience: find an acceptable cell near (x,y) for a ground/water unit.
    bool find_target(std::string_view unit, int x, int y, int radius, bool water, int& ox, int& oy) const {
        if (target_cell_ok(unit, x, y, water)) { ox = x; oy = y; return true; }
        for (int r = 1; r <= radius; ++r)
            for (int dy = -r; dy <= r; ++dy)
                for (int dx = -r; dx <= r; ++dx) {
                    if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                    if (target_cell_ok(unit, x + dx, y + dy, water)) { ox = x + dx; oy = y + dy; return true; }
                }
        return false;
    }

    bool unit_taken(std::string_view id) const { return usedUnits.count(std::string(id)) > 0; }
    bool cat_taken(std::string_view c) const { return usedCats.count(std::string(c)) > 0; }
    bool full() const { return orders.size() >= cap; }
    bool reserve_unit(std::string_view id) {
        if (full() || id.empty() || unit_taken(id)) return false;
        bool aircraft = false;
        if (!byId.empty()) {
            auto it = byId.find(std::string(id));
            aircraft = (it != byId.end() && it->second->category == "aircraft");
        }
        if (!aircraft && !unit_position_ok(id)) return false;
        usedUnits.insert(std::string(id));
        return true;
    }
    // Repeating the identical order for the same unit on consecutive ticks was observed to be
    // rejected by the engine (stuck units). Block identical consecutive repeats.
    bool is_repeat(std::string_view unit, std::string_view kind, int x, int y, std::string_view target) const {
        if (!state || !world) return false;
        auto it = byId.find(std::string(unit));
        if (it == byId.end()) return false;
        const Obj& o = *it->second;
        if (o.mem_id < 0 || o.mem_id >= (int)state->umem.size()) return false;
        const UnitMem& m = state->umem[o.mem_id];
        return m.last_order_tick == world->tick - 1 && m.last_kind == kind && m.last_x == x && m.last_y == y &&
               m.last_target == target;
    }
    void record(std::string_view unit, std::string_view kind, int x, int y, std::string_view target) {
        if (!state || !world) return;
        auto it = byId.find(std::string(unit));
        if (it == byId.end()) return;
        const Obj& o = *it->second;
        if (o.mem_id < 0 || o.mem_id >= (int)state->umem.size()) return;
        UnitMem& m = state->umem[o.mem_id];
        m.last_order_tick = world->tick; m.last_kind = kind; m.last_x = x; m.last_y = y; m.last_target = target;
    }
    // Referee-provided destination cells for this unit (kind move/attack_move), best toward (gx,gy).
    const Action* candidate_step(std::string_view unit, int gx, int gy, bool attack) const {
        const char* want = attack ? "attack_move" : "move";
        const Action* best = nullptr;
        int bestScore = 1 << 30;
        auto it = byId.find(std::string(unit));
        if (it == byId.end()) return nullptr;
        const Obj& o = *it->second;
        const int cur = dist2(o.x, o.y, gx, gy);
        for (const Action& a : world->actions) {
            if (a.kind != want || a.unit != unit) continue;
            int d = dist2(a.x, a.y, gx, gy);
            if (d >= cur) continue;
            if (is_repeat(unit, a.kind, a.x, a.y, "")) continue;
            if (d < bestScore) { bestScore = d; best = &a; }
        }
        return best;
    }
    // Add a candidate action id if its channels are free (unit candidates pass the same
    // position guard; produce/place/cancel/hold have no unit).
    bool push(const Action& a) {
        if (full() || a.id.empty()) return false;
        if (!a.unit.empty()) {
            if (is_repeat(a.unit, a.kind, a.x, a.y, a.target)) return false;
            if (!reserve_unit(a.unit)) return false;
            record(a.unit, a.kind, a.x, a.y, a.target);
        }
        if (!a.category.empty()) {
            if (cat_taken(a.category)) return false;
            usedCats.insert(a.category);
        }
        orders.push_back(a.id);
        return true;
    }
    bool push_req(const std::string& req) {
        if (full() || req.empty() || req.size() > 96) return false;
        orders.push_back(req);
        return true;
    }
    // Unit + cell request (move/attack_move/march/attack_march/guard_cell). Guards: unit not
    // inside a footprint, target cell legal, unit not already adjacent to the target.
    bool unit_req(std::string_view kind, std::string_view unit, int x, int y, bool water = false) {
        if (!reserve_unit(unit)) return false;
        int tx = x, ty = y;
        if (!find_target(unit, x, y, 6, water, tx, ty)) return false;
        auto it = byId.find(std::string(unit));
        if (it != byId.end()) {
            const Obj& o = *it->second;
            int dx = o.x - tx, dy = o.y - ty;
            if (std::max(std::abs(dx), std::abs(dy)) <= 1) return false;  // already there / adjacent
        }
        if (is_repeat(unit, kind, tx, ty, "")) return false;
        record(unit, kind, tx, ty, "");
        // release reservation if request cannot be built
        std::string req = "r:" + std::to_string(tick) + ":" + std::string(kind) + ":" + std::string(unit) +
                          ":" + std::to_string(tx) + ":" + std::to_string(ty);
        return push_req(std::move(req));
    }
    bool has_cap(std::string_view unit, std::string_view cap) const {
        auto it = byId.find(std::string(unit));
        return it != byId.end() && it->second->cap(cap);
    }
    // Long-range move: pick the best capability the unit actually has. Sending an
    // attack_move/attack_march to a unit lacking that capability (e.g. LCRF has only
    // move/march) is rejected by the engine (invalid_action -> forfeit).
    bool unit_move(std::string_view unit, int x, int y, bool attack, bool water = false) {
        const char* k = nullptr;
        if (attack) {
            if (has_cap(unit, "attack_march")) k = "attack_march";
            else if (has_cap(unit, "attack_move")) k = "attack_move";
            else if (has_cap(unit, "march")) k = "march";
            else k = "move";
        } else {
            k = has_cap(unit, "march") ? "march" : "move";
        }
        return unit_req(k, unit, x, y, water);
    }
    // Raw parameterized march into possibly shrouded cells (engine allows march to unknown
    // cells). Only applies the engine-validated safety checks: unit exists and is outside a
    // building footprint, target in bounds, not own/adjacent cell, target not in a known
    // building footprint, and not repeated identically while the unit is stationary.
    bool unit_march_raw(std::string_view unit, int x, int y) {
        if (!map || !world || x < 0 || y < 0 || x > 511 || y > 511) return false;
        auto it = byId.find(std::string(unit));
        if (it == byId.end()) return false;
        const Obj& o = *it->second;
        if (o.category != "aircraft" && !unit_position_ok(unit)) return false;
        if (map->bld[map->idx(x, y)] == 1) return false;
        if (std::max(std::abs(o.x - x), std::abs(o.y - y)) <= 1) return false;
        if (o.mem_id >= 0 && o.mem_id < (int)state->umem.size()) {
            const UnitMem& m = state->umem[o.mem_id];
            if (m.still_ticks >= 1 && m.last_order_tick == world->tick - 1 && m.last_kind == "march" &&
                m.last_x == x && m.last_y == y)
                return false;
        }
        if (!reserve_unit(unit)) return false;
        record(unit, "march", x, y, "");
        std::string req = "r:" + std::to_string(tick) + ":march:" + std::string(unit) + ":" +
                          std::to_string(x) + ":" + std::to_string(y);
        if (!push_req(std::move(req))) return false;
        return true;
    }
    bool unit_req_target(std::string_view kind, std::string_view unit, std::string_view target) {
        if (is_repeat(unit, kind, -1, -1, target)) return false;
        if (!reserve_unit(unit)) return false;
        record(unit, kind, -1, -1, target);
        std::string req = "r:" + std::to_string(tick) + ":" + std::string(kind) + ":" + std::string(unit) + ":" + std::string(target);
        return push_req(std::move(req));
    }
    bool unit_req_self(std::string_view kind, std::string_view unit) {
        if (is_repeat(unit, kind, -1, -1, "")) return false;
        if (!reserve_unit(unit)) return false;
        record(unit, kind, -1, -1, "");
        std::string req = "r:" + std::to_string(tick) + ":" + std::string(kind) + ":" + std::string(unit);
        return push_req(std::move(req));
    }
    bool produce(const Action& a) {
        if (a.kind != "produce" || a.category.empty()) return false;
        if (cat_taken(a.category)) return false;
        usedCats.insert(a.category);
        orders.push_back(a.id);
        return true;
    }
};

// Built in main.cpp: fill World + update State from the raw view.
void build_world(const ra_arena::Value& view, World& w, State& s);

// Modules (implemented in economy.cpp / combat.cpp).
void economy_update(World& w, State& s, OrderBook& ob);
void combat_update(World& w, State& s, OrderBook& ob);

// Shared helpers (main.cpp).
UnitMem& mem_of(State& s, const Obj& o);   // o.mem_id must be valid
const std::vector<std::pair<int,int>>& map_waypoints(const std::string& mapName);
int paired_waypoint(const std::string& mapName, int wp);

}  // namespace kst
