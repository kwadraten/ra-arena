#include "bot.hpp"

#include <algorithm>
#include <cmath>
#include <limits>
#include <string>
#include <string_view>
#include <vector>

namespace kb {
namespace {

bool try_produce(const BotState& st, OrderBook& book, const std::string& category, const std::string& type) {
    if (!st.can_produce_type(type)) return false;
    // Always look up the actual category offered by VERA20K (GASPYSAT/GAWEAT are in "defense"!)
    for (int idx : st.act_produce) {
        const auto& a = st.actions[idx];
        if (a.type == type) {
            const std::string& real_cat = a.category.empty() ? category : a.category;
            if (book.lane_used(real_cat)) return false;
            if (st.lane_busy(real_cat)) return false;
            return book.push_action(a);
        }
    }
    return false;
}

bool try_resume_paused(const BotState& st, OrderBook& book) {
    bool did = false;
    for (const auto& p : st.production) {
        if (p.state != "paused") continue;
        if (book.lane_used(p.category)) continue;
        for (int idx : st.act_resume) {
            const auto& a = st.actions[idx];
            if (a.category == p.category) {
                if (book.push_action(a)) did = true;
                break;
            }
        }
    }
    return did;
}

// Cancel stalled low-priority queues if we have 0 money and urgent survival needs!
void try_cancel_starved_queues(const BotState& st, OrderBook& book) {
    if (st.credits > 150) return;
    // If vehicle lane is paused/building MTNK on Battle/Meatgrind while a non-essential infantry/defense is draining cash
    bool veh_starved = false;
    for (const auto& p : st.production) {
        if (p.category == "vehicle" && p.state == "paused") veh_starved = true;
    }
    if (!veh_starved) return;
    // Don't cancel anything if we only have 1 active lane
    int active = 0;
    for (const auto& p : st.production) {
        if (p.state == "building" || p.state == "paused") ++active;
    }
    if (active <= 1) return;
    // Cancel expensive paused non-power/non-refinery building if progress < 20 and under heavy attack
    if (st.enemy_inf_seen_near_home >= 4) {
        for (const auto& p : st.production) {
            if (p.category == "building" && p.state == "paused" && p.progress < 20 &&
                p.type != "GAPOWR" && p.type != "GAREFN" && p.type != "GAPILE" && p.type != "GAWEAP") {
                if (book.lane_used("building")) continue;
                for (int idx : st.act_cancel) {
                    if (st.actions[idx].category == "building") {
                        book.push_action(st.actions[idx]);
                        return;
                    }
                }
            }
        }
    }
}

// Smart placement scoring: pick best candidate cell for each ready building/defense
void handle_placements(BotState& st, OrderBook& book) {
    if (st.act_place.empty()) return;

    Point enemy_dir = pick_enemy_target_point(st);
    if (!enemy_dir.valid()) enemy_dir = st.rally;

    const char* cats[] = {"building", "defense"};
    for (const char* cat : cats) {
        if (book.lane_used(cat)) continue;

        int best_idx = -1;
        double best_score = -1e18;

        for (int idx : st.act_place) {
            const auto& a = st.actions[idx];
            if (a.category != cat) continue;
            if (a.x < 0 || a.y < 0) continue;

            double score = 0.0;
            const double d_home = dist(a.x, a.y, st.home.x, st.home.y);
            const double d_enemy = dist(a.x, a.y, enemy_dir.x, enemy_dir.y);

            // Keep wide lanes around GAREFN so CMINs never trap themselves!
            if (a.type != "GAREFN" && a.type != "GAYARD") {
                for (const auto& b : st.buildings) {
                    if (b.type == "GAREFN") {
                        double dr = dist(a.x, a.y, b.x, b.y);
                        if (dr < 5.5) score -= (5.5 - dr) * 22.0;
                    }
                }
            }

            if (a.type == "GAREFN") {
                if (st.nearest_ore.valid()) {
                    score -= dist(a.x, a.y, st.nearest_ore.x, st.nearest_ore.y) * 5.0;
                }
                int ore_nearby = 0;
                for (int dy = -8; dy <= 8; dy += 2) {
                    int yy = a.y + dy;
                    if (yy < 0 || yy >= BotState::kGridDim) continue;
                    for (int dx = -8; dx <= 8; dx += 2) {
                        int xx = a.x + dx;
                        if (xx < 0 || xx >= BotState::kGridDim) continue;
                        uint8_t ov = st.ore_grid[yy * BotState::kGridDim + xx];
                        if (ov > 0) ore_nearby += (ov == 2 ? 3 : 1);
                    }
                }
                score += ore_nearby * 3.0 - d_home * 0.5;
            } else if (a.type == "GAYARD") {
                int water_nearby = 0;
                for (int dy = -6; dy <= 6; dy += 2) {
                    for (int dx = -6; dx <= 6; dx += 2) {
                        if (st.is_water(a.x + dx, a.y + dy)) ++water_nearby;
                    }
                }
                score += water_nearby * 2.5 - d_enemy * 1.5;
            } else if (a.type == "GAPILL" || a.type == "ATESLA") {
                // CRITICAL ANTI-ASTRA PLACEMENT:
                // Pillbox #1 & #2 MUST cover our ConYard & Refinery front (4..9 cells from home towards enemy),
                // NOT isolated 15 cells away where Conscripts/Engineers walk around it!
                score -= d_enemy * 2.6;
                if (d_home > 11.0) score -= (d_home - 11.0) * 9.0;
                if (d_home < 3.5) score -= (3.5 - d_home) * 5.0;
                double min_def = 999.0;
                for (const auto& b : st.buildings) {
                    if (b.type == "GAPILL" || b.type == "ATESLA") {
                        min_def = std::min(min_def, dist(a.x, a.y, b.x, b.y));
                    }
                }
                // Overlap fire zones at 3.5..6 cells apart!
                if (min_def < 3.0) score -= (3.0 - min_def) * 14.0;
            } else if (a.type == "NASAM") {
                score -= d_home * 1.0;
                double min_aa = 999.0;
                for (const auto& b : st.buildings) {
                    if (b.type == "NASAM") min_aa = std::min(min_aa, dist(a.x, a.y, b.x, b.y));
                }
                if (min_aa < 7.0) score -= (7.0 - min_aa) * 12.0;
            } else if (a.type == "GAPILE" || a.type == "GAWEAP") {
                score -= d_enemy * 0.7 + d_home * 0.8;
            } else {
                // Power, Tech, Airfields, SpySat, Weather, Ore Purifier, Robot Center: back of base!
                score += d_enemy * 1.3 - d_home * 1.4;
                if (st.nearest_ore.valid()) {
                    double d_ore = dist(a.x, a.y, st.nearest_ore.x, st.nearest_ore.y);
                    if (d_ore < 6.0) score -= (6.0 - d_ore) * 4.0;
                }
            }

            if (score > best_score) {
                best_score = score;
                best_idx = idx;
            }
        }

        if (best_idx >= 0) {
            const auto& chosen = st.actions[best_idx];
            if (book.push_action(chosen)) {
                if (chosen.type == "GASPYSAT") {
                    st.spysat_built_frame = st.frame;
                }
            }
        }
    }
}

void handle_mcv_and_repairs(BotState& st, OrderBook& book) {
    // 1. Deploy AMCV (64-frame cooldown so we don't cancel deploy animation)
    bool deployed_this_tick = false;
    for (int idx : st.act_deploy) {
        const auto& a = st.actions[idx];
        if (a.type == "AMCV") {
            if (st.frame - st.last_mcv_deploy_frame >= 64) {
                if (book.push_action(a)) {
                    st.last_mcv_deploy_frame = st.frame;
                    deployed_this_tick = true;
                }
            } else {
                book.used_actors.insert(a.unit);
                deployed_this_tick = true;
            }
        }
    }

    // 2. If AMCV exists with no ConYard and no deploy offered, nudge it to flat ground
    if (!deployed_this_tick && st.count_bld("GACNST") == 0 && st.count_unit("AMCV") > 0 &&
        st.frame - st.last_mcv_deploy_frame >= 64) {
        for (const auto& u : st.units) {
            if (u.type != "AMCV") continue;
            if (book.actor_used(u.id)) continue;
            if (st.tick % 4 != 0) continue;
            static constexpr int dx[8] = {3, -3, 0, 0, 4, -4, 4, -4};
            static constexpr int dy[8] = {0, 0, 3, -3, 4, -4, -4, 4};
            int dir = (st.mcv_move_attempts++) & 7;
            issue_move_or_march(st, book, u, u.x + dx[dir], u.y + dy[dir], false);
        }
    }

    // 3. Repair damaged critical buildings (especially Pillboxes holding a rush & ConYard!)
    if (st.credits >= 250 && !st.act_repair.empty()) {
        for (int idx : st.act_repair) {
            const auto& a = st.actions[idx];
            auto it = st.bld_idx_by_id.find(a.unit);
            if (it == st.bld_idx_by_id.end()) continue;
            const auto& b = st.buildings[it->second];
            bool critical = (b.type == "GACNST" || b.type == "GAWEAP" || b.type == "GAAIRC" ||
                             b.type == "GAYARD" || b.type == "GATECH" || b.type == "GAWEAT" ||
                             b.type == "GAROBO" || b.type == "ATESLA" || b.type == "GAPILL" ||
                             b.type == "NASAM" || b.type == "CAOILD");
            int threshold = critical ? 90 : 75;
            if (b.health < threshold && b.mode != "repair") {
                book.push_action(a);
            }
        }
    }
}

void handle_superweapons(BotState& st, OrderBook& book, const Value& view) {
    if (st.ready_superweapons.empty() || book.used_superweapon) return;

    bool enemy_sw_imminent = false;
    for (const auto& t : view["enemySuperweaponTimers"].array()) {
        const auto sw_type = t["type"].string();
        int sec = static_cast<int>(t["displaySecondsRemaining"].integer(999));
        if (sec <= 3 && (sw_type == "NukeSpecial" || sw_type == "LightningStormSpecial" ||
                         sw_type == "PsychicDominatorSpecial")) {
            enemy_sw_imminent = true;
            break;
        }
    }

    for (const auto& [sw_type, sw_target] : st.ready_superweapons) {
        if (book.used_superweapon) break;

        if (sw_type == "LightningStormSpecial" && sw_target == "cell") {
            struct BldPt { int x, y, val; };
            std::vector<BldPt> targets;
            auto bld_value = [](std::string_view t) -> int {
                if (is_conyard(t)) return 750;
                if (is_superweapon_building(t)) return 850;
                if (is_tech_lab(t) || t == "NACLON") return 520;
                if (is_war_factory(t) || is_shipyard(t) || is_radar(t)) return 460;
                if (is_refinery(t) || t == "CAOILD") return 400;
                if (is_power(t)) return 340;
                if (is_barracks(t) || is_ground_defense(t) || is_aa_defense(t)) return 260;
                return 180;
            };

            for (const auto& e : st.enemies) {
                if (e.category == "building" || is_building_type(e.type)) {
                    targets.push_back({e.x, e.y, bld_value(e.type)});
                }
            }
            if (targets.empty()) {
                for (const auto& m : st.remembered_enemies) {
                    if (m.is_building || is_building_type(m.type)) {
                        targets.push_back({m.x, m.y, bld_value(m.type)});
                    }
                }
            }

            if (!targets.empty()) {
                int best_score = -1;
                Point best{0, 0};
                for (const auto& cand : targets) {
                    int cluster = 0;
                    for (const auto& other : targets) {
                        if (dist2(cand.x, cand.y, other.x, other.y) <= 64) {
                            cluster += other.val;
                        }
                    }
                    cluster += cand.val / 2;
                    if (cluster > best_score) {
                        best_score = cluster;
                        best = {cand.x, cand.y};
                    }
                }
                if (best.valid()) {
                    Point safe = st.clamp_playable(best.x, best.y);
                    book.push_raw(ra_arena::request::superweapon(st.tick, sw_type, safe.x, safe.y),
                                  {}, {}, true);
                }
            }
        } else if (sw_type == "ForceShieldSpecial" && sw_target == "cell") {
            const UnitInfo* protect = nullptr;
            int best_prio = -1;
            for (const auto& b : st.buildings) {
                int prio = 0;
                if (b.type == "GACNST") prio = 100;
                else if (b.type == "GAWEAT") prio = 95;
                else if (b.type == "GATECH" || b.type == "GAWEAP" || b.type == "GAAIRC" || b.type == "GAYARD") prio = 70;
                else continue;

                bool danger = enemy_sw_imminent;
                if (!danger && b.health <= 55) {
                    for (const auto& e : st.enemies) {
                        if (dist2(b.x, b.y, e.x, e.y) <= 196) {
                            danger = true;
                            break;
                        }
                    }
                }
                if (danger && prio > best_prio) {
                    best_prio = prio;
                    protect = &b;
                }
            }
            if (protect) {
                book.push_raw(ra_arena::request::superweapon(st.tick, sw_type, protect->x, protect->y),
                              {}, {}, true);
            }
        }
    }
}

bool base_under_attack(const BotState& st) {
    return (st.frame - st.last_base_under_attack_frame) <= 320;
}

// ===========================================================================
// MODE A: BATTLE (XMP32S8.MAP - Full tech, land map, rich ore)
// PROVEN CHAMPION BO (Beats Astra E2/Engi rush, Sol France, Fable/Opus Russia!):
//   1) GAPOWR -> GAPILE -> GAREFN#1 (+instant 2 GAPILL + 2 ADOG + 4 E1 vs Astra!)
//   2) GAREFN#2 (guaranteed 2 CMINs early, NEVER blocked by base_under_attack!)
//   3) GAWEAP -> continuous MTNK + 3rd CMIN!
//   4) GAAIRC -> 4 Korea Black Eagles + Rocketeers!
//   5) GATECH -> GASPYSAT + GAOREP + MGTK/SREF Deathball + 2nd GAWEAP + 2nd GAAIRC + GAWEAT!
// ===========================================================================
void macro_battle(BotState& st, OrderBook& book) {
    const int n_powr = st.count_bld("GAPOWR");
    const int n_refn = st.count_bld("GAREFN");
    const int n_pile = st.count_bld("GAPILE");
    const int n_weap = st.count_bld("GAWEAP");
    const int n_airc = st.count_bld("GAAIRC");
    const int n_tech = st.count_bld("GATECH");
    const int n_spysat = st.count_bld("GASPYSAT");
    const int n_orep = st.count_bld("GAOREP");
    const int n_weat = st.count_bld("GAWEAT");
    const int n_robo_ctrl = st.count_bld("GAROBO");

    const int n_cmin = st.count_unit("CMIN");
    const int n_mtnk = st.count_unit("MTNK");
    const int n_fv = st.count_unit("FV");
    const int n_mgtk = st.count_unit("MGTK");
    const int n_sref = st.count_unit("SREF");
    const int n_robo = st.count_unit("ROBO");
    const int total_combat_veh = n_mtnk + n_fv + n_mgtk + n_sref + n_robo;

    const int power_margin = (n_robo_ctrl > 0 || st.count_bld("ATESLA") > 0 || n_weat > 0) ? 100 : 50;
    const bool need_power = (n_powr == 0) || (st.power_out < st.power_drain + power_margin);

    // --- Building Lane (Battle: Power -> Ref#1 -> Pile -> Ref#2 -> Weap! FASTEST 2-CMIN ECO LIKE SOL, + instant Pillboxes at frame 2100!) ---
    if (!book.lane_used("building") && !st.lane_busy("building")) {
        if (need_power) {
            try_produce(st, book, "building", "GAPOWR");
        } else if (n_refn == 0) {
            // Refinery #1 FIRST (CMIN #1 harvesting by frame 1856 — +500-1000 extra credits before first fight!)
            try_produce(st, book, "building", "GAREFN");
        } else if (n_pile == 0) {
            // Barracks immediately after Ref#1 (done by frame 2080 — BEFORE Astra's E2s arrive at frame 2150!)
            try_produce(st, book, "building", "GAPILE");
        } else if (n_refn < 2) {
            // 2nd Refinery right away -> 2 CMINs harvesting by frame 3360!
            try_produce(st, book, "building", "GAREFN");
        } else if (n_weap == 0) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_airc == 0 && (total_combat_veh >= 2 || st.credits >= 1200)) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_refn < 3 && n_airc > 0 && (total_combat_veh >= 3 || st.credits >= 1600)) {
            // 3rd Refinery BEFORE GATECH! Gives 3rd free CMIN + massive cashflow to flood Mirage/Prism/Grizzlies!
            try_produce(st, book, "building", "GAREFN");
        } else if (n_tech == 0 && n_airc > 0 && n_refn >= 3 && (total_combat_veh >= 4 || st.credits >= 1800)) {
            try_produce(st, book, "building", "GATECH");
        } else if (n_orep == 0 && n_tech > 0 && st.credits >= 1800) {
            try_produce(st, book, "building", "GAOREP");
        } else if (n_weap < 2 && n_tech > 0 && st.credits >= 1600) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_airc < 2 && n_tech > 0 && st.count_unit("BEAG") >= 3 && st.credits >= 1400) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (st.enemy_has_yuri_mc && n_robo_ctrl == 0 && st.credits >= 1400) {
            try_produce(st, book, "building", "GAROBO");
        } else if (n_airc < 3 && st.count_unit("BEAG") >= 7 && st.credits >= 2800) {
            try_produce(st, book, "building", "GAAIRC");
        }
    }

    // --- Defense Lane (2 early Pillboxes shred Astra's 40-Conscript+Engineer rush; then SpySat, Weather, Prism!) ---
    if (!book.lane_used("defense") && !st.lane_busy("defense")) {
        const int n_pill = st.count_bld("GAPILL");
        const int n_nasam = st.count_bld("NASAM");
        const int n_prism = st.count_bld("ATESLA");
        if (n_spysat == 0 && n_tech > 0 && st.credits >= 1400) {
            try_produce(st, book, "defense", "GASPYSAT");
        } else if (n_weat == 0 && n_tech > 0 && st.frame > 11000 && st.credits >= 3800 && st.power_out >= st.power_drain + 200) {
            try_produce(st, book, "defense", "GAWEAT");
        } else if (n_pill < 2 && n_pile > 0 && (n_pill == 0 || st.enemy_inf_rush || base_under_attack(st) || n_refn >= 2) && st.credits >= 500) {
            // 1st Pillbox right after GAPILE; 2nd Pillbox if rush or after 2nd Ref!
            try_produce(st, book, "defense", "GAPILL");
        } else if (n_pill < 3 && (st.enemy_inf_rush || st.enemy_inf_seen_near_home >= 6) && st.credits >= 550) {
            // 3rd Pillbox ONLY against actual infantry rush (Astra), NOT wasted against Sol/Fable!
            try_produce(st, book, "defense", "GAPILL");
        } else if (st.enemy_has_air && n_nasam < 2 && st.credits >= 1100) {
            try_produce(st, book, "defense", "NASAM");
        } else if (n_tech > 0 && n_prism < 3 && st.power_out >= st.power_drain + 120 &&
                   (base_under_attack(st) || st.credits >= 2400)) {
            try_produce(st, book, "defense", "ATESLA");
        }
    }

    // --- Vehicle Lane (Battle: 3-4 CMINs + Nonstop Tanks + 2nd GAWEAP flood!) ---
    if (!book.lane_used("vehicle") && !st.lane_busy("vehicle") && n_weap > 0) {
        const int desired_cmin = std::min(5, std::max(3, n_refn + 1));

        // Battle: build 3rd CMIN right after 1st MTNK so we match 3-4 CMIN economies like Sol & MiniMax!
        // Build 4th CMIN after 4 tanks!
        if (n_refn > 0 && n_cmin < desired_cmin &&
            (n_cmin < 2 ||
             (n_cmin == 2 && total_combat_veh >= 1 && !base_under_attack(st)) ||
             (total_combat_veh >= 4 && !base_under_attack(st) && st.credits >= 1000))) {
            try_produce(st, book, "vehicle", "CMIN");
        } else if (st.can_produce_type("MGTK") || st.can_produce_type("SREF")) {
            int want_fv = st.enemy_has_air ? std::max(3, total_combat_veh / 5) : std::max(1, total_combat_veh / 8);
            if (n_fv < want_fv) {
                try_produce(st, book, "vehicle", "FV");
            } else if (st.enemy_has_yuri_mc && n_robo_ctrl > 0 && n_robo < 6 && st.can_produce_type("ROBO")) {
                try_produce(st, book, "vehicle", "ROBO");
            } else if (n_sref * 5 < (n_mgtk + 1) * 4 && st.can_produce_type("SREF")) {
                try_produce(st, book, "vehicle", "SREF");
            } else if (st.can_produce_type("MGTK")) {
                try_produce(st, book, "vehicle", "MGTK");
            } else {
                try_produce(st, book, "vehicle", "MTNK");
            }
        } else {
            int want_fv = st.enemy_has_air ? std::max(2, total_combat_veh / 4) : 0;
            if (n_fv < want_fv) {
                try_produce(st, book, "vehicle", "FV");
            } else {
                try_produce(st, book, "vehicle", "MTNK");
            }
        }
    }

    // --- Aircraft Lane: Korea Black Eagles! (Actually BUILD them in Battle — don't gate behind impossible credits!) ---
    if (!book.lane_used("aircraft") && !st.lane_busy("aircraft") && n_airc > 0) {
        int max_beag = std::min(12, n_airc * 4);
        // Build BEAGs whenever we have 2+ tanks and >= 900 cr (RA2 deducts gradually!)
        if (st.count_unit("BEAG") < max_beag && st.credits >= 900 && (total_combat_veh >= 2 || st.credits >= 1800)) {
            try_produce(st, book, "aircraft", "BEAG");
        }
    }

    // --- Infantry Lane (LEAN vs macro opponents, STRONG anti-rush Dogs/E1 vs Astra!) ---
    if (!book.lane_used("infantry") && !st.lane_busy("infantry") && n_pile > 0) {
        const int n_dog = st.count_unit("ADOG");
        const int n_e1 = st.count_unit("E1");
        const int n_ggi = st.count_unit("GGI");
        const int n_tany = st.count_unit("TANY");
        const int n_jj = st.count_unit("JUMPJET");

        if (n_dog < 1 && st.frame < 2600) {
            try_produce(st, book, "infantry", "ADOG");
        } else if (n_dog < 3 && (st.enemy_eng_seen_near_home > 0 || st.enemy_inf_rush) && st.frame < 6500 && st.credits >= 300) {
            try_produce(st, book, "infantry", "ADOG");
        } else if (n_e1 < 3 && st.frame < 3800 && st.credits >= 500) {
            try_produce(st, book, "infantry", "E1");
        } else if (n_e1 < 6 && st.enemy_inf_rush && st.frame < 6500 && st.credits >= 300) {
            try_produce(st, book, "infantry", "E1");
        } else if (n_ggi < 4 && (st.enemy_tank_seen >= 2 || (n_weap > 0 && st.credits >= 1200)) && st.credits >= 600) {
            // GGIs only when enemy has tanks or we have surplus cash — NEVER starve our 1st/2nd MTNK!
            try_produce(st, book, "infantry", "GGI");
        } else if (n_tany == 0 && st.can_produce_type("TANY") && st.credits >= 2200) {
            try_produce(st, book, "infantry", "TANY");
        } else if (st.can_produce_type("JUMPJET") && n_jj < 4 && st.credits >= 1600 && total_combat_veh >= 3) {
            try_produce(st, book, "infantry", "JUMPJET");
        }
    }
}

