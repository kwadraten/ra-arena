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

bool issue_nav(BotState& s, OrderBook& book, const UnitInfo& u, Point dst, bool attack) {
    if (!book.actor_free(u.id)) return false;
    bool water_only = is_naval_unit(u.type) && !is_amphibious_unit(u.type);
    dst = s.clear_approach_cell(dst, u.pos(), water_only);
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

bool str_contains(std::string_view h, std::string_view n) {
    return h.find(n) != std::string_view::npos;
}

void control_engineers(BotState& s, OrderBook& book) {
    for (const auto& u : s.units) {
        if (!is_engineer(u.type) || !book.actor_free(u.id)) continue;

        // 1. Immediate capture candidate (prioritize Oil Derricks, then ConYard/Superweapon/Factory/TechLab!)
        auto ait = s.actions_by_unit.find(u.id);
        if (ait != s.actions_by_unit.end()) {
            int best_cap = -1;
            int best_sc = -100000;
            for (int idx : ait->second) {
                const ActionInfo& a = s.actions[idx];
                if (a.kind != "capture") continue;
                int sc = 500;
                Point tp = u.pos();
                auto nit = s.neutral_by_id.find(a.target);
                if (nit != s.neutral_by_id.end()) {
                    const auto& nb = s.neutral_buildings[nit->second];
                    tp = nb.pos();
                    if (is_oil_derrick(nb.type)) sc = 1200;
                } else {
                    auto eit = s.enemy_by_id.find(a.target);
                    if (eit != s.enemy_by_id.end()) {
                        const auto& eb = s.enemies[eit->second];
                        tp = eb.pos();
                        if (is_oil_derrick(eb.type)) sc = 1150;
                        else if (is_conyard(eb.type) || is_superweapon_building(eb.type)) sc = 1100;
                        else if (is_war_factory(eb.type) || is_tech_lab(eb.type)) sc = 1000;
                        else sc = 800;
                    }
                }
                int d = static_cast<int>(dist(u.pos(), tp));
                // Avoid chasing targets across water on island maps
                if (s.island_map && d > 28) continue;
                sc -= d * 15;
                if (sc > best_sc) { best_sc = sc; best_cap = idx; }
            }
            if (best_cap >= 0) {
                if (book.push_candidate_actor(s.actions[best_cap])) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            }
        }

        // 2. March to nearest reachable uncaptured known oil derrick
        // On Megawealth (XMP10S4), home island has NO oil derricks — never march engineers into ocean!
        // Only walk to oils within 22 cells (same island: XTsunami home oils are ~9-20 cells away, and
        // unloaded engineers on Megawealth central island are within ~6-20 cells of all 6 central oils!).
        Point best_oil{0, 0};
        double best_d = s.island_map ? 22.0 : 120.0;
        for (const auto& ko : s.known_oils) {
            if (ko.last_owner == "own") continue;
            // On XMP10S4 Megawealth, if engineer is still on home island (within 24 cells of home_base),
            // do NOT try to walk across water to center oils (wait for LCRF/SHAD transport)!
            if (s.mode == GameMode::Megawealth && s.home_base.valid() &&
                dist(u.pos(), s.home_base) <= 24.0 && dist(ko.pos, s.home_base) > 22.0) {
                continue;
            }
            double d = dist(u.pos(), ko.pos);
            if (d < best_d) { best_d = d; best_oil = ko.pos; }
        }
        if (best_oil.valid() && can_issue_nav(s, u.id, 5)) {
            issue_nav(s, book, u, best_oil, false);
            continue;
        }

        // 3. Emergency engineer repair of critically damaged own building (< 55% HP)
        if (ait != s.actions_by_unit.end()) {
            for (int idx : ait->second) {
                const ActionInfo& a = s.actions[idx];
                if (a.kind != "engineer_repair") continue;
                auto bit = s.building_by_id.find(a.target);
                if (bit != s.building_by_id.end() && s.buildings[bit->second].health < 55) {
                    if (book.push_candidate_actor(a)) break;
                }
            }
        }
    }
}

void control_scouts(BotState& s, OrderBook& book) {
    int scout_num = 0;
    for (const auto& u : s.units) {
        if (u.type != "ADOG" || !book.actor_free(u.id)) continue;

        // Bite nearby enemy infantry / dogs / engineers / spies!
        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (e.category != "infantry") continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (d > 14) continue;
            int sc = (is_engineer(e.type) || e.type == "SPY" || e.type == "TANY" || e.type == "DESO") ? 1000 : 700;
            sc -= d * 25;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }
        if (best_e >= 0) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }

        // On island maps when we don't have a Shipyard yet, patrol our own island coastline to clear shroud over water!
        if (s.island_map && s.count_building("GAYARD") == 0 && s.home_base.valid()) {
            if (can_issue_nav(s, u.id, 6)) {
                static constexpr int kDx[8] = {15, 11, 0, -11, -15, -11, 0, 11};
                static constexpr int kDy[8] = {0, 11, 15, 11, 0, -11, -15, -11};
                int dir = (s.tick / 12 + scout_num * 4) % 8;
                Point coast_pt{std::clamp(s.home_base.x + kDx[dir], 2, 509),
                               std::clamp(s.home_base.y + kDy[dir], 2, 509)};
                issue_nav(s, book, u, coast_pt, false);
            }
            scout_num++;
            continue;
        }

        // Scout candidate enemy start positions
        if (!s.candidate_enemy_starts.empty() && can_issue_nav(s, u.id, 6)) {
            int idx = (s.active_scout_target_idx + scout_num) % static_cast<int>(s.candidate_enemy_starts.size());
            Point dst = s.candidate_enemy_starts[idx];
            if (s.enemy_base_found && !s.map.gem_samples.empty() && scout_num > 0) {
                dst = s.map.gem_samples[0];
            }
            if (dist2(u.pos(), dst) > 8 * 8) {
                issue_nav(s, book, u, dst, false);
            }
        }
        scout_num++;
    }
}

