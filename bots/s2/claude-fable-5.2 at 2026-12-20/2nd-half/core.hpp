// core.hpp -- shared, FROZEN infrastructure: observation parsing, order book with channel
// de-duplication, map knowledge, persistent per-match memory. Strategy files build on this.
#pragma once
#include "ra_arena_bot.hpp"
#include "mapdata.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace core {
using ra_arena::Value;

// ---- capabilities (parameterized request kinds a unit/building may use THIS tick) ----
enum Cap : unsigned {
    C_STOP = 1u << 0, C_SCATTER = 1u << 1, C_GUARD = 1u << 2, C_GUARD_CELL = 1u << 3,
    C_GUARD_TARGET = 1u << 4, C_MOVE = 1u << 5, C_ATTACK_MOVE = 1u << 6, C_MARCH = 1u << 7,
    C_ATTACK_MARCH = 1u << 8, C_MARCH_PATH = 1u << 9, C_ATTACK_MARCH_PATH = 1u << 10,
    C_MOVE_TARGET = 1u << 11, C_ATTACK_MOVE_TARGET = 1u << 12, C_SET_RALLY = 1u << 13,
    C_PRIMARY = 1u << 14, C_ENTER = 1u << 15, C_GARRISON = 1u << 16, C_PLANT_C4 = 1u << 17,
    C_RECYCLE = 1u << 18, C_POWER_TOGGLE = 1u << 19, C_SET_ARCHIVE = 1u << 20,
};
inline unsigned cap_bit(std::string_view s) {
    static const std::pair<std::string_view, unsigned> T[] = {
        {"stop", C_STOP}, {"scatter", C_SCATTER}, {"guard", C_GUARD}, {"guard_cell", C_GUARD_CELL},
        {"guard_target", C_GUARD_TARGET}, {"move", C_MOVE}, {"attack_move", C_ATTACK_MOVE},
        {"march", C_MARCH}, {"attack_march", C_ATTACK_MARCH}, {"march_path", C_MARCH_PATH},
        {"attack_march_path", C_ATTACK_MARCH_PATH}, {"move_target", C_MOVE_TARGET},
        {"attack_move_target", C_ATTACK_MOVE_TARGET}, {"set_rally", C_SET_RALLY},
        {"primary_factory", C_PRIMARY}, {"enter", C_ENTER}, {"garrison", C_GARRISON},
        {"plant_c4", C_PLANT_C4}, {"recycle", C_RECYCLE}, {"power_toggle", C_POWER_TOGGLE},
        {"set_archive", C_SET_ARCHIVE}};
    for (const auto& [n, b] : T) if (n == s) return b;
    return 0;
}

struct Obj {            // own unit / own building / enemy / neutral building
    std::string id;     // alias, valid only this tick for enemies; stable in practice for own objects
    std::string type;   // rules id, e.g. HTNK, NACNST
    std::string cat;    // "building" | "infantry" | "vehicle" | "aircraft" | "naval" ...
    std::string owner, mode;
    int x = 0, y = 0, hp = 100;          // hp = percent (5% steps)
    int cargo = -1, occ = -1, capacity = -1;
    unsigned caps = 0;
    bool can(unsigned c) const { return (caps & c) != 0; }
};
struct Act {            // a candidate action offered this tick
    std::string id, kind, unit, type, cat, target;
    int x = -1, y = -1;
};
struct Prod { std::string cat, type, state; int progress = 0, queued = 0; };
struct SW { std::string type, target; };   // target: "cell" | "none"
struct SWTimer { std::string type, state; int frames = 0; };
struct EnemyTimer { std::string player, type; int seconds = 0; };