// ===========================================================================
// MODE B: MEATGRIND (TOUROFEGYPT.MAP - Close spawn d=26.9, NO tech labs!)
// PROVEN FABLE/SOL-INSPIRED ANTI-ASTRA + KOREA BEAG DOMINATION BO:
//   - GAPOWR -> GAPILE -> 2-3 GAPILL (stops Astra's E2/Engi rush 100% cold!)
//   - GAREFN#1 -> GAREFN#2 (strong 2-refinery eco BEFORE War Factory, just like Fable's 40W/6L!)
//   - GAWEAP -> NONSTOP MTNK GRIZZLY SPAM (NEVER starve MTNK with infantry!)
//   - GAAIRC -> 4-8 KOREA BLACK EAGLES (ONLY fixed-wing bomber in Meatgrind! Deletes Rhinos, War Factories, ConYards!)
// ===========================================================================
void macro_meatgrind(BotState& st, OrderBook& book) {
    const int n_powr = st.count_bld("GAPOWR");
    const int n_refn = st.count_bld("GAREFN");
    const int n_pile = st.count_bld("GAPILE");
    const int n_weap = st.count_bld("GAWEAP");
    const int n_airc = st.count_bld("GAAIRC");
    const int n_cmin = st.count_unit("CMIN");
    const int n_mtnk = st.count_unit("MTNK");
    const int n_fv = st.count_unit("FV");
    const int total_combat = n_mtnk + n_fv;

    const bool need_power = (n_powr == 0) || (st.power_out < st.power_drain + 50);

    // --- Building Lane (Fable-style double Refinery -> War Factory -> Korea Airfield! NEVER frozen!) ---
    if (!book.lane_used("building") && !st.lane_busy("building")) {
        if (need_power) {
            try_produce(st, book, "building", "GAPOWR");
        } else if (n_pile == 0) {
            // Fast Barracks (done frame 816 -> instant Pillbox wall vs close-spawn rushes!)
            try_produce(st, book, "building", "GAPILE");
        } else if (n_refn == 0) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_refn < 2) {
            // 2nd Refinery immediately! Gives 2 free CMINs & funds nonstop Grizzly + Black Eagle production!
            try_produce(st, book, "building", "GAREFN");
        } else if (n_weap == 0) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_airc == 0 && (total_combat >= 2 || st.credits >= 1200)) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_weap < 2 && n_airc > 0 && st.credits >= 1600) {
            // 2nd War Factory -> double Grizzly speed!
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_airc < 2 && st.count_unit("BEAG") >= 3 && st.credits >= 1300) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_refn < 3 && st.frame > 7500 && st.credits >= 1800) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_airc < 3 && st.count_unit("BEAG") >= 7 && st.credits >= 2400) {
            try_produce(st, book, "building", "GAAIRC");
        }
    }

    // --- Defense Lane (2 Pillboxes right after GAPILE; 3rd ONLY if infantry rush!) ---
    if (!book.lane_used("defense") && !st.lane_busy("defense")) {
        const int n_pill = st.count_bld("GAPILL");
        const int n_nasam = st.count_bld("NASAM");
        if (n_pill < 2 && n_pile > 0 && st.credits >= 500) {
            try_produce(st, book, "defense", "GAPILL");
        } else if (n_pill < 3 && (st.enemy_inf_rush || st.enemy_inf_seen_near_home >= 6) && st.credits >= 550) {
            try_produce(st, book, "defense", "GAPILL");
        } else if (st.enemy_has_air && n_nasam < 2 && st.credits >= 1100) {
            try_produce(st, book, "defense", "NASAM");
        }
    }

    // --- Vehicle Lane (ABSOLUTE PRIORITY: NONSTOP MTNK GRIZZLY SPAM!) ---
    if (!book.lane_used("vehicle") && !st.lane_busy("vehicle") && n_weap > 0) {
        const int desired_cmin = std::min(4, std::max(3, n_refn + 1));

        // 3 Grizzlies first, then 3rd/4th CMIN
        if (n_refn > 0 && n_cmin < desired_cmin &&
            (n_cmin < 2 || (total_combat >= 3 && !base_under_attack(st) && st.credits >= 1000))) {
            try_produce(st, book, "vehicle", "CMIN");
        } else {
            int want_fv = (st.enemy_has_air || st.enemy_has_deso)
                              ? std::max(2, total_combat / 4)
                              : 0;
            if (n_fv < want_fv && n_mtnk >= 3) {
                try_produce(st, book, "vehicle", "FV");
            } else {
                try_produce(st, book, "vehicle", "MTNK");
            }
        }
    }

    // --- Aircraft Lane: Korea Black Eagles! (Snipe enemy Rhinos/Tanks/WarFactory/ConYard — NO enemy has fixed-wing air!) ---
    if (!book.lane_used("aircraft") && !st.lane_busy("aircraft") && n_airc > 0) {
        int max_beag = std::min(12, n_airc * 4);
        if (st.count_unit("BEAG") < max_beag && st.credits >= 900 && (total_combat >= 2 || st.credits >= 1600)) {
            try_produce(st, book, "aircraft", "BEAG");
        }
    }

    // --- Infantry Lane (Anti-rush Dogs + E1 early, then STOP spending so Grizzlies & Black Eagles NEVER stall!) ---
    if (!book.lane_used("infantry") && !st.lane_busy("infantry") && n_pile > 0) {
        const int n_dog = st.count_unit("ADOG");
        const int n_e1 = st.count_unit("E1");
        const int n_ggi = st.count_unit("GGI");

        if (n_dog < 2 && st.frame < 2600) {
            try_produce(st, book, "infantry", "ADOG");
        } else if (n_dog < 3 && (st.enemy_eng_seen_near_home > 0 || st.enemy_inf_seen_near_home >= 4) && st.frame < 6000 && st.credits >= 300) {
            try_produce(st, book, "infantry", "ADOG");
        } else if (n_e1 < 4 && st.frame < 3400 && st.credits >= 400) {
            try_produce(st, book, "infantry", "E1");
        } else if (n_ggi < 4 && (st.enemy_tank_seen >= 2 || (n_weap > 0 && total_combat >= 3 && st.credits >= 1200)) && st.credits >= 600) {
            // GGIs after we have Grizzlies rolling or enemy brings tanks!
            try_produce(st, book, "infantry", "GGI");
        } else if (n_ggi < 7 && total_combat >= 5 && st.credits >= 1800) {
            try_produce(st, book, "infantry", "GGI");
        }
    }
}

