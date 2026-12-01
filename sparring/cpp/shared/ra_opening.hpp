#ifndef RA_SPARRING_OPENING_HPP
#define RA_SPARRING_OPENING_HPP

#include "ra_shared.hpp"

namespace ra_sparring {
struct Family {
    SV yard, mcv, power, refinery, barracks, factory, radar, tech, depot;
    SV miner, tank, rifle, aa, artillery, heavy;
};
inline constexpr Family allied_opening{"GACNST", "AMCV", "GAPOWR", "GAREFN", "GAPILE", "GAWEAP", "GAAIRC", "GATECH", "GADEPT",
    "CMIN", "MTNK", "E1", "FV", "SREF", "BFRT"};
inline constexpr Family soviet_opening{"NACNST", "SMCV", "NAPOWR", "NAREFN", "NAHAND", "NAWEAP", "NARADR", "NATECH", "NADEPT",
    "HARV", "HTNK", "E2", "HTK", "V3", "APOC"};
inline constexpr Family yuri_opening{"YACNST", "PCV", "YAPOWR", "YAREFN", "YABRCK", "YAWEAP", "NAPSIS", "YATECH", "YAGRND",
    "SMIN", "LTNK", "INIT", "YTNK", "TELE", "MIND"};

inline int count_type(const Value& rows, SV type, SV field = "type") {
    return static_cast<int>(std::count_if(rows.array().begin(), rows.array().end(), [=](const auto& row) {
        return text(row, field) == type;
    }));
}
inline const Family& opening_family(const Value& view) {
    for (auto* f : {&allied_opening, &soviet_opening, &yuri_opening}) {
        if (count_type(view["buildings"], f->yard) || count_type(view["units"], f->mcv)) return *f;
    }
    for (auto* f : {&allied_opening, &soviet_opening, &yuri_opening}) {
        if (count_type(view["buildings"], f->factory) || count_type(view["buildings"], f->refinery)) return *f;
    }
    return allied_opening;
}

// Minimal shared economic floor for the two independent combat policies. Not
// a substitute for Themelios's ported long-horizon economic planning.
inline void opening(const Value& view, Orders& orders) {
    const auto& f = opening_family(view);
    const auto& buildings = view["buildings"];
    const auto& own = view["units"];
    const auto& actions = view["actions"].array();
    const auto& eco = view["economy"];
    const int credits = num(eco, "credits", 10000);
    const int frame = num(view, "frame");
    const int refs = count_type(buildings, f.refinery);
    const int factories = count_type(buildings, f.factory);
    const int miners = count_type(own, f.miner);
    const int air = static_cast<int>(std::count_if(view["enemies"].array().begin(), view["enemies"].array().end(), [](const auto& e) {
        return text(e, "category") == "aircraft" || one_of(text(e, "type"), {"DISK", "ZEP", "SCHP", "JUMPJET"});
    }));
    if (!count_type(buildings, f.yard)) {
        for (const auto& a : actions) {
            if (text(a, "kind") == "deploy" && text(a, "type") == f.mcv && orders.offer(a)) break;
        }
    }

    Point home = rally(view);
    for (const auto& b : buildings.array()) if (text(b, "type") == f.yard) { home = point(b); break; }
    auto count_build = [&](SV t) { return count_type(buildings, t); };
    for (auto lane : {SV("building"), SV("defense"), SV("vehicle"), SV("infantry")}) {
        const Value* best = nullptr;
        int high = 0;
        for (const auto& a : actions) {
            if (text(a, "category") != lane) continue;
            const SV t = text(a, "type"), k = text(a, "kind");
            int score = 0;
            if (k == "place") {
                const int distance = dist2(home, point(a));
                score = 5000 - std::min(distance, 4000);
                // Keep a compact base without clogging the yard and exits.
                if (distance < 9) score -= 1500;
            } else if (k == "resume") {
                score = 90;
            } else if (k == "produce") {
                if (lane == "building") {
                    const bool low = num(eco, "powerOutput") < num(eco, "powerDrain") + 20;
                    if (t == f.power && (count_build(t) == 0 || low)) score = 800;
                    else if (t == f.refinery && refs == 0) score = 780;
                    else if (t == f.barracks && !count_build(t)) score = 730;
                    else if (t == f.factory && factories < 1) score = 700;
                    else if (t == f.refinery && refs < 2 && credits >= 2400 && frame < 15000) score = 560;
                    else if ((t == f.radar || (f.radar == "GAAIRC" && t == "AMRADR")) && !count_build(t) &&
                             !count_build(f.radar) && !count_build("AMRADR") && credits >= 2400) score = 430;
                    else if (t == f.tech && !count_build(t) && credits >= 4300) score = 380;
                    else if (t == f.factory && factories < 3 && credits >= 5100) score = 325;
                    else if (t == f.depot && !count_build(t) && credits >= 4500) score = 250;
                } else if (lane == "vehicle") {
                    if (t == f.miner && refs && miners < std::min(5, refs + 1) && (miners < 1 || credits >= 2100)) score = 530;
                    else if (t == f.aa && air && count_type(own, t) * 2 < air + 2) score = 520;
                    else if (t == f.heavy && credits >= 2650 && count_type(own, t) < 6) score = 405;
                    else if (t == f.artillery && credits >= 1950 && count_type(own, f.tank) >= 4 && count_type(own, t) < 4) score = 395;
                    else if (t == f.tank) score = 385;
                    else if (t == f.aa) score = 100;
                    else if (t == f.mcv && !count_build(f.yard) && !count_type(own, t)) score = 900;
                } else if (lane == "infantry" && t == f.rifle && (credits > 2400 || !factories) && count_type(own, t) < 22) {
                    score = 150;
                }
            }
            if (score > high || (score == high && score > 0 && best && text(a, "id") < text(*best, "id"))) {
                best = &a; high = score;
            }
        }
        if (best) orders.offer(*best);
    }
}
}
#endif