struct View {
    int tick = 0, frame = 0, credits = 0, pout = 0, pdrain = 0, maxOrders = 128;
    std::vector<Obj> units, blds, enemies, neutral;
    std::vector<Prod> prod;
    std::vector<SW> sw;
    std::vector<SWTimer> swTimers;
    std::vector<EnemyTimer> enemyTimers;
    // candidate actions by kind (cell-shaped move/attack_move/force_attack candidates are dropped:
    // use parameterized requests through Orders instead)
    std::vector<Act> produce, place, attack, capture, board, unload, deploy, repair, misc;
    std::unordered_map<std::string, std::vector<int>> attackBy;   // unit alias -> indices into attack
    std::unordered_map<std::string, int> enemyIdx;                // enemy alias -> index into enemies
    std::string enemyCountry;   // e.g. "Americans", "YuriCountry" ("" if unknown)
    const Value* raw = nullptr; // the raw observation (valid during this callback only)
};

inline int dist2(int ax, int ay, int bx, int by) { int dx = ax - bx, dy = ay - by; return dx * dx + dy * dy; }
inline double dist(int ax, int ay, int bx, int by) { return std::sqrt((double)dist2(ax, ay, bx, by)); }

inline Obj parse_obj(const Value& v) {
    Obj o;
    o.id = std::string(v["id"].string());
    o.type = std::string(v["type"].string());
    o.cat = std::string(v["category"].string());
    o.owner = std::string(v["owner"].string());
    o.mode = std::string(v["mode"].string());
    o.x = (int)v["x"].integer(0); o.y = (int)v["y"].integer(0);
    o.hp = (int)v["health"].integer(100);
    o.cargo = (int)v["cargo"].integer(-1);
    o.occ = (int)v["occupants"].integer(-1);
    o.capacity = (int)v["capacity"].integer(-1);
    for (const Value& c : v["capabilities"].array()) o.caps |= cap_bit(c.string());
    return o;
}

inline View parse_view(const Value& view) {
    View v;
    v.raw = &view;
    v.tick = (int)view["tick"].integer(0);
    v.frame = (int)view["frame"].integer(0);
    v.maxOrders = (int)view["maxOrdersPerStep"].integer(1);
    if (v.maxOrders < 1) v.maxOrders = 1;
    if (v.maxOrders > 128) v.maxOrders = 128;
    const Value& eco = view["economy"];
    v.credits = (int)eco["credits"].integer(0);
    v.pout = (int)eco["powerOutput"].integer(0);
    v.pdrain = (int)eco["powerDrain"].integer(0);
    for (const Value& u : view["units"].array()) v.units.push_back(parse_obj(u));
    for (const Value& u : view["buildings"].array()) v.blds.push_back(parse_obj(u));
    for (const Value& u : view["enemies"].array()) v.enemies.push_back(parse_obj(u));
    for (const Value& u : view["neutralBuildings"].array()) v.neutral.push_back(parse_obj(u));
    for (size_t i = 0; i < v.enemies.size(); ++i) v.enemyIdx[v.enemies[i].id] = (int)i;
    for (const Value& p : view["production"].array()) {
        Prod q;
        q.cat = std::string(p["category"].string()); q.type = std::string(p["type"].string());
        q.state = std::string(p["state"].string());
        q.progress = (int)p["progress"].integer(0); q.queued = (int)p["queued"].integer(0);
        v.prod.push_back(std::move(q));
    }
    for (const Value& s : view["superweapons"].array())
        v.sw.push_back({std::string(s["type"].string()), std::string(s["target"].string())});
    for (const Value& s : view["superweaponTimers"].array())
        v.swTimers.push_back({std::string(s["type"].string()), std::string(s["state"].string()), (int)s["framesRemaining"].integer(0)});
    for (const Value& s : view["enemySuperweaponTimers"].array())
        v.enemyTimers.push_back({std::string(s["player"].string()), std::string(s["type"].string()), (int)s["displaySecondsRemaining"].integer(0)});
    for (const Value& p : view["players"].array())
        if (!p["own"].boolean() && !p["defeated"].boolean() && v.enemyCountry.empty())
            v.enemyCountry = std::string(p["country"].string());
    for (const Value& a : view["actions"].array()) {
        std::string_view k = a["kind"].string();
        if (k == "move" || k == "attack_move" || k == "force_attack" || k == "wait" || k == "sell_wall") continue;
        Act x;
        x.id = std::string(a["id"].string()); x.kind = std::string(k);
        x.unit = std::string(a["unit"].string()); x.type = std::string(a["type"].string());
        x.cat = std::string(a["category"].string()); x.target = std::string(a["target"].string());
        x.x = (int)a["x"].integer(-1); x.y = (int)a["y"].integer(-1);
        if (k == "produce") v.produce.push_back(std::move(x));
        else if (k == "place") v.place.push_back(std::move(x));
        else if (k == "attack") { v.attackBy[x.unit].push_back((int)v.attack.size()); v.attack.push_back(std::move(x)); }
        else if (k == "capture") v.capture.push_back(std::move(x));
        else if (k == "board") v.board.push_back(std::move(x));
        else if (k == "unload") v.unload.push_back(std::move(x));
        else if (k == "deploy") v.deploy.push_back(std::move(x));
        else if (k == "repair") v.repair.push_back(std::move(x));
        else v.misc.push_back(std::move(x));   // hold/resume/cancel/sell/undeploy/harvest/...
    }
    return v;
}

