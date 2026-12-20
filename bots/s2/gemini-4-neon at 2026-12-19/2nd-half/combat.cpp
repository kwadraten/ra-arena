#include "bot.hpp"

#include <algorithm>
#include <cmath>
#include <limits>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

namespace kb {
namespace {

struct UnitActionIndex {
    std::unordered_map<std::string_view, std::vector<int>> attack;
    std::unordered_map<std::string_view, std::vector<int>> harvest;
    std::unordered_map<std::string_view, std::vector<int>> capture;
    std::unordered_map<std::string_view, std::vector<int>> board;
    std::unordered_map<std::string_view, std::vector<int>> unload;
    std::unordered_map<std::string_view, std::vector<int>> deploy;
};

UnitActionIndex build_action_index(const BotState& st) {
    UnitActionIndex idx;
    for (int i : st.act_attack) idx.attack[st.actions[i].unit].push_back(i);
    for (int i : st.act_harvest) idx.harvest[st.actions[i].unit].push_back(i);
    for (int i : st.act_capture) idx.capture[st.actions[i].unit].push_back(i);
    for (int i : st.act_board) idx.board[st.actions[i].unit].push_back(i);
    for (int i : st.act_unload) idx.unload[st.actions[i].unit].push_back(i);
    for (int i : st.act_deploy) idx.deploy[st.actions[i].unit].push_back(i);
    return idx;
}

bool is_oil_owned_by_us(const BotState& st, int ox, int oy) {
    for (const auto& b : st.buildings) {
        if (b.type == "CAOILD" && dist2(b.x, b.y, ox, oy) <= 2) return true;
    }
    return false;
}

std::vector<Point> get_unowned_oils(const BotState& st) {
    std::vector<Point> out;
    for (const auto& n : st.neutrals) {
        if (n.type == "CAOILD" && !is_oil_owned_by_us(st, n.x, n.y)) {
            out.push_back({n.x, n.y});
        }
    }
    for (const auto& ko : st.known_oils) {
        if (is_oil_owned_by_us(st, ko.x, ko.y)) continue;
        bool dup = false;
        for (const auto& p : out) {
            if (dist2(p.x, p.y, ko.x, ko.y) <= 2) { dup = true; break; }
        }
        if (!dup) out.push_back(ko);
    }
    return out;
}

int pick_best_attack_action(const BotState& st, const std::vector<int>& cand_indices,
                            std::string_view attacker_type, int ax, int ay,
                            const std::unordered_map<std::string_view, int>& focus_counts) {
    int best_act = -1;
    int best_score = std::numeric_limits<int>::min();
    for (int act_i : cand_indices) {
        const auto& a = st.actions[act_i];
        auto it = st.enemy_idx_by_id.find(a.target);
        if (it == st.enemy_idx_by_id.end()) continue;
        const auto& e = st.enemies[it->second];
        int sc = score_enemy_target(st, e, attacker_type, ax, ay);
        auto fit = focus_counts.find(e.id);
        int already = (fit == focus_counts.end()) ? 0 : fit->second;
        if (already > 0 && already < 4 && e.health > 20) {
            sc += 95;
        }
        if (sc > best_score) {
            best_score = sc;
            best_act = act_i;
        }
    }
    return best_act;
}

// Safe interior sweep points strictly guaranteed inside the playable isometric diamond!
std::vector<Point> build_safe_sweep_points(const BotState& st) {
    std::vector<Point> pts;
    for (const auto& sp : st.candidate_enemy_spawns) {
        pts.push_back(st.clamp_playable(sp.x, sp.y));
    }
    for (const auto& o : st.known_oils) {
        pts.push_back(st.clamp_playable(o.x, o.y));
    }
    // 5 interior diamond points (center + 4 quarter-diamond points strictly inside playable bounds!)
    const int s_mid = (st.diag_s_min + st.diag_s_max) / 2;
    const int d_mid = (st.diag_d_min + st.diag_d_max) / 2;
    const int s_span = (st.diag_s_max - st.diag_s_min) / 4;
    const int d_span = (st.diag_d_max - st.diag_d_min) / 4;
    auto from_sd = [&](int s, int d) -> Point {
        return st.clamp_playable((s + d) / 2, (s - d) / 2);
    };
    pts.push_back(from_sd(s_mid, d_mid));
    pts.push_back(from_sd(s_mid - s_span, d_mid));
    pts.push_back(from_sd(s_mid + s_span, d_mid));
    pts.push_back(from_sd(s_mid, d_mid - d_span));
    pts.push_back(from_sd(s_mid, d_mid + d_span));
    return pts;
}

// ===========================================================================
// 1. Harvester (CMIN) management
// CRITICAL FIX FROM MIDFIELD DATA:
// - NEVER issue raw `Move` to refinery when cargo >= 15 (caused 3,800-frame 0-income stalls)!
// - ONLY issue a `harvest` candidate action if CMIN is completely stationary with unchanged cargo
//   for >= 18 ticks (288 frames), which means VERA20K's native auto-harvest genuinely stalled.
// - Never touch a CMIN that is moving or filling up!
// ===========================================================================
void manage_harvesters(BotState& st, OrderBook& book, const UnitActionIndex& idx) {
    for (const auto& u : st.units) {
        if (!is_harvester(u.type)) continue;
        if (book.actor_used(u.id)) continue;

        // Track stuck ticks ONLY when BOTH position AND cargo are unchanged!
        // Encode (x, y, cargo) check using last_unit_pos + unit_stuck_ticks
        auto pit = st.last_unit_pos.find(u.id);
        bool same_pos = (pit != st.last_unit_pos.end() && pit->second.x == u.x && pit->second.y == u.y);
        if (same_pos && u.cargo == 0) {
            st.unit_stuck_ticks[u.id] += 1;
        } else if (same_pos && u.cargo > 0 && u.cargo < 20) {
            // While mining a tile, cargo increments every ~25 frames; only count as stuck if frozen > 24 ticks!
            st.unit_stuck_ticks[u.id] += 1;
        } else {
            st.unit_stuck_ticks[u.id] = 0;
        }
        st.last_unit_pos[u.id] = {u.x, u.y};

        int stuck = st.unit_stuck_ticks[u.id];
        int last_h = st.last_harvest_frame.count(u.id) ? st.last_harvest_frame[u.id] : -10000;
        int need_ticks = (u.cargo == 0) ? 16 : 32;
        if (stuck < need_ticks || (st.frame - last_h) < 360) continue;

        // ALWAYS use a native `harvest` candidate action (so CMIN stays in Harvest mission and auto-teleports back when full!)
        auto hit = idx.harvest.find(u.id);
        if (hit != idx.harvest.end() && !hit->second.empty()) {
            int best_act = -1;
            double best_sc = -1e18;
            for (int act_i : hit->second) {
                const auto& a = st.actions[act_i];
                double d = dist(u.x, u.y, a.x, a.y);
                double sc = -d;
                if (a.x >= 0 && a.y >= 0 && a.x < BotState::kGridDim && a.y < BotState::kGridDim) {
                    if (st.ore_grid[a.y * BotState::kGridDim + a.x] == 2) sc += 14.0;
                }
                if (sc > best_sc) {
                    best_sc = sc;
                    best_act = act_i;
                }
            }
            if (best_act >= 0 && book.push_action(st.actions[best_act])) {
                st.last_harvest_frame[u.id] = st.frame;
                st.unit_stuck_ticks[u.id] = 0;
            }
        } else if (u.cargo == 0 && st.nearest_ore.valid()) {
            // Only move toward ore if completely empty and no harvest candidate exists
            if (issue_move_or_march(st, book, u, st.nearest_ore.x, st.nearest_ore.y, false)) {
                st.last_harvest_frame[u.id] = st.frame;
                st.unit_stuck_ticks[u.id] = 0;
            }
        }
    }
}

// ===========================================================================
// 2. Oil Derrick Capture & LCRF Amphibious Transport (NavalWar & MegaWealth!)
// ===========================================================================
void manage_engineers_and_transports(BotState& st, OrderBook& book, const UnitActionIndex& idx) {
    const auto unowned_oils = get_unowned_oils(st);

    std::vector<const UnitInfo*> engineers_needing_ferry;
    std::vector<const UnitInfo*> lcrfs;
    for (const auto& u : st.units) {
        if (u.type == "LCRF") lcrfs.push_back(&u);
    }

    // Collect ALL unowned oils (BOTH neutral AND enemy-owned CAOILD — engineers can capture enemy CAOILD too!)
    std::vector<Point> capture_oils = unowned_oils;
    if (st.mode == GameMode::MegaWealth) {
        for (const auto& e : st.enemies) {
            if (e.type == "CAOILD") {
                bool dup = false;
                for (const auto& p : capture_oils) {
                    if (dist2(p.x, p.y, e.x, e.y) <= 2) { dup = true; break; }
                }
                if (!dup) capture_oils.push_back({e.x, e.y});
            }
        }
    }

    for (const auto& u : st.units) {
        if (u.type != "ENGINEER") continue;
        if (book.actor_used(u.id)) continue;

        Point local_oil{0, 0};
        double best_oil_d = 1e9;
        for (const auto& o : capture_oils) {
            double d = dist(u.x, u.y, o.x, o.y);
            if (d < best_oil_d) {
                best_oil_d = d;
                local_oil = o;
            }
        }

        bool can_walk_to_oil = false;
        if (!st.is_island_map) {
            can_walk_to_oil = local_oil.valid();
        } else if (st.mode == GameMode::NavalWar) {
            can_walk_to_oil = local_oil.valid() && best_oil_d <= 28.0;
        } else if (st.mode == GameMode::MegaWealth) {
            // Once unloaded off our home island (dist from home >= 24.0), NEVER re-board LCRF if any oil is within 34 cells!
            can_walk_to_oil = local_oil.valid() &&
                              dist(u.x, u.y, st.home.x, st.home.y) >= 24.0 &&
                              best_oil_d <= 34.0;
        }

        if (can_walk_to_oil) {
            // ALWAYS prefer capturing CAOILD (neutral OR enemy!) over other distant enemy buildings!
            auto cit = idx.capture.find(u.id);
            if (cit != idx.capture.end() && !cit->second.empty()) {
                int best_act = -1;
                double best_d = 34.0;
                for (int act_i : cit->second) {
                    const auto& a = st.actions[act_i];
                    double td = (a.x >= 0 && a.y >= 0) ? dist(u.x, u.y, a.x, a.y) : 999.0;
                    // Prefer CAOILD within 34 cells (check neutral or enemy CAOILD)
                    bool is_oil_tgt = false;
                    for (const auto& n : st.neutrals) if (n.id == a.target && n.type == "CAOILD") { is_oil_tgt = true; break; }
                    if (!is_oil_tgt) {
                        auto eit = st.enemy_idx_by_id.find(a.target);
                        if (eit != st.enemy_idx_by_id.end() && st.enemies[eit->second].type == "CAOILD") is_oil_tgt = true;
                    }
                    double eff_d = is_oil_tgt ? td : (td + 40.0);
                    if (td <= 34.0 && eff_d < best_d) {
                        best_d = eff_d;
                        best_act = act_i;
                    }
                }
                if (best_act >= 0) {
                    if (st.tick % 4 == 0 || best_d <= 6.0) {
                        if (book.push_action(st.actions[best_act])) continue;
                    } else {
                        continue;
                    }
                }
            }
            if (st.tick % 6 == 0) {
                issue_move_or_march(st, book, u, local_oil.x, local_oil.y, false);
            }
            continue;
        }

        if (st.is_island_map && !unowned_oils.empty()) {
            engineers_needing_ferry.push_back(&u);
            auto bit = idx.board.find(u.id);
            if (bit != idx.board.end() && !bit->second.empty()) {
                if (st.tick % 4 == 0) {
                    if (book.push_action(st.actions[bit->second.front()])) continue;
                } else {
                    continue;
                }
            }
            const UnitInfo* nearest_lcrf = nullptr;
            double best_ld = 1e9;
            for (const UnitInfo* tr : lcrfs) {
                int cap = (tr->capacity > 0) ? tr->capacity : 12;
                if (tr->occupants >= cap) continue;
                double d = dist(u.x, u.y, tr->x, tr->y);
                if (d < best_ld) { best_ld = d; nearest_lcrf = tr; }
            }
            if (nearest_lcrf && best_ld > 2.5 && st.tick % 6 == 0) {
                issue_move_or_march(st, book, u, nearest_lcrf->x, nearest_lcrf->y, false);
            }
        }
    }

    // Manage LCRFs (VERA20K omits `occupants`, so `idx.unload` tells us LCRF has passengers!)
    for (const UnitInfo* tr : lcrfs) {
        if (book.actor_used(tr->id)) continue;

        auto uit = idx.unload.find(tr->id);
        const bool has_passengers = (tr->occupants > 0) || (uit != idx.unload.end() && !uit->second.empty());

        if (has_passengers) {
            bool waiting_for_more = false;
            if (dist(tr->x, tr->y, st.home.x, st.home.y) <= 22.0) {
                for (const UnitInfo* eng : engineers_needing_ferry) {
                    if (dist(tr->x, tr->y, eng->x, eng->y) <= 14.0) {
                        waiting_for_more = true;
                        break;
                    }
                }
            }
            if (waiting_for_more) continue;

            // Find best unowned (or enemy!) oil to ferry to!
            Point target_oil{0, 0};
            double best_sc = 1e9;
            for (const auto& o : capture_oils) {
                double d = dist(tr->x, tr->y, o.x, o.y);
                if (st.mode == GameMode::MegaWealth && dist(o.x, o.y, 84, 84) < 22.0) {
                    d -= 18.0;
                }
                if (d < best_sc) { best_sc = d; target_oil = o; }
            }
            if (!target_oil.valid()) target_oil = pick_enemy_target_point(st);

            double real_d = dist(tr->x, tr->y, target_oil.x, target_oil.y);
            // Unload when right next to target oil on the oil island (real_d <= 7.0 AND off home island!)
            if (real_d <= 7.0 && dist(tr->x, tr->y, st.home.x, st.home.y) >= 24.0 &&
                uit != idx.unload.end() && !uit->second.empty()) {
                book.push_action(st.actions[uit->second.front()]);
                continue;
            }
            if (st.tick % 5 == 0) {
                issue_move_or_march(st, book, *tr, target_oil.x, target_oil.y, false);
            }
        } else {
            if (!engineers_needing_ferry.empty()) {
                const UnitInfo* eng = engineers_needing_ferry.front();
                double d = dist(tr->x, tr->y, eng->x, eng->y);
                if (d > 6.0 && st.tick % 5 == 0) {
                    issue_move_or_march(st, book, *tr, eng->x, eng->y, false);
                }
            } else if (!st.enemy_base_confirmed && !st.candidate_enemy_spawns.empty()) {
                Point sp = st.candidate_enemy_spawns[st.next_scout_spawn_idx % st.candidate_enemy_spawns.size()];
                if (st.tick % 12 == 0) {
                    issue_move_or_march(st, book, *tr, sp.x, sp.y, false);
                }
            }
        }
    }
}

// ===========================================================================
// 3. Korea Black Eagle (BEAG) Coordinated Alpha-Strike Squadron!
// ===========================================================================
void manage_black_eagles(BotState& st, OrderBook& book, const UnitActionIndex& idx) {
    std::vector<const UnitInfo*> all_beags;
    std::vector<const UnitInfo*> ready_beags;

    std::vector<const UnitInfo*> airfields;
    for (const auto& b : st.buildings) {
        if (b.type == "GAAIRC") airfields.push_back(&b);
    }

    for (const auto& u : st.units) {
        if (u.type != "BEAG") continue;
        all_beags.push_back(&u);
        if (book.actor_used(u.id)) continue;

        bool near_pad = false;
        for (const auto* af : airfields) {
            if (dist2(u.x, u.y, af->x, af->y) <= 36) {
                near_pad = true;
                break;
            }
        }

        // Exact pad check (NOT <=1 cell wobble!): a circling BEAG moves 1-2 cells/tick while a landed/rearming
        // BEAG sits at EXACTLY the same (x, y) on the GAAIRC helipad!
        auto pit = st.last_unit_pos.find(u.id);
        bool exact_same = (pit != st.last_unit_pos.end() && pit->second.x == u.x && pit->second.y == u.y);
        if (near_pad && exact_same) {
            st.unit_stuck_ticks[u.id] += 1;
        } else {
            st.unit_stuck_ticks[u.id] = 0;
        }
        st.last_unit_pos[u.id] = {u.x, u.y};

        int last_atk = st.last_beag_attack_frame.count(u.id) ? st.last_beag_attack_frame[u.id] : -10000;
        int since_atk = st.frame - last_atk;

        // CRITICAL: Never attack again within 260 frames of last attack!
        // A BEAG takes ~160-200 frames for round-trip + ~80-100 frames to land & rearm!
        // Firing too early aborts landing and causes infinite circling with 0 ammo!
        bool is_ready = (last_atk < 0) ||
                        (since_atk >= 240 && st.unit_stuck_ticks[u.id] >= 5) ||
                        (since_atk >= 560);

        if (is_ready) {
            ready_beags.push_back(&u);
        }
    }

    if (ready_beags.empty()) return;

    std::unordered_map<std::string_view, int> target_score;
    std::vector<std::string_view> ranked_targets;
    for (const UnitInfo* b : ready_beags) {
        auto ait = idx.attack.find(b->id);
        if (ait == idx.attack.end()) continue;
        // CRITICAL: NEVER target underwater SUB/BSUB/SQD/DLPH with BEAG! (AirToGroundMissile cannot hit submerged targets!)
        for (int act_i : ait->second) {
            const auto& a = st.actions[act_i];
            if (target_score.count(a.target)) continue;
            auto eit = st.enemy_idx_by_id.find(a.target);
            if (eit == st.enemy_idx_by_id.end()) continue;
            const auto& e = st.enemies[eit->second];
            if (is_underwater_unit(e.type)) continue; // BEAG cannot shoot submerged units!
            int sc = score_enemy_target(st, e, "BEAG", b->x, b->y);
            // Extra bonus for sniping enemy Dreadnoughts / TechLab / Shipyards / Transports in NavalWar & MegaWealth!
            if (e.type == "DRED" || e.type == "CARRIER" || e.type == "NATECH" || e.type == "GATECH" || e.type == "YATECH") {
                sc += 180;
            }
            if (e.type == "SAPC" || e.type == "LCRF" || e.type == "YHVR") {
                sc += 140;
            }
            if (!is_building_type(e.type) && dist2(e.x, e.y, st.home.x, st.home.y) <= 625 && !is_infantry_type(e.type)) {
                sc += 260;
            }
            target_score[a.target] = sc;
            ranked_targets.push_back(a.target);
        }
    }

    // CRITICAL FOR NAVALWAR/MEGAWEALTH: If GAYARD is ready (`state == "ready"`) with no `place` action yet,
    // send 1 BEAG (or 1 JUMPJET) around our own island coastline to lift shroud on coastal water!
    bool yard_waiting_for_water = false;
    for (const auto& p : st.production) {
        if (p.type == "GAYARD" && p.state == "ready") {
            yard_waiting_for_water = true;
            break;
        }
    }
    if (yard_waiting_for_water && !ready_beags.empty() && st.tick % 8 == 0) {
        static constexpr int kRingDx[8] = {12, -12, 0, 0, 10, -10, 10, -10};
        static constexpr int kRingDy[8] = {0, 0, 12, -12, 10, -10, -10, 10};
        int dir = (st.tick / 8) & 7;
        const UnitInfo* sc = ready_beags.front();
        issue_move_or_march(st, book, *sc, st.home.x + kRingDx[dir], st.home.y + kRingDy[dir], false);
        return;
    }

    if (!ranked_targets.empty()) {
        std::sort(ranked_targets.begin(), ranked_targets.end(),
                  [&](std::string_view a, std::string_view b) {
                      return target_score[a] > target_score[b];
                  });

        const std::string_view primary = ranked_targets[0];
        const auto& prim_enemy = st.enemies[st.enemy_idx_by_id.at(std::string(primary))];
        const int total_b = static_cast<int>(all_beags.size());

        bool urgent = (prim_enemy.health < 50) ||
                      (dist2(prim_enemy.x, prim_enemy.y, st.home.x, st.home.y) <= 625) ||
                      is_superweapon_building(prim_enemy.type) ||
                      prim_enemy.type == "DRED" ||
                      (st.frame - st.last_beag_strike_frame >= 550);

        int min_volley = 1;
        if (!urgent) {
            if (total_b >= 8) min_volley = 5;
            else if (total_b >= 4) min_volley = 4;
            else if (total_b >= 3) min_volley = 3;
            else if (total_b >= 2) min_volley = 2;
        } else {
            min_volley = std::min(total_b, std::max(1, (total_b + 1) / 2));
        }

        int enemy_aa_cnt = 0;
        for (const auto& e : st.enemies) {
            if (is_aa_defense(e.type) || e.type == "AEGIS" || e.type == "HYD" || e.type == "YTNK") {
                ++enemy_aa_cnt;
            }
        }
        if (enemy_aa_cnt >= 3 && total_b < 4 && !urgent && st.frame < 18000) {
            return;
        }

        if (static_cast<int>(ready_beags.size()) >= min_volley) {
            int est_max_hp = 1000;
            if (is_shipyard(prim_enemy.type)) est_max_hp = 1500;
            else if (is_conyard(prim_enemy.type) || is_war_factory(prim_enemy.type) ||
                     is_refinery(prim_enemy.type) || prim_enemy.type == "CAOILD" ||
                     is_superweapon_building(prim_enemy.type)) est_max_hp = 1000;
            else if (is_power(prim_enemy.type) || is_radar(prim_enemy.type)) est_max_hp = 750;
            else if (is_tech_lab(prim_enemy.type) || is_barracks(prim_enemy.type)) est_max_hp = 500;
            else if (prim_enemy.type == "BSUB") est_max_hp = 1200;
            else if (prim_enemy.type == "APOC" || prim_enemy.type == "DRED" || prim_enemy.type == "CARRIER") est_max_hp = 800;
            else if (!is_building_type(prim_enemy.type)) est_max_hp = 400;

            int rem_hp = std::max(100, (est_max_hp * prim_enemy.health) / 100);
            int bombs_needed = std::max(1, (rem_hp + 199) / 200);
            if (is_conyard(prim_enemy.type) || is_shipyard(prim_enemy.type) || is_superweapon_building(prim_enemy.type)) {
                bombs_needed += 1;
            }

            int assigned_primary = 0;
            size_t secondary_cursor = 1;
            for (const UnitInfo* b : ready_beags) {
                auto ait = idx.attack.find(b->id);
                if (ait == idx.attack.end()) continue;

                std::string_view chosen_tid = primary;
                if (assigned_primary >= bombs_needed && secondary_cursor < ranked_targets.size()) {
                    chosen_tid = ranked_targets[secondary_cursor];
                    if ((assigned_primary - bombs_needed) % 3 == 2 && secondary_cursor + 1 < ranked_targets.size()) {
                        ++secondary_cursor;
                    }
                }

                bool fired = false;
                for (int act_i : ait->second) {
                    if (st.actions[act_i].target == chosen_tid) {
                        if (book.push_action(st.actions[act_i])) {
                            fired = true;
                            ++assigned_primary;
                            st.last_beag_attack_frame[b->id] = st.frame;
                            st.unit_stuck_ticks[b->id] = 0;
                        }
                        break;
                    }
                }
                if (!fired) {
                    std::unordered_map<std::string_view, int> empty_fc;
                    int best_i = pick_best_attack_action(st, ait->second, "BEAG", b->x, b->y, empty_fc);
                    if (best_i >= 0 && book.push_action(st.actions[best_i])) {
                        st.last_beag_attack_frame[b->id] = st.frame;
                        st.unit_stuck_ticks[b->id] = 0;
                    }
                }
            }
            st.last_beag_strike_frame = st.frame;
        }
    } else if (st.tick % 20 == 0) {
        // Supersonic map sweep with 1 BEAG to uncover enemy base or last hidden building!
        const UnitInfo* scout = ready_beags.front();
        auto sweeps = build_safe_sweep_points(st);
        Point tgt = (!st.enemy_base_confirmed && !st.candidate_enemy_spawns.empty())
                        ? st.candidate_enemy_spawns[st.next_scout_spawn_idx % st.candidate_enemy_spawns.size()]
                        : sweeps[(static_cast<size_t>(st.tick / 20)) % sweeps.size()];
        issue_move_or_march(st, book, *scout, tgt.x, tgt.y, false);
    }
}

// ===========================================================================
// 4. Scouts / Anti-Rush Dogs (ADOG) & Rocketeer (JUMPJET) Raiding + Anti-Kirov!
// ===========================================================================
void manage_scouts_and_rocketeers(BotState& st, OrderBook& book, const UnitActionIndex& idx,
                                  std::unordered_map<std::string_view, int>& focus_counts) {
    // Dogs:
    // - Dog 0 scouts enemy spawn if enemy_base_confirmed == false (on land maps)
    // - Dog 1+ stays near home to INSTANT-KILL Astra's Engineers, Dogs, and Conscripts!
    int dog_idx = 0;
    for (const auto& u : st.units) {
        if (u.type != "ADOG") continue;
        if (book.actor_used(u.id)) continue;

        auto ait = idx.attack.find(u.id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            // Prioritize enemy Engineers first, then Dogs, then any infantry within 20 cells!
            int best_act = -1;
            int best_sc = std::numeric_limits<int>::min();
            for (int act_i : ait->second) {
                auto eit = st.enemy_idx_by_id.find(st.actions[act_i].target);
                if (eit == st.enemy_idx_by_id.end()) continue;
                const auto& e = st.enemies[eit->second];
                if (!is_infantry_type(e.type)) continue;
                double d = dist(u.x, u.y, e.x, e.y);
                if (d > 22.0) continue;
                int sc = 200 - static_cast<int>(d * 8.0);
                if (e.type == "ENGINEER" || e.type == "SENGINEER" || e.type == "YENGINEER") sc += 600;
                else if (e.type == "DOG" || e.type == "ADOG") sc += 250;
                else if (e.type == "DESO" || e.type == "YURI" || e.type == "TANY" || e.type == "GHOST") sc += 300;
                if (sc > best_sc) { best_sc = sc; best_act = act_i; }
            }
            if (best_act >= 0 && book.push_action(st.actions[best_act])) {
                ++dog_idx;
                continue;
            }
        }

        if (dog_idx == 0 && !st.enemy_base_confirmed && !st.candidate_enemy_spawns.empty() && !st.is_island_map) {
            Point sp = st.candidate_enemy_spawns[st.next_scout_spawn_idx % st.candidate_enemy_spawns.size()];
            if (st.tick % 8 == 0) {
                issue_move_or_march(st, book, u, sp.x, sp.y, false);
            }
        } else if (dist2(u.x, u.y, st.home.x, st.home.y) > 100 && st.tick % 8 == 0) {
            // Keep defensive dogs guarding home front against engineers!
            issue_move_or_march(st, book, u, st.home.x, st.home.y, true);
        }
        ++dog_idx;
    }

    // Rocketeers (JUMPJET): Anti-Kirov / Anti-Air -> Anti-Engineer on MegaWealth -> Base Raids & Cleanup!
    std::vector<const UnitInfo*> jjs;
    for (const auto& u : st.units) {
        if (u.type == "JUMPJET" && !book.actor_used(u.id)) jjs.push_back(&u);
    }
    if (jjs.empty()) return;

    Point target_pt = pick_enemy_target_point(st);
    auto sweeps = build_safe_sweep_points(st);

    // CRITICAL FOR MEGAWEALTH / NAVALWAR: If GAYARD is ready (`state == "ready"`) with no `place` action yet,
    // fly our 1st Rocketeer around our own island coastline (radius 14) to lift shroud on coastal water IMMEDIATELY!
    bool yard_waiting = false;
    for (const auto& p : st.production) {
        if (p.type == "GAYARD" && p.state == "ready") { yard_waiting = true; break; }
    }

    for (size_t i = 0; i < jjs.size(); ++i) {
        const UnitInfo* u = jjs[i];
        if (i == 0 && yard_waiting && st.tick % 6 == 0) {
            static constexpr int kRingDx[8] = {14, -14, 0, 0, 12, -12, 12, -12};
            static constexpr int kRingDy[8] = {0, 0, 14, -14, 12, -12, -12, 12};
            int dir = (st.tick / 6) & 7;
            issue_move_or_march(st, book, *u, st.home.x + kRingDx[dir], st.home.y + kRingDy[dir], false);
            continue;
        }
        if (u->health < 35 && dist2(u->x, u->y, st.home.x, st.home.y) > 100) {
            issue_move_or_march(st, book, *u, st.home.x, st.home.y, false);
            continue;
        }

        if (i == 0 && !st.enemy_base_confirmed && !st.candidate_enemy_spawns.empty()) {
            Point sp = st.candidate_enemy_spawns[st.next_scout_spawn_idx % st.candidate_enemy_spawns.size()];
            if (st.tick % 6 == 0) issue_move_or_march(st, book, *u, sp.x, sp.y, false);
            continue;
        }

        auto ait = idx.attack.find(u->id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            int best_i = pick_best_attack_action(st, ait->second, u->type, u->x, u->y, focus_counts);
            if (best_i >= 0) {
                const auto& a = st.actions[best_i];
                auto eit = st.enemy_idx_by_id.find(a.target);
                if (eit != st.enemy_idx_by_id.end()) {
                    const auto& e = st.enemies[eit->second];
                    // Always engage Kirovs/Air/Engineers/Transports immediately, or any target when raiding!
                    if (is_aircraft_unit(e.type) || e.type == "ZEP" ||
                        e.type == "ENGINEER" || e.type == "SENGINEER" || e.type == "YENGINEER" ||
                        e.type == "SAPC" || e.type == "LCRF" ||
                        dist2(u->x, u->y, e.x, e.y) <= 576 || jjs.size() >= 2) {
                        if (book.push_action(a)) {
                            focus_counts[a.target] += 1;
                            continue;
                        }
                    }
                }
            }
        }

        if (st.mode == GameMode::MegaWealth && jjs.size() < 3 && !st.known_oils.empty() && st.frame < 9000) {
            Point oil = st.known_oils[i % st.known_oils.size()];
            if (dist2(u->x, u->y, oil.x, oil.y) > 49 && st.tick % 6 == 0) {
                issue_move_or_march(st, book, *u, oil.x, oil.y, true);
            }
        } else {
            Point dest = st.enemies.empty()
                             ? sweeps[(i + static_cast<size_t>(st.tick / 25)) % sweeps.size()]
                             : target_pt;
            if (st.tick % 6 == 0) {
                issue_move_or_march(st, book, *u, dest.x, dest.y, true);
            }
        }
    }
}

// ===========================================================================
// 5. Naval Fleet Combat (DEST, DLPH, CARRIER, AEGIS) & Amphibious Raiders (ROBO, TANY, GHOST)
// CRITICAL FIXES FROM MIDFIELD DATA:
// - Carrier kiting target MUST be clamped inside playable diamond + water! (fixed 5 forfeits!)
// - Aggressive ROBO timing waves (push at 4 ROBOs to snipe Astra's NATECH/NARADR/DRED!)
// - Anti-draw full-island sweep when enemies.empty() so we NEVER time out in NavalWar/MegaWealth!
// ===========================================================================
void manage_naval_and_amphibious(BotState& st, OrderBook& book, const UnitActionIndex& idx,
                                 std::unordered_map<std::string_view, int>& focus_counts) {
    Point enemy_pt = pick_enemy_target_point(st);
    Point shipyard_pt = st.home;
    for (const auto& b : st.buildings) {
        if (b.type == "GAYARD") { shipyard_pt = {b.x, b.y}; break; }
    }

    int robo_count = st.count_unit("ROBO");
    // Fast 4-ROBO timing raid beats Astra's Dreadnought tech (exact timing that beat Astra in midfield!)
    bool robo_push = (robo_count >= 4) || (st.frame > 10000 && robo_count >= 2);

    const UnitInfo* home_intruder = nullptr;
    double best_intr_d = 1e9;
    for (const auto& e : st.enemies) {
        double d = dist(e.x, e.y, st.home.x, st.home.y);
        if (d <= 28.0 && d < best_intr_d) {
            best_intr_d = d;
            home_intruder = &e;
        }
    }

    auto sweeps = build_safe_sweep_points(st);
    size_t nav_idx = 0;

    for (const auto& u : st.units) {
        if (book.actor_used(u.id)) continue;

        bool is_ship = (u.type == "DEST" || u.type == "DLPH" || u.type == "CARRIER" || u.type == "AEGIS");
        bool is_amphib = (u.type == "ROBO" || u.type == "TANY" || u.type == "GHOST");
        if (!is_ship && !is_amphib) continue;
        ++nav_idx;

        // Retreat critically damaged expensive ships to GAYARD for free repair!
        if ((u.type == "DEST" || u.type == "CARRIER" || u.type == "AEGIS") && u.health < 30 &&
            dist2(u.x, u.y, shipyard_pt.x, shipyard_pt.y) > 81) {
            issue_move_or_march(st, book, u, shipyard_pt.x, shipyard_pt.y, false);
            continue;
        }

        // SAFE Carrier kiting: retreat TOWARDS our own Shipyard (guaranteed valid interior water!),
        // NEVER extrapolate outside the isometric map diamond!
        if (u.type == "CARRIER" && u.health < 75) {
            bool danger_close = false;
            for (const auto& e : st.enemies) {
                if (dist2(u.x, u.y, e.x, e.y) < 64 &&
                    (is_naval_unit(e.type) || is_ground_defense(e.type) || is_aa_defense(e.type))) {
                    danger_close = true;
                    break;
                }
            }
            if (danger_close && st.tick % 3 == 0) {
                // Step smoothly toward shipyard (always valid water inside playable bounds!)
                int rx = u.x + std::clamp(shipyard_pt.x - u.x, -6, 6);
                int ry = u.y + std::clamp(shipyard_pt.y - u.y, -6, 6);
                if (issue_move_or_march(st, book, u, rx, ry, false)) continue;
            }
        }

        // Direct attack candidates (ONLY use native `attack` candidates -> 100% engine-validated!)
        auto ait = idx.attack.find(u.id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            int best_i = pick_best_attack_action(st, ait->second, u.type, u.x, u.y, focus_counts);
            if (best_i >= 0) {
                const auto& a = st.actions[best_i];
                auto eit = st.enemy_idx_by_id.find(a.target);
                if (eit != st.enemy_idx_by_id.end()) {
                    const auto& e = st.enemies[eit->second];
                    if (u.type == "AEGIS" && !is_aircraft_unit(e.type)) {
                        // Escort fleet instead
                    } else if (u.type == "ROBO" && !robo_push && !home_intruder &&
                               dist2(u.x, u.y, e.x, e.y) > 400) {
                        // Group ROBOs before crossing map
                    } else {
                        if (book.push_action(a)) {
                            focus_counts[a.target] += 1;
                            continue;
                        }
                    }
                }
            }
        }

        if (home_intruder && (is_amphib || is_ship)) {
            if (dist2(u.x, u.y, home_intruder->x, home_intruder->y) > 36 && st.tick % 4 == 0) {
                issue_move_or_march(st, book, u, home_intruder->x, home_intruder->y, true);
            }
            continue;
        }

        if (u.type == "ROBO" && !robo_push) {
            if (dist2(u.x, u.y, st.home.x, st.home.y) > 144 && st.tick % 6 == 0) {
                issue_move_or_march(st, book, u, st.home.x, st.home.y, true);
            }
            continue;
        }

        // Advance toward enemy base or sweep map to close out games!
        if (st.tick % 6 == 0 || u.mode.empty() || u.mode == "guard") {
            Point dest = st.enemies.empty()
                             ? sweeps[(nav_idx + static_cast<size_t>(st.tick / 30)) % sweeps.size()]
                             : enemy_pt;
            if (u.type == "AEGIS") {
                for (const auto& ally : st.units) {
                    if (ally.type == "CARRIER" || ally.type == "DEST") {
                        dest = {ally.x, ally.y};
                        break;
                    }
                }
            } else if (is_ship && dest.valid() && !st.is_water(dest.x, dest.y)) {
                Point best_w{0, 0};
                int best_d2 = std::numeric_limits<int>::max();
                for (int dy = -22; dy <= 22; dy += 2) {
                    int yy = dest.y + dy;
                    if (yy < 1 || yy >= BotState::kGridDim - 1) continue;
                    for (int dx = -22; dx <= 22; dx += 2) {
                        int xx = dest.x + dx;
                        if (xx < 1 || xx >= BotState::kGridDim - 1) continue;
                        if (!st.in_playable_diamond(xx, yy)) continue;
                        if (!st.is_water(xx, yy)) continue;
                        int d2 = dx * dx + dy * dy;
                        int min_d2 = (u.type == "CARRIER") ? 81 : 16;
                        if (d2 >= min_d2 && d2 < best_d2) {
                            best_d2 = d2;
                            best_w = {xx, yy};
                        }
                    }
                }
                if (best_w.valid()) dest = best_w;
            }
            if (dist2(u.x, u.y, dest.x, dest.y) > 36) {
                issue_move_or_march(st, book, u, dest.x, dest.y, u.type != "AEGIS");
            }
        }
    }
}

// ===========================================================================
// 6. Land Army Micro, Base Defense & Decisive Wave Push (Battle & Meatgrind!)
// CRITICAL FIXES FROM MIDFIELD DATA:
// - Removed raw `garrison` request (zero risk of invalid_action forfeit!)
// - Fixed E1/GGI deploy toggle spam: deploy ONCE defensively, undeploy ONLY when pushing!
// - Keep early E1/GGI tight around our Pillboxes & ConYard (4-8 cells from home) so
//   Astra's Conscripts/Engineers die in overlapping Pillbox + deployed-GI crossfire!
// - Decisive wave push & SAFE playable-diamond cleanup sweep -> ZERO draws, ZERO forfeits!
// ===========================================================================
void manage_land_army(BotState& st, OrderBook& book, const UnitActionIndex& idx,
                      std::unordered_map<std::string_view, int>& focus_counts) {
    // 1) Defense buildings manual focus fire (kill Engineers & low-HP enemies first!)
    for (const auto& b : st.buildings) {
        if (!is_ground_defense(b.type) && !is_aa_defense(b.type)) continue;
        if (book.actor_used(b.id)) continue;
        auto ait = idx.attack.find(b.id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            int best_i = pick_best_attack_action(st, ait->second, b.type, b.x, b.y, focus_counts);
            if (best_i >= 0 && book.push_action(st.actions[best_i])) {
                focus_counts[st.actions[best_i].target] += 1;
            }
        }
    }

    std::vector<const UnitInfo*> land_units;
    double tank_power = 0.0;
    double total_power = 0.0;
    for (const auto& u : st.units) {
        if (is_harvester(u.type) || is_mcv(u.type) || u.type == "ENGINEER" ||
            u.type == "BEAG" || u.type == "ADOG" || u.type == "JUMPJET" ||
            is_naval_unit(u.type) || u.type == "ROBO" || u.type == "TANY" || u.type == "GHOST") {
            continue;
        }
        land_units.push_back(&u);
        if (u.type == "SREF" || u.type == "BFRT") { tank_power += 4.0; total_power += 4.0; }
        else if (u.type == "MGTK") { tank_power += 3.0; total_power += 3.0; }
        else if (u.type == "MTNK") { tank_power += 2.0; total_power += 2.0; }
        else if (u.type == "FV") { tank_power += 1.0; total_power += 1.5; }
        else if (u.type == "GGI") total_power += 1.0;
        else if (u.type == "E1") total_power += 0.6;
        else total_power += 1.0;
    }

    if (land_units.empty()) return;

    // Detect base defense threat (prioritize enemy Engineers & nearby units!)
    const UnitInfo* base_threat = nullptr;
    double best_threat_sc = -1e9;
    for (const auto& e : st.enemies) {
        if (is_building_type(e.type)) continue;
        double d_home = dist(e.x, e.y, st.home.x, st.home.y);
        bool near_bld = (d_home <= 26.0);
        if (!near_bld) {
            for (const auto& b : st.buildings) {
                if (dist2(e.x, e.y, b.x, b.y) <= 196) { near_bld = true; break; }
            }
        }
        if (near_bld) {
            double sc = 300.0 - d_home * 8.0;
            if (e.type == "ENGINEER" || e.type == "SENGINEER" || e.type == "YENGINEER") sc += 600.0;
            if (is_enemy_mind_controller(e.type)) sc += 180.0;
            if (sc > best_threat_sc) { best_threat_sc = sc; base_threat = &e; }
        }
    }

    // Wave activation hysteresis:
    // - Meatgrind & Battle: Wait until we have a MASSIVE decisive army (>= 8 Grizzlies / Mirage+Prism ball!)
    //   before walking into enemy Sentry Guns / Pillboxes + Rhinos!
    // - On close Meatgrind, NEVER suicide 6 Grizzlies into 3 Sentry Guns + 6 Rhinos + 20 Conscripts!
    //   Wait for >= 8 tanks (tank_power >= 16) OR >= 6 tanks + 3+ BEAGs (air cover!), then crush them!
    // - Late game (frame > 24000): lower threshold so we ALWAYS finish and never draw!
    const int n_beag = st.count_unit("BEAG");
    if (!st.is_island_map) {
        double push_thresh = 16.0;
        if (st.mode == GameMode::Meatgrind) {
            if (st.frame > 26000) push_thresh = 8.0;
            else if (st.frame > 16000) push_thresh = 14.0;
            else push_thresh = (n_beag >= 3) ? 14.0 : 18.0; // 9 Grizzlies (or 7 + 3 BEAGs)!
        } else {
            if (st.frame > 28000) push_thresh = 8.0;
            else if (st.frame > 16000) push_thresh = 14.0;
            else push_thresh = (n_beag >= 3) ? 16.0 : 18.0;
        }

        bool enemy_quiet = (st.frame > 18000 && (st.frame - st.last_base_under_attack_frame) > 2000);
        if (!st.attack_wave_active &&
            (tank_power >= push_thresh || (enemy_quiet && (tank_power >= 8.0 || total_power >= 14.0)))) {
            st.attack_wave_active = true;
            st.wave_start_frame = st.frame;
        } else if (st.attack_wave_active && tank_power < 4.0 && total_power < 6.0) {
            st.attack_wave_active = false;
            st.last_wave_frame = st.frame;
        }
    } else {
        st.attack_wave_active = false;
    }

    Point enemy_pt = pick_enemy_target_point(st);

    // Defensive rally point: RIGHT NEXT TO OUR PILLBOXES / FRONT OF BASE (5-8 cells toward enemy!)
    Point staging = st.home;
    if (enemy_pt.valid()) {
        double dx = static_cast<double>(enemy_pt.x - st.home.x);
        double dy = static_cast<double>(enemy_pt.y - st.home.y);
        double len = std::hypot(dx, dy);
        if (len > 1.0) {
            double max_step = (st.mode == GameMode::Meatgrind) ? 5.5 : 8.0;
            double step = std::min(max_step, len * 0.25);
            staging = st.clamp_playable(
                static_cast<int>(st.home.x + dx / len * step),
                static_cast<int>(st.home.y + dy / len * step));
        }
    }

    // Safe late-game cleanup sweep points (ALL strictly inside playable isometric diamond!)
    std::vector<Point> sweep_points;
    if (st.frame > 12000 && st.enemies.empty()) {
        sweep_points = build_safe_sweep_points(st);
    }

    size_t unit_cursor = 0;
    for (const UnitInfo* u : land_units) {
        ++unit_cursor;
        if (book.actor_used(u->id)) continue;

        // 1) Clean E1 / GGI deploy state machine (ZERO spam-toggling!):
        //    - When defending near our staging/base (dist to home <= 14) and NOT pushing:
        //      deploy ONCE if enemy is approaching within 16 cells (or early rush defense)!
        //    - When pushing (st.attack_wave_active) and already deployed: undeploy ONCE so it marches!
        if (u->type == "GGI" || u->type == "E1") {
            auto dit = idx.deploy.find(u->id);
            bool has_deploy = (dit != idx.deploy.end() && !dit->second.empty());
            bool is_dep = st.deployed_infantry.count(u->id) > 0;
            if (has_deploy) {
                bool near_front = (dist(u->x, u->y, staging.x, staging.y) <= 7.0 ||
                                   dist(u->x, u->y, st.home.x, st.home.y) <= 10.0);
                bool enemy_near = (base_threat != nullptr);
                if (!enemy_near) {
                    for (const auto& e : st.enemies) {
                        if (!is_building_type(e.type) && dist2(u->x, u->y, e.x, e.y) <= 144) {
                            enemy_near = true;
                            break;
                        }
                    }
                }
                if (!is_dep && !st.attack_wave_active && near_front && (enemy_near || st.enemy_inf_rush)) {
                    if (book.push_action(st.actions[dit->second.front()])) {
                        st.deployed_infantry.insert(u->id);
                        continue;
                    }
                } else if (is_dep && st.attack_wave_active && !enemy_near) {
                    if (book.push_action(st.actions[dit->second.front()])) {
                        st.deployed_infantry.erase(u->id);
                        continue;
                    }
                }
            }
            // If deployed, do NOT issue move orders (would undeploy/stutter); only shoot!
            if (is_dep) {
                auto ait = idx.attack.find(u->id);
                if (ait != idx.attack.end() && !ait->second.empty()) {
                    int best_i = pick_best_attack_action(st, ait->second, u->type, u->x, u->y, focus_counts);
                    if (best_i >= 0) {
                        const auto& a = st.actions[best_i];
                        auto eit = st.enemy_idx_by_id.find(a.target);
                        if (eit != st.enemy_idx_by_id.end() &&
                            dist2(u->x, u->y, st.enemies[eit->second].x, st.enemies[eit->second].y) <= 100) {
                            if (book.push_action(a)) focus_counts[a.target] += 1;
                        }
                    }
                }
                continue;
            }
        }

        // 2) Kiting for fragile high-value Prism/Mirage tanks (strictly inside diamond!)
        if ((u->type == "SREF" || u->type == "MGTK") && u->health < 60 && (st.tick % 2 == 0)) {
            const UnitInfo* close_e = nullptr;
            double min_d = (u->type == "SREF") ? 6.5 : 4.5;
            for (const auto& e : st.enemies) {
                if (is_building_type(e.type)) continue;
                double d = dist(u->x, u->y, e.x, e.y);
                if (d < min_d) { min_d = d; close_e = &e; }
            }
            if (close_e) {
                int kx = u->x + (u->x - close_e->x) * 2;
                int ky = u->y + (u->y - close_e->y) * 2;
                if (issue_move_or_march(st, book, *u, kx, ky, false)) continue;
            }
        }

        // 3) Base defense priority! (Fight strictly inside our defensive umbrella — radius <= 18 from home —
        //    so a single Grizzly NEVER chases out into 2 enemy Rhinos away from our Pillboxes & deployed GGIs!)
        if (base_threat && (!st.attack_wave_active || dist(u->x, u->y, st.home.x, st.home.y) <= 36.0)) {
            double threat_d_home = dist(base_threat->x, base_threat->y, st.home.x, st.home.y);
            auto ait = idx.attack.find(u->id);
            if (ait != idx.attack.end() && !ait->second.empty()) {
                int best_i = pick_best_attack_action(st, ait->second, u->type, u->x, u->y, focus_counts);
                if (best_i >= 0) {
                    const auto& a = st.actions[best_i];
                    auto eit = st.enemy_idx_by_id.find(a.target);
                    if (eit != st.enemy_idx_by_id.end()) {
                        const auto& e = st.enemies[eit->second];
                        double e_d_home = dist(e.x, e.y, st.home.x, st.home.y);
                        double e_d_u = dist(e.x, e.y, u->x, u->y);
                        // Only engage enemies actually inside our defensive perimeter (<= 17 cells from home or <= 7 cells from unit)!
                        if (e_d_home <= 17.0 || e_d_u <= 7.0 ||
                            e.type == "ENGINEER" || e.type == "SENGINEER" || e.type == "YENGINEER") {
                            if (book.push_action(a)) {
                                focus_counts[a.target] += 1;
                                continue;
                            }
                        }
                    }
                }
            }
            if (threat_d_home <= 17.0 && dist2(u->x, u->y, base_threat->x, base_threat->y) > 25 && st.tick % 3 == 0) {
                issue_move_or_march(st, book, *u, base_threat->x, base_threat->y, true);
            } else if (dist2(u->x, u->y, staging.x, staging.y) > 36 && st.tick % 6 == 0) {
                // Hold the line right next to our Pillboxes & deployed GGIs!
                issue_move_or_march(st, book, *u, staging.x, staging.y, true);
            }
            continue;
        }

        // 4) Direct combat engagement (focus fire!)
        auto ait = idx.attack.find(u->id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            int best_i = pick_best_attack_action(st, ait->second, u->type, u->x, u->y, focus_counts);
            if (best_i >= 0) {
                const auto& a = st.actions[best_i];
                auto eit = st.enemy_idx_by_id.find(a.target);
                if (eit != st.enemy_idx_by_id.end()) {
                    const auto& e = st.enemies[eit->second];
                    double d = dist(u->x, u->y, e.x, e.y);
                    double max_engage = st.attack_wave_active ? 999.0 : 7.5;
                    if (st.attack_wave_active || d <= max_engage ||
                        ((u->type == "FV" || u->type == "GGI") && is_aircraft_unit(e.type) && d <= 16.0)) {
                        if (book.push_action(a)) {
                            focus_counts[a.target] += 1;
                            continue;
                        }
                    }
                }
            }
        }

        // 5) Movement: decisive wave push, safe diamond cleanup sweep, or tight defensive staging
        if (st.attack_wave_active) {
            Point dest = enemy_pt;
            if (!sweep_points.empty()) {
                dest = sweep_points[(unit_cursor + static_cast<size_t>(st.tick / 30)) % sweep_points.size()];
            }
            if (st.tick % 5 == 0 || u->mode.empty() || u->mode == "guard" || u->mode == "stop") {
                if (dist2(u->x, u->y, dest.x, dest.y) > 16) {
                    issue_move_or_march(st, book, *u, dest.x, dest.y, true);
                }
            }
        } else {
            if (dist2(u->x, u->y, staging.x, staging.y) > 36 &&
                (st.tick % 8 == 0 || u->mode.empty() || u->mode == "guard")) {
                issue_move_or_march(st, book, *u, staging.x, staging.y, true);
            }
        }
    }
}

} // namespace

void run_combat(BotState& st, OrderBook& book, const Value& /*view*/) {
    // Prune dead units from deployed_infantry so set never grows unbounded
    if (st.tick % 64 == 0 && !st.deployed_infantry.empty()) {
        for (auto it = st.deployed_infantry.begin(); it != st.deployed_infantry.end(); ) {
            if (!st.unit_idx_by_id.count(*it)) it = st.deployed_infantry.erase(it);
            else ++it;
        }
    }

    const UnitActionIndex idx = build_action_index(st);
    std::unordered_map<std::string_view, int> focus_counts;

    manage_harvesters(st, book, idx);
    manage_engineers_and_transports(st, book, idx);
    manage_black_eagles(st, book, idx);
    manage_scouts_and_rocketeers(st, book, idx, focus_counts);
    manage_naval_and_amphibious(st, book, idx, focus_counts);
    manage_land_army(st, book, idx, focus_counts);
}

} // namespace kb