void control_garrison_pyramids(BotState& s, OrderBook& book) {
    // Huge on TOUROFEGYPT.MAP (4 CAEGYP02 pyramids with 10 slots!)
    if (s.neutral_buildings.empty()) return;

    std::vector<int> garrisonable;
    for (int i = 0; i < static_cast<int>(s.neutral_buildings.size()); ++i) {
        const auto& nb = s.neutral_buildings[i];
        if (nb.type == "CAEGYP02" || (nb.capacity > 0 && nb.occupants < nb.capacity && !is_oil_derrick(nb.type))) {
            if (s.home_base.valid() && dist(nb.pos(), s.home_base) <= 45.0) {
                garrisonable.push_back(i);
            }
        }
    }
    if (garrisonable.empty()) return;

    // Sort by closeness to home_base / center
    std::sort(garrisonable.begin(), garrisonable.end(), [&](int a, int b) {
        return dist2(s.neutral_buildings[a].pos(), s.home_base) <
               dist2(s.neutral_buildings[b].pos(), s.home_base);
    });

    const UnitInfo& target_b = s.neutral_buildings[garrisonable[0]];
    int already = std::max(0, target_b.occupants);
    int want_add = std::max(0, 4 - already);
    if (want_add == 0) return;

    int sent = 0;
    for (const auto& u : s.units) {
        if (sent >= want_add) break;
        if (u.type != "E1" || !book.actor_free(u.id)) continue;
        if (u.deployed) continue;
        if (u.has_cap("garrison")) {
            if (book.push_raw_actor(u.id, ra_arena::request::garrison(s.tick, u.id, target_b.id))) {
                s.last_order_tick[u.id] = s.tick;
                sent++;
            }
        } else if (can_issue_nav(s, u.id, 6)) {
            if (issue_nav(s, book, u, target_b.pos(), false)) sent++;
        }
    }
}

