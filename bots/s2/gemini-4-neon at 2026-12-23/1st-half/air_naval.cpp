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
    // Fallback to nearest move candidate
    auto it = s.actions_by_unit.find(u.id);
    if (it != s.actions_by_unit.end()) {
        int best_idx = -1;
        int best_d2 = std::numeric_limits<int>::max();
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

Point nearest_water_cell(const BotState& s, Point target, int max_radius = 18) {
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

int est_max_hp(std::string_view t) {
    if (t == "YAREFN" || t == "SMIN" || t == "ZEP") return 2000;
    if (t == "GAYARD" || t == "NAYARD" || t == "YAYARD") return 1500;
    if (t == "BSUB" || t == "GADEPT" || t == "NADEPT") return 1200;
    if (is_conyard(t) || is_war_factory(t) || t == "GAREFN" || t == "NAREFN" ||
        t == "GAWEAT" || t == "NAMISL" || t == "YAPPET" || t == "YAGNTC" ||
        t == "CAOILD" || t == "CMIN" || t == "HARV" || t == "NARADR") return 1000;
    if (t == "GTGCAN" || t == "NASAM" || t == "NAFLAK" || t == "GAOREP") return 900;
    if (t == "CARRIER" || t == "DRED" || t == "AEGIS" || t == "APOC" || t == "YAGGUN") return 800;
    if (t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR" || t == "GACSPH" || t == "NAIRON" || t == "NAPSIS") return 750;
    if (t == "GAAIRC" || t == "AMRADR" || t == "DEST" || t == "SUB" || t == "ATESLA" ||
        t == "TESLA" || t == "BFRT" || t == "DISK" || t == "GAROBO") return 600;
    if (is_tech_lab(t) || is_barracks(t) || t == "MIND") return 500;
    if (t == "HTNK" || t == "TNKD" || t == "HYD" || t == "GAPILL" || t == "NALASR" || t == "YAPSYT") return 400;
    if (t == "MTNK" || t == "LTNK" || t == "TTNK" || t == "LCRF" || t == "SAPC" || t == "YHVR" || t == "SCHP") return 300;
    if (t == "FV" || t == "MGTK" || t == "YTNK" || t == "DLPH" || t == "SQD" || t == "BEAG" || t == "ROBO") return 200;
    return 150;
}

int beag_damage_vs(std::string_view t) {
    // ORCAAP deals 75% vs concrete (ConYards, Shipyards, Superweapons), 100% vs almost everything else
    if (is_conyard(t) || is_shipyard(t) || is_superweapon_building(t)) return 150;
    return 200;
}

int count_aa_near(const BotState& s, Point p, int radius = 11) {
    int r2 = radius * radius;
    int aa = 0;
    for (const auto& e : s.enemies) {
        if (dist2(e.pos(), p) <= r2) {
            if (is_anti_air_building(e.type)) aa += 3;
            else if (e.type == "AEGIS") aa += 4;
            else if (is_anti_air_unit(e.type)) aa += 1;
        }
    }
    return aa;
}

void control_black_eagles(BotState& s, OrderBook& book) {
    std::vector<int> ready_beags;
    int total_beags = 0;

    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        const UnitInfo& u = s.units[i];
        if (u.type != "BEAG") continue;
        total_beags++;
        if (!book.actor_free(u.id)) continue;

        // If out of ammo or reloading, NEVER interrupt its reload/landing cycle!
        // Only intervene if it's flying far away from GAAIRC with 0 ammo and stuck in Guard/None.
        if (u.reloading || u.ammo == 0) {
            bool near_airfield = false;
            for (const auto& b : s.buildings) {
                if (b.type == "GAAIRC" && dist2(u.pos(), b.pos()) <= 4 * 4) {
                    near_airfield = true;
                    break;
                }
            }
            if (u.ammo == 0 && !u.reloading && !near_airfield &&
                (u.mission == "Guard" || u.mission == "None") && !u.moving &&
                s.stuck_ticks[u.id] > 10 && u.has_cap("enter") && can_issue_nav(s, u.id, 12)) {
                for (const auto& b : s.buildings) {
                    if (b.type == "GAAIRC") {
                        if (book.push_raw_actor(u.id, ra_arena::request::enter(s.tick, u.id, b.id))) {
                            s.last_order_tick[u.id] = s.tick;
                        }
                        break;
                    }
                }
            }
            continue;
        }

        // Skip if actively mid-attack run unless mission is Guard/Sleep/None or stuck
        bool is_ready_to_task = (u.ammo > 0 || u.ammo == -1) &&
                                (u.mission == "Guard" || u.mission == "Sleep" || u.mission == "None" ||
                                 u.mission.empty() || !u.moving);
        if (is_ready_to_task) {
            ready_beags.push_back(i);
        }
    }

    if (ready_beags.empty()) return;

    // 1. Check for emergency base defense targets (immediate strike, no salvo wait!)
    std::vector<int> base_threats;
    for (int i = 0; i < static_cast<int>(s.enemies.size()); ++i) {
        const UnitInfo& e = s.enemies[i];
        if (is_aircraft_unit(e.type)) continue;  // BEAG is Air-to-Ground only!
        if (s.home_base.valid() && dist2(e.pos(), s.home_base) <= 24 * 24 && e.category != "building") {
            base_threats.push_back(i);
        }
    }

    // 2. If no visible enemy buildings and enemy base not yet found, send 1 BEAG to recon enemy predicted start!
    bool has_visible_good_target = !base_threats.empty();
    if (!has_visible_good_target) {
        for (const auto& e : s.enemies) {
            if (!is_aircraft_unit(e.type)) { has_visible_good_target = true; break; }
        }
    }

    if (!has_visible_good_target) {
        Point recon_dst = s.primary_enemy_target();
        if (recon_dst.valid() && can_issue_nav(s, s.units[ready_beags[0]].id, 10)) {
            const UnitInfo& scout = s.units[ready_beags[0]];
            issue_move_or_march(s, book, scout, recon_dst, false);
        }
        return;
    }

    // 3. Coordinated salvo wait: wait for a salvo of at least min_salvo ready BEAGs unless defending base
    int min_salvo = 1;
    if (base_threats.empty()) {
        int max_cap = std::max(1, s.count_building("GAAIRC") * 4);
        // Launch 4-plane salvos (or full squadron if < 4) so we delete War Factories/Tech Labs/Refineries in ONE strike!
        if (total_beags >= 7) min_salvo = 5;
        else if (total_beags >= 4) min_salvo = 4;
        else if (total_beags >= 2) min_salvo = total_beags;
        else min_salvo = (s.frame < 9000 && s.credits >= 1200 && max_cap >= 2) ? 2 : 1;
        if (static_cast<int>(ready_beags.size()) < min_salvo) {
            return;
        }
    }

    // 4. Score all air-to-ground visible enemies
    struct TargetCand {
        int enemy_idx;
        int score;
        int beags_needed;
    };
    std::vector<TargetCand> cands;
    cands.reserve(s.enemies.size());

    for (int i = 0; i < static_cast<int>(s.enemies.size()); ++i) {
        const UnitInfo& e = s.enemies[i];
        if (is_aircraft_unit(e.type)) continue;  // BEAG cannot hit flying aircraft!

        // Check if at least one ready BEAG has an attack candidate for this enemy
        bool attackable = false;
        for (int bi : ready_beags) {
            if (find_unit_action_target(s, s.units[bi].id, "attack", e.id) != nullptr) {
                attackable = true;
                break;
            }
        }
        if (!attackable) continue;

        int sc = enemy_priority_score(e, true, false);
        if (s.home_base.valid() && dist2(e.pos(), s.home_base) <= 24 * 24 && e.category != "building") {
            sc += 350;  // defend base!
        }

        // AA danger penalty (heavier if target is NOT an AA unit itself)
        int aa = count_aa_near(s, e.pos(), 11);
        sc -= aa * 55;

        // If enemy has a lone or high-veterancy mobile AA (like Flak Track / IFV / Gattling Tank) guarding their base,
        // and we have a 2+ BEAG salvo, prioritize killing that AA unit or enemy Power Plants so our air force operates freely!
        if ((e.type == "HTK" || e.type == "FV" || e.type == "YTNK") && static_cast<int>(ready_beags.size()) >= 2 && aa <= 3) {
            sc += 520 + e.veterancy * 120;
        }

        // Bonus for damaged / 1-salvo killable targets!
        int cur_hp = std::max(50, (est_max_hp(e.type) * std::max(5, e.health)) / 100);
        int dmg = beag_damage_vs(e.type);
        int needed = std::max(1, (cur_hp + dmg - 1) / dmg);
        if (needed <= static_cast<int>(ready_beags.size())) {
            sc += 180;
        } else if (e.category == "building" && needed <= static_cast<int>(ready_beags.size()) + 2) {
            sc += 60;
        }
        if (e.health < 60) sc += (100 - e.health) * 2;

        // Extra bonus in Megawealth / Navalwar for enemy Oil Derricks & Shipyards
        if ((s.mode == GameMode::Megawealth || s.mode == GameMode::Navalwar) &&
            (is_oil_derrick(e.type) || is_shipyard(e.type))) {
            sc += 120;
        }

        cands.push_back({i, sc, needed});
    }

    if (cands.empty()) return;

    std::sort(cands.begin(), cands.end(), [](const TargetCand& a, const TargetCand& b) {
        return a.score > b.score;
    });

    // 5. Assign ready BEAGs across top targets avoiding overkill!
    std::size_t b_cursor = 0;
    for (const auto& tc : cands) {
        if (b_cursor >= ready_beags.size()) break;
        const UnitInfo& target = s.enemies[tc.enemy_idx];
        int aa = count_aa_near(s, target.pos(), 11);
        // Don't suicide BEAGs into enemy bases bristling with Flak Cannons + Flak Tracks unless we have a decisive 5+ salvo!
        if (aa >= 4 && static_cast<int>(ready_beags.size() - b_cursor) < 5 &&
            !is_superweapon_building(target.type) && !is_conyard(target.type)) {
            continue;
        }
        if (aa >= 6 && static_cast<int>(ready_beags.size() - b_cursor) < 6 &&
            !is_superweapon_building(target.type)) {
            continue;
        }
        int assigned = 0;
        while (b_cursor < ready_beags.size() && assigned < tc.beags_needed) {
            const UnitInfo& beag = s.units[ready_beags[b_cursor]];
            const ActionInfo* act = find_unit_action_target(s, beag.id, "attack", target.id);
            if (act && book.push_candidate_actor(*act)) {
                s.last_order_tick[beag.id] = s.tick;
                s.last_beag_salvo_frame = s.frame;
                assigned++;
            }
            b_cursor++;
        }
    }
}

void control_rocketeers(BotState& s, OrderBook& book) {
    std::vector<int> jjs;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        if (s.units[i].type == "JUMPJET" && book.actor_free(s.units[i].id)) {
            jjs.push_back(i);
        }
    }
    if (jjs.empty()) return;

    for (int idx : jjs) {
        const UnitInfo& u = s.units[idx];

        // Retreat critically damaged Rocketeer home
        if (u.health <= 35 && s.home_base.valid() && dist2(u.pos(), s.home_base) > 10 * 10) {
            if (can_issue_nav(s, u.id, 4)) issue_move_or_march(s, book, u, s.home_base, false);
            continue;
        }

        // Score visible enemies (prefer enemy aircraft, engineers, harvesters, oils, power, non-AA units)
        int best_e = -1;
        int best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int aa = count_aa_near(s, e.pos(), 10);
            // NEVER suicide small Rocketeer squads into enemy AA (Flak Track / IFV / Gattling / Flak Cannon / Patriot / Aegis)!
            if (aa >= 2 && jjs.size() < 5 && (!s.home_base.valid() || dist2(e.pos(), s.home_base) > 26 * 26)) {
                continue;
            }
            if (aa >= 1 && jjs.size() < 3 && !is_aircraft_unit(e.type) &&
                (!s.home_base.valid() || dist2(e.pos(), s.home_base) > 26 * 26)) {
                continue;
            }
            int sc = 0;
            if (is_aircraft_unit(e.type)) sc += 950;
            else if (is_engineer(e.type)) sc += 900;
            else if (is_harvester(e.type) || is_oil_derrick(e.type)) sc += 820;
            else if (is_power_plant(e.type) || is_conyard(e.type) || is_superweapon_building(e.type)) sc += 780;
            else if (e.category == "building" && !is_anti_air_building(e.type)) sc += 700;
            else if (!is_anti_air_unit(e.type)) sc += 620;
            else sc += 250;

            int d = static_cast<int>(dist(u.pos(), e.pos()));
            sc -= d * 8;
            sc += (100 - e.health) * 3;
            sc -= aa * 120;

            if (s.home_base.valid() && dist2(e.pos(), s.home_base) <= 26 * 26) sc += 300;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }

        if (best_e >= 0 && (jjs.size() >= 2 || best_sc >= 500)) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && can_issue_nav(s, u.id, 2)) {
                if (book.push_candidate_actor(*act)) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            }
        }

        // Otherwise group at rally or raid only when we have a safe mass (4+) and no heavy AA waiting
        if (can_issue_nav(s, u.id, 6)) {
            Point enemy_t = s.primary_enemy_target();
            if (jjs.size() >= 4 && count_aa_near(s, enemy_t, 12) <= 2) {
                issue_move_or_march(s, book, u, enemy_t, true);
            } else if (s.home_base.valid() && dist2(u.pos(), s.home_base) > 15 * 15) {
                issue_move_or_march(s, book, u, s.rally_point(), false);
            }
        }
    }
}

