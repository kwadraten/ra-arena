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
        // CAOILD is 2x2 so exact coord match within radius 1.5 (dist2 <= 2) avoids confusing adjacent oils 3 cells apart!
        if (b.type == "CAOILD" && dist2(b.x, b.y, ox, oy) <= 2) return true;
    }
    return false;
}

std::vector<Point> get_unowned_oils(const BotState& st) {
    std::vector<Point> out;
    // Visible neutral CAOILD first
    for (const auto& n : st.neutrals) {
        if (n.type == "CAOILD" && !is_oil_owned_by_us(st, n.x, n.y)) {
            out.push_back({n.x, n.y});
        }
    }
    // Add known map oils not already listed and not owned by us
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

// Pick best attack action candidate for a given actor using score_enemy_target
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
        // Focus fire bonus (diminish if overkilled)
        auto fit = focus_counts.find(e.id);
        int already = (fit == focus_counts.end()) ? 0 : fit->second;
        if (already > 0 && already < 4 && e.health > 20) {
            sc += 90;
        }
        if (sc > best_score) {
            best_score = sc;
            best_act = act_i;
        }
    }
    return best_act;
}

// ===========================================================================
// 1. Harvester (CMIN) management
// CRITICAL: In VERA20K, CMIN auto-harvests and auto-returns to Refinery!
//           Re-issuing `harvest` every tick interrupts mining and causes 0 income!
//           Track position/cargo; ONLY nudge a CMIN if it is truly idle/stuck
//           (unchanged pos & cargo == 0 for >= 10 ticks = 160 frames)!
// ===========================================================================
void manage_harvesters(BotState& st, OrderBook& book, const UnitActionIndex& idx) {
    // Find nearest refinery for unsticking full/blocked CMINs
    const UnitInfo* my_refn = nullptr;
    for (const auto& b : st.buildings) {
        if (b.type == "GAREFN") { my_refn = &b; break; }
    }

    for (const auto& u : st.units) {
        if (!is_harvester(u.type)) continue;
        if (book.actor_used(u.id)) continue;

        // Track stuck ticks regardless of cargo (fixes CMIN stuck with partial cargo behind buildings!)
        auto pit = st.last_unit_pos.find(u.id);
        if (pit != st.last_unit_pos.end() && pit->second.x == u.x && pit->second.y == u.y) {
            st.unit_stuck_ticks[u.id] += 1;
        } else {
            st.unit_stuck_ticks[u.id] = 0;
        }
        st.last_unit_pos[u.id] = {u.x, u.y};

        // Retreat critically damaged miner if enemy is right next to it
        if (u.health < 40) {
            bool threat = false;
            for (const auto& e : st.enemies) {
                if (!is_building_type(e.type) && dist2(u.x, u.y, e.x, e.y) <= 49) {
                    threat = true;
                    break;
                }
            }
            if (threat && st.tick % 4 == 0) {
                issue_move_or_march(st, book, u, st.home.x, st.home.y, false);
                continue;
            }
        }

        // Only intervene if CMIN has been completely motionless for >= 10 ticks (160 frames)
        // AND we haven't issued a harvest/unstick command to it in the last 240 frames!
        int stuck = st.unit_stuck_ticks[u.id];
        int last_h = st.last_harvest_frame.count(u.id) ? st.last_harvest_frame[u.id] : -10000;
        if (stuck < 10 || (st.frame - last_h) < 240) continue;

        // If stuck with cargo >= 15 and we have a refinery -> move near refinery (NEVER use `enter`, which can reject!)
        if (u.cargo >= 15 && my_refn) {
            if (issue_move_or_march(st, book, u, my_refn->x, my_refn->y, false)) {
                st.last_harvest_frame[u.id] = st.frame;
                st.unit_stuck_ticks[u.id] = 0;
                continue;
            }
        }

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
        } else if (st.nearest_ore.valid()) {
            // Walk directly out to nearest ore field (unblocks trapped CMINs behind ConYard/Power!)
            if (issue_move_or_march(st, book, u, st.nearest_ore.x, st.nearest_ore.y, false)) {
                st.last_harvest_frame[u.id] = st.frame;
                st.unit_stuck_ticks[u.id] = 0;
            }
        }
    }
}

