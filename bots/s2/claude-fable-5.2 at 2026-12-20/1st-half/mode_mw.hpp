// mode_mw.hpp -- mega wealth (XMP10S4, island map, no refineries/harvesters: fixed 10000 budget + oil).
#pragma once
#include "engine_mw.hpp"
namespace mw {
using namespace core;
namespace base = ::eng_mw;
inline base::St st;
inline void run(Game& g, const View& v, Orders& o) {
    base::Cfg c;
    c.build = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAYARD", 1}, {"NAWEAP", 1}};
    c.towardWater = true;
    c.navMix = {{"SAPC", 1}};
    c.maxNaval = 1;
    c.minCreditsNav = 0;
    c.floatCredits = 100000;
    c.landAttack = false;
    c.vehMix = {{"HTNK", 1}};
    c.maxVehicles = 14;
    c.minCreditsVeh = 1200;
    c.infMix = {{"E2", 1}};
    c.maxInfantry = 8;
    c.infShare = 0.15;
    c.minCreditsInf = 300;
    c.dogs = 0;
    c.engineers = st.engOrdered < 6 ? 6 : 0;
    int oilN = base::count_bld(v, "CAOILD");
    if (oilN > 0) {
        c.defense = {{"NALASR", 2}};
        c.defenseMinCredits = 1200;
    }
    c.attackValue = 5000; c.attackFrame = 8000;
    base::run(g, v, o, c, st);
}
}  // namespace mw
