// bot_logic.hpp -- RA Arena C++ bot core decision logic (Soviet / Iraq).
//
// The bot plays a straightforward but tightly managed Soviet game:
//   * walk the starting MCV to a known-good base location, deploy;
//   * power -> refinery -> barracks -> war factory -> economy;
//   * constant Rhino production with a harvester trickle;
//   * defend the base, then push a tank group at the enemy base.
//
// Everything here is deterministic and uses only the current BotView plus
// in-process memory.  Map knowledge (start waypoints, known base spots, ore
// fields) is compiled in via mapdata.hpp.
#pragma once

#include "ra_arena_bot.hpp"
#include "mapdata.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <limits>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace rhino {

using ra_arena::Value;

// ---------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------

inline bool ends_with(std::string_view s, std::string_view suf) {
    return s.size() >= suf.size() && s.substr(s.size() - suf.size()) == suf;
}
inline bool starts_with(std::string_view s, std::string_view pre) {
    return s.size() >= pre.size() && s.substr(0, pre.size()) == pre;
}
inline int iabs(int v) { return v < 0 ? -v : v; }
inline int dist2(int ax, int ay, int bx, int by) {
    const int dx = ax - bx, dy = ay - by;
    return dx * dx + dy * dy;
}
inline int dist(int ax, int ay, int bx, int by) {
    const int dx = ax - bx, dy = ay - by;
    return static_cast<int>(std::sqrt(static_cast<double>(dx * dx + dy * dy)) + 0.5);
}
inline int clampv(int v, int lo, int hi) { return v < lo ? lo : (v > hi ? hi : v); }

// --- type predicates (Soviet/Iraq, with tolerant suffix matching) ----------
inline bool is_mcv(std::string_view t) { return t == "SMCV" || t == "AMCV" || t == "PCV"; }
inline bool is_harvester(std::string_view t) { return t == "HARV" || t == "CMIN" || t == "SMIN"; }
inline bool is_power(std::string_view t) { return ends_with(t, "POWR"); }
inline bool is_refinery(std::string_view t) { return ends_with(t, "REFN"); }
inline bool is_barracks(std::string_view t) {
    return ends_with(t, "PILE") || ends_with(t, "HAND") || t == "YABRCK";
}
inline bool is_war_factory(std::string_view t) { return ends_with(t, "WEAP"); }
inline bool is_radar(std::string_view t) {
    return ends_with(t, "AIRC") || ends_with(t, "ADR") || t == "NAPSIS";
}
inline bool is_battle_lab(std::string_view t) { return ends_with(t, "TECH"); }
inline bool is_repair_depot(std::string_view t) { return ends_with(t, "DEPT"); }
inline bool is_defense(std::string_view t) {
    return t == "NALASR" || t == "NAFLAK" || t == "TESLA" || t == "GAPILL" ||
           t == "GAGCAN" || t == "ATESLA" || t == "YAGGUN" || t == "NASAM" ||
           t == "GASAM" || t == "YASAM" || t == "NABNKR";
}
inline bool is_yard(std::string_view t) {
    return t == "NACNST" || t == "GACNST" || t == "YACNST";
}
inline bool is_engineer(std::string_view t) { return ends_with(t, "ENGINEER"); }
inline bool is_aa_unit(std::string_view t) { return t == "HTK" || t == "FLAKT" || t == "SHK"; }
inline bool is_army_unit_type(std::string_view t) {
    if (is_mcv(t) || is_harvester(t)) return false;
    if (t == "ENGINEER" || t == "SPY") return false;
    return true;
}

// ---------------------------------------------------------------------------
// parsed observation
// ---------------------------------------------------------------------------

struct Obj {
    std::string id, category, type, mode, owner;
    int x = 0, y = 0;
    int health = 100;
    int cargo = -1;
    int occupants = -1;
    int capacity = -1;
    std::vector<std::string> caps;
    bool has_cap(std::string_view c) const {
        for (const auto& s : caps)
            if (s == c) return true;
        return false;
    }
    bool is_building() const { return category == "building"; }
};

struct Prod {
    std::string category, type, state;
    int progress = 0, queued = 0;
};

inline bool is_air(const Obj& o) {
    return o.category == "aircraft" || o.type == "JUMPJET" ||
           starts_with(o.type, "BEAG") || o.type == "ORCA" ||
           o.type == "ZEP" || o.type == "DISK";
}

struct Act {
    std::string id, kind, unit, type, category, target;
    int x = -1, y = -1;
    bool has_pos = false;
};

struct Obs {
    long long tick = -1;
    long long frame = 0;
    int max_orders = 1;
    int rally_x = 0, rally_y = 0;
    bool has_rally = false;
    bool has_eco = false;
    long long credits = 0, power_out = 0, power_drain = 0;
    std::vector<Obj> units, buildings, enemies, neutrals;
    std::vector<Prod> prod;
    std::vector<Act> acts;
};

inline Obj read_obj(const Value& o) {
    Obj r;
    r.id = std::string(o["id"].string());
    r.category = std::string(o["category"].string());
    r.type = std::string(o["type"].string());
    r.mode = std::string(o["mode"].string());
    r.owner = std::string(o["owner"].string());
    r.x = static_cast<int>(o["x"].integer(0));
    r.y = static_cast<int>(o["y"].integer(0));
    r.health = static_cast<int>(o["health"].integer(100));
    r.cargo = static_cast<int>(o["cargo"].integer(-1));
    r.occupants = static_cast<int>(o["occupants"].integer(-1));
    r.capacity = static_cast<int>(o["capacity"].integer(-1));
    for (const Value& c : o["capabilities"].array())
        r.caps.emplace_back(c.string());
    return r;
}

inline Obs parse_obs(const Value& view) {
    Obs s;
    s.tick = view["tick"].integer(-1);
    s.frame = view["frame"].integer(0);
    s.max_orders = static_cast<int>(view["maxOrdersPerStep"].integer(1));
    s.max_orders = clampv(s.max_orders, 1, 128);
    const Value& r = view["rally"];
    if (r.size() >= 2) {
        s.rally_x = static_cast<int>(r[0].integer(0));
        s.rally_y = static_cast<int>(r[1].integer(0));
        s.has_rally = true;
    }
    const Value& eco = view["economy"];
    if (!eco.is_null()) {
        s.has_eco = true;
        s.credits = eco["credits"].integer(0);
        s.power_out = eco["powerOutput"].integer(0);
        s.power_drain = eco["powerDrain"].integer(0);
    }
    for (const Value& o : view["units"].array()) s.units.push_back(read_obj(o));
    for (const Value& o : view["buildings"].array()) s.buildings.push_back(read_obj(o));
    for (const Value& o : view["enemies"].array()) s.enemies.push_back(read_obj(o));
    for (const Value& o : view["neutralBuildings"].array()) s.neutrals.push_back(read_obj(o));
    for (const Value& p : view["production"].array()) {
        Prod q;
        q.category = std::string(p["category"].string());
        q.type = std::string(p["type"].string());
        q.state = std::string(p["state"].string());
        q.progress = static_cast<int>(p["progress"].integer(0));
        q.queued = static_cast<int>(p["queued"].integer(0));
        s.prod.push_back(std::move(q));
    }
    for (const Value& a : view["actions"].array()) {
        Act c;
        c.id = std::string(a["id"].string());
        c.kind = std::string(a["kind"].string());
        c.unit = std::string(a["unit"].string());
        c.type = std::string(a["type"].string());
        c.category = std::string(a["category"].string());
        c.target = std::string(a["target"].string());
        if (a["x"].is_number()) {
            c.x = static_cast<int>(a["x"].integer(0));
            c.y = static_cast<int>(a["y"].integer(0));
            c.has_pos = true;
        }
        s.acts.push_back(std::move(c));
    }
    return s;
}