// ===========================================================================
// 2. Oil Derrick Capture & LCRF Amphibious Transport
// CRITICAL:
// - On MegaWealth (island map), `capture` candidates are offered even for
//   oils ACROSS WATER that an engineer cannot walk to! Check reachability first!
// - Do NOT spam `board`/`capture`/`move` every tick!
// ===========================================================================
void manage_engineers_and_transports(BotState& st, OrderBook& book, const UnitActionIndex& idx) {
    const auto unowned_oils = get_unowned_oils(st);

    std::vector<const UnitInfo*> engineers_needing_ferry;
    std::vector<const UnitInfo*> lcrfs;
    for (const auto& u : st.units) {
        if (u.type == "LCRF") lcrfs.push_back(&u);
    }

    for (const auto& u : st.units) {
        if (u.type != "ENGINEER") continue;
        if (book.actor_used(u.id)) continue;

        // Check whether engineer is on the same landmass as any unowned oil
        Point local_oil{0, 0};
        double best_oil_d = 1e9;
        for (const auto& o : unowned_oils) {
            double d = dist(u.x, u.y, o.x, o.y);
            if (d < best_oil_d) {
                best_oil_d = d;
                local_oil = o;
            }
        }

        // On XMP10S4 (MegaWealth), home island has NO oils (nearest oil is >25 cells across water!).
        // If engineer is near home island (< 20 cells from home), it MUST take an LCRF!
        // If engineer has already been ferried away from home (> 22 cells from home), it is on an oil island!
        bool can_walk_to_oil = false;
        if (!st.is_island_map) {
            can_walk_to_oil = local_oil.valid();
        } else if (st.mode == GameMode::NavalWar) {
            can_walk_to_oil = local_oil.valid() && best_oil_d <= 28.0;
        } else if (st.mode == GameMode::MegaWealth) {
            can_walk_to_oil = local_oil.valid() &&
                              dist(u.x, u.y, st.home.x, st.home.y) > 22.0 &&
                              best_oil_d <= 28.0;
        }

        // 1) If we CAN walk to a target (same island!), use `capture` candidate within distance 28!
        if (can_walk_to_oil) {
            auto cit = idx.capture.find(u.id);
            if (cit != idx.capture.end() && !cit->second.empty()) {
                int best_act = -1;
                double best_d = 28.0;
                for (int act_i : cit->second) {
                    const auto& a = st.actions[act_i];
                    // Only capture targets physically reachable on this landmass (distance <= 28)!
                    double td = (a.x >= 0 && a.y >= 0) ? dist(u.x, u.y, a.x, a.y) : 999.0;
                    if (td < best_d) {
                        best_d = td;
                        best_act = act_i;
                    }
                }
                if (best_act >= 0) {
                    if (st.tick % 4 == 0 || best_d <= 5.0) {
                        if (book.push_action(st.actions[best_act])) continue;
                    } else {
                        continue; // Let engineer walk uninterrupted
                    }
                }
            }
            if (st.tick % 6 == 0) {
                issue_move_or_march(st, book, u, local_oil.x, local_oil.y, false);
            }
            continue;
        }

        // 2) Otherwise on island map (MegaWealth), engineer needs an LCRF ferry!
        if (st.is_island_map && !unowned_oils.empty()) {
            engineers_needing_ferry.push_back(&u);
            auto bit = idx.board.find(u.id);
            if (bit != idx.board.end() && !bit->second.empty()) {
                // Only issue board once every 4 ticks so engineer walks smoothly into LCRF
                if (st.tick % 4 == 0) {
                    if (book.push_action(st.actions[bit->second.front()])) continue;
                } else {
                    continue;
                }
            }
            // Walk toward nearest available LCRF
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

    // Manage LCRFs (NOTE: VERA20K omits `occupants`, so `idx.unload` presence tells us LCRF has passengers!)
    for (const UnitInfo* tr : lcrfs) {
        if (book.actor_used(tr->id)) continue;

        auto uit = idx.unload.find(tr->id);
        const bool has_passengers = (tr->occupants > 0) || (uit != idx.unload.end() && !uit->second.empty());

        if (has_passengers) {
            // Wait briefly at home ONLY if an engineer is right next to LCRF walking to board it!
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

            // Find best unowned oil to ferry to!
            Point target_oil{0, 0};
            double best_sc = 1e9;
            for (const auto& o : unowned_oils) {
                double d = dist(tr->x, tr->y, o.x, o.y);
                // Prefer central island oils on MegaWealth (6 oils clustered around 84,84!)
                if (st.mode == GameMode::MegaWealth && dist(o.x, o.y, 84, 84) < 22.0) {
                    d -= 18.0;
                }
                if (d < best_sc) { best_sc = d; target_oil = o; }
            }
            if (!target_oil.valid()) target_oil = pick_enemy_target_point(st);

            double real_d = dist(tr->x, tr->y, target_oil.x, target_oil.y);
            if (real_d <= 12.0 && uit != idx.unload.end() && !uit->second.empty()) {
                book.push_action(st.actions[uit->second.front()]);
                continue;
            }
            if (st.tick % 5 == 0) {
                issue_move_or_march(st, book, *tr, target_oil.x, target_oil.y, false);
            }
        } else {
            // Empty LCRF: come to shoreline right next to our home engineers and WAIT for them to board!
            if (!engineers_needing_ferry.empty()) {
                const UnitInfo* eng = engineers_needing_ferry.front();
                double d = dist(tr->x, tr->y, eng->x, eng->y);
                // CRITICAL: Once LCRF is within 6 tiles of the engineer, DO NOT MOVE IT so `board` succeeds!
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
// CRITICAL:
// - `u.mode` is NOT populated in VERA20K for BEAG!
// - Spamming `attack` every tick interrupts the BEAG from landing and rearming
//   at GAAIRC (causes it to orbit infinitely with 0 ammo)!
// - Solution: Track `last_beag_attack_frame[id]`! Once a BEAG is sent on a
//   strike, DO NOT re-command it until it has had time to strike, fly home,
//   land on GAAIRC, and rearm!
//   Also detect when it's back near GAAIRC and stationary (docked & rearmed),
//   OR issue `enter` on GAAIRC once after striking if needed — actually in RA2
//   an aircraft auto-returns to dock after firing its 1 ammo, AS LONG AS you
//   don't overwrite its return mission with another `attack` order!
//   Timing: ~80 cells round-trip at speed 14 takes ~180 frames + ~90 frames
//   landing/rearming = ~280-360 frames cooldown!
//   Even better: once `frame - last_beag_attack_frame >= 180` AND BEAG is within
//   5 cells of any GAAIRC AND stayed within 2 cells for >= 3 consecutive ticks
//   (= landed & rearmed on pad!), it's 100% READY TO STRIKE AGAIN!
// ===========================================================================
void manage_black_eagles(BotState& st, OrderBook& book, const UnitActionIndex& idx) {
    std::vector<const UnitInfo*> all_beags;
    std::vector<const UnitInfo*> ready_beags;

    // Collect our GAAIRC airfields
    std::vector<const UnitInfo*> airfields;
    for (const auto& b : st.buildings) {
        if (b.type == "GAAIRC") airfields.push_back(&b);
    }

    for (const auto& u : st.units) {
        if (u.type != "BEAG") continue;
        all_beags.push_back(&u);
        if (book.actor_used(u.id)) continue;

        // Check if BEAG is near an airfield and stationary (docked on helipad!)
        bool near_pad = false;
        for (const auto* af : airfields) {
            if (dist2(u.x, u.y, af->x, af->y) <= 36) { // within 6 cells of GAAIRC
                near_pad = true;
                break;
            }
        }

        auto pit = st.last_unit_pos.find(u.id);
        bool stationary = (pit != st.last_unit_pos.end() &&
                           std::abs(pit->second.x - u.x) <= 1 &&
                           std::abs(pit->second.y - u.y) <= 1);
        if (near_pad && stationary) {
            st.unit_stuck_ticks[u.id] += 1;
        } else {
            st.unit_stuck_ticks[u.id] = 0;
        }
        st.last_unit_pos[u.id] = {u.x, u.y};

        int last_atk = st.last_beag_attack_frame.count(u.id) ? st.last_beag_attack_frame[u.id] : -10000;
        int since_atk = st.frame - last_atk;

        // A BEAG is ready if:
        // - It has NEVER attacked yet (freshly built on pad with full ammo!), OR
        // - It has been at least 160 frames since attack AND has sat docked on pad for >= 4 ticks (64 frames rearming!), OR
        // - Fallback: >= 480 frames since last attack (in case it got stuck circling)
        bool is_ready = (last_atk < 0) ||
                        (since_atk >= 160 && st.unit_stuck_ticks[u.id] >= 4) ||
                        (since_atk >= 480);

        // NOTE: Never issue parameterized `enter` on GAAIRC (if dock is full/occupied, VERA rejects with invalid_action -> forfeit!).
        // Simply leaving BEAG uncommanded lets the engine auto-land & rearm it safely!
        if (is_ready) {
            ready_beags.push_back(&u);
        }
    }

    if (ready_beags.empty()) return;

    // Collect attackable targets available across our ready BEAGs
    std::unordered_map<std::string_view, int> target_score;
    std::vector<std::string_view> ranked_targets;
    for (const UnitInfo* b : ready_beags) {
        auto ait = idx.attack.find(b->id);
        if (ait == idx.attack.end()) continue;
        for (int act_i : ait->second) {
            const auto& a = st.actions[act_i];
            if (target_score.count(a.target)) continue;
            auto eit = st.enemy_idx_by_id.find(a.target);
            if (eit == st.enemy_idx_by_id.end()) continue;
            const auto& e = st.enemies[eit->second];
            int sc = score_enemy_target(st, e, "BEAG", b->x, b->y);
            target_score[a.target] = sc;
            ranked_targets.push_back(a.target);
        }
    }

    if (!ranked_targets.empty()) {
        std::sort(ranked_targets.begin(), ranked_targets.end(),
                  [&](std::string_view a, std::string_view b) {
                      return target_score[a] > target_score[b];
                  });

        const std::string_view primary = ranked_targets[0];
        const auto& prim_enemy = st.enemies[st.enemy_idx_by_id.at(std::string(primary))];
        const int prim_score = target_score[primary];

        // Coordinate volleys!
        // In NavalWar / MegaWealth, enemy bases often have AA defenses (YAGGUN/NASAM/NAFLAK) —
        // ALWAYS wait for a lethal alpha strike (at least 4 BEAGs if we have 4+, or 6+ if we have 8+)
        // so we ONE-SHOT ConYard/Power/Shipyard/AA in a single coordinated strike instead of trickling 1-by-1 into AA!
        int total_b = static_cast<int>(all_beags.size());
        bool urgent = (prim_enemy.health < 45) ||
                      (dist2(prim_enemy.x, prim_enemy.y, st.home.x, st.home.y) <= 500) ||
                      is_superweapon_building(prim_enemy.type) ||
                      (st.frame - st.last_beag_strike_frame >= 600);

        int min_volley = 1;
        if (!urgent) {
            if (total_b >= 8) min_volley = 6;
            else if (total_b >= 4) min_volley = 4;
            else if (total_b >= 3) min_volley = 3;
            else if (total_b >= 2) min_volley = 2;
        } else {
            min_volley = std::min(total_b, std::max(1, total_b / 2));
        }

        // Wait until we have at least 4 BEAGs before flying over heavy AA on island maps (unless urgent!)
        int enemy_aa_cnt = 0;
        for (const auto& e : st.enemies) {
            if (is_aa_defense(e.type) || e.type == "AEGIS" || e.type == "HYD" || e.type == "YTNK") {
                ++enemy_aa_cnt;
            }
        }
        if (enemy_aa_cnt >= 3 && total_b < 4 && !urgent && st.frame < 18000) {
            return; // Wait to build 4 BEAGs before diving into heavy AA!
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
            (void)prim_score;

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
    } else if (!st.enemy_base_confirmed && st.frame > 1400 && !st.candidate_enemy_spawns.empty()) {
        // Use 1 Black Eagle as a supersonic scout to reveal enemy base!
        const UnitInfo* scout = ready_beags.front();
        if (st.tick % 20 == 0) {
            Point sp = st.candidate_enemy_spawns[st.next_scout_spawn_idx % st.candidate_enemy_spawns.size()];
            issue_move_or_march(st, book, *scout, sp.x, sp.y, false);
        }
    } else if (st.enemy_base_confirmed && st.enemies.empty() && st.tick % 24 == 0) {
        const UnitInfo* scout = ready_beags.front();
        Point tgt = pick_enemy_target_point(st);
        issue_move_or_march(st, book, *scout, tgt.x, tgt.y, false);
    }
}

// ===========================================================================
// 4. Scouts (ADOG) & Rocketeer (JUMPJET) Raiding
// ===========================================================================
void manage_scouts_and_rocketeers(BotState& st, OrderBook& book, const UnitActionIndex& idx,
                                  std::unordered_map<std::string_view, int>& focus_counts) {
    // Dogs: scout enemy spawns on land maps, otherwise intercept enemy infantry near home
    int dog_idx = 0;
    for (const auto& u : st.units) {
        if (u.type != "ADOG") continue;
        if (book.actor_used(u.id)) continue;

        auto ait = idx.attack.find(u.id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            // Bite nearby enemy infantry!
            for (int act_i : ait->second) {
                auto eit = st.enemy_idx_by_id.find(st.actions[act_i].target);
                if (eit != st.enemy_idx_by_id.end()) {
                    const auto& e = st.enemies[eit->second];
                    if (is_infantry_type(e.type) && dist2(u.x, u.y, e.x, e.y) <= 144) {
                        if (book.push_action(st.actions[act_i])) break;
                    }
                }
            }
            if (book.actor_used(u.id)) continue;
        }

        if (!st.enemy_base_confirmed && !st.candidate_enemy_spawns.empty() && !st.is_island_map) {
            size_t si = (st.next_scout_spawn_idx + dog_idx) % st.candidate_enemy_spawns.size();
            Point sp = st.candidate_enemy_spawns[si];
            if (st.tick % 8 == 0 || u.mode.empty() || u.mode == "guard") {
                issue_move_or_march(st, book, u, sp.x, sp.y, false);
            }
        }
        ++dog_idx;
    }

    // Rocketeers (JUMPJET): air defense + MegaWealth oil guard + raiding
    std::vector<const UnitInfo*> jjs;
    for (const auto& u : st.units) {
        if (u.type == "JUMPJET" && !book.actor_used(u.id)) jjs.push_back(&u);
    }
    if (jjs.empty()) return;

    Point target_pt = pick_enemy_target_point(st);
    for (size_t i = 0; i < jjs.size(); ++i) {
        const UnitInfo* u = jjs[i];
        // Pull back badly wounded rocketeer
        if (u->health < 40 && dist2(u->x, u->y, st.home.x, st.home.y) > 100) {
            issue_move_or_march(st, book, *u, st.home.x, st.home.y, false);
            continue;
        }

        // First JJ scouts if enemy base unknown
        if (i == 0 && !st.enemy_base_confirmed && !st.candidate_enemy_spawns.empty()) {
            Point sp = st.candidate_enemy_spawns[st.next_scout_spawn_idx % st.candidate_enemy_spawns.size()];
            issue_move_or_march(st, book, *u, sp.x, sp.y, false);
            continue;
        }

        auto ait = idx.attack.find(u->id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            int best_i = pick_best_attack_action(st, ait->second, u->type, u->x, u->y, focus_counts);
            if (best_i >= 0) {
                const auto& a = st.actions[best_i];
                auto eit = st.enemy_idx_by_id.find(a.target);
                // Engage if within 22 cells, or if we have 3+ rocketeers raiding
                if (eit != st.enemy_idx_by_id.end()) {
                    const auto& e = st.enemies[eit->second];
                    if (dist2(u->x, u->y, e.x, e.y) <= 484 || jjs.size() >= 3 ||
                        is_aircraft_unit(e.type) || e.type == "ENGINEER" || e.type == "SENGINEER" || e.type == "YENGINEER") {
                        if (book.push_action(a)) {
                            focus_counts[a.target] += 1;
                            continue;
                        }
                    }
                }
            }
        }

        // Patrol central oils in MegaWealth if small squad, or raid enemy base when 3+
        if (st.mode == GameMode::MegaWealth && jjs.size() < 3 && !st.known_oils.empty()) {
            Point oil = st.known_oils[i % st.known_oils.size()];
            if (dist2(u->x, u->y, oil.x, oil.y) > 64) {
                issue_move_or_march(st, book, *u, oil.x, oil.y, true);
            }
        } else if (jjs.size() >= 2 || st.frame > 5000) {
            if (st.tick % 6 == 0 || u->mode.empty() || u->mode == "guard") {
                issue_move_or_march(st, book, *u, target_pt.x, target_pt.y, true);
            }
        }
    }
}

// ===========================================================================
// 5. Naval Fleet Combat (DEST, DLPH, CARRIER, AEGIS) & Amphibious Raiders (ROBO, TANY, GHOST)
// ===========================================================================
void manage_naval_and_amphibious(BotState& st, OrderBook& book, const UnitActionIndex& idx,
                                 std::unordered_map<std::string_view, int>& focus_counts) {
    Point enemy_pt = pick_enemy_target_point(st);
    Point shipyard_pt = st.home;
    for (const auto& b : st.buildings) {
        if (b.type == "GAYARD") { shipyard_pt = {b.x, b.y}; break; }
    }

    int robo_count = st.count_unit("ROBO");
    bool robo_push = (robo_count >= 6) || (st.frame > 18000 && robo_count >= 4);

    // Check if enemy is attacking our island (within 26 cells of home)
    const UnitInfo* home_intruder = nullptr;
    double best_intr_d = 1e9;
    for (const auto& e : st.enemies) {
        double d = dist(e.x, e.y, st.home.x, st.home.y);
        if (d <= 26.0 && d < best_intr_d) {
            best_intr_d = d;
            home_intruder = &e;
        }
    }

    for (const auto& u : st.units) {
        if (book.actor_used(u.id)) continue;

        bool is_ship = (u.type == "DEST" || u.type == "DLPH" || u.type == "CARRIER" || u.type == "AEGIS");
        bool is_amphib = (u.type == "ROBO" || u.type == "TANY" || u.type == "GHOST");
        if (!is_ship && !is_amphib) continue;

        // Retreat badly damaged valuable ships to GAYARD for free auto-repair!
        if ((u.type == "DEST" || u.type == "CARRIER" || u.type == "AEGIS") && u.health < 30 &&
            dist2(u.x, u.y, shipyard_pt.x, shipyard_pt.y) > 81) {
            issue_move_or_march(st, book, u, shipyard_pt.x, shipyard_pt.y, false);
            continue;
        }

        // Carrier kiting: stay at long range (10-16) from enemy ships/defenses!
        if (u.type == "CARRIER") {
            const UnitInfo* too_close = nullptr;
            double min_d = 9.0;
            for (const auto& e : st.enemies) {
                double d = dist(u.x, u.y, e.x, e.y);
                if (d < min_d && (is_naval_unit(e.type) || is_ground_defense(e.type) || is_aa_defense(e.type))) {
                    min_d = d;
                    too_close = &e;
                }
            }
            if (too_close && u.health < 80) {
                int rx = u.x + (u.x - too_close->x);
                int ry = u.y + (u.y - too_close->y);
                issue_move_or_march(st, book, u, rx, ry, false);
                continue;
            }
        }

        // Tanya / SEAL attack buildings & ships safely via candidate `attack` actions (never risk rejected `plant_c4`!)

        // Direct attack candidates (ONLY engage enemies within practical firing/intercept distance!
        // CRITICAL: Issuing `attack` on an enemy 80 cells away pulls ships/ROBOs off formation,
        // and for CARRIERs range is ~20, DEST ~12, DLPH ~10! For coastal targets within 26 cells, attack directly!)
        auto ait = idx.attack.find(u.id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            int best_i = pick_best_attack_action(st, ait->second, u.type, u.x, u.y, focus_counts);
            if (best_i >= 0) {
                const auto& a = st.actions[best_i];
                auto eit = st.enemy_idx_by_id.find(a.target);
                if (eit != st.enemy_idx_by_id.end()) {
                    const auto& e = st.enemies[eit->second];
                    // AEGIS only attacks air; Carriers & Ships aggressively bombard enemy island buildings!
                    if (u.type == "AEGIS" && !is_aircraft_unit(e.type)) {
                        // Fall through to escort friendly carrier/fleet
                    } else if (u.type == "ROBO" && !robo_push && !home_intruder &&
                               dist2(u.x, u.y, e.x, e.y) > 400) {
                        // Wait to group up ROBOs before crossing map
                    } else {
                        if (book.push_action(a)) {
                            focus_counts[a.target] += 1;
                            continue;
                        }
                    }
                }
            }
        }

        // Movement / push logic
        if (home_intruder && (is_amphib || is_ship)) {
            if (dist2(u.x, u.y, home_intruder->x, home_intruder->y) > 36) {
                issue_move_or_march(st, book, u, home_intruder->x, home_intruder->y, true);
            }
            continue;
        }

        if (u.type == "ROBO" && !robo_push) {
            // Stage near shoreline / home until 4 ROBOs ready
            if (dist2(u.x, u.y, st.home.x, st.home.y) > 144) {
                issue_move_or_march(st, book, u, st.home.x, st.home.y, true);
            }
            continue;
        }

        // Advance toward enemy base / water!
        // NOTE: Carriers/Ships can't march onto land tiles! Pick a nearby WATER cell closest to enemy island!
        if (st.tick % 6 == 0 || u.mode.empty() || u.mode == "guard") {
            Point dest = enemy_pt;
            if (u.type == "AEGIS") {
                for (const auto& ally : st.units) {
                    if (ally.type == "CARRIER" || ally.type == "DEST") {
                        dest = {ally.x, ally.y};
                        break;
                    }
                }
            } else if (is_ship && dest.valid() && !st.is_water(dest.x, dest.y)) {
                // Find closest known WATER cell to enemy island so ships actually sail into bombardment range!
                Point best_w{0, 0};
                int best_d2 = std::numeric_limits<int>::max();
                for (int dy = -22; dy <= 22; dy += 2) {
                    int yy = dest.y + dy;
                    if (yy < 1 || yy >= BotState::kGridDim - 1) continue;
                    for (int dx = -22; dx <= 22; dx += 2) {
                        int xx = dest.x + dx;
                        if (xx < 1 || xx >= BotState::kGridDim - 1) continue;
                        if (!st.is_water(xx, yy)) continue;
                        int d2 = dx * dx + dy * dy;
                        // Carriers prefer ~10-16 tiles off shore, Destroyers ~5-10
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
// 6. Land Army Micro, Egypt Pyramids, Base Defense & Decisive Wave Push
// ===========================================================================
void manage_land_army(BotState& st, OrderBook& book, const UnitActionIndex& idx,
                      std::unordered_map<std::string_view, int>& focus_counts) {
    // Defense buildings manual focus fire
    for (const auto& b : st.buildings) {
        if (!is_ground_defense(b.type) && !is_aa_defense(b.type)) continue;
        if (book.actor_used(b.id)) continue;
        auto ait = idx.attack.find(b.id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            int best_i = pick_best_attack_action(st, ait->second, b.type, b.x, b.y, focus_counts);
            if (best_i >= 0) {
                if (book.push_action(st.actions[best_i])) {
                    focus_counts[st.actions[best_i].target] += 1;
                }
            }
        }
    }

    // Check Egypt neutral pyramids near our base for E1 garrisoning
    const UnitInfo* home_pyramid = nullptr;
    if (st.mode == GameMode::Meatgrind) {
        for (const auto& n : st.neutrals) {
            if (n.type == "CAEGYP02" && dist(n.x, n.y, st.home.x, st.home.y) <= 24.0 &&
                n.occupants < std::min(6, std::max(6, n.capacity))) {
                home_pyramid = &n;
                break;
            }
        }
    }

    // Compute land combat power & detect home threat
    double combat_power = 0.0;
    std::vector<const UnitInfo*> land_units;
    for (const auto& u : st.units) {
        if (is_harvester(u.type) || is_mcv(u.type) || u.type == "ENGINEER" ||
            u.type == "BEAG" || u.type == "ADOG" || u.type == "JUMPJET" ||
            is_naval_unit(u.type) || u.type == "ROBO" || u.type == "TANY" || u.type == "GHOST") {
            continue;
        }
        land_units.push_back(&u);
        if (u.type == "SREF") combat_power += 4.0;
        else if (u.type == "BFRT") combat_power += 4.0;
        else if (u.type == "MGTK") combat_power += 3.0;
        else if (u.type == "MTNK") combat_power += 2.0;
        else if (u.type == "FV") combat_power += 1.5;
        else if (u.type == "GGI") combat_power += 1.0;
        else if (u.type == "E1") combat_power += 0.5;
        else combat_power += 1.0;
    }

    if (land_units.empty()) return;

    // Detect base defense threat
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
            double sc = 300.0 - d_home * 8.0 + (is_enemy_mind_controller(e.type) ? 150.0 : 0.0);
            if (sc > best_threat_sc) { best_threat_sc = sc; base_threat = &e; }
        }
    }

    // Wave activation hysteresis (only push across map on land maps; on island maps land units defend home!)
    // CRITICAL: Wait for a real tank force before marching into the enemy base (infantry E1/GGI alone don't count for pushing!)
    double tank_power = 0.0;
    for (const UnitInfo* u : land_units) {
        if (u->type == "SREF" || u->type == "BFRT") tank_power += 4.0;
        else if (u->type == "MGTK") tank_power += 3.0;
        else if (u->type == "MTNK") tank_power += 2.0;
        else if (u->type == "FV") tank_power += 1.0;
    }

    if (!st.is_island_map) {
        double push_thresh = 16.0;
        if (st.mode == GameMode::Meatgrind) {
            push_thresh = (st.frame > 9000) ? 10.0 : 14.0; // >= 7 Grizzlies early, >= 5 mid-late!
        } else {
            // Battle: wait for >= 8 Grizzlies or ~6 Mirage/Prism before pushing!
            if (st.frame > 24000) push_thresh = 10.0;
            else if (st.frame > 14000) push_thresh = 14.0;
            else push_thresh = 18.0;
        }

        if (!st.attack_wave_active && tank_power >= push_thresh) {
            st.attack_wave_active = true;
            st.wave_start_frame = st.frame;
        } else if (st.attack_wave_active && tank_power < 4.0) {
            st.attack_wave_active = false;
            st.last_wave_frame = st.frame;
        }
    } else {
        st.attack_wave_active = false;
    }

    Point enemy_pt = pick_enemy_target_point(st);

    // Staging point: close to our base front (8 cells toward enemy; 6 on close Meatgrind map!)
    Point staging = st.home;
    if (enemy_pt.valid()) {
        double dx = static_cast<double>(enemy_pt.x - st.home.x);
        double dy = static_cast<double>(enemy_pt.y - st.home.y);
        double len = std::hypot(dx, dy);
        if (len > 1.0) {
            double max_step = (st.mode == GameMode::Meatgrind) ? 6.5 : 10.0;
            double step = std::min(max_step, len * 0.28);
            staging.x = std::clamp(static_cast<int>(st.home.x + dx / len * step), 2, st.map_width - 3);
            staging.y = std::clamp(static_cast<int>(st.home.y + dy / len * step), 2, st.map_height - 3);
        }
    }

    // Late-game anti-draw full-map sweep points when no enemy buildings are visible/remembered
    std::vector<Point> sweep_points;
    if (st.frame > 14000 && st.enemies.empty()) {
        for (const auto& sp : st.candidate_enemy_spawns) sweep_points.push_back(sp);
        sweep_points.push_back({st.map_width / 2, st.map_height / 2});
        sweep_points.push_back({28, 28});
        sweep_points.push_back({st.map_width - 28, 28});
        sweep_points.push_back({28, st.map_height - 28});
        sweep_points.push_back({st.map_width - 28, st.map_height - 28});
    }

    size_t unit_cursor = 0;
    for (const UnitInfo* u : land_units) {
        ++unit_cursor;
        if (book.actor_used(u->id)) continue;

        // 1) Egypt Pyramid garrison for early E1 (strictly validate capacity & occupant space)
        if (u->type == "E1" && home_pyramid && u->can_garrison &&
            home_pyramid->capacity > 0 && home_pyramid->occupants < home_pyramid->capacity &&
            dist(u->x, u->y, home_pyramid->x, home_pyramid->y) <= 22.0) {
            if (book.push_raw(ra_arena::request::garrison(st.tick, u->id, home_pyramid->id), u->id)) {
                continue;
            }
        }

        // 2) GGI / E1 deploy once when enemy is close (NEVER spam deploy every tick — it toggles deploy/undeploy!)
        if (u->type == "GGI" || u->type == "E1") {
            bool enemy_close = false;
            for (const auto& e : st.enemies) {
                if (!is_building_type(e.type) && dist2(u->x, u->y, e.x, e.y) <= 100) { // radius 10
                    enemy_close = true;
                    break;
                }
            }
            auto dit = idx.deploy.find(u->id);
            bool has_deploy_act = (dit != idx.deploy.end() && !dit->second.empty());
            // Track whether we've already deployed recently via last_harvest_frame map (reused as deploy cooldown)
            int last_dep = st.last_harvest_frame.count(u->id) ? st.last_harvest_frame[u->id] : -10000;
            if (has_deploy_act && enemy_close && !st.attack_wave_active && (st.frame - last_dep >= 400)) {
                if (book.push_action(st.actions[dit->second.front()])) {
                    st.last_harvest_frame[u->id] = st.frame;
                    continue;
                }
            }
        }

        // 3) Kiting for fragile high-value Prism/Mirage tanks (DO NOT retreat MTNK in small battles!)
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

        // 4) Base defense priority!
        if (base_threat && (!st.attack_wave_active || dist(u->x, u->y, st.home.x, st.home.y) <= 40.0)) {
            auto ait = idx.attack.find(u->id);
            if (ait != idx.attack.end() && !ait->second.empty()) {
                // Attack the threat (or best threat within range)
                int best_i = pick_best_attack_action(st, ait->second, u->type, u->x, u->y, focus_counts);
                if (best_i >= 0) {
                    const auto& a = st.actions[best_i];
                    auto eit = st.enemy_idx_by_id.find(a.target);
                    if (eit != st.enemy_idx_by_id.end() &&
                        dist(st.enemies[eit->second].x, st.enemies[eit->second].y, st.home.x, st.home.y) <= 34.0) {
                        if (book.push_action(a)) {
                            focus_counts[a.target] += 1;
                            continue;
                        }
                    }
                }
            }
            if (dist2(u->x, u->y, base_threat->x, base_threat->y) > 25) {
                issue_move_or_march(st, book, *u, base_threat->x, base_threat->y, true);
            }
            continue;
        }

        // 5) Direct combat engagement (focus fire!)
        auto ait = idx.attack.find(u->id);
        if (ait != idx.attack.end() && !ait->second.empty()) {
            int best_i = pick_best_attack_action(st, ait->second, u->type, u->x, u->y, focus_counts);
            if (best_i >= 0) {
                const auto& a = st.actions[best_i];
                auto eit = st.enemy_idx_by_id.find(a.target);
                if (eit != st.enemy_idx_by_id.end()) {
                    const auto& e = st.enemies[eit->second];
                    double d = dist(u->x, u->y, e.x, e.y);
                    // Engage immediately if pushing, OR if enemy is within 10 cells (don't suicide-chase across map when defending!), OR FV/GGI vs air!
                    double max_engage = st.attack_wave_active ? 999.0 : 10.0;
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

        // 6) Movement: attack wave push, late-game cleanup sweep, or staging rally
        if (st.attack_wave_active) {
            Point dest = enemy_pt;
            if (!sweep_points.empty()) {
                dest = sweep_points[(unit_cursor + static_cast<size_t>(st.tick / 30)) % sweep_points.size()];
            }
            // Don't spam move every tick if already moving toward target
            if (st.tick % 5 == 0 || u->mode.empty() || u->mode == "guard" || u->mode == "stop") {
                if (dist2(u->x, u->y, dest.x, dest.y) > 16) {
                    issue_move_or_march(st, book, *u, dest.x, dest.y, true);
                }
            }
        } else {
            // Rally at forward staging point
            if (dist2(u->x, u->y, staging.x, staging.y) > 64 &&
                (st.tick % 8 == 0 || u->mode.empty() || u->mode == "guard")) {
                issue_move_or_march(st, book, *u, staging.x, staging.y, true);
            }
        }
    }
}

} // namespace

void run_combat(BotState& st, OrderBook& book, const Value& /*view*/) {
    const UnitActionIndex idx = build_action_index(st);
    std::unordered_map<std::string_view, int> focus_counts;

    // 1. Keep Chrono Miners harvesting & safe
    manage_harvesters(st, book, idx);

    // 2. Capture Oil Derricks (including LCRF ferrying on MegaWealth!)
    manage_engineers_and_transports(st, book, idx);

    // 3. Coordinated Korea Black Eagle Alpha Strikes!
    manage_black_eagles(st, book, idx);

    // 4. Scouts (ADOG) & Rocketeer (JUMPJET) air raids
    manage_scouts_and_rocketeers(st, book, idx, focus_counts);

    // 5. Naval Fleet & Amphibious ROBO/Tanya/SEAL raids
    manage_naval_and_amphibious(st, book, idx, focus_counts);

    // 6. Land Army defense, micro & decisive wave push
    manage_land_army(st, book, idx, focus_counts);
}

} // namespace kb
