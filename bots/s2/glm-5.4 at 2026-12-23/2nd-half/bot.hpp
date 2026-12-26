// taegeuk bot - shared core (world model, order book, helpers)
#pragma once
#include "ra_arena_bot.hpp"

#include <algorithm>
#include <cmath>
#include <climits>
#include <cstdint>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace bot {

using ra_arena::Value;

// ---------------------------------------------------------------- constants
constexpr int kCells = 512;
constexpr int kFramesPerMinute = 2700;  // 45 frames per game second

struct MapDef {
    const char* file;      // map file name (upper case)
    int n;                 // number of starts
    int sx[8], sy[8];      // start cells
    int pair[8];           // diagonal partner index
    int nd;                // neutral tech buildings (oil derricks CAOILD)
    int dx[8], dy[8];
};
inline const MapDef kMaps[] = {
    {"XMP32S8.MAP", 8, {39, 88, 151, 87, 50, 119, 146, 120}, {82, 34, 119, 157, 121, 152, 76, 83}, {6, 3, 4, 1, 2, 7, 0, 5}, 0, {0}, {0}},
    {"TOUROFEGYPT.MAP", 6, {22, 41, 62, 72, 91, 111}, {72, 91, 111, 22, 41, 61}, {5, 4, 3, 2, 1, 0}, 0, {0}, {0}},
    {"XTSUNAMI.MAP", 4, {56, 100, 134, 106}, {99, 58, 98, 141}, {2, 3, 0, 1}, 8, {100, 50, 86, 143, 84, 51, 83, 145}, {149, 106, 49, 93, 52, 109, 136, 96}},
    {"XMP10S4.MAP", 4, {125, 84, 44, 80}, {81, 40, 87, 124}, {2, 3, 0, 1}, 8, {72, 78, 112, 96, 56, 71, 90, 97}, {73, 72, 51, 95, 116, 79, 96, 90}},
};

// ---------------------------------------------------------------- type info
struct TypeRule {
    std::string code, access;
    int price = 0, buildFrames = 0, power = 0, techLevel = 0;
    int speed = 0, sight = 0, pDmg = 0, pRange = 0, pRof = 0, sDmg = 0, sRange = 0, sRof = 0;
};

