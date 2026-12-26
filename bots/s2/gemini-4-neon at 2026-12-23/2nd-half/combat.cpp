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
    // Persistent 1-to-1 oil assignment! Each engineer gets ONE UNIQUE uncaptured oil derrick and STICKS TO IT
    // across ticks so 6 engineers sprint simultaneously to all 6 central oils instead of bunching onto 1 oil!
    // First clean up assignments for dead engineers or already-owned oils
    std::unordered_set<int> used_oils;
    for (auto it = s.engineer_oil_assignment.begin(); it != s.engineer_oil_assignment.end(); ) {
        if (s.unit_by_id.find(it->first) == s.unit_by_id.end() ||
            it->second < 0 || it->second >= static_cast<int>(s.known_oils.size()) ||
            s.known_oils[it->second].last_owner == "own") {
            it = s.engineer_oil_assignment.erase(it);
        } else {
            used_oils.insert(it->second);
            ++it;
        }
    }

    for (const auto& u : s.units) {
        if (!is_engineer(u.type) || !book.actor_free(u.id)) continue;

        // On Megawealth, NEVER send home-island engineers to walk across water to remote central oils!
        bool on_mega_home = (s.mode == GameMode::Megawealth && s.home_base.valid() &&
                             dist(u.pos(), s.home_base) <= 20.0);
        if (on_mega_home) continue;

        // Ensure this engineer has a persistent assigned oil index if any reachable uncaptured oil exists
        int assigned_oi = -1;
        auto as_it = s.engineer_oil_assignment.find(u.id);
        if (as_it != s.engineer_oil_assignment.end()) {
            assigned_oi = as_it->second;
        } else {
            double best_d = s.island_map ? 35.0 : 120.0;
            for (int oi = 0; oi < static_cast<int>(s.known_oils.size()); ++oi) {
                const auto& ko = s.known_oils[oi];
                if (ko.last_owner == "own" || used_oils.count(oi)) continue;
                double d = dist(u.pos(), ko.pos);
                if (d < best_d) { best_d = d; assigned_oi = oi; }
            }
            if (assigned_oi >= 0) {
                s.engineer_oil_assignment[u.id] = assigned_oi;
                used_oils.insert(assigned_oi);
            }
        }

        // 1. Check capture candidates: ONLY capture our assigned oil (or an adjacent enemy/neutral oil/building within 6 cells!)
        auto ait = s.actions_by_unit.find(u.id);
        if (ait != s.actions_by_unit.end()) {
            int best_cap = -1, best_sc = -100000;
            for (int idx : ait->second) {
                const ActionInfo& a = s.actions[idx];
                if (a.kind != "capture") continue;
                Point tp = u.pos();
                bool is_oil = false;
                int sc = 500;
                auto nit = s.neutral_by_id.find(a.target);
                if (nit != s.neutral_by_id.end()) {
                    const auto& nb = s.neutral_buildings[nit->second];
                    tp = nb.pos();
                    is_oil = is_oil_derrick(nb.type);
                    if (is_oil) sc = 1300;
                } else {
                    auto eit = s.enemy_by_id.find(a.target);
                    if (eit != s.enemy_by_id.end()) {
                        const auto& eb = s.enemies[eit->second];
                        tp = eb.pos();
                        is_oil = is_oil_derrick(eb.type);
                        if (is_oil) sc = 1250;
                        else if (is_conyard(eb.type) || is_superweapon_building(eb.type)) sc = 1150;
                        else if (is_war_factory(eb.type) || is_tech_lab(eb.type)) sc = 1050;
                        else sc = 850;
                    }
                }
                int d = static_cast<int>(dist(u.pos(), tp));
                if (s.island_map && d > 28) continue;

                // If we have an assigned oil, strongly prefer capturing THAT exact oil!
                if (assigned_oi >= 0 && is_oil) {
                    if (chebyshev(s.known_oils[assigned_oi].pos, tp) <= 2) {
                        sc += 1000;
                    } else if (d > 4) {
                        continue;  // Leave other oils for their assigned engineers!
                    }
                }
                sc -= d * 18;
                if (sc > best_sc) { best_sc = sc; best_cap = idx; }
            }
            if (best_cap >= 0) {
                if (can_issue_nav(s, u.id, 3) && book.push_candidate_actor(s.actions[best_cap])) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
                if (u.mission == "Capture" || u.moving) continue;
            }
        }

        // 2. March smoothly to our assigned oil derrick!
        if (assigned_oi >= 0 && can_issue_nav(s, u.id, 5)) {
            issue_nav(s, book, u, s.known_oils[assigned_oi].pos, false);
            continue;
        }

        // 3. Emergency engineer repair on land maps
        if (!s.island_map && ait != s.actions_by_unit.end()) {
            for (int idx : ait->second) {
                const ActionInfo& a = s.actions[idx];
                if (a.kind != "engineer_repair") continue;
                auto bit = s.building_by_id.find(a.target);
                if (bit != s.building_by_id.end() && s.buildings[bit->second].health < 45) {
                    if (book.push_candidate_actor(a)) break;
                }
            }
        }
    }
}