// ---------------------------------------------------------------------------
// persistent state
// ---------------------------------------------------------------------------

struct EnemySpot {
    int x = 0, y = 0;
    int last_seen = 0;
    std::string type;
};

struct UnitMem {
    int last_order = -999;
    int gx = -1, gy = -1;
    int goal_tick = -999;
    int last_x = -1, last_y = -1;
    int stuck = 0;
    std::string tgt;
    int tgt_tick = -999;
    int repair_tick = -999;
    bool harvest_ordered = false;
    int last_harvest = -999;
};

struct State {
    bool init = false;
    int last_tick = -1;
    const mapdata::MapDef* map = nullptr;
    int start_idx = -1;
    int spawn_x = -1, spawn_y = -1;
    int base_x = -1, base_y = -1;
    bool had_yard = false;

    // MCV relocation
    int mcv_gx = -1, mcv_gy = -1;
    int mcv_last_march = -999;
    int mcv_arrive_tick = -1;
    int deploy_issued = -999;
    int mcv_last_x = -1, mcv_last_y = -1;
    int mcv_stuck = 0;
    bool mcv_table_target = false;

    // enemy memory
    std::vector<EnemySpot> enemy_structs;
    std::vector<EnemySpot> enemy_units;
    std::vector<int> start_order;   // candidate enemy starts by distance
    int scout_next = 0;
    int last_enemy_tick = -1;
    std::string enemy_country;

    // unit memory
    std::unordered_map<std::string, UnitMem> um;

    // ore memory
    std::vector<mapdata::Pt> ore;
    int ore_last_scan = -999;

    // macro
    int push_started = -1;
    bool ever_pushed = false;
    std::vector<std::string> guards;
    std::unordered_set<std::string> rally_set;
    int last_push_order = -999;
    int push_goal_idx = 0;
    int push_rot_tick = -999;
    int scout_unit_last = -999;
    long long last_credits = -1;
    long long start_credits = 10000;
    int harvest_short = 0;

    // stats
    int peak_army = 0;
};

inline State& state() {
    static State s;
    return s;
}

// ---------------------------------------------------------------------------
// order book
// ---------------------------------------------------------------------------

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used_actor;
    std::unordered_set<std::string> used_lane;
    int cap = 128;

    bool actor_free(const std::string& actor) const {
        return actor.empty() || !used_actor.count(actor);
    }
    bool lane_free(const std::string& lane) const {
        return lane.empty() || !used_lane.count(lane);
    }
    bool add(const Act& a, const std::string& lane = {}) {
        if (static_cast<int>(orders.size()) >= cap) return false;
        if (!actor_free(a.unit)) return false;
        if (!lane_free(lane)) return false;
        if (a.id.empty() || a.id == "wait") return false;
        for (const auto& o : orders)
            if (o == a.id) return false;
        orders.push_back(a.id);
        if (!a.unit.empty()) used_actor.insert(a.unit);
        if (!lane.empty()) used_lane.insert(lane);
        return true;
    }
    bool add_raw(const std::string& raw, const std::string& actor,
                 const std::string& lane = {}) {
        if (static_cast<int>(orders.size()) >= cap) return false;
        if (!actor_free(actor)) return false;
        if (!lane_free(lane)) return false;
        for (const auto& o : orders)
            if (o == raw) return false;
        orders.push_back(raw);
        if (!actor.empty()) used_actor.insert(actor);
        if (!lane.empty()) used_lane.insert(lane);
        return true;
    }
};

// ---------------------------------------------------------------------------
// lookup helpers
// ---------------------------------------------------------------------------

inline const Act* find_kind(const Obs& s, std::string_view kind) {
    for (const Act& a : s.acts)
        if (a.kind == kind) return &a;
    return nullptr;
}
inline const Act* find_produce(const Obs& s, std::string_view cat, std::string_view type) {
    for (const Act& a : s.acts)
        if (a.kind == "produce" && a.category == cat && a.type == type) return &a;
    return nullptr;
}
inline bool has_produce(const Obs& s, std::string_view cat, std::string_view type) {
    return find_produce(s, cat, type) != nullptr;
}
inline const Act* find_produce_ending(const Obs& s, std::string_view cat,
                                      std::string_view suffix) {
    for (const Act& a : s.acts)
        if (a.kind == "produce" && a.category == cat && ends_with(a.type, suffix))
            return &a;
    return nullptr;
}
inline bool lane_busy(const Obs& s, std::string_view category) {
    for (const Prod& p : s.prod)
        if (p.category == category &&
            (p.state == "building" || p.state == "ready" ||
             p.state == "queued" || p.state == "paused"))
            return true;
    return false;
}

inline const Prod* prod_of(const Obs& s, std::string_view type) {
    for (const Prod& p : s.prod)
        if (p.type == type) return &p;
    return nullptr;
}
inline bool prod_active(const Obs& s, std::string_view type) {
    const Prod* p = prod_of(s, type);
    return p && (p->state == "building" || p->state == "ready" ||
                 p->state == "queued" || p->state == "paused");
}
inline int count_buildings(const Obs& s, bool (*pred)(std::string_view)) {
    int n = 0;
    for (const Obj& b : s.buildings)
        if (pred(b.type)) ++n;
    return n;
}
inline int count_units(const Obs& s, bool (*pred)(std::string_view)) {
    int n = 0;
    for (const Obj& u : s.units)
        if (pred(u.type)) ++n;
    return n;
}
inline bool any_building(const Obs& s, bool (*pred)(std::string_view)) {
    return count_buildings(s, pred) > 0;
}
inline bool is_enemy_at(const Obs& s, int x, int y, int r) {
    for (const Obj& e : s.enemies)
        if (dist2(e.x, e.y, x, y) <= r * r) return true;
    return false;
}

// ---------------------------------------------------------------------------
// decision
// ---------------------------------------------------------------------------

struct Decision {
    std::vector<std::string> orders;
    std::vector<std::string> log;
};

Decision decide(const Value& view);

