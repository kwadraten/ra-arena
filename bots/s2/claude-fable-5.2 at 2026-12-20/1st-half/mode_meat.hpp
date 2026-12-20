// mode_meat.hpp -- meat grinder (TOUROFEGYPT, land map, no high tech / navy / superweapons).
#pragma once
#include "engine_meat.hpp"
namespace meat {
using namespace core;
namespace base = ::eng_meat;
inline base::St st;
inline void run(Game& g, const View& v, Orders& o) {
    base::Cfg c;
    const int nref = base::count_bld(v, "NAREFN");
    const int ntnk = base::count_alive(v, "HTNK");
    c.build = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAREFN", 1}, {"NAREFN", 2}, {"NAWEAP", 1}, {"NAREFN", 3}};
    c.extras = {{"NAREFN", 3}, {"NAWEAP", 2}};
    c.floatCredits = 99999;
    c.defense = {{"NALASR", 3}};
    c.defenseMinCredits = 300;
    c.vehMix = {{"HTNK", 4}, {"TTNK", 1}};
    c.infMix = {{"E2", 10}, {"FLAKT", 1}};
    c.infShare = g.frame < 6500 ? 0.4 : 0.15;
    c.maxInfantry = nref >= 2 ? (g.frame < 6500 ? 30 : 18) : 12;
    c.harvesters = nref >= 3 ? 4 : 0;
    c.minCreditsInf = 120;
    c.attackValue = 5500; c.attackFrame = 11000; c.retreatValue = 1800; c.joinValue = 1500;
    base::run(g, v, o, c, st);
}
}  // namespace meat
