// common.h - shared state, parsing and helpers for rusbot.
#pragma once
#include "ra_arena_bot.hpp"
#include "mapdata.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <deque>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace bot {

using ra_arena::Value;

struct Obj {
    std::string id, type, cat, owner;
    int x = 0, y = 0, hp = 100;
    std::vector<std::string> caps;
    int occupants = -1, capacity = -1, cargo = -1;
    bool can(std::string_view c) const {
        for (const auto& s : caps) if (s == c) return true;
        return false;
    }
};
struct Act {
    std::string id, kind, unit, type, cat, target;
    int x = -1, y = -1;
};
struct Prod {
    std::string cat, type, state;
    int progress = 0, queued = 0;
};

inline int dist2(int ax, int ay, int bx, int by) { return (ax - bx) * (ax - bx) + (ay - by) * (ay - by); }
inline double dist(int ax, int ay, int bx, int by) { return std::sqrt((double)dist2(ax, ay, bx, by)); }

// ---------------------------------------------------------------------------
// Terrain grid (embedded map knowledge) + connected components.
// kinds: 0 clear,1 road,2 water,3 rock,4 wall,5 ore,6 beach,7 rough,8 ice,9 rail,10 tunnel,11 weeds
// ---------------------------------------------------------------------------
struct Grid {
    int W = 0, H = 0;
    std::vector<int8_t> kind;
    std::vector<int> land, water;  // component ids (-1 none)
    std::vector<int> landSize, waterSize;
    bool ok = false;
    bool in(int x, int y) const { return x >= 0 && y >= 0 && x < W && y < H; }
    int k(int x, int y) const { return in(x, y) ? kind[y * W + x] : -1; }
    static bool landKind(int k) { return k >= 0 && k != 2 && k != 3 && k != 4; }
    bool isLand(int x, int y) const { return landKind(k(x, y)); }
    bool isWater(int x, int y) const { return k(x, y) == 2; }
    // interior = all 8 neighbours known (avoid map-edge targets)
    bool interior(int x, int y) const {
        for (int dy = -1; dy <= 1; ++dy)
            for (int dx = -1; dx <= 1; ++dx)
                if (k(x + dx, y + dy) < 0) return false;
        return true;
    }
    int landC(int x, int y) const { return in(x, y) ? land[y * W + x] : -1; }
    int waterC(int x, int y) const { return in(x, y) ? water[y * W + x] : -1; }
    void comps(bool isL) {
        auto& c = isL ? land : water;
        auto& sz = isL ? landSize : waterSize;
        c.assign(W * H, -1);
        sz.clear();
        std::vector<int> q;
        for (int i = 0; i < W * H; ++i) {
            int kk = kind[i];
            bool pass = isL ? landKind(kk) : kk == 2;
            if (!pass || c[i] >= 0) continue;
            int id = (int)sz.size();
            sz.push_back(0);
            q.clear();
            q.push_back(i);
            c[i] = id;
            for (size_t h = 0; h < q.size(); ++h) {
                int cur = q[h];
                sz[id]++;
                int cx = cur % W, cy = cur / W;
                for (int dy = -1; dy <= 1; ++dy)
                    for (int dx = -1; dx <= 1; ++dx) {
                        if (!dx && !dy) continue;
                        int nx = cx + dx, ny = cy + dy;
                        if (!in(nx, ny)) continue;
                        int ni = ny * W + nx;
                        if (c[ni] >= 0) continue;
                        int nk = kind[ni];
                        bool np = isL ? landKind(nk) : nk == 2;
                        if (!np) continue;
                        c[ni] = id;
                        q.push_back(ni);
                    }
            }
        }
    }
    void initFrom(const mapdata::MapEntry& m) {
        W = m.w;
        H = m.h;
        kind.assign(W * H, -1);
        for (int y = 0; y < H && y < m.nrows; ++y) {
            std::string_view r = m.rows[y];
            for (int x = 0; x < W && x < (int)r.size(); ++x) {
                char c = r[x];
                int v = -1;
                if (c >= '0' && c <= '9') v = c - '0';
                else if (c == 'a' || c == 'b') v = 10 + (c - 'a');
                kind[y * W + x] = (int8_t)v;
            }
        }
        comps(true);
        comps(false);
        ok = true;
    }
    // nearest cell (spiral) satisfying pred, radius limit
    template <class P>
    std::optional<std::pair<int, int>> nearest(int x, int y, int maxr, P pred) const {
        for (int r = 0; r <= maxr; ++r) {
            int best = -1, bx = 0, by = 0;
            for (int dy = -r; dy <= r; ++dy)
                for (int dx = -r; dx <= r; ++dx) {
                    if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                    int nx = x + dx, ny = y + dy;
                    if (!in(nx, ny)) continue;
                    if (!pred(nx, ny)) continue;
                    int d = dx * dx + dy * dy;
                    if (best < 0 || d < best) { best = d; bx = nx; by = ny; }
                }
            if (best >= 0) return std::make_pair(bx, by);
        }
        return std::nullopt;
    }
};

