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
    // Look up actual category from st.act_produce (in RA2, GASPYSAT / GAWEAT / GACSPH are BuildCat=Combat -> "defense"!)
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

            // Prevent trapping CMINs in tight alleys: penalize placing buildings right next to GAREFN!
            if (a.type != "GAREFN" && a.type != "GAYARD") {
                for (const auto& b : st.buildings) {
                    if (b.type == "GAREFN") {
                        double dr = dist(a.x, a.y, b.x, b.y);
                        if (dr < 5.5) score -= (5.5 - dr) * 20.0;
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
                score -= d_enemy * 2.8;
                if (d_home > 16.0) score -= (d_home - 16.0) * 6.0;
                double min_def = 999.0;
                for (const auto& b : st.buildings) {
                    if (b.type == "GAPILL" || b.type == "ATESLA") {
                        min_def = std::min(min_def, dist(a.x, a.y, b.x, b.y));
                    }
                }
                if (min_def < 5.0) score -= (5.0 - min_def) * 15.0;
            } else if (a.type == "NASAM") {
                score -= d_home * 1.0;
                double min_aa = 999.0;
                for (const auto& b : st.buildings) {
                    if (b.type == "NASAM") min_aa = std::min(min_aa, dist(a.x, a.y, b.x, b.y));
                }
                if (min_aa < 8.0) score -= (8.0 - min_aa) * 12.0;
            } else if (a.type == "GAPILE" || a.type == "GAWEAP") {
                score -= d_enemy * 0.8 + d_home * 0.6;
            } else {
                score += d_enemy * 1.2 - d_home * 1.4;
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
    // 1. Deploy AMCV (only once every 64 frames so we don't cancel our own deploy animation!)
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

    // 2. If we have an AMCV, no ConYard, and no deploy offered, nudge it to flat ground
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

    // 3. Repair damaged buildings when we have funds (skip if broke!)
    if (st.credits >= 300 && !st.act_repair.empty()) {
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
                if (is_conyard(t)) return 700;
                if (is_superweapon_building(t)) return 800;
                if (is_tech_lab(t) || t == "NACLON") return 500;
                if (is_war_factory(t) || is_shipyard(t) || is_radar(t)) return 440;
                if (is_refinery(t) || t == "CAOILD") return 380;
                if (is_power(t)) return 320;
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
                    book.push_raw(ra_arena::request::superweapon(st.tick, sw_type, best.x, best.y),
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

// Check if another higher-priority lane is already consuming money when credits are tight
int active_lanes_count(const BotState& st) {
    int n = 0;
    for (const auto& p : st.production) {
        if (p.state == "building" || p.state == "paused") ++n;
    }
    return n;
}

// ===========================================================================
// MODE A: BATTLE (XMP32S8.MAP - Full tech, land map, rich ore)
// STRATEGY:
//   - Fast eco + army foundation: Power -> Ref -> Pile -> Weap -> 4 Grizzlies + Ref2!
//   - Never start 2nd Refinery until we have >= 4 tanks (or 3200 cash), so our tank production NEVER pauses!
//   - Fast Airfield + 4 Black Eagles + Battle Lab + Ore Purifier + SpySat -> Mirage + Prism Tank Deathball!
//   - Cancel paused non-essential building if credits < 100 and War Factory is under attack!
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

    // --- Building Lane (Power -> Pile -> Ref -> Weap -> Air -> Ref2 -> Tech -> OrePurifier -> Weap2!) ---
    if (!book.lane_used("building") && !st.lane_busy("building")) {
        if (need_power) {
            try_produce(st, book, "building", "GAPOWR");
        } else if (n_pile == 0) {
            // Barracks BEFORE Refinery! Only 500 credits, builds fast, immediately starts training E1/Pillbox defense!
            try_produce(st, book, "building", "GAPILE");
        } else if (n_refn == 0) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_weap == 0) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_refn < 2 && (total_combat_veh >= 3 || st.credits >= 2500) && !base_under_attack(st)) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_airc == 0 && (total_combat_veh >= 3 || st.credits >= 1600) && !base_under_attack(st)) {
            // Korea Airfield -> Black Eagles + Tech unlock!
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_tech == 0 && n_airc > 0 && n_cmin >= 2 && (total_combat_veh >= 4 || st.credits >= 2000)) {
            // Fast Battle Lab -> Mirage Tanks + Prism Tanks win Battle!
            try_produce(st, book, "building", "GATECH");
        } else if (n_orep == 0 && n_tech > 0 && st.credits >= 2000) {
            try_produce(st, book, "building", "GAOREP");
        } else if (n_weap < 2 && n_cmin >= 3 && st.credits >= 2000) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_refn < 3 && st.frame > 7500 && st.credits >= 2000) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_airc < 2 && n_tech > 0 && st.count_unit("BEAG") >= 3 && st.credits >= 1600) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (st.enemy_has_yuri_mc && n_robo_ctrl == 0 && st.credits >= 1400) {
            try_produce(st, book, "building", "GAROBO");
        } else if (n_airc < 3 && st.count_unit("BEAG") >= 7 && st.credits >= 3200) {
            try_produce(st, book, "building", "GAAIRC");
        }
    }

    // --- Defense Lane (1 early Pillbox right after GAPILE stops infantry/dog/engineer rushes!) ---
    if (!book.lane_used("defense") && !st.lane_busy("defense")) {
        const int n_pill = st.count_bld("GAPILL");
        const int n_nasam = st.count_bld("NASAM");
        const int n_prism = st.count_bld("ATESLA");
        if (n_spysat == 0 && n_tech > 0 && st.credits >= 1400) {
            try_produce(st, book, "defense", "GASPYSAT");
        } else if (n_weat == 0 && n_tech > 0 && st.frame > 10000 && st.credits >= 4000 && st.power_out >= st.power_drain + 200) {
            try_produce(st, book, "defense", "GAWEAT");
        } else if (n_pill < 1 && n_pile > 0 && st.credits >= 600) {
            // Instant 1st Pillbox kills all early infantry & engineer rushes!
            try_produce(st, book, "defense", "GAPILL");
        } else if (n_pill < 2 && base_under_attack(st) && st.credits >= 600) {
            try_produce(st, book, "defense", "GAPILL");
        } else if ((st.enemy_has_air && n_nasam < 3 && st.credits >= 1100) ||
                   (n_tech > 0 && n_nasam < 1 && st.credits >= 2200)) {
            try_produce(st, book, "defense", "NASAM");
        } else if (n_tech > 0 && n_prism < 3 && st.power_out >= st.power_drain + 120 &&
                   (base_under_attack(st) || st.credits >= 2400)) {
            try_produce(st, book, "defense", "ATESLA");
        }
    }

    // --- Vehicle Lane (HIGHEST PRIORITY: Nonstop tanks! Never starve early tanks for extra CMIN!) ---
    if (!book.lane_used("vehicle") && !st.lane_busy("vehicle") && n_weap > 0) {
        const int desired_cmin = std::min(5, std::max(3, n_refn * 2));

        // Build 3 Grizzlies FIRST (beats rushes!), then get 2nd/3rd/4th CMIN!
        if (n_refn > 0 && n_cmin < desired_cmin &&
            (n_cmin == 0 || (total_combat_veh >= 3 && !base_under_attack(st) && st.credits >= 1000))) {
            try_produce(st, book, "vehicle", "CMIN");
        } else if (st.can_produce_type("MGTK") || st.can_produce_type("SREF")) {
            int want_fv = st.enemy_has_air ? std::max(4, total_combat_veh / 4) : std::max(2, total_combat_veh / 6);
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
            int want_fv = st.enemy_has_air ? std::max(3, total_combat_veh / 3) : std::max(1, total_combat_veh / 6);
            if (n_fv < want_fv && (n_mtnk >= 5 || st.enemy_has_air)) {
                try_produce(st, book, "vehicle", "FV");
            } else {
                try_produce(st, book, "vehicle", "MTNK");
            }
        }
    }

    // --- Aircraft Lane: Korea Black Eagles! (Build once we have cash & tanks!) ---
    if (!book.lane_used("aircraft") && !st.lane_busy("aircraft") && n_airc > 0) {
        int max_beag = std::min(12, n_airc * 4);
        if (st.count_unit("BEAG") < max_beag && st.credits >= 1400 && total_combat_veh >= 5) {
            try_produce(st, book, "aircraft", "BEAG");
        }
    }

    // --- Infantry Lane (4 early E1s shred Conscript/Flak/Engineer rushes!) ---
    if (!book.lane_used("infantry") && !st.lane_busy("infantry") && n_pile > 0) {
        const int n_dog = st.count_unit("ADOG");
        const int n_e1 = st.count_unit("E1");
        const int n_ggi = st.count_unit("GGI");
        const int n_tany = st.count_unit("TANY");
        const int n_jj = st.count_unit("JUMPJET");

        if (n_dog < 1 && st.frame < 2000 && !st.enemy_base_confirmed) {
            try_produce(st, book, "infantry", "ADOG");
        } else if (n_e1 < 4 && (st.frame < 3000 || base_under_attack(st)) && st.credits >= 400) {
            try_produce(st, book, "infantry", "E1");
        } else if (n_ggi < 3 && base_under_attack(st) && st.credits >= 900) {
            try_produce(st, book, "infantry", "GGI");
        } else if (n_tany == 0 && st.can_produce_type("TANY") && st.credits >= 2500) {
            try_produce(st, book, "infantry", "TANY");
        } else if (st.can_produce_type("JUMPJET") && n_jj < 4 && st.credits >= 2800) {
            try_produce(st, book, "infantry", "JUMPJET");
        }
    }
}