void control_naval_fleet(BotState& s, OrderBook& book) {
    std::vector<int> dests, aegises, carriers, dlphs;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        const UnitInfo& u = s.units[i];
        if (!book.actor_free(u.id)) continue;
        if (u.type == "DEST") dests.push_back(i);
        else if (u.type == "AEGIS") aegises.push_back(i);
        else if (u.type == "CARRIER") carriers.push_back(i);
        else if (u.type == "DLPH") dlphs.push_back(i);
    }

    int fleet_size = static_cast<int>(dests.size() + carriers.size() + dlphs.size());
    if (fleet_size == 0 && aegises.empty()) return;

    Point enemy_target = s.primary_enemy_target();
    Point fleet_water_goal = nearest_water_cell(s, enemy_target, 20);

    // Home water rally near shipyard
    Point yard_pos = s.home_base;
    for (const auto& b : s.buildings) {
        if (b.type == "GAYARD") { yard_pos = b.pos(); break; }
    }
    Point water_rally = nearest_water_cell(s, yard_pos, 12);
    // Offset rally slightly toward center/enemy
    if (enemy_target.valid()) {
        double dx = enemy_target.x - water_rally.x;
        double dy = enemy_target.y - water_rally.y;
        double len = std::hypot(dx, dy);
        if (len > 1.0) {
            Point shifted{std::clamp(static_cast<int>(water_rally.x + dx / len * 10.0), 2, 509),
                          std::clamp(static_cast<int>(water_rally.y + dy / len * 10.0), 2, 509)};
            water_rally = nearest_water_cell(s, shifted, 10);
        }
    }

    bool should_push = (fleet_size >= 3) || (s.mode == GameMode::Megawealth && fleet_size >= 2) ||
                       (s.enemy_naval_threat > 0 && fleet_size >= 2);

    // Fleet centroid for Aegis escort
    Point escort_anchor = water_rally;
    if (!carriers.empty()) {
        escort_anchor = s.units[carriers[0]].pos();
    } else if (!dests.empty()) {
        long long sx = 0, sy = 0;
        for (int idx : dests) { sx += s.units[idx].x; sy += s.units[idx].y; }
        escort_anchor = {static_cast<int>(sx / dests.size()), static_cast<int>(sy / dests.size())};
    }

    // 1. AEGIS Cruisers: focus-fire enemy air/missiles, escort Carriers/Fleet!
    for (int idx : aegises) {
        const UnitInfo& u = s.units[idx];
        int best_e = -1;
        int best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (!is_aircraft_unit(e.type)) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int sc = 1000 - static_cast<int>(dist(u.pos(), e.pos())) * 15;
            if (e.type == "BEAG" || e.type == "ZEP" || e.type == "DISK") sc += 300;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }
        if (best_e >= 0) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }
        if (can_issue_nav(s, u.id, 5) && dist2(u.pos(), escort_anchor) > 5 * 5) {
            Point safe_spot = nearest_water_cell(s, escort_anchor, 6);
            issue_move_or_march(s, book, u, safe_spot, false);
        }
    }

    // 2. CARRIERS: long-range standoff bombardment (range 25!), kite away from close enemy ships!
    for (int idx : carriers) {
        const UnitInfo& u = s.units[idx];
        // Check if an enemy warship is dangerously close (< 9 cells)
        Point close_threat{0, 0};
        int min_d2 = 9 * 9;
        for (const auto& e : s.enemies) {
            if (is_naval_unit(e.type) && e.type != "AEGIS" && e.type != "LCRF" && e.type != "SAPC" && e.type != "YHVR") {
                int d2 = dist2(u.pos(), e.pos());
                if (d2 < min_d2) { min_d2 = d2; close_threat = e.pos(); }
            }
        }
        if (close_threat.valid() && can_issue_nav(s, u.id, 3)) {
            int dx = u.x - close_threat.x;
            int dy = u.y - close_threat.y;
            Point away{std::clamp(u.x + (dx >= 0 ? 5 : -5), 2, 509),
                       std::clamp(u.y + (dy >= 0 ? 5 : -5), 2, 509)};
            issue_move_or_march(s, book, u, nearest_water_cell(s, away, 8), false);
            continue;
        }

        // Pick best bombardment target within standoff distance (range <= 26)
        int best_e = -1;
        int best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type)) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (d > 28) continue;
            int sc = enemy_priority_score(e, false, true) - d * 6 + (100 - e.health) * 2;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }
        if (best_e >= 0) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && can_issue_nav(s, u.id, 3) && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }

        // Sail into standoff range (~15 cells from target)
        if (can_issue_nav(s, u.id, 6)) {
            if (should_push && enemy_target.valid()) {
                double dx = u.x - enemy_target.x;
                double dy = u.y - enemy_target.y;
                double len = std::hypot(dx, dy);
                if (len > 20.0) {
                    issue_move_or_march(s, book, u, fleet_water_goal, false);
                }
            } else if (dist2(u.pos(), water_rally) > 8 * 8) {
                issue_move_or_march(s, book, u, water_rally, false);
            }
        }
    }

    // 3. DESTROYERS & DOLPHINS: frontline sea control, anti-sub, shore bombardment!
    std::vector<int> vanguard = dests;
    vanguard.insert(vanguard.end(), dlphs.begin(), dlphs.end());

    // Pick shared focus-fire enemy ship near fleet if any
    for (int idx : vanguard) {
        const UnitInfo& u = s.units[idx];
        bool is_dolphin = (u.type == "DLPH");

        int best_e = -1;
        int best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type)) continue;
            if (is_dolphin && !is_naval_unit(e.type) && !is_shipyard(e.type)) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            if (d > 26 && !should_push) continue;
            int sc = enemy_priority_score(e, false, true) - d * 12 + (100 - e.health) * 4;
            if (is_naval_unit(e.type)) sc += 200;
            if (e.type == "BSUB" || e.type == "SUB" || e.type == "SQD" || e.type == "DRED") sc += 180;
            if (s.home_base.valid() && dist2(e.pos(), s.home_base) <= 30 * 30) sc += 250;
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
            if (should_push) {
                // In Megawealth early game, patrol around central island oils if enemy base isn't coastal
                Point dst = fleet_water_goal;
                if (s.mode == GameMode::Megawealth && s.frame < 9000 && s.enemies.empty()) {
                    dst = nearest_water_cell(s, {82, 82}, 15);
                }
                issue_move_or_march(s, book, u, dst, true);
            } else if (dist2(u.pos(), water_rally) > 8 * 8) {
                issue_move_or_march(s, book, u, water_rally, true);
            }
        }
    }
}