// ---------------------------------------------------------------------------
// Persistent world state
// ---------------------------------------------------------------------------
enum class Mode { Unknown, Battle, Meat, Naval, MW };

struct KnownBld {
    std::string type;
    int x, y;
    int lastSeen;
};

struct UnitMem {
    int lastOrderTick = -1000;
    std::string lastKind;
    int tx = -1, ty = -1;
    std::string lastTarget;
    int mwPhase = 0;
    int mwTimer = 0;
    int mwPhaseTick = 0;
};

struct World {
    bool inited = false;
    Mode mode = Mode::Unknown;
    std::string mapName;
    const mapdata::MapEntry* map = nullptr;
    Grid grid;
    int myX = -1, myY = -1;  // start
    std::vector<std::pair<int, int>> enemyStarts;  // candidates, in priority order
    int enemyIdx = 0;
    std::map<std::pair<int, int>, KnownBld> enemyBlds;  // key (x,y)
    std::unordered_map<std::string, UnitMem> mem;
    int tick = 0, frame = 0;
    int lastEnemySeenNearBase = -10000;
    // army
    int armyState = 0;  // 0 gather, 1 attack
    int attackWaves = 0;
    int peakArmy = 0;
    bool islandMap = false;
    int myComp = -1, enemyComp = -1;
    std::pair<int, int> gather{-1, -1};
    std::pair<int, int> pickup{-1, -1}, landing{-1, -1};
    std::pair<int, int> seaTarget{-1, -1};
    bool enemyAir = false;
    int enemyNavalSeen = 0;
    std::vector<std::pair<int, int>> explore;  // exploration points
    int exploreIdx = 0;
    int mwEngQueued = 0;  // megawealth engineers queued in total
    std::vector<std::pair<int, int>> oilSpots;  // known oil derrick positions
};

inline World W;

// ---------------------------------------------------------------------------
// Per-tick context
// ---------------------------------------------------------------------------
struct Ctx {
    const Value* view = nullptr;
    int tick = 0, frame = 0, credits = 0, powerOut = 0, powerDrain = 0;
    std::vector<Obj> units, blds, enemies, neutrals;
    std::vector<Act> acts;
    std::vector<Prod> prod;
    std::vector<std::string> superweapons;  // types with target shape
    std::vector<std::string> swTargets;
    std::unordered_map<std::string, int> myCount;  // type -> count (units + buildings)
    std::unordered_map<std::string, int> produceIdx;  // type -> index in acts (produce)
    std::unordered_map<std::string, std::vector<int>> actsByUnit;
    int cyX = -1, cyY = -1;
};

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> usedObj, usedLane;
    int cap = 128;
    bool full() const { return (int)orders.size() >= cap; }
    bool objFree(const std::string& o) const { return !usedObj.count(o); }
    bool pushAct(const Act& a, bool laneByCat) {
        if (full()) return false;
        if (!a.unit.empty() && usedObj.count(a.unit)) return false;
        std::string lane = laneByCat ? a.cat : std::string();
        if (!lane.empty() && usedLane.count(lane)) return false;
        orders.push_back(a.id);
        if (!a.unit.empty()) usedObj.insert(a.unit);
        if (!lane.empty()) usedLane.insert(lane);
        return true;
    }
    bool pushReq(const std::string& actor, std::string req) {
        if (full() || usedObj.count(actor)) return false;
        if (req.size() > 90) return false;
        orders.push_back(std::move(req));
        usedObj.insert(actor);
        return true;
    }
};

