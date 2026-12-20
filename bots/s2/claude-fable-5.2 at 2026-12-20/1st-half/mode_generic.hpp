// mode_generic.hpp -- minimal safe fallback strategy (used until a mode module is ready).
#pragma once
#include "core.hpp"
namespace generic {
using namespace core;
inline void run(Game& g, const View& v, Orders& o) {
    for (const Act& a : v.deploy) if (a.type == "SMCV") o.act(a);
    if (!v.place.empty()) {
        const Act* best = nullptr; int bd = 1 << 30;
        for (const Act& a : v.place) { int d = dist2(a.x, a.y, g.homeX, g.homeY); if (d < bd) { bd = d; best = &a; } }
        if (best) o.act(*best);
    }
    if (!find_prod(v, "building")) {
        const Act* want = nullptr;
        if (v.pout < v.pdrain + 40) want = find_produce(v, "NAPOWR");
        static const std::pair<const char*, int> order[] = {{"NAPOWR", 1}, {"NAHAND", 1}, {"NAREFN", 1}, {"NAWEAP", 1}, {"NAREFN", 2}, {"NARADR", 1}};
        for (auto& [t, n] : order) { if (want) break; if (count_type(v.blds, t) < n) want = find_produce(v, t); }
        if (want) o.act(*want);
    }
    int army = 0;
    for (const Obj& u : v.units) if (u.type != "HARV" && u.type != "SMCV") ++army;
    if (!find_prod(v, "infantry") && army < 40 && v.credits > 400) if (const Act* a = find_produce(v, "E2")) o.act(*a);
    if (!find_prod(v, "vehicle") && v.credits > 600) {
        const Act* a = nullptr;
        if (count_type(v.units, "HARV") < 1 && count_type(v.blds, "NAREFN") > 0) a = find_produce(v, "HARV");
        for (const char* t : {"HTNK", "TTNK", "HTK"}) if (!a) a = find_produce(v, t);
        if (a) o.act(*a);
    }
    int tx = g.homeX, ty = g.homeY; bool have = false;
    for (size_t i = 0; i < g.cands.size(); ++i) if (!g.cleared[i]) { tx = g.cands[i].first; ty = g.cands[i].second; have = true; break; }
    for (const Obj& u : v.units) {
        if (u.type == "HARV" || u.type == "SMCV" || !o.isFree(u.id)) continue;
        auto it = v.attackBy.find(u.id);
        if (it != v.attackBy.end() && !it->second.empty()) {
            const Act* best = nullptr; int bd = 1 << 30;
            for (int i : it->second) { int d = dist2(v.attack[i].x, v.attack[i].y, u.x, u.y); if (d < bd) { bd = d; best = &v.attack[i]; } }
            UState& s = g.st(u);
            if (best && g.tick - s.tick >= 6) { if (o.act(*best)) s.tick = g.tick; }
        } else if (have && army >= 10) {
            throttled(g, o, u, 1, tx, ty, 12, 0, [&] { return o.amove(u, tx, ty); });
        }
    }
}
}  // namespace generic