// ---- order book: enforces one order per object, one per production category, one superweapon ----
struct Orders {
    std::vector<std::string> out;
    std::unordered_set<std::string> usedObj, usedCat;
    bool usedSW = false;
    int cap = 128, tick = 0;
    bool full() const { return (int)out.size() >= cap; }
    bool isFree(const std::string& objId) const { return !usedObj.count(objId); }
    // Candidate action from this tick's list.
    bool act(const Act& a) {
        if (full() || a.id.empty()) return false;
        const bool catCh = a.kind == "produce" || a.kind == "place" || a.kind == "hold" || a.kind == "resume" || a.kind == "cancel";
        if (catCh) { if (usedCat.count(a.cat)) return false; usedCat.insert(a.cat); }
        else if (!a.unit.empty()) { if (usedObj.count(a.unit)) return false; usedObj.insert(a.unit); }
        out.push_back(a.id);
        return true;
    }
    // Parameterized requests. Each checks the actor's capability bit (unauthorized = forfeit!).
    bool cell(const char* kind, unsigned capBit, const Obj& u, int x, int y) {
        if (full() || !u.can(capBit) || usedObj.count(u.id)) return false;
        x = std::clamp(x, 0, 511); y = std::clamp(y, 0, 511);
        out.push_back("r:" + std::to_string(tick) + ":" + kind + ":" + u.id + ":" + std::to_string(x) + ":" + std::to_string(y));
        usedObj.insert(u.id);
        return true;
    }
    bool self(const char* kind, unsigned capBit, const Obj& u) {
        if (full() || !u.can(capBit) || usedObj.count(u.id)) return false;
        out.push_back("r:" + std::to_string(tick) + ":" + kind + ":" + u.id);
        usedObj.insert(u.id);
        return true;
    }
    bool target(const char* kind, unsigned capBit, const Obj& u, const std::string& targetAlias) {
        if (full() || !u.can(capBit) || usedObj.count(u.id) || targetAlias.empty()) return false;
        out.push_back("r:" + std::to_string(tick) + ":" + kind + ":" + u.id + ":" + targetAlias);
        usedObj.insert(u.id);
        return true;
    }
    // Attack-move to a cell (works into shroud): attack_march > attack_move > march > move.
    bool amove(const Obj& u, int x, int y) {
        if (u.can(C_ATTACK_MARCH)) return cell("attack_march", C_ATTACK_MARCH, u, x, y);
        if (u.can(C_ATTACK_MOVE)) return cell("attack_move", C_ATTACK_MOVE, u, x, y);
        if (u.can(C_MARCH)) return cell("march", C_MARCH, u, x, y);
        return cell("move", C_MOVE, u, x, y);
    }
    // Plain move to a cell (no engaging): march > move.
    bool mv(const Obj& u, int x, int y) {
        if (u.can(C_MARCH)) return cell("march", C_MARCH, u, x, y);
        return cell("move", C_MOVE, u, x, y);
    }
    // Superweapon listed in view.sw this tick (one per tick).
    bool superweapon(const std::string& type, int x, int y) {
        if (full() || usedSW || type.empty()) return false;
        x = std::clamp(x, 0, 511); y = std::clamp(y, 0, 511);
        out.push_back("r:" + std::to_string(tick) + ":superweapon:" + type + ":" + std::to_string(x) + ":" + std::to_string(y));
        usedSW = true;
        return true;
    }
    bool superweapon(const std::string& type) {
        if (full() || usedSW || type.empty()) return false;
        out.push_back("r:" + std::to_string(tick) + ":superweapon:" + type);
        usedSW = true;
        return true;
    }
};