// ===========================================================================
// MODE B: MEATGRIND (TOUROFEGYPT.MAP - Close spawn d=26.9, NO tech labs!)
// STRATEGY:
//   - Fast Power -> Ref -> Pile -> Weap -> PUMP 5 GRIZZLIES FIRST!
//   - Do NOT waste 2000 on 2nd Refinery while enemy Rhinos arrive at step 270!
//   - Out-tank the early rush with 5 Grizzlies + 2nd CMIN -> THEN expand to
//     2nd Refinery + Airfields (8 Korea Black Eagles!) + 2nd War Factory!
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

    // --- Building Lane (Power -> Pile -> Ref -> Weap! Instant Pillbox + GIs crush close-spawn rushes!) ---
    if (!book.lane_used("building") && !st.lane_busy("building")) {
        if (need_power) {
            try_produce(st, book, "building", "GAPOWR");
        } else if (n_pile == 0) {
            // Barracks FIRST on Meatgrind! Builds in 20 steps, unlocks instant Pillbox + GI defense!
            try_produce(st, book, "building", "GAPILE");
        } else if (n_refn == 0) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_weap == 0) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_airc == 0 && (total_combat >= 3 || st.credits >= 1600) && !base_under_attack(st)) {
            // Korea Airfield -> UNLEASH BLACK EAGLES in Meatgrind (no other country has bombers!)
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_refn < 2 && (total_combat >= 4 || st.credits >= 2200) && !base_under_attack(st)) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_weap < 2 && n_cmin >= 3 && st.credits >= 2000) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_airc < 2 && n_cmin >= 2 && st.count_unit("BEAG") >= 3 && st.credits >= 1500) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_refn < 3 && st.frame > 7500 && st.credits >= 2200) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_airc < 3 && st.count_unit("BEAG") >= 7 && st.credits >= 3000) {
            try_produce(st, book, "building", "GAAIRC");
        }
    }

    // --- Defense Lane (IMMEDIATE Pillbox right after GAPILE stops Conscripts/Engineers/Flak rushes cold!) ---
    if (!book.lane_used("defense") && !st.lane_busy("defense")) {
        const int n_pill = st.count_bld("GAPILL");
        const int n_nasam = st.count_bld("NASAM");
        if (n_pill < 1 && n_pile > 0 && st.credits >= 600) {
            try_produce(st, book, "defense", "GAPILL");
        } else if (n_pill < 2 && base_under_attack(st) && st.credits >= 600) {
            try_produce(st, book, "defense", "GAPILL");
        } else if (st.enemy_has_air && n_nasam < 2 && st.credits >= 1200) {
            try_produce(st, book, "defense", "NASAM");
        }
    }

    // --- Vehicle Lane (ABSOLUTE PRIORITY: nonstop Grizzly Tanks + CMINs!) ---
    if (!book.lane_used("vehicle") && !st.lane_busy("vehicle") && n_weap > 0) {
        const int desired_cmin = std::min(4, std::max(3, n_refn * 2));

        if (n_refn > 0 && n_cmin < desired_cmin &&
            (n_cmin == 0 || (total_combat >= 3 && !base_under_attack(st) && st.credits >= 1100))) {
            try_produce(st, book, "vehicle", "CMIN");
        } else {
            int want_fv = (st.enemy_has_air || st.enemy_has_deso)
                              ? std::max(3, total_combat / 3)
                              : std::max(1, total_combat / 6);
            if (n_fv < want_fv && n_mtnk >= 4) {
                try_produce(st, book, "vehicle", "FV");
            } else {
                try_produce(st, book, "vehicle", "MTNK");
            }
        }
    }

    // --- Aircraft Lane: Korea Black Eagles! (Snipe enemy Rhinos, War Factory, ConYard!) ---
    if (!book.lane_used("aircraft") && !st.lane_busy("aircraft") && n_airc > 0) {
        int max_beag = std::min(12, n_airc * 4);
        if (st.count_unit("BEAG") < max_beag && st.credits >= 1100) {
            try_produce(st, book, "aircraft", "BEAG");
        }
    }

    // --- Infantry Lane (Fast 4 E1 + 3 GGI defend early rush!) ---
    if (!book.lane_used("infantry") && !st.lane_busy("infantry") && n_pile > 0) {
        const int n_dog = st.count_unit("ADOG");
        const int n_e1 = st.count_unit("E1");
        const int n_ggi = st.count_unit("GGI");

        if (n_dog < 1 && st.frame < 1500 && !st.enemy_base_confirmed) {
            try_produce(st, book, "infantry", "ADOG");
        } else if (n_e1 < 4 && (st.frame < 3000 || base_under_attack(st)) && st.credits >= 400) {
            try_produce(st, book, "infantry", "E1");
        } else if (n_ggi < 3 && (base_under_attack(st) || st.credits >= 1500)) {
            try_produce(st, book, "infantry", "GGI");
        }
    }
}

