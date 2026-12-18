#include "combat.h"
#include "macro.h"

#include <algorithm>
#include <climits>
#include <cmath>

namespace volk {

static long long cell_key(int x, int y) {
    return static_cast<long long>(y) * kMapSize + x;
}

void update_intel(Brain& b) {
    for (const auto& e : b.enemies) {
        const long long k = cell_key(e.x, e.y);
        auto it = b.contacts.find(k);
        if (it == b.contacts.end()) {
            Contact c;
            c.type = e.type;
            c.category = e.category;
            c.x = e.x;
            c.y = e.y;
            c.health = e.health;
            c.last_tick = b.tick;
            c.seen_count = 1;
            b.contacts.emplace(k, std::move(c));
        } else {
            it->second.type = e.type;
            it->second.category = e.category;
            it->second.health = e.health;
            it->second.last_tick = b.tick;
            ++it->second.seen_count;
        }
        // Remember where enemy buildings are as the likely enemy base.
        if (e.category == "building" || is_construction(e.type) ||
            is_war_factory(e.type) || is_refinery(e.type)) {
            if (b.enemy_base_x < 0 ||
                manhattan(e.x, e.y, b.base_x >= 0 ? b.base_x : e.x,
                          b.base_y >= 0 ? b.base_y : e.y) >
                    manhattan(b.enemy_base_x, b.enemy_base_y,
                              b.base_x >= 0 ? b.base_x : e.x,
                              b.base_y >= 0 ? b.base_y : e.y)) {
                b.enemy_base_x = e.x;
                b.enemy_base_y = e.y;
                b.enemy_base_tick = b.tick;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Target value: prioritize economy/production buildings and fragile units.
// ---------------------------------------------------------------------------
// Garrisonable civilian structures occupied by the enemy shrug off tank
// cannon fire; identify them so armor does not waste shots on them.
static bool is_garrison_house(SV t) {
    return t.rfind("CAMORR", 0) == 0 || t.rfind("CAMSC", 0) == 0;
}

static int target_score(const Obj& e, int from_x, int from_y,
                        bool armored_shooter) {
    int score = 100;
    const SV t = e.type;
    if (is_construction(t)) score += 1000;
    else if (is_war_factory(t)) score += 600;
    else if (is_refinery(t)) score += 500;
    else if (is_barracks(t)) score += 350;
    else if (is_lab(t)) score += 350;
    else if (is_power(t)) score += 200;
    else if (is_defense(t)) score += 150;
    else if (e.category == "building") score += 120;
    else if (e.category == "infantry") score += 60;
    else if (e.category == "vehicle") score += 80;
    if (is_harvester(t)) score += 250;
    if (is_engineer(t)) score += 150;
    if (is_dog(t)) score += 40;
    // Siege artillery (V3 launchers, Dreadnoughts) must die first in a fight.
    if (t == "V3" || t == "V3ROCKET" || t == "DRED" || t == "ZEP")
        score += 400;
    // Armor strongly prefers armor/buildings over dug-in infantry; tanks
    // shooting rocketeers/garrisons lose trades badly.
    if (armored_shooter) {
        if (e.category == "vehicle") score += 200;
        if (e.category == "infantry") score -= 400;
        if (is_garrison_house(t)) score -= 100000;
        // Harvesters and siege units are priority vehicle kills.
        if (is_harvester(t)) score += 100;
    }
    // Prefer wounded targets.
    if (e.health > 0) score += (100 - e.health) * 2;
    // Mild distance preference so units engage the closest valid target.
    const int d2 = dist2(from_x, from_y, e.x, e.y);
    score -= std::min(60, d2 / 40);
    return score;
}

static const Obj* best_visible_enemy_armored(const Brain& b, int x, int y,
                                             bool armored) {
    const Obj* best = nullptr;
    int best_score = -1000000;
    for (const auto& e : b.enemies) {
        const int s = target_score(e, x, y, armored);
        if (s > best_score) { best_score = s; best = &e; }
    }
    return best;
}

// One shared focus target for the whole armored force, evaluated from the
// army's centroid so every tank fires at the same enemy instead of spreading.
// Armor never wastes cannon volleys on occupied civilian structures.
static const Obj* group_focus_target(const Brain& b, int cx, int cy) {
    const Obj* best = nullptr;
    int best_score = -1000000;
    for (const auto& e : b.enemies) {
        if (is_garrison_house(e.type)) continue;
        const int s = target_score(e, cx, cy, true);
        if (s > best_score) { best_score = s; best = &e; }
    }
    return best;
}

// The most valuable remembered contact (for pushing through the fog).
static const Contact* best_memory_target(const Brain& b) {
    const Contact* best = nullptr;
    int best_score = -1000000;
    for (const auto& [k, c] : b.contacts) {
        (void)k;
        const long long age = b.tick - c.last_tick;
        if (age > 2400) continue;  // forget very stale intel (~7 min)
        int score = 100;
        if (is_construction(c.type)) score += 1000;
        else if (is_war_factory(c.type)) score += 600;
        else if (is_refinery(c.type)) score += 500;
        else if (c.category == "building") score += 200;
        else if (is_harvester(c.type)) score += 150;
        score -= static_cast<int>(age / 20);
        if (score > best_score) { best_score = score; best = &c; }
    }
    return best;
}

// ---------------------------------------------------------------------------
// Scouting: early-game exploration with the first dog/infantry, otherwise the
// MCV's starting area is already known. Waypoints fan out toward map corners.
// ---------------------------------------------------------------------------
// Spiral of increasing-range scouting waypoints around the base; the scout
// walks outward, revealing ground (and buildable cells) as it goes.
static void scouting_waypoint(const Brain& b, int idx, int& tx, int& ty) {
    static const int ring[][2] = {
        {1, 0}, {0, 1}, {-1, 0}, {0, -1},
        {1, 1}, {-1, 1}, {-1, -1}, {1, -1},
        {2, 0}, {0, 2}, {-2, 0}, {0, -2},
        {2, 2}, {-2, 2}, {-2, -2}, {2, -2},
        {3, 1}, {1, 3}, {-3, 1}, {-1, 3},
        {-3, -1}, {-1, -3}, {3, -1}, {1, -3}};
    const int k = ring[idx % 24][0];
    const int m = ring[idx % 24][1];
    const int radius = 30 + 18 * (idx / 24);
    int bx = b.base_x >= 0 ? b.base_x : 256;
    int by = b.base_y >= 0 ? b.base_y : 256;
    tx = std::clamp(bx + k * radius, 12, 500);
    ty = std::clamp(by + m * radius, 12, 500);
}

static void run_scout(Brain& b, OrderBook& book) {
    if (b.tick > 2600) return;  // army takes over later

    // Detect a ready building with no placement candidate (cramped base).
    bool ready_no_place = false;
    for (const auto& p : b.prod) {
        if (p.state != "ready") continue;
        bool has_place = false;
        for (const auto& a : b.actions)
            if (a.kind == "place" && a.type == p.type) { has_place = true; break; }
        if (!has_place) { ready_no_place = true; break; }
    }
    if (ready_no_place) {
        if (b.placement_stuck_since < 0) b.placement_stuck_since = b.tick;
    } else {
        b.placement_stuck_since = -1;
    }
    const bool stuck = b.placement_stuck_since >= 0 &&
                       b.tick - b.placement_stuck_since > 25;

    const Obj* scout = nullptr;
    for (const auto& u : b.units) if (is_dog(u.type)) { scout = &u; break; }
    if (!scout)
        for (const auto& u : b.units)
            if (u.category == "infantry" && !is_engineer(u.type)) { scout = &u; break; }
    if (!scout) return;
    if (book.actor_used(scout->id)) return;

    // Re-command on a fixed cadence regardless of whether the previous
    // destination was reached; on cramped maps the scout may never path to a
    // distant waypoint, and waiting on it would freeze exploration.
    auto last = b.move_order_tick.find(scout->id);
    const long long cadence = stuck ? 45 : 90;
    if (last != b.move_order_tick.end() && b.tick - last->second < cadence)
        return;

    // When placement is stuck, sweep tighter rings quickly to reveal adjacent
    // buildable ground instead of marching far across the map.
    const int idx = stuck ? static_cast<int>(b.tick / 45)
                          : static_cast<int>(b.tick / 90);
    int tx, ty;
    if (stuck) {
        static const int tight[][2] = {
            {1, 0}, {0, 1}, {-1, 0}, {0, -1},
            {1, 1}, {-1, 1}, {-1, -1}, {1, -1}};
        const int r = 12 + 6 * (idx / 8);
        tx = std::clamp(b.base_x + tight[idx % 8][0] * r, 12, 500);
        ty = std::clamp(b.base_y + tight[idx % 8][1] * r, 12, 500);
    } else {
        scouting_waypoint(b, idx, tx, ty);
    }

    // Prefer an engine-provided long-range march (legal into fog).
    const Act* best = nullptr;
    int best_d = INT32_MAX;
    for (const auto& a : b.actions) {
        if (a.unit != scout->id) continue;
        if (a.kind != "attack_march" && a.kind != "march" &&
            a.kind != "attack_move" && a.kind != "move")
            continue;
        if (!b.is_explored(a.x, a.y) &&
            !(a.kind == "attack_march" || a.kind == "march"))
            continue;
        const int d = manhattan(a.x, a.y, tx, ty);
        if (d < best_d) { best_d = d; best = &a; }
    }
    if (best && book.add_action(*best)) {
        b.move_order_x[scout->id] = best->x;
        b.move_order_y[scout->id] = best->y;
        b.move_order_tick[scout->id] = b.tick;
        b.last_scout_tick = b.tick;
    }
}

// Choose an engine-offered movement candidate of `kind` for `actor` whose
// destination is closest to (tx,ty), restricted to explored cells.
static const Act* nearest_move_action(const Brain& b, SV actor, SV kind,
                                      int tx, int ty) {
    const Act* best = nullptr;
    int best_d = INT32_MAX;
    for (const auto& a : b.actions) {
        if (a.kind != kind || a.unit != actor) continue;
        if (!b.is_explored(a.x, a.y)) continue;
        const int d = manhattan(a.x, a.y, tx, ty);
        if (d < best_d) { best_d = d; best = &a; }
    }
    return best;
}

// ---------------------------------------------------------------------------
// Base defense: any enemy close to our buildings pulls nearby army home.
// ---------------------------------------------------------------------------
static bool base_under_attack(const Brain& b, int& threat_x, int& threat_y,
                              int& threat_count) {
    if (b.base_x < 0) return false;
    int cx = 0, cy = 0, n = 0;
    for (const auto& e : b.enemies) {
        if (e.category == "building") continue;
        // Only armed/close contacts count as an actual assault on the base.
        const int d = manhattan(e.x, e.y, b.base_x, b.base_y);
        if (d <= 22) {
            cx += e.x; cy += e.y; ++n;
        }
    }
    if (n == 0) return false;
    threat_x = cx / n;
    threat_y = cy / n;
    threat_count = n;
    return true;
}

// ---------------------------------------------------------------------------
// Main combat driver.
// ---------------------------------------------------------------------------
void run_combat(Brain& b, OrderBook& book) {
    update_intel(b);
    if (opening_phase(b)) return;

    int threat_x = 0, threat_y = 0, threat_count = 0;
    const bool defending = base_under_attack(b, threat_x, threat_y, threat_count);

    // Army composition and concentration. A scattered force that trickles in
    // gets defeated piecemeal, so a wave only commits when most armor is near
    // the rally point (or the base is directly threatened).
    int army = 0;
    int army_cx = 0, army_cy = 0;
    for (const auto& u : b.units) {
        if (u.category == "vehicle" && is_combat_vehicle(u.type)) {
            ++army;
            army_cx += u.x;
            army_cy += u.y;
        }
    }
    if (army) { army_cx /= army; army_cy /= army; }

    int concentrated = 0;
    const int cx0 = b.rally_x >= 0 ? b.rally_x : b.base_x;
    const int cy0 = b.rally_y >= 0 ? b.rally_y : b.base_y;
    if (b.base_x >= 0) {
        for (const auto& u : b.units) {
            if (u.category == "vehicle" && is_combat_vehicle(u.type) &&
                manhattan(u.x, u.y, cx0, cy0) <= 8)
                ++concentrated;
        }
    } else {
        concentrated = army;
    }
    const bool enough_army =
        army >= 8 || (b.tick > 3000 && army >= 6) || (b.tick > 5500 && army >= 4);
    const bool concentrated_enough =
        army <= 2 || concentrated * 10 >= army * 8;  // >=80% near rally
    const bool wave_ready =
        (enough_army && concentrated_enough) || defending;
    // Infantry only marches out with a genuinely strong armored core;
    // otherwise it stays in the base garrison where it trades efficiently.
    const bool infantry_wave = wave_ready && army >= 8;

    // Closest currently-visible enemy structure, so a wave advances on the
    // enemy's real front line even when their construction yard is hidden.
    int vis_bx = -1, vis_by = -1, vis_bd = INT32_MAX;
    if (b.base_x >= 0) {
        for (const auto& e : b.enemies) {
            if (e.category != "building") continue;
            const int dd = manhattan(e.x, e.y, b.base_x, b.base_y);
            if (dd < vis_bd) { vis_bd = dd; vis_bx = e.x; vis_by = e.y; }
        }
    }

    // Determine the push target for this phase.
    int push_x = -1, push_y = -1;
    bool have_push = false;
    if (defending) {
        push_x = threat_x; push_y = threat_y; have_push = true;
    } else if (wave_ready) {
        if (b.enemy_base_x >= 0 && b.tick - b.enemy_base_tick < 3600) {
            push_x = b.enemy_base_x; push_y = b.enemy_base_y; have_push = true;
        } else if (const Contact* m = best_memory_target(b)) {
            push_x = m->x; push_y = m->y; have_push = true;
        }
        // Prefer a visible enemy structure when it is closer than the memory
        // target, so the force pushes the actual front instead of wandering.
        if (vis_bx >= 0 &&
            (!have_push ||
             manhattan(vis_bx, vis_by, b.base_x, b.base_y) <
                 manhattan(push_x, push_y, b.base_x, b.base_y) + 6)) {
            push_x = vis_bx; push_y = vis_by; have_push = true;
        }
        if (!have_push && b.base_x >= 0) {
            push_x = std::clamp(512 - b.base_x, 24, 488);
            push_y = std::clamp(512 - b.base_y, 24, 488);
            have_push = true;
        }
        if (have_push && (b.attack_wave_count == 0 ||
                          b.tick - b.last_attack_wave_tick > 600)) {
            ++b.attack_wave_count;
            b.last_attack_wave_tick = b.tick;
        }
    }

    // Shared focus target for the armored force (group focus fire).
    const Obj* focus = nullptr;
    if (army > 0) focus = group_focus_target(b, army_cx, army_cy);

    // The first dog is reserved for early scouting (handled by run_scout).
    std::string scout_id;
    if (b.tick < 2600) {
        for (const auto& u : b.units)
            if (is_dog(u.type)) { scout_id = u.id; break; }
    }

    // ---- per-unit micro ----
    for (const auto& u : b.units) {
        if (book.actor_used(u.id)) continue;
        const bool combat_vehicle =
            u.category == "vehicle" && is_combat_vehicle(u.type);
        const bool combat_infantry =
            u.category == "infantry" && !is_engineer(u.type);
        if (!combat_vehicle && !combat_infantry) continue;
        if (u.id == scout_id) continue;  // leave the scout to run_scout

        // 0) Retreat only critical vehicles that are still mustering and far
        // from home. Retreating mid-battle scatters the blob and feeds focus
        // fire, so a committed wave always stands and fights.
        const bool hurt = u.health > 0 && u.health <= 15 && combat_vehicle;
        if (hurt && !wave_ready && b.base_x >= 0 &&
            manhattan(u.x, u.y, b.base_x, b.base_y) > 10) {
            if (const Act* home = nearest_move_action(b, u.id, "attack_move",
                                                      b.base_x, b.base_y)) {
                if (book.add_action(*home)) {
                    b.last_order[u.id] = b.tick;
                    continue;
                }
            }
        }

        const int guard_x = b.rally_x >= 0 ? b.rally_x : b.base_x;
        const int guard_y = b.rally_y >= 0 ? b.rally_y : b.base_y;
        const bool out_of_rally =
            combat_vehicle && !wave_ready &&
            manhattan(u.x, u.y, guard_x, guard_y) > 8;

        // 1) Visible target. A committed wave uses the shared focus; mustering
        // armor independently picks its closest in-range contact so it never
        // walks toward a distant structure.
        const Obj* target = nullptr;
        if (combat_vehicle && wave_ready) {
            target = focus;
        }
        if (!target)
            target = best_visible_enemy_armored(b, u.x, u.y, combat_vehicle);
        bool engaged = false;
        if (target && !out_of_rally) {
            // Mustering units hold the rally point: they only fire at mobile
            // enemies already inside weapon range and never walk toward a
            // distant structure, so the whole blob stays intact until a wave.
            const int self_range = manhattan(target->x, target->y, u.x, u.y);
            const int range = combat_infantry ? 6 : 7;
            const bool in_weapon_range = self_range <= range;
            const bool mobile = target->category != "building";
            const bool hold_fight =
                in_weapon_range && (mobile || wave_ready);
            const bool may_fight = wave_ready || hold_fight;
            if (may_fight) {
                for (const auto& a : b.actions) {
                    if (a.kind == "attack" && a.unit == u.id &&
                        a.target == target->id) {
                        if (book.add_action(a)) { engaged = true; break; }
                    }
                }
                // A committed wave may switch to any valid attack candidate.
                if (!engaged && wave_ready) {
                    for (const auto& a : b.actions) {
                        if (a.kind == "attack" && a.unit == u.id) {
                            if (book.add_action(a)) { engaged = true; break; }
                        }
                    }
                }
            }
        }
        if (engaged) continue;

        // Re-command movement only if the unit is not already travelling to a
        // previous destination: either it never got an order, it has reached
        // the ordered area, or enough time passed that it must be stuck.
        auto needs_move_order = [&](int dest_x, int dest_y) -> bool {
            auto it = b.move_order_tick.find(u.id);
            if (it == b.move_order_tick.end()) return true;
            const long long age = b.tick - it->second;
            if (age > 90) return true;  // assume stuck / destination lost
            const int ox = b.move_order_x[u.id];
            const int oy = b.move_order_y[u.id];
            // Still far from where we sent it: let the pathfinder work.
            if (manhattan(u.x, u.y, ox, oy) > 4) return false;
            // It arrived; re-command only if the goal itself moved noticeably.
            return manhattan(ox, oy, dest_x, dest_y) > 5;
        };
        auto record_move = [&](int dest_x, int dest_y) {
            b.move_order_x[u.id] = dest_x;
            b.move_order_y[u.id] = dest_y;
            b.move_order_tick[u.id] = b.tick;
            b.last_order[u.id] = b.tick;
        };

        // 2) No visible target. A committed wave pushes; uncommitted forces
        // rally at the open mustering point so the blob forms before pushing.
        if (!wave_ready && combat_vehicle && b.rally_x >= 0) {
            const int rx = b.rally_x;
            const int ry = b.rally_y;
            const int d_rally = manhattan(u.x, u.y, rx, ry);
            // A tank that wandered out of the rally ring is forced back first,
            // even if it can see enemies — this keeps the force together. The
            // normal settle throttle is bypassed so stragglers reliably return.
            if (out_of_rally && d_rally > 4) {
                if (const Act* hold = nearest_move_action(
                        b, u.id, "attack_move", rx, ry)) {
                    if (book.add_action(*hold)) record_move(rx, ry);
                }
            } else if (!engaged && d_rally > 4 && needs_move_order(rx, ry)) {
                if (const Act* hold = nearest_move_action(
                        b, u.id, "attack_move", rx, ry)) {
                    if (book.add_action(*hold)) record_move(rx, ry);
                }
            }
            continue;
        }

        if (have_push && (combat_vehicle ||
                          (combat_infantry && infantry_wave))) {
            if (!needs_move_order(push_x, push_y)) continue;
            // Prefer engine-provided attack_move candidate near push target.
            if (const Act* best_am = nearest_move_action(
                    b, u.id, "attack_move", push_x, push_y)) {
                if (book.add_action(*best_am)) { record_move(push_x, push_y); continue; }
            }
            // Long-range march into fog is legal for an explored end cell.
            if (u.has_cap("attack_march") && b.is_explored(push_x, push_y)) {
                if (book.add_id(req_attack_march(b.tick, u.id, push_x, push_y))) {
                    record_move(push_x, push_y);
                    continue;
                }
            }
            if (u.has_cap("attack_move") && b.is_explored(push_x, push_y)) {
                if (book.add_id(req_attack_move(b.tick, u.id, push_x, push_y))) {
                    record_move(push_x, push_y);
                    continue;
                }
            }
            // Target cell still black-masked: send the force toward the nearest
            // explored frontier cell instead of issuing an illegal request.
            if (u.has_cap("attack_move")) {
                if (const Act* step = nearest_move_action(b, u.id, "attack_move",
                                                          u.x, u.y)) {
                    if (book.add_action(*step)) record_move(step->x, step->y);
                }
            }
            continue;
        }

        // 3) Infantry not in a wave: occupy nearby civilian structures for
        // defensive cover (the engine only offers garrison when in range).
        if (combat_infantry && !wave_ready) {
            for (const auto& a : b.actions) {
                if (a.kind == "garrison" && a.unit == u.id) {
                    if (book.add_action(a)) break;
                }
            }
        }
    }

    run_scout(b, book);
}

// ---------------------------------------------------------------------------
// Harvester handling: keep them harvesting; pull them home when the base is
// threatened and they are being shot.
// ---------------------------------------------------------------------------
void run_harvesters(Brain& b, OrderBook& book) {
    if (b.count_building(is_refinery) == 0) return;

    int ref_x = -1, ref_y = -1, ref_d = INT32_MAX;
    for (const auto& bl : b.buildings) {
        if (!is_refinery(bl.type)) continue;
        for (const auto& u : b.units) {
            if (!is_harvester(u.type)) continue;
            const int dd = manhattan(bl.x, bl.y, u.x, u.y);
            if (dd < ref_d) { ref_d = dd; ref_x = bl.x; ref_y = bl.y; }
        }
    }

    for (const auto& u : b.units) {
        if (!is_harvester(u.type)) continue;
        if (book.actor_used(u.id)) continue;

        const bool full = u.cargo >= 35;
        const int d_ref = ref_x >= 0 ? manhattan(u.x, u.y, ref_x, ref_y) : 99;

        // Detect a full hauler that is not moving (stuck before the dock).
        const int lx = b.harv_last_x.count(u.id) ? b.harv_last_x[u.id] : u.x;
        const int ly = b.harv_last_y.count(u.id) ? b.harv_last_y[u.id] : u.y;
        const bool stationary = (lx == u.x && ly == u.y);
        if (full && stationary) {
            if (!b.harv_stuck_tick.count(u.id))
                b.harv_stuck_tick[u.id] = b.tick;
        } else {
            b.harv_stuck_tick.erase(u.id);
        }
        b.harv_last_x[u.id] = u.x;
        b.harv_last_y[u.id] = u.y;

        const long long stuck_for =
            b.harv_stuck_tick.count(u.id) ? b.tick - b.harv_stuck_tick[u.id] : 0;

        // Recovery only for a full hauler that has stayed stationary for a
        // long time (failed auto-return or blocked dock). Re-issuing harvest
        // re-routes it through a free refinery dock; nudging with move is the
        // last resort when no harvest action exists. Rare and slow, so the
        // engine's normal auto-cycle is never disturbed.
        if (full && stuck_for > 120 && b.tick % 60 == 0) {
            bool did = false;
            for (const auto& a : b.actions) {
                if (a.kind == "harvest" && a.unit == u.id) {
                    if (book.add_action(a)) {
                        b.harv_stuck_tick.erase(u.id);
                        did = true;
                    }
                    break;
                }
            }
            if (!did && d_ref > 2) {
                if (const Act* home = nearest_move_action(
                        b, u.id, "move", ref_x, ref_y)) {
                    if (book.add_action(*home))
                        b.harv_stuck_tick.erase(u.id);
                }
            }
            continue;
        }
        (void)stuck_for;

        const bool assigned = b.harvest_assigned.count(u.id) > 0;
        // Empty/idle hauler: make sure it has a harvest destination.
        if (!full && (!assigned || b.tick % 100 == 0)) {
            for (const auto& a : b.actions) {
                if (a.kind == "harvest" && a.unit == u.id) {
                    if (book.add_action(a)) {
                        b.harvest_assigned.insert(u.id);
                        break;
                    }
                }
            }
        }
    }
}

}  // namespace volk