namespace impl {

inline void add_mem(State& st, const Obs& s) {
    for (const Obj& u : s.units) {
        auto it = st.um.find(u.id);
        if (it == st.um.end()) {
            UnitMem m;
            m.last_x = u.x;
            m.last_y = u.y;
            st.um.emplace(u.id, m);
        }
    }
}

inline void remember_enemies(State& st, const Obs& s) {
    for (const Obj& e : s.enemies) {
        if (e.is_building()) {
            bool merged = false;
            for (EnemySpot& spot : st.enemy_structs) {
                if (dist(spot.x, spot.y, e.x, e.y) <= 6) {
                    spot.x = e.x; spot.y = e.y;
                    spot.last_seen = static_cast<int>(s.tick);
                    spot.type = e.type;
                    merged = true;
                    break;
                }
            }
            if (!merged) {
                st.enemy_structs.push_back(
                    {e.x, e.y, static_cast<int>(s.tick), e.type});
                if (st.enemy_structs.size() > 80) st.enemy_structs.erase(st.enemy_structs.begin());
            }
        } else {
            bool merged = false;
            for (EnemySpot& spot : st.enemy_units) {
                if (dist(spot.x, spot.y, e.x, e.y) <= 2 &&
                    (spot.type == e.type || spot.type.empty())) {
                    spot.x = e.x; spot.y = e.y;
                    spot.last_seen = static_cast<int>(s.tick);
                    spot.type = e.type;
                    merged = true;
                    break;
                }
            }
            if (!merged)
                st.enemy_units.push_back({e.x, e.y, static_cast<int>(s.tick), e.type});
        }
    }
    const int now = static_cast<int>(s.tick);
    st.enemy_units.erase(
        std::remove_if(st.enemy_units.begin(), st.enemy_units.end(),
                       [&](const EnemySpot& e) { return now - e.last_seen > 1200; }),
        st.enemy_units.end());
    if (st.enemy_units.size() > 100) st.enemy_units.resize(100);
    if (st.enemy_structs.size() > 80) st.enemy_structs.resize(80);
    if (!s.enemies.empty()) st.last_enemy_tick = now;
}

// Placement scoring.  `want` biases the cell choice:
//   0 = compact base, 1 = towards ore, 2 = towards enemy, 3 = away from enemy.
inline const Act* choose_place(const Obs& s, State& st, int want) {
    const Act* best = nullptr;
    int best_score = std::numeric_limits<int>::max();
    int cx = 0, cy = 0, n = 0;
    for (const Obj& b : s.buildings) { cx += b.x; cy += b.y; ++n; }
    if (n) { cx /= n; cy /= n; }
    else { cx = st.base_x; cy = st.base_y; }

    int tx = cx, ty = cy;
    if (want == 1 && !st.ore.empty()) {
        int bd = 1 << 30;
        for (const auto& o : st.ore) {
            int d = dist(o.x, o.y, st.base_x, st.base_y);
            if (d < bd) { bd = d; tx = o.x; ty = o.y; }
        }
    } else if (want == 2) {
        // towards the most likely enemy start
        int bd = 1 << 30;
        for (int i = 0; i < st.start_order.size(); ++i) {
            const int idx = st.start_order[i];
            if (!st.map || idx < 0 || idx >= st.map->nstarts) continue;
            int d = dist(st.map->starts[idx].x, st.map->starts[idx].y, st.base_x, st.base_y);
            if (d < bd) { bd = d; tx = st.map->starts[idx].x; ty = st.map->starts[idx].y; }
        }
    } else if (want == 3) {
        int bx = st.base_x, by = st.base_y;
        tx = bx + (bx - cx);
        ty = by + (by - cy);
    }

    for (const Act& a : s.acts) {
        if (a.kind != "place" || !a.has_pos) continue;
        int d_center = dist(a.x, a.y, cx, cy);
        int d_goal = dist(a.x, a.y, tx, ty);
        int score = 0;
        if (want == 1) score = d_goal * 2 + d_center;
        else if (want == 2) score = d_goal + d_center;
        else if (want == 3) score = d_goal + d_center * 2;
        else score = d_center;
        if (want == 3) {
            // production building: count occupied cells around the candidate
            int blocked = 0;
            for (const Obj& b : s.buildings) {
                const int bx = iabs(a.x - b.x), by = iabs(a.y - b.y);
                if ((bx > by ? bx : by) <= 4) ++blocked;
            }
            score += blocked * 300;
        }
        // Keep factory/refinery exits clear: never box production buildings
        // in with adjacent structures (units otherwise pile up at the exit).
        for (const Obj& b : s.buildings) {
            const int dx = iabs(a.x - b.x), dy = iabs(a.y - b.y);
            const int cheb = dx > dy ? dx : dy;
            if (is_war_factory(b.type)) {
                if (cheb <= 3) score += 1200;
                else if (cheb <= 4) score += 150;
            } else if (is_refinery(b.type) || is_yard(b.type)) {
                if (cheb <= 2) score += 500;
                else if (cheb <= 3) score += 60;
            } else if (cheb <= 1) {
                score += 40;
            }
        }
        if (score < best_score) { best_score = score; best = &a; }
    }
    return best;
}

// Approximate build costs (credits) for affordability checks.
inline int build_cost(std::string_view t) {
    if (t == "NAPOWR") return 600;
    if (t == "NAREFN") return 2000;
    if (t == "NAHAND") return 500;
    if (t == "NAWEAP") return 2000;
    if (t == "NARADR") return 1000;
    if (t == "NATECH") return 2000;
    if (t == "NADEPT") return 800;
    if (t == "NAFLAK") return 600;
    if (t == "NALASR") return 600;
    if (t == "TESLA") return 1500;
    if (t == "NANRCT") return 5000;
    if (t == "NAIRON") return 2500;
    return 1000;
}
inline int unit_cost(std::string_view t) {
    if (t == "SMCV") return 2000;
    if (t == "HARV") return 1400;
    if (t == "HTNK") return 900;
    if (t == "HTK") return 500;
    if (t == "APOC") return 1750;
    if (t == "V3") return 1250;
    if (t == "E2") return 100;
    if (t == "DOG") return 200;
    if (t == "FLAKT") return 300;
    if (t == "SHK") return 500;
    if (t == "DESO") return 600;
    if (t == "ENGINEER") return 500;
    return 500;
}

// Rough estimate of credits already committed to in-flight production.
inline long long committed_credits(const Obs& s) {
    long long sum = 0;
    for (const Prod& p : s.prod) {
        int cost = p.category == "building" ? build_cost(p.type) : unit_cost(p.type);
        int pct = clampv(p.progress, 0, 100);
        sum += static_cast<long long>(cost) * (100 - pct) / 100;
        sum += static_cast<long long>(cost) * p.queued;
    }
    return sum;
}

inline std::string choose_building(const Obs& s, State& st, long long wallet) {
    const int power = count_buildings(s, is_power);
    const int refn = count_buildings(s, is_refinery);
    const int barr = count_buildings(s, is_barracks);
    const int weap = count_buildings(s, is_war_factory);
    const int radar = count_buildings(s, is_radar);
    const bool low_power = s.has_eco && s.power_out < s.power_drain + 20;
    const int tick = static_cast<int>(s.tick);
    int tanks = 0;
    for (const Obj& u : s.units)
        if (u.category == "vehicle" && !is_harvester(u.type) && !is_mcv(u.type)) ++tanks;

    auto can = [&](const char* type) {
        return !prod_active(s, type) && has_produce(s, "building", type) &&
               wallet >= build_cost(type) + 350;
    };

    if (low_power && can("NAPOWR")) return "NAPOWR";
    const bool low_cred = st.start_credits <= 6000;
    if (refn == 0 && can("NAREFN")) return "NAREFN";
    if (!low_cred && barr == 0 && can("NAHAND")) return "NAHAND";
    if (weap == 0 && can("NAWEAP")) return "NAWEAP";
    if (low_cred && barr == 0 && can("NAHAND")) return "NAHAND";
    if (power < 2 && can("NAPOWR") && tick < 1500) return "NAPOWR";
    if (refn >= 1 && refn < 2 && can("NAREFN") &&
        tanks >= (low_cred ? 5 : 2) && wallet > 2600)
        return "NAREFN";
    if (weap < 2 && can("NAWEAP") && tanks >= 6 && wallet > 3800) return "NAWEAP";
    if (tick > 1000 && refn < 3 && can("NAREFN") && wallet > 4200) return "NAREFN";
    if (tick > 4000 && radar == 0 && can("NARADR") && wallet > 3200)
        return "NARADR";
    if (tick > 2200 && refn < 4 && can("NAREFN") && wallet > 5000) return "NAREFN";
    if (power < 3 && can("NAPOWR") && s.has_eco && s.power_out < s.power_drain + 40)
        return "NAPOWR";
    return {};
}

// Pick the nearest visible enemy unit/building to a point.
inline const Obj* nearest_enemy(const Obs& s, int x, int y, int maxr, bool units_only) {
    const Obj* best = nullptr;
    int bd = maxr < 0 ? std::numeric_limits<int>::max() : maxr * maxr;
    for (const Obj& e : s.enemies) {
        if (units_only && e.is_building()) continue;
        int d = dist2(e.x, e.y, x, y);
        if (d < bd) { bd = d; best = &e; }
    }
    return best;
}

inline int army_count(const Obs& s) {
    int n = 0;
    for (const Obj& u : s.units)
        if (is_army_unit_type(u.type)) ++n;
    return n;
}

inline int tank_count(const Obs& s) {
    int n = 0;
    for (const Obj& u : s.units)
        if (u.category == "vehicle" && !is_harvester(u.type) && !is_mcv(u.type)) ++n;
    return n;
}

inline int infantry_count(const Obs& s) {
    int n = 0;
    for (const Obj& u : s.units)
        if (u.category == "infantry") ++n;
    return n;
}

inline bool time_to_push(State& st, const Obs& s) {
    const int tanks = tank_count(s);
    if (st.push_started >= 0) {
        // Regroup when the push has been reduced to a token force.
        if (tanks < 4) {
            st.push_started = -1;
            st.push_rot_tick = static_cast<int>(s.tick);
            return false;
        }
        return true;
    }
    int threshold = 12;
    if (s.tick > 5000) threshold = 10;
    if (s.tick > 9000) threshold = 8;
    if (st.ever_pushed) threshold = 6;
    if (tanks >= threshold) {
        st.push_started = static_cast<int>(s.tick);
        st.ever_pushed = true;
        return true;
    }
    return false;
}

inline void order_move_toward(OrderBook& book, const Obs& s, State& st,
                              const Obj& u, int gx, int gy, bool attack_ok) {
    UnitMem& m = st.um[u.id];
    const int now = static_cast<int>(s.tick);
    // Keep an existing move order; only re-issue when it is stale or we are
    // not making progress (re-issuing every step causes stutter).
    if (m.gx == gx && m.gy == gy && now - m.goal_tick < 40 && m.stuck < 2)
        return;
    // Prefer a candidate that moves us closer to the goal.
    const Act* best = nullptr;
    int bd = 1 << 30;
    for (const Act& a : s.acts) {
        if (a.unit != u.id || !a.has_pos) continue;
        if (a.kind != "move" && a.kind != "attack_move") continue;
        if (!attack_ok && a.kind == "attack_move") continue;
        int d = dist(a.x, a.y, gx, gy);
        if (d < bd) { bd = d; best = &a; }
    }
    if (best) {
        if (book.add(*best)) {
            m.last_order = now;
            m.goal_tick = now;
            m.gx = gx; m.gy = gy;
        }
    }
}

inline bool order_attack(OrderBook& book, const Obs& s, State& st,
                         const Obj& u, const Obj& e) {
    UnitMem& m = st.um[u.id];
    const int now = static_cast<int>(s.tick);
    // Re-issue often: target aliases are per-step, and a standing attack
    // order may have completed while the target lives on.  Only skip repeats
    // when the unit is visibly moving (the order is clearly working).
    if (m.tgt == e.id && now - m.tgt_tick < 60 && m.stuck == 0) return true;
    for (const Act& a : s.acts) {
        if (a.kind == "attack" && a.unit == u.id && a.target == e.id) {
            if (book.add(a)) {
                m.last_order = now;
                m.tgt = e.id;
                m.tgt_tick = now;
                m.gx = e.x; m.gy = e.y;
            }
            return true;
        }
    }
    return false;
}

// Issue a strategic (engine-side) march every so often; used for long
// distances where the local candidate grid is too small.
inline void order_strategic(OrderBook& book, const Obs& s, State& st,
                            const Obj& u, int gx, int gy, bool attack) {
    UnitMem& m = st.um[u.id];
    const int now = static_cast<int>(s.tick);
    if (now - m.last_order < 35 && m.gx == gx && m.gy == gy) return;
    const char* kind = nullptr;
    if (attack && u.has_cap("attack_march")) kind = "attack_march";
    else if (u.has_cap("march")) kind = "march";
    if (!kind) return;
    char raw[160];
    std::snprintf(raw, sizeof(raw), "r:%d:%s:%s:%d:%d", now, kind, u.id.c_str(), gx, gy);
    if (book.add_raw(raw, u.id)) {
        m.last_order = now;
        m.gx = gx; m.gy = gy;
    }
}

// Move to engage a target cell/object, routing around terrain with a
// strategic march when the target is far or the unit is not making progress.
inline void engage(OrderBook& book, const Obs& s, State& st, const Obj& u,
                   int tx, int ty, const std::string& tid, bool attack_ok) {
    const UnitMem& m = st.um[u.id];
    // A standing attack order usually does the right thing.
    if (attack_ok && !tid.empty()) {
        for (const Act& a : s.acts) {
            if (a.kind == "attack" && a.unit == u.id && a.target == tid) {
                if (book.add(a)) return;
            }
        }
    }
    // Stuck for a while?  Route with the engine's strategic march.
    if (m.stuck >= 6) {
        order_strategic(book, s, st, u, tx, ty, attack_ok);
        if (book.used_actor.count(u.id)) return;
    }
    order_move_toward(book, s, st, u, tx, ty, attack_ok);
}


struct WarTarget {
    int x = -1, y = -1;
    bool valid() const { return x >= 0; }
};

inline int building_priority(std::string_view t) {
    if (is_war_factory(t)) return 100;
    if (t == "NACNST" || t == "GACNST" || t == "YACNST") return 95;
    if (is_refinery(t)) return 70;
    if (is_barracks(t)) return 55;
    if (is_defense(t)) return 50;
    if (is_power(t)) return 40;
    if (is_radar(t)) return 35;
    if (is_battle_lab(t)) return 45;
    return 10;
}

inline WarTarget choose_war_target(const Obs& s, State& st) {
    WarTarget t;
    // 1. Enemy near home: intercept.
    if (st.base_x >= 0) {
        const Obj* e = nearest_enemy(s, st.base_x, st.base_y, 45, false);
        if (e) { t.x = e->x; t.y = e->y; return t; }
    }
    // 2. Enemy structures we remember.
    int bd = 1 << 30;
    for (const EnemySpot& e : st.enemy_structs) {
        int d = st.base_x >= 0 ? dist(e.x, e.y, st.base_x, st.base_y) : 0;
        if (d < bd) { bd = d; t.x = e.x; t.y = e.y; }
    }
    if (t.valid()) return t;
    // 3. Enemy start waypoints.  While pushing, rotate through them so a push
    //    into an empty start eventually reaches the real base.
    if (st.map && !st.start_order.empty()) {
        const int n = static_cast<int>(st.start_order.size());
        int pos = st.push_goal_idx % n;
        if (st.push_started >= 0) {
            const int now = static_cast<int>(s.tick);
            if (now - st.push_rot_tick > 420 && st.last_enemy_tick < now - 200) {
                st.push_goal_idx = (pos + 1) % n;
                st.push_rot_tick = now;
                pos = st.push_goal_idx;
            }
        }
        const int idx = st.start_order[pos];
        if (idx >= 0 && idx < st.map->nstarts) {
            t.x = st.map->starts[idx].x;
            t.y = st.map->starts[idx].y;
            return t;
        }
    }
    return t;
}

}  // namespace impl