// ---- persistent per-unit order memory (rate limiting) ----
struct UState {
    int role = 0;            // strategy-defined
    int tick = -100000;      // tick of last order
    int x = -1, y = -1;      // last order target
    int kind = 0;            // strategy-defined order tag
    int seenTick = 0;        // last tick this unit existed
    int bornTick = 0;
    int aux = 0, aux2 = 0;   // free for strategies
};

// ---- persistent per-match memory shared by all strategies ----
struct Game {
    bool init = false;
    std::string mode;        // "battle" | "meatgrind" | "navalwar" | "megawealth" ("" unknown)
    std::string mapName;
    const mapdata::MapDef* map = nullptr;
    int homeX = -1, homeY = -1;     // our start (MCV / construction yard cell)
    int startIdx = -1;              // our index into map->starts (-1 unknown)
    std::vector<std::pair<int, int>> cands;   // candidate enemy start cells, most likely first
    std::vector<char> cleared;                // cands[i] explored and no enemy building there
    bool island = false;            // most likely enemy start is NOT land-connected to our base
    int yardX = -1, yardY = -1;     // nearest open-water spot (6x6 all water) to our start: shipyard site
    int tick = 0, frame = 0;
    std::vector<int32_t> seenAt = std::vector<int32_t>(512 * 512, -1);  // tick a cell was last in sight (-1 never)
    int staleTicks = 900;                                             // "explored" memory lasts this many ticks
    std::vector<uint8_t> cur = std::vector<uint8_t>(512 * 512, 0);    // cells explored in THIS tick's observation
    std::map<std::pair<int, int>, std::string> ebld;                  // remembered enemy buildings: cell -> type
    int uMin = 0, uMax = 0, wMin = 0, wMax = 0;                       // map extent in x+y / x-y (for edge margins)
    bool curExplored(int x, int y) const { return x >= 0 && y >= 0 && x < 512 && y < 512 && cur[(y << 9) | x]; }
    // true when the cell is well inside the playable area (safe as a superweapon target)
    bool deepInside(int x, int y) const {
        if (!map || kind(x, y) < 0) return false;
        int u = x + y, w = x - y;
        if (!(u >= uMin + 14 && u <= uMax - 14 && w >= wMin + 12 && w <= wMax - 12)) return false;
        // and close to one of the map's start positions
        for (int i = 0; i < map->nStarts; ++i) {
            int dx = map->starts[i][0] - x, dy = map->starts[i][1] - y;
            if (dx * dx + dy * dy <= 20 * 20) return true;
        }
        return false;
    }
    std::set<std::pair<int, int>> ore;        // ore cells seen so far (terrain kind 5)
    std::unordered_map<std::string, UState> us;   // own unit alias -> memory
    std::vector<int16_t> comp;      // land component id per map cell (0 = not land)
    std::chrono::steady_clock::time_point t0;
    double elapsedMs() const { return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count(); }

