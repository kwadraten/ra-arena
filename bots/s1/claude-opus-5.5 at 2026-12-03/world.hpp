// world.hpp - persistent memory: map identification, explored terrain, enemy intel.
#pragma once

#include "core.hpp"

namespace rh {

// Building roles (faction generic).
enum BRole : int {
    B_OTHER = 0, B_CONYARD, B_POWER, B_REFINERY, B_BARRACKS, B_WARFACTORY, B_RADAR, B_DEPOT, B_TECH,
    B_DEFENSE, B_AIRPAD, B_SUPER, B_NAVAL, B_INDUSTRIAL, B_NUKEPOWER, B_WALL, B_COUNT
};

inline BRole brole(const std::string& t) {
    static const std::unordered_map<std::string, BRole> m = {
        {"NACNST", B_CONYARD}, {"GACNST", B_CONYARD}, {"YACNST", B_CONYARD},
        {"NAPOWR", B_POWER}, {"GAPOWR", B_POWER}, {"YAPOWR", B_POWER}, {"NANRCT", B_NUKEPOWER},
        {"NAREFN", B_REFINERY}, {"GAREFN", B_REFINERY}, {"YAREFN", B_REFINERY},
        {"NAHAND", B_BARRACKS}, {"GAPILE", B_BARRACKS}, {"YABRCK", B_BARRACKS},
        {"NAWEAP", B_WARFACTORY}, {"GAWEAP", B_WARFACTORY}, {"YAWEAP", B_WARFACTORY},
        {"NARADR", B_RADAR}, {"GAAIRC", B_RADAR}, {"AMRADR", B_RADAR}, {"NAPSIS", B_RADAR},
        {"NADEPT", B_DEPOT}, {"GADEPT", B_DEPOT},
        {"NATECH", B_TECH}, {"GATECH", B_TECH}, {"YATECH", B_TECH},
        {"NAINDP", B_INDUSTRIAL},
        {"NAMISL", B_SUPER}, {"NAIRON", B_SUPER}, {"GACSPH", B_SUPER}, {"GAWEAT", B_SUPER},
        {"YAPPET", B_SUPER}, {"YAGNTC", B_SUPER}, {"NACLON", B_OTHER}, {"GASPYSAT", B_OTHER},
        {"GAGAP", B_OTHER}, {"YAGRND", B_OTHER},
        {"NAYARD", B_NAVAL}, {"GAYARD", B_NAVAL}, {"YAYARD", B_NAVAL},
    };
    auto it = m.find(t);
    if (it != m.end()) return it->second;
    const auto* ti = types().get(t);
    if (ti) {
        if (ti->flags & gen::F_WALL) return B_WALL;
        if (ti->flags & gen::F_DEFENSE) return B_DEFENSE;
        if (ti->flags & gen::F_CONYARD) return B_CONYARD;
        if (ti->flags & gen::F_REFINERY) return B_REFINERY;
        if (ti->flags & gen::F_FACTORY_VEH) return B_WARFACTORY;
        if (ti->flags & gen::F_FACTORY_INF) return B_BARRACKS;
        if (ti->flags & gen::F_POWER) return B_POWER;
    }
    return B_OTHER;
}

// Combat value of an object (credits scaled by health).
inline double obj_value(const Obj& o) {
    return static_cast<double>(o.cost() > 0 ? o.cost() : 300) * std::max(5, o.hp) / 100.0;
}

// Approximate DPS (per frame) of attacker type vs target type, ground or air.
inline double dps_vs(const gen::TypeRow* a, const gen::TypeRow* t) {
    if (!a) return 0.5;
    if (!t) return a->gdps[5];
    bool air = (t->flags & gen::F_AIR) != 0;
    if (air) return a->adps;
    return a->gdps[t->armor < 11 ? t->armor : 0];
}

inline bool is_combat_unit(const Obj& o) {
    if (!o.ti) return o.has(C_ATTACK_MOVE) || o.has(C_ATTACK_MARCH);
    uint32_t f = o.ti->flags;
    if (f & (gen::F_HARVESTER | gen::F_MCV | gen::F_ENGINEER)) return false;
    double mx = 0;
    for (float d : o.ti->gdps) mx = std::max<double>(mx, d);
    mx = std::max<double>(mx, o.ti->adps);
    return mx > 0.05;
}

struct EnemyBuilding {
    std::string type;
    P p;            // origin
    P c;            // center
    long last_seen = 0;
    int hp = 100;
    const gen::TypeRow* ti = nullptr;
    std::string owner;
};

struct EnemyUnitMem {
    std::string type;
    P p;
    long last_seen = 0;
    int hp = 100;
    const gen::TypeRow* ti = nullptr;
    bool hidden = false;  // vanished into unexplored / non-visible ground (still alive)
};

struct World {
    // map identity
    int map_idx = -1;
    int my_start = -1;
    P my_start_pos{-1, -1};
    bool map_init = false;
    std::vector<P> cand_starts;          // other start positions
    std::vector<int> cand_status;        // 0 unknown, 1 empty, 2 enemy
    std::vector<long> cand_checked_tick;

