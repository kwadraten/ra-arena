#include "bot_state.hpp"

#include <cmath>

namespace valkyrie {

namespace {

bool can_issue_nav(const BotState& s, const std::string& id, int min_interval = 4) {
    auto it = s.last_order_tick.find(id);
    if (it == s.last_order_tick.end()) return true;
    return (s.tick - it->second) >= min_interval;
}

const ActionInfo* find_unit_action_target(const BotState& s, const std::string& unit_id,
                                          std::string_view kind, const std::string& target_id) {
    auto it = s.actions_by_unit.find(unit_id);
    if (it == s.actions_by_unit.end()) return nullptr;
    for (int idx : it->second) {
        const ActionInfo& a = s.actions[idx];
        if (a.kind == kind && a.target == target_id) return &a;
    }
    return nullptr;
}

const ActionInfo* find_unit_action_kind(const BotState& s, const std::string& unit_id,
                                        std::string_view kind) {
    auto it = s.actions_by_unit.find(unit_id);
    if (it == s.actions_by_unit.end()) return nullptr;
    for (int idx : it->second) {
        if (s.actions[idx].kind == kind) return &s.actions[idx];
    }
    return nullptr;
}

bool issue_move_or_march(BotState& s, OrderBook& book, const UnitInfo& u, Point dst, bool attack) {
    if (!book.actor_free(u.id)) return false;
    if (!is_aircraft_unit(u.type)) {
        bool water_only = is_naval_unit(u.type) && !is_amphibious_unit(u.type);
        dst = s.clear_approach_cell(dst, u.pos(), water_only);
    }
    dst.x = std::clamp(dst.x, 1, 510);
    dst.y = std::clamp(dst.y, 1, 510);
    if (attack) {
        if (u.has_cap("attack_march")) {
            if (book.push_raw_actor(u.id, ra_arena::request::attack_march(s.tick, u.id, dst.x, dst.y))) {
                s.last_order_tick[u.id] = s.tick;
                return true;
            }
        }
        if (u.has_cap("attack_move")) {
            if (book.push_raw_actor(u.id, ra_arena::request::attack_move(s.tick, u.id, dst.x, dst.y))) {
                s.last_order_tick[u.id] = s.tick;
                return true;
            }
        }
    }
    if (u.has_cap("march")) {
        if (book.push_raw_actor(u.id, ra_arena::request::march(s.tick, u.id, dst.x, dst.y))) {
            s.last_order_tick[u.id] = s.tick;
            return true;
        }
    }
    if (u.has_cap("move")) {
        if (book.push_raw_actor(u.id, ra_arena::request::move(s.tick, u.id, dst.x, dst.y))) {
            s.last_order_tick[u.id] = s.tick;
            return true;
        }
    }
    auto it = s.actions_by_unit.find(u.id);
    if (it != s.actions_by_unit.end()) {
        int best_idx = -1, best_d2 = std::numeric_limits<int>::max();
        for (int idx : it->second) {
            const ActionInfo& a = s.actions[idx];
            if ((a.kind == "move" || a.kind == "attack_move") && a.has_xy) {
                int d2 = dist2({a.x, a.y}, dst);
                if (d2 < best_d2) { best_d2 = d2; best_idx = idx; }
            }
        }
        if (best_idx >= 0 && book.push_candidate_actor(s.actions[best_idx])) {
            s.last_order_tick[u.id] = s.tick;
            return true;
        }
    }
    return false;
}

Point nearest_water_cell(const BotState& s, Point target, int max_radius = 22) {
    if (s.map.is_water(target.x, target.y)) return target;
    Point best = target;
    int best_d2 = std::numeric_limits<int>::max();
    for (int r = 1; r <= max_radius; ++r) {
        for (int dy = -r; dy <= r; dy += (r > 6 ? 2 : 1)) {
            for (int dx = -r; dx <= r; dx += (r > 6 ? 2 : 1)) {
                if (std::abs(dx) != r && std::abs(dy) != r) continue;
                int nx = target.x + dx, ny = target.y + dy;
                if (!MapMemory::in_bounds(nx, ny)) continue;
                if (s.map.is_water(nx, ny)) {
                    int d2 = dx * dx + dy * dy;
                    if (d2 < best_d2) { best_d2 = d2; best = {nx, ny}; }
                }
            }
        }
        if (best_d2 < std::numeric_limits<int>::max()) return best;
    }
    return best;
}

Point nearest_land_cell(const BotState& s, Point target, int max_radius = 12) {
    if (s.map.is_land(target.x, target.y) && !s.map.obstructed[target.y * MapMemory::kSide + target.x]) {
        return target;
    }
    Point best = target;
    int best_d2 = std::numeric_limits<int>::max();
    for (int r = 1; r <= max_radius; ++r) {
        for (int dy = -r; dy <= r; ++dy) {
            for (int dx = -r; dx <= r; ++dx) {
                if (std::abs(dx) != r && std::abs(dy) != r) continue;
                int nx = target.x + dx, ny = target.y + dy;
                if (!MapMemory::in_bounds(nx, ny)) continue;
                int idx = ny * MapMemory::kSide + nx;
                if (s.map.is_land(nx, ny) && !s.map.obstructed[idx]) {
                    int d2 = dx * dx + dy * dy;
                    if (d2 < best_d2) { best_d2 = d2; best = {nx, ny}; }
                }
            }
        }
        if (best_d2 < std::numeric_limits<int>::max()) return best;
    }
    return best;
}

// Find a water cell around `target` at roughly standoff distance `ideal_r` (e.g. 14-20 cells for Dreadnought!)
Point standoff_water_cell(const BotState& s, Point target, Point from, int ideal_r = 16) {
    Point best = nearest_water_cell(s, target, 24);
    double best_sc = 1e9;
    for (int dy = -22; dy <= 22; dy += 2) {
        for (int dx = -22; dx <= 22; dx += 2) {
            int nx = target.x + dx, ny = target.y + dy;
            if (!MapMemory::in_bounds(nx, ny) || !s.map.is_water(nx, ny)) continue;
            double d = std::hypot(dx, dy);
            if (d < 9.0 || d > 23.0) continue;  // Dreadnought min range 8, max range 25!
            double sc = std::abs(d - ideal_r) * 3.0 + dist({nx, ny}, from) * 0.4;
            if (sc < best_sc) { best_sc = sc; best = {nx, ny}; }
        }
    }
    return best;
}

void control_sapc_transports(BotState& s, OrderBook& book) {
    std::vector<int> sapcs;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        if (s.units[i].type == "SAPC" && book.actor_free(s.units[i].id)) sapcs.push_back(i);
    }
    if (sapcs.empty()) return;