// ===========================================================================
// MODE C: NAVAL WAR (XTsunami.MAP - 4 islands, 2 CAOILD on OWN island!,
//                    NO main tanks/ORCA/DISK/ZEP, KOREA BEAG + CARRIER + ROBO!)
// STRATEGY: Capture BOTH island oils ASAP (+2000 cash + 40/100f) ->
//           2 Refineries + 3 CMINs -> Battle Lab + SpySat + Ore Purifier ->
//           8-12 Korea Black Eagles + 4 Carriers + Destroyers/Dolphins + ROBO swarm!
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

    // --- Building Lane (Eco + Air + Naval + SpySat + Multi-Airfields!) ---
    if (!book.lane_used("building") && !st.lane_busy("building")) {
        if (need_power) {
            try_produce(st, book, "building", "GAPOWR");
        } else if (n_pile == 0) {
            try_produce(st, book, "building", "GAPILE");
        } else if (n_refn == 0) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_airc == 0) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_yard == 0) {
            try_produce(st, book, "building", "GAYARD");
        } else if (n_weap == 0) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_tech == 0) {
            // Tech lab BEFORE ROBO so we unlock CARRIER + DLPH + GASPYSAT + GAOREP immediately!
            try_produce(st, book, "building", "GATECH");
        } else if (n_airc < 2 && st.count_unit("BEAG") >= 3 && st.credits >= 1200) {
            // 2nd Airfield once 1st airfield is nearly full!
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_orep == 0 && n_tech > 0 && st.credits >= 2200) {
            try_produce(st, book, "building", "GAOREP");
        } else if (n_robo_ctrl == 0 && st.count_unit("CARRIER") >= 2 && st.credits >= 1000) {
            try_produce(st, book, "building", "GAROBO");
        } else if (n_airc < 3 && st.count_unit("BEAG") >= 7 && st.credits >= 1600) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_refn < 2 && st.credits >= 2000) {
            try_produce(st, book, "building", "GAREFN");
        } else if (n_yard < 2 && st.credits >= 2200) {
            try_produce(st, book, "building", "GAYARD");
        }
    }

    // --- Defense Lane (GASPYSAT is in defense lane!) ---
    if (!book.lane_used("defense") && !st.lane_busy("defense")) {
        const int n_nasam = st.count_bld("NASAM");
        const int n_pill = st.count_bld("GAPILL");
        const int n_prism = st.count_bld("ATESLA");
        if (n_spysat == 0 && n_tech > 0 && st.credits >= 1400) {
            // Permanent full-map reveal -> Black Eagles & Carriers see every island immediately!
            try_produce(st, book, "defense", "GASPYSAT");
        } else if (st.enemy_has_air && n_nasam < 2 && st.credits >= 1200) {
            try_produce(st, book, "defense", "NASAM");
        } else if (base_under_attack(st) && n_pill < 1 && st.credits >= 700) {
            try_produce(st, book, "defense", "GAPILL");
        } else if (n_tech > 0 && n_prism < 2 && st.power_out >= st.power_drain + 140 && st.credits >= 2800) {
            try_produce(st, book, "defense", "ATESLA");
        }
    }

    // --- Aircraft Lane: TOP PRIORITY 8-12 KOREA BLACK EAGLES! ---
    if (!book.lane_used("aircraft") && !st.lane_busy("aircraft") && n_airc > 0) {
        int max_beag = std::min(12, n_airc * 4);
        if (st.count_unit("BEAG") < max_beag && st.credits >= 1100) {
            try_produce(st, book, "aircraft", "BEAG");
        }
    }

    // --- Infantry Lane: 2 Engineers for island oils, then Tanya ---
    if (!book.lane_used("infantry") && !st.lane_busy("infantry") && n_pile > 0) {
        const int n_eng = st.count_unit("ENGINEER");
        const int n_ggi = st.count_unit("GGI");
        const int n_tany = st.count_unit("TANY");

        if (st.oil_derricks_owned + n_eng < 2 && st.frame < 5000 && st.initial_oil_engineers_built < 3) {
            if (try_produce(st, book, "infantry", "ENGINEER")) {
                st.initial_oil_engineers_built += 1;
            }
        } else if (n_tany == 0 && st.can_produce_type("TANY") && st.credits >= 2000) {
            try_produce(st, book, "infantry", "TANY");
        } else if (n_ggi < 2 && base_under_attack(st) && st.credits >= 800) {
            try_produce(st, book, "infantry", "GGI");
        }
    }

    // --- Naval Lane: Destroyers + AIRCRAFT CARRIERS (CARRIER IS KING OF NAVALWAR!) ---
    if (!book.lane_used("naval") && !st.lane_busy("naval") && n_yard > 0) {
        const int n_dest = st.count_unit("DEST");
        const int n_dlph = st.count_unit("DLPH");
        const int n_carr = st.count_unit("CARRIER");
        const int n_aegis = st.count_unit("AEGIS");

        if (st.enemy_has_air && n_aegis < 2 && st.can_produce_type("AEGIS") && st.credits >= 1400) {
            try_produce(st, book, "naval", "AEGIS");
        } else if (st.can_produce_type("CARRIER") && n_carr < 6) {
            // ALWAYS build Carriers as soon as GATECH finishes (don't gate on credits >= 1600 — RA2 deducts gradually!)
            try_produce(st, book, "naval", "CARRIER");
        } else if (n_dest < 3) {
            try_produce(st, book, "naval", "DEST");
        } else if ((st.enemy_has_subs || st.enemy_faction == "yuri") &&
                   n_dlph < 4 && st.can_produce_type("DLPH")) {
            try_produce(st, book, "naval", "DLPH");
        } else if (n_dest < 5 && st.credits >= 1200) {
            try_produce(st, book, "naval", "DEST");
        }
    }

    // --- Vehicle Lane: 3 CMINs first for rich economy, then ROBO Hover Swarm (ONLY after 2 Carriers or rich!) ---
    if (!book.lane_used("vehicle") && !st.lane_busy("vehicle") && n_weap > 0) {
        const int n_cmin = st.count_unit("CMIN");
        const int n_fv = st.count_unit("FV");
        const int n_carr = st.count_unit("CARRIER");

        if (n_refn > 0 && n_cmin < 3 && !base_under_attack(st)) {
            try_produce(st, book, "vehicle", "CMIN");
        } else if (st.can_produce_type("ROBO") && (n_carr >= 2 || st.credits >= 1400)) {
            try_produce(st, book, "vehicle", "ROBO");
        } else if (st.enemy_has_air && n_fv < 2 && st.credits >= 1200) {
            try_produce(st, book, "vehicle", "FV");
        }
    }
}