    // terrain
    std::vector<uint8_t> land = std::vector<uint8_t>(512 * 512, L_UNKNOWN);
    std::vector<uint8_t> visible = std::vector<uint8_t>(512 * 512, 0);
    std::vector<uint8_t> obstacle = std::vector<uint8_t>(512 * 512, 0);
    std::vector<int> seen_tick = std::vector<int>(512 * 512, -1);
    // Ore is only reported in the per-step terrain samples (exploredTerrain shows the base
    // terrain), so keep the last sampled state per cell: 0 unknown, 1 ore, 2 no ore.
    std::vector<uint8_t> ore_state = std::vector<uint8_t>(512 * 512, 0);
    int minx = 511, miny = 511, maxx = 0, maxy = 0;  // explored bounds

    // intel
    std::map<int, EnemyBuilding> ebld;   // key: cell index of origin
    std::unordered_map<std::string, EnemyUnitMem> eunits;
    bool enemy_air_seen = false;
    int enemy_air_count = 0;
    double air_val_peak = 0;              // slowly decaying peak of visible enemy air value
    double army_val_peak = 0;              // slowly decaying peak of visible enemy ground army value
    long last_base_threat_tick = -1000;
    double seen_inf = 0, seen_veh = 0;   // decaying value of enemy infantry / vehicles in sight
    double seen_armor[11] = {0};         // decaying value of enemy ground units by armor class
    std::set<std::string> enemy_types_seen;

    void init_map(const View& v) {
        if (map_init) return;
        P mcv{-1, -1};
        for (const auto& u : v.units)
            if (u.ti && (u.ti->flags & gen::F_MCV)) { mcv = u.p; break; }
        if (mcv.x < 0) {
            for (const auto& b : v.buildings)
                if (b.ti && (b.ti->flags & gen::F_CONYARD)) { mcv = P{b.p.x + 1, b.p.y + 1}; break; }
        }
        if (mcv.x < 0 && !v.units.empty()) mcv = v.units[0].p;
        if (mcv.x < 0) return;
        map_init = true;
        my_start_pos = mcv;
        int best = 1 << 30;
        for (int m = 0; m < gen::kMapCount; ++m) {
            const auto& mi = gen::kMaps[m];
            for (int s = 0; s < mi.nstarts; ++s) {
                int dd = d2(mcv, P{mi.starts[s].x, mi.starts[s].y});
                if (dd < best) { best = dd; map_idx = m; my_start = s; }
            }
        }
        if (best > 9) { map_idx = -1; my_start = -1; }
        if (map_idx >= 0) {
            const auto& mi = gen::kMaps[map_idx];
            my_start_pos = P{mi.starts[my_start].x, mi.starts[my_start].y};
            for (int s = 0; s < mi.nstarts; ++s) {
                if (s == my_start) continue;
                cand_starts.push_back(P{mi.starts[s].x, mi.starts[s].y});
                cand_status.push_back(0);
                cand_checked_tick.push_back(-1);
            }
        }
    }