    // NOTE: the engine only reports cells that are in sight NOW (shroud grows back). explored() is our own
    // memory: true if the cell was in sight during the last staleTicks ticks.
    bool explored(int x, int y) const {
        if (x < 0 || y < 0 || x >= 512 || y >= 512) return false;
        int t = seenAt[(y << 9) | x];
        return t >= 0 && tick - t < staleTicks;
    }
    // terrain kind from embedded map data (-1 unknown/outside): 2 water, 3 rock, others land
    int kind(int x, int y) const { return map ? mapdata::kind(*map, x, y) : -1; }
    bool water(int x, int y) const { return kind(x, y) == 2; }
    bool land(int x, int y) const { return map ? mapdata::is_land(*map, x, y) : true; }
    // land component of a cell (0 if not land / unknown map)
    int compAt(int x, int y) const {
        if (!map || x < map->x0 || y < map->y0 || x >= map->x0 + map->w || y >= map->y0 + map->h) return 0;
        return comp[(y - map->y0) * map->w + (x - map->x0)];
    }
    // land component of the nearest land cell within radius r (for buildings / shore cells)
    int compNear(int x, int y, int r = 4) const {
        for (int d = 0; d <= r; ++d)
            for (int dy = -d; dy <= d; ++dy)
                for (int dx = -d; dx <= d; ++dx) {
                    if (std::max(std::abs(dx), std::abs(dy)) != d) continue;
                    int c = compAt(x + dx, y + dy);
                    if (c) return c;
                }
        return 0;
    }
    bool sameLand(int ax, int ay, int bx, int by) const {
        if (!map) return true;
        int a = compNear(ax, ay), b = compNear(bx, by);
        return a != 0 && a == b;
    }
    UState& st(const Obj& u) {
        auto it = us.find(u.id);
        if (it == us.end()) { it = us.emplace(u.id, UState{}).first; it->second.bornTick = tick; }
        it->second.seenTick = tick;
        return it->second;
    }
};

