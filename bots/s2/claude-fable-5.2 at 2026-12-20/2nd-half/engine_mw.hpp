// base.hpp -- configurable baseline strategy engine shared by all mode modules.
// A mode module fills a Cfg (it may change it every tick) and calls base::run(); it can issue its
// own orders BEFORE calling base::run() (units/categories already used are skipped by Orders).
#pragma once
#include "core.hpp"

namespace eng_mw {
using namespace core;

using Goals = std::vector<std::pair<std::string, int>>;

struct Cfg {
    Goals build;                 // ordered building goals (type, wanted count); first unmet+available is built
    Goals extras;                // extra building goals, only when credits > floatCredits
    Goals defense;               // ordered defense goals (NALASR/TESLA/NAFLAK...), only when credits >= defenseMinCredits
    Goals vehMix, navMix, infMix;   // (type, weight): the available type with the largest deficit is produced
    int floatCredits = 4000;
    int defenseMinCredits = 1500;
    double infShare = 0.25;      // infantry spend <= infShare * total army spend + 600
    int harvesters = 0;          // wanted HARV count (vehicle queue builds missing ones first)
    int dogs = 1;                // number of scout dogs to build in total
    int engineers = 0;           // wanted number of live engineers (0 = none)
    int maxInfantry = 50, maxVehicles = 70, maxNaval = 24;
    int minCreditsInf = 300, minCreditsVeh = 200, minCreditsNav = 200;
    bool landAttack = true;      // false: land army only defends the base (island maps)
    int attackValue = 6000;      // first land attack when land army value >= this ...
    int attackFrame = 14000;     // ... or at this frame when value >= 2*retreatValue
    int retreatValue = 1800;     // attackers fall back when total land value drops below
    int joinValue = 2500;        // reinforcements join the attack in groups of at least this value
    bool navalAttack = true;
    int navalAttackValue = 4000; // fleet launches when its value >= this
    int navalRetreatValue = 900;
    bool towardWater = false;    // place ordinary buildings toward the shipyard site (until a NAYARD exists)
};

struct St {
    bool attacking = false, navalAttacking = false;
    int infSpent = 0, vehSpent = 0, navSpent = 0;
    int dogsBuilt = 0;
    std::set<std::string> repairing;
    int readyStall = 0;
    std::string blockedType;         // building that had no placement cell; retried after another building is placed
    int blockedAt = -1;
    int tx = -1, ty = -1;            // current land attack target point
    int nx = -1, ny = -1;            // current naval target water cell
    int rallyX = -1, rallyY = -1;    // land rally
    int frX = -1, frY = -1;          // fleet rally (water)
    int exX = -1, exY = -1, exTick = -1000;   // exploration target
    int threatX = -1, threatY = -1, threatTick = -1000;
    int landValue = 0, navalValue = 0;
    int enemyBldSeen = 0;
    // ---- mw transport / oil mission ----
    int engOrdered = 0;
    std::string sapcId;
    int mwPhase = 0;          // 0 board, 1 sail to oil island, 2 unload, 3 capture, 4 done
    int mwWait = 0;
    int mwLandX = -1, mwLandY = -1;
    int mwComp = 0;
    int mwLoaded = 0;
    int mwSeen = 0;
    int mwT2 = 0;
    int mwP0 = 0;             // ticks spent in phase 0 with a transport present
};

inline int price(std::string_view t) {
    static const std::pair<std::string_view, int> P[] = {
        {"E2", 100}, {"DOG", 200}, {"FLAKT", 300}, {"SHK", 500}, {"SENGINEER", 500}, {"IVAN", 600}, {"BORIS", 1500},
        {"HTNK", 900}, {"TTNK", 1200}, {"HTK", 500}, {"DRON", 500}, {"V3", 800}, {"APOC", 1750}, {"HARV", 1400},
        {"ZEP", 2000}, {"SMCV", 3000}, {"SUB", 1000}, {"HYD", 600}, {"DRED", 2000}, {"SQD", 1000}, {"SAPC", 900}};
    for (auto& [n, p] : P) if (n == t) return p;
    return 500;
}
inline bool is_naval(const Obj& u) { return u.cat == "naval" || u.type == "SUB" || u.type == "HYD" || u.type == "DRED" || u.type == "SQD" || u.type == "SAPC"; }
inline bool is_transport(const Obj& u) { return u.type == "SAPC"; }
inline bool is_engineer(const Obj& u) { return u.type == "SENGINEER" || u.type == "ENGINEER"; }
inline bool is_harv(const Obj& u) { return u.type == "HARV"; }
inline bool is_mcv(const Obj& u) { return u.type == "SMCV"; }
inline bool is_infantry(const Obj& u) { return u.cat == "infantry"; }
// land combat unit (infantry or vehicle that fights)
inline bool is_land_combat(const Obj& u) { return !is_naval(u) && !is_engineer(u) && !is_harv(u) && !is_mcv(u) && u.type != "DOG" && u.cat != "aircraft" && u.cat != "building"; }
inline bool is_naval_combat(const Obj& u) { return is_naval(u) && !is_transport(u); }
inline bool enemy_is_building(const Obj& e) { return e.cat == "building"; }

// nearest cell satisfying pred within radius r of (x,y); returns false if none
template <typename P>
inline bool nearest_cell(int x, int y, int r, P&& pred, int& ox, int& oy) {
    for (int d = 0; d <= r; ++d)
        for (int dy = -d; dy <= d; ++dy)
            for (int dx = -d; dx <= d; ++dx) {
                if (std::max(std::abs(dx), std::abs(dy)) != d) continue;
                if (pred(x + dx, y + dy)) { ox = x + dx; oy = y + dy; return true; }
            }
    return false;
}
// water cell with only water around it (ships can sit there), nearest to (x,y)
inline bool water_near(const Game& g, int x, int y, int r, int& ox, int& oy) {
    return nearest_cell(x, y, r, [&](int cx, int cy) {
        return g.water(cx, cy) && g.water(cx + 1, cy) && g.water(cx - 1, cy) && g.water(cx, cy + 1) && g.water(cx, cy - 1); }, ox, oy);
}

inline int count_alive(const View& v, std::string_view t) { return count_type(v.units, t); }
inline int count_bld(const View& v, std::string_view t) { return count_type(v.blds, t); }

inline const Act* pick_mix(const View& v, const Goals& mix) {
    const Act* best = nullptr; double bs = 1e18;
    for (auto& [t, w] : mix) {
        if (w <= 0) continue;
        const Act* a = find_produce(v, t);
        if (!a) continue;
        double s = (double)count_alive(v, t) / w;
        if (s < bs) { bs = s; best = a; }
    }
    return best;
}

// ---------------- placement ----------------
inline void do_place(Game& g, const View& v, Orders& o, St& st, const Cfg& c) {
    const bool toWater = c.towardWater && g.yardX >= 0 && count_type(v.blds, "NAYARD") == 0;
    if (v.place.empty()) return;
    std::map<std::string, std::pair<const Act*, double>> best;   // per category
    int ex = g.cands.empty() ? g.homeX : g.cands[0].first, ey = g.cands.empty() ? g.homeY : g.cands[0].second;
    double dl = std::max(1.0, dist(g.homeX, g.homeY, ex, ey));
    int defX = st.threatTick > g.tick - 400 && st.threatX >= 0 ? st.threatX : g.homeX + (int)((ex - g.homeX) / dl * 7);
    int defY = st.threatTick > g.tick - 400 && st.threatY >= 0 ? st.threatY : g.homeY + (int)((ey - g.homeY) / dl * 7);
    for (const Act& a : v.place) {
        double s;
        if (a.type == "NAREFN") {
            double m = 1e9;
            for (auto& [ox, oy] : g.ore) m = std::min(m, dist(a.x + 2, a.y + 1, ox, oy));
            s = g.ore.empty() ? dist(a.x, a.y, g.homeX, g.homeY) : m + 0.05 * dist(a.x, a.y, g.homeX, g.homeY);
        } else if (a.cat == "defense") {
            s = dist(a.x, a.y, defX, defY);
        } else if (a.type == "NAYARD") {
            s = g.yardX >= 0 ? dist(a.x, a.y, g.yardX, g.yardY) : dist(a.x, a.y, g.homeX, g.homeY);
        } else if (toWater) {
            s = dist(a.x + 1, a.y + 1, g.yardX + 2, g.yardY + 2);
        } else {
            s = dist(a.x + 1, a.y + 1, g.homeX, g.homeY);
            double m = 1e9;
            for (auto& [ox, oy] : g.ore) m = std::min(m, dist(a.x + 1, a.y + 1, ox, oy));
            if (m < 5) s += 10;          // keep ore fields / harvester lanes clear
        }
        auto it = best.find(a.cat);
        if (it == best.end() || s < it->second.second) best[a.cat] = {&a, s};
    }
    for (auto& [c, p] : best) o.act(*p.first);
}

// ---------------- production ----------------
inline void do_production(Game& g, const View& v, Orders& o, const Cfg& c, St& st) {
    // building queue
    const Prod* pb = find_prod(v, "building");
    if (pb && pb->state == "ready") {
        bool hasPlace = false;
        for (const Act& a : v.place) if (a.cat == "building") hasPlace = true;
        if (!hasPlace && ++st.readyStall > 4) {   // nowhere to place: cancel, build something else first, retry later
            if (const Act* a = find_misc(v, "cancel", "building")) { o.act(*a); st.blockedType = pb->type; st.blockedAt = (int)v.blds.size(); }
            st.readyStall = 0;
        } else if (hasPlace) st.readyStall = 0;
    }
    if (!st.blockedType.empty() && (int)v.blds.size() > st.blockedAt) st.blockedType.clear();
    if (!pb) {
        const Act* want = nullptr;
        bool anyBld = !v.blds.empty();
        auto blocked = [&](const std::string& t) { return t == st.blockedType; };
        if (anyBld && v.pout < v.pdrain + 25) { want = find_produce(v, "NANRCT"); if (!want) want = find_produce(v, "NAPOWR"); }
        for (auto& [t, n] : c.build) { if (want) break; if (count_bld(v, t) < n && !blocked(t)) want = find_produce(v, t); }
        if (!want && v.credits > c.floatCredits)
            for (auto& [t, n] : c.extras) { if (want) break; if (count_bld(v, t) < n && !blocked(t)) want = find_produce(v, t); }
        // a blocked building (e.g. shipyard out of reach) needs the base to grow toward it: filler power plant
        if (!want && !st.blockedType.empty() && count_bld(v, "NAPOWR") < 6 && v.credits >= 600) want = find_produce(v, "NAPOWR");
        if (want) o.act(*want);
    }
    // defense queue
    if (!find_prod(v, "defense") && v.credits >= c.defenseMinCredits)
        for (auto& [t, n] : c.defense)
            if (count_bld(v, t) < n) { if (const Act* a = find_produce(v, t)) { o.act(*a); break; } }
    const bool bldBusy = pb && pb->state != "ready";
    int nInf = 0, nVeh = 0, nNav = 0, nEng = 0;
    for (const Obj& u : v.units) {
        if (is_naval(u)) ++nNav; else if (is_infantry(u)) { if (is_engineer(u)) ++nEng; else ++nInf; } else if (!is_harv(u) && !is_mcv(u)) ++nVeh;
    }
    // vehicle queue (priority over infantry)
    if (!find_prod(v, "vehicle")) {
        const Act* a = nullptr;
        if (c.harvesters > 0 && count_alive(v, "HARV") < c.harvesters && count_bld(v, "NAREFN") > 0) a = find_produce(v, "HARV");
        if (!a && nVeh < c.maxVehicles && v.credits >= c.minCreditsVeh + (bldBusy ? 300 : 0)) a = pick_mix(v, c.vehMix);
        if (a && o.act(*a)) { if (a->type != "HARV") st.vehSpent += price(a->type); }
    }
    // naval queue
    if (!find_prod(v, "naval") && nNav < c.maxNaval && v.credits >= c.minCreditsNav + (bldBusy ? 300 : 0)) {
        if (const Act* a = pick_mix(v, c.navMix)) if (o.act(*a)) st.navSpent += price(a->type);
    }
    // infantry queue
    if (!find_prod(v, "infantry")) {
        const Act* a = nullptr;
        if (nEng < c.engineers) a = find_produce(v, "SENGINEER");
        if (!a && st.dogsBuilt < c.dogs) { a = find_produce(v, "DOG"); if (a && o.act(*a)) { ++st.dogsBuilt; a = nullptr; } }
        else if (!a && nInf < c.maxInfantry && v.credits >= c.minCreditsInf + (bldBusy ? 400 : 0) &&
                 st.infSpent <= c.infShare * (st.infSpent + st.vehSpent + st.navSpent) + 600) {
            a = pick_mix(v, c.infMix);
            if (a && o.act(*a)) st.infSpent += price(a->type);
            a = nullptr;
        }
        if (a) { if (o.act(*a) && a->type == "SENGINEER") ++st.engOrdered; }
    }
    // repairs
    for (const Act& a : v.repair) {
        const Obj* b = nullptr;
        for (const Obj& x : v.blds) if (x.id == a.unit) b = &x;
        if (!b) continue;
        if (b->hp >= 100) { st.repairing.erase(b->id); continue; }
        if (b->hp <= 70 && v.credits >= 300 && !st.repairing.count(b->id)) { if (o.act(a)) st.repairing.insert(b->id); }
    }
}

// ---------------- combat helpers ----------------
// Choose the best attack candidate for unit u. Returns nullptr if it has none.
// Prefers enemy combat units close by, then the nearest building (dreadnoughts: buildings first).
inline const Act* pick_attack(const View& v, const Obj& u, double maxRange = 1e9) {
    auto it = v.attackBy.find(u.id);
    if (it == v.attackBy.end()) return nullptr;
    const Act* best = nullptr; double bs = 1e18;
    const bool siege = u.type == "DRED" || u.type == "V3";
    for (int i : it->second) {
        const Act& a = v.attack[i];
        auto e = v.enemyIdx.find(a.target);
        double d = dist(u.x, u.y, a.x, a.y);
        if (d > maxRange) continue;
        double s = d;
        if (e != v.enemyIdx.end()) {
            const Obj& t = v.enemies[e->second];
            const bool bld = enemy_is_building(t);
            if (siege) s += bld ? 0 : 30;
            else if (bld) s += 7;                        // units first when both are near
            if (t.type == "HARV" || t.type == "CMIN" || t.type == "SMIN") s += 6;
            if (bld && (t.type.find("WALL") != std::string::npos)) s += 60;
        }
        if (s < bs) { bs = s; best = &a; }
    }
    return best;
}
inline bool order_attack(Game& g, Orders& o, const Obj& u, const Act& a) {
    return throttled(g, o, u, 3, a.x, a.y, 10, 1, [&] { return o.act(a); });
}
inline bool order_amove(Game& g, Orders& o, const Obj& u, int x, int y, int every = 14) {
    return throttled(g, o, u, 1, x, y, every, 2, [&] { return o.amove(u, x, y); });
}
inline bool order_move(Game& g, Orders& o, const Obj& u, int x, int y, int every = 14) {
    return throttled(g, o, u, 2, x, y, every, 2, [&] { return o.mv(u, x, y); });
}
inline bool order_move_plain(Game& g, Orders& o, const Obj& u, int x, int y, int every = 14) {
    return throttled(g, o, u, 2, x, y, every, 2, [&] {
        if (u.can(C_MOVE)) return o.cell("move", C_MOVE, u, x, y);
        return o.mv(u, x, y);
    });
}

// nearest unexplored cell (coarse grid) of the wanted kind; water=true -> water cells, else land on comp (0 = any)
inline bool find_unexplored(const Game& g, int fx, int fy, bool water, int comp, int& ox, int& oy) {
    if (!g.map) return false;
    const auto& m = *g.map; int bd = 1 << 30; bool ok = false;
    for (int y = m.y0 + 2; y < m.y0 + m.h; y += 5)
        for (int x = m.x0 + 2; x < m.x0 + m.w; x += 5) {
            if (g.explored(x, y)) continue;
            if (water ? !g.water(x, y) : !g.land(x, y)) continue;
            if (!water && comp && g.compAt(x, y) != comp) continue;
            int d = dist2(fx, fy, x, y);
            if (d < bd) { bd = d; ox = x; oy = y; ok = true; }
        }
    return ok;
}

// Engineers capture neutral tech buildings (oil derricks) reachable on their own land mass.
inline void engineers_capture(Game& g, const View& v, Orders& o) {
    for (const Obj& u : v.units) {
        if (!is_engineer(u) || !o.isFree(u.id)) continue;
        const Act* best = nullptr; int bd = 1 << 30;
        for (const Act& a : v.capture) {
            if (a.unit != u.id) continue;
            bool neutral = false;
            for (const Obj& n : v.neutral) if (n.id == a.target) neutral = true;
            if (!neutral || !g.sameLand(u.x, u.y, a.x, a.y)) continue;
            int d = dist2(u.x, u.y, a.x, a.y);
            if (d < bd) { bd = d; best = &a; }
        }
        if (best) throttled(g, o, u, 5, best->x, best->y, 20, 0, [&] { return o.act(*best); });
    }
}

// open water cell with distance from (bx,by) in [rmin,rmax], closest to (tx,ty)
inline bool water_ring_near(const Game& g, int bx, int by, int rmin, int rmax, int tx, int ty, int& ox, int& oy) {
    bool ok = false; int bd = 1 << 30;
    for (int y = by - rmax; y <= by + rmax; ++y)
        for (int x = bx - rmax; x <= bx + rmax; ++x) {
            int dx = x - bx, dy = y - by, d2 = dx * dx + dy * dy;
            if (d2 < rmin * rmin || d2 > rmax * rmax) continue;
            if (!g.water(x, y) || !g.water(x + 1, y) || !g.water(x - 1, y) || !g.water(x, y + 1) || !g.water(x, y - 1)) continue;
            int t = dist2(x, y, tx, ty);
            if (t < bd) { bd = t; ox = x; oy = y; ok = true; }
        }
    return ok;
}

// Attack target for a warship. DRED: buildings in [8,25] preferred (else far building to approach);
// SUB: enemy ships only; HYD: enemy ships/aircraft; others: nearest enemy.
inline const Act* pick_fleet_attack(const View& v, const Obj& u) {
    auto it = v.attackBy.find(u.id);
    if (it == v.attackBy.end()) return nullptr;
    const bool dred = u.type == "DRED", sub = u.type == "SUB", hyd = u.type == "HYD";
    const Act* best = nullptr; double bs = 1e18;
    for (int i : it->second) {
        const Act& a = v.attack[i];
        auto e = v.enemyIdx.find(a.target);
        if (e == v.enemyIdx.end()) continue;
        const Obj& t = v.enemies[e->second];
        double d = dist(u.x, u.y, a.x, a.y);
        double s;
        if (dred) {
            if (t.cat != "building") continue;
            if (d < 7.5) continue;                       // below minimum missile range
            if (d > 26.0) { s = d + 80; }                // approach candidate
            else {
                s = d;
                if (t.type == "TESLA" || t.type == "NALASR" || t.type == "NAFLAK" || t.type == "NANRCT") s -= 5;
                else if (t.type == "NAYARD" || t.type == "NAWEAP" || t.type == "NATECH" || t.type == "NARADR" || t.type == "NAHAND") s -= 4;
                else if (t.type == "NACNST") s -= 3;
            }
        } else if (sub) {
            if (t.cat != "naval") continue;
            s = d;
        } else if (hyd) {
            if (t.cat != "naval" && t.cat != "aircraft") continue;
            s = d;
        } else {
            s = d + (t.cat == "building" ? 7 : 0);
        }
        if (s < bs) { bs = s; best = &a; }
    }
    return best;
}

// ---------------- mw oil / transport mission ----------------
inline bool near_type(const std::vector<Obj>& os, const std::string& t, int x, int y, int r2 = 16) {
    for (const Obj& o : os) if (o.type == t && dist2(o.x, o.y, x, y) <= r2) return true;
    return false;
}
inline int oil_comp(const Game& g) {
    if (!g.map) return 0;
    std::map<int, int> cnt;
    for (int i = 0; i < g.map->nOil; ++i) {
        int c = g.compAt(g.map->oil[i][0], g.map->oil[i][1]);
        if (c) ++cnt[c];
    }
    int best = 0, bn = 0;
    for (auto& [c, n] : cnt) if (n > bn) { bn = n; best = c; }
    return best;
}
inline bool find_landing_cell(const Game& g, int comp, int& lx, int& ly) {
    if (!g.map || !comp) return false;
    const auto& m = *g.map; int bd = 1 << 30; bool ok = false;
    for (int y = m.y0; y < m.y0 + m.h; ++y)
        for (int x = m.x0; x < m.x0 + m.w; ++x) {
            if (g.compAt(x, y) != comp || !g.land(x, y)) continue;
            if (!(g.water(x + 1, y) || g.water(x - 1, y) || g.water(x, y + 1) || g.water(x, y - 1))) continue;
            int dOil = 1 << 30;
            for (int i = 0; i < m.nOil; ++i) {
                int ox = m.oil[i][0], oy = m.oil[i][1];
                if (g.compAt(ox, oy) != comp) continue;
                dOil = std::min(dOil, dist2(x, y, ox, oy));
            }
            int d = dOil * 4 + dist2(x, y, g.homeX, g.homeY);
            if (d < bd) { bd = d; lx = x; ly = y; ok = true; }
        }
    return ok;
}
inline int transport_cargo(const Obj& t) {
    if (t.cargo >= 0) return t.cargo;
    return t.occ >= 0 ? t.occ : 0;
}
inline void oil_engineers(Game& g, const View& v, Orders& o, St& st) {
    for (const Obj& u : v.units) {
        if (!is_engineer(u) || !o.isFree(u.id)) continue;
        const Act* best = nullptr; int bd = 1 << 30;
        for (const Act& a : v.capture) {
            if (a.unit != u.id) continue;
            if (a.x < 0 || a.y < 0) continue;
            if (!g.sameLand(u.x, u.y, a.x, a.y)) continue;
            bool good = false;
            for (const Obj& n : v.neutral) if (n.id == a.target && n.type == "CAOILD") good = true;
            for (const Obj& n : v.enemies) if (n.id == a.target && n.type == "CAOILD") good = true;
            if (!good) continue;
            int d = dist2(u.x, u.y, a.x, a.y);
            if (d < bd) { bd = d; best = &a; }
        }
        if (best) { throttled(g, o, u, 6, best->x, best->y, 16, 0, [&] { return o.act(*best); }); continue; }
        if (!g.map) continue;
        int tx = -1, ty = -1; int bd2 = 1 << 30;
        for (int i = 0; i < g.map->nOil; ++i) {
            int ox = g.map->oil[i][0], oy = g.map->oil[i][1];
            if (g.compAt(ox, oy) != st.mwComp) continue;
            if (near_type(v.blds, "CAOILD", ox, oy)) continue;
            int d = dist2(u.x, u.y, ox, oy);
            if (d < bd2) { bd2 = d; tx = ox; ty = oy; }
        }
        if (tx >= 0 && g.sameLand(u.x, u.y, tx, ty)) order_move(g, o, u, tx, ty, 25);
    }
}
inline void oil_mission(Game& g, const View& v, Orders& o, St& st) {
    if (st.mwPhase >= 4) return;
    if (st.mwComp == 0) { st.mwComp = oil_comp(g); }
    const Obj* sapc = nullptr;
    for (const Obj& u : v.units) if (u.type == "SAPC") { sapc = &u; if (u.id == st.sapcId) break; }
    if (!sapc) {
        if (st.mwPhase > 0) { st.mwPhase = 0; st.engOrdered = 0; st.mwLoaded = 0; st.mwWait = 0; st.mwSeen = 0; st.mwP0 = 0; }
        st.sapcId.clear();
        return;
    }
    if (st.sapcId != sapc->id && st.mwPhase > 0) { st.sapcId = sapc->id; st.mwPhase = 0; st.mwLoaded = 0; st.mwSeen = 0; }
    st.sapcId = sapc->id;
    int cargo = transport_cargo(*sapc);
    if (cargo > st.mwLoaded) st.mwLoaded = cargo;
    int nEng = 0;
    for (const Obj& u : v.units) if (is_engineer(u)) ++nEng;

    if (st.mwPhase == 0) {
        for (const Act& a : v.board) {
            const Obj* au = nullptr;
            for (const Obj& u : v.units) if (u.id == a.unit) au = &u;
            if (!au || !is_engineer(*au)) continue;
            if (!a.target.empty() && a.target != sapc->id) continue;
            o.act(a);
        }
        if (v.board.empty()) {
            const Obj* te = nullptr; int bd = 1 << 30;
            for (const Obj& u : v.units) if (is_engineer(u)) { int d = dist2(sapc->x, sapc->y, u.x, u.y); if (d < bd) { bd = d; te = &u; } }
            if (te && bd > 6 * 6) order_move(g, o, *sapc, te->x, te->y, 20);
            ++st.mwWait;
        } else st.mwWait = 0;
        if (nEng > st.mwSeen) st.mwSeen = nEng;
        bool hasUnload = !v.unload.empty();
        ++st.mwP0;
        int boarded = st.engOrdered - nEng;
        if (const Prod* pi = find_prod(v, "infantry"); pi && pi->type == "SENGINEER") --boarded;
        if (boarded >= 6 || (boarded >= 5 && st.mwP0 > 90) || (boarded >= 3 && st.mwP0 > 220) ||
            st.mwLoaded >= 5 ||
            (st.mwSeen >= 4 && nEng == 0) ||
            (st.mwSeen >= 4 && hasUnload && v.board.empty() && st.mwWait > 80)) {
            st.mwPhase = 1; st.mwWait = 0;
        }
        return;
    }
    if (st.mwPhase == 1) {
        if (st.mwLandX < 0 && !find_landing_cell(g, st.mwComp, st.mwLandX, st.mwLandY)) return;
        int lx = st.mwLandX, ly = st.mwLandY;
        int d2l = dist2(sapc->x, sapc->y, lx, ly);
        if (d2l <= 1) {
            st.mwPhase = 2; st.mwWait = 0; st.mwT2 = 0;
        } else order_move(g, o, *sapc, lx, ly, 20);
        return;
    }
    if (st.mwPhase == 2) {
        const Act* ua = nullptr;
        for (const Act& a : v.unload) if (a.unit == sapc->id || a.target == sapc->id) { ua = &a; break; }
        ++st.mwT2;
        if (st.mwT2 == 1 && sapc->can(C_STOP)) { o.self("stop", C_STOP, *sapc); return; }
        if (st.mwT2 <= 6) return;
        if (ua && (st.mwT2 == 7 || st.mwT2 == 25 || st.mwT2 == 50)) { o.act(*ua); return; }
        oil_engineers(g, v, o, st);
        if (!ua) {
            ++st.mwWait;
            if (st.mwWait >= 4) { st.mwPhase = 3; st.mwWait = 0; st.mwT2 = 0; return; }
        } else st.mwWait = 0;
        return;
    }
    if (st.mwPhase == 3) {
        oil_engineers(g, v, o, st);
        if (g.map) {
            int total = 0, ours = 0;
            for (int i = 0; i < g.map->nOil; ++i) {
                int ox = g.map->oil[i][0], oy = g.map->oil[i][1];
                if (g.compAt(ox, oy) != st.mwComp) continue;
                ++total;
                if (near_type(v.blds, "CAOILD", ox, oy)) ++ours;
            }
            if (total > 0 && ours >= total) { st.mwPhase = 4; st.mwWait = 0; }
        }
    }
}

// ---------------- army control ----------------
inline void do_army(Game& g, const View& v, Orders& o, const Cfg& c, St& st) {
    // values
    st.landValue = st.navalValue = 0;
    double cx = 0, cy = 0; int nAtk = 0; double fx = 0, fy = 0; int nFleet = 0;
    for (const Obj& u : v.units) {
        if (is_land_combat(u)) { st.landValue += price(u.type); if (g.st(u).role == 1) { cx += u.x; cy += u.y; ++nAtk; } }
        else if (is_naval_combat(u)) { st.navalValue += price(u.type); fx += u.x; fy += u.y; ++nFleet; }
    }
    if (nAtk) { cx /= nAtk; cy /= nAtk; } else { cx = g.homeX; cy = g.homeY; }
    if (nFleet) { fx /= nFleet; fy /= nFleet; } else { fx = g.homeX; fy = g.homeY; }
    const int homeComp = g.compNear(g.homeX, g.homeY);

    // enemy knowledge
    const Obj* nearBld = nullptr; int nb = 1 << 30; int nBld = 0;
    const Obj* nearBldFleet = nullptr; int nbf = 1 << 30;
    for (const Obj& e : v.enemies) {
        if (!enemy_is_building(e)) continue;
        ++nBld;
        int d = dist2((int)cx, (int)cy, e.x, e.y);
        if (d < nb && (!g.map || !c.landAttack || g.sameLand(g.homeX, g.homeY, e.x, e.y) || !g.island)) { nb = d; nearBld = &e; }
        int d2 = dist2((int)fx, (int)fy, e.x, e.y);
        if (d2 < nbf) { nbf = d2; nearBldFleet = &e; }
    }
    st.enemyBldSeen = nBld;
    // threat near our buildings
    const Obj* threat = nullptr; int td = 1 << 30;
    for (const Obj& e : v.enemies) {
        if (enemy_is_building(e)) continue;
        for (const Obj& b : v.blds) {
            int d = dist2(e.x, e.y, b.x + 1, b.y + 1);
            if (d <= 13 * 13 && d < td) { td = d; threat = &e; }
        }
    }
    if (threat) { st.threatX = threat->x; st.threatY = threat->y; st.threatTick = g.tick; }

    // land target point
    int candIdx = -1;
    for (size_t i = 0; i < g.cands.size(); ++i) if (!g.cleared[i]) { candIdx = (int)i; break; }
    if (nearBld) { st.tx = nearBld->x; st.ty = nearBld->y; }
    else if (candIdx >= 0 && (!g.map || g.sameLand(g.homeX, g.homeY, g.cands[candIdx].first, g.cands[candIdx].second))) { st.tx = g.cands[candIdx].first; st.ty = g.cands[candIdx].second; }
    else {
        if (g.tick - st.exTick > 40 || st.exX < 0 || g.explored(st.exX, st.exY)) {
            int ox, oy;
            if (find_unexplored(g, (int)cx, (int)cy, false, homeComp, ox, oy)) { st.exX = ox; st.exY = oy; } else { st.exX = st.exY = -1; }
            st.exTick = g.tick;
        }
        st.tx = st.exX; st.ty = st.exY;
    }
    // rally point: a few cells from home toward the enemy
    if (st.rallyX < 0 && g.homeX >= 0) {
        int ex = g.cands.empty() ? g.homeX + 5 : g.cands[0].first, ey = g.cands.empty() ? g.homeY + 5 : g.cands[0].second;
        double dl = std::max(1.0, dist(g.homeX, g.homeY, ex, ey));
        int rx = g.homeX + (int)((ex - g.homeX) / dl * 9), ry = g.homeY + (int)((ey - g.homeY) / dl * 9);
        int ox = rx, oy = ry;
        nearest_cell(rx, ry, 8, [&](int x, int y) { return g.land(x, y) && (!g.map || g.compAt(x, y) == homeComp); }, ox, oy);
        st.rallyX = ox; st.rallyY = oy;
    }
    // attack state
    if (!c.landAttack) st.attacking = false;
    else if (!st.attacking && (st.landValue >= c.attackValue || (g.frame >= c.attackFrame && st.landValue >= 2 * c.retreatValue))) st.attacking = true;
    else if (st.attacking && st.landValue < c.retreatValue) st.attacking = false;
    // reinforcement groups
    int homeVal = 0;
    for (const Obj& u : v.units) if (is_land_combat(u) && g.st(u).role == 0) homeVal += price(u.type);
    const bool join = st.attacking && (nAtk == 0 || homeVal >= c.joinValue) && st.tx >= 0;

    for (const Obj& u : v.units) {
        if (!o.isFree(u.id)) continue;
        if (is_land_combat(u)) {
            UState& s = g.st(u);
            if (!st.attacking) s.role = 0; else if (join && s.role == 0) s.role = 1;
            const Act* a = pick_attack(v, u, s.role == 1 ? 1e9 : 11.0);
            if (s.role == 1) {
                if (a && (dist(u.x, u.y, a->x, a->y) < 14 || st.tx < 0 || nearBld)) order_attack(g, o, u, *a);
                else if (st.tx >= 0) order_amove(g, o, u, st.tx, st.ty);
            } else {
                if (a) order_attack(g, o, u, *a);
                else if (threat && g.sameLand(u.x, u.y, threat->x, threat->y)) order_amove(g, o, u, threat->x, threat->y, 8);
                else if (st.rallyX >= 0 && dist2(u.x, u.y, st.rallyX, st.rallyY) > 7 * 7) order_amove(g, o, u, st.rallyX, st.rallyY, 30);
            }
        } else if (u.type == "DOG") {
            // scout: walk to the most likely enemy start on our land mass, then explore
            int sx = -1, sy = -1;
            if (candIdx >= 0 && g.sameLand(u.x, u.y, g.cands[candIdx].first, g.cands[candIdx].second)) { sx = g.cands[candIdx].first; sy = g.cands[candIdx].second; }
            else if (!nBld) { int ox, oy; if (find_unexplored(g, u.x, u.y, false, g.compNear(u.x, u.y), ox, oy)) { sx = ox; sy = oy; } }
            if (sx >= 0) order_move(g, o, u, sx, sy, 20);
        }
    }

    // ---- fleet ----
    if (nFleet == 0) return;
    if (st.frX < 0) {
        const Obj* yard = nullptr;
        for (const Obj& b : v.blds) if (b.type == "NAYARD") yard = &b;
        int bx = yard ? yard->x + 2 : g.homeX, by = yard ? yard->y + 2 : g.homeY;
        int ex = g.cands.empty() ? bx : g.cands[0].first, ey = g.cands.empty() ? by : g.cands[0].second;
        double dl = std::max(1.0, dist(bx, by, ex, ey));
        int ox, oy;
        if (water_near(g, bx + (int)((ex - bx) / dl * 8), by + (int)((ey - by) / dl * 8), 10, ox, oy)) { st.frX = ox; st.frY = oy; }
    }
    // naval target: water cell ~11 cells off the nearest visible enemy building (DRED range 8..25),
    // else water near the candidate start, else unexplored water.
    {
        int ox = -1, oy = -1;
        if (nearBldFleet) {
            double dx = fx - nearBldFleet->x, dy = fy - nearBldFleet->y, dl = std::max(1.0, std::sqrt(dx * dx + dy * dy));
            int wx = nearBldFleet->x + (int)(dx / dl * 11), wy = nearBldFleet->y + (int)(dy / dl * 11);
            if (!water_ring_near(g, nearBldFleet->x, nearBldFleet->y, 8, 15, wx, wy, ox, oy))
                water_ring_near(g, nearBldFleet->x, nearBldFleet->y, 8, 22, (int)fx, (int)fy, ox, oy);
            if (ox < 0) water_near(g, nearBldFleet->x, nearBldFleet->y, 30, ox, oy);
        } else if (int mx = -1, my = -1; nearest_ebld(g, (int)fx, (int)fy, [](int, int) { return true; }, mx, my)) {
            // remembered (currently shrouded) enemy building: wait inside dreadnought range (8..25) of it;
            // the spy plane reveals it and the DREDs then get attack candidates.
            if (!water_ring_near(g, mx, my, 9, 20, (int)fx, (int)fy, ox, oy)) water_near(g, mx, my, 30, ox, oy);
        } else {
            int px = -1, py = -1;
            if (candIdx >= 0) { px = g.cands[candIdx].first; py = g.cands[candIdx].second; }
            if (px >= 0) {
                if (water_ring_near(g, px, py, 4, 16, (int)fx, (int)fy, ox, oy)) {}
                else if (water_near(g, px, py, 30, ox, oy)) {}
            }
            if (ox >= 0 && g.explored(ox, oy)) {
                int ux, uy;
                if (find_unexplored(g, (int)fx, (int)fy, true, 0, ux, uy)) { ox = ux; oy = uy; }
            }
            if (ox < 0 && find_unexplored(g, (int)fx, (int)fy, true, 0, ox, oy)) {}
            if (ox < 0) ox = oy = -1;
        }
        st.nx = ox; st.ny = oy;
    }
    if (!c.navalAttack) st.navalAttacking = false;
    else if (!st.navalAttacking && st.navalValue >= c.navalAttackValue) st.navalAttacking = true;
    else if (st.navalAttacking && st.navalValue < c.navalRetreatValue) st.navalAttacking = false;
    const bool waterThreat = threat && g.water(threat->x, threat->y);
    int subTotal = 0, hydTotal = 0;
    for (const Obj& u : v.units) if (is_naval_combat(u)) { if (u.type == "SUB") ++subTotal; else if (u.type == "HYD") ++hydTotal; }
    std::string guardSub, guardHyd;
    if (st.navalAttacking) {
        if (subTotal >= 2) for (const Obj& u : v.units) if (u.type == "SUB" && is_naval_combat(u)) { guardSub = u.id; break; }
        if (hydTotal >= 1) for (const Obj& u : v.units) if (u.type == "HYD" && is_naval_combat(u)) { guardHyd = u.id; break; }
    }
    for (const Obj& u : v.units) {
        if (!is_naval_combat(u) || !o.isFree(u.id)) continue;
        const bool guard = (!guardSub.empty() && u.id == guardSub) || (!guardHyd.empty() && u.id == guardHyd);
        if (guard) {
            const Act* a = pick_fleet_attack(v, u);
            if (a && dist(u.x, u.y, a->x, a->y) < 22) order_attack(g, o, u, *a);
            else if (waterThreat) order_amove(g, o, u, threat->x, threat->y, 8);
            else if (st.frX >= 0 && dist2(u.x, u.y, st.frX, st.frY) > 5 * 5) order_amove(g, o, u, st.frX, st.frY, 30);
            continue;
        }
        if (!st.navalAttacking) {
            const Act* a = pick_fleet_attack(v, u);
            if (a && dist(u.x, u.y, a->x, a->y) < 18) order_attack(g, o, u, *a);
            else if (waterThreat) order_amove(g, o, u, threat->x, threat->y, 8);
            else if (st.frX >= 0 && dist2(u.x, u.y, st.frX, st.frY) > 6 * 6) order_amove(g, o, u, st.frX, st.frY, 30);
            continue;
        }
        if (u.type == "DRED") {
            const Act* a = pick_fleet_attack(v, u);
            if (a) order_attack(g, o, u, *a);
            else if (UState& s = g.st(u); s.kind == 3 && g.tick - s.tick < 160 && g.ebld.count({s.x, s.y}) &&
                     !g.curExplored(s.x, s.y) && dist(u.x, u.y, s.x, s.y) < 27.0) {
                // target went back under the shroud: keep the standing attack order instead of cancelling it
            }
            else if (nearBldFleet) {
                int rx, ry;
                if (water_ring_near(g, nearBldFleet->x, nearBldFleet->y, 9, 14, (int)fx, (int)fy, rx, ry)) order_amove(g, o, u, rx, ry, 14);
                else if (st.nx >= 0) order_amove(g, o, u, st.nx, st.ny, 20);
            } else if (st.nx >= 0) order_amove(g, o, u, st.nx, st.ny, 20);
        } else {
            const Act* a = pick_fleet_attack(v, u);
            if (a) order_attack(g, o, u, *a);
            else if (st.nx >= 0) order_amove(g, o, u, st.nx, st.ny, 20);
        }
    }
}

// ---------------- superweapons ----------------
inline void do_superweapons(Game& g, const View& v, Orders& o, St& st) {
    (void)st;
    for (const SW& s : v.sw) {
        if (s.type != "SpyPlaneSpecial" || s.target != "cell") continue;
        int x = -1, y = -1;
        if (spy_target(g, x, y)) o.superweapon(s.type, x, y);
    }
}

inline void run(Game& g, const View& v, Orders& o, const Cfg& c, St& st) {
    for (const Act& a : v.deploy) if (a.type == "SMCV" && count_bld(v, "NACNST") == 0) o.act(a);
    do_place(g, v, o, st, c);
    do_production(g, v, o, c, st);
    engineers_capture(g, v, o);
    oil_mission(g, v, o, st);
    do_superweapons(g, v, o, st);
    do_army(g, v, o, c, st);
}
}  // namespace eng_mw