void control_harvesters(BotState& s, OrderBook& book) {
    for (const auto& u : s.units) {
        if (!is_harvester(u.type) || !book.actor_free(u.id)) continue;

        // Retreat critically damaged harvester if enemies are right next to it
        if (u.health <= 30 && s.home_base.valid()) {
            bool danger = false;
            for (const auto& e : s.enemies) {
                if (e.category != "building" && dist2(u.pos(), e.pos()) <= 9 * 9) { danger = true; break; }
            }
            if (danger && dist2(u.pos(), s.home_base) > 10 * 10 && can_issue_nav(s, u.id, 4)) {
                issue_nav(s, book, u, s.home_base, false);
                continue;
            }
        }

        // Only poke truly idle harvesters
        bool idle = (u.mission == "Guard" || u.mission == "None" || u.mission.empty()) &&
                    !u.moving && s.stuck_ticks[u.id] >= 5;
        if (!idle) continue;

        auto ait = s.actions_by_unit.find(u.id);
        if (ait != s.actions_by_unit.end()) {
            int best_h = -1;
            int best_d2 = std::numeric_limits<int>::max();
            for (int idx : ait->second) {
                const ActionInfo& a = s.actions[idx];
                if (a.kind == "harvest" && a.has_xy) {
                    int d2 = dist2(u.pos(), {a.x, a.y});
                    if (s.map.gems[a.y * MapMemory::kSide + a.x]) d2 /= 2;
                    if (d2 < best_d2) { best_d2 = d2; best_h = idx; }
                }
            }
            if (best_h >= 0 && book.push_candidate_actor(s.actions[best_h])) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }

        if (can_issue_nav(s, u.id, 8)) {
            Point best_ore{0, 0};
            double best_d = 1e9;
            for (const Point& g : s.map.gem_samples) {
                double d = dist(u.pos(), g) * 0.7;
                if (d < best_d) { best_d = d; best_ore = g; }
            }
            for (const Point& o : s.map.ore_samples) {
                double d = dist(u.pos(), o);
                if (d < best_d) { best_d = d; best_ore = o; }
            }
            if (best_ore.valid()) issue_nav(s, book, u, best_ore, false);
        }
    }
}

void control_defensive_buildings(BotState& s, OrderBook& book) {
    for (const auto& b : s.buildings) {
        if (!is_base_defense(b.type) || !book.actor_free(b.id)) continue;
        auto ait = s.actions_by_unit.find(b.id);
        if (ait == s.actions_by_unit.end()) continue;

        int best_act = -1;
        int best_sc = -100000;
        for (int idx : ait->second) {
            const ActionInfo& a = s.actions[idx];
            if (a.kind != "attack") continue;
            auto eit = s.enemy_by_id.find(a.target);
            if (eit == s.enemy_by_id.end()) continue;
            const UnitInfo& e = s.enemies[eit->second];
            int sc = enemy_priority_score(e, false, false) + (100 - e.health) * 4;
            if (b.type == "NASAM") {
                if (e.type == "BEAG" || e.type == "ZEP" || e.type == "DISK" || e.type == "ORCA") sc += 500;
                else if (e.type == "HORNET") sc -= 200;
            }
            if (sc > best_sc) { best_sc = sc; best_act = idx; }
        }
        if (best_act >= 0) {
            book.push_candidate_actor(s.actions[best_act]);
        }
    }
}