    // Waiting home-island SENGINEERs (for remote oil grab!)
    // CRITICAL: Keep radius <= 18 cells from home_base! On XMP10S4 wp0 (125,81), the central island edge at (103,84)
    // is only 22 cells away from home_base — with radius 28, unloaded central-island engineers got misclassified as home engineers!!
    std::vector<int> waiting_engs;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        const UnitInfo& u = s.units[i];
        if (!is_engineer(u.type) || !book.actor_free(u.id)) continue;
        if (s.home_base.valid() && dist(u.pos(), s.home_base) <= 18.0) {
            bool local_oil = false;
            if (s.mode != GameMode::Megawealth) {
                for (const auto& ko : s.known_oils) {
                    if (ko.last_owner != "own" && dist(ko.pos, s.home_base) <= 22.0) { local_oil = true; break; }
                }
            }
            if (!local_oil) waiting_engs.push_back(i);
        }
    }

    auto pick_remote_oil = [&](Point from) -> Point {
        Point best{0, 0};
        double best_d = 1e9;
        for (const auto& ko : s.known_oils) {
            if (ko.last_owner == "own") continue;
            if (s.home_base.valid() && dist(ko.pos, s.home_base) <= 24.0) continue;
            double d = dist(from, ko.pos);
            // Strongly prefer central island 6-oil cluster on Megawealth!
            if (s.mode == GameMode::Megawealth && ko.pos.x >= 68 && ko.pos.x <= 100 && ko.pos.y >= 68 && ko.pos.y <= 100) {
                d *= 0.55;
            }
            if (d < best_d) { best_d = d; best = ko.pos; }
        }
        return best;
    };

