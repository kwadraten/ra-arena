// Army control: gather fully before attacking, defend the base, home guard against infiltrators.
#pragma once

#include "world.hpp"

namespace pol {

inline bool is_combat_unit(const Obj& u) {
    if (is_mcv(u.type) || is_harvester(u.type)) return false;
    if (u.type == "ENGINEER" || u.type == "SPY") return false;
    const TypeInfo* ti = type_info(u.type);
    if (!ti) return u.category != "aircraft";
    return ti->vs_ground + ti->vs_inf > 0.3;
}
inline bool is_tank(const Obj& u) { return u.type == "HTNK" || u.type == "APOC"; }

// Combat strength used for attack decisions: tanks count fully, infantry partially.
inline double unit_strength(const Obj& u) {
    const TypeInfo* ti = type_info(u.type);
    if (!ti) return 200.0 * u.health / 100.0;
    double v = ti->cost * (0.4 + 0.6 * u.health / 100.0);
    if (u.category == "infantry") v *= 0.35;
    if (ti->airborne) v *= 0.5;
    return v;
}
inline double enemy_danger(const Obj& e) {
    const TypeInfo* ti = type_info(e.type);
    if (!ti) return 200.0;
    double v = ti->cost * (0.4 + 0.6 * e.health / 100.0);
    if (e.is_building()) v *= ti->defense ? 1.0 : 0.1;
    return v;
}

struct Threat {
    bool any = false;        // an enemy inside the defence zone
    double value = 0;
    int x = 0, y = 0;        // nearest zoned threat
    long long nearest_d = 1LL << 60;
    int infiltrators = 0;
    int enemy_inf = 0, enemy_vehicles = 0;
};

// Is an enemy inside the area we defend (base, rally line, harvesters)?
// Long-range units (V3 launchers, prism tanks, artillery) shell us from outside the defence zone.
inline bool is_artillery(std::string_view t) { return t == "V3" || t == "V3RL" || t == "SREF" || t == "HTK"; }

inline bool in_zone(Bot& b, const Obj& e) {
    // the zone we actually hold: the rally line and the base core. Anything else is a chase.
    if (is_artillery(e.type) && (dist2(e.x, e.y, b.base_x, b.base_y) <= 26 * 26 || dist2(e.x, e.y, b.rally_x, b.rally_y) <= 22 * 22)) return true;
    if (is_infiltrator(e.type) && dist2(e.x, e.y, b.base_x, b.base_y) <= 10 * 10) return true;
    if (dist2(e.x, e.y, b.base_x, b.base_y) <= 9 * 9) return true;
    if (dist2(e.x, e.y, b.rally_x, b.rally_y) <= 9 * 9) return true;
    return false;
}
// harvester under attack nearby: only units close to that harvester respond
inline bool harvester_raid(Bot& b, const Obj& u, const Obj& e) {
    if (is_infiltrator(e.type)) return false;
    for (const Obj& h : b.units) {
        if (!is_harvester(h.type)) continue;
        if (dist2(e.x, e.y, h.x, h.y) > 7 * 7) continue;
        if (dist2(u.x, u.y, h.x, h.y) <= 10 * 10) return true;
    }
    return false;
}

inline Threat assess_threat(Bot& b) {
    Threat t;
    for (const Obj& e : b.enemies) {
        if (e.is_building()) continue;
        const TypeInfo* ti = type_info(e.type);
        if (ti && ti->harvester) continue;                 // enemy harvesters are not threats
        if (!in_zone(b, e)) continue;
        const bool infil = is_infiltrator(e.type);
        t.any = true;
        t.value += enemy_danger(e) * (infil ? 4 : 1);
        if (infil) ++t.infiltrators;
        else if (e.category == "infantry") ++t.enemy_inf;
        else ++t.enemy_vehicles;
        const long long d = dist2(e.x, e.y, b.base_x, b.base_y) - (is_artillery(e.type) ? 400 : 0);   // artillery first
        if (d < t.nearest_d) { t.nearest_d = d; t.x = e.x; t.y = e.y; }
    }
    return t;
}

inline void army(Bot& b, Orders& O) {
    const Value& actions = *b.actions;
    const Threat threat = assess_threat(b);
    b.last_threat_value = (long long)threat.value;
    if (threat.any) b.last_threat_tick = (int)b.tick;
    if (threat.any && threat.value >= 1000) b.last_big_threat_tick = (int)b.tick;
    // counter-attack window: the enemy just threw a real force at us and it is gone -> their base is exposed
    const bool counter = b.last_big_threat_tick > 0 && b.tick - b.last_big_threat_tick >= 10 && b.tick - b.last_big_threat_tick < 600;
    for (const Obj& e : b.enemies) { const TypeInfo* et = type_info(e.type); if (et && et->airborne && !e.is_building()) { b.air_seen_tick = (int)b.tick; break; } }

    // ---- army strength / gathering state
    double aval = 0; int n = 0, ntanks = 0, gathered = 0, cx = 0, cy = 0;
    for (const Obj& u : b.units) {
        if (!is_combat_unit(u)) continue;
        aval += unit_strength(u); ++n;
        if (is_tank(u)) { ++ntanks; cx += u.x; cy += u.y; if (dist2(u.x, u.y, b.rally_x, b.rally_y) <= 100) ++gathered; }
    }
    if (ntanks) { cx /= ntanks; cy /= ntanks; } else { cx = b.base_x; cy = b.base_y; }
    // how spread out the tanks are (max distance from the tank centroid)
    double spread = 0;
    for (const Obj& u : b.units) if (is_tank(u)) spread = std::max(spread, dist(u.x, u.y, cx, cy));
    // strength of enemy combat units we can currently see anywhere
    double visible_enemy = 0;
    for (const Obj& e : b.enemies) if (!e.is_building()) { const TypeInfo* ti = type_info(e.type); if (ti && !ti->harvester) visible_enemy += ti->cost; }
    // ---- enemy base target: remembered enemy building nearest to the enemy spawn (production first)
    int tx = b.enemy_x, ty = b.enemy_y;
    {
        long long best = 1LL << 60;
        for (const Mem& m : b.memory) {
            if (!m.building) continue;
            long long w = (m.type.find("CNST") != std::string::npos || m.type.find("WEAP") != std::string::npos || m.type.find("REFN") != std::string::npos) ? -400 : 0;
            const long long d = dist2(m.x, m.y, b.enemy_x, b.enemy_y) + w;
            if (d < best) { best = d; tx = m.x; ty = m.y; }
        }
    }

    // artillery/air screen: flak tracks travel with the army but are not counted as tanks
    if (b.attacking) {
        // stuck detection: if the army has not got closer to the target for 60 ticks, retarget
        const double dmin = [&] { double m = 1e9; for (const Obj& u : b.units) if (is_tank(u)) m = std::min(m, dist(u.x, u.y, tx, ty)); return m; }();
        if (dmin > b.attack_best_d - 0.5) {
            if (++b.attack_stall > 60) {
                const Obj* alt = nullptr; double bd = 1e9;
                for (const Obj& e : b.enemies) {
                    if (!e.is_building()) continue;
                    const double d = dist(e.x, e.y, b.base_x, b.base_y);
                    if (d < bd) { bd = d; alt = &e; }
                }
                if (alt) { tx = alt->x; ty = alt->y; b.logf(" RETARGET"); }
                b.attack_stall = 0; b.attack_best_d = 1e9;
            }
        } else { b.attack_stall = 0; b.attack_best_d = dmin; }
    } else { b.attack_stall = 0; b.attack_best_d = 1e9; }

    // ---- state machine
    // static defences seen at the target raise the bar: tanks die piecemeal against grand cannons / coils
    int static_def = 0;
    for (const Mem& m : b.memory) if (m.building && (m.type.find("GTGCAN") != std::string::npos || m.type.find("TESLA") != std::string::npos || m.type.find("PILL") != std::string::npos || m.type.find("SAM") != std::string::npos)) ++static_def;
    const int min_tanks = counter ? 6 : (b.attacks_done == 0 ? 10 : 8);
    const int min_tanks_def = static_def >= 2 && !counter ? std::max(min_tanks, 12) : min_tanks;
    if (!b.attacking) {
        b.army_peak = std::max(b.army_peak, (int)aval);
        const bool enough = ntanks >= min_tanks_def && gathered >= std::max(3, (ntanks * 4) / 5) && b.tick > 600
                           && (spread <= 8.0 || ntanks >= 14)
                           && (counter || visible_enemy <= 0.6 * aval || ntanks >= 14);   // do not charge a superior visible force
        if (enough && !threat.any) { b.attacking = true; b.attack_started_tick = (int)b.tick; ++b.attacks_done; b.last_big_threat_tick = -1; b.logf(" ATTACK(t=%d v=%.0f%s)", ntanks, aval, counter ? " counter" : ""); }
    } else {
        b.army_peak = std::max(b.army_peak, (int)aval);
        // abort when badly mauled, or when a real force hits our base while the army is still on the road
        bool base_raid = threat.any && threat.value > 1200 && dist2(b.rally_x, b.rally_y, tx, ty) > 18 * 18;
        if (!base_raid) { for (const Obj& u : b.units) if (is_tank(u) && dist2(u.x, u.y, tx, ty) <= 12 * 12) { base_raid = false; break; } }
        if ((aval < 0.3 * b.army_peak && b.tick - b.attack_started_tick > 100) || (base_raid && b.tick - b.attack_started_tick > 60)) {
            b.attacking = false; b.army_peak = (int)aval; b.logf(" REGROUP(v=%.0f raid=%d)", aval, (int)base_raid);
        }
    }

    // ---- direct attacks from offered candidates
    struct Cand { const Value* a; double score; };
    std::unordered_map<std::string, Cand> best;
    for (const Value& a : actions.array()) {
        if (a["kind"].string() != "attack") continue;
        std::string unit(a["unit"].string()), target(a["target"].string());
        if (unit.empty() || target.empty()) continue;
        const Obj* te = nullptr;
        for (const Obj& e : b.enemies) if (e.id == target) { te = &e; break; }
        if (!te) continue;
        const Obj* me = nullptr;
        for (const Obj& u : b.units) if (u.id == unit) { me = &u; break; }
        if (!me || !is_combat_unit(*me)) continue;
        const UnitState& st_me = b.state[unit];
        const TypeInfo* ti = type_info(te->type);
        double score = (ti ? ti->cost : 300) * (0.5 + 0.5 * (100 - te->health) / 100.0);
        if (is_infiltrator(te->type)) score *= 15.0;
        if (te->is_building()) score *= b.attacking ? 1.2 : 0.3;
        if (ti && ti->harvester) score *= b.attacking ? 1.6 : 0.2;
        if (ti && ti->defense) score *= 1.3;                                    // static defences kill tanks
        if (ti && ti->vs_ground >= 1.0 && !te->is_building()) score *= 1.4;     // enemy tanks
        if (is_artillery(te->type)) score *= 2.5;                               // outranges us: kill on sight
        const double d = dist(me->x, me->y, te->x, te->y);
        const bool infil = is_infiltrator(te->type);
        if (!b.attacking) {
            if (infil) { if (d > 10.0) continue; }
            else {
                const bool hit = b.tick - st_me.hit_tick < 8;
                if (d > (hit ? 10.0 : (is_artillery(te->type) ? 9.0 : 6.0))) continue;  // no chasing: shoot only what is in reach
                if (!hit && !in_zone(b, *te)) continue;
            }
        } else if (d > (me->type == "V3" ? 16.0 : 12.0)) continue;
        if (me->type == "V3" && !te->is_building()) score *= 0.3;
        score /= (d + 3.0);
        auto it = best.find(unit);
        if (it == best.end() || score > it->second.score) best[unit] = {&a, score};
    }
    int attacks = 0;
    for (auto& [unit, c] : best) {
        if (!O.actor_free(unit)) continue;
        UnitState& st = b.state[unit];
        if (b.tick - st.first_seen_tick < 10 && b.tick > 10) continue;
        if (st.order == "attack" && b.tick - st.last_order_tick < 3) continue;
        if (O.act(*c.a)) { st.last_order_tick = (int)b.tick; st.order = "attack"; ++attacks; }
    }

    // ---- movement
    int movers = 0, guards = 0;
    // move a unit toward a goal: long-range attack-march when the host offers it, otherwise the best
    // engine-offered short-range candidate in that direction
    auto go = [&](const Obj& u, UnitState& st, int gx, int gy) {
        if (u.cap("attack_march")) { O.req("attack_march", u.id, gx, gy); st.last_order_tick = (int)b.tick; st.order = "amarch"; ++movers; return; }
        const Value* best = nullptr; long long bd = LLONG_MAX;
        for (const Value& a : actions.array()) {
            if (a["unit"].string() != u.id) continue;
            const std::string_view k = a["kind"].string();
            if (k != "attack_move" && k != "move") continue;
            const long long d = dist2((int)a["x"].integer(-999), (int)a["y"].integer(-999), gx, gy);
            if (d < bd) { bd = d; best = &a; }
        }
        if (best && O.act(*best)) { st.last_order_tick = (int)b.tick; st.order = "amarch"; ++movers; }
    };
    for (const Obj& u : b.units) {
        if (O.full()) break;
        if (!is_combat_unit(u) || !O.actor_free(u.id)) continue;
        UnitState& st = b.state[std::string(u.id)];
        if (st.last_x == u.x && st.last_y == u.y) ++st.still_ticks; else { st.still_ticks = 0; st.last_x = u.x; st.last_y = u.y; }
        // fresh units are still leaving their factory: a move order at this moment can trap them inside
        if (b.tick - st.first_seen_tick < 10 && b.tick > 10) continue;
        // home guard: the first two infantry hold a post south-east of the base. Their sight (which the engine
        // shifts north-west on some maps) then covers the whole base area, which the host requires for placing
        // buildings; they also intercept engineers/spies.
        const bool guard_eligible = u.category == "infantry";
        if (guard_eligible && guards < 2 && st.role != "army") {
            if (st.role.empty()) st.role = "guard";
            ++guards;
            const int gx = b.base_x + 4, gy = b.base_y + 4;
            if (threat.any && !b.attacking && dist2(threat.x, threat.y, b.base_x, b.base_y) <= 12 * 12) {
                if (b.tick - st.last_order_tick < 12 && st.still_ticks < 6) continue;
                go(u, st, threat.x, threat.y);
                continue;
            }
            if (dist2(u.x, u.y, gx, gy) > 6) {
                if (b.tick - st.last_order_tick < 20 && st.still_ticks < 8) continue;
                go(u, st, gx, gy);
            }
            continue;
        }
        if (st.role == "guard") st.role = "army";
        // health tracking: being shot without a zone threat means we must answer or fall back
        if (u.health < st.last_health) st.hit_tick = (int)b.tick;
        st.last_health = u.health;
        const bool hit = b.tick - st.hit_tick < 8;

        if (b.attacking) {
            if (st.order == "attack" && b.tick - st.last_order_tick < 10) continue;
            if (b.tick - st.last_order_tick < 20 && st.still_ticks < 8) continue;
            // stay in formation: units more than 4 cells ahead of the tank centroid wait for the rest
            if (is_tank(u) && ntanks >= 4) {
                const double lead = ((u.x - cx) * (tx - cx) + (u.y - cy) * (ty - cy)) / (dist(cx, cy, tx, ty) + 1e-9);
                if (lead > 4.0 && dist(u.x, u.y, tx, ty) > 8.0) continue;
            }
            if (u.type == "V3") {
                // artillery: hold ~8 cells short of the target so it shells the base from behind the tanks
                const double d = dist(u.x, u.y, tx, ty);
                if (d <= 9.0) continue;
                int ax = tx, ay = ty;
                if (d > 1) { ax = (int)(tx + (u.x - tx) * 8.0 / d + 0.5); ay = (int)(ty + (u.y - ty) * 8.0 / d + 0.5); }
                go(u, st, ax, ay);
                continue;
            }
            go(u, st, tx, ty);
            continue;
        }

        // ---- not attacking ----
        const int rd = dist2(u.x, u.y, b.rally_x, b.rally_y);
        // zone threat: everybody converges on it
        if (threat.any) {
            if (b.tick - st.last_order_tick < 12 && st.still_ticks < 6) continue;
            go(u, st, threat.x, threat.y);
            continue;
        }
        // infiltrator close to our buildings: nearby units intercept (never far out)
        {
            const Obj* inf = nullptr; long long bd = 12 * 12;
            for (const Obj& e : b.enemies) {
                if (!is_infiltrator(e.type)) continue;
                if (dist2(e.x, e.y, b.base_x, b.base_y) > 12 * 12) continue;
                const long long dd = dist2(u.x, u.y, e.x, e.y);
                if (dd < bd) { bd = dd; inf = &e; }
            }
            if (inf) {
                if (b.tick - st.last_order_tick < 3 && st.order == "amarch") continue;
                go(u, st, inf->x, inf->y);
                continue;
            }
        }
        // harvester hunt: with a comfortable tank force, raid enemy ore trucks we can see near us (not inside their base)
        if (ntanks >= 6 && is_tank(u)) {
            const Obj* prey = nullptr; double pd = 20 * 20;
            for (const Obj& e : b.enemies) {
                const TypeInfo* ti = type_info(e.type);
                if (!(ti && ti->harvester)) continue;
                if (!in_map(e.x, e.y) || !b.explored[idx(e.x, e.y)]) continue;
                if (dist2(e.x, e.y, b.enemy_x, b.enemy_y) < 16 * 16) continue;
                const double d = dist2(e.x, e.y, b.base_x, b.base_y);
                if (d < pd) { pd = d; prey = &e; }
            }
            if (prey) {
                double dmin = 1e9;
                for (const Obj& v : b.units) if (is_tank(v)) dmin = std::min(dmin, dist(v.x, v.y, prey->x, prey->y));
                if (dist(u.x, u.y, prey->x, prey->y) <= dmin + 8.0) {
                    if (b.tick - st.last_order_tick < 12 && st.still_ticks < 6) continue;
                    go(u, st, prey->x, prey->y);
                    continue;
                }
            }
        }
        // raiders on a harvester next to us: help out
        {
            const Obj* raid = nullptr; long long rdd = 12 * 12;
            for (const Obj& e : b.enemies) {
                if (e.is_building() || is_infiltrator(e.type)) continue;
                const TypeInfo* ti = type_info(e.type);
                if (ti && ti->harvester) continue;
                if (!harvester_raid(b, u, e)) continue;
                const long long dd = dist2(u.x, u.y, e.x, e.y);
                if (dd < rdd) { rdd = dd; raid = &e; }
            }
            if (raid) {
                if (b.tick - st.last_order_tick < 12 && st.still_ticks < 6) continue;
                go(u, st, raid->x, raid->y);
                continue;
            }
        }
        // shot by something out of reach (artillery, longer-range tanks): step back behind the rally line
        if (hit) {
            bool shooter_near = false;
            for (const Obj& e : b.enemies) {
                if (e.is_building()) continue;
                const TypeInfo* ti = type_info(e.type);
                if (ti && ti->harvester) continue;
                if (dist2(u.x, u.y, e.x, e.y) <= 9 * 9) { shooter_near = true; break; }
            }
            if (!shooter_near) {
                const double ex = b.enemy_x - b.base_x, ey = b.enemy_y - b.base_y;
                const double el = std::sqrt(ex * ex + ey * ey) + 1e-9;
                const int bx = (int)(b.base_x - ex / el * 3 + 0.5), by = (int)(b.base_y - ey / el * 3 + 0.5);
                if (dist2(u.x, u.y, bx, by) > 4) {
                    if (b.tick - st.last_order_tick < 8) continue;
                    if (u.cap("march")) { O.req("march", u.id, bx, by); st.last_order_tick = (int)b.tick; st.order = "march"; ++movers; }
                    continue;
                }
            }
        }
        // idle: hold at the rally line; units that drifted away (interceptions, auto-fire pursuit) come back
        if (rd <= 9) { st.order = "hold"; continue; }
        if (b.tick - st.last_order_tick < 16 && st.still_ticks < 10) continue;
        if (b.tick - b.rally_set_tick > 90) {
            bool someone_near = false;
            for (const Obj& v : b.units) if (is_combat_unit(v) && dist2(v.x, v.y, b.rally_x, b.rally_y) <= 64) { someone_near = true; break; }
            if (!someone_near) { b.rally_fail++; st.last_order_tick = (int)b.tick; continue; }   // unreachable rally: pick another
        }
        go(u, st, b.rally_x, b.rally_y);
    }
    b.logf(" army=%.0f T=%d/%d sp=%.0f en=%.0f att=%d mv=%d thr=%.0f", aval, gathered, ntanks, spread, visible_enemy, attacks, movers, threat.value);
}

}  // namespace pol