    void update_terrain(const View& v) {
        std::fill(visible.begin(), visible.end(), 0);
        for (const auto& row : v.explored) {
            if (row.y < 0 || row.y >= 512) continue;
            for (size_t i = 0; i < row.cells.size(); ++i) {
                int x = row.x + static_cast<int>(i);
                if (x < 0 || x >= 512) continue;
                auto c = ra_arena::decode_explored_cell(row.cells[i]);
                if (c.kind < 0) continue;
                int idx = cell_index(x, row.y);
                land[idx] = static_cast<uint8_t>(c.kind);
                if (c.visible) {
                    visible[idx] = 1;
                    seen_tick[idx] = static_cast<int>(v.tick);
                }
                minx = std::min(minx, x); maxx = std::max(maxx, x);
                miny = std::min(miny, row.y); maxy = std::max(maxy, row.y);
            }
        }
        for (const auto& [idx, s] : v.terrain) {
            ore_state[idx] = s.kind == L_ORE ? 1 : 2;
            land[idx] = s.kind;
            obstacle[idx] = s.blocked ? 1 : 0;
            visible[idx] = 1;
            seen_tick[idx] = static_cast<int>(v.tick);
        }
    }

    // Iso-map playable bounds ([Map] Size W and LocalSize lx,ly,lw,lh of the retail maps; the
    // projected coordinates sx=x-y+W-1, sy=x+y-W-1 must lie inside 2*LocalSize).
    bool on_map(P p, int margin = 2) const {
        struct B { int W, lx, ly, lw, lh; };
        static const B kB[] = {{70, 2, 7, 66, 47}, {77, 2, 5, 72, 72}, {65, 2, 4, 61, 57}, {90, 3, 5, 84, 90}};
        if (!in_grid(p.x, p.y)) return false;
        if (map_idx < 0 || map_idx >= 4) return explored(p);
        const B& b = kB[map_idx];
        int sx = p.x - p.y + b.W - 1, sy = p.x + p.y - b.W - 1;
        return sx >= 2 * b.lx + margin && sx <= 2 * (b.lx + b.lw) - 2 - margin && sy >= 2 * b.ly + margin &&
               sy <= 2 * (b.ly + b.lh) - 2 - margin;
    }
    bool ore_at(P p) const { return in_grid(p.x, p.y) && ore_state[cell_index(p.x, p.y)] == 1; }
    // Ore cells / sampled cells in a square around c.
    int ore_near(P c, int r, int* sampled = nullptr) const {
        int n = 0, k = 0;
        for (int y = c.y - r; y <= c.y + r; ++y)
            for (int x = c.x - r; x <= c.x + r; ++x) {
                if (!in_grid(x, y)) continue;
                uint8_t st = ore_state[cell_index(x, y)];
                if (st == 0) continue;
                ++k;
                if (st == 1) ++n;
            }
        if (sampled) *sampled = k;
        return n;
    }
    bool is_visible(P p) const { return in_grid(p.x, p.y) && visible[cell_index(p.x, p.y)]; }
    bool explored(P p) const { return in_grid(p.x, p.y) && land[cell_index(p.x, p.y)] != L_UNKNOWN; }
    bool passable_known(P p) const {
        if (!in_grid(p.x, p.y)) return false;
        int i = cell_index(p.x, p.y);
        return land[i] != L_UNKNOWN && land_passable(land[i]) && !obstacle[i];
    }

