// mode_naval.hpp -- naval war (XTsunami, island map: enemy NOT reachable by land).
#pragma once
#include "engine_naval.hpp"
namespace naval {
using namespace core;
namespace base = ::eng_naval;
inline base::St st;

// Amphibious transports as scouts. The shroud grows back on this map and dreadnoughts only get attack
// candidates for buildings that are in sight, so an empty SAPC drives onto the enemy island and parks
// next to the nearest remembered enemy building (or sweeps the island when none is known).
inline void scouts(Game& g, const View& v, Orders& o) {
    int k = 0;
    for (const Obj& u : v.units) {
        if (u.type != "SAPC") continue;
        ++k;
        if (!o.isFree(u.id)) continue;
        o.usedObj.insert(u.id);
        if (!u.can(C_MARCH)) continue;
        int tx = -1, ty = -1;
        if (!nearest_ebld(g, u.x, u.y, [](int, int) { return true; }, tx, ty) && !g.cands.empty()) {
            static const int R[10][2] = {{0, 0}, {8, 0}, {-8, 0}, {0, 8}, {0, -8}, {7, 7}, {-7, -7}, {7, -7}, {-7, 7}, {13, 0}};
            for (int j = 0; j < 10 && tx < 0; ++j) {
                const int* d = R[(g.tick / 120 + k * 3 + j) % 10];
                int cx = g.cands[0].first + d[0], cy = g.cands[0].second + d[1];
                if (g.land(cx, cy) && g.sameLand(cx, cy, g.cands[0].first, g.cands[0].second)) { tx = cx; ty = cy; }
            }
        }
        if (tx < 0) continue;
        UState& us = g.st(u);
        if (us.kind == 7 && us.x == tx && us.y == ty && g.tick - us.tick < 25) continue;
        const std::string id = u.id;
        o.usedObj.erase(id);
        if (o.cell("march", C_MARCH, u, tx, ty)) { us.kind = 7; us.x = tx; us.y = ty; us.tick = g.tick; }
        o.usedObj.insert(id);
    }
}

inline void run(Game& g, const View& v, Orders& o) {
    base::Cfg c;
    c.build = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAREFN", 1}, {"NAPOWR", 2}, {"NAYARD", 1}, {"NAREFN", 2},
               {"NAWEAP", 1}, {"NARADR", 1}, {"NATECH", 1}};
    c.extras = {{"NANRCT", 1}};
    c.floatCredits = 4000;
    c.towardWater = true;
    c.landAttack = !g.island;
    const bool radar = base::count_bld(v, "NARADR") > 0;
    if (radar) { c.vehMix = {{"TTNK", 2}, {"HTK", 1}}; c.maxVehicles = g.island ? 4 : 40; }
    else { c.vehMix = {{"HTK", 1}}; c.maxVehicles = g.island ? 2 : 40; }
    c.infMix = {{"E2", 1}};
    c.maxInfantry = g.island ? 6 : 40;
    c.infShare = 0.15;
    const int ownOil = base::count_bld(v, "CAOILD");
    c.engineers = (ownOil < 2 && g.frame < 11000) ? 1 : 0;
    c.harvesters = base::count_bld(v, "NAREFN") >= 2 ? 3 : 0;
    if (base::count_bld(v, "NATECH") > 0) c.navMix = {{"DRED", 3}, {"SUB", 2}, {"HYD", 1}};
    else {
        int pre = 0;
        for (const Obj& u : v.units) if (base::is_naval_combat(u)) ++pre;
        if (pre < 3) c.navMix = radar ? base::Goals{{"SUB", 2}, {"HYD", 1}} : base::Goals{{"SUB", 1}};
    }
    // one scout transport once the dreadnought group exists (rebuilt when it dies)
    if (base::count_bld(v, "NATECH") > 0 && base::count_alive(v, "DRED") >= 4 &&
        base::count_alive(v, "SAPC") < (g.frame > 45000 ? 2 : 1)) c.navMix = {{"SAPC", 1}};
    c.navalAttackValue = 5000; c.navalRetreatValue = 1200;
    scouts(g, v, o);
    if (st.threatTick > g.tick - 600) c.defense = radar ? base::Goals{{"NALASR", 2}, {"TESLA", 1}} : base::Goals{{"NALASR", 2}};
    base::run(g, v, o, c, st);
}
}  // namespace naval