void control_hover_tanks_and_swimmers(BotState& s, OrderBook& book) {
    // ROBO Hover Tanks (cross water!) + TANY + GHOST (swim across water & C4!)
    std::vector<int> robos;
    std::vector<int> swimmers;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        const UnitInfo& u = s.units[i];
        if (!book.actor_free(u.id)) continue;
        if (u.type == "ROBO") robos.push_back(i);
        else if (u.type == "TANY" || u.type == "GHOST") swimmers.push_back(i);
    }

    // ROBO hover tanks: accumulate a serious strike pack (8+ on island maps with coastal Teslas, 4+ otherwise)
    // and attack enemy's weakest flank (Refineries/Power/Harvesters), NOT trickling 3 at a time into 9 Teslas!
    if (!robos.empty() && !s.low_power && s.has_building("GAROBO")) {
        int want_pack = s.island_map ? 8 : 4;
        bool push = (static_cast<int>(robos.size()) >= want_pack) ||
                    (s.frame < s.wave_active_until_frame && robos.size() >= 3);
        if (static_cast<int>(robos.size()) >= want_pack) {
            s.wave_active_until_frame = std::max(s.wave_active_until_frame, s.frame + 1800);
        }
        Point dst = s.primary_enemy_target();
        for (int idx : robos) {
            const UnitInfo& u = s.units[idx];
            int best_e = -1, best_sc = -100000;
            for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
                const UnitInfo& e = s.enemies[ei];
                if (is_aircraft_unit(e.type)) continue;
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
                if (!act) continue;
                int d = static_cast<int>(dist(u.pos(), e.pos()));
                if (!push && d > 18 && dist2(e.pos(), s.home_base) > 28 * 28) continue;
                int sc = enemy_priority_score(e, false, false) - d * 10 + (100 - e.health) * 3;
                if (sc > best_sc) { best_sc = sc; best_e = ei; }
            }
            if (best_e >= 0) {
                const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
                if (act && can_issue_nav(s, u.id, 2) && book.push_candidate_actor(*act)) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            }
            if (can_issue_nav(s, u.id, 5)) {
                if (push && dst.valid()) issue_move_or_march(s, book, u, dst, true);
                else if (dist2(u.pos(), s.rally_point()) > 8 * 8) issue_move_or_march(s, book, u, s.rally_point(), true);
            }
        }
    }

    // Swimming Commandos: TANY & GHOST (can C4 enemy ships and buildings!)
    for (int idx : swimmers) {
        const UnitInfo& u = s.units[idx];
        // Check plant_c4 capability on nearby enemy buildings/ships
        if (u.has_cap("plant_c4")) {
            int best_e = -1, best_sc = -100000;
            for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
                const UnitInfo& e = s.enemies[ei];
                if (e.category != "building" && !is_naval_unit(e.type)) continue;
                int d = static_cast<int>(dist(u.pos(), e.pos()));
                if (d > 22) continue;
                int sc = enemy_priority_score(e, true, true) - d * 15;
                if (sc > best_sc) { best_sc = sc; best_e = ei; }
            }
            if (best_e >= 0 && can_issue_nav(s, u.id, 3)) {
                if (book.push_raw_actor(u.id, ra_arena::request::plant_c4(s.tick, u.id, s.enemies[best_e].id))) {
                    s.last_order_tick[u.id] = s.tick;
                    continue;
                }
            }
        }

        // Direct attack on enemy infantry/vehicles/ships
        int best_e = -1, best_sc = -100000;
        for (int ei = 0; ei < static_cast<int>(s.enemies.size()); ++ei) {
            const UnitInfo& e = s.enemies[ei];
            if (is_aircraft_unit(e.type)) continue;
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", e.id);
            if (!act) continue;
            int d = static_cast<int>(dist(u.pos(), e.pos()));
            int sc = enemy_priority_score(e, false, true) - d * 14;
            if (e.category == "infantry") sc += 200;
            if (is_naval_unit(e.type) || e.category == "building") sc += 250;
            if (sc > best_sc) { best_sc = sc; best_e = ei; }
        }
        if (best_e >= 0 && can_issue_nav(s, u.id, 2)) {
            const ActionInfo* act = find_unit_action_target(s, u.id, "attack", s.enemies[best_e].id);
            if (act && book.push_candidate_actor(*act)) {
                s.last_order_tick[u.id] = s.tick;
                continue;
            }
        }

        if (can_issue_nav(s, u.id, 6)) {
            issue_move_or_march(s, book, u, s.primary_enemy_target(), true);
        }
    }
}

