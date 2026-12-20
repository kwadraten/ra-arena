// mode_naval.hpp -- naval war (XTsunami, island map: enemy NOT reachable by land).
#pragma once
#include "engine_naval.hpp"
namespace naval {
using namespace core;
namespace base = ::eng_naval;
inline base::St st;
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
    c.navalAttackValue = 5000; c.navalRetreatValue = 1200;
    if (st.threatTick > g.tick - 600) c.defense = radar ? base::Goals{{"NALASR", 2}, {"TESLA", 1}} : base::Goals{{"NALASR", 2}};
    base::run(g, v, o, c, st);
}
}  // namespace naval