inline void compute_components(Game& g) {
    const auto& m = *g.map;
    g.comp.assign((size_t)m.w * m.h, 0);
    int16_t id = 0;
    std::vector<int> q;
    for (int sy = 0; sy < m.h; ++sy)
        for (int sx = 0; sx < m.w; ++sx) {
            if (g.comp[sy * m.w + sx] || !mapdata::is_land(m, m.x0 + sx, m.y0 + sy)) continue;
            ++id; q.clear(); q.push_back(sy * m.w + sx); g.comp[sy * m.w + sx] = id;
            for (size_t i = 0; i < q.size(); ++i) {
                int cx = q[i] % m.w, cy = q[i] / m.w;
                static const int D[4][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
                for (auto& d : D) {
                    int nx = cx + d[0], ny = cy + d[1];
                    if (nx < 0 || ny < 0 || nx >= m.w || ny >= m.h) continue;
                    if (g.comp[ny * m.w + nx] || !mapdata::is_land(m, m.x0 + nx, m.y0 + ny)) continue;
                    g.comp[ny * m.w + nx] = id; q.push_back(ny * m.w + nx);
                }
            }
        }
}

// Call once per tick before the strategy.
inline void update(Game& g, const View& v, const ra_arena::MatchCache& cache) {
    g.tick = v.tick; g.frame = v.frame;
    g.t0 = std::chrono::steady_clock::now();
    if (!g.init) {
        int hx = -1, hy = -1;
        for (const Obj& u : v.units) if (u.type == "SMCV" || u.type == "AMCV" || u.type == "PCV") { hx = u.x; hy = u.y; }
        for (const Obj& b : v.blds) if (b.type == "NACNST" || b.type == "GACNST" || b.type == "YACNST") { hx = b.x + 1; hy = b.y + 1; }
        if (hx < 0 && !v.blds.empty()) { hx = v.blds[0].x; hy = v.blds[0].y; }
        if (hx < 0 && !v.units.empty()) { hx = v.units[0].x; hy = v.units[0].y; }
        if (hx >= 0) {
            g.homeX = hx; g.homeY = hy;
            g.mode = std::string(cache.info()["mode"]["id"].string());
            g.mapName = std::string(cache.info()["map"]["name"].string());
            g.map = mapdata::find(g.mapName);
            if (!g.map) g.map = mapdata::find_by_start(hx, hy);
            if (g.mode.empty() && g.map) g.mode = g.map->mode;
            if (g.map) {
                compute_components(g);
                {
                    const auto& m = *g.map; bool first = true;
                    for (int y = m.y0; y < m.y0 + m.h; ++y)
                        for (int x = m.x0; x < m.x0 + m.w; ++x) {
                            if (mapdata::kind(m, x, y) < 0) continue;
                            int u = x + y, w = x - y;
                            if (first) { g.uMin = g.uMax = u; g.wMin = g.wMax = w; first = false; }
                            g.uMin = std::min(g.uMin, u); g.uMax = std::max(g.uMax, u);
                            g.wMin = std::min(g.wMin, w); g.wMax = std::max(g.wMax, w);
                        }
                }
                int best = 1 << 30;
                for (int i = 0; i < g.map->nStarts; ++i) {
                    int d = dist2(hx, hy, g.map->starts[i][0], g.map->starts[i][1]);
                    if (d < best) { best = d; g.startIdx = i; }
                }
                // Official configs use waypoints 0 and 1: the opponent is most likely on the other one.
                std::vector<std::pair<int, int>> rest;
                int first = g.startIdx == 0 ? 1 : (g.startIdx == 1 ? 0 : -1);
                if (first >= 0) g.cands.push_back({g.map->starts[first][0], g.map->starts[first][1]});
                for (int i = 0; i < g.map->nStarts; ++i)
                    if (i != g.startIdx && i != first) rest.push_back({g.map->starts[i][0], g.map->starts[i][1]});
                if (first < 0) {   // we are on an unusual start: try waypoints 0/1 first, then by distance
                    std::stable_sort(rest.begin(), rest.end(), [&](auto& a, auto& b) { return dist2(hx, hy, a.first, a.second) < dist2(hx, hy, b.first, b.second); });
                } else {
                    std::sort(rest.begin(), rest.end(), [&](auto& a, auto& b) { return dist2(hx, hy, a.first, a.second) < dist2(hx, hy, b.first, b.second); });
                }
                for (auto& r : rest) g.cands.push_back(r);
                g.island = !g.cands.empty() && !g.sameLand(hx, hy, g.cands[0].first, g.cands[0].second);
                {   // shipyard site: nearest 6x6 all-water block
                    const auto& m = *g.map; int bd = 1 << 30;
                    for (int y = m.y0; y < m.y0 + m.h; ++y)
                        for (int x = m.x0; x < m.x0 + m.w; ++x) {
                            int d = dist2(hx, hy, x + 2, y + 2);
                            if (d >= bd) continue;
                            bool ok = true;
                            for (int dy = -1; dy <= 4 && ok; ++dy)
                                for (int dx = -1; dx <= 4 && ok; ++dx) ok = mapdata::is_water(m, x + dx, y + dy);
                            if (ok) { bd = d; g.yardX = x; g.yardY = y; }
                        }
                }
            }
            g.cleared.assign(g.cands.size(), 0);
            g.init = true;
        }
    }
    // explored cells ('f' = no data). `cur` is rebuilt every tick (reveals by spy planes are temporary).
    std::fill(g.cur.begin(), g.cur.end(), 0);
    for (const Value& row : (*v.raw)["exploredTerrain"].array()) {
        int y = (int)row["y"].integer(-1), x = (int)row["x"].integer(-1);
        if (y < 0 || y >= 512 || x < 0) continue;
        std::string_view cells = row["cells"].string();
        for (size_t i = 0; i < cells.size() && x + (int)i < 512; ++i)
            if (cells[i] != 'f') { g.seenAt[(y << 9) | (x + (int)i)] = g.tick; g.cur[(y << 9) | (x + (int)i)] = 1; }
    }
    // enemy building memory: add what we see; forget entries whose cell is visible now but empty
    {
        std::set<std::pair<int, int>> now;
        for (const Obj& e : v.enemies)
            if (e.cat == "building") { now.insert({e.x, e.y}); if (g.ebld.size() < 400) g.ebld[{e.x, e.y}] = e.type; }
        for (auto it = g.ebld.begin(); it != g.ebld.end();) {
            if (!now.count(it->first) && g.curExplored(it->first.first, it->first.second)) it = g.ebld.erase(it);
            else ++it;
        }
    }
    for (const Value& t : (*v.raw)["terrain"].array())
        if (t["kind"].integer(-1) == 5 && g.ore.size() < 6000) g.ore.insert({(int)t["x"].integer(0), (int)t["y"].integer(0)});
    // candidate starts: cleared when the cell is in sight now and no enemy building (seen or remembered) is near
    for (size_t i = 0; i < g.cands.size(); ++i) {
        if (g.cleared[i] || !g.curExplored(g.cands[i].first, g.cands[i].second)) continue;
        bool any = false;
        for (const Obj& e : v.enemies)
            if (e.cat == "building" && dist2(e.x, e.y, g.cands[i].first, g.cands[i].second) <= 16 * 16) { any = true; break; }
        for (auto& [p, t] : g.ebld)
            if (!any && dist2(p.first, p.second, g.cands[i].first, g.cands[i].second) <= 16 * 16) any = true;
        if (!any) g.cleared[i] = 1;
    }
    // drop memory of units that no longer exist
    if ((v.tick & 31) == 0) {
        std::unordered_set<std::string> alive;
        for (const Obj& u : v.units) alive.insert(u.id);
        for (auto it = g.us.begin(); it != g.us.end();) it = alive.count(it->first) ? std::next(it) : g.us.erase(it);
    }
}

// Safe target for the spy plane (a rejected superweapon request forfeits the game): only start
// cells and remembered enemy building cells that lie well inside the playable area.
inline bool spy_target(const Game& g, int& x, int& y) {
    // Only exact start cells. In the reproduced first-half forfeit six launches at start cells were
    // admitted and the seventh, at a non-start cell near the map edge, was rejected (= forfeit).
    for (size_t i = 0; i < g.cands.size(); ++i)
        if (!g.cleared[i] && !g.curExplored(g.cands[i].first, g.cands[i].second) && g.deepInside(g.cands[i].first, g.cands[i].second)) {
            x = g.cands[i].first; y = g.cands[i].second; return true;
        }
    if (g.island && !g.cands.empty() && !g.curExplored(g.cands[0].first, g.cands[0].second) && g.deepInside(g.cands[0].first, g.cands[0].second)) {
        x = g.cands[0].first; y = g.cands[0].second; return true;
    }
    return false;
}

// Nearest remembered enemy building (not necessarily visible now) to (fx,fy). pred(x,y) filters cells.
template <typename P>
inline bool nearest_ebld(const Game& g, int fx, int fy, P&& pred, int& ox, int& oy) {
    int bd = 1 << 30; bool ok = false;
    for (auto& [p, t] : g.ebld) {
        if (!pred(p.first, p.second)) continue;
        int d = dist2(fx, fy, p.first, p.second);
        if (d < bd) { bd = d; ox = p.first; oy = p.second; ok = true; }
    }
    return ok;
}

// ---- small helpers ----
inline int count_type(const std::vector<Obj>& v, std::string_view t) { int n = 0; for (const Obj& o : v) if (o.type == t) ++n; return n; }
inline const Act* find_produce(const View& v, std::string_view type) { for (const Act& a : v.produce) if (a.type == type) return &a; return nullptr; }
inline const Prod* find_prod(const View& v, std::string_view cat) { for (const Prod& p : v.prod) if (p.cat == cat) return &p; return nullptr; }
inline const Act* find_misc(const View& v, std::string_view kind, std::string_view cat) { for (const Act& a : v.misc) if (a.kind == kind && a.cat == cat) return &a; return nullptr; }
// Rate-limited order helper: returns true if an order was issued. `tag` distinguishes order kinds.
// Re-issues when the target moved by more than tol cells or `every` ticks have passed.
template <typename F>
inline bool throttled(Game& g, Orders& o, const Obj& u, int tag, int x, int y, int every, int tol, F&& issue) {
    if (!o.isFree(u.id)) return false;
    UState& s = g.st(u);
    if (s.kind == tag && std::abs(s.x - x) <= tol && std::abs(s.y - y) <= tol && g.tick - s.tick < every) return false;
    if (!issue()) return false;
    s.kind = tag; s.x = x; s.y = y; s.tick = g.tick;
    return true;
}
}  // namespace core