    void update_intel(const View& v) {
        long t = v.tick;
        // enemy buildings
        std::set<int> seen_keys;
        for (const auto& e : v.enemies) {
            if (e.ti) enemy_types_seen.insert(e.type);
            if (e.is_building()) {
                int key = cell_index(e.p.x, e.p.y);
                auto& b = ebld[key];
                b.type = e.type; b.p = e.p; b.c = e.center(); b.last_seen = t; b.hp = e.hp; b.ti = e.ti; b.owner = e.owner;
                seen_keys.insert(key);
            } else {
                auto& m = eunits[e.id];
                if (m.type != e.type) m = EnemyUnitMem{};
                m.type = e.type; m.p = e.p; m.last_seen = t; m.hp = e.hp; m.ti = e.ti;
                if (e.is_air()) enemy_air_seen = true;
            }
        }
        // drop buildings whose origin is visible but not seen
        for (auto it = ebld.begin(); it != ebld.end();) {
            if (!seen_keys.count(it->first) && (is_visible(it->second.p) || is_visible(it->second.c)))
                it = ebld.erase(it);
            else
                ++it;
        }
        // Unit memory. Enemy units standing on visible ground are always reported, so a unit
        // that vanishes in the open was destroyed; one that vanishes next to unexplored or
        // non-visible ground walked out of sight and is remembered (for army estimates).
        for (auto it = eunits.begin(); it != eunits.end();) {
            auto& m = it->second;
            if (m.last_seen == t) { m.hidden = false; ++it; continue; }
            if (!m.hidden) {
                bool cover = false;
                for (int dx = -3; dx <= 3 && !cover; ++dx)
                    for (int dy = -3; dy <= 3; ++dy)
                        if (!is_visible(P{m.p.x + dx, m.p.y + dy})) { cover = true; break; }
                if (!cover) { it = eunits.erase(it); continue; }
                m.hidden = true;
            }
            if (t - m.last_seen > 300) { it = eunits.erase(it); continue; }
            ++it;
        }
        int air = 0;
        double air_val = 0;
        for (const auto& e : v.enemies)
            if (e.is_air()) { ++air; air_val += e.ti ? e.ti->cost : 1000; }
        air_val_peak = std::max(air_val_peak * 0.997, air_val);
        double army_val = 0;
        for (const auto& e : v.enemies) {
            if (e.is_building() || e.is_air() || !e.ti) continue;
            if (e.ti->flags & (gen::F_HARVESTER | gen::F_MCV | gen::F_ENGINEER)) continue;
            if (is_combat_unit(e)) army_val += e.ti->cost * std::max(5, e.hp) / 100.0;
        }
        army_val_peak = std::max(army_val_peak * 0.9985, army_val);
        seen_inf *= 0.995; seen_veh *= 0.995;
        for (double& a : seen_armor) a *= 0.995;
        for (const auto& e : v.enemies) {
            if (!e.ti || e.is_building()) continue;
            if (e.ti->flags & (gen::F_HARVESTER | gen::F_MCV | gen::F_ENGINEER)) continue;
            if (e.ti->kind == 0) seen_inf += e.ti->cost * 0.02;
            else if (e.ti->kind == 1) seen_veh += e.ti->cost * 0.02;
            if (!e.is_air() && e.ti->armor < 11) seen_armor[e.ti->armor] += e.ti->cost * 0.02;
        }
        enemy_air_count = std::max(enemy_air_count * 9 / 10, air);
        // candidate start status
        for (size_t i = 0; i < cand_starts.size(); ++i) {
            P s = cand_starts[i];
            bool enemy_near = false;
            for (const auto& [k, b] : ebld)
                if (d2(b.c, s) <= 18 * 18) { enemy_near = true; break; }
            if (enemy_near) { cand_status[i] = 2; continue; }
            if (cand_status[i] == 2) {  // was enemy, now no known buildings
                cand_status[i] = is_visible(s) ? 1 : 2;
                continue;
            }
            if (is_visible(s) || is_visible(P{s.x + 2, s.y + 2})) {
                cand_status[i] = 1;
                cand_checked_tick[i] = t;
            }
        }
    }

    // Total value of enemy combat units remembered recently (rough army estimate). Units that
    // slipped into the shroud may well have died there, so their contribution fades out.
    double enemy_army_value(long t) const {
        double v = 0;
        for (const auto& [id, m] : eunits) {
            long age = t - m.last_seen;
            // Units that drop out of sight are often kills we did not witness; long memories
            // inflated the estimate until the army never felt strong enough to move.
            if (age > 150) continue;
            if (!m.ti) { v += 500 * std::max(0.12, 1.0 - age / 150.0); continue; }
            if (m.ti->flags & (gen::F_HARVESTER | gen::F_MCV | gen::F_ENGINEER)) continue;
            double w = m.hidden ? std::max(0.12, 1.0 - age / 150.0) : 1.0;
            v += m.ti->cost * std::max(5, m.hp) / 100.0 * w;
        }
        return v;
    }

    int confirmed_enemy_start() const {
        for (size_t i = 0; i < cand_starts.size(); ++i) if (cand_status[i] == 2) return static_cast<int>(i);
        return -1;
    }
};

}  // namespace rh