// Rough credit value / role tables for units we may meet (0 = unknown -> use price).
inline bool is_mcv(const std::string& t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
inline bool is_conyard(const std::string& t) { return t == "GACNST" || t == "NACNST" || t == "YACNST"; }
inline bool is_harvester(const std::string& t) { return t == "CMIN" || t == "HARV" || t == "SMIN" || t == "CMON"; }
inline bool is_engineer(const std::string& t) { return t == "ENGINEER"; }
inline bool is_refinery(const std::string& t) { return t == "GAREFN" || t == "NAREFN" || t == "YAREFN"; }
inline bool is_power(const std::string& t) { return t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR"; }
inline bool is_war_factory(const std::string& t) { return t == "GAWEAP" || t == "NAWEAP" || t == "YAWEAP"; }
inline bool is_barracks(const std::string& t) { return t == "GAPILE" || t == "NAHAND" || t == "YABRCK"; }
inline bool is_radar(const std::string& t) { return t == "GAAIRC" || t == "NARADR" || t == "NAPSIS" || t == "AMRADR"; }
inline bool is_shipyard(const std::string& t) { return t == "GAYARD" || t == "NAYARD" || t == "YAYARD"; }
inline bool is_defense(const std::string& t) {
    return t == "PILL" || t == "CPILL" || t == "NASAM" || t == "ATESPK" || t == "GTGCAN" || t == "GACSAM" ||
           t == "NAFLAK" || t == "TESLA" || t == "NALASR" || t == "NAAPRM" || t == "YAGGUN" || t == "PSYPLT";
}
inline bool is_aircraft(const std::string& t) {
    return t == "BEAG" || t == "ORCA" || t == "ZEP" || t == "SHAD" || t == "DISK" || t == "SCHP" || t == "HIND";
}
inline bool is_naval(const std::string& t) {
    return t == "DEST" || t == "AEGIS" || t == "CARRIER" || t == "DLPH" || t == "LST" || t == "SUB" || t == "TYPH" ||
           t == "DRED" || t == "SQD" || t == "BSUB" || t == "SREF";
}
inline bool is_infantry_type(const std::string& t) {
    return t == "E1" || t == "GGI" || t == "E2" || t == "INIT" || t == "FLAKT" || t == "SHK" || t == "ADOG" || t == "DOG" ||
           t == "SNIPE" || t == "CLEG" || t == "TANY" || t == "JUMPJET" || t == "BRUTE" || t == "YURI" || t == "IVAN" ||
           t == "BORIS" || t == "SPY" || t == "ENGINEER" || t == "SAS";
}

// ---------------------------------------------------------------- entities
struct Unit {
    std::string id, type, cat, mode, mission;
    int x = 0, y = 0, hp = 100, cargo = -1, ammo = -1, maxAmmo = -1, destX = -1, destY = -1;
    int tx = -1, ty = -1;  // target cell
    bool moving = false, deployed = false, constructing = false, online = true;
    int veterancy = 0;
    const Value* raw = nullptr;
    bool has_cap(const char* k) const {
        if (!raw) return false;
        for (const Value& c : (*raw)["capabilities"].array())
            if (c.string() == k) return true;
        return false;
    }
    bool is_bld() const { return cat == "building"; }
};

struct Action {
    std::string id, kind, unit, type, category, target;
    int x = -1, y = -1;
    const Value* raw = nullptr;
};

struct Prod {
    std::string category, type, state;
    int progress = 0, queued = 0;
};

struct EnemyMem {
    std::string type;
    int x = 0, y = 0, lastSeen = -100000;
    bool building = false;
};

// ---------------------------------------------------------------- order book
class Orders {
  public:
    Orders(int tick, int cap) : tick_(tick), cap_(cap) {}
    int tick_;
    int cap_;
    std::vector<std::string> out;
    std::unordered_set<std::string> usedUnit, usedCat, usedTarget;
    int skipped = 0;

    bool full() const { return (int)out.size() >= cap_; }
    bool unit_used(const std::string& id) const { return usedUnit.count(id) != 0; }
    bool cat_used(const std::string& c) const { return usedCat.count(c) != 0; }

    bool push(const std::string& s) {
        if (full() || s.empty()) { ++skipped; return false; }
        out.push_back(s);
        return true;
    }
    // candidate action (id based), with channel bookkeeping
    bool add(const Action& a) {
        if (a.id.empty()) return false;
        bool obj = a.kind != "produce" && a.kind != "hold" && a.kind != "resume" && a.kind != "cancel" && a.kind != "place";
        if (obj && !a.unit.empty() && usedUnit.count(a.unit)) return false;
        if (!obj && !a.category.empty() && usedCat.count(a.category)) return false;
        if (!push(a.id)) return false;
        if (obj && !a.unit.empty()) usedUnit.insert(a.unit);
        if (!obj && !a.category.empty()) usedCat.insert(a.category);
        return true;
    }
    bool req(const std::string& r, const std::string& unit) {
        if (!unit.empty() && usedUnit.count(unit)) return false;
        if (!push(r)) return false;
        if (!unit.empty()) usedUnit.insert(unit);
        return true;
    }
    bool move(const Unit& u, int x, int y) {
        if (u.x == x && u.y == y) return false;
        if (u.has_cap("march")) return req(ra_arena::request::march(tick_, u.id, x, y), u.id);
        if (u.has_cap("move")) return req(ra_arena::request::move(tick_, u.id, x, y), u.id);
        return false;
    }
    bool attack_move(const Unit& u, int x, int y) {
        if (u.has_cap("attack_march")) return req(ra_arena::request::attack_march(tick_, u.id, x, y), u.id);
        if (u.has_cap("attack_move")) return req(ra_arena::request::attack_move(tick_, u.id, x, y), u.id);
        return move(u, x, y);
    }
    bool stop(const Unit& u) {
        if (u.has_cap("stop")) return req(ra_arena::request::stop(tick_, u.id), u.id);
        return false;
    }
    bool guard_cell(const Unit& u, int x, int y) {
        if (u.has_cap("guard_cell")) return req(ra_arena::request::guard_cell(tick_, u.id, x, y), u.id);
        return move(u, x, y);
    }
    // destination-aware move: skip when the unit already travels there
    bool move_if_needed(const Unit& u, int x, int y, int tol = 2) {
        if (u.moving && u.destX >= 0 && std::abs(u.destX - x) <= tol && std::abs(u.destY - y) <= tol) return false;
        if (!u.moving && u.x == x && u.y == y) return false;
        return move(u, x, y);
    }
    bool attack_move_if_needed(const Unit& u, int x, int y, int tol = 2) {
        if (u.moving && u.destX >= 0 && std::abs(u.destX - x) <= tol && std::abs(u.destY - y) <= tol) return false;
        return attack_move(u, x, y);
    }
    std::vector<std::string> finish() { return std::move(out); }
};

// ---------------------------------------------------------------- world
struct World {
    int tick = 0, frame = 0, maxOrders = 128, rallyX = -1, rallyY = -1;
    int credits = 0, powerOut = 0, powerDrain = 0;
    std::string mode, mapName;
    int mapW = 0, mapH = 0;
    std::vector<Unit> units, buildings, enemies, neutrals;
    std::vector<Action> actions;
    std::vector<Prod> production;
    std::unordered_map<std::string, TypeRule> rules;

    // persistent memory
    std::vector<int8_t> kind;      // explored terrain kind (-1 unknown)
    std::vector<uint8_t> vis;      // currently visible
    std::vector<int16_t> ore;      // last known ore value at cell
    std::vector<EnemyMem> enemyMem;
    int baseX = -1, baseY = -1;    // own base centre
    int startIdx = -1;
    const MapDef* map = nullptr;
    int enemyGX = -1, enemyGY = -1;  // current enemy base guess
    int enemyBX = -1, enemyBY = -1;  // confirmed enemy base (last seen building centroid)
    int enemyBaseSeenTick = -100000;
    int checkedMask = 0;             // start indices already scouted without contact
    std::vector<std::pair<int, int>> derricks;  // known neutral tech building cells (map table + observed)
    bool initialized = false;
    int firstEnemyTick = -1;
    std::unordered_map<std::string, int> produced;  // type -> count ever produced

    void init() {
        if (initialized) return;
        kind.assign(kCells * kCells, -1);
        vis.assign(kCells * kCells, 0);
        ore.assign(kCells * kCells, 0);
        initialized = true;
    }
    inline int idx(int x, int y) const { return y * kCells + x; }
    inline bool in(int x, int y) const { return x >= 0 && y >= 0 && x < kCells && y < kCells; }
    inline int kindAt(int x, int y) const { return in(x, y) ? kind[idx(x, y)] : -1; }
    inline int oreAt(int x, int y) const { return in(x, y) ? ore[idx(x, y)] : 0; }
    inline bool isWater(int x, int y) const { return kindAt(x, y) == 2; }

    const TypeRule* rule(const std::string& code) const {
        auto it = rules.find(code);
        return it == rules.end() ? nullptr : &it->second;
    }
    bool allowed(const std::string& code) const {
        const TypeRule* r = rule(code);
        return r && r->access == "allowed";
    }
    int price(const std::string& code, int fallback = 0) const {
        const TypeRule* r = rule(code);
        return r && r->price > 0 ? r->price : fallback;
    }
    int count_bld(const std::string& t) const {
        int n = 0;
        for (const Unit& b : buildings)
            if (b.type == t) ++n;
        return n;
    }
    int count_type(const std::vector<Unit>& v, const std::string& t) const {
        int n = 0;
        for (const Unit& b : v)
            if (b.type == t) ++n;
        return n;
    }
    template <class P>
    int count_bld_if(P p) const {
        int n = 0;
        for (const Unit& b : buildings)
            if (p(b.type)) ++n;
        return n;
    }
    template <class P>
    int count_unit_if(P p) const {
        int n = 0;
        for (const Unit& u : units)
            if (p(u.type)) ++n;
        return n;
    }
    // production queue helpers
    bool in_prod(const std::string& type) const {
        for (const Prod& p : production)
            if (p.type == type) return true;
        return false;
    }
    bool cat_in_prod(const std::string& cat) const {
        for (const Prod& p : production)
            if (p.category == cat) return true;
        return false;
    }
    int cat_ready(const std::string& cat) const {
        for (const Prod& p : production)
            if (p.category == cat && p.state == "ready") return 1;
        return 0;
    }
    const Action* find(const char* kind_, const std::string& type, const std::string& cat = "") const {
        for (const Action& a : actions)
            if (a.kind == kind_ && (type.empty() || a.type == type) && (cat.empty() || a.category == cat)) return &a;
        return nullptr;
    }
    const Action* find_for_unit(const char* kind_, const std::string& unit) const {
        for (const Action& a : actions)
            if (a.kind == kind_ && a.unit == unit) return &a;
        return nullptr;
    }
    // best harvest candidate for a harvester: cell closest to known ore
    const Action* best_harvest(const std::string& unit) const {
        const Action* best = nullptr;
        long bestScore = LONG_MAX;
        for (const Action& a : actions) {
            if (a.kind != "harvest" || a.unit != unit) continue;
            long d = nearest_ore_dist(a.x, a.y);
            long score = d * 100 + std::abs(a.x - 0) * 0;  // distance to ore dominates
            if (score < bestScore) { bestScore = score; best = &a; }
        }
        return best;
    }
    long nearest_ore_dist(int x, int y) const {
        long best = 100000;
        for (int yy = std::max(0, y - 30); yy <= std::min(kCells - 1, y + 30); ++yy)
            for (int xx = std::max(0, x - 30); xx <= std::min(kCells - 1, x + 30); ++xx) {
                if (ore[idx(xx, yy)] <= 0) continue;
                long d = (xx - x) * (xx - x) + (yy - y) * (yy - y);
                if (d < best) best = d;
            }
        return best == 100000 ? 100000 : (long)std::sqrt((double)best);
    }
    // nearest ore cell to (x,y) within radius (returns false if none)
    bool nearest_ore(int x, int y, int radius, int& ox, int& oy) const {
        long best = LONG_MAX;
        ox = -1; oy = -1;
        for (int yy = std::max(0, y - radius); yy <= std::min(kCells - 1, y + radius); ++yy)
            for (int xx = std::max(0, x - radius); xx <= std::min(kCells - 1, x + radius); ++xx) {
                int v = ore[idx(xx, yy)];
                if (v <= 0) continue;
                long d = (xx - x) * (xx - x) + (yy - y) * (yy - y);
                // prefer richer cells slightly
                d = d * 100 / (100 + v / 50);
                if (d < best) { best = d; ox = xx; oy = yy; }
            }
        return ox >= 0;
    }
    int nearest_water_dist(int x, int y, int radius = 30) const {
        int best = 100000;
        for (int yy = std::max(0, y - radius); yy <= std::min(kCells - 1, y + radius); ++yy)
            for (int xx = std::max(0, x - radius); xx <= std::min(kCells - 1, x + radius); ++xx) {
                if (kind[idx(xx, yy)] != 2) continue;
                int d = std::abs(xx - x) + std::abs(yy - y);
                if (d < best) best = d;
            }
        return best;
    }
    bool any_water_within(int x, int y, int radius = 30) const { return nearest_water_dist(x, y, radius) < 100000; }
    void remember_enemy(const Unit& e) {
        for (EnemyMem& m : enemyMem) {
            if (m.building == e.is_bld() && std::abs(m.x - e.x) <= 3 && std::abs(m.y - e.y) <= 3) {
                m.x = e.x; m.y = e.y; m.lastSeen = tick; m.type = e.type;
                return;
            }
        }
        enemyMem.push_back({e.type, e.x, e.y, tick, e.is_bld()});
        if (enemyMem.size() > 400) enemyMem.erase(enemyMem.begin());
    }
    void update_enemy_base() {
        int sx = 0, sy = 0, n = 0, bx = 0, by = 0, bn = 0;
        for (const EnemyMem& m : enemyMem) {
            if (!m.building || tick - m.lastSeen > 900) continue;
            sx += m.x; sy += m.y; ++n;
            if (m.type == "GACNST" || m.type == "NACNST" || m.type == "YACNST") { bx += m.x; by += m.y; ++bn; }
        }
        if (n > 0) {
            if (bn > 0) { enemyBX = bx / bn; enemyBY = by / bn; }
            else { enemyBX = sx / n; enemyBY = sy / n; }
            enemyBaseSeenTick = tick;
        }
    }
    int enemy_target_x() const { return enemyBX >= 0 ? enemyBX : enemyGX; }
    int enemy_target_y() const { return enemyBY >= 0 ? enemyGY : enemyGY; }

    // parse the observation into the world
    void parse(const Value& view);
};

inline int dist(int ax, int ay, int bx, int by) {
    int dx = std::abs(ax - bx), dy = std::abs(ay - by);
    return std::max(dx, dy) + (std::min(dx, dy) + 1) / 2;  // cheap octile-ish
}
inline int dist2(int ax, int ay, int bx, int by) {
    int dx = ax - bx, dy = ay - by;
    return dx * dx + dy * dy;
}

// module entry points
void base_manage(World& w, Orders& o);
void econ_plan(World& w, Orders& o);
void combat_manage(World& w, Orders& o);
void mw_hook(World& w, Orders& o);        // megawealth mode extra logic (mode_mw.cpp)
void naval_hook(World& w, Orders& o);     // navalwar mode extra logic (mode_naval.cpp)

}  // namespace bot