// ===========================================================================
// MODE D: MEGA WEALTH (XMP10S4.MAP - NO MINING!, 10,000 fixed cash + 8 CAOILD
//                      on center/small islands across water, ALL tech legal!)
// STRATEGY:
//   1) Grab 4-6 central CAOILD with LCRF + Engineers (+4000-6000 instant cash + infinite income!)
//   2) Build 2-3 Airfields (8-12 Korea Black Eagles!) + Battle Lab + SpySat + Weather Storm + Carriers!
//   3) NEVER leak credits into trickling 1-by-1 ROBO suicide runs!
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

    // --- Building Lane (Oil Boom -> Multi-Airfield + BattleLab + Weather Storm!) ---
    if (!book.lane_used("building") && !st.lane_busy("building")) {
        if (need_power) {
            try_produce(st, book, "building", "GAPOWR");
        } else if (n_pile == 0) {
            try_produce(st, book, "building", "GAPILE");
        } else if (n_airc == 0) {
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_yard == 0) {
            try_produce(st, book, "building", "GAYARD");
        } else if (n_airc < 2 && st.oil_derricks_owned >= 2 && st.credits >= 1200) {
            // 2nd Airfield FIRST (8 Black Eagles!) — cheap 1000 and lethal!
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_weap == 0 && st.oil_derricks_owned >= 2 && st.credits >= 2000) {
            try_produce(st, book, "building", "GAWEAP");
        } else if (n_tech == 0 && n_weap > 0 && st.credits >= 2000) {
            try_produce(st, book, "building", "GATECH");
        } else if (n_airc < 3 && n_tech > 0 && st.credits >= 1500) {
            // 3rd Airfield -> 12 Black Eagles!
            try_produce(st, book, "building", "GAAIRC");
        } else if (n_robo_ctrl == 0 && n_weap > 0 && n_tech > 0 && st.credits >= 1500) {
            try_produce(st, book, "building", "GAROBO");
        }
    }

    // --- Defense Lane (GASPYSAT & GAWEAT are in defense lane!) ---
    if (!book.lane_used("defense") && !st.lane_busy("defense")) {
        const int n_nasam = st.count_bld("NASAM");
        const int n_pill = st.count_bld("GAPILL");
        if (n_spysat == 0 && n_tech > 0 && st.credits >= 1500) {
            try_produce(st, book, "defense", "GASPYSAT");
        } else if (n_weat == 0 && n_tech > 0 && st.credits >= 4500 && st.power_out >= st.power_drain + 200) {
            try_produce(st, book, "defense", "GAWEAT");
        } else if (st.enemy_has_air && n_nasam < 2 && st.credits >= 1600) {
            try_produce(st, book, "defense", "NASAM");
        } else if (base_under_attack(st) && n_pill < 1 && st.credits >= 1000) {
            try_produce(st, book, "defense", "GAPILL");
        }
    }

    // --- Aircraft Lane: Korea Black Eagles (OUR WIN CONDITION!) ---
    if (!book.lane_used("aircraft") && !st.lane_busy("aircraft") && n_airc > 0) {
        int max_beag = std::min(12, n_airc * 4);
        bool oil_op_started = (st.count_unit("LCRF") > 0 && (st.count_unit("ENGINEER") >= 2 || st.oil_derricks_owned >= 1));
        int min_cash = oil_op_started ? 1200 : 3200;
        if (st.count_unit("BEAG") < max_beag && st.credits >= min_cash) {
            try_produce(st, book, "aircraft", "BEAG");
        }
    }

    // --- Naval Lane: 1 LCRF first for oil grab, then Carriers & Destroyers! ---
    if (!book.lane_used("naval") && !st.lane_busy("naval") && n_yard > 0) {
        const int n_lcrf = st.count_unit("LCRF");
        const int n_dest = st.count_unit("DEST");
        const int n_dlph = st.count_unit("DLPH");
        const int n_carr = st.count_unit("CARRIER");

        if (n_lcrf == 0 && st.oil_derricks_owned < 6 && st.frame < 24000 && st.credits >= 900) {
            try_produce(st, book, "naval", "LCRF");
        } else if (st.can_produce_type("CARRIER") && n_carr < 4 && st.credits >= 2000) {
            // Carriers destroy enemy bases from range 20+!
            try_produce(st, book, "naval", "CARRIER");
        } else if (st.enemy_has_subs && st.can_produce_type("DLPH") && n_dlph < 4 && st.credits >= 1400) {
            try_produce(st, book, "naval", "DLPH");
        } else if (n_dest < 3 && st.oil_derricks_owned >= 2 && st.credits >= 1800) {
            try_produce(st, book, "naval", "DEST");
        }
    }

    // --- Infantry Lane: 1 Rocketeer scout -> 6 Engineers for ALL 6 central oils! -> Rocketeer raid squad ---
    if (!book.lane_used("infantry") && !st.lane_busy("infantry") && n_pile > 0) {
        const int n_jj = st.count_unit("JUMPJET");
        const int n_eng = st.count_unit("ENGINEER");
        const int n_tany = st.count_unit("TANY");
        const int n_ggi = st.count_unit("GGI");

        if (n_jj == 0 && st.can_produce_type("JUMPJET") && st.credits >= 600) {
            try_produce(st, book, "infantry", "JUMPJET");
        } else if (n_yard > 0 && st.oil_derricks_owned < 6 && n_eng < 3 &&
                   st.initial_oil_engineers_built < 8 && st.frame < 20000 && st.credits >= 500) {
            if (try_produce(st, book, "infantry", "ENGINEER")) {
                st.initial_oil_engineers_built += 1;
            }
        } else if (n_tany == 0 && st.can_produce_type("TANY") && st.credits >= 2200) {
            try_produce(st, book, "infantry", "TANY");
        } else if (st.can_produce_type("JUMPJET") && n_jj < 8 && st.oil_derricks_owned >= 3 && st.credits >= 1800) {
            try_produce(st, book, "infantry", "JUMPJET");
        } else if (n_ggi < 2 && base_under_attack(st) && st.credits >= 800) {
            try_produce(st, book, "infantry", "GGI");
        }
    }

    // --- Vehicle Lane: ONLY build ROBOs once GATECH + 2 Airfields are done (don't drain 600/unit before tech!) ---
    if (!book.lane_used("vehicle") && !st.lane_busy("vehicle") && n_weap > 0) {
        if (n_tech > 0 && n_airc >= 2 && st.can_produce_type("ROBO") && st.credits >= 1600) {
            try_produce(st, book, "vehicle", "ROBO");
        } else if (st.enemy_has_air && st.count_unit("FV") < 2 && st.credits >= 1600) {
            try_produce(st, book, "vehicle", "FV");
        }
    }
}

} // namespace

void run_macro(BotState& st, OrderBook& book, const Value& view, const MatchCache& /*cache*/) {
    (void)active_lanes_count;
    handle_mcv_and_repairs(st, book);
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