void control_scouts(BotState& s, OrderBook& book) {
    int scout_num = 0;
    for (const auto& u : s.units) {
        if (u.type != "DOG" || !book.actor_free(u.id)) continue;

        // Bite enemy infantry / engineers / spies / dogs!
        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (e.category != "infantry") continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (d > 16) continue;
            int sc = (is_engineer(e.type) || e.type == "SPY" || e.type == "TANY" || e.type == "DESO") ? 1100 : 750;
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

        // On island maps before NAYARD is placed, sprint toward inner coast (toward map_center) to reveal water ASAP!
        if (s.island_map && s.count_building("NAYARD") == 0 && s.home_base.valid()) {
            if (can_issue_nav(s, u.id, 5)) {
                double dx = s.map_center.x - s.home_base.x;
                double dy = s.map_center.y - s.home_base.y;
                double len = std::hypot(dx, dy);
                Point goal = s.map_center;
                if (len > 1.0 && s.tick < 90) {
                    // First sweep directly toward map center (inner shoreline!)
                    goal = {std::clamp(static_cast<int>(s.home_base.x + dx / len * 16.0), 2, 509),
                            std::clamp(static_cast<int>(s.home_base.y + dy / len * 16.0), 2, 509)};
                } else {
                    static constexpr int kDx[8] = {15, 11, 0, -11, -15, -11, 0, 11};
                    static constexpr int kDy[8] = {0, 11, 15, 11, 0, -11, -15, -11};
                    int dir = (s.tick / 10 + scout_num * 4) % 8;
                    goal = {std::clamp(s.home_base.x + kDx[dir], 2, 509),
                            std::clamp(s.home_base.y + kDy[dir], 2, 509)};
                }
                issue_nav(s, book, u, goal, false);
            }
            scout_num++;
            continue;
        }

        // On Megawealth, once a Dog is unloaded on the central island (dist from home > 22), patrol BOTH oil clusters
        // aggressively to bite enemy Engineers & Dogs!
        if (s.mode == GameMode::Megawealth && s.home_base.valid() && dist(u.pos(), s.home_base) > 22.0) {
            if (can_issue_nav(s, u.id, 5)) {
                static constexpr Point kPatrol[4] = {{76, 76}, {93, 92}, {73, 78}, {94, 94}};
                Point dst = kPatrol[(s.tick / 12 + scout_num * 2) % 4];
                if (dist2(u.pos(), dst) > 5 * 5) issue_nav(s, book, u, dst, true);
            }
            scout_num++;
            continue;
        }

        // Land maps: scout enemy starts!
        if (!s.island_map && !s.candidate_enemy_starts.empty() && can_issue_nav(s, u.id, 6)) {
            int idx = (s.active_scout_target_idx + scout_num) % static_cast<int>(s.candidate_enemy_starts.size());
            Point dst = s.candidate_enemy_starts[idx];
            if (s.enemy_base_found && !s.map.gem_samples.empty() && scout_num > 0) dst = s.map.gem_samples[0];
            if (dist2(u.pos(), dst) > 8 * 8) issue_nav(s, book, u, dst, false);
        }
        scout_num++;
    }
}