void control_transports_for_oils(BotState& s, OrderBook& book) {
    // Handles LCRF Hover Transports & SHAD Nighthawks for grabbing remote Oil Derricks (Megawealth & Navalwar!)
    std::vector<int> transport_idxs;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        const UnitInfo& u = s.units[i];
        if ((u.type == "LCRF" || u.type == "SHAD") && book.actor_free(u.id)) {
            transport_idxs.push_back(i);
        }
    }
    if (transport_idxs.empty()) return;

    // Find waiting home-island engineers (not near a local uncaptured oil)
    // NOTE: On XMP10S4 Megawealth, home island has NO oil derricks (closest central oil is ~29 cells away from wp0!).
    // On XTsunami Navalwar, home oils are within ~18 cells of home_base.
    std::vector<int> waiting_engs;
    for (int i = 0; i < static_cast<int>(s.units.size()); ++i) {
        const UnitInfo& u = s.units[i];
        if (!is_engineer(u.type) || !book.actor_free(u.id)) continue;
        if (s.home_base.valid() && dist(u.pos(), s.home_base) <= 28.0) {
            bool local_oil = false;
            if (s.mode != GameMode::Megawealth) {
                for (const auto& ko : s.known_oils) {
                    if (ko.last_owner != "own" && dist(ko.pos, s.home_base) <= 22.0) { local_oil = true; break; }
                }
            }
            if (!local_oil) waiting_engs.push_back(i);
        }
    }

    // Best remote uncaptured oil derrick
    auto pick_remote_oil = [&](Point from) -> Point {
        Point best{0, 0};
        double best_d = 1e9;
        for (const auto& ko : s.known_oils) {
            if (ko.last_owner == "own") continue;
            if (s.home_base.valid() && dist(ko.pos, s.home_base) <= 25.0) continue;
            double d = dist(from, ko.pos);
            // Prefer central island cluster on Megawealth (around 70..100)
            if (s.mode == GameMode::Megawealth && ko.pos.x >= 68 && ko.pos.x <= 100 && ko.pos.y >= 68 && ko.pos.y <= 100) {
                d *= 0.65;
            }
            if (d < best_d) { best_d = d; best = ko.pos; }
        }
        return best;
    };

    for (int tidx : transport_idxs) {
        const UnitInfo& tr = s.units[tidx];
        auto& tm = s.transports[tr.id];
        int occ = std::max(0, tr.occupants);

        // If carrying troops, sail & unload!
        if (occ > 0) {
            // Wait briefly if still near home island and more engineers are right next to us to board
            bool loading_more = (tm.phase == TransportMission::Phase::Loading) &&
                                !waiting_engs.empty() && occ < 3 && tr.free_slots() > 0 &&
                                (s.frame - tm.last_progress_frame < 360) &&
                                dist(tr.pos(), s.home_base) <= 26.0;

            if (loading_more) {
                // Board nearby engineers into transport
                for (int eidx : waiting_engs) {
                    const UnitInfo& eng = s.units[eidx];
                    if (!book.actor_free(eng.id)) continue;
                    const ActionInfo* bact = find_unit_action_target(s, eng.id, "board", tr.id);
                    if (bact) {
                        book.push_candidate_actor(*bact);
                    } else if (eng.has_cap("board")) {
                        book.push_raw_actor(eng.id, ra_arena::request::board(s.tick, eng.id, tr.id));
                    } else if (can_issue_nav(s, eng.id, 4)) {
                        issue_move_or_march(s, book, eng, tr.pos(), false);
                    }
                }
                // Move transport right up to the waiting engineer on shore
                if (can_issue_nav(s, tr.id, 4)) {
                    const UnitInfo& eng = s.units[waiting_engs[0]];
                    if (dist2(tr.pos(), eng.pos()) > 4 * 4) {
                        issue_move_or_march(s, book, tr, eng.pos(), false);
                    }
                }
                continue;
            }

            // Transition to Sailing
            if (tm.phase == TransportMission::Phase::Loading || !tm.target.valid()) {
                tm.phase = TransportMission::Phase::Sailing;
                tm.target = pick_remote_oil(tr.pos());
                if (!tm.target.valid()) tm.target = s.primary_enemy_target();
                tm.last_progress_frame = s.frame;
            }

            // Refresh target if already owned by us
            for (const auto& ko : s.known_oils) {
                if (chebyshev(ko.pos, tm.target) <= 2 && ko.last_owner == "own") {
                    Point next_oil = pick_remote_oil(tr.pos());
                    if (next_oil.valid()) tm.target = next_oil;
                    break;
                }
            }

            double d_target = dist(tr.pos(), tm.target);
            bool emergency_unload = (tr.health <= 45 && s.map.is_land(tr.x, tr.y));
            if (d_target <= 7.0 || emergency_unload) {
                tm.phase = TransportMission::Phase::Unloading;
                const ActionInfo* uact = find_unit_action_kind(s, tr.id, "unload");
                if (uact) {
                    book.push_candidate_actor(*uact);
                    tm.last_progress_frame = s.frame;
                    continue;
                }
                // Step onto clear land cell adjacent to target so unload becomes valid
                if (can_issue_nav(s, tr.id, 3)) {
                    Point land = nearest_land_cell(s, tm.target, 6);
                    issue_move_or_march(s, book, tr, land, false);
                }
                continue;
            }

            // Sail toward landing zone near target oil
            if (can_issue_nav(s, tr.id, 5)) {
                Point land = nearest_land_cell(s, tm.target, 5);
                issue_move_or_march(s, book, tr, land, false);
            }
            continue;
        }

        // Empty transport: if waiting engineers exist and remote oils exist, go pick them up!
        Point next_oil = pick_remote_oil(s.home_base);
        if (!waiting_engs.empty() && next_oil.valid()) {
            if (tm.phase != TransportMission::Phase::Loading) {
                tm.phase = TransportMission::Phase::Loading;
                tm.last_progress_frame = s.frame;
            }
            const UnitInfo& eng = s.units[waiting_engs[0]];
            if (dist2(tr.pos(), eng.pos()) > 4 * 4) {
                if (can_issue_nav(s, tr.id, 4)) {
                    // Hover transport (LCRF) can drive directly onto land right next to our engineers!
                    issue_move_or_march(s, book, tr, eng.pos(), false);
                }
            }
            for (int eidx : waiting_engs) {
                const UnitInfo& e = s.units[eidx];
                if (!book.actor_free(e.id)) continue;
                const ActionInfo* bact = find_unit_action_target(s, e.id, "board", tr.id);
                if (bact) {
                    book.push_candidate_actor(*bact);
                } else if (e.has_cap("board") && dist2(e.pos(), tr.pos()) <= 18 * 18) {
                    book.push_raw_actor(e.id, ra_arena::request::board(s.tick, e.id, tr.id));
                } else if (can_issue_nav(s, e.id, 4)) {
                    issue_move_or_march(s, book, e, tr.pos(), false);
                }
            }
        } else if (s.home_base.valid() && dist2(tr.pos(), s.home_base) > 22 * 22 && can_issue_nav(s, tr.id, 8)) {
            // Return near home island to wait safely
            tm.phase = TransportMission::Phase::Returning;
            issue_move_or_march(s, book, tr, nearest_water_cell(s, s.home_base, 14), false);
        }
    }
}

}  // namespace

void run_air_and_naval(BotState& s, OrderBook& book) {
    control_transports_for_oils(s, book);
    control_black_eagles(s, book);
    control_rocketeers(s, book);
    control_naval_fleet(s, book);
    control_hover_tanks_and_swimmers(s, book);
}

}  // namespace valkyrie