void control_ground_army(BotState& s, OrderBook& book) {
    std::vector<int> combat_vehicles;
    std::vector<int> combat_infantry;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        const UnitInfo& u = s.units[i];
        if (!book.actor_free(u.id) || !is_combat_ground_unit(u)) continue;
        if (u.category == "vehicle") combat_vehicles.push_back(i);
        else if (u.category == "infantry") combat_infantry.push_back(i);
    }

    if (combat_vehicles.empty() && combat_infantry.empty()) return;

    // Identify base defense threats
    Point base_threat_pos{0, 0};
    int base_threat_cnt = 0;
    for (const auto& e : s.enemies) {
        if (e.category != "building" && s.home_base.valid() && dist2(e.pos(), s.home_base) <= 30 * 30) {
            base_threat_pos = e.pos();
            base_threat_cnt++;
        }
    }

    // 2. Battle mode Prism+Mirage wave: once we have 8+ Prism/Mirage tanks (or 12+ vehicles total), PUSH HARD & KEEP PUSHING!
    // Also never prematurely cancel a wave when half the wave is ALREADY at the enemy's doorstep!
    bool wave_on = false;
    if (!s.island_map) {
        int nveh = static_cast<int>(combat_vehicles.size());
        int hitech = s.count_unit("SREF") + s.count_unit("MGTK");
        int wave_thresh = (s.mode == GameMode::Meatgrind) ? 9 : 11;
        if (s.mode == GameMode::Battle && s.has_building("GATECH")) {
            wave_thresh = (hitech >= 7) ? 9 : 12;
        }
        if (s.frame >= 24000) wave_thresh = 8;

        int vis_enemy_veh = 0;
        for (const auto& e : s.enemies) {
            if (e.category == "vehicle" && !is_harvester(e.type) && !is_mcv(e.type) && !is_aircraft_unit(e.type)) {
                vis_enemy_veh++;
            }
        }
        int needed = std::max(wave_thresh, std::min(16, vis_enemy_veh));
        // If we already have a strong force near the enemy (within 35 cells of primary_enemy_target), keep pressing!
        int forward_units = 0;
        Point enemy_t = s.primary_enemy_target();
        if (enemy_t.valid()) {
            for (int idx : combat_vehicles) {
                if (dist2(s.units[idx].pos(), enemy_t) <= 45 * 45) forward_units++;
            }
        }

        if (s.frame < s.wave_active_until_frame && (nveh >= 4 || forward_units >= 2)) {
            wave_on = true;
        } else if (nveh >= needed && base_threat_cnt == 0) {
            s.wave_active_until_frame = s.frame + 4000;
            s.wave_target = enemy_t;
            s.last_attack_wave_frame = s.frame;
            wave_on = true;
        } else if (nveh >= 14) {
            s.wave_active_until_frame = s.frame + 4500;
            s.wave_target = enemy_t;
            wave_on = true;
        }
        if (wave_on) {
            s.wave_target = enemy_t;
        }
    }

    // Clean-up / hunt-down mode: if confirmed_enemy_base is visible and empty & no enemies visible, fan out!
    bool hunt_mode = (!s.island_map && wave_on && s.enemies.empty() && s.remembered_enemy_buildings.empty() &&
                      s.enemy_base_found && !s.candidate_enemy_starts.empty());

    // 1. Control Combat Vehicles (MTNK, SREF, MGTK, FV, BFRT)
    int fv_guards_kept = 0;
    int max_fv_guards = (s.enemy_air_threat > 0 && !s.island_map) ? 1 : 0;

    for (std::size_t vi = 0; vi < combat_vehicles.size(); ++vi) {
        const UnitInfo& u = s.units[combat_vehicles[vi]];
        const bool is_sref = (u.type == "SREF");
        const bool is_mgtk = (u.type == "MGTK");
        const bool is_fv = (u.type == "FV");

        // Keep 1 FV near base if enemy air exists
        if (is_fv && fv_guards_kept < max_fv_guards && s.home_base.valid() &&
            dist2(u.pos(), s.home_base) <= 24 * 24) {
            fv_guards_kept++;
            // Focus any visible enemy air near base
            int best_air = -1, best_d2 = 22 * 22;
            for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
                if (!is_aircraft_unit(s.enemies[ei].type)) continue;
                int d2 = dist2(u.pos(), s.enemies[ei].pos());
                if (d2 < best_d2 && find_unit_action_target(s, u.id, "attack", s.enemies[ei].id)) {
                    best_d2 = d2; best_air = ei;
                }
            }
            if (best_air >= 0) {
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_air].id);
                if (act && book.push_candidate_actor(*act)) continue;
            }
            continue;
        }

        // Prism Tank (SREF) standoff kiting: keep out of melee!
        if (is_sref && can_issue_nav(s, u.id, 2)) {
            Point close_e{0, 0};
            int min_d2 = 6 * 6;
            for (const auto& e : s.enemies) {
                if (e.category == "building" || is_aircraft_unit(e.type)) continue;
                int d2 = dist2(u.pos(), e.pos());
                if (d2 < min_d2) { min_d2 = d2; close_e = e.pos(); }
            }
            if (close_e.valid() && (!u.weapon_ready || u.health < 75)) {
                int dx = u.x - close_e.x;
                int dy = u.y - close_e.y;
                Point kite{std::clamp(u.x + (dx >= 0 ? 4 : -4), 2, 509),
                           std::clamp(u.y + (dy >= 0 ? 4 : -4), 2, 509)};
                if (issue_nav(s, book, u, kite, false)) continue;
            }
        }

        // Repair damaged expensive tanks at GADEPT if near base
        if (u.health <= 35 && (is_sref || is_mgtk || u.type == "BFRT") && s.has_building("GADEPT") && u.has_cap("enter")) {
            for (const auto& b : s.buildings) {
                if (b.type == "GADEPT" && dist2(u.pos(), b.pos()) <= 30 * 30) {
                    if (book.push_raw_actor(u.id, ra_arena::request::enter(s.tick, u.id, b.id))) {
                        s.last_order_tick[u.id] = s.tick;
                    }
                    break;
                }
            }
            if (!book.actor_free(u.id)) continue;
        }

        // Focus-fire best visible enemy within engagement range
        int engage_range = (is_sref ? 15 : (is_mgtk ? 13 : 14));
        if (base_threat_cnt > 0 && dist2(u.pos(), s.home_base) <= 35 * 35) engage_range = 26;
        if (wave_on) engage_range = 22;

        int best_e = -1;
        int best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type) && !is_fv) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (d > engage_range) continue;

            int sc = enemy_priority_score(e, false, false);
            if (is_fv && is_aircraft_unit(e.type)) sc += 300;
            if (is_sref && (e.category == "building" || is_base_defense(e.type))) sc += 220;
            if (is_mgtk && (e.category == "vehicle" || e.category == "infantry")) sc += 180;
            sc += (100 - e.health) * 4;
            sc -= d * 12;
            if (s.home_base.valid() && dist2(e.pos(), s.home_base) <= 28 * 28) sc += 260;

            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }

        if (best_e >= 0) {
            // Only issue attack if target changed or throttle allows
            const UnitInfo& te = s.enemies[best_e];
            if (u.target != te.id || can_issue_nav(s, u.id, 3)) {
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", te.id);
                if (act && book.push_candidate_actor(*act)) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            } else {
                continue;  // already firing at best target
            }
        }

        // Macro movement: base defense > wave attack > hunt-down > rally
        if (!can_issue_nav(s, u.id, 5)) continue;

        if (base_threat_cnt > 0 && base_threat_pos.valid()) {
            issue_nav(s, book, u, base_threat_pos, true);
        } else if (hunt_mode) {
            Point hdst = s.candidate_enemy_starts[vi % s.candidate_enemy_starts.size()];
            issue_nav(s, book, u, hdst, true);
        } else if (wave_on && s.wave_target.valid()) {
            // Keep slow Prism Tanks (SREF) grouped with the wave: if Mirage/IFV/Grizzly outruns our Prism centroid by > 18 cells
            // while still far from enemy, hold slightly or attack_march toward wave_target so the whole deathball hits TOGETHER!
            issue_nav(s, book, u, s.wave_target, true);
        } else {
            Point rp = s.rally_point();
            if (dist2(u.pos(), rp) > 9 * 9) {
                issue_nav(s, book, u, rp, true);
            }
        }
    }

    // 2. Control Combat Infantry (GGI, E1)
    for (int idx : combat_infantry) {
        const UnitInfo& u = s.units[idx];
        const bool is_ggi = (u.type == "GGI");

        // Check nearby threats for deploy / focus-fire
        int best_e = -1, best_sc = -100000;
        bool tank_or_air_close = false;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type) && !is_ggi) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (is_ggi && d <= 10 && (e.category == "vehicle" || is_aircraft_unit(e.type))) {
                tank_or_air_close = true;
            }
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int max_r = is_ggi ? 12 : 9;
            if (d > max_r) continue;
            int sc = enemy_priority_score(e, false, false) + (100 - e.health) * 3 - d * 18;
            if (is_ggi && (is_aircraft_unit(e.type) || e.category == "vehicle")) sc += 260;
            if (u.type == "E1" && e.category == "infantry") sc += 200;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }

        // Deploy GGI when armored/air threats are near, or when guarding base!
        // IMPORTANT: Throttle deploy so we never spam deploy on a cell where it can't finish deploying!
        if (is_ggi && !u.deployed && can_issue_nav(s, u.id, 8) &&
            (tank_or_air_close || (s.island_map && dist2(u.pos(), s.rally_point()) <= 10 * 10))) {
            const ActionInfo* dact = find_unit_action_kind(s, u.id, "deploy");
            if (dact && book.push_candidate_actor(*dact)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }
        // Deploy E1 when engaging infantry/vehicles within range 6
        if (u.type == "E1" && !u.deployed && can_issue_nav(s, u.id, 8) &&
            best_e >= 0 && dist2(u.pos(), s.enemies[best_e].pos()) <= 6 * 6) {
            const ActionInfo* dact = find_unit_action_kind(s, u.id, "deploy");
            if (dact && book.push_candidate_actor(*dact)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }

        if (best_e >= 0) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && can_issue_nav(s, u.id, 3) && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }

        // Undeploy only if we need to march with an offensive wave on land and no enemies nearby
        if (u.deployed && !s.island_map && wave_on && best_e < 0 && base_threat_cnt == 0 && can_issue_nav(s, u.id, 12)) {
            const ActionInfo* dact = find_unit_action_kind(s, u.id, "deploy");
            if (dact && book.push_candidate_actor(*dact)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }

        if (!u.deployed && can_issue_nav(s, u.id, 6)) {
            if (base_threat_cnt > 0 && base_threat_pos.valid()) {
                issue_nav(s, book, u, base_threat_pos, true);
            } else if (!s.island_map && wave_on && s.wave_target.valid()) {
                issue_nav(s, book, u, s.wave_target, true);
            } else {
                // Only pull infantry back to rally if they are idle and far away; don't yank retreating forward troops!
                Point rp = s.rally_point();
                if (dist2(u.pos(), rp) > 9 * 9 && dist2(u.pos(), s.home_base) <= 28 * 28) {
                    issue_nav(s, book, u, rp, true);
                }
            }
        }
    }
}

}  // namespace