// ===========================================================================
// MODE C: NAVAL WAR (XTsunami.MAP - 4 islands, 2 CAOILD on OWN island!)
// PROVEN COUNTER TO ASTRA DREADNOUGHTS & SOL/FABLE TURTLES:
//   - Capture BOTH home island CAOILD immediately (+2000 cash + 40/100f!)
//   - Fast GAYARD + GAWEAP + GAROBO (early ROBO hover tanks raid enemy NARADR/NATECH/NAYARD before Dreadnoughts mass — exact tactic that beat Astra!)
//   - Fast GAAIRC + 4-8 Korea Black Eagles (snipe enemy Dreadnoughts, NATECH, ConYard, Shipyards!)
//   - Fast GATECH + GASPYSAT + 4-6 CARRIERS + DEST + DLPH + TANY/GHOST C4 finishers (eliminates ALL NavalWar draws!)
// ===========================================================================
void macro_navalwar(BotState& st, OrderBook& book) {
    const int n_powr = st.count_bld("GAPOWR");
    const int n_pile = st.count_bld("GAPILE");
    const int n_refn = st.count_bld("GAREFN");
    const int n_airc = st.count_bld("GAAIRC");
    const int n_yard = st.count_bld("GAYARD");
    const int n_weap = st.count_bld("GAWEAP");
    const int n_robo_ctrl = st.count_bld("GAROBO");
    const int n_tech = st.count_bld("GATECH");
    const int n_spysat = st.count_bld("GASPYSAT");
    const int n_orep = st.count_bld("GAOREP");

    const int power_margin = (n_robo_ctrl > 0 || n_spysat > 0 || n_orep > 0) ? 100 : 60;
    const bool need_power = (n_powr == 0) || (st.power_out < st.power_drain + power_margin);

    // --- Building Lane (NavalWar: FAST 2nd CMIN + Fast GAROBO + Fast GAYARD + Fast GAAIRC -> beats Astra Dreadnoughts & Sol ROBOs!) ---
    if (!book.lane_used("building") && !st.lane_busy("building")) {
        if (need_power) {
            try_produce(st, book, "building", "GAPOWR");
        } else if (n_pile == 0) {
            try_produce(st, book, "building", "GAPILE");
        } else if (n_refn == 0) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_airc == 0) {
            // GAAIRC first -> BEAG scout immediately lifts shroud on shoreline water & enemy island!
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_yard == 0) {
            try_produce(st, book, "building", "GAYARD");
        } else if (n_weap == 0) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_robo_ctrl == 0) {
            // Robot Control Center (600 cr!) -> ROBO timing rush kills enemy TechLab/Shipyard/Dreadnoughts!
            try_produce(st, book, "building", "GAROBO");
        } else if (n_tech == 0) {
            // Battle Lab -> Carriers + Dolphins + SpySat + Ore Purifier!
            try_produce(st, book, "building", "GATECH");
        } else if (n_refn < 2 && st.credits >= 1400) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_airc < 2 && st.count_unit("BEAG") >= 3 && st.credits >= 1000) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_orep == 0 && st.credits >= 1800) {
            try_produce(st, book, "building", "GAOREP");
        } else if (n_yard < 2 && st.credits >= 1600) {
            try_produce(st, book, "building", "GAYARD");
        } else if (n_airc < 3 && st.count_unit("BEAG") >= 7 && st.credits >= 1400) {
            try_produce(st, book, "building", "GAAIRC");
        }
    }

    // --- Defense Lane (GASPYSAT first after GATECH -> full map reveal!) ---
    if (!book.lane_used("defense") && !st.lane_busy("defense")) {
        const int n_nasam = st.count_bld("NASAM");
        const int n_pill = st.count_bld("GAPILL");
        const int n_prism = st.count_bld("ATESLA");
        if (n_spysat == 0 && n_tech > 0 && st.credits >= 1200) {
            try_produce(st, book, "defense", "GASPYSAT");
        } else if (st.enemy_has_air && n_nasam < 2 && st.credits >= 1100) {
            try_produce(st, book, "defense", "NASAM");
        } else if (base_under_attack(st) && n_pill < 1 && st.credits >= 600) {
            try_produce(st, book, "defense", "GAPILL");
        } else if (n_tech > 0 && n_prism < 2 && st.power_out >= st.power_drain + 140 && st.credits >= 2600) {
            try_produce(st, book, "defense", "ATESLA");
        }
    }

    // --- Aircraft Lane: Korea Black Eagles! (Build 1st BEAG ASAP to scout & snipe, wait for GAYARD+GAWEAP before 2nd-4th so fleet & ROBO don't stall!) ---
    if (!book.lane_used("aircraft") && !st.lane_busy("aircraft") && n_airc > 0) {
        int max_beag = std::min(12, n_airc * 4);
        int n_beag = st.count_unit("BEAG");
        bool ready_for_more = (n_beag == 0) || (n_weap > 0 && st.credits >= 1000) || (st.credits >= 2200);
        if (n_beag < max_beag && ready_for_more && st.credits >= 900) {
            try_produce(st, book, "aircraft", "BEAG");
        }
    }

    // --- Infantry Lane: 2 Engineers for our 2 island oils, then swimming Tanya + SEALs! ---
    if (!book.lane_used("infantry") && !st.lane_busy("infantry") && n_pile > 0) {
        const int n_eng = st.count_unit("ENGINEER");
        const int n_ggi = st.count_unit("GGI");
        const int n_tany = st.count_unit("TANY");
        const int n_ghost = st.count_unit("GHOST");

        if (st.oil_derricks_owned + n_eng < 2 && st.frame < 5000 && st.initial_oil_engineers_built < 3) {
            if (try_produce(st, book, "infantry", "ENGINEER")) {
                st.initial_oil_engineers_built += 1;
            }
        } else if (n_tany == 0 && st.can_produce_type("TANY") && st.credits >= 1500) {
            try_produce(st, book, "infantry", "TANY");
        } else if (n_ghost < 2 && st.can_produce_type("GHOST") && n_tech > 0 && st.credits >= 1500) {
            // Swimming SEALs C4 enemy ships/subs/buildings!
            try_produce(st, book, "infantry", "GHOST");
        } else if (n_ggi < 2 && base_under_attack(st) && st.credits >= 700) {
            try_produce(st, book, "infantry", "GGI");
        }
    }

    // --- Naval Lane (NavalWar: DEST + CARRIERS + DLPH — never stall!) ---
    if (!book.lane_used("naval") && !st.lane_busy("naval") && n_yard > 0) {
        const int n_dest = st.count_unit("DEST");
        const int n_dlph = st.count_unit("DLPH");
        const int n_carr = st.count_unit("CARRIER");
        const int n_aegis = st.count_unit("AEGIS");

        if (st.enemy_has_air && n_aegis < 2 && st.can_produce_type("AEGIS") && st.credits >= 1200) {
            try_produce(st, book, "naval", "AEGIS");
        } else if (st.can_produce_type("CARRIER") && n_carr < 5 && (n_dest >= 2 || n_carr < 2)) {
            try_produce(st, book, "naval", "CARRIER");
        } else if ((st.enemy_has_subs || st.enemy_faction == "yuri" || st.enemy_faction == "soviet") &&
                   n_dlph < 5 && st.can_produce_type("DLPH") && n_dest >= 2) {
            try_produce(st, book, "naval", "DLPH");
        } else if (n_dest < 6) {
            try_produce(st, book, "naval", "DEST");
        } else if (st.can_produce_type("CARRIER") && n_carr < 8 && st.credits >= 1400) {
            try_produce(st, book, "naval", "CARRIER");
        } else if (st.credits >= 1200) {
            try_produce(st, book, "naval", "DEST");
        }
    }

    // --- Vehicle Lane: 2-3 CMINs + ROBO Hover Tank Swarm! ---
    if (!book.lane_used("vehicle") && !st.lane_busy("vehicle") && n_weap > 0) {
        const int n_cmin = st.count_unit("CMIN");
        const int n_robo = st.count_unit("ROBO");
        const int n_fv = st.count_unit("FV");

        if (n_refn > 0 && n_cmin < 3 && (n_robo >= 4 || n_cmin < 2) && !base_under_attack(st)) {
            // Build 4 ROBOs quickly for early timing raid, then top up 3rd CMIN!
            try_produce(st, book, "vehicle", "CMIN");
        } else if (st.can_produce_type("ROBO") && (n_robo < 12 || st.credits >= 1200)) {
            try_produce(st, book, "vehicle", "ROBO");
        } else if (st.enemy_has_air && n_fv < 2 && st.credits >= 1000) {
            try_produce(st, book, "vehicle", "FV");
        }
    }
}

