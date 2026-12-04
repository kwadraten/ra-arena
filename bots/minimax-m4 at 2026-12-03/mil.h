// mil.h — army roles, attack waves, base defence, scouting and unit micro.
#pragma once

#include "eco.h"

#include <algorithm>
#include <unordered_map>
#include <unordered_set>

namespace polaris {

struct ArmyUnit {
    const Obj* o;
    UnitMem* m;
};

inline bool is_fighter(const Obj& u) {
    return (u.info.flags & TF_COMBAT) != 0;
}

// How much we want a given enemy dead.
inline double enemy_value(const Enemy& e) {
    if (e.is_building) {
        switch (e.bk) {
            case BK_DEFENSE: return 70;
            case BK_SUPER: return 62;
            case BK_CONYARD: return 56;
            case BK_WAR: return 52;
            case BK_BARRACKS: return 48;
            case BK_RADAR:
            case BK_TECH: return 40;
            case BK_REFINERY: return 35;
            case BK_POWER: return 30;
            default: return 28;
        }
    }
    if (e.info.flags & TF_MCV) return 60;
    if (e.info.flags & TF_HARV) return 42;  // a dead harvester starves the enemy army
    if (e.is_combat) {
        if (e.is_air) return 55;
        return e.info.cls == 2 ? 50 : 40;
    }
    return 25;
}

// Effectiveness of a unit against an enemy class, as a multiplier.
inline double effectiveness(const Obj& u, const Enemy& e) {
    if (e.is_building) return 0.6 + 0.25 * u.info.vs_bld;
    if (e.is_air) return u.info.vs_air >= 2 ? 2.0 : (u.info.vs_air == 1 ? 1.0 : 0.15);
    if (e.info.flags & TF_HARV) return 0.8;
    if (e.info.cls == 2) return 0.5 + 0.3 * u.info.vs_armor;
    return 0.5 + 0.3 * u.info.vs_inf;
}

inline double attack_score(const World& w, const Obj& u, const Enemy& e) {
    const double d = std::sqrt(static_cast<double>(sqdist(u.x, u.y, e.x, e.y)));
    double s = enemy_value(e) * effectiveness(u, e);
    s -= 1.5 * d;
    s += (100 - e.health) * 0.15;
    if (sqdist(e.x, e.y, w.base_x, w.base_y) < 26 * 26) s += 15;
    if (!e.is_building && (e.info.flags & TF_SIEGE)) s += 20;
    // a terror drone that gets close destroys a tank outright: it is shot first, and the
    // enemy builds them in whole batches
    if (e.type == "DRON" || e.type == "TERROR") s += d <= 8 ? 60 : 25;
    return s;
}

// Rough fighting value of a unit, used to decide when a wave is strong enough to leave.
inline int unit_strength(const Obj& u) {
    if (u.info.cls == 3) return 4;
    if (u.info.cls == 2) {
        if (u.info.flags & TF_SIEGE) return 2;
        if (u.type == "APOC") return 4;
        if (u.type == "HTK" || u.type == "FV" || u.type == "YTNK" || u.type == "DRON") return 2;
        return 3;
    }
    if (u.type == "SHK" || u.type == "BORIS" || u.type == "CLEG" || u.type == "TANY") return 2;
    return 1;
}

// A short candidate step toward a goal, used when a unit ignores its march order.
inline void nudge(World& w, OrderBook& ob, const Obj& u, int gx, int gy) {
    const Action* best = nullptr;
    int bd = sqdist(u.x, u.y, gx, gy);
    for (const Action& a : w.step.actions) {
        if (a.unit != u.id || (a.kind != "move" && a.kind != "attack_move") || a.x < 0 || a.y < 0) continue;
        const int d = sqdist(a.x, a.y, gx, gy);
        if (d < bd) {
            bd = d;
            best = &a;
        }
    }
    if (best) ob.candidate(*best);
}

// Send a unit along the cheapest known route toward a goal cell.  The order always targets a
// cell that is sampled in this step, so the engine can never reject it.
inline void order_move(World& w, OrderBook& ob, const Obj& u, UnitMem& m, int goal, bool attack_march,
                       int max_steps = 14) {
    if (goal < 0) return;
    const std::uint32_t need = attack_march ? C_ATTACK_MARCH : C_MARCH;
    if (!(u.caps & need)) return;
    const int gx = cell_x(goal), gy = cell_y(goal);
    const bool stuck = m.ordered && m.stuck >= 6;
    if (!stuck && m.ordered && w.step_no - m.last_order < 7) return;
    if (stuck) {
        ++m.fails;
        if (m.fails >= 2 && m.tx >= 0) {
            w.temp_block.emplace_back(cell_of(m.tx, m.ty), w.step_no + 200);
            m.fails = 0;
        }
        nudge(w, ob, u, gx, gy);
        m.last_order = w.step_no;
        m.ordered = false;
        return;
    }
    const NavField& f = w.field_to(goal);
    int wx = 0, wy = 0;
    if (!w.waypoint(f, cell_of(u.x, u.y), max_steps, wx, wy)) return;
    if ((wx == u.x && wy == u.y) || !w.march_ok(wx, wy)) return;
    if (ob.request(attack_march ? "attack_march" : "march", u.id, wx, wy)) {
        m.last_order = w.step_no;
        m.tx = wx;
        m.ty = wy;
        m.ordered = true;
        if (m.stuck == 0) m.fails = 0;
    }
}

// Nearest unexplored sector that nobody went to recently.
inline int hunt_goal(World& w, int gx, int gy) {
    int best = -1, bd = INT_MAX;
    for (const auto& s : w.sectors) {
        const int c = cell_of(s.first, s.second);
        auto it = w.sector_claim.find(c);
        if (it != w.sector_claim.end() && w.step_no - it->second < 250) continue;
        const int d = sqdist(s.first, s.second, gx, gy);
        if (d < bd) {
            bd = d;
            best = c;
        }
    }
    if (best >= 0) {
        w.sector_claim[best] = w.step_no;
        return best;
    }
    return cell_of(w.guess_x(), w.guess_y());
}

// Where the attack wave should go: a known enemy building, else the enemy spawn, else the
// unexplored sectors around it.
inline int strike_goal_cell(World& w, int gx, int gy) {
    const bool stale = w.step_no - w.strike_goal_step > 25 || w.strike_goal < 0;
    const bool arrived = !stale && w.enemy_blds.empty() && cheb(gx, gy, cell_x(w.strike_goal), cell_y(w.strike_goal)) <= 8;
    if (w.strike_spawn_step < 0 && cheb(gx, gy, std::clamp(w.en_sx, 0, kN - 1), std::clamp(w.en_sy, 0, kN - 1)) <= 10) {
        w.strike_spawn_step = w.step_no;
    }
    if (!stale && !arrived) return w.strike_goal;
    // The wave goes for the enemy's economy and production, not for the gun line in front of
    // it: a turret only becomes the goal when it is already in the way.
    int best = -1;
    double bs = 1e18;
    for (const EnemyBld& b : w.enemy_blds) {
        const double d = std::sqrt(static_cast<double>(sqdist(b.x, b.y, gx, gy)));
        double v = 12;
        switch (building_kind(b.type)) {
            case BK_CONYARD: v = 50; break;
            case BK_WAR: v = 45; break;
            case BK_REFINERY: v = 40; break;
            case BK_BARRACKS: v = 30; break;
            case BK_RADAR:
            case BK_TECH: v = 25; break;
            case BK_POWER: v = 18; break;
            case BK_SUPER: v = 60; break;  // a charged silo ends the game: it goes first
            case BK_DEFENSE: v = 0; break;
            default: break;
        }
        if (v == 0 && d > 9) continue;
        const double s = d - 0.3 * v;
        if (s < bs) {
            bs = s;
            best = cell_of(b.x, b.y);
        }
    }
    if (best < 0) {
        // Nothing is known about the enemy base.  Its spawn is where most of them are built, so
        // a wave that is marching blind looks there before it tries the ore field the tables
        // point at.
        const int esx = w.guess_x(), esy = w.guess_y();
        const int sx = std::clamp(w.en_sx, 0, kN - 1), sy = std::clamp(w.en_sy, 0, kN - 1);
        // Enemy units seen in the last few minutes, far from our own base, are a better hint than
        // the spawn or the ore field: a base that has never been seen stands next to its army,
        // and a wave that marches on the spawn walks past it.
        const bool hint = w.en_seen_x >= 0 && w.step_no - w.en_seen_step < 400 &&
                          cheb(gx, gy, w.en_seen_x, w.en_seen_y) > 10;
        if (hint) {
            best = cell_of(w.en_seen_x, w.en_seen_y);
        } else if (w.strike_spawn_step < 0 && cheb(sx, sy, esx, esy) > 20 && cheb(gx, gy, sx, sy) > 10) {
            best = cell_of(sx, sy);
        } else if (cheb(gx, gy, esx, esy) > 10) {
            best = cell_of(esx, esy);
        } else {
            best = hunt_goal(w, gx, gy);
        }
    }
    w.strike_goal = best;
    w.strike_goal_step = w.step_no;
    return best;
}

inline int enemy_strength(const Enemy& e);

inline void update_roles(World& w, std::vector<ArmyUnit>& army) {
    int home = 0, strike = 0, ring = 0, scout = 0;
    for (const ArmyUnit& au : army) {
        switch (au.m->role) {
            case R_HOME: ++home; break;
            case R_STRIKE: ++strike; break;
            case R_RING: ++ring; break;
            case R_SCOUT: ++scout; break;
            default: au.m->role = R_HOME; ++home; break;
        }
    }
    // infantry scouts walk a ring around the base so the ore fields become known before the
    // first refinery is placed
    if (w.map_index < 0 && w.have_base && w.conyard_step >= 0 && ring < 2 && home > 3 &&
        w.step_no < w.conyard_step + 400) {
        for (const ArmyUnit& au : army) {
            if (ring >= 2 || home <= 3) break;
            if (au.m->role != R_HOME || au.o->info.cls != 1) continue;
            au.m->role = R_RING;
            au.m->ring_i = -1;
            ++ring;
            --home;
        }
    }
    // one cheap scout heads for the enemy base
    if (w.have_base && scout < 1 && home >= 2 && w.step_no > 60 && w.step_no - w.last_scout_step > 300) {
        w.last_scout_step = w.step_no;
        for (const ArmyUnit& au : army) {
            if (au.m->role != R_HOME || au.o->info.cls != 1) continue;
            au.m->role = R_SCOUT;
            ++scout;
            --home;
            break;
        }
    }
    if (scout > 0 && !w.enemy_blds.empty()) {
        for (const ArmyUnit& au : army) {
            if (au.m->role == R_SCOUT) {
                au.m->role = R_HOME;
                ++home;
                --scout;
            }
        }
    }
    const int mx = w.stage_x >= 0 ? w.stage_x : w.base_x;
    const int my = w.stage_y >= 0 ? w.stage_y : w.base_y;
    int strength = 0, strike_strength = 0, muster = 0, muster_v = 0;
    // the staging point, or the spot inside the base where the army stands while it is being
    // pressed by a stronger enemy
    auto assembled = [&](const ArmyUnit& au) {
        // a unit that is still on the cell it was built on is inside the factory
        if (on_build_cell(*au.m, *au.o)) return false;
        return cheb(au.o->x, au.o->y, mx, my) <= 10 ||
               (w.hold_x >= 0 && cheb(au.o->x, au.o->y, w.hold_x, w.hold_y) <= 6);
    };
    for (const ArmyUnit& au : army) {
        const int s = unit_strength(*au.o);
        if (au.m->role == R_HOME && !on_build_cell(*au.m, *au.o)) {
            strength += s;
            if (assembled(au)) {
                muster += s;
                // the wave is made of vehicles: the squad stays behind
                if (au.o->info.cls != 1) muster_v += s;
            }
        } else if (au.m->role == R_STRIKE) {
            strike_strength += s;
        }
    }
    // what stands at our gate, and what is further out
    int near_str = 0, near20 = 0, near_armor = 0, near_inf = 0;
    for (const Enemy& e : w.step.enemies) {
        if (e.is_building || !e.is_combat) continue;
        const int d = sqdist(e.x, e.y, w.base_x, w.base_y);
        const int s = enemy_strength(e);
        if (d <= 20 * 20) near20 += s;
        if (d <= 16 * 16) {
            near_str += s;
            if (e.info.cls == 2) near_armor += s;
            else if (e.info.cls == 1) near_inf += s;
        }
    }
    // The base is being overrun: the wave turns around rather than trade buildings for it.
    const bool recall = w.attack_active && w.step_no - w.attack_start > 30 &&
                        near20 > strength + w.my_def_str;
    // The vehicles that stay behind when a wave leaves while the base is being raided: the
    // weakest ones at the staging point, enough of them to match what is at the gate.  A raid
    // used to stop every wave for the rest of the game, and the army sat at home until it was
    // ground down.
    std::vector<const ArmyUnit*> pool;
    for (const ArmyUnit& au : army) {
        if (au.m->role == R_HOME && au.o->info.cls != 1 && assembled(au)) pool.push_back(&au);
    }
    std::sort(pool.begin(), pool.end(), [](const ArmyUnit* a, const ArmyUnit* b) {
        return unit_strength(*a->o) < unit_strength(*b->o);
    });
    std::unordered_set<std::string> guard_ids;
    int inf_home = 0;
    for (const ArmyUnit& au : army) {
        if (au.m->role == R_HOME && au.o->info.cls == 1 && !on_build_cell(*au.m, *au.o)) {
            inf_home += unit_strength(*au.o);
        }
    }
    // The guard only has to make the gate safe together with the turrets and the rifle squad:
    // enough of the weakest vehicles that what is at the gate meets one and a half times its
    // own strength.
    int guard = 0;
    for (const ArmyUnit* au : pool) {
        if (guard + w.my_def_str + inf_home >= near_str * 3 / 2) break;
        guard += unit_strength(*au->o);
        guard_ids.insert(au->o->id);
    }
    const int muster_free = muster_v - guard;
    // The part of the enemy army that stands at our gate is the guard's business, and only
    // when the guard, the turrets and the rifle squad clearly have the better of it: the
    // enemy's field army is then not at home to defend its base.
    const int home_def = guard + w.my_def_str + inf_home;
    const bool gate_held = near_str > 0 && home_def * 2 >= near_str * 3;
    const int need = w.enemy_def_str +
                     (gate_held ? std::max(0, w.enemy_army_str - near_str) : w.enemy_army_str);
    if (!w.attack_active) {
        const int gate = w.conyard_step >= 0 ? w.conyard_step + 200 : 400;
        // A wave leaves only when a real group has formed at the staging point.  Trickling
        // tanks into a defended base one at a time is how an army is lost, and the old bot
        // did exactly that: it launched on four tanks and rebuilt them for twenty minutes.
        // A wave leaves only when it can win.  What it has to beat is the enemy's whole army plus
        // what the enemy base can shoot back with: a group that is merely big enough to exist
        // walks into the guns and takes the rest of the game with it - eight tanks in a row were
        // lost that way on ice, and three more every few minutes after them.  The later the game
        // goes, the smaller the margin the bot accepts, because a draw is worth half a point and
        // a loss nothing.
        // The later the game goes, the smaller the margin the bot accepts, because a draw is
        // worth half a point and a loss nothing.  A base that is defended by its buildings rather
        // than by an army is a known quantity too: eleven tanks once sat at home for twenty
        // minutes against a base whose army was six riflemen.
        const bool static_def = w.enemy_army_str * 2 <= w.enemy_def_str;
        const int margin = (static_def || w.step_no > 3400) ? 10 : 12;
        int harv = 0;
        for (const Obj& u : w.step.units) {
            if ((u.info.flags & TF_HARV) && !w.is_foreign(u)) ++harv;
        }
        // a base that has lost its harvesters rebuilds them before it sends its army away
        // An ore-poor map cannot pay for eight tanks: the fight there is decided by the first
        // group that reaches the enemy base, and waiting for a bigger one means never leaving.
        const bool poor = w.static_ore.size() < 300;
        // A raid no longer stops a wave: the guard stays behind and the rest leaves.
        const bool calm = near_str <= 6 || home_def >= near_str;
        const bool open = w.step_no >= gate && w.step_no >= w.attack_cool_until && calm &&
                          (harv >= (poor ? 3 : 4) || w.step_no > 3400);
        // A base that has never been seen is a gamble: its turrets are not in the count, and eight
        // tanks that marched blind into one were gone in a hundred steps.  Eleven are the price of
        // not knowing what stands behind the ore field.
        const bool seen = !w.enemy_blds.empty() || w.en_mcv_seen;
        const bool ready = open && muster_free >= (seen ? 24 : 33) && muster_free * 10 >= need * margin;
        // On a poor map the enemy's infantry screen is worth far less than its tanks: four tanks
        // cut through a dozen riflemen, and a wave that waits for parity with the whole visible
        // army never leaves the base at all.
        // A base that has been seen is a known quantity, and its turrets and factories then count
        // in full; marching into one that has never been seen wants more tanks (see above).
        // The part of the enemy army that stands at our gate is the guard's business, not the
        // wave's: on hail-mary the enemy comes to us, and a tempo wave that waits for parity with
        // an army that is standing in front of our own turrets never leaves the base at all.
        const int far_armor = gate_held ? std::max(0, w.enemy_armor_str - near_armor) : w.enemy_armor_str;
        const int far_inf = gate_held ? std::max(0, w.enemy_inf_str - near_inf) : w.enemy_inf_str;
        const int need_poor = far_armor + far_inf / 2 + (seen ? w.enemy_def_str : w.enemy_def_str / 3);
        const bool tempo = poor && w.step_no >= gate && w.step_no >= w.attack_cool_until && calm &&
                           harv >= 2 && muster_free >= (seen ? 15 : 12) && muster_free >= need_poor;
        // a clear lead in the field is worth using: the enemy army is the smaller one, so a group
        // below the usual size still arrives with the advantage
        const bool lead = open && muster_free >= 18 && w.army_str * 10 >= need * (margin + 2);
        const bool late = open && ((w.step_no > 3900 && muster_free >= 9 && muster_free * 10 >= need * 6) ||
                                  (w.step_no > 4800 && muster_free >= 3));
        // nothing worth the name stands in the way: an enemy with no army after ten minutes, or a
        // base that has been seen and holds next to nothing.  Marching into a base that has never
        // been seen is a different gamble, and it wants a bigger group.
        const bool free = open && muster_free >= 9 &&
                          ((need == 0 && w.step_no > 600 && (seen || muster_free >= 15)) ||
                           (need <= 4 && !w.enemy_blds.empty()));
        if (ready || late || lead || free || tempo) {
            w.attack_active = true;
            w.attack_start = w.step_no;
            ++w.waves;
            for (const ArmyUnit& au : army) {
                if (au.m->role != R_HOME) continue;
                // so does a unit that is still inside the factory
                if (on_build_cell(*au.m, *au.o)) continue;
                // the squad stays behind: riflemen that march with the tanks are lost, and the
                // base needs them more than the wave does
                if (au.o->info.cls == 1) continue;
                // so does the guard that was picked to hold the gate
                if (guard_ids.count(au.o->id)) continue;
                // stragglers on their way to the staging point come along: they march to the
                // same goal and arrive together with the rest
                if (cheb(au.o->x, au.o->y, mx, my) > 14 &&
                    !(w.hold_x >= 0 && cheb(au.o->x, au.o->y, w.hold_x, w.hold_y) <= 6)) {
                    continue;
                }
                au.m->role = R_STRIKE;
                ++strike;
                --home;
            }
        }
    } else {
        if (strike_strength >= 6 && w.step_no - w.attack_start > 25) {
            for (const ArmyUnit& au : army) {
                if (au.m->role != R_HOME || au.o->info.cls == 1) continue;
                // the guard holds the gate until the raid is beaten off
                if (guard_ids.count(au.o->id)) continue;
                if (cheb(au.o->x, au.o->y, mx, my) <= 12) {
                    au.m->role = R_STRIKE;
                    ++strike;
                    --home;
                }
            }
        }
        // a wave that has been gutted comes home instead of feeding the defences one by one
        const bool gutted = w.step_no - w.attack_start > 45 &&
                            (strike_strength < 4 || strike_strength * 10 < need * 5);
        if (strike == 0 || gutted || recall) {
            w.attack_cool_until = w.step_no + 150;
            for (const ArmyUnit& au : army) {
                if (au.m->role == R_STRIKE) {
                    au.m->role = R_HOME;
                    ++home;
                    --strike;
                }
            }
            w.attack_active = false;
        }
    }
    (void)strength;
}

// Fighting value of an enemy unit, on the same scale as unit_strength().
inline int enemy_strength(const Enemy& e) {
    if (e.info.cls == 3) return 4;
    if (e.info.cls == 2) {
        if (e.info.flags & TF_SIEGE) return 2;
        if (e.type == "APOC") return 4;
        if (e.type == "HTK" || e.type == "FV" || e.type == "YTNK" || e.type == "DRON") return 2;
        return 3;
    }
    if (e.type == "SHK" || e.type == "BORIS" || e.type == "CLEG" || e.type == "TANY") return 2;
    return 1;
}

// `engage` is false when the army in front of the base is stronger than what we have at home:
// feeding it one tank at a time is how an army is lost, so the units hold at the staging point
// and mass instead.  They still shoot at anything that comes within reach.
inline void handle_home(World& w, OrderBook& ob, const Obj& u, UnitMem& m, bool engage, bool pressed,
                        int inf_stage) {
    const bool inf = u.info.cls == 1;
    // Twelve cells is about as far as the turrets around the refinery reach.  A looser leash let
    // the tanks meet the enemy's army in the open field, eleven to nineteen cells out, where
    // they died one after another without a turret to help them.
    const int leash = 12;
    if (engage && sqdist(u.x, u.y, w.base_x, w.base_y) <= leash * leash) {
        const Enemy* best = nullptr;
        int bd = INT_MAX;
        for (const Enemy& e : w.step.enemies) {
            const int db = sqdist(e.x, e.y, w.base_x, w.base_y);
            const int du = sqdist(e.x, e.y, u.x, u.y);
            // buildings are only worth a walk when they are right next to the unit
            if (e.is_building && du > 12 * 12) continue;
            // Riflemen never leave the range of our own turrets.  A hundred credits of infantry
            // that walks out to meet a tank is a hundred credits thrown away, and one game fed
            // thirty-five of them into the enemy's line while its tanks sat at home.
            // A vehicle never leaves the neighbourhood of the base to meet an enemy either: the
            // tanks that chased a retreating squad across the map died one by one in the enemy's
            // half of it, twelve of them in one game.  What comes inside the range of our own
            // turrets is fought there; a siege launcher that bombards the base from further out
            // is the one thing worth a sortie.
            const bool siege = !e.is_building && (e.info.flags & TF_SIEGE);
            // The leash is on the unit, not on the target: a tank that has left the range of its
            // own turrets does not pick fights, it walks back.  Inside the leash it takes what is
            // within reach of its gun, and a siege launcher that bombards the base from further
            // out is the one thing worth a sortie.
            // A vehicle does not walk out to a target that is beyond the range of our own turrets:
            // twenty-five tanks were lost one at a time that way, seven to fourteen cells from the
            // base, each one marching out alone to meet a raid it could have waited for.  What
            // comes within nine cells of the base, or within six of the tank itself, is fought.
            if (inf ? db > 11 * 11
                    : (db > 9 * 9 && du > 6 * 6 && !(siege && db <= 18 * 18))) continue;
            if (du < bd) {
                bd = du;
                best = &e;
            }
        }
        if (best) {
            order_move(w, ob, u, m, cell_of(best->x, best->y), true);
            return;
        }
    }
    if (inf) {
        // the squad waits inside the turret umbrella instead of at the staging point
        if (inf_stage >= 0 && cheb(u.x, u.y, cell_x(inf_stage), cell_y(inf_stage)) > 3) {
            order_move(w, ob, u, m, inf_stage, false, 10);
        }
        return;
    }
    if (pressed && w.hold_x >= 0) {
        // the army in front of the base is the stronger one, or launchers that outrange the
        // staging point are standing off: wait inside the base instead of walking out
        if (cheb(u.x, u.y, w.hold_x, w.hold_y) > 4) {
            order_move(w, ob, u, m, cell_of(w.hold_x, w.hold_y), false, 10);
        }
        return;
    }
    // A vehicle that has left the leash walks back.  Standing next to the staging point is no
    // reason to stay outside the range of our own turrets, where the unit neither picks a fight
    // nor is safe: three tanks stood fourteen cells out that way while the enemy's rocket
    // launchers shot them one by one.
    const bool out = sqdist(u.x, u.y, w.base_x, w.base_y) > leash * leash;
    if (w.stage_x >= 0 && (out || cheb(u.x, u.y, w.stage_x, w.stage_y) > 6)) {
        order_move(w, ob, u, m, cell_of(w.stage_x, w.stage_y), false, 10);
    }
}

inline void handle_scout(World& w, OrderBook& ob, const Obj& u, UnitMem& m) {
    const int sx = std::clamp(w.en_sx, 0, kN - 1), sy = std::clamp(w.en_sy, 0, kN - 1);
    if (w.scout_spawn_step < 0 && cheb(u.x, u.y, sx, sy) <= 8) w.scout_spawn_step = w.step_no;
    const bool stale = w.step_no - w.scout_goal_step > 40 || w.scout_goal < 0;
    const bool arrived = !stale && cheb(u.x, u.y, cell_x(w.scout_goal), cell_y(w.scout_goal)) <= 6;
    if (stale || arrived) {
        // The spawn comes first: most bases are built right beside it, and the ore field the
        // tables point at can be thirty cells from where the enemy really settled.  Then the
        // field, and then whatever is still unexplored.
        const int esx = w.guess_x(), esy = w.guess_y();
        int goal;
        // enemy units seen far from our own base come first: their base stands next to them
        const bool hint = w.en_seen_x >= 0 && w.step_no - w.en_seen_step < 400 &&
                          cheb(u.x, u.y, w.en_seen_x, w.en_seen_y) > 10;
        if (hint) goal = cell_of(w.en_seen_x, w.en_seen_y);
        else if (w.scout_spawn_step < 0 && cheb(u.x, u.y, sx, sy) > 8) goal = cell_of(sx, sy);
        else if (cheb(u.x, u.y, esx, esy) > 12) goal = cell_of(esx, esy);
        else goal = hunt_goal(w, u.x, u.y);
        w.scout_goal = goal;
        w.scout_goal_step = w.step_no;
    }
    order_move(w, ob, u, m, w.scout_goal, false);
}

inline void handle_ring(World& w, OrderBook& ob, const Obj& u, UnitMem& m) {
    static const int kRing[8][2] = {{11, 0}, {8, 8}, {0, 11}, {-8, 8}, {-11, 0}, {-8, -8}, {0, -11}, {8, -8}};
    if (m.ring_i < 0) m.ring_i = 0;
    while (m.ring_i < 8) {
        const int px = w.base_x + kRing[m.ring_i][0], py = w.base_y + kRing[m.ring_i][1];
        if (inside(px, py) && w.kind[cell_of(px, py)] != kUnknown) {
            ++m.ring_i;
            continue;
        }
        break;
    }
    if (m.ring_i >= 8) {
        m.role = R_HOME;
        return;
    }
    const int px = w.base_x + kRing[m.ring_i][0], py = w.base_y + kRing[m.ring_i][1];
    if (!w.in_playable(px, py) || cheb(u.x, u.y, px, py) <= 3 || (m.ordered && m.stuck >= 25)) {
        ++m.ring_i;
        m.stuck = 0;
        m.ordered = false;
        return;
    }
    order_move(w, ob, u, m, cell_of(px, py), false);
}

// The nearest cell of open ground around a point that can be ordered to right now.
inline int nearest_open(const World& w, int px, int py, int max_r, int margin = 0) {
    int best = -1, bd = INT_MAX;
    for (int r = 0; r <= max_r; ++r) {
        for (int y = py - r; y <= py + r; ++y) {
            for (int x = px - r; x <= px + r; ++x) {
                if (cheb(x, y, px, py) != r || !inside(x, y)) continue;
                const int c = cell_of(x, y);
                if (!w.open_cell(c) || !w.in_playable(x, y)) continue;
                if (margin > 0 && !w.clear_of_bld(x, y, margin)) continue;
                const int d = sqdist(x, y, px, py);
                if (d < bd) {
                    bd = d;
                    best = c;
                }
            }
        }
        if (best >= 0 && r >= 2) break;
    }
    return best;
}

// A unit that is still on its build cell long after the engine should have walked it out is
// inside the factory, where only the cells around the footprint can be reached.  One order at a
// time, to a different cell each time, is the only thing left to try; in between the unit is
// left idle so that the engine can move it out itself.
inline void escape_factory(World& w, OrderBook& ob, const Obj& u, UnitMem& m) {
    if (w.step_no - m.last_order < 30 || !(u.caps & C_MARCH)) return;
    static const int kOff[][2] = {{-1, 2}, {0, 2},  {1, 2},   {3, 2},  {3, 0},  {3, -2}, {0, -2},
                                  {-1, -2}, {-3, -2}, {-3, 0}, {-3, 2}, {2, 3},  {-2, 3}};
    const int n = static_cast<int>(sizeof(kOff) / sizeof(kOff[0]));
    for (int i = 0; i < n; ++i) {
        const int k = (m.fails + i) % n;
        const int x = m.born_x + kOff[k][0], y = m.born_y + kOff[k][1];
        if (!inside(x, y)) continue;
        const int c = cell_of(x, y);
        if (!w.march_ok(x, y) || !(w.flags[c] & F_NOW) || !w.known_passable(c)) continue;
        if (ob.request("march", u.id, x, y)) {
            m.last_order = w.step_no;
            ++m.fails;
        }
        return;
    }
}

inline void handle_military(World& w, OrderBook& ob) {
    w.refresh_ore();
    w.refresh_sectors();
    w.refresh_stage();
    // count separate raids on the base: a base that is attacked again and again needs a thicker
    // shell than one that is left alone
    const bool threat = w.base_threat(22);
    if (threat && !w.raid_open && w.step_no - w.raid_step > 150) ++w.raids;
    if (threat) {
        w.raid_step = w.step_no;
        ++w.threat_steps;
    }
    w.raid_open = threat;

    std::vector<ArmyUnit> army;
    for (const Obj& u : w.step.units) {
        if (!is_fighter(u)) continue;
        auto it = w.units.find(u.id);
        if (it == w.units.end()) continue;
        if (it->second.foreign) continue;  // an enemy unit the referee handed us
        army.push_back({&u, &it->second});
    }
    std::unordered_map<std::string, const Enemy*> enemy_by_id;
    for (const Enemy& e : w.step.enemies) enemy_by_id[e.id] = &e;
    std::unordered_map<std::string, const Obj*> unit_by_id;
    for (const ArmyUnit& au : army) unit_by_id[au.o->id] = au.o;
    std::unordered_map<std::string, std::vector<const Action*>> attacks;
    for (const Action& a : w.step.actions) {
        if (a.kind == "attack" && !a.unit.empty() && !a.target.empty()) attacks[a.unit].push_back(&a);
    }
    // Fighting value of both armies.  Production uses it to decide whether the base can afford to
    // put money into buildings or has to put every credit into tanks.
    int my_str = 0, en_all = 0, en_armor = 0, en_inf = 0;
    for (const ArmyUnit& au : army) {
        if (!factory_stuck(*au.m, *au.o, w.step_no)) my_str += unit_strength(*au.o);
    }
    for (const Enemy& e : w.step.enemies) {
        if (e.is_building || !e.is_combat) continue;
        const int s = enemy_strength(e);
        en_all += s;
        if (e.info.cls == 2) en_armor += s;
        else if (e.info.cls == 1) en_inf += s;
    }
    w.army_str = my_str;
    w.enemy_army_str = en_all;
    w.enemy_armor_str = en_armor;
    w.enemy_inf_str = en_inf;
    // what the enemy base can shoot back with: a tesla coil is worth a tank and a half, the
    // cheap turrets a good infantry squad
    int def_str = 0;
    for (const EnemyBld& b : w.enemy_blds) {
        switch (building_kind(b.type)) {
            case BK_DEFENSE: def_str += contains(b.type, "TESLA") ? 6 : (contains(b.type, "FLAK") ? 1 : 3); break;
            // a factory that is still standing sends a fresh tank into the fight while the wave
            // is on its way: two factories turned a won attack on ice into five dead tanks
            case BK_WAR: def_str += 6; break;
            case BK_BARRACKS: def_str += 2; break;
            default: break;
        }
    }
    w.enemy_def_str = def_str;
    // what our own base can shoot back with, on the same scale
    int my_def = 0;
    for (const Obj& b : w.step.buildings) {
        if (b.bk != BK_DEFENSE) continue;
        my_def += contains(b.type, "TESLA") ? 6 : (contains(b.type, "FLAK") ? 1 : 3);
    }
    w.my_def_str = my_def;
    // Focus fire: a target that several of our units can reach is worth more than the one that is
    // merely nearest to each of them, so the enemy line breaks where it is thinnest.
    std::unordered_map<std::string, int> focus;
    for (const Action& a : w.step.actions) {
        if (a.kind != "attack" || a.target.empty()) continue;
        auto uit = unit_by_id.find(a.unit);
        if (uit == unit_by_id.end()) continue;
        auto eit = enemy_by_id.find(a.target);
        if (eit == enemy_by_id.end()) continue;
        const Obj& u = *uit->second;
        const Enemy& e = *eit->second;
        const int reach = (u.info.flags & TF_SIEGE) ? 20 : 10;
        if (sqdist(u.x, u.y, e.x, e.y) <= reach * reach) ++focus[a.target];
    }

    update_roles(w, army);

    int strike_n = 0, gx = 0, gy = 0;
    for (const ArmyUnit& au : army) {
        if (au.m->role != R_STRIKE) continue;
        ++strike_n;
        gx += au.o->x;
        gy += au.o->y;
    }
    int goal = -1;
    if (strike_n > 0) {
        gx /= strike_n;
        gy /= strike_n;
        goal = strike_goal_cell(w, gx, gy);
    }

    // Is the army at home strong enough to take on what is in front of the base?  If something is
    // already shooting at the buildings there is no choice, but a stronger force further out is
    // left alone until we have massed enough to meet it.
    int home_str = 0, enemy_str = 0;
    bool close_threat = false, pressed = false;
    int ex = 0, ey = 0, en_n = 0;
    for (const ArmyUnit& au : army) {
        if (au.m->role == R_HOME && !on_build_cell(*au.m, *au.o)) home_str += unit_strength(*au.o);
    }
    for (const Enemy& e : w.step.enemies) {
        if (e.is_building || !e.is_combat) continue;
        const int d = sqdist(e.x, e.y, w.base_x, w.base_y);
        if (d > 24 * 24) continue;
        enemy_str += enemy_strength(e);
        ex += e.x;
        ey += e.y;
        ++en_n;
        // once the enemy is inside the range of our own turrets there is no choice any more
        if (d <= 8 * 8) close_threat = true;
        if (d <= 16 * 16) pressed = true;
    }
    const bool engage = close_threat || home_str * 5 >= enemy_str * 4;
    // where the rifle squad stands: five cells from the yard toward the middle of the map, which
    // is inside the range of the turrets around the refinery
    int inf_stage = -1;
    {
        int dx = w.cen_x - w.base_x, dy = w.cen_y - w.base_y;
        const double len = std::sqrt(static_cast<double>(dx) * dx + dy * dy);
        if (len >= 1.0) {
            dx = static_cast<int>(std::lround(dx * 5.0 / len));
            dy = static_cast<int>(std::lround(dy * 5.0 / len));
        }
        // clear of our own footprints: a rifleman that walks under a war factory is gone from the
        // observation until the factory falls
        inf_stage = nearest_open(w, w.base_x + dx, w.base_y + dy, 12, 3);
    }
    w.hold_x = w.hold_y = -1;
    if (pressed && !engage && en_n > 0) {
        const int mx = ex / en_n, my = ey / en_n;
        const int px = w.base_x + (mx > w.base_x ? 4 : (mx < w.base_x ? -4 : 0));
        const int py = w.base_y + (my > w.base_y ? 4 : (my < w.base_y ? -4 : 0));
        const int c = nearest_open(w, px, py, 12, 3);
        if (c >= 0) {
            w.hold_x = cell_x(c);
            w.hold_y = cell_y(c);
        }
    }

    for (const ArmyUnit& au : army) {
        const Obj& u = *au.o;
        UnitMem& m = *au.m;
        // The engine walks a freshly built unit out of its factory by itself: an order given
        // before it has moved off its build cell leaves it inside for the rest of the game.
        if (in_factory(m, u, w.step_no)) continue;
        if (factory_stuck(m, u, w.step_no)) {
            escape_factory(w, ob, u, m);
            continue;
        }
        auto ait = attacks.find(u.id);
        if (ait != attacks.end()) {
            // The engine offers a shot at every enemy anything of ours can see, however far
            // away it is, and taking one sends the unit across the map on its own: the whole
            // army used to leave the base one tank at a time that way.  Only targets within
            // reach of the gun are worth an order.
            const int reach = (u.info.flags & TF_SIEGE) ? 20 : 10;
            const Action* best = nullptr;
            double bs = -1e18;
            for (const Action* a : ait->second) {
                auto eit = enemy_by_id.find(a->target);
                if (eit == enemy_by_id.end()) continue;
                const Enemy& e = *eit->second;
                if (sqdist(u.x, u.y, e.x, e.y) > reach * reach) continue;
                // the garrison fights what comes to the base and lets the rest go; a unit that
                // has wandered out of the leash walks back instead of shooting
                if (m.role == R_HOME &&
                    sqdist(e.x, e.y, w.base_x, w.base_y) > (u.info.cls == 1 ? 12 * 12 : 20 * 20)) continue;
                // A home unit that is outnumbered at the gate does not chase: it holds inside the
                // range of our own turrets and lets the raid come to it.  Chasing a raid ten to
                // fourteen cells out is how twenty-five tanks were lost one at a time in one game
                // while the wave never reached the size it needs.
                const int home_reach = engage ? 14 : 8;
                if (m.role == R_HOME && !(e.info.flags & TF_SIEGE) && !e.is_building &&
                    sqdist(e.x, e.y, w.base_x, w.base_y) > home_reach * home_reach) continue;
                if (m.role == R_HOME && sqdist(u.x, u.y, w.base_x, w.base_y) > 12 * 12) continue;
                double s = attack_score(w, u, e);
                auto fit = focus.find(e.id);
                if (fit != focus.end()) s += 3.0 * std::min(fit->second, 6);
                if (s > bs) {
                    bs = s;
                    best = a;
                }
            }
            if (best && (best->target != m.atk || w.step_no - m.last_order >= 4)) {
                if (ob.candidate(*best)) {
                    m.last_order = w.step_no;
                    m.ordered = false;
                    m.atk = best->target;
                    continue;
                }
            } else if (best) {
                continue;  // already shooting at this target
            }
        }
        switch (m.role) {
            case R_STRIKE:
                if (goal >= 0) order_move(w, ob, u, m, goal, true);
                break;
            case R_HOME: handle_home(w, ob, u, m, engage, pressed, inf_stage); break;
            case R_SCOUT: handle_scout(w, ob, u, m); break;
            case R_RING: handle_ring(w, ob, u, m); break;
            default: break;
        }
    }

    // engineers capture oil derricks first (steady income).  The engine offers a capture order
    // for every capturable building on the map, however far away it is, and taking one from
    // across the map simply walks the engineer into the guns: nine of them died that way in one
    // game.  So an order is only taken for a target that is close, or that nothing is guarding.
    auto bld_pos = [&](const std::string& id, int& x, int& y) {
        for (const Enemy& e : w.step.enemies) {
            if (e.id == id) {
                x = e.x;
                y = e.y;
                return true;
            }
        }
        for (const Obj& n : w.step.neutrals) {
            if (n.id == id) {
                x = n.x;
                y = n.y;
                return true;
            }
        }
        for (const Obj& b : w.step.buildings) {
            if (b.id == id) {
                x = b.x;
                y = b.y;
                return true;
            }
        }
        return false;
    };
    auto oil_owned = [&](int x, int y) {
        for (const Obj& b : w.step.buildings) {
            if (cheb(b.x, b.y, x, y) <= 2) return true;
        }
        return false;
    };
    for (const Obj& u : w.step.units) {
        if (!(u.info.flags & TF_ENG)) continue;
        auto it = w.units.find(u.id);
        if (it == w.units.end() || it->second.foreign) continue;
        UnitMem& m = it->second;
        if (w.step_no - m.last_order >= 10) {
            for (const Action& a : w.step.actions) {
                if (a.kind != "capture" || a.unit != u.id) continue;
                int tx = 0, ty = 0;
                if (!bld_pos(a.target, tx, ty)) continue;
                const bool close = cheb(u.x, u.y, tx, ty) <= 3;
                const bool derrick = !oil_owned(tx, ty) && sqdist(tx, ty, u.x, u.y) < 45 * 45 &&
                                      !w.enemy_near(tx, ty, 8);
                const bool prize = (close || (!w.enemy_near(tx, ty, 7) && sqdist(tx, ty, u.x, u.y) < 30 * 30));
                if (!close && !derrick && !prize) continue;
                if (ob.candidate(a)) {
                    m.last_order = w.step_no;
                    m.ordered = false;
                }
                break;
            }
        }
        if (ob.actor_used(u.id)) continue;
        // nothing worth capturing: stay with the army instead of wandering off
    }
}

// ---------------------------------------------------------------- harvesters
// The engine runs the whole mine -> return -> unload -> mine cycle on its own once a harvester
// has been told to harvest, and every order we send restarts it.  So a harvester is only touched
// when it is demonstrably stuck: its load has not changed for a long time, or it is standing
// still with an empty hold.  Two failure modes get their own treatment:
//   * a load that cannot be sold (no refinery) is left where it is - marching it to ore only
//     keeps it away from the refinery that is about to be built;
//   * a harvest order that raised nothing condemns the patch around its target, because the
//     engine only ever offers candidates within a few cells of the harvester: sitting on a
//     mined-out patch otherwise means trying one empty cell after another all game long.
inline void condemn_ore(World& w, int cell, int fails) {
    if (cell < 0) return;
    const int cx = cell_x(cell), cy = cell_y(cell);
    if (fails >= 3) {
        // the whole neighbourhood of the failure is exhausted: take the connected patch near it
        std::vector<int> stack{cell};
        int n = 0;
        while (!stack.empty() && n < 60) {
            const int c = stack.back();
            stack.pop_back();
            if (w.ore_dead[c]) continue;
            const int x = cell_x(c), y = cell_y(c);
            if (cheb(x, y, cx, cy) > 6) continue;
            w.ore_dead[c] = 1;
            ++n;
            for (int dy = -1; dy <= 1; ++dy) {
                for (int dx = -1; dx <= 1; ++dx) {
                    if ((!dx && !dy) || !inside(x + dx, y + dy)) continue;
                    const int nc = cell_of(x + dx, y + dy);
                    if (!w.ore_dead[nc] && w.is_ore(nc)) stack.push_back(nc);
                }
            }
        }
        return;
    }
    const int r = fails >= 2 ? 3 : 1;
    for (int y = cy - r; y <= cy + r; ++y) {
        for (int x = cx - r; x <= cx + r; ++x) {
            if (!inside(x, y)) continue;
            const int c = cell_of(x, y);
            if (w.is_ore(c)) w.ore_dead[c] = 1;
        }
    }
}

inline void handle_harvesters(World& w, OrderBook& ob) {
    const Obj* refn = nullptr;
    for (const Obj& b : w.step.buildings) {
        if (b.bk == BK_REFINERY) {
            refn = &b;
            break;
        }
    }
    // a cell another harvester is working, or is already walking to, only jams the second one
    auto taken = [&](int x, int y, const Obj& self) {
        for (const Obj& o : w.step.units) {
            if (&o == &self || !(o.info.flags & TF_HARV)) continue;
            if (cheb(o.x, o.y, x, y) <= 1) return true;
        }
        for (const auto& kv : w.units) {
            const UnitMem& om = kv.second;
            if (kv.first == self.id || !om.harv_march || om.harv_goal < 0) continue;
            if (cheb(cell_x(om.harv_goal), cell_y(om.harv_goal), x, y) <= 2) return true;
        }
        return false;
    };
    for (const Obj& u : w.step.units) {
        if (!(u.info.flags & TF_HARV)) continue;
        auto it = w.units.find(u.id);
        if (it == w.units.end() || it->second.foreign) continue;
        UnitMem& m = it->second;
        // the engine is still walking a freshly built harvester out of the factory
        if (in_factory(m, u, w.step_no)) continue;
        // did the last harvest order pay off?
        if (m.harv_cell >= 0 && w.step_no - m.harv_step >= 45) {
            if (m.cargo != m.harv_cargo) {
                m.harv_fails = 0;
            } else if (!taken(cell_x(m.harv_cell), cell_y(m.harv_cell), u)) {
                condemn_ore(w, m.harv_cell, ++m.harv_fails);
            }
            m.harv_cell = -1;
        }
        // a march to a fresh field ends with a harvest order on arrival
        bool arrived_empty = false;
        if (m.harv_march) {
            const bool arrived = cheb(u.x, u.y, cell_x(m.harv_goal), cell_y(m.harv_goal)) <= 2;
            if (arrived) {
                m.harv_march = false;
                m.cargo_step = std::min(m.cargo_step, w.step_no - 60);
                m.last_order = std::min(m.last_order, w.step_no - 20);
                arrived_empty = true;
            } else if (m.stuck >= 14 || w.step_no - m.last_order > 120) {
                // the field could not be reached: stop walking into the same wall
                m.harv_march = false;
                m.cargo_step = std::min(m.cargo_step, w.step_no - 60);
                if (m.stuck >= 14) condemn_ore(w, m.harv_goal, 1);
            } else {
                continue;
            }
        }
        if (w.step_no - m.last_order < 20) continue;
        const long long age = w.step_no - m.cargo_step;
        const bool stale = (age >= 60 && m.stuck >= 12) || age >= 110;
        const bool idle_empty = m.cargo <= 0 && m.stuck >= 12 && age >= 15;
        if (!stale && !idle_empty) continue;
        // a load that cannot be sold anywhere stays put
        if (m.cargo >= 20) {
            if (!refn) continue;
            // queueing at the dock or on the way home: the engine has it under control
            if (cheb(u.x, u.y, refn->x, refn->y) <= 4 || m.stuck < 30) continue;
            int gx = -1, gy = -1;
            if ((u.caps & C_MARCH) && w.dock_cell(*refn, u, gx, gy)) {
                if (ob.request("march", u.id, gx, gy)) {
                    m.last_order = w.step_no;
                    m.ordered = true;
                }
            }
            continue;
        }
        const Action* best = nullptr;
        long long bd = LLONG_MAX;
        int live = 0;
        for (const Action& a : w.step.actions) {
            if (a.kind != "harvest" || a.unit != u.id) continue;
            long long d = 20000;
            if (a.x >= 0) {
                const int c = cell_of(a.x, a.y);
                if (w.ore_dead[c] || (w.flags[c] & F_BLD)) continue;
                ++live;
                if (taken(a.x, a.y, u)) continue;      // somebody else is already working it
                d = sqdist(a.x, a.y, u.x, u.y);
                if (!w.is_ore(c)) d += 10000;          // a cell we do not believe holds ore
                if (!w.ore_static[c]) d += 3000;       // map-file fields are the big ones
            }
            if (d < bd) {
                bd = d;
                best = &a;
            }
        }
        if (best) {
            if (ob.candidate(*best)) {
                m.last_order = w.step_no;
                m.harv_cell = best->x >= 0 ? cell_of(best->x, best->y) : -1;
                m.harv_step = w.step_no;
                m.harv_cargo = m.cargo;
            }
            continue;
        }
        if (live > 0) continue;  // the field is fine, another harvester is just standing on it
        // standing on the field and the engine has nothing to offer: it is mined out
        if (arrived_empty) condemn_ore(w, m.harv_goal, ++m.harv_fails);
        // nothing worth harvesting here: walk to the nearest field that still holds ore, but
        // never to the far side of the map or into the enemy's guns
        int goal = -1;
        long long gs = LLONG_MAX;
        for (int c : w.ore) {
            const int cx = cell_x(c), cy = cell_y(c);
            if (cheb(cx, cy, u.x, u.y) <= 2) continue;  // already there and it is no good
            if (!w.march_ok(cx, cy)) continue;
            if (sqdist(cx, cy, w.base_x, w.base_y) > 45 * 45) continue;
            if (w.enemy_near(cx, cy, 8)) continue;
            long long s = sqdist(cx, cy, u.x, u.y);
            if (!w.ore_static[c]) s += 3000;
            if (taken(cx, cy, u)) s += 5000;
            if (s < gs) {
                gs = s;
                goal = c;
            }
        }
        if (goal >= 0 && (u.caps & C_MARCH)) {
            if (ob.request("march", u.id, cell_x(goal), cell_y(goal))) {
                m.last_order = w.step_no;
                m.ordered = true;
                m.harv_march = true;
                m.harv_goal = goal;
            }
        }
    }
}
}  // namespace polaris