void run_superweapons(BotState& s, OrderBook& book) {
    if (s.superweapons.empty() || book.used_superweapon) return;

    for (const auto& sw : s.superweapons) {
        if (book.used_superweapon) break;

        // 1. Lightning Storm (Weather Controller) -> nuke highest-value cluster of enemy buildings!
        if (str_contains(sw.type, "Lightning") || str_contains(sw.type, "Weather")) {
            Point best{0, 0};
            int best_sc = -1;

            auto eval_center = [&](Point c) {
                int sum = 0;
                for (const auto& e : s.enemies) {
                    if (e.category == "building" && dist2(c, e.pos()) <= 6 * 6) {
                        sum += enemy_priority_score(e, true, false);
                    }
                }
                for (const auto& [k, rb] : s.remembered_enemy_buildings) {
                    if (dist2(c, rb.pos) <= 6 * 6) {
                        int w = 500;
                        if (is_superweapon_building(rb.type)) w = 1100;
                        else if (is_conyard(rb.type)) w = 1000;
                        else if (is_tech_lab(rb.type) || is_war_factory(rb.type) || is_shipyard(rb.type)) w = 900;
                        else if (is_refinery(rb.type) || is_power_plant(rb.type)) w = 780;
                        sum += w;
                    }
                }
                return sum;
            };

            for (const auto& e : s.enemies) {
                if (e.category != "building") continue;
                int sc = eval_center(e.pos());
                if (sc > best_sc) { best_sc = sc; best = e.pos(); }
            }
            for (const auto& [k, rb] : s.remembered_enemy_buildings) {
                int sc = eval_center(rb.pos);
                if (sc > best_sc) { best_sc = sc; best = rb.pos; }
            }
            if (!best.valid()) best = s.primary_enemy_target();

            if (best.valid()) {
                if (sw.target == "none") {
                    book.push_superweapon(ra_arena::request::superweapon(s.tick, sw.type));
                } else {
                    book.push_superweapon(ra_arena::request::superweapon(s.tick, sw.type, best.x, best.y));
                }
            }
            continue;
        }

        // 2. Force Shield -> defensive only on critical threatened building!
        if (str_contains(sw.type, "ForceShield")) {
            bool enemy_sw_imminent = false;
            for (const auto& t : s.enemy_sw_timers) {
                if (t.seconds_remaining <= 3) { enemy_sw_imminent = true; break; }
            }
            Point protect{0, 0};
            for (const auto& b : s.buildings) {
                if (!(is_conyard(b.type) || is_superweapon_building(b.type) || b.type == "GAWEAP" || b.type == "GAAIRC")) {
                    continue;
                }
                if (enemy_sw_imminent) {
                    protect = b.pos();
                    break;
                }
                if (b.health <= 60) {
                    for (const auto& e : s.enemies) {
                        if (dist2(b.pos(), e.pos()) <= 10 * 10) { protect = b.pos(); break; }
                    }
                    if (protect.valid()) break;
                }
            }
            if (protect.valid()) {
                book.push_superweapon(ra_arena::request::superweapon(s.tick, sw.type, protect.x, protect.y));
            }
            continue;
        }

        // 3. ParaDrop (if we captured a Tech Airport)
        if (str_contains(sw.type, "ParaDrop")) {
            Point dst = s.primary_enemy_target();
            if (dst.valid()) {
                book.push_superweapon(ra_arena::request::superweapon(s.tick, sw.type, dst.x, dst.y));
            }
            continue;
        }
    }
}

void run_ground_combat_and_support(BotState& s, OrderBook& book) {
    control_engineers(s, book);
    control_scouts(s, book);
    control_garrison_pyramids(s, book);
    control_harvesters(s, book);
    control_defensive_buildings(s, book);
    control_ground_army(s, book);
}

}  // namespace valkyrie