inline void parseObj(const Value& v, Obj& o) {
    o.id = std::string(v["id"].string());
    o.type = std::string(v["type"].string());
    o.cat = std::string(v["category"].string());
    o.owner = std::string(v["owner"].string());
    o.x = (int)v["x"].integer();
    o.y = (int)v["y"].integer();
    o.hp = (int)v["health"].integer(100);
    o.occupants = (int)v["occupants"].integer(-1);
    o.capacity = (int)v["capacity"].integer(-1);
    o.cargo = (int)v["cargo"].integer(-1);
    for (const auto& c : v["capabilities"].array()) o.caps.emplace_back(c.string());
}

inline void parse(const Value& view, Ctx& c) {
    c.view = &view;
    c.tick = (int)view["tick"].integer();
    c.frame = (int)view["frame"].integer();
    const auto& eco = view["economy"];
    c.credits = (int)eco["credits"].integer(0);
    c.powerOut = (int)eco["powerOutput"].integer(0);
    c.powerDrain = (int)eco["powerDrain"].integer(0);
    for (const auto& v : view["units"].array()) { c.units.emplace_back(); parseObj(v, c.units.back()); }
    for (const auto& v : view["buildings"].array()) { c.blds.emplace_back(); parseObj(v, c.blds.back()); }
    for (const auto& v : view["enemies"].array()) { c.enemies.emplace_back(); parseObj(v, c.enemies.back()); }
    for (const auto& v : view["neutralBuildings"].array()) { c.neutrals.emplace_back(); parseObj(v, c.neutrals.back()); }
    for (const auto& v : view["actions"].array()) {
        Act a;
        a.id = std::string(v["id"].string());
        a.kind = std::string(v["kind"].string());
        a.unit = std::string(v["unit"].string());
        a.type = std::string(v["type"].string());
        a.cat = std::string(v["category"].string());
        a.target = std::string(v["target"].string());
        a.x = (int)v["x"].integer(-1);
        a.y = (int)v["y"].integer(-1);
        c.acts.push_back(std::move(a));
    }
    for (int i = 0; i < (int)c.acts.size(); ++i) {
        const auto& a = c.acts[i];
        if (a.kind == "produce") c.produceIdx[a.type] = i;
        if (!a.unit.empty()) c.actsByUnit[a.unit].push_back(i);
    }
    for (const auto& v : view["production"].array()) {
        Prod p;
        p.cat = std::string(v["category"].string());
        p.type = std::string(v["type"].string());
        p.state = std::string(v["state"].string());
        p.progress = (int)v["progress"].integer();
        p.queued = (int)v["queued"].integer();
        c.prod.push_back(std::move(p));
    }
    for (const auto& v : view["superweapons"].array()) {
        c.superweapons.emplace_back(v["type"].string());
        c.swTargets.emplace_back(v["target"].string());
    }
    for (const auto& u : c.units) c.myCount[u.type]++;
    for (const auto& b : c.blds) {
        c.myCount[b.type]++;
        if (b.type == "NACNST" || b.type == "GACNST" || b.type == "YACNST") { c.cyX = b.x; c.cyY = b.y; }
    }
}

inline int cnt(const Ctx& c, const std::string& t) {
    auto it = c.myCount.find(t);
    return it == c.myCount.end() ? 0 : it->second;
}
inline bool inProd(const Ctx& c, const std::string& t) {
    for (const auto& p : c.prod) if (p.type == t) return true;
    return false;
}
inline int inProdCount(const Ctx& c, const std::string& t) {
    int n = 0;
    for (const auto& p : c.prod) if (p.type == t) n += 1 + std::max(0, p.queued);
    return n;
}
inline bool laneBusy(const Ctx& c, const std::string& cat) {
    for (const auto& p : c.prod) if (p.cat == cat) return true;
    return false;
}
inline bool canProduce(const Ctx& c, const std::string& t) { return c.produceIdx.count(t) > 0; }
inline bool produce(Ctx& c, OrderBook& ob, const std::string& t) {
    auto it = c.produceIdx.find(t);
    if (it == c.produceIdx.end()) return false;
    return ob.pushAct(c.acts[it->second], true);
}