void control_garrison_pyramids(BotState& s, OrderBook& book) {
    if (s.neutral_buildings.empty()) return;
    std::vector<int> garrisonable;
    for (int i = 0; i < static_cast<int>(s.neutral_buildings.size()); ++i) {
        const auto& nb = s.neutral_buildings[i];
        if (nb.type == "CAEGYP02" || (nb.capacity > 0 && nb.occupants < nb.capacity && !is_oil_derrick(nb.type))) {
            if (s.home_base.valid() && dist(nb.pos(), s.home_base) <= 45.0) garrisonable.push_back(i);
        }
    }
    if (garrisonable.empty()) return;

    std::sort(garrisonable.begin(), garrisonable.end(), [&](int a, int b) {
        return dist2(s.neutral_buildings[a].pos(), s.home_base) <
               dist2(s.neutral_buildings[b].pos(), s.home_base);
    });

    const UnitInfo& target_b = s.neutral_buildings[garrisonable[0]];
    int want_add = std::max(0, 4 - std::max(0, target_b.occupants));
    if (want_add == 0) return;

    int sent = 0;
    for (const auto& u : s.units) {
        if (sent >= want_add) break;
        if (u.type != "E2" || !book.actor_free(u.id)) continue;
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

        bool idle = (u.mission == "Guard" || u.mission == "None" || u.mission.empty()) &&
                    !u.moving && s.stuck_ticks[u.id] >= 5;
        if (!idle) continue;

        auto ait = s.actions_by_unit.find(u.id);
        if (ait != s.actions_by_unit.end()) {
            int best_h = -1, best_d2 = std::numeric_limits<int>::max();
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

        int best_act = -1, best_sc = -100000;
        for (int idx : ait->second) {
            const ActionInfo& a = s.actions[idx];
            if (a.kind != "attack") continue;
            auto eit = s.enemy_by_id.find(a.target);
            if (eit == s.enemy_by_id.end()) continue;
            const UnitInfo& e = s.enemies[eit->second];
            int sc = enemy_priority_score(e, false, false) + (100 - e.health) * 4;
            if (b.type == "NAFLAK") {
                if (e.type == "BEAG" || e.type == "ZEP" || e.type == "DISK" || e.type == "ORCA") sc += 500;
                else if (e.type == "HORNET") sc -= 200;
            }
            if (sc > best_sc) { best_sc = sc; best_act = idx; }
        }
        if (best_act >= 0) book.push_candidate_actor(s.actions[best_act]);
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

    // 2. Battle & Meatgrind: Also check if ANY enemy combat unit is threatening our harvesters (within 42 cells of home_base)!
    Point base_threat_pos{0, 0};
    int base_threat_cnt = 0;
    for (const auto& e : s.enemies) {
        if (e.category != "building" && s.home_base.valid() && dist2(e.pos(), s.home_base) <= 42 * 42) {
            if (base_threat_cnt == 0 || dist2(e.pos(), s.home_base) < dist2(base_threat_pos, s.home_base)) {
                base_threat_pos = e.pos();
            }
            base_threat_cnt++;
        }
    }

    // Coordinated Rhino + Desolator + V3 + Apoc attack waves (LAND MAPS!)
    // CRITICAL: Match/Beat Astra's wave timing & tank-ball discipline!
    // Never trick-feed 4-6 Rhinos into 12 Rhinos, and once we have >= 10 Rhinos/Apocs (or outnumber visible enemy armor), CRUSH THEM!
    bool wave_on = false;
    if (!s.island_map) {
        int nveh = static_cast<int>(combat_vehicles.size());
        int nheavy = s.count_unit("HTNK") + s.count_unit("APOC");
        // In Meatgrind against France (`GTGCAN` Grand Cannon, range 15, min range 3!),
        // accumulate a HUGE Rhino deathball (16+ Rhinos!) before pushing, and rush right INTO min-range of Grand Cannons!
        int wave_thresh = (s.mode == GameMode::Meatgrind) ? (s.enemy_is_france ? 15 : 9) : 9;
        if (s.frame >= 18000 && !s.enemy_is_france) wave_thresh = 7;

        int vis_enemy_veh = 0;
        for (const auto& e : s.enemies) {
            if (e.category == "vehicle" && !is_harvester(e.type) && !is_mcv(e.type) && !is_aircraft_unit(e.type)) {
                vis_enemy_veh++;
            }
        }
        int needed = std::max(wave_thresh, std::min(16, vis_enemy_veh + 2));

        int forward_units = 0;
        Point enemy_t = s.primary_enemy_target();
        if (enemy_t.valid()) {
            for (int idx : combat_vehicles) {
                if (dist2(s.units[idx].pos(), enemy_t) <= 45 * 45) forward_units++;
            }
        }

        if (s.frame < s.wave_active_until_frame && (nheavy >= 5 || forward_units >= 3)) {
            wave_on = true;
        } else if (nheavy >= needed && base_threat_cnt == 0) {
            s.wave_active_until_frame = s.frame + 4200;
            s.wave_target = enemy_t;
            s.last_attack_wave_frame = s.frame;
            wave_on = true;
        } else if (nheavy >= 15) {
            s.wave_active_until_frame = s.frame + 4500;
            s.wave_target = enemy_t;
            wave_on = true;
        }
        if (wave_on) s.wave_target = enemy_t;
    }

    bool hunt_mode = (!s.island_map && wave_on && s.enemies.empty() && s.remembered_enemy_buildings.empty() &&
                      s.enemy_base_found && !s.candidate_enemy_starts.empty());

    // 1. Vehicles: HTNK (Rhino), APOC (Apocalypse), HTK (Flak Track), V3 (Rocket Launcher)
    int htk_guards = 0;
    int max_htk_guards = (!s.island_map && (s.enemy_is_korea || s.enemy_air_threat > 0)) ? 1 : 0;

    for (std::size_t vi = 0; vi < combat_vehicles.size(); ++vi) {
        const UnitInfo& u = s.units[combat_vehicles[vi]];
        const bool is_htk = (u.type == "HTK");
        const bool is_apoc = (u.type == "APOC");
        const bool is_v3 = (u.type == "V3");
        const bool can_aa = (is_htk || is_apoc);

        // Keep 1 Flak Track at home vs Korea Black Eagles / air raids
        if (is_htk && htk_guards < max_htk_guards && s.home_base.valid() &&
            dist2(u.pos(), s.home_base) <= 24 * 24) {
            htk_guards++;
            int best_air = -1, best_d2 = 24 * 24;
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

        // V3 standoff artillery micro (range 18, min range 5!)
        if (is_v3) {
            Point close_e{0, 0};
            int min_d2 = 7 * 7;
            for (const auto& e : s.enemies) {
                if (e.category == "building" || is_aircraft_unit(e.type)) continue;
                int d2 = dist2(u.pos(), e.pos());
                if (d2 < min_d2) { min_d2 = d2; close_e = e.pos(); }
            }
            if (close_e.valid() && can_issue_nav(s, u.id, 3)) {
                int dx = u.x - close_e.x, dy = u.y - close_e.y;
                Point kite{std::clamp(u.x + (dx >= 0 ? 5 : -5), 2, 509),
                           std::clamp(u.y + (dy >= 0 ? 5 : -5), 2, 509)};
                if (issue_nav(s, book, u, kite, false)) continue;
            }
            int best_e = -1, best_sc = -100000;
            for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
                const UnitInfo& e = s.enemies[ei];
                if (is_aircraft_unit(e.type)) continue;
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
                if (!act) continue;
                int d = static_cast<int>(dist(u.pos(), e.pos()));
                if (d < 5 || d > 19) continue;
                int sc = enemy_priority_score(e, true, false) - d * 6;
                if (is_base_defense(e.type) || e.category == "building") sc += 300;
                if (sc > best_sc) { best_sc = sc; best_e = ei; }
            }
            if (best_e >= 0) {
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
                if (act && can_issue_nav(s, u.id, 4) && book.push_candidate_actor(*act)) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            }
            if (can_issue_nav(s, u.id, 6)) {
                Point dst = wave_on && s.wave_target.valid() ? s.wave_target : s.rally_point();
                if (dist(u.pos(), dst) > 15.0) issue_nav(s, book, u, dst, false);
            }
            continue;
        }

        // Standard combat vehicle focus fire (HTNK, APOC, HTK)
        // CRITICAL MICRO INSIGHT (from Astra battle replay!):
        //   1. When enemy tanks are STILL FAR AWAY (> 11 cells), NEVER issue direct `attack <enemy_id>` from 25 cells away
        //      (that makes tanks trickle single-file into enemy fire!). Instead, `attack_march` AS A GROUP so all tanks advance together!
        //   2. Once within weapon/tactical engagement distance (<= 11 cells), FOCUS FIRE the lowest-HP nearest enemy combat unit!
        //   3. NEVER re-issue identical `attack` to the SAME target if `u.target == te.id` — let the tank shoot uninterrupted at max ROF!
        int direct_fire_range = s.island_map ? 18 : 11;

        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type) && !can_aa) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (d > direct_fire_range) continue;

            int sc = enemy_priority_score(e, false, false);
            if (is_htk && is_aircraft_unit(e.type)) sc += 380;
            if (is_htk && e.category == "infantry") sc += 250;
            if (!is_htk && (e.category == "vehicle" || is_base_defense(e.type))) sc += 180;
            // Massive focus-fire bonus on damaged targets + targets inside weapon range (<= 6 cells)!
            sc += (100 - e.health) * 10 - d * 18;
            if (d <= 6) sc += 260;
            if (s.home_base.valid() && dist2(e.pos(), s.home_base) <= 32 * 32) sc += 200;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }

        if (best_e >= 0) {
            const UnitInfo& te = s.enemies[best_e];
            // If already targeting this exact enemy (or firing at it), DO NOT re-order it!
            if (u.target == te.id && (u.can_fire_at_target || u.target_in_range || u.mission == "Attack")) {
                continue;
            }
            if (can_issue_nav(s, u.id, 3)) {
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", te.id);
                if (act && book.push_candidate_actor(*act)) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            }
            continue;
        }

        // Macro movement: base defense > wave attack > hunt-down > rally
        if (!can_issue_nav(s, u.id, 5)) continue;
        if (base_threat_cnt > 0 && base_threat_pos.valid()) {
            issue_nav(s, book, u, base_threat_pos, true);
        } else if (hunt_mode) {
            Point hdst = s.candidate_enemy_starts[vi % s.candidate_enemy_starts.size()];
            issue_nav(s, book, u, hdst, true);
        } else if (wave_on && s.wave_target.valid()) {
            issue_nav(s, book, u, s.wave_target, true);
        } else {
            // Keep standing army near our harvesters / forward rally (13 cells from home toward enemy!) so we intercept raids IMMEDIATELY!
            Point rp = s.rally_point();
            if (dist2(u.pos(), rp) > 9 * 9) issue_nav(s, book, u, rp, true);
        }
    }

    // 2. Infantry: IRAQ DESOLATORS (DESO!) + FLAK TROOPERS (FLAKT) + CONSCRIPTS (E2)
    for (int idx : combat_infantry) {
        const UnitInfo& u = s.units[idx];
        const bool is_deso = (u.type == "DESO");
        const bool is_flakt = (u.type == "FLAKT");

        // --- IRAQ DESOLATOR MICRO (DEPLOY RADIATION FIELD VS INFANTRY/TANKS!) ---
        if (is_deso) {
            // Count nearby enemy infantry & light vehicles within radiation radius (7 cells!)
            int enemy_inf_close = 0;
            int enemy_any_close = 0;
            int own_non_deso_inf_close = 0;
            for (const auto& e : s.enemies) {
                if (is_aircraft_unit(e.type) || e.category == "building") continue;
                int d2 = dist2(u.pos(), e.pos());
                if (d2 <= 8 * 8) {
                    enemy_any_close++;
                    if (e.category == "infantry") enemy_inf_close++;
                }
            }
            for (const auto& ally : s.units) {
                if (ally.id != u.id && ally.category == "infantry" && ally.type != "DESO" &&
                    dist2(u.pos(), ally.pos()) <= 6 * 6) {
                    own_non_deso_inf_close++;
                }
            }

            // Deploy radiation field immediately if >= 2 enemy infantry (or >= 3 enemy ground units) are within radius 8!
            // When defending against an infantry rush (e.g. opus56's Conscripts!), deploy EVEN IF friendly E2s are nearby —
            // losing 1 E2 to vaporize 30 Conscripts is a game-winning trade!
            if (!u.deployed &&
                (enemy_inf_close >= 4 || ((enemy_inf_close >= 2 || enemy_any_close >= 3) && own_non_deso_inf_close <= 1)) &&
                can_issue_nav(s, u.id, 6)) {
                const ActionInfo* dact = find_unit_action_kind(s, u.id, "deploy");
                if (dact && book.push_candidate_actor(*dact)) {
                    s.last_order_tick[u.id] = s.tick;
                    s.deso_deploy_frame[u.id] = s.frame;
                    continue;
                }
            }

            // Undeploy once enemies are gone so Desolator can march with our Rhinos or defend elsewhere!
            if (u.deployed && enemy_any_close == 0 && (s.frame - s.deso_deploy_frame[u.id] > 90) &&
                can_issue_nav(s, u.id, 8)) {
                const ActionInfo* dact = find_unit_action_kind(s, u.id, "deploy");
                if (dact && book.push_candidate_actor(*dact)) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            }
            // When enemy infantry rush is coming and Desolator isn't close enough yet, WALK CLOSER into the swarm before deploying!
            if (s.enemy_inf_rush_detected && enemy_inf_close < 2 && base_threat_cnt > 0 && base_threat_pos.valid() &&
                dist2(u.pos(), base_threat_pos) > 5 * 5 && can_issue_nav(s, u.id, 4)) {
                issue_nav(s, book, u, base_threat_pos, false);
                continue;
            }
            if (u.deployed) continue;
        }

        // Standard infantry targeting
        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type) && !is_flakt) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            int max_r = is_flakt ? 15 : (is_deso ? 14 : 11);
            if (d > max_r) continue;
            int sc = enemy_priority_score(e, false, false) + (100 - e.health) * 3 - d * 16;
            if (is_flakt && is_aircraft_unit(e.type)) sc += 500;
            if (is_deso && e.category == "infantry") sc += 400;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }
        if (best_e >= 0) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && can_issue_nav(s, u.id, 3) && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }

        if (can_issue_nav(s, u.id, 6)) {
            if (base_threat_cnt > 0 && base_threat_pos.valid()) {
                issue_nav(s, book, u, base_threat_pos, true);
            } else if (!s.island_map && wave_on && s.wave_target.valid()) {
                issue_nav(s, book, u, s.wave_target, true);
            } else {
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

        // 1. SPY PLANE (FREE FROM NARADR!) -> Reveal enemy base, then sweep EVERY hidden island / oil / corner so ZERO draws!
        if (str_contains(sw.type, "SpyPlane")) {
            Point target = s.primary_enemy_target();
            if (s.spy_plane_cycle == 0 && !s.candidate_enemy_starts.empty()) {
                target = s.candidate_enemy_starts[0];
            } else if (s.mode == GameMode::Megawealth && s.enemies.empty() ||
                       (s.mode == GameMode::Megawealth && s.spy_plane_cycle >= 2)) {
                // Sweep ALL possible hidden buildings on XMP10S4: enemy start, side oil islets (56,116) & (112,51), other 2 outer starts (84,40) & (80,124), and center!
                static constexpr Point kMegaSweep[6] = {{44,87}, {125,81}, {56,116}, {112,51}, {84,40}, {80,124}};
                // If we know no enemy buildings right now, sweep every spot!
                bool any_vis_bldg = false;
                for (const auto& e : s.enemies) if (e.category == "building") { any_vis_bldg = true; break; }
                if (!any_vis_bldg) {
                    target = kMegaSweep[s.spy_plane_cycle % 6];
                }
            } else if (s.mode == GameMode::Navalwar && s.spy_plane_cycle >= 2) {
                bool any_vis_bldg = false;
                for (const auto& e : s.enemies) if (e.category == "building") { any_vis_bldg = true; break; }
                if (!any_vis_bldg && !s.candidate_enemy_starts.empty()) {
                    target = s.candidate_enemy_starts[s.spy_plane_cycle % s.candidate_enemy_starts.size()];
                }
            } else if (s.enemy_base_found && s.spy_plane_cycle % 3 == 1 && !s.candidate_enemy_starts.empty()) {
                target = s.candidate_enemy_starts[(s.spy_plane_cycle / 3) % s.candidate_enemy_starts.size()];
            }
            if (target.valid()) {
                if (book.push_superweapon(ra_arena::request::superweapon(s.tick, sw.type, target.x, target.y))) {
                    s.last_spy_plane_frame = s.frame;
                    s.spy_plane_cycle++;
                }
            }
            continue;
        }

        // 2. NUCLEAR MISSILE (NAMISL) -> Nuke densest cluster of enemy buildings!
        if (str_contains(sw.type, "Nuke")) {
            Point best{0, 0};
            int best_sc = -1;
            auto eval_center = [&](Point c) {
                int sum = 0;
                for (const auto& e : s.enemies) {
                    if (e.category == "building" && dist2(c, e.pos()) <= 6 * 6) sum += enemy_priority_score(e, true, false);
                }
                for (const auto& [k, rb] : s.remembered_enemy_buildings) {
                    if (dist2(c, rb.pos) <= 6 * 6) sum += is_conyard(rb.type) ? 1000 : 750;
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
                book.push_superweapon(ra_arena::request::superweapon(s.tick, sw.type, best.x, best.y));
            }
            continue;
        }

        // 3. IRON CURTAIN (NAIRON) -> Make our attacking Rhino/Apoc/Dreadnought pack invincible during combat!
        if (str_contains(sw.type, "IronCurtain")) {
            Point best{0, 0};
            int best_cnt = 0;
            for (const auto& u : s.units) {
                if (u.type != "HTNK" && u.type != "APOC" && u.type != "DRED") continue;
                bool enemy_near = false;
                for (const auto& e : s.enemies) {
                    if (dist2(u.pos(), e.pos()) <= 14 * 14) { enemy_near = true; break; }
                }
                if (!enemy_near) continue;
                int cnt = 0;
                for (const auto& v : s.units) {
                    if ((v.type == "HTNK" || v.type == "APOC" || v.type == "DRED") && dist2(u.pos(), v.pos()) <= 4 * 4) cnt++;
                }
                if (cnt > best_cnt) { best_cnt = cnt; best = u.pos(); }
            }
            if (best_cnt >= 3 && best.valid()) {
                book.push_superweapon(ra_arena::request::superweapon(s.tick, sw.type, best.x, best.y));
            }
            continue;
        }

        // 4. FORCE SHIELD (NATECH) -> Emergency defense of critical buildings!
        if (str_contains(sw.type, "ForceShield")) {
            bool enemy_sw_imminent = false;
            for (const auto& t : s.enemy_sw_timers) {
                if (t.seconds_remaining <= 3) { enemy_sw_imminent = true; break; }
            }
            Point protect{0, 0};
            for (const auto& b : s.buildings) {
                if (!(is_conyard(b.type) || is_superweapon_building(b.type) || b.type == "NAWEAP" || b.type == "NAYARD" || b.type == "NATECH")) {
                    continue;
                }
                if (enemy_sw_imminent) { protect = b.pos(); break; }
                if (b.health <= 55) {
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