// ---------------------------------------------------------------------------
// main decision
// ---------------------------------------------------------------------------

inline Decision decide(const Value& view) {
    Obs s = parse_obs(view);
    State& st = state();
    Decision out;
    OrderBook book;
    book.cap = s.max_orders;

    const int now = static_cast<int>(s.tick);
    bool has_yard = any_building(s, is_yard);
    if (st.last_tick < 0) {
        st.init = true;
        st.base_x = st.base_y = -1;
        st.start_credits = s.credits;
    }
    if (has_yard) st.had_yard = true;

    // Identify the map and start from the initial MCV/yard position.
    if (!st.map) {
        int mx = -1, my = -1;
        for (const Obj& b : s.buildings)
            if (is_yard(b.type)) { mx = b.x; my = b.y; break; }
        if (mx < 0)
            for (const Obj& u : s.units)
                if (is_mcv(u.type)) { mx = u.x; my = u.y; break; }
        if (mx >= 0) {
            st.map = mapdata::identify(mx, my);
            if (st.map) {
                st.start_idx = mapdata::start_index(st.map, mx, my);
                st.spawn_x = mx; st.spawn_y = my;
                // candidate enemy starts, nearest first
                std::vector<int> idx;
                for (int i = 0; i < st.map->nstarts; ++i)
                    if (i != st.start_idx) idx.push_back(i);
                std::sort(idx.begin(), idx.end(), [&](int a, int b) {
                    return dist2(st.map->starts[a].x, st.map->starts[a].y, mx, my) <
                           dist2(st.map->starts[b].x, st.map->starts[b].y, mx, my);
                });
                st.start_order = idx;
                // ore centres from static map data
                for (int i = 0; i < st.map->nore; ++i)
                    st.ore.push_back(st.map->ore[i]);
            }
        }
    }
    if (has_yard) {
        for (const Obj& b : s.buildings)
            if (is_yard(b.type)) { st.base_x = b.x; st.base_y = b.y; }
    } else if (st.base_x < 0) {
        for (const Obj& u : s.units)
            if (is_mcv(u.type)) { st.base_x = u.x; st.base_y = u.y; }
    }
    if (st.spawn_x < 0 && st.base_x >= 0) {
        st.spawn_x = st.base_x;
        st.spawn_y = st.base_y;
        if (!st.map) {
            st.map = mapdata::identify(st.base_x, st.base_y);
            if (st.map) {
                st.start_idx = mapdata::start_index(st.map, st.base_x, st.base_y);
                for (int i = 0; i < st.map->nstarts; ++i)
                    if (i != st.start_idx) st.start_order.push_back(i);
                std::sort(st.start_order.begin(), st.start_order.end(), [&](int a, int b) {
                    return dist2(st.map->starts[a].x, st.map->starts[a].y, st.base_x, st.base_y) <
                           dist2(st.map->starts[b].x, st.map->starts[b].y, st.base_x, st.base_y);
                });
                for (int i = 0; i < st.map->nore; ++i) st.ore.push_back(st.map->ore[i]);
            }
        }
    }

    impl::add_mem(st, s);
    impl::remember_enemies(st, s);
    // Read the opposing country from the public player roster.
    if (st.enemy_country.empty()) {
        const Value& players = view["players"];
        for (const Value& pl : players.array()) {
            if (pl["own"].boolean(false)) continue;
            const std::string_view c = pl["country"].string();
            if (!c.empty()) st.enemy_country = std::string(c);
        }
    }

    const int harvesters = count_units(s, is_harvester);
    const int refn = count_buildings(s, is_refinery);
    const int army = impl::army_count(s);
    st.peak_army = std::max(st.peak_army, army);

    // -----------------------------------------------------------------
    // 1. opening: deploy or walk the MCV to a known base location
    // -----------------------------------------------------------------
    if (!has_yard && !st.had_yard) {
        const Obj* mcv = nullptr;
        for (const Obj& u : s.units)
            if (is_mcv(u.type)) { mcv = &u; break; }
        if (mcv) {
            // choose target
            bool table_target = false;
            if (st.mcv_gx < 0) {
                int tx = -1, ty = -1;
                if (st.map && st.start_idx >= 0 && st.start_idx < st.map->nstarts) {
                    const mapdata::Pt& dp = st.map->deploy[st.start_idx];
                    if (dp.x > 0 && dp.y > 0) { tx = dp.x; ty = dp.y; table_target = true; }
                }
                if (tx < 0 && st.map) {
                    // fallback: aim at the centroid of all start waypoints
                    int ax = 0, ay = 0;
                    for (int i = 0; i < st.map->nstarts; ++i) {
                        ax += st.map->starts[i].x;
                        ay += st.map->starts[i].y;
                    }
                    tx = ax / st.map->nstarts;
                    ty = ay / st.map->nstarts;
                }
                if (tx < 0) { tx = mcv->x; ty = mcv->y; }
                st.mcv_gx = tx; st.mcv_gy = ty;
                st.mcv_table_target = table_target;
            }
            const int d = dist(mcv->x, mcv->y, st.mcv_gx, st.mcv_gy);
            const Act* dep = find_kind(s, "deploy");
            const bool deploy_now = dep && (!st.mcv_table_target || d <= 2 ||
                                            (st.mcv_arrive_tick >= 0 && now - st.mcv_arrive_tick > 30));
            if (st.deploy_issued >= 0 && now - st.deploy_issued < 45) {
                // MCV is deploying; do not disturb it.
            } else if (deploy_now) {
                if (book.add(*dep, "deploy")) st.deploy_issued = now;
            } else if (!dep) {
                if (d <= 2) {
                    // arrived but cannot deploy: try local moves to find room
                    if (st.mcv_arrive_tick < 0) st.mcv_arrive_tick = now;
                    const Act* best = nullptr;
                    for (const Act& a : s.acts)
                        if (a.kind == "move" && a.unit == mcv->id && a.has_pos) { best = &a; break; }
                    if (best) book.add(*best);
                    else if (now - st.mcv_last_march > 25) {
                        // nudge target
                        st.mcv_gx += 3;
                        st.mcv_gy -= 2;
                        st.mcv_last_march = now;
                        char raw[160];
                        std::snprintf(raw, sizeof(raw), "r:%d:march:%s:%d:%d",
                                      now, mcv->id.c_str(),
                                      clampv(st.mcv_gx, 1, 510), clampv(st.mcv_gy, 1, 510));
                        book.add_raw(raw, mcv->id);
                    }
                } else {
                    st.mcv_arrive_tick = -1;
                    if (now - st.mcv_last_march > 25) {
                        char raw[160];
                        std::snprintf(raw, sizeof(raw), "r:%d:march:%s:%d:%d",
                                      now, mcv->id.c_str(), st.mcv_gx, st.mcv_gy);
                        if (book.add_raw(raw, mcv->id)) st.mcv_last_march = now;
                    }
                }
            } else {
                // deploy offered but we are still travelling; keep walking
                if (now - st.mcv_last_march > 25 && now - st.deploy_issued > 45) {
                    char raw[160];
                    std::snprintf(raw, sizeof(raw), "r:%d:march:%s:%d:%d",
                                  now, mcv->id.c_str(), st.mcv_gx, st.mcv_gy);
                    if (book.add_raw(raw, mcv->id)) st.mcv_last_march = now;
                }
            }
        }
    }

    // Emergency replacement yard: if the construction yard is gone but a
    // stashed MCV survives, deploy it immediately.
    if (!has_yard && st.had_yard) {
        if (const Act* dep = find_kind(s, "deploy")) {
            book.add(*dep, "deploy");
        } else {
            const Obj* mcv = nullptr;
            for (const Obj& u : s.units)
                if (is_mcv(u.type)) { mcv = &u; break; }
            if (mcv && book.actor_free(mcv->id)) {
                // Walk to a spot near the old base and retry.
                impl::order_move_toward(book, s, st, *mcv, st.base_x, st.base_y, false);
            }
        }
    }
    // Keep a spare MCV safely behind the base while the yard is alive.
    if (has_yard) {
        for (const Obj& u : s.units) {
            if (!is_mcv(u.type) || !book.actor_free(u.id)) continue;
            int hx = st.base_x, hy = st.base_y;
            if (st.map && !st.start_order.empty()) {
                const int si = st.start_order.front();
                if (si >= 0 && si < st.map->nstarts) {
                    int dx = hx - st.map->starts[si].x;
                    int dy = hy - st.map->starts[si].y;
                    int len = std::max(1, iabs(dx) + iabs(dy));
                    hx = st.base_x + dx * 4 / len;
                    hy = st.base_y + dy * 4 / len;
                }
            }
            if (dist(u.x, u.y, hx, hy) > 4)
                impl::order_move_toward(book, s, st, u, hx, hy, false);
        }
    }

    // Rally production buildings to a staging cell in front of the base:
    // without a rally point, freshly produced vehicles can pile up at the
    // factory exit.
    if (has_yard) {
        int rx = st.base_x, ry = st.base_y + 3;
        if (st.map && !st.start_order.empty()) {
            const int si = st.start_order.front();
            if (si >= 0 && si < st.map->nstarts) {
                int dx = st.map->starts[si].x - st.base_x;
                int dy = st.map->starts[si].y - st.base_y;
                int len = std::max(1, iabs(dx) + iabs(dy));
                rx = st.base_x + dx * 4 / len;
                ry = st.base_y + dy * 4 / len;
            }
        }
        for (const Obj& b : s.buildings) {
            if (!(is_war_factory(b.type) || is_barracks(b.type))) continue;
            if (!b.has_cap("set_rally")) continue;
            if (st.rally_set.count(b.id)) continue;
            char raw[160];
            std::snprintf(raw, sizeof(raw), "r:%d:set_rally:%s:%d:%d",
                          now, b.id.c_str(), clampv(rx, 1, 510), clampv(ry, 1, 510));
            if (book.add_raw(raw, b.id)) st.rally_set.insert(b.id);
        }
    }

    // -----------------------------------------------------------------
    // 2. place one ready building
    // -----------------------------------------------------------------
    {
        // Bias placement by the first ready building type.
        std::string ready_type;
        for (const Prod& p : s.prod)
            if (p.state == "ready") { ready_type = p.type; break; }
        int want = 0;
        if (is_refinery(ready_type)) want = 1;
        else if (is_war_factory(ready_type)) want = 3;
        else if (is_defense(ready_type)) want = 2;
        const Act* p = impl::choose_place(s, st, want);
        if (p) book.add(*p, "place");
    }

    // -----------------------------------------------------------------
    // 3. production (both lanes share a conservative cash wallet)
    // -----------------------------------------------------------------
    long long wallet = s.credits - impl::committed_credits(s);
    if (wallet < 0) wallet = 0;
    // Reserve cash for the next macro structure so continuous tank spending
    // cannot starve the build order.
    long long reserve = 300;
    {
        const int rf = count_buildings(s, is_refinery);
        const int wf = count_buildings(s, is_war_factory);
        const int tnk = impl::tank_count(s);
        const bool bld_busy = lane_busy(s, "building") || lane_busy(s, "defense");
        if (wf == 0) reserve = 600;
        else if (bld_busy) reserve = 300;
        else if (rf < 2 && tnk >= (st.start_credits <= 6000 ? 5 : 2))
            reserve = 2300;
        else reserve = 300;
    }
    const bool defend_now = [&] {
        if (st.base_x < 0) return false;
        for (const Obj& e : s.enemies) {
            if (e.is_building()) continue;
            if (dist(e.x, e.y, st.base_x, st.base_y) < 40) return true;
        }
        return false;
    }();

    if (book.lane_free("building")) {
        std::string want = impl::choose_building(s, st, wallet);
        if (!want.empty()) {
            if (const Act* a = find_produce(s, "building", want)) {
                if (book.add(*a, "building")) wallet -= impl::build_cost(want);
            }
        }
    }

    const int queued_harv = [&] {
        int n = 0;
        for (const Prod& p : s.prod)
            if (is_harvester(p.type)) ++n;
        return n;
    }();
    // Refineries come with a free harvester; one extra per refinery keeps the
    // income flowing (especially on maps with a single nearby ore field).
    int harv_want = clampv(refn + 1, 2, 7);
    if (refn >= 3) harv_want += 1;
    const bool need_harv = refn > 0 && (harvesters + queued_harv < harv_want);

    const int tanks_now = impl::tank_count(s);
    const bool stash_ok = has_yard && tanks_now >= 8;
    if (book.lane_free("vehicle") && !lane_busy(s, "vehicle")) {
        std::string vwant;
        const int flak_tracks =
            count_units(s, [](std::string_view t) { return t == "HTK"; });
        const int rhinos =
            count_units(s, [](std::string_view t) { return t == "HTNK"; });
        const int v3s = count_units(s, [](std::string_view t) { return t == "V3"; });
        const bool want_aa = flak_tracks < 4 && flak_tracks * 3 <= rhinos + 1;
        const int mcvs = count_units(s, is_mcv);
        if (s.tick > 2000 && mcvs == 0 && stash_ok &&
            has_produce(s, "vehicle", "SMCV") &&
            wallet >= impl::unit_cost("SMCV") + reserve + 800)
            vwant = "SMCV";
        else if (need_harv && has_produce(s, "vehicle", "HARV") &&
            wallet >= impl::unit_cost("HARV") + (harvesters < 2 ? 150 : reserve))
            vwant = "HARV";
        else if (want_aa && s.tick > 400 &&
                 has_produce(s, "vehicle", "HTK") &&
                 wallet >= impl::unit_cost("HTK") + reserve)
            vwant = "HTK";
        else if (v3s < 2 &&
                 (s.tick > 1500 || (st.enemy_country == "French" && s.tick > 950)) &&
                 rhinos >= 6 &&
                 has_produce(s, "vehicle", "V3") &&
                 wallet >= impl::unit_cost("V3") + reserve + 400)
            vwant = "V3";
        else if (has_produce(s, "vehicle", "HTNK") &&
                 wallet >= impl::unit_cost("HTNK") + reserve)
            vwant = "HTNK";
        else if (has_produce(s, "vehicle", "APOC") && wallet > 3000 + reserve)
            vwant = "APOC";
        if (!vwant.empty() && !prod_active(s, vwant)) {
            if (const Act* a = find_produce(s, "vehicle", vwant)) {
                if (book.add(*a, "vehicle")) wallet -= impl::unit_cost(vwant);
            }
        }
    }

    if (book.lane_free("infantry") && !lane_busy(s, "infantry")) {
        std::string iwant;
        const int dogs = count_units(s, [](std::string_view t) { return t == "DOG"; });
        const int conscripts = count_units(s, [](std::string_view t) { return t == "E2"; });
        const int engineers = count_units(s, is_engineer);
        const bool eng_active = prod_active(s, "SENGINEER") ||
                                prod_active(s, "ENGINEER") ||
                                prod_active(s, "YENGINEER");
        const bool engineer_needed = !s.neutrals.empty() && engineers == 0 && !eng_active;
        const Act* eng_act = find_produce_ending(s, "infantry", "ENGINEER");
        if (engineer_needed && eng_act && wallet > 800 &&
            (st.start_credits > 6000 || s.tick > 800)) {
            if (book.add(*eng_act, "infantry")) wallet -= 550;
        } else if (dogs < 1 && has_produce(s, "infantry", "DOG") && wallet > 350) {
            iwant = "DOG";
        } else if (conscripts < 1 && has_produce(s, "infantry", "E2") && wallet > 250) {
            iwant = "E2";
        }

        if (!iwant.empty() && !prod_active(s, iwant)) {
            if (const Act* a = find_produce(s, "infantry", iwant)) {
                if (book.add(*a, "infantry")) wallet -= impl::unit_cost(iwant);
            }
        }
    }

    // --- 4b. static defences (category "defense") ---------------------
    if (book.lane_free("defense") && count_buildings(s, is_war_factory) > 0) {
        const int coils = count_buildings(s, [](std::string_view t) { return t == "TESLA"; });
        const int flaks = count_buildings(s, [](std::string_view t) { return t == "NAFLAK"; });
        const Act* dact = nullptr;
        int dcost = 0;
        if (flaks < 1 && (defend_now || s.tick > 650) && wallet >= 1000) {
            if (const Act* a = find_produce(s, "defense", "NAFLAK")) { dact = a; dcost = 600; }
        } else if (flaks < 2 && (defend_now || s.tick > 1000) && wallet >= 1000) {
            if (const Act* a = find_produce(s, "defense", "NAFLAK")) { dact = a; dcost = 600; }
        } else if (count_buildings(s, is_radar) > 0 && coils < 2 && wallet >= 1900) {
            if (const Act* a = find_produce(s, "defense", "TESLA")) { dact = a; dcost = 1500; }
        }
        if (dact && book.add(*dact, "defense")) wallet -= dcost;
    }

    // -----------------------------------------------------------------
    // 6. harvester management
    // -----------------------------------------------------------------
    for (const Obj& u : s.units) {
        if (!is_harvester(u.type)) continue;
        UnitMem& m = st.um[u.id];
        const bool idle = (m.last_x == u.x && m.last_y == u.y);
        // A full harvester must get back to a refinery to unload.  In VERA
        // this is not always automatic after an interrupted harvest mission,
        // so drive it home explicitly.
        if (u.cargo >= 30) {
            // Full: let the engine's harvester AI dock and unload; do not
            // interfere with movement orders.
            continue;
        }
        bool harvest_ready = false;
        for (const Act& a : s.acts) {
            if (a.kind == "harvest" && a.unit == u.id) { harvest_ready = true; break; }
        }
        if (harvest_ready) {
            if ((!m.harvest_ordered && now - m.last_harvest > 40) ||
                (u.cargo == 0 && idle && now - m.last_harvest > 60)) {
                for (const Act& a : s.acts) {
                    if (a.kind == "harvest" && a.unit == u.id) {
                        if (book.add(a)) {
                            m.harvest_ordered = true;
                            m.last_harvest = now;
                        }
                        break;
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------
    // 6b. engineers: capture neutral oil derricks and other structures
    // -----------------------------------------------------------------
    for (const Obj& u : s.units) {
        if (!is_engineer(u.type)) continue;
        if (!book.actor_free(u.id)) continue;
        const Act* cap = nullptr;
        int bd = 1 << 30;
        for (const Act& a : s.acts) {
            if (a.kind != "capture" || a.unit != u.id || !a.has_pos) continue;
            int d = dist2(a.x, a.y, u.x, u.y);
            if (d < bd) { bd = d; cap = &a; }
        }
        if (!cap) continue;
        const int d = dist(cap->x, cap->y, u.x, u.y);
        if (d <= 3) {
            book.add(*cap);
        } else {
            impl::order_move_toward(book, s, st, u, cap->x, cap->y, false);
        }
    }

    // -----------------------------------------------------------------
    // 7. repair key damaged buildings
    // -----------------------------------------------------------------
    if (s.has_eco && s.credits > 1200) {
        for (const Obj& b : s.buildings) {
            if (b.health >= 60) continue;
            if (!(is_refinery(b.type) || is_war_factory(b.type) || is_power(b.type) ||
                  is_barracks(b.type) || is_yard(b.type)))
                continue;
            for (const Act& a : s.acts) {
                if (a.kind == "repair" && a.unit == b.id) { book.add(a); break; }
            }
        }
    }

    // -----------------------------------------------------------------
    // 8. combat
    // -----------------------------------------------------------------
    const bool defend = [&] {
        if (st.base_x < 0) return false;
        int near = 0;
        for (const Obj& e : s.enemies) {
            if (e.is_building()) continue;
            const int d = dist(e.x, e.y, st.base_x, st.base_y);
            if (d < 27 && (e.category == "vehicle" || is_air(e))) return true;
            if (d < 20) ++near;
            for (const Obj& b : s.buildings)
                if (dist(e.x, e.y, b.x, b.y) < 7) return true;
        }
        return near >= 2;
    }();
    impl::WarTarget war = impl::choose_war_target(s, st);
    const bool pushing = impl::time_to_push(st, s);

    // Maintain a small home guard while the main group attacks.
    {
        // Drop dead guards.
        st.guards.erase(
            std::remove_if(st.guards.begin(), st.guards.end(), [&](const std::string& id) {
                for (const Obj& u : s.units)
                    if (u.id == id) return false;
                return true;
            }),
            st.guards.end());
        const int guard_want = 0;
        if (pushing && static_cast<int>(st.guards.size()) < guard_want) {
            // Pick the most damaged tank as guard: it is the least useful on
            // the push while still adding firepower at home.
            const Obj* pick = nullptr;
            int best_d = 1 << 30;
            for (const Obj& u : s.units) {
                if (u.category != "vehicle" || u.type == "HARV" || u.type == "SMCV") continue;
                bool already = false;
                for (const auto& g : st.guards) if (g == u.id) already = true;
                if (already) continue;
                int d = st.base_x >= 0 ? dist2(u.x, u.y, st.base_x, st.base_y) : 0;
                if (d < best_d) { best_d = d; pick = &u; }
            }
            if (pick) st.guards.push_back(pick->id);
        } else if (!pushing && st.push_started < 0) {
            // Keep guards only while a push is in progress.
            if (st.guards.size() > 0 && impl::tank_count(s) > 8) st.guards.clear();
        }
    }

    // Army centroid, used to pick one focus target for everybody.
    int cx = 0, cy = 0, cn = 0;
    for (const Obj& u : s.units) {
        if (is_army_unit_type(u.type) && u.category == "vehicle") {
            cx += u.x; cy += u.y; ++cn;
        }
    }
    if (cn) { cx /= cn; cy /= cn; }

    // Focus target: enemy armour first (it kills our tanks), then the most
    // valuable enemy building (war factory / construction yard / refinery).
    const Obj* focus = nullptr;
    if (defend) {
        int bd = 1 << 30;
        for (const Obj& e : s.enemies) {
            if (e.is_building()) continue;
            if (dist(e.x, e.y, st.base_x, st.base_y) > 23) continue;
            int d = dist2(e.x, e.y, st.base_x, st.base_y);
            // Prefer vehicles: they threaten buildings the most.
            if (e.category != "vehicle") d += 400;
            if (d < bd) { bd = d; focus = &e; }
        }
    } else if (pushing && war.valid()) {
        // Enemy vehicles near the group first.
        int bd = 1 << 30;
        for (const Obj& e : s.enemies) {
            if (e.category != "vehicle" || is_air(e)) continue;
            int d = dist2(e.x, e.y, cx, cy);
            if (d <= 22 * 22 && d < bd) { bd = d; focus = &e; }
        }
        if (!focus) {
            int best = -1000000;
            for (const Obj& e : s.enemies) {
                if (!e.is_building()) continue;
                int tier = 0;
                if (is_yard(e.type)) tier = 4;
                else if (is_war_factory(e.type)) tier = 3;
                else if (is_defense(e.type)) tier = 2;
                else if (is_refinery(e.type) || is_battle_lab(e.type)) tier = 1;
                int d = dist(e.x, e.y, cx, cy);
                int score = tier * 1000 - d;
                if (score > best) { best = score; focus = &e; }
            }
        }
    }

    for (const Obj& u : s.units) {
        if (!is_army_unit_type(u.type)) continue;
        if (!book.actor_free(u.id)) continue;
        UnitMem& m = st.um[u.id];
        const bool is_vehicle = (u.category == "vehicle");

        // --- defence first ------------------------------------------------
        if (defend) {
            const bool can_hit_air = is_vehicle && is_aa_unit(u.type);
            const bool outside_leash =
                st.base_x >= 0 && dist(u.x, u.y, st.base_x, st.base_y) > 15;
            if (outside_leash && is_vehicle) {
                impl::order_move_toward(book, s, st, u, st.base_x, st.base_y, true);
                continue;
            }
            if (focus && (!is_air(*focus) || can_hit_air)) {
                impl::engage(book, s, st, u, focus->x, focus->y, focus->id, true);
            } else if (focus && is_air(*focus) && is_vehicle && !can_hit_air) {
                // Ground tanks cannot touch aircraft; hold near base instead
                // of chasing and dying.
                if (st.base_x >= 0)
                    impl::order_move_toward(book, s, st, u, st.base_x, st.base_y, true);
            } else if (st.base_x >= 0 && is_vehicle) {
                impl::order_move_toward(book, s, st, u, st.base_x, st.base_y, true);
            }
            continue;
        }

        // --- infantry stays home -----------------------------------------
        if (!is_vehicle) {
            // Garrison a civilian structure near the base when offered.
            bool garrisoned = false;
            for (const Act& a : s.acts) {
                if (a.kind == "garrison" && a.unit == u.id) {
                    if (book.add(a)) garrisoned = true;
                    break;
                }
            }
            if (garrisoned) continue;
            if (st.base_x >= 0) {
                const Obj* e = impl::nearest_enemy(s, u.x, u.y, 12, false);
                if (e) {
                    impl::engage(book, s, st, u, e->x, e->y, e->id, true);
                    continue;
                }
                // Otherwise head for a nearby garrisonable neutral building.
                const Obj* house = nullptr;
                int bd = 1 << 30;
                for (const Obj& n : s.neutrals) {
                    if (n.capacity > 0 && n.occupants >= n.capacity) continue;
                    int d = dist2(n.x, n.y, st.base_x, st.base_y);
                    if (d <= 16 * 16 && d < bd) { bd = d; house = &n; }
                }
                if (house && dist2(u.x, u.y, house->x, house->y) > 4) {
                    impl::order_move_toward(book, s, st, u, house->x, house->y, false);
                }
            }
            continue;
        }

        // --- offensive push ----------------------------------------------
        if (pushing) {
            bool is_guard = false;
            for (const auto& g : st.guards) if (g == u.id) is_guard = true;
            if (is_guard) {
                const Obj* e = impl::nearest_enemy(s, u.x, u.y, 18, false);
                if (e) {
                    impl::engage(book, s, st, u, e->x, e->y, e->id, true);
                } else if (st.base_x >= 0 && now - m.last_order > 40 &&
                           dist(u.x, u.y, st.base_x, st.base_y) > 4) {
                    impl::order_move_toward(book, s, st, u, st.base_x, st.base_y, true);
                }
                continue;
            }
        }
        if (!pushing || !war.valid()) {
            // Idle armour gathers in front of the base.
            if (st.base_x >= 0 && now - m.last_order > 60) {
                int dx = war.valid() ? war.x - st.base_x : 1;
                int dy = war.valid() ? war.y - st.base_y : 0;
                int len = std::max(1, iabs(dx) + iabs(dy));
                int sx = st.base_x + dx * 3 / len;
                int sy = st.base_y + dy * 3 / len;
                if (dist(u.x, u.y, sx, sy) > 5)
                    impl::order_move_toward(book, s, st, u, sx, sy, true);
            }
            continue;
        }


        if (u.type == "V3") {
            // Artillery: keep distance, bombard from stand-off range.
            if (focus) {
                const int dd = dist(u.x, u.y, focus->x, focus->y);
                if (dd < 9) {
                    if (st.base_x >= 0)
                        impl::order_move_toward(book, s, st, u, st.base_x, st.base_y, false);
                    continue;
                }
                if (dd <= 22) {
                    impl::engage(book, s, st, u, focus->x, focus->y, focus->id, true);
                    if (book.used_actor.count(u.id)) continue;
                }
                int dx = u.x - focus->x, dy = u.y - focus->y;
                int len = std::max(1, iabs(dx) + iabs(dy));
                int sx = focus->x + dx * 16 / len;
                int sy = focus->y + dy * 16 / len;
                impl::order_move_toward(book, s, st, u, sx, sy, false);
                continue;
            }
        }
        {
            const Obj* near_e = impl::nearest_enemy(s, u.x, u.y, 12, false);
            if (near_e) {
                impl::engage(book, s, st, u, near_e->x, near_e->y, near_e->id, true);
                continue;
            }
        }
        if (focus) {
            impl::engage(book, s, st, u, focus->x, focus->y, focus->id, true);
            continue;
        }

        const int d = dist(u.x, u.y, war.x, war.y);
        if (d > 16) impl::order_strategic(book, s, st, u, war.x, war.y, true);
        else impl::order_move_toward(book, s, st, u, war.x, war.y, true);
    }

    // -----------------------------------------------------------------
    // 9. scouting: keep a cheap unit looking for the enemy base
    // -----------------------------------------------------------------
    if (st.enemy_structs.empty() && !st.start_order.empty()) {
        if (now - st.scout_unit_last > 90) {
            const Obj* scout = nullptr;
            for (const Obj& u : s.units) {
                if (u.type == "DOG" || u.type == "E2") { scout = &u; break; }
            }
            if (scout && book.actor_free(scout->id)) {
                int idx = st.scout_next % static_cast<int>(st.start_order.size());
                const int si = st.start_order[idx];
                if (st.map && si >= 0 && si < st.map->nstarts) {
                    impl::order_strategic(book, s, st, *scout,
                                          st.map->starts[si].x, st.map->starts[si].y, false);
                    int d = dist(scout->x, scout->y, st.map->starts[si].x,
                                 st.map->starts[si].y);
                    if (d < 6) st.scout_next = (st.scout_next + 1) % st.start_order.size();
                    else st.scout_unit_last = now;
                }
            }
        }
    }

    // -----------------------------------------------------------------
    // 10. superweapons: fire when a ready weapon is offered at a target
    // -----------------------------------------------------------------
    for (const Act& a : s.acts) {
        if (a.kind == "superweapon" && war.valid()) {
            book.add(a, "superweapon");
            break;
        }
    }

    // -----------------------------------------------------------------
    // bookkeeping for next step
    // -----------------------------------------------------------------
    for (const Obj& u : s.units) {
        UnitMem& m = st.um[u.id];
        if (m.last_x == u.x && m.last_y == u.y) ++m.stuck;
        else m.stuck = 0;
        m.last_x = u.x; m.last_y = u.y;
    }
    st.last_tick = now;
    st.last_credits = s.credits;

    {
        char buf[200];
        std::snprintf(buf, sizeof(buf),
                      "t=%d base=%d,%d cred=%lld pow=%lld/%lld army=%d harv=%d refn=%d "
                      "push=%d tgt=%d,%d",
                      now, st.base_x, st.base_y, static_cast<long long>(s.credits),
                      static_cast<long long>(s.power_out),
                      static_cast<long long>(s.power_drain), army, harvesters, refn,
                      pushing ? 1 : 0, war.x, war.y);
        out.log.emplace_back(buf);
    }
    out.orders = std::move(book.orders);
    return out;
}

}  // namespace rhino
