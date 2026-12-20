#pragma once
#include "core.hpp"

namespace tigris {
inline bool intercept(Turn& g, const Unit& u) {
    auto ut = u.t;
    double r = ut == "HYD" ? 12.0 : ut == "HTK" ? 10.0 : 8.0;
    double leash = 23.0, cap = 15.0 + r;
    Unit* best = nullptr;
    P bp{};
    double bu = 0, bs = 1e9;
    for (auto& e : g.enemies) {
        if (e.building || e.hp <= 0) continue;
        auto code = e.t;
        if (code == "SPYP" || !air(code)) continue;
        P ep = e.center();
        double du = dist(u.p, ep), dh = dist(g.home, ep);
        if (du > cap || (dh > leash && du > r+1)) continue;
        double th = 1.0;
        if (one(code, {"ORCA","BEAG","JUMPJET","HORNET","SHAD"})) th = 0.55;
        else if (one(code, {"DMISL","V3ROCKET","ZEP"})) th = 0.7;
        else if (one(code, {"DISK","SCHP"})) th = 0.85;
        double sc = th * (0.65 * du + 1.35 * dh);
        if (du <= r) sc -= 15.0;
        if (dh <= r + 2.0) sc -= 3.0;
        if (sc < bs) { bs = sc; best = &e; bp = ep; bu = du; }
    }
    if (!best) return false;
    if (bu <= r+0.2) return g.focus(u, *best,"attack",5);
    if (ut=="HYD")return false;
    double step = bu - r * 0.7;
    if (step < 1.0) step = 1.0;
    return g.march(u, toward(u.p, bp, step), true);
}
}