    for (int tidx : sapcs) {
        const UnitInfo& tr = s.units[tidx];
        auto& tm = s.transports[tr.id];
        int occ = std::max(0, tr.occupants);

        if (occ > 0) {
            // In Megawealth early game, load 6 engineers + 1-2 Dogs into SAPC and DEPART BY FRAME 2550!
            // Waiting past 2550 lets Astra/Opus56 land first on wp2! Depart as soon as `occ >= 7` (6 Eng + 1 Dog) OR `s.frame >= 2560`!
            int desired_load = (s.mode == GameMode::Megawealth && s.frame < 4200) ? 7 : 2;
            bool at_home = s.home_base.valid() && dist(tr.pos(), s.home_base) <= 18.0;
            bool more_coming = (tm.phase == TransportMission::Phase::Loading) && at_home &&
                               occ < desired_load && tr.free_slots() > 0 &&
                               (s.mode == GameMode::Megawealth
                                    ? (s.frame < 2560 && (occ < 6 || !waiting_engs.empty()))
                                    : (!waiting_engs.empty() && (s.frame - tm.last_progress_frame < 480)));

            if (more_coming) {
                for (int eidx : waiting_engs) {
                    const UnitInfo& eng = s.units[eidx];
                    if (!book.actor_free(eng.id)) continue;
                    if (!can_issue_nav(s, eng.id, 3)) continue;
                    const ActionInfo* bact = find_unit_action_target(s, eng.id, "board", tr.id);
                    if (bact) {
                        if (book.push_candidate_actor(*bact)) s.last_order_tick[eng.id] = s.tick;
                    } else if (eng.has_cap("board") && dist2(eng.pos(), tr.pos()) <= 18 * 18) {
                        if (book.push_raw_actor(eng.id, ra_arena::request::board(s.tick, eng.id, tr.id)))
                            s.last_order_tick[eng.id] = s.tick;
                    } else if (can_issue_nav(s, eng.id, 4)) {
                        issue_move_or_march(s, book, eng, tr.pos(), false);
                    }
                }
                // Load ALL home Dogs (up to 2!) into the oil-grab SAPC on Megawealth!
                if (s.mode == GameMode::Megawealth && tr.free_slots() > 0) {
                    for (const auto& u : s.units) {
                        if (u.type == "DOG" && book.actor_free(u.id) && dist2(u.pos(), tr.pos()) <= 18 * 18 &&
                            can_issue_nav(s, u.id, 3)) {
                            const ActionInfo* bact = find_unit_action_target(s, u.id, "board", tr.id);
                            if (bact) {
                                if (book.push_candidate_actor(*bact)) s.last_order_tick[u.id] = s.tick;
                            } else if (u.has_cap("board")) {
                                if (book.push_raw_actor(u.id, ra_arena::request::board(s.tick, u.id, tr.id)))
                                    s.last_order_tick[u.id] = s.tick;
                            }
                        }
                    }
                }
                if (!waiting_engs.empty() && can_issue_nav(s, tr.id, 5)) {
                    const UnitInfo& eng = s.units[waiting_engs[0]];
                    if (dist2(tr.pos(), eng.pos()) > 5 * 5) issue_move_or_march(s, book, tr, eng.pos(), false);
                }
                continue;
            }

            // Sail to target remote oil!
            // On Megawealth XMP10S4, wp2 (44,87) -> `(80, 91)` is 8 cells closer to the western shore of the central island
            // than `(84, 89)`, saving 200+ frames so we beat Astra/Opus56 to the central oils from BOTH wp0 AND wp2!
            if (tm.phase == TransportMission::Phase::Loading || !tm.target.valid()) {
                tm.phase = TransportMission::Phase::Sailing;
                tm.target = pick_remote_oil(tr.pos());
                if (!tm.target.valid()) tm.target = s.primary_enemy_target();
                tm.last_progress_frame = s.frame;
            }

            for (const auto& ko : s.known_oils) {
                if (chebyshev(ko.pos, tm.target) <= 2 && ko.last_owner == "own") {
                    Point next_oil = pick_remote_oil(tr.pos());
                    if (next_oil.valid()) tm.target = next_oil;
                    break;
                }
            }

            // CRITICAL: Unload on verified passable landing zones on the central island!
            // Choose the landing meadow closest to OUR side of the central island:
            //   - From wp0 (east, x>100): `(86, 89)`
            //   - From wp2 (west, x<65):  `(80, 91)` (exact Astra landing cell!)
            //   - From wp1 (north, y<60): `(82, 82)`
            //   - From wp3 (south, y>105): `(84, 92)`
            Point drop_goal = tm.target;
            if (s.mode == GameMode::Megawealth && tm.target.x >= 68 && tm.target.x <= 100 &&
                tm.target.y >= 68 && tm.target.y <= 100) {
                if (s.stuck_ticks[tr.id] >= 8) {
                    drop_goal = {88, 90};
                } else if (s.home_base.x < 65) {
                    drop_goal = {80, 91};
                } else if (s.home_base.x > 105) {
                    drop_goal = {88, 88};
                } else {
                    drop_goal = {84, 89};
                }
            }

            // If we ALREADY started unloading on the central island, STAY PUT and let ALL passengers exit!
            // Never issue `march` while `mission == "Unload"` or within 80 frames of an unload command!
            if (tm.phase == TransportMission::Phase::Unloading) {
                if (tr.mission == "Unload" || (s.frame - tm.unload_started_frame < 90)) {
                    continue;
                }
                const ActionInfo* uact = find_unit_action_kind(s, tr.id, "unload");
                if (uact) {
                    if (book.push_candidate_actor(*uact)) {
                        tm.unload_started_frame = s.frame;
                        tm.last_progress_frame = s.frame;
                    }
                    continue;
                }
                // Only nudge 2 cells onto clear land if unload failed after 90 frames
                if (can_issue_nav(s, tr.id, 4)) {
                    issue_move_or_march(s, book, tr, nearest_land_cell(s, tr.pos(), 4), false);
                }
                continue;
            }

            double d_target = dist(tr.pos(), drop_goal);
            bool on_land = s.map.is_land(tr.x, tr.y);
            bool emergency_unload = (tr.health <= 45 && on_land && !at_home);
            if ((d_target <= 9.0 && on_land && !at_home) || emergency_unload) {
                tm.phase = TransportMission::Phase::Unloading;
                const ActionInfo* uact = find_unit_action_kind(s, tr.id, "unload");
                if (uact) {
                    book.push_candidate_actor(*uact);
                    tm.last_progress_frame = s.frame;
                    tm.unload_started_frame = s.frame;
                    continue;
                }
                if (can_issue_nav(s, tr.id, 3)) {
                    issue_move_or_march(s, book, tr, nearest_land_cell(s, drop_goal, 7), false);
                }
                continue;
            }

            if (can_issue_nav(s, tr.id, 5)) {
                Point nav_dst = (s.map.kind_at(drop_goal.x, drop_goal.y) >= 0)
                                    ? nearest_land_cell(s, drop_goal, 6)
                                    : drop_goal;
                issue_move_or_march(s, book, tr, nav_dst, false);
            }
            continue;
        }

        // Empty SAPC: NEVER try to board engineers from across the map!
        // `near_home` MUST be <= 18 cells from home_base (same as `waiting_engs`!) so central island at dist 22 is NEVER confused with home!
        Point next_oil = pick_remote_oil(s.home_base);
        bool near_home = s.home_base.valid() && dist(tr.pos(), s.home_base) <= 18.0;
        if (!waiting_engs.empty() && next_oil.valid()) {
            const UnitInfo& eng = s.units[waiting_engs[0]];
            if (!near_home) {
                tm.phase = TransportMission::Phase::Returning;
                if (can_issue_nav(s, tr.id, 5)) {
                    issue_move_or_march(s, book, tr, eng.pos(), false);
                }
                continue;
            }
            if (tm.phase != TransportMission::Phase::Loading) {
                tm.phase = TransportMission::Phase::Loading;
                tm.last_progress_frame = s.frame;
            }
            if (dist2(tr.pos(), eng.pos()) > 4 * 4 && can_issue_nav(s, tr.id, 4)) {
                issue_move_or_march(s, book, tr, eng.pos(), false);
            }
            for (int eidx : waiting_engs) {
                const UnitInfo& e = s.units[eidx];
                if (!book.actor_free(e.id)) continue;
                if (dist2(e.pos(), tr.pos()) > 16 * 16) continue;
                if (!can_issue_nav(s, e.id, 3)) continue;
                const ActionInfo* bact = find_unit_action_target(s, e.id, "board", tr.id);
                if (bact) {
                    if (book.push_candidate_actor(*bact)) s.last_order_tick[e.id] = s.tick;
                } else if (e.has_cap("board")) {
                    if (book.push_raw_actor(e.id, ra_arena::request::board(s.tick, e.id, tr.id)))
                        s.last_order_tick[e.id] = s.tick;
                } else if (can_issue_nav(s, e.id, 4)) {
                    issue_move_or_march(s, book, e, tr.pos(), false);
                }
            }
        } else if (!near_home && s.home_base.valid() && can_issue_nav(s, tr.id, 8)) {
            tm.phase = TransportMission::Phase::Returning;
            issue_move_or_march(s, book, tr, nearest_water_cell(s, s.home_base, 14), false);
        }
    }
}

