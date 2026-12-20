// mode_battle.hpp -- standard battle (XMP32S8, land map, full tech tree).
#pragma once
#include "engine_battle.hpp"
namespace battle {
using namespace core;
namespace base = ::eng_battle;
inline base::St st;
inline void run(Game& g, const View& v, Orders& o) {
    base::Cfg c;
    const int refs = base::count_bld(v, "NAREFN");
    const bool radar = base::count_bld(v, "NARADR") > 0;
    const int rhinos = base::count_alive(v, "HTNK");
    c.build = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAREFN", 1}, {"NAWEAP", 1}, {"NAREFN", 2}};
    c.extras = {{"NAREFN", 3}, {"NARADR", 1}, {"NATECH", 1}, {"NANRCT", 1}, {"NAWEAP", 2}};
    c.floatCredits = 2500;
    if (radar) c.vehMix = {{"HTNK", 3}, {"TTNK", 1}};
    else c.vehMix = {{"HTNK", 1}};
    c.infMix = {{"E2", 1}};
    c.infShare = 0.05; c.infBase = 900;
    int wantH = refs;
    if (refs >= 1) wantH = refs + 1;
    if (refs >= 2 && rhinos >= 2) wantH = refs + 2;
    if (refs >= 3) wantH = refs + 3;
    c.harvesters = std::min(8, wantH);
    c.attackValue = 4200; c.attackFrame = 13000; c.retreatValue = 1800; c.joinValue = 2000;
    c.defenseMinCredits = 450;
    int guns = 2;
    if (st.threatTick > g.tick - 500) guns = 3;
    c.defense = {{"NALASR", guns}};
    base::run(g, v, o, c, st);
}
}  // namespace battle
