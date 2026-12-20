#pragma once
#include "core.hpp"

namespace tigris {
inline P nukeAim(const Turn& g) {
    struct T { P c; double w; }; vector<T> foes, own, seeds;
    for (const Unit& u : g.enemies) if (u.hp > 0) {
        P c = u.center(); double w = u.building
            ? (one(u.t,{"NAMISL","GAWEAT","YAPPET","NANRCT"}) ? 220.0 : u.t.ends_with("CNST") ? 80.0 : important(u.t) ? 105.0 : turret(u.t) ? 74.0 : 25.0)
            : (u.inf ? 14.0 : 27.0);
        w *= 1.2 - 0.2 * u.hp / 100.0; foes.push_back({c, w});
        if (u.building) seeds.push_back({c, w});
    }
    for (const Unit& u : g.buildings) if (u.hp > 0)
        own.push_back({u.center(), (important(u.t) ? 130.0 : 90.0) + 0.35 * u.hp});
    if (seeds.empty()) return P{};
    sort(seeds.begin(), seeds.end(), [](const T& a, const T& b) { return a.w > b.w; });
    const double R = 10, R2 = R * R;
    const int D[9][2] = {{0,0},{-1,0},{1,0},{0,-1},{0,1},{-1,-1},{1,-1},{-1,1},{1,1}};
    size_t ns = seeds.size() < 8 ? seeds.size() : 8, n = g.enemies.size() + g.buildings.size();
    size_t cap = 44000 / (n ? n : 1); cap = cap > 27 ? cap - 27 : 1;
    vector<P> cs; int o = (int)(R * 0.38);
    for (size_t i = 0; i < ns; ++i) for (auto& d : D) cs.push_back({seeds[i].c.x + d[0]*o, seeds[i].c.y + d[1]*o});
    for (size_t i = 0; i < ns; ++i) for (size_t j = i + 1; j < ns; ++j) {
        P a = seeds[i].c, b = seeds[j].c; if (dist(a,b) < 2*R) cs.push_back({(a.x+b.x)/2, (a.y+b.y)/2});
    }
    if (cs.size() > cap) cs.resize(cap);
    auto score = [&](P q) {
        if (!q.valid()) return -1e100;
        double s = 0;
        for (const T& t : foes) { double z = d2(q, t.c); if (z < R2) s += t.w * (1.0 - 0.92 * z / R2); }
        for (const T& t : own) { double z = d2(q, t.c); if (z < R2) s -= t.w * (1.25 - 0.25 * z / R2); else if (z < R2*1.3) s -= t.w * 0.30 * (R2*1.3 - z) / (R2*0.3); }
        return s;
    };
    P best{}; double bs = -1e300;
    for (P q : cs) { double s = score(q); if (s > bs) { bs = s; best = q; } }
    for (int st = 2; st >= 1; st /= 2)
        for (int ox = -1; ox <= 1; ++ox) for (int oy = -1; oy <= 1; ++oy) {
            P q{best.x + ox*st, best.y + oy*st}; double s = score(q); if (s > bs) { bs = s; best = q; }
        }
    return bs > 0 ? best : P{};
}
}