// ===========================================================================
// MODE D: MEGA WEALTH (XMP10S4.MAP - NO MINING!, 10k start + 8 CAOILD!)
// ALREADY 72.9% WINRATE IN HALF 1 (2 WINS VS ASTRA)! NOW PUSH TO 95%+!
// Improvements:
//   - Faster oil grab: LCRF + 5-6 Engineers ASAP (+5000-6000 instant cash!)
//   - Immediate Rocketeer + SEAL/Destroyer harassment to sink enemy SAPC/LCRF carrying engineers!
//   - 2-3 Airfields (8-12 Black Eagles) + Battle Lab + SpySat + Carriers + Weather Storm -> 0 draws!
// ===========================================================================
void macro_megawealth(BotState& st, OrderBook& book) {
    const int n_powr = st.count_bld("GAPOWR");
    const int n_pile = st.count_bld("GAPILE");
    const int n_airc = st.count_bld("GAAIRC");
    const int n_yard = st.count_bld("GAYARD");
    const int n_weap = st.count_bld("GAWEAP");
    const int n_robo_ctrl = st.count_bld("GAROBO");
    const int n_tech = st.count_bld("GATECH");
    const int n_spysat = st.count_bld("GASPYSAT");
    const int n_weat = st.count_bld("GAWEAT");

    const int power_margin = (n_robo_ctrl > 0 || n_spysat > 0 || n_weat > 0) ? 80 : 30;
    const bool need_power = (n_powr == 0) || (st.power_out < st.power_drain + power_margin);

    // --- Building Lane (MegaWealth: Power -> Pile -> Airfield -> Shipyard -> 2nd Airfield -> Weap -> Tech!) ---
    if (!book.lane_used("building") && !st.lane_busy("building")) {
        if (need_power) {
            try_produce(st, book, "building", "GAPOWR");
        } else if (n_pile == 0) {
            try_produce(st, book, "building", "GAPILE");
        } else if (n_airc == 0) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_yard == 0) {
            try_produce(st, book, "building", "GAYARD");
        } else if (n_airc < 2 && st.oil_derricks_owned >= 2 && st.count_unit("BEAG") >= 3 && st.credits >= 1200) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_weap == 0 && st.oil_derricks_owned >= 3 && st.credits >= 2200) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_tech == 0 && n_weap > 0 && st.credits >= 2000) {
            try_produce(st, book, "building", "GATECH");
        } else if (n_airc < 3 && n_tech > 0 && st.count_unit("BEAG") >= 7 && st.credits >= 1500) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_robo_ctrl == 0 && n_weap > 0 && n_tech > 0 && st.credits >= 1200) {
            try_produce(st, book, "building", "GAROBO");
        }
    }

    // --- Defense Lane (Anti-Kirov NASAM vs Astra, plus SpySat & Weather Storm!) ---
    if (!book.lane_used("defense") && !st.lane_busy("defense")) {
        const int n_nasam = st.count_bld("NASAM");
        const int n_pill = st.count_bld("GAPILL");
        if (n_spysat == 0 && n_tech > 0 && st.credits >= 1400) {
            try_produce(st, book, "defense", "GASPYSAT");
        } else if (n_weat == 0 && n_tech > 0 && st.credits >= 4200 && st.power_out >= st.power_drain + 200) {
            try_produce(st, book, "defense", "GAWEAT");
        } else if (st.enemy_has_air && n_nasam < 2 && st.credits >= 1100) {
            try_produce(st, book, "defense", "NASAM");
        } else if (base_under_attack(st) && n_pill < 1 && st.credits >= 700) {
            try_produce(st, book, "defense", "GAPILL");
        }
    }

    // --- Naval Lane: 1 LCRF IMMEDIATELY for oil grab, then DEST + CARRIERS! ---
    if (!book.lane_used("naval") && !st.lane_busy("naval") && n_yard > 0) {
        const int n_lcrf = st.count_unit("LCRF");
        const int n_dest = st.count_unit("DEST");
        const int n_dlph = st.count_unit("DLPH");
        const int n_carr = st.count_unit("CARRIER");
        const int n_aegis = st.count_unit("AEGIS");

        if (n_lcrf == 0 && st.oil_derricks_owned < 6 && st.frame < 24000 && st.credits >= 900) {
            try_produce(st, book, "naval", "LCRF");
        } else if (st.enemy_has_air && n_aegis < 2 && st.can_produce_type("AEGIS") && st.credits >= 1200) {
            // Aegis shreds Astra's Kirovs (ZEP) in 3 seconds!
            try_produce(st, book, "naval", "AEGIS");
        } else if (st.can_produce_type("CARRIER") && n_carr < 4 && st.credits >= 1800) {
            try_produce(st, book, "naval", "CARRIER");
        } else if (st.enemy_has_subs && st.can_produce_type("DLPH") && n_dlph < 4 && st.credits >= 1000) {
            try_produce(st, book, "naval", "DLPH");
        } else if (n_dest < 3 && (st.oil_derricks_owned >= 1 || st.credits >= 2200) && st.credits >= 1100) {
            try_produce(st, book, "naval", "DEST");
        }
    }

    // --- Aircraft Lane (MegaWealth: ONLY build BEAGs after LCRF + 3 Engineers are launched or oils captured!) ---
    if (!book.lane_used("aircraft") && !st.lane_busy("aircraft") && n_airc > 0) {
        int max_beag = std::min(12, n_airc * 4);
        bool oil_op_launched = (st.oil_derricks_owned >= 1) ||
                               (st.count_unit("LCRF") > 0 && st.initial_oil_engineers_built >= 3 && st.credits >= 1000);
        // Never spend 2400 on BEAGs before LCRF + 3 Engineers are queued!
        if (oil_op_launched && st.count_unit("BEAG") < max_beag && st.credits >= 900) {
            try_produce(st, book, "aircraft", "BEAG");
        }
    }

    // --- Infantry Lane (MegaWealth: 1 Rocketeer FIRST -> 4 Engineers ASAP -> Anti-Kirov Rocketeers -> Tanya!) ---
    if (!book.lane_used("infantry") && !st.lane_busy("infantry") && n_pile > 0) {
        const int n_jj = st.count_unit("JUMPJET");
        const int n_eng = st.count_unit("ENGINEER");
        const int n_tany = st.count_unit("TANY");
        const int n_ggi = st.count_unit("GGI");

        if (n_jj == 0 && st.can_produce_type("JUMPJET") && st.credits >= 600) {
            try_produce(st, book, "infantry", "JUMPJET");
        } else if (n_yard > 0 && st.oil_derricks_owned < 6 && n_eng < 4 &&
                   st.initial_oil_engineers_built < 9 && st.frame < 18000 && st.credits >= 500) {
            if (try_produce(st, book, "infantry", "ENGINEER")) {
                st.initial_oil_engineers_built += 1;
            }
        } else if (st.enemy_has_air && n_jj < 6 && st.can_produce_type("JUMPJET") && st.credits >= 600 && st.oil_derricks_owned >= 1) {
            // Rocketeers counter Astra's Kirovs fast & cheap!
            try_produce(st, book, "infantry", "JUMPJET");
        } else if (n_tany == 0 && st.can_produce_type("TANY") && st.credits >= 1800) {
            try_produce(st, book, "infantry", "TANY");
        } else if (st.can_produce_type("JUMPJET") && n_jj < 8 && st.oil_derricks_owned >= 1 && st.credits >= 1000) {
            try_produce(st, book, "infantry", "JUMPJET");
        } else if (n_ggi < 2 && base_under_attack(st) && st.credits >= 600) {
            try_produce(st, book, "infantry", "GGI");
        }
    }

    // --- Vehicle Lane: Amphibious ROBO once tech is up ---
    if (!book.lane_used("vehicle") && !st.lane_busy("vehicle") && n_weap > 0) {
        if (n_tech > 0 && st.can_produce_type("ROBO") && st.credits >= 1000) {
            try_produce(st, book, "vehicle", "ROBO");
        } else if (st.enemy_has_air && st.count_unit("FV") < 2 && st.credits >= 1000) {
            try_produce(st, book, "vehicle", "FV");
        }
    }
}

} // namespace

void run_macro(BotState& st, OrderBook& book, const Value& view, const MatchCache& /*cache*/) {
    handle_mcv_and_repairs(st, book);
    try_cancel_starved_queues(st, book);
    try_resume_paused(st, book);
    handle_placements(st, book);
    handle_superweapons(st, book, view);

    switch (st.mode) {
        case GameMode::Meatgrind:
            macro_meatgrind(st, book);
            break;
        case GameMode::NavalWar:
            macro_navalwar(st, book);
            break;
        case GameMode::MegaWealth:
            macro_megawealth(st, book);
            break;
        case GameMode::Battle:
        case GameMode::Unknown:
        default:
            macro_battle(st, book);
            break;
    }
}

} // namespace kb