void control_soviet_navy(BotState& s, OrderBook& book) {
    std::vector<int> subs, hyds, dreds, sqds;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        const UnitInfo& u = s.units[i];
        if (!book.actor_free(u.id)) continue;
        if (u.type == "SUB") subs.push_back(i);
        else if (u.type == "HYD") hyds.push_back(i);
        else if (u.type == "DRED") dreds.push_back(i);
        else if (u.type == "SQD") sqds.push_back(i);
    }

    int fleet_total = static_cast<int>(subs.size() + hyds.size() + dreds.size() + sqds.size());
    if (fleet_total == 0) return;

    Point enemy_target = s.primary_enemy_target();
    Point yard_pos = s.home_base;
    for (const auto& b : s.buildings) {
        if (b.type == "NAYARD") { yard_pos = b.pos(); break; }
    }
    Point water_rally = nearest_water_cell(s, yard_pos, 14);
    if (s.map_center.valid()) {
        double dx = s.map_center.x - water_rally.x;
        double dy = s.map_center.y - water_rally.y;
        double len = std::hypot(dx, dy);
        if (len > 1.0) {
            Point shifted{std::clamp(static_cast<int>(water_rally.x + dx / len * 10.0), 2, 509),
                          std::clamp(static_cast<int>(water_rally.y + dy / len * 10.0), 2, 509)};
            water_rally = nearest_water_cell(s, shifted, 10);
        }
    }

    // Determine escort anchor (protect Dreadnoughts!)
    Point escort_anchor = water_rally;
    if (!dreds.empty()) {
        escort_anchor = s.units[dreds[0]].pos();
    } else if (!subs.empty()) {
        long long sx = 0, sy = 0;
        for (int idx : subs) { sx += s.units[idx].x; sy += s.units[idx].y; }
        escort_anchor = {static_cast<int>(sx / subs.size()), static_cast<int>(sy / subs.size())};
    }

    // 1. DREADNOUGHTS (RANGE 25! THE ULTIMATE ISLAND SIEGE GAME-ENDER!)
    // Stay in standoff range (12-23 cells) from enemy base and rain cruise missiles on ConYard, Shipyards,
    // AirHQ, Refineries, Power Plants, Factories, and Defenses!
    for (int idx : dreds) {
        const UnitInfo& u = s.units[idx];

        // Kite back if an enemy surface warship or submarine gets within 8 cells (inside Dreadnought min range!)
        Point close_ship{0, 0};
        int min_d2 = 9 * 9;
        for (const auto& e : s.enemies) {
            if (is_naval_unit(e.type) && e.type != "AEGIS" && e.type != "LCRF" && e.type != "SAPC" && e.type != "YHVR") {
                int d2 = dist2(u.pos(), e.pos());
                if (d2 < min_d2) { min_d2 = d2; close_ship = e.pos(); }
            }
        }
        if (close_ship.valid() && can_issue_nav(s, u.id, 3)) {
            int dx = u.x - close_ship.x, dy = u.y - close_ship.y;
            Point away{std::clamp(u.x + (dx >= 0 ? 6 : -6), 2, 509),
                       std::clamp(u.y + (dy >= 0 ? 6 : -6), 2, 509)};
            issue_move_or_march(s, book, u, nearest_water_cell(s, away, 10), false);
            continue;
        }

        // Bombard highest-value enemy building (or coastal unit) within range [8, 25]!
        // CRITICAL: Prefer buildings first, EXCEPT if ZERO visible enemy buildings remain (clean-up / hunt-down!),
        // allow targeting ANY remaining enemy unit/infantry so Dreadnoughts ALWAYS finish the game cleanly!
        bool any_vis_enemy_bldg = false;
        for (const auto& e : s.enemies) {
            if (e.category == "building") { any_vis_enemy_bldg = true; break; }
        }
        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type)) continue;
            if (any_vis_enemy_bldg && e.category == "infantry") continue;  // Don't waste missiles on Conscripts while enemy buildings stand!
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (d < 8 || d > 25) continue;
            int sc = enemy_priority_score(e, false, true);
            if (e.category == "building") sc += 450;
            if (is_conyard(e.type) || is_shipyard(e.type) || is_superweapon_building(e.type)) sc += 320;
            if (e.type == "GAAIRC" || e.type == "AMRADR" || is_war_factory(e.type) || is_barracks(e.type) || is_power_plant(e.type)) sc += 220;
            if (is_oil_derrick(e.type)) sc -= 120;
            sc += (100 - e.health) * 3 - d * 4;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }

        if (best_e >= 0) {
            const UnitInfo& te = s.enemies[best_e];
            if (u.target == te.id && (u.can_fire_at_target || u.target_in_range || u.mission == "Attack")) {
                continue;
            }
            if (can_issue_nav(s, u.id, 4)) {
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", te.id);
                if (act && book.push_candidate_actor(*act)) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            }
            continue;
        }

        // Sail directly to bombardment standoff range (14-18 cells!) of enemy's MAIN BASE (or hunt remaining enemy islands!)
        // CRITICAL: On Megawealth/Navalwar, remember enemy's shipyard/power/conyard might be on the FAR side of an island!
        // If `u` is NOT firing (`!u.target_in_range`) and has been stuck near the same cell for >= 8 ticks (e.g., sitting on the
        // wrong side of the island out of range of an inland building!), ORBIT around `dred_goal` to the OTHER side of the island!
        Point dred_goal = enemy_target;
        {
            int best_b_sc = -1;
            for (const auto& e : s.enemies) {
                if (e.category == "building" && !is_oil_derrick(e.type)) {
                    int sc = enemy_priority_score(e, true, false);
                    if (sc > best_b_sc) { best_b_sc = sc; dred_goal = e.pos(); }
                }
            }
            if (best_b_sc < 0) {
                for (const auto& [k, rb] : s.remembered_enemy_buildings) {
                    if (!is_oil_derrick(rb.type)) {
                        int sc = is_conyard(rb.type) ? 1000 : 700;
                        if (sc > best_b_sc) { best_b_sc = sc; dred_goal = rb.pos; }
                    }
                }
            }
            if (best_b_sc < 0 && !any_vis_enemy_bldg) {
                if (s.mode == GameMode::Megawealth) {
                    static constexpr Point kHunt[6] = {{56,116}, {112,51}, {84,40}, {80,124}, {44,87}, {125,81}};
                    dred_goal = kHunt[(s.tick / 100 + idx) % 6];
                } else if (!s.candidate_enemy_starts.empty()) {
                    dred_goal = s.candidate_enemy_starts[(s.tick / 100 + idx) % s.candidate_enemy_starts.size()];
                }
            }
        }

        if (can_issue_nav(s, u.id, 6) && dred_goal.valid()) {
            int best_far = -1, best_far_sc = -100000;
            for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
                const UnitInfo& e = s.enemies[ei];
                if (e.category != "building") continue;
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
                if (!act) continue;
                int sc = enemy_priority_score(e, true, false) - static_cast<int>(dist(u.pos(), e.pos())) * 5;
                if (is_oil_derrick(e.type)) sc -= 200;
                if (sc > best_far_sc) { best_far_sc = sc; best_far = ei; }
            }
            if (best_far >= 0) {
                const UnitInfo& te = s.enemies[best_far];
                // If Dreadnought is stuck out-of-range (> 25 cells) for > 8 ticks trying to shoot across an island,
                // sail closer to a water cell at distance 14 from `te`!
                if (dist(u.pos(), te.pos()) > 24.0 && s.stuck_ticks[u.id] >= 8) {
                    Point spot = standoff_water_cell(s, te.pos(), u.pos(), 14);
                    issue_move_or_march(s, book, u, spot, false);
                    continue;
                }
                if (u.target != te.id || !u.moving) {
                    const ActionInfo* act = find_unit_action_target(s, u.id, "attack", te.id);
                    if (act && book.push_candidate_actor(*act)) {
                        s.last_order_tick[u.id] = s.tick;
                        continue;
                    }
                } else {
                    continue;
                }
            }

            // Pick a water cell closer to `dred_goal` (radius 13-16) so Dreadnoughts ALWAYS have full 25-cell reach across enemy island!
            Point spot = standoff_water_cell(s, dred_goal, u.pos(), 13);
            if (!s.map.is_water(spot.x, spot.y)) {
                double dx = static_cast<double>(dred_goal.x - u.x);
                double dy = static_cast<double>(dred_goal.y - u.y);
                double len = std::hypot(dx, dy);
                if (len > 1.0) {
                    Point step{std::clamp(static_cast<int>(u.x + dx / len * 18.0), 2, 509),
                               std::clamp(static_cast<int>(u.y + dy / len * 18.0), 2, 509)};
                    spot = nearest_water_cell(s, step, 18);
                }
            }
            if (dist2(u.pos(), spot) > 5 * 5) {
                issue_move_or_march(s, book, u, spot, false);
            }
        }
    }

    // 2. TYPHOON SUBS & GIANT SQUIDS: hunt enemy ships, transports, shipyards! Escort Dreadnoughts!
    // CRITICAL MEGAWEALTH WIN MOVE: Send our FIRST Sub straight toward the enemy Shipyard/coast to sink their SAPC/Subs!
    std::vector<int> hunters = subs;
    hunters.insert(hunters.end(), sqds.begin(), sqds.end());

    for (int idx : hunters) {
        const UnitInfo& u = s.units[idx];
        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (!is_naval_unit(e.type) && !is_shipyard(e.type)) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            int sc = enemy_priority_score(e, false, true) - d * 14 + (100 - e.health) * 4;
            if (e.type == "SAPC" || e.type == "LCRF" || e.type == "YHVR") sc += 300;
            if (e.type == "DRED" || e.type == "CARRIER" || e.type == "BSUB") sc += 250;
            if (e.type == "DEST" || e.type == "SUB") sc += 160;
            if (s.home_base.valid() && dist2(e.pos(), s.home_base) <= 32 * 32) sc += 280;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }
        if (best_e >= 0) {
            const UnitInfo& te = s.enemies[best_e];
            if (u.target == te.id && (u.can_fire_at_target || u.target_in_range || u.mission == "Attack")) {
                continue;
            }
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", te.id);
            if (act && can_issue_nav(s, u.id, 3) && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
            continue;
        }

        if (can_issue_nav(s, u.id, 6)) {
            if (!dreds.empty()) {
                Point screen = nearest_water_cell(s, escort_anchor, 8);
                if (dist2(u.pos(), screen) > 8 * 8) issue_move_or_march(s, book, u, screen, true);
            } else if ((hunters.size() >= 2 || s.mode == GameMode::Megawealth) && enemy_target.valid()) {
                // CRITICAL: `enemy_target` might be an UNEXPLORED land start (e.g., (44,87)) — NEVER send a Sub to a land cell!
                // Pick a water patrol point BETWEEN our Shipyard/map_center and `enemy_target` using explored water,
                // or a known open-water channel point near enemy coast on XMP10S4 / XTsunami!
                Point patrol = nearest_water_cell(s, enemy_target, 22);
                if (!s.map.is_water(patrol.x, patrol.y)) {
                    // Enemy coast is still under shroud! Sail across known center channel toward enemy side!
                    double dx = static_cast<double>(enemy_target.x - u.x);
                    double dy = static_cast<double>(enemy_target.y - u.y);
                    double len = std::hypot(dx, dy);
                    if (len > 1.0) {
                        Point step{std::clamp(static_cast<int>(u.x + dx / len * 18.0), 2, 509),
                                   std::clamp(static_cast<int>(u.y + dy / len * 18.0), 2, 509)};
                        patrol = nearest_water_cell(s, step, 16);
                    }
                }
                if (dist2(u.pos(), patrol) > 6 * 6) issue_move_or_march(s, book, u, patrol, true);
            } else if (dist2(u.pos(), water_rally) > 8 * 8) {
                issue_move_or_march(s, book, u, water_rally, true);
            }
        }
    }

    // 3. SEA SCORPIONS (HYD): fast anti-air escort for Dreadnoughts + shore anti-infantry/anti-engineer!
    for (int idx : hyds) {
        const UnitInfo& u = s.units[idx];
        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (d > 22) continue;
            int sc = 400 - d * 12 + (100 - e.health) * 3;
            if (is_aircraft_unit(e.type)) sc += 800;
            else if (is_engineer(e.type) || e.type == "TANY" || e.type == "GHOST") sc += 650;
            else if (e.category == "infantry") sc += 450;
            else if (e.type == "SAPC" || e.type == "LCRF") sc += 500;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }
        if (best_e >= 0) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && can_issue_nav(s, u.id, 2) && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }
        if (can_issue_nav(s, u.id, 6)) {
            Point guard = !dreds.empty() ? nearest_water_cell(s, escort_anchor, 8) : water_rally;
            if (dist2(u.pos(), guard) > 7 * 7) issue_move_or_march(s, book, u, guard, true);
        }
    }
}

void control_kirovs(BotState& s, OrderBook& book) {
    for (const auto& u : s.units) {
        if (u.type != "ZEP" || !book.actor_free(u.id)) continue;
        // Bomb highest-priority enemy structure (ConYard / Superweapon / Tech / WarFac / Oil)!
        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type)) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int sc = enemy_priority_score(e, true, false) - static_cast<int>(dist(u.pos(), e.pos())) * 5;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }
        if (best_e >= 0 && can_issue_nav(s, u.id, 6)) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }
        if (can_issue_nav(s, u.id, 10)) {
            Point dst = s.primary_enemy_target();
            if (dst.valid()) issue_move_or_march(s, book, u, dst, false);
        }
    }
}

}  // namespace

void run_air_and_naval(BotState& s, OrderBook& book) {
    control_sapc_transports(s, book);
    control_soviet_navy(s, book);
    control_kirovs(s, book);
}

}  // namespace valkyrie