// unit classification
inline bool isInfantryType(const std::string& t) {
    static const std::unordered_set<std::string> s = {"E2", "FLAKT", "SHK", "DOG", "SENGINEER", "TERROR", "IVAN", "BORIS", "DESO", "CIVAN"};
    return s.count(t) > 0;
}
inline bool isArmyType(const std::string& t) {
    static const std::unordered_set<std::string> s = {"HTNK", "TTNK", "HTK", "APOC", "V3", "E2", "FLAKT", "SHK", "DOG", "TERROR", "DESO", "IVAN", "BORIS", "DTRUCK"};
    return s.count(t) > 0;
}
inline bool isNavalCombat(const std::string& t) {
    static const std::unordered_set<std::string> s = {"SUB", "HYD", "DRED", "SQD"};
    return s.count(t) > 0;
}
inline int unitValue(const std::string& t) {
    static const std::unordered_map<std::string, int> v = {
        {"HTNK", 900}, {"TTNK", 1200}, {"HTK", 500}, {"APOC", 1750}, {"V3", 800}, {"E2", 100}, {"FLAKT", 300},
        {"SHK", 500}, {"DOG", 200}, {"TERROR", 300}, {"SUB", 1000}, {"HYD", 600}, {"DRED", 2000}, {"SQD", 1000},
        {"ZEP", 2000}, {"DESO", 600}};
    auto it = v.find(t);
    return it == v.end() ? 300 : it->second;
}
inline int unitSize(const std::string& t) { return isInfantryType(t) ? 1 : 3; }

inline bool enemyIsAir(const Obj& e) { return e.cat == "aircraft"; }
inline bool enemyIsNaval(const Obj& e) { return e.cat == "naval"; }

// threat value of a visible enemy
inline int enemyThreat(const Obj& e) {
    if (e.cat == "building") {
        static const std::unordered_set<std::string> def = {"NALASR", "TESLA", "NABNKR", "GAPILL", "ATESLA", "GATSLA", "YAGGUN", "NAFLAK", "GAPOWR"};
        if (e.type == "NALASR" || e.type == "GAPILL" || e.type == "YAGGUN" || e.type == "NABNKR") return 500;
        if (e.type == "TESLA" || e.type == "ATESLA" || e.type == "PRIS" || e.type == "GAPRIS") return 1200;
        return 0;
    }
    if (e.type == "HARV" || e.type == "CMIN" || e.type == "SMIN" || e.type == "AMCV" || e.type == "SMCV" || e.type == "PCV") return 50;
    if (e.cat == "infantry") return 150;
    if (e.cat == "aircraft") return 600;
    return 700;
}

inline std::string reqMove(const char* kind, int tick, const std::string& actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":" + kind + ":" + actor + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string reqObj(const char* kind, int tick, const std::string& actor, const std::string& target) {
    return "r:" + std::to_string(tick) + ":" + kind + ":" + actor + ":" + target;
}

// Issue a march/attack_march with throttling. Only targets inside the known map interior.
inline bool issueMarch(Ctx& c, OrderBook& ob, const Obj& u, int x, int y, bool attack, int minInterval = 12) {
    if (!ob.objFree(u.id) || ob.full()) return false;
    if (!W.grid.ok || !W.grid.in(x, y) || !W.grid.interior(x, y)) return false;
    const char* kind = attack ? "attack_march" : "march";
    if (!u.can(kind)) {
        kind = "march";
        if (!u.can(kind)) {
            kind = "move";
            if (!u.can(kind)) return false;
        }
    }
    auto& m = W.mem[u.id];
    bool same = m.lastKind == kind && std::abs(m.tx - x) <= 2 && std::abs(m.ty - y) <= 2;
    if (same && c.tick - m.lastOrderTick < minInterval) return false;
    if (same && dist2(u.x, u.y, x, y) <= 4) return false;
    if (!ob.pushReq(u.id, reqMove(kind, c.tick, u.id, x, y))) return false;
    m.lastKind = kind;
    m.tx = x;
    m.ty = y;
    m.lastOrderTick = c.tick;
    return true;
}

}  // namespace bot
