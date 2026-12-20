// mode_mw.hpp -- mega wealth (XMP10S4, island map, no refineries/harvesters: fixed 10000 budget + oil).
#pragma once
#include "engine_mw.hpp"
namespace mw {
using namespace core;
namespace base = ::eng_mw;
inline base::St st;

// Kirov airships (ZEP): fly over the water, give vision on the enemy island and bomb buildings.
inline void airships(Game& g, const View& v, Orders& o) {
    for (const Obj& u : v.units) {
        if (u.type != "ZEP") continue;
        if (!o.isFree(u.id)) continue;
        const Act* best = nullptr; double bs = 1e18;
        auto it = v.attackBy.find(u.id);
        if (it != v.attackBy.end())
            for (int i : it->second) {
                const Act& a = v.attack[i];
                auto e = v.enemyIdx.find(a.target);
                if (e == v.enemyIdx.end()) continue;
                const Obj& t = v.enemies[e->second];
                if (t.cat != "building") continue;            // bombs only hit the ground
                double s = dist(u.x, u.y, a.x, a.y);
                if (t.type == "NAFLAK" || t.type == "NASAM" || t.type == "YAGGUN" || t.type == "GAPILL") s -= 6;
                if (s < bs) { bs = s; best = &a; }
            }
        if (best) base::order_attack(g, o, u, *best);
        else {
            int tx = -1, ty = -1;
            if (!nearest_ebld(g, u.x, u.y, [](int, int) { return true; }, tx, ty)) {
                for (size_t i = 0; i < g.cands.size(); ++i) if (!g.cleared[i]) { tx = g.cands[i].first; ty = g.cands[i].second; break; }
                if (tx < 0 && !g.cands.empty()) {      // sweep the enemy island
                    static const int R[8][2] = {{0, 0}, {8, 0}, {-8, 0}, {0, 8}, {0, -8}, {7, 7}, {-7, -7}, {12, 0}};
                    const int* d = R[(g.tick / 150) % 8];
                    tx = g.cands[0].first + d[0]; ty = g.cands[0].second + d[1];
                }
            }
            if (tx >= 0) base::order_amove(g, o, u, tx, ty, 20);
        }
        o.usedObj.insert(u.id);    // keep the generic army logic away from airships
    }
}

inline int airTick = -100000;     // last tick an enemy aircraft / rocketeer was seen

inline void run(Game& g, const View& v, Orders& o) {
    base::Cfg c;
    const int oilN = base::count_bld(v, "CAOILD");
    // oil income is running (or it is late and we hold at least one derrick): tech up
    const bool rich = oilN >= 3 || (oilN >= 1 && g.frame > 9000);
    const bool radar = base::count_bld(v, "NARADR") > 0;
    const bool tech = base::count_bld(v, "NATECH") > 0;
    for (const Obj& e : v.enemies)
        if (e.cat == "aircraft" || e.type == "JUMPJET" || e.type == "BEAG" || e.type == "ORCA" || e.type == "HORNET" ||
            e.type == "ZEP" || e.type == "SHAD" || e.type == "DISK" || e.type == "SCHP") airTick = g.tick;
    const bool air = g.tick - airTick < 1500;
    c.build = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAYARD", 1}, {"NAWEAP", 1}};
    if (rich) { c.build.push_back({"NARADR", 1}); c.build.push_back({"NATECH", 1}); }
    c.towardWater = true;
    c.floatCredits = 100000;
    c.landAttack = false;
    c.dogs = 0;
    c.engineers = st.engOrdered < 6 ? 6 : 0;
    // home defence is anti-air first: every strong opponent attacks this map with rocketeers / aircraft
    c.infMix = radar ? base::Goals{{"FLAKT", 1}} : base::Goals{{"E2", 1}};
    c.minCreditsInf = 300;
    if (!rich) {
        c.navMix = {{"SAPC", 1}};
        c.maxNaval = 1;
        c.minCreditsNav = 0;
        c.vehMix = {{"HTK", 1}};                 // flak tracks: anti-air + anti-infantry
        c.maxVehicles = 3;
        c.minCreditsVeh = 500;
        c.maxInfantry = 5;
        c.infShare = 0.15;
    } else if (!tech) {
        c.navMix = {};                           // save the oil money for radar + tech lab
        c.vehMix = {{"HTK", 1}};
        c.maxVehicles = air ? 4 : 3;
        c.minCreditsVeh = 3600;
        c.maxInfantry = radar ? 11 : 5;
        c.infShare = 0.6;
        c.minCreditsInf = radar ? 2300 : 300;
    } else {
        // finishers on this island map: Kirov airships (vision + bombs) and dreadnoughts (range 25)
        c.vehMix = {{"ZEP", 4}, {"HTK", 1}};
        c.maxVehicles = 40;
        c.minCreditsVeh = 300;
        c.navMix = {{"DRED", 3}, {"HYD", 1}};
        c.maxNaval = 14;
        c.minCreditsNav = 1800;
        c.maxInfantry = air ? 14 : 11;
        c.infShare = 0.6;
        c.minCreditsInf = 600;
    }
    if (air) { c.defense = {{"NAFLAK", 1}, {"NALASR", 1}, {"NAFLAK", 2}}; c.defenseMinCredits = 1000; }
    else if (oilN > 0) { c.defense = {{"NALASR", 2}}; c.defenseMinCredits = tech ? 4000 : 1200; }
    c.navalAttackValue = 3800; c.navalRetreatValue = 900;
    c.attackValue = 5000; c.attackFrame = 8000;
    airships(g, v, o);
    base::run(g, v, o, c, st);
}
}  // namespace mw
