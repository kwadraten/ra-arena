#ifndef RA_SPARRING_OPENING_HPP
#define RA_SPARRING_OPENING_HPP

#include "ra_arms.hpp"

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

inline Point base_position(const Value& view, const Family& family) {
    for (SV type : {family.yard, family.factory, family.refinery})
        for (const auto& b : view["buildings"].array())
            if (text(b, "type") == type) return point(b);
    return rally(view);
}

// A legal MCV move can reach a tile even when its deployment footprint cannot.
// Rank the offered destinations by clearance for the next deployment attempt.
inline const Value* mcv_reposition(const Value& view, SV type) {
    std::unordered_map<SV, Point> starts;
    for (const auto& u : view["units"].array())
        if (text(u, "type") == type) starts.emplace(text(u, "id"), point(u));
    if (starts.empty()) return nullptr;
    std::unordered_set<int> open;
    for (const auto& tile : view["terrain"].array()) {
        const Point p = point(tile);
        const int kind = num(tile, "kind");
        if ((kind == 0 || kind == 1 || kind == 7) && text(tile, "object").empty() &&
            !text(tile, "overlay").starts_with("BRIDG")) open.insert(p.y * 512 + p.x);
    }
    const Value* best = nullptr;
    int high = -10000;
    const int tick = num(view, "tick");
    for (const auto& a : view["actions"].array()) {
        if (text(a, "kind") != "move") continue;
        const auto origin = starts.find(text(a, "unit"));
        if (origin == starts.end()) continue;
        const Point start = origin->second;
        const Point p = point(a);
        if (p.x < 1 || p.y < 1 || p.x > 509 || p.y > 509 || p == start) continue;
        int clearance = 0;
        for (int dy = -1; dy <= 2; ++dy) for (int dx = -1; dx <= 2; ++dx)
            clearance += open.contains((p.y + dy) * 512 + p.x + dx);
        const int score = 30 * clearance - dist2(start, p) / 4 + ((p.x * 5 + p.y * 3 + tick) & 7);
        if (score > high) { high = score; best = &a; }
    }
    return best;
}
}
#endif
