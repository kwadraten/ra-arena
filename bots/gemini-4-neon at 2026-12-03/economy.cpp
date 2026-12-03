#include "economy.hpp"

#include <algorithm>
#include <cmath>
#include <limits>

namespace overmind {

static bool is_sellable_stolen_enemy_building(std::string_view t) {
    // Non-Yuri enemy base/production/superweapon buildings mind-controlled by Yuri Prime!
    // Never sell Yuri's own buildings, neutral tech buildings (CAOILD/CAAIRP/CAMACH), or defenses!
    if (t.size() < 4) return false;
    if (is_capturable_tech_neutral(t) || is_defense_building(t)) return false;
    if (t[0] == 'Y' && t[1] == 'A') return false;
    if (t == "NAPSIS" || t == "NACLON" || t == "NATBNK" || t == "GAFWLL") return false;
    return is_conyard(t) || is_war_factory(t) || is_refinery(t) || is_barracks(t) ||
           is_power_building(t) || is_tech_building(t) || is_superweapon_building(t) ||
           t == "GADEPT" || t == "NADEPT" || t == "GAROBO" || t == "GAYARD" || t == "NAYARD";
}

static int building_power_drain(std::string_view t) {
    if (t == "NACLON" || t == "YAPPET" || t == "YAGNTC") return 200;
    if (t == "YATECH" || t == "YAPSYT") return 100;
    if (t == "NAPSIS" || t == "YAGGUN" || t == "YAGRND") return 50;
    if (t == "YAWEAP") return 25;
    if (t == "YABRCK") return 10;
    return 0;
}

static bool is_heavy_structure(std::string_view t) {
    return t == "YATECH" || t == "YAPSYT" || t == "NACLON" || t == "YAPPET" || t == "YAGNTC";
}

int EconomyAI::projected_net_power(const WorldState& w) const {
    int net = w.power_output - w.power_drain;
    for (const auto& p : w.production) {
        if (p.category == "building" || p.category == "defense") {
            if (p.type == "YAPOWR") {
                // Only count power output after placed, never prematurely
            } else {
                net -= building_power_drain(p.type);
            }
        }
    }
    return net;
}

int EconomyAI::count_active_lanes(const WorldState& w) const {
    int n = 0;
    bool b = false, d = false, v = false, inf = false;
    for (const auto& p : w.production) {
        if (p.state == "ready") continue;
        if (p.category == "building" && !b) { b = true; ++n; }
        else if (p.category == "defense" && !d) { d = true; ++n; }
        else if (p.category == "vehicle" && !v) { v = true; ++n; }
        else if (p.category == "infantry" && !inf) { inf = true; ++n; }
    }
    return n;
}

int EconomyAI::max_concurrent_lanes(const WorldState& w) const {
    const int n_slaves = w.count_slaves();
    if (w.credits >= 2800 || (w.credits >= 800 && n_slaves >= 18)) return 4;
    if (w.credits >= 1200 || (w.credits >= 350 && n_slaves >= 13)) return 3;
    if (w.credits >= 350 || n_slaves >= 8) return 2;
    return 1;
}

void EconomyAI::step(const WorldState& w, OrderBook& book) {
    handle_mcv(w, book);
    handle_placements(w, book);
    handle_sell_stolen(w, book);
    handle_repairs(w, book);
    handle_cancel_starved(w, book);

    StepBudget budget;
    budget.active_lanes = count_active_lanes(w);
    budget.max_lanes = max_concurrent_lanes(w);
    budget.queued_harv = w.is_in_production("YAREFN") || w.is_in_production("SMIN");
    for (const auto& p : w.production) {
        if (p.state != "ready" && is_heavy_structure(p.type)) {
            budget.heavy_struct_busy = true;
            break;
        }
    }

    const int n_tanks = w.count_unit("LTNK") + w.count_unit("YTNK");
    const bool urgent_defense = w.home_crisis && (w.own_combat_power() < w.base_threat_power + 15);
    const bool need_first_psyt = (w.count_building("NAPSIS") > 0 && w.count_building("YAPSYT") == 0 &&
                                  w.count_harvesters_total() >= 2 && n_tanks >= 2 &&
                                  projected_net_power(w) >= 110);

    if (urgent_defense || need_first_psyt) {
        // Prioritize core power/refinery -> first Psychic Tower -> vehicles -> Yuri Clones!
        handle_building_production(w, book, budget);
        handle_defense_production(w, book, budget);
        handle_vehicle_production(w, book, budget);
        handle_infantry_production(w, book, budget);
    } else {
        handle_building_production(w, book, budget);
        handle_vehicle_production(w, book, budget);
        handle_infantry_production(w, book, budget);
        handle_defense_production(w, book, budget);
    }

    handle_slave_miners(w, book);
}

void EconomyAI::handle_sell_stolen(const WorldState& w, OrderBook& book) {
    if (w.buildings.size() < 2) return;
    auto it = w.actions_by_kind.find("sell");
    if (it == w.actions_by_kind.end()) return;

    // 1. Instantly sell mind-controlled enemy base/production/superweapon buildings!
    for (int idx : it->second) {
        const ActionInfo& a = w.actions[idx];
        auto bit = w.bld_idx.find(a.unit);
        if (bit == w.bld_idx.end()) continue;
        const BuildingInfo& b = w.buildings[bit->second];
        if (is_sellable_stolen_enemy_building(b.type)) {
            book.add_action(a);
        }
    }

    // 2. Last-resort anti-bankruptcy lifeline: if ALL miners AND slaves are dead and credits < 600,
    //    sell ONE expendable redundant building to fund an immediate new Slave Miner!
    if (w.tick > 350 && w.count_harvesters_total() == 0 && w.count_slaves() == 0 &&
        w.credits < 600 && w.buildings.size() >= 4 && (w.tick % 25 == 0)) {
        const int net_p = w.power_output - w.power_drain;
        for (int idx : it->second) {
            const ActionInfo& a = w.actions[idx];
            auto bit = w.bld_idx.find(a.unit);
            if (bit == w.bld_idx.end()) continue;
            const BuildingInfo& b = w.buildings[bit->second];
            bool expendable = (b.type == "YAPOWR" && w.count_building("YAPOWR") >= 3 && net_p >= 150) ||
                              (b.type == "YABRCK" && w.count_building("YABRCK") >= 2) ||
                              (b.type == "YAGGUN" && w.count_building("YAGGUN") >= 2) ||
                              (b.type == "YAPSYT" && w.count_building("YAPSYT") >= 2) ||
                              (b.type == "NACLON");
            if (expendable && book.add_action(a)) break;
        }
    }
}

void EconomyAI::handle_mcv(const WorldState& w, OrderBook& book) {
    bool have_cy = (w.count_building("YACNST") + w.count_building("GACNST") +
                    w.count_building("NACNST")) > 0;
    if (have_cy) return;

    const UnitInfo* mcv = nullptr;
    for (const auto& u : w.units) {
        if (is_mcv(u.type)) {
            mcv = &u;
            break;
        }
    }
    if (!mcv) return;

    if (const ActionInfo* dep = w.find_unit_action(mcv->id, "deploy")) {
        book.add_action(*dep);
        return;
    }

    for (const auto& u : w.units) {
        if (u.id == mcv->id || u.type == "SLAV" || book.unit_used(u.id)) continue;
        if (w.is_inside_friendly_war_factory(u)) continue;
        if (cheb(u.pos, mcv->pos) <= 4) {
            if (u.has_cap(kCapMarch)) {
                book.add_req_cell("march", u.id, w.rally);
            } else if (u.has_cap(kCapScatter)) {
                book.add_req_self("scatter", u.id);
            }
        }
    }

    if (w.tick - last_mcv_move_tick_ >= 3) {
        Pos best_flat{-1, -1};
        int best_d2 = std::numeric_limits<int>::max();
        for (int dy = -6; dy <= 6; ++dy) {
            for (int dx = -6; dx <= 6; ++dx) {
                if (dx == 0 && dy == 0) continue;
                int cx = mcv->pos.x + dx;
                int cy = mcv->pos.y + dy;
                if (!w.cell_visible_now(cx, cy)) continue;
                bool ok = true;
                for (int oy = -2; oy <= 2 && ok; ++oy) {
                    for (int ox = -2; ox <= 2; ++ox) {
                        int nx = cx + ox, ny = cy + oy;
                        if (w.cell_kind(nx, ny) != 0 ||
                            w.blocked_flags[ny * kMapSize + nx] != 0) {
                            ok = false;
                            break;
                        }
                    }
                }
                if (ok) {
                    int d2 = dx * dx + dy * dy;
                    if (d2 < best_d2 && d2 >= 2) {
                        best_d2 = d2;
                        best_flat = {cx, cy};
                    }
                }
            }
        }

        if (best_flat.valid() && mcv->has_cap(kCapMarch)) {
            if (book.add_req_cell("march", mcv->id, best_flat)) {
                last_mcv_move_tick_ = static_cast<int>(w.tick);
                return;
            }
        }

        auto it = w.actions_by_unit.find(mcv->id);
        if (it != w.actions_by_unit.end()) {
            std::vector<const ActionInfo*> moves;
            for (int idx : it->second) {
                if (w.actions[idx].kind == "move") moves.push_back(&w.actions[idx]);
            }
            if (!moves.empty()) {
                const ActionInfo* chosen = moves[mcv_move_idx_ % moves.size()];
                ++mcv_move_idx_;
                if (book.add_action(*chosen)) {
                    last_mcv_move_tick_ = static_cast<int>(w.tick);
                }
            }
        }
    }
}

double EconomyAI::score_placement(const WorldState& w, const ActionInfo& act) const {
    Pos p = act.pos;
    Pos home = w.home_pos.valid() ? w.home_pos : w.rally;
    Pos threat_dir = w.enemy_base_est.valid() ? w.enemy_base_est : w.rally;
    if (w.base_under_attack && w.base_threat_pos.valid()) {
        threat_dir = w.base_threat_pos;
    }

    double dx = static_cast<double>(threat_dir.x - home.x);
    double dy = static_cast<double>(threat_dir.y - home.y);
    double len = std::sqrt(dx * dx + dy * dy);
    if (len < 1.0) { dx = 1.0; dy = 0.0; len = 1.0; }
    dx /= len;
    dy /= len;

    double proj = (p.x - home.x) * dx + (p.y - home.y) * dy;
    double d_home = dist(p, home);
    double score = 0.0;
    const std::string& t = act.type;

    if (t != "YAGGUN" && t != "YAPSYT" && t != "NATBNK") {
        if (w.near_any_enemy(p, 15)) score -= 400.0;
    }

    // CRITICAL: NEVER place ANY building inside an existing YAWEAP's east/south-east exit corridor!
    // YAWEAP at (wx, wy) spawns vehicles at (wx+2, wy+1) and exits through (wx+2..wx+6, wy-1..wy+4).
    for (const auto& b : w.buildings) {
        if (b.type == "YAWEAP") {
            if (p.x >= b.pos.x - 1 && p.x <= b.pos.x + 7 &&
                p.y >= b.pos.y - 2 && p.y <= b.pos.y + 5) {
                score -= 1000.0;
            }
        }
    }

    if (t == "YAREFN") {
        if (d_home > 14.0) score -= (d_home - 14.0) * 14.0;
        double best_ore = 1e9;
        double best_gem = 1e9;
        for (const Pos& rp : w.resource_cells) {
            double d = dist(p, rp);
            int rf = w.res_flags[rp.y * kMapSize + rp.x];
            if ((rf & 2u) || (rf & 4u)) {
                if (d < best_gem) best_gem = d;
            }
            if (d < best_ore) best_ore = d;
        }
        if (best_gem < 1e8) score -= best_gem * 5.0;
        if (best_ore < 1e8) score -= best_ore * 3.5;
        for (const auto& b : w.buildings) {
            if (b.type == "YAREFN") {
                double d = dist(p, b.pos);
                if (d < 7.0) score -= (7.0 - d) * 4.5;
            }
        }
        score += w.count_open_cells_around(p, 2) * 0.8;
        return score;
    }

    if (t == "YAGGUN" || t == "YAPSYT" || t == "NATBNK") {
        // Place defenses decisively IN FRONT of ConYard/WarFactory facing the enemy approach!
        score += proj * 6.0;
        if (proj < 0.0) score -= 35.0;
        if (d_home < 4.5) score -= 12.0;
        if (d_home > 12.5) score -= (d_home - 12.5) * 12.0;
        for (const auto& b : w.buildings) {
            if (b.type == "YAGGUN" || b.type == "YAPSYT") {
                double d = dist(p, b.pos);
                if (d < 4.0) score -= (4.0 - d) * 5.0;
            }
        }
        if (w.base_under_attack && w.base_threat_pos.valid()) {
            score -= dist(p, w.base_threat_pos) * 1.4;
        }
        return score;
    }

    if (t == "YAWEAP" || t == "YABRCK" || t == "NACLON") {
        // CRITICAL: YAWEAP exit corridor is (p.x+2..p.x+6, p.y-1..p.y+4)!
        // NEVER place YAWEAP where its exit door (p.x+2, p.y+1) touches YACNST or a cliff!
        int open3 = w.count_open_cells_around(p, 3);
        int exit_open = 0;
        int exit_blocked = 0;
        for (int ey = -1; ey <= 4; ++ey) {
            for (int ex = 2; ex <= 6; ++ex) {
                int nx = p.x + ex;
                int ny = p.y + ey;
                bool ok = w.cell_passable_ground(nx, ny);
                if (ok) {
                    for (const auto& b : w.buildings) {
                        if (cheb(b.pos, {nx, ny}) <= 2) {
                            ok = false;
                            break;
                        }
                    }
                }
                if (ok) ++exit_open;
                else if (ex <= 5 && ey >= 0 && ey <= 3) ++exit_blocked;
            }
        }
        score += open3 * 2.5 + exit_open * 6.0 - exit_blocked * 95.0;
        if (d_home > 11.5) score -= (d_home - 11.5) * 16.0;
        if (d_home < 5.0) score -= 25.0;
        for (const auto& b : w.buildings) {
            double d = dist(p, b.pos);
            if (d < 6.5) score -= (6.5 - d) * 35.0;
            // Extra hard ban if any building lies directly on the +x exit side of YAWEAP!
            if (t == "YAWEAP" && b.pos.x >= p.x + 1 && b.pos.x <= p.x + 7 &&
                b.pos.y >= p.y - 3 && b.pos.y <= p.y + 4) {
                score -= 900.0;
            }
        }
        score += proj * 0.6;
        return score;
    }

    if (d_home > 12.0) score -= (d_home - 12.0) * 15.0;
    score -= proj * 2.6;
    for (const auto& b : w.buildings) {
        if (b.type == "YAWEAP" && dist2(p, b.pos) <= 25) score -= 40.0;
    }
    if (is_superweapon_building(t) || t == "YATECH") {
        score -= proj * 1.5;
        for (const auto& b : w.buildings) {
            if (is_conyard(b.type) || is_superweapon_building(b.type) ||
                b.type == "YATECH" || b.type == "NACLON" || b.type == "YAWEAP") {
                double d = dist(p, b.pos);
                if (d < 5.0) score -= (5.0 - d) * 2.5;
            }
        }
    } else if (t == "YAPOWR") {
        for (const auto& b : w.buildings) {
            if (b.type == "YAPOWR") {
                double d = dist(p, b.pos);
                if (d < 4.5) score -= (4.5 - d) * 2.5;
            }
        }
    }
    return score;
}

void EconomyAI::handle_placements(const WorldState& w, OrderBook& book) {
    auto it = w.actions_by_kind.find("place");
    if (it == w.actions_by_kind.end()) return;

    std::unordered_map<std::string, const ActionInfo*> best_by_cat;
    std::unordered_map<std::string, double> best_score;

    for (int idx : it->second) {
        const ActionInfo& a = w.actions[idx];
        std::string cat = a.category.empty() ? a.type : a.category;
        double sc = score_placement(w, a);
        auto found = best_score.find(cat);
        if (found == best_score.end() || sc > found->second) {
            best_score[cat] = sc;
            best_by_cat[cat] = &a;
        }
    }

    for (const auto& [cat, act] : best_by_cat) {
        if (act) book.add_action(*act);
    }
}

void EconomyAI::handle_repairs(const WorldState& w, OrderBook& book) {
    if (w.credits < 250) return;
    auto it = w.actions_by_kind.find("repair");
    if (it == w.actions_by_kind.end()) return;

    struct RepairCand {
        int pri;
        const ActionInfo* act;
    };
    std::vector<RepairCand> cands;
    for (int idx : it->second) {
        const ActionInfo& a = w.actions[idx];
        auto bit = w.bld_idx.find(a.unit);
        if (bit == w.bld_idx.end()) continue;
        const BuildingInfo& b = w.buildings[bit->second];
        if (is_sellable_stolen_enemy_building(b.type)) continue;
        int thresh = is_conyard(b.type) ? 95 : (is_defense_building(b.type) ? 85 : 80);
        if (b.health >= thresh) continue;
        int pri = 100 - b.health;
        if (is_conyard(b.type)) pri += 200;
        else if (is_superweapon_building(b.type)) pri += 150;
        else if (b.type == "YAWEAP" || b.type == "YAREFN") pri += 110;
        else if (b.type == "YAPSYT" || b.type == "YAGGUN") pri += 95;
        else if (b.type == "YATECH" || b.type == "NACLON") pri += 85;
        cands.push_back({pri, &a});
    }
    std::sort(cands.begin(), cands.end(),
              [](const RepairCand& x, const RepairCand& y) { return x.pri > y.pri; });
    for (const auto& c : cands) {
        book.add_action(*c.act);
    }
}

void EconomyAI::handle_cancel_starved(const WorldState& w, OrderBook& book) {
    if (w.tick - last_cancel_tick_ < 20) return;
    const int n_harv = w.count_harvesters_total();
    const int n_slaves = w.count_slaves();
    auto it = w.actions_by_kind.find("cancel");
    if (it == w.actions_by_kind.end()) return;

    auto cancel_prod = [&](const ProdInfo& p) -> bool {
        for (int idx : it->second) {
            const auto& a = w.actions[idx];
            if (a.type == p.type && a.category == p.category) {
                if (book.add_action(a)) {
                    last_cancel_tick_ = static_cast<int>(w.tick);
                    return true;
                }
            }
        }
        return false;
    };

    // Case 0: LOW POWER blackout! If building lane is stuck on a non-power building < 55%, cancel to build YAPOWR!
    if (w.power_output < w.power_drain) {
        for (const auto& p : w.production) {
            if (p.category == "building" && p.type != "YAPOWR" && p.progress < 55 &&
                !(p.type == "YAREFN" && n_harv == 0)) {
                if (cancel_prod(p)) return;
            }
        }
    }

    // Case 1: ALL harvesters lost and broke!
    if (n_harv == 0 && w.credits < 500) {
        // First cancel any non-harvester paused item
        for (const auto& p : w.production) {
            if (p.type == "YAREFN" || p.type == "SMIN" || p.type == "YAPOWR") continue;
            if (p.state != "paused") continue;
            if (cancel_prod(p)) return;
        }
        // If BOTH YAREFN and SMIN are simultaneously paused at $0, cancel the lower-progress one!
        const ProdInfo* p_ref = nullptr;
        const ProdInfo* p_smin = nullptr;
        for (const auto& p : w.production) {
            if (p.type == "YAREFN" && p.state == "paused") p_ref = &p;
            if (p.type == "SMIN" && p.state == "paused") p_smin = &p;
        }
        if (p_ref && p_smin) {
            if (cancel_prod(p_ref->progress <= p_smin->progress ? *p_ref : *p_smin)) return;
        }
        return;
    }

    const bool crisis = (w.home_crisis && w.own_combat_power() < 15 && w.credits < 150) ||
                        (n_slaves == 0 && w.credits < 150 && w.tick > 350);
    if (!crisis) return;

    for (const auto& p : w.production) {
        if (p.state != "paused" || p.progress > 40) continue;
        bool luxury = (p.type == "YAPPET" || p.type == "YAGNTC" || p.type == "YAGRND" ||
                       p.type == "NACLON");
        if (!luxury) continue;
        if (cancel_prod(p)) return;
    }
}

int EconomyAI::desired_power_margin(const WorldState& w) const {
    if (w.count_building("YATECH") > 0) return 110;
    if (w.count_building("NAPSIS") > 0) return 110;
    if (w.count_building("YAWEAP") > 0) return 35;
    return 15;
}

int EconomyAI::target_harvester_count(const WorldState& w) const {
    if (w.credits >= 12000) return 2;
    if (w.tick < 220) return 2;
    if (w.tick < 420) return 3;
    if (w.credits < 5500) return 4;
    return 3;
}

void EconomyAI::handle_building_production(const WorldState& w, OrderBook& book,
                                           StepBudget& budget) {
    if (book.lane_used("building") || w.is_lane_busy("building")) return;

    auto try_build = [&](std::string_view type) -> bool {
        if (w.is_in_production(type)) return false;
        const ActionInfo* a = w.find_produce_action(type, "building");
        if (!a) return false;
        if (book.add_action(*a)) {
            ++budget.active_lanes;
            budget.queued_power_drain += building_power_drain(type);
            if (type == "YAREFN") budget.queued_harv = true;
            if (is_heavy_structure(type)) budget.heavy_struct_busy = true;
            return true;
        }
        return false;
    };

    const int n_pow = w.count_building("YAPOWR");
    const int n_smin_tot = w.count_harvesters_total();
    const int n_brck = w.count_building("YABRCK");
    const int n_weap = w.count_building("YAWEAP");
    const int n_radar = w.count_building("NAPSIS");
    const int n_tech = w.count_building("YATECH");
    const int n_clon = w.count_building("NACLON");
    const int n_psyt = w.count_building("YAPSYT");
    const int n_tanks = w.count_unit("LTNK") + w.count_unit("YTNK");
    const int net_power = projected_net_power(w) - budget.queued_power_drain;
    const bool high_start = (w.initial_credits >= 15000);
    const bool severe_crisis = w.base_crisis && (w.own_combat_power() + 10 < w.base_threat_power);
    const bool heavy_blocked = budget.heavy_struct_busy && w.credits < 1800;

    // 1. Mandatory opening backbone: YAPOWR -> YAREFN #1 -> YABRCK -> YAWEAP
    if (n_pow == 0) { try_build("YAPOWR"); return; }
    if (net_power < 0) {
        if (try_build("YAPOWR")) return;
    }
    if (n_smin_tot == 0 && !budget.queued_harv) { try_build("YAREFN"); return; }
    if (n_brck == 0) { try_build("YABRCK"); return; }
    if (n_weap == 0) { try_build("YAWEAP"); return; }

    if (budget.active_lanes >= budget.max_lanes && net_power >= 15) return;

    // 2. Keep power positive (YAPSYT & YATECH each drain 100 power! Never black out!)
    if (net_power < desired_power_margin(w)) {
        if (try_build("YAPOWR")) return;
    }

    // 3. Fast 2nd Slave Miner via ConYard
    if (n_smin_tot < 2 && !budget.queued_harv && !heavy_blocked) {
        if (try_build("YAREFN")) return;
    }

    // 4. Psychic Sensor (NAPSIS: unlocks Yuri Clones + Psychic Tower!)
    if (n_radar == 0) {
        if (net_power < 60) { try_build("YAPOWR"); return; }
        if (!severe_crisis || w.credits >= 900) {
            if (try_build("NAPSIS")) return;
        }
    }

    // Wait for our first Psychic Tower to start before 3rd YAREFN/YATECH (only if we have power for YAPSYT!)
    const bool wait_for_psyt = (n_radar > 0 && n_psyt == 0 && !w.is_in_production("YAPSYT") &&
                                n_tanks >= 2 && net_power >= 110 && w.credits < 1600);
    if (wait_for_psyt) return;

    // 5. 3rd Slave Miner (strong ~$4,800/min economy!)
    if (n_smin_tot < 3 && !budget.queued_harv && !heavy_blocked && n_radar > 0 &&
        !severe_crisis && w.credits < 9000) {
        if (try_build("YAREFN")) return;
    }

    // 6. Battle Lab (YATECH: drains 100 power -> unlocks DISK, MIND, TELE, YURIPR, VIRUS, NACLON!)
    if (n_tech == 0 && n_radar > 0 && (n_smin_tot >= 2 || high_start)) {
        if (net_power < 110) { try_build("YAPOWR"); return; }
        if (!heavy_blocked && (!severe_crisis || w.credits >= 1800)) {
            if (try_build("YATECH")) return;
        }
    }

    // 7. Pre-build power for Superweapons (200) or Cloning Vats (200)
    if (w.superweapons_enabled && n_tech > 0 && w.count_building("YAPPET") == 0 && net_power < 210) {
        if (try_build("YAPOWR")) return;
    }
    if (n_tech > 0 && n_clon == 0 && net_power < 210 && (w.count_unit("DISK") >= 1 || w.credits >= 2800)) {
        if (try_build("YAPOWR")) return;
    }

    // 8. Second War Factory (fast on 20k credits or post-YATECH for 40% faster tank & Disc output!)
    if (n_weap < 2 && n_tech > 0 && !severe_crisis && !heavy_blocked &&
        (w.credits >= 4500 || (n_smin_tot >= 3 && w.credits >= 1200))) {
        if (net_power < 50) { try_build("YAPOWR"); return; }
        if (try_build("YAWEAP")) return;
    }

    // 9. 4th Slave Miner via ConYard if under target
    if (n_smin_tot < target_harvester_count(w) && !budget.queued_harv && !heavy_blocked &&
        n_tech > 0 && !severe_crisis) {
        if (try_build("YAREFN")) return;
    }

    // 10. Second Barracks when rich
    if (n_brck < 2 && n_clon > 0 && w.credits >= 3500) {
        if (try_build("YABRCK")) return;
    }

    // 11. Extra buffer Power Plant late game
    if (n_tech > 0 && net_power < 120 && w.credits >= 1200) {
        try_build("YAPOWR");
    }
}

void EconomyAI::handle_vehicle_production(const WorldState& w, OrderBook& book,
                                          StepBudget& budget) {
    if (book.lane_used("vehicle") || w.is_lane_busy("vehicle")) return;
    if (w.count_building("YAWEAP") == 0) return;

    auto try_veh = [&](std::string_view type) -> bool {
        if (w.is_in_production(type)) return false;
        const ActionInfo* a = w.find_produce_action(type, "vehicle");
        if (!a) return false;
        if (book.add_action(*a)) {
            ++budget.active_lanes;
            if (type == "SMIN") budget.queued_harv = true;
            return true;
        }
        return false;
    };

    const int n_smin_tot = w.count_harvesters_total();
    const int n_ytnk = w.count_unit("YTNK");
    const int n_ltnk = w.count_unit("LTNK");
    const int n_mind = w.count_unit("MIND");
    const int n_tele = w.count_unit("TELE");
    const int n_disk = w.count_unit("DISK");
    const int n_tech = w.count_building("YATECH");
    const int combat_veh = n_ytnk + n_ltnk + n_mind + n_tele + n_disk;

    // 1. Emergency harvester replacement if 0 miners (NEVER start combat tanks while broke with 0 miners!)
    if (n_smin_tot == 0) {
        if (!budget.queued_harv) try_veh("SMIN");
        if (w.credits < 900) return;
    }

    // Build extra mobile SMIN from YAWEAP when ConYard is busy teching and we have < target miners
    if (n_smin_tot < target_harvester_count(w) && !budget.queued_harv &&
        combat_veh >= 4 && !w.base_crisis && w.credits >= 800 && w.credits < 7000) {
        if (try_veh("SMIN")) return;
    }

    if (budget.active_lanes >= budget.max_lanes && !w.base_crisis && combat_veh >= 4 && w.credits < 250) {
        return;
    }

    const bool air_threat = (w.tick - w.enemy_air_seen_tick < 600) ||
                            (w.enemy_country == "Alliance");
    const bool inf_or_drone_threat = (w.tick - w.enemy_deso_seen_tick < 600) ||
                                     (w.tick - w.enemy_drone_seen_tick < 600) ||
                                     (w.tick - w.enemy_inf_mass_seen_tick < 600);
    const bool vs_allied = (w.enemy_faction == EnemyFaction::Allied);
    const bool vs_yuri = (w.enemy_faction == EnemyFaction::Yuri);

    // 2. Tier 3 Unstoppable Yuri Deathball (HIGH PRIORITY Floating Discs + Balanced Ground Siege!)
    //    Only skip DISK if HOME CORE is under immediate heavy siege with < 2 defenders!
    if (n_tech > 0 && !(w.home_crisis && n_ytnk + n_ltnk < 2)) {
        const bool vs_french_or_turtle = (w.enemy_country == "French") ||
                                         (w.tick - w.enemy_heavy_def_seen_tick < 1200);

        // Keep AA/anti-infantry screen alongside Lasher Tanks (3 vs Air/Allied, 2 otherwise; never starve LTNK!)
        int min_ytnk = (air_threat || vs_allied) ? 3 : 2;
        if (n_ytnk < min_ytnk && (n_ltnk >= 1 || air_threat || n_ytnk == 0)) {
            if (try_veh("YTNK")) return;
        }

        // Priority A: 1st Floating Disc, 1st Mastermind, 1st Magnetron (never let solo Disc losses lock out MIND/TELE!)
        if ((!w.home_crisis || n_ytnk + n_ltnk >= 3 || w.credits >= 2500) && n_disk < 1) {
            if (try_veh("DISK")) return;
        }

        // Priority B: 1st Mastermind (steals 3+ enemy tanks & doubles army swing!)
        if (!vs_yuri && n_mind < 1 && n_ytnk + n_ltnk >= 2) {
            if (try_veh("MIND")) return;
        }

        // Priority C: 1st Magnetron (destroys Grand Cannons, Tesla Coils, Prism Towers, Garrisoned Buildings!)
        if (n_tele < 1 && n_ytnk + n_ltnk >= 2) {
            if (try_veh("TELE")) return;
        }

        // Priority D: Complete 3-Disc Wolfpack ASAP (drains Power Plants instantly & shuts off all AA/defenses!)
        if ((!w.home_crisis || n_ytnk + n_ltnk >= 3 || w.credits >= 2500) && n_disk < 3) {
            if (try_veh("DISK")) return;
        }

        // Priority E: 2nd Magnetron vs French/turtle, then scale Disc wing to 5-7 Discs!
        if (vs_french_or_turtle && n_tele < 2 && n_ytnk + n_ltnk >= 3) {
            if (try_veh("TELE")) return;
        }
        int want_disk = vs_french_or_turtle ? 6 : 5;
        if (w.credits >= 3000) want_disk = 7;
        if ((!w.home_crisis || n_ytnk + n_ltnk >= 4) && n_disk < want_disk &&
            (n_ytnk + n_ltnk >= 3 || n_disk < 4)) {
            if (try_veh("DISK")) return;
        }

        // Priority F: 2nd Mastermind & extra Magnetrons
        int want_mind = vs_yuri ? 1 : 2;
        if (n_mind < want_mind && combat_veh >= 5) {
            if (try_veh("MIND")) return;
        }
        int want_tele = vs_french_or_turtle ? 4 : 2;
        if (n_tele < want_tele && n_ytnk + n_ltnk >= 4) {
            if (try_veh("TELE")) return;
        }
    }

    // 3. Core Ground Backbone: Gattling Tank (YTNK) + Lasher Tank (LTNK)
    //    - vs Allied / Air / Deso / Drone / Inf mass: 3 YTNK : 2 LTNK (shreds JUMPJET/GGI/E1/ADOG/FV!)
    //    - vs Yuri Mirror (unless Disks seen): 2 LTNK : 1 YTNK (Lashers win armor mirror!)
    //    - vs Soviet (default): 1 YTNK : 1 LTNK
    bool want_ytnk = false;
    if (vs_allied || air_threat || inf_or_drone_threat) {
        want_ytnk = (n_ytnk * 2 <= n_ltnk * 3);
        if (n_ytnk == 0) want_ytnk = true;
    } else if (vs_yuri) {
        want_ytnk = (n_ytnk * 2 < n_ltnk);
        if (n_ltnk == 0) want_ytnk = false;
    } else {
        want_ytnk = (n_ytnk <= n_ltnk);
        if (n_ytnk == 0) want_ytnk = true;
    }

    if (want_ytnk) {
        if (!try_veh("YTNK")) try_veh("LTNK");
    } else {
        if (!try_veh("LTNK")) try_veh("YTNK");
    }
}

void EconomyAI::handle_infantry_production(const WorldState& w, OrderBook& book,
                                           StepBudget& budget) {
    if (book.lane_used("infantry") || w.is_lane_busy("infantry")) return;
    if (w.count_building("YABRCK") == 0) return;

    auto try_inf = [&](std::string_view type) -> bool {
        if (w.is_in_production(type)) return false;
        const ActionInfo* a = w.find_produce_action(type, "infantry");
        if (!a) return false;
        if (book.add_action(*a)) {
            ++budget.active_lanes;
            return true;
        }
        return false;
    };

    const int n_init = w.count_unit("INIT");
    const int n_yuri = w.count_unit("YURI");
    const int n_virus = w.count_unit("VIRUS");
    const int n_yuripr = w.count_unit("YURIPR");
    const int n_eng = w.count_unit("YENGINEER");
    const int n_radar = w.count_building("NAPSIS");
    const int n_tech = w.count_building("YATECH");
    const int n_weap = w.count_building("YAWEAP");
    const bool has_clon = (w.count_building("NACLON") > 0);
    const int n_tanks = w.count_unit("YTNK") + w.count_unit("LTNK");

    // 1. Early scouts: 3 cheap INITs when unitCount == 0
    if (w.initial_combat_units == 0 && initial_scouts_built_ < 3 && n_init < 3 && w.tick < 240 &&
        !w.enemy_base_confirmed) {
        if (try_inf("INIT")) {
            ++initial_scouts_built_;
            return;
        }
    }

    // 2. Engineer for nearby uncaptured Oil Derrick / Tech Airport / Machine Shop
    bool has_capturable = false;
    for (const auto& kn : w.known_neutrals) {
        if (is_capturable_tech_neutral(kn.type) && w.home_pos.valid() &&
            dist2(kn.pos, w.home_pos) <= 3600 && !w.near_any_enemy(kn.pos, 10)) {
            has_capturable = true;
            break;
        }
    }
    if (has_capturable && n_eng == 0 && !w.base_crisis && w.count_harvesters_total() >= 1) {
        if (try_inf("YENGINEER")) return;
    }

    // 3. Nearby strategic neutral garrison building? Train INITs to claim it FIRST!
    bool has_nearby_garrison = false;
    for (const auto& nb : w.neutrals) {
        if (nb.capacity >= 4 && w.home_pos.valid() && dist2(nb.pos, w.home_pos) <= 576) {
            has_nearby_garrison = true;
            break;
        }
    }
    if (has_nearby_garrison && n_init < 3 && w.tick < 300 && w.credits >= 300) {
        if (try_inf("INIT")) return;
    }

    // Only wait for YAWEAP in the opening (tick < 240); if YAWEAP was destroyed later,
    // Barracks MUST immediately train Yuri Clones & Initiates so we never float $5000 cash!
    if (n_weap == 0 && w.tick < 240) return;
    if (w.count_harvesters_total() == 0 && w.credits < 900) return;
    if (budget.active_lanes >= budget.max_lanes && !(n_weap == 0 && w.credits >= 400)) return;

    // 4. Yuri Prime (steals & sells enemy ConYard/WarFactory!)
    if (n_tech > 0 && n_yuripr == 0 && (n_tanks >= 3 || n_weap == 0) &&
        (w.credits >= 600 || w.count_slaves() >= 10)) {
        if (try_inf("YURIPR")) return;
    }

    // 5. Yuri Clones: ALWAYS get 2 early right after NAPSIS (2 YAREFN = 10 slaves -> massive swing vs pushes!),
    //    cap at 3-4 normally (or 6 if War Factory is down!)
    if (n_radar > 0 && (n_tanks >= 2 || n_weap == 0 || w.base_crisis)) {
        int want_yuri = (w.enemy_faction == EnemyFaction::Yuri) ? 2 : (has_clon ? 4 : 3);
        if (n_weap == 0) want_yuri = 6;
        if (n_yuri < want_yuri && (w.credits >= 250 || w.count_slaves() >= 10)) {
            if (try_inf("YURI")) return;
        }
    }

    // 6. Virus Snipers (vs Iraq Desolators, Yuri Mirror, Allied infantry)
    if (n_tech > 0) {
        int want_virus = 0;
        if (w.enemy_country == "Arabs" || w.enemy_faction == EnemyFaction::Yuri ||
            w.tick - w.enemy_deso_seen_tick < 900 || w.tick - w.enemy_inf_mass_seen_tick < 700) {
            want_virus = has_clon ? 4 : 2;
        } else if (has_clon && w.credits >= 1500) {
            want_virus = 2;
        }
        if (n_virus < want_virus) {
            if (try_inf("VIRUS")) return;
        }
    }

    // 7. Cheap Initiates when Cloning Vats up, or if War Factory is destroyed, or base crisis
    int want_init = (has_clon && w.credits >= 1200) ? 4 : 0;
    if (n_weap == 0 && w.tick >= 240 && w.credits >= 300) want_init = 8;
    if (w.base_crisis && w.own_combat_power() < 20 && n_init < 4) want_init = 4;
    if (n_init < want_init) {
        try_inf("INIT");
    }
}

void EconomyAI::handle_defense_production(const WorldState& w, OrderBook& book,
                                          StepBudget& budget) {
    if (book.lane_used("defense") || w.is_lane_busy("defense")) return;

    auto try_def = [&](std::string_view type) -> bool {
        if (w.is_in_production(type)) return false;
        const ActionInfo* a = w.find_produce_action(type, "defense");
        if (!a) return false;
        if (book.add_action(*a)) {
            ++budget.active_lanes;
            budget.queued_power_drain += building_power_drain(type);
            if (is_heavy_structure(type)) budget.heavy_struct_busy = true;
            return true;
        }
        return false;
    };

    const int n_weap = w.count_building("YAWEAP");
    const int n_smin_tot = w.count_harvesters_total();
    const int n_radar = w.count_building("NAPSIS");
    const int n_tech = w.count_building("YATECH");
    const int n_ggun = w.count_building("YAGGUN");
    const int n_psyt = w.count_building("YAPSYT");
    const int n_clon = w.count_building("NACLON");
    const int n_ppet = w.count_building("YAPPET");
    const int n_gntc = w.count_building("YAGNTC");
    const int n_tanks = w.count_unit("LTNK") + w.count_unit("YTNK");
    const int net_power = projected_net_power(w) - budget.queued_power_drain;
    const bool korea_or_air = (w.enemy_country == "Alliance") ||
                              (w.tick - w.enemy_air_seen_tick < 600);
    const bool heavy_blocked = budget.heavy_struct_busy && w.credits < 1800;

    if (n_weap == 0 && !w.base_crisis) return;
    if (n_smin_tot == 0 && w.credits < 900) return;
    if (n_smin_tot < 2 && !w.base_crisis && w.credits < 2500) return;

    // 1. PRIORITY #1 DEFENSE: First Psychic Tower IMMEDIATELY once NAPSIS is up & we have power!
    //    Never let a 2nd/3rd YAREFN block our first YAPSYT (steals enemy HTNK/MTNK/LTNK pushes!)
    if (n_radar > 0 && n_psyt == 0 && net_power >= 105 && !w.is_in_production("YATECH") &&
        (n_tanks >= 2 || w.home_crisis || w.credits >= 1200)) {
        if (try_def("YAPSYT")) return;
    }

    // 2. Emergency defense during real HOME base crisis (cap at 1 YAPSYT before YATECH so we never delay T3!)
    if (w.home_crisis) {
        int crisis_psyt = (n_tech > 0 || w.credits >= 2500) ? 2 : 1;
        if (n_radar > 0 && n_psyt < crisis_psyt && net_power >= 105) {
            if (try_def("YAPSYT")) return;
        }
        int crisis_ggun = (korea_or_air || n_tech > 0) ? 2 : 1;
        if (n_ggun < crisis_ggun && net_power >= 55) {
            if (try_def("YAGGUN")) return;
        }
    }

    if (budget.active_lanes >= budget.max_lanes) return;

    // 3. Superweapons when enabled (200 power each — start YAPPET immediately after YATECH so countdown leads!)
    if (w.superweapons_enabled && n_tech > 0 && !heavy_blocked) {
        if (n_ppet == 0 && net_power >= 205 && (w.credits >= 2200 || w.count_slaves() >= 10)) {
            if (try_def("YAPPET")) return;
        }
        if (n_ppet > 0 && n_gntc == 0 && net_power >= 205 && w.credits >= 2200) {
            if (try_def("YAGNTC")) return;
        }
    }

    // 4. Cloning Vats (200 power, once T3 units start rolling or when rich)
    if (n_tech > 0 && n_clon == 0 && net_power >= 205 && !heavy_blocked &&
        (w.count_unit("DISK") >= 1 || w.count_unit("MIND") >= 1 || w.credits >= 2200)) {
        if (try_def("NACLON")) return;
    }

    // 5. Lean static defense: vs Korea/Air/Allied build 1 YAGGUN early (shreds JUMPJET/GGI/E1!);
    //    2nd YAGGUN only vs Air or post-tech when rich.
    int target_ggun = (korea_or_air || (n_tech > 0 && w.credits >= 2000)) ? 2 : 1;
    if (n_ggun < target_ggun && net_power >= 55 &&
        (korea_or_air || (w.enemy_faction == EnemyFaction::Allied && w.credits >= 700) ||
         (n_psyt > 0 && n_tanks >= 3 && w.credits >= 900))) {
        if (try_def("YAGGUN")) return;
    }

    // 2nd Psychic Tower ONLY after Battle Lab (YATECH) is built or when rich!
    int target_psyt = (n_tech > 0 && w.credits >= 2400) ? 2 : 1;
    if (n_radar > 0 && n_psyt < target_psyt && net_power >= 105 && !heavy_blocked &&
        (w.credits >= 1200 || (w.count_slaves() >= 14 && n_tanks >= 4))) {
        if (try_def("YAPSYT")) return;
    }
}

Pos EconomyAI::choose_best_ore_patch(const WorldState& w, Pos from,
                                     const std::vector<Pos>& claimed) const {
    if (w.ore_patches.empty()) return {-1, -1};

    Pos best_safe{-1, -1};
    double best_safe_score = -1e18;
    Pos best_any{-1, -1};
    double best_any_score = -1e18;
    Pos home = w.home_pos.valid() ? w.home_pos : from;

    for (const auto& op : w.ore_patches) {
        if (op.score() < 2) continue;
        bool risky = w.near_any_enemy(op.center, 14);

        double d_self = dist(from, op.center);
        double d_home = dist(home, op.center);
        double home_w = (w.tick < 700) ? 1.15 : 0.55;
        double sc = static_cast<double>(op.score()) * 2.5 - d_self * 1.2 - d_home * home_w;
        // Avoid sending unescorted SMINs right next to the enemy base!
        if (w.enemy_base_confirmed && w.enemy_base_est.valid()) {
            double d_enemy = dist(op.center, w.enemy_base_est);
            if (d_enemy < 34.0) sc -= (34.0 - d_enemy) * 7.5;
        }

        int miners_here = 0;
        for (const auto& b : w.buildings) {
            if (b.type == "YAREFN" && dist2(b.pos, op.center) <= 144) ++miners_here;
        }
        for (const Pos& cp : claimed) {
            if (dist2(cp, op.center) <= 144) ++miners_here;
        }
        sc -= miners_here * 75.0;
        if (op.gem_tiles > 0) sc += 45.0;

        if (!risky && sc > best_safe_score) {
            best_safe_score = sc;
            best_safe = op.center;
        }
        double any_sc = sc - (risky ? 120.0 : 0.0);
        if (any_sc > best_any_score) {
            best_any_score = any_sc;
            best_any = op.center;
        }
    }
    return best_safe.valid() ? best_safe : best_any;
}

void EconomyAI::handle_slave_miners(const WorldState& w, OrderBook& book) {
    std::vector<const UnitInfo*> smins;
    for (const auto& u : w.units) {
        if (u.type == "SMIN" && !book.unit_used(u.id) && !w.is_inside_friendly_war_factory(u)) {
            smins.push_back(&u);
        }
    }
    if (smins.empty()) {
        smin_trackers_.clear();
        return;
    }

    std::vector<SminTracker> next_trackers(smins.size());
    std::vector<bool> used_old(smin_trackers_.size(), false);
    for (std::size_t i = 0; i < smins.size(); ++i) {
        int best_old = -1;
        int best_d2 = 400;
        for (std::size_t j = 0; j < smin_trackers_.size(); ++j) {
            if (used_old[j]) continue;
            int d2 = dist2(smins[i]->pos, smin_trackers_[j].pos);
            if (d2 < best_d2) {
                best_d2 = d2;
                best_old = static_cast<int>(j);
            }
        }
        if (best_old >= 0) {
            used_old[best_old] = true;
            next_trackers[i] = smin_trackers_[best_old];
            if (smins[i]->pos == next_trackers[i].pos) {
                next_trackers[i].stuck_ticks++;
            } else {
                next_trackers[i].stuck_ticks = 0;
                next_trackers[i].pos = smins[i]->pos;
            }
        } else {
            next_trackers[i].pos = smins[i]->pos;
            next_trackers[i].stuck_ticks = 0;
            next_trackers[i].last_order_tick = -100;
        }
    }

    std::vector<Pos> claimed;
    for (std::size_t i = 0; i < smins.size(); ++i) {
        const UnitInfo& u = *smins[i];
        auto& tr = next_trackers[i];
        if (w.tick - tr.last_order_tick < 18) {
            claimed.push_back(u.pos);
            continue;
        }

        // Only intervene when SMIN has been truly idle/stuck for >= 8 ticks!
        // Never hijack freshly-unpacked SMINs while VERA's built-in auto-harvest is driving them!
        if (tr.stuck_ticks < 8) {
            claimed.push_back(u.pos);
            continue;
        }

        // Step A: ALWAYS try offered `harvest` first (VERA drives cleanly to reachable ore & deploys!)
        if (const ActionInfo* harv = w.find_unit_action(u.id, "harvest")) {
            if (book.add_action(*harv)) {
                tr.last_order_tick = static_cast<int>(w.tick);
                tr.stuck_ticks = 0;
                claimed.push_back(u.pos);
                continue;
            }
        }

        // Count active ore/gem tiles (bits 0..1, excluding empty ore drills) within radius 8
        int nearby_active_ore = 0;
        for (const Pos& rp : w.resource_cells) {
            if (dist2(u.pos, rp) <= 64) {
                int ridx = rp.y * kMapSize + rp.x;
                if ((w.res_flags[ridx] & 3u) != 0) {
                    ++nearby_active_ore;
                    if (nearby_active_ore >= 3) break;
                }
            }
        }

        // Step B: If truly stuck right beside >= 3 active ore/gem tiles (and not just deployed here), deploy!
        bool recently_deployed_here =
            last_smin_deploy_pos_.valid() &&
            dist2(u.pos, last_smin_deploy_pos_) <= 64 &&
            (w.tick - last_smin_deploy_tick_ < 120);
        if (nearby_active_ore >= 3 && !recently_deployed_here) {
            if (const ActionInfo* dep = w.find_unit_action(u.id, "deploy")) {
                if (book.add_action(*dep)) {
                    tr.last_order_tick = static_cast<int>(w.tick);
                    tr.stuck_ticks = 0;
                    last_smin_deploy_pos_ = u.pos;
                    last_smin_deploy_tick_ = static_cast<int>(w.tick);
                    claimed.push_back(u.pos);
                    continue;
                }
            }
        }

        // Step C: Truly idle away from ore -> relocate to another active ore patch (or shroud frontier)
        std::vector<Pos> avoid = claimed;
        avoid.push_back(u.pos);
        Pos patch = choose_best_ore_patch(w, u.pos, avoid);
        if (!patch.valid() || dist2(u.pos, patch) <= 64) {
            if (!w.shroud_frontier_targets.empty()) {
                patch = w.shroud_frontier_targets[
                    static_cast<std::size_t>(i + (w.tick / 35)) % w.shroud_frontier_targets.size()];
            } else {
                patch = w.rally;
            }
        }
        if (patch.valid() && dist2(u.pos, patch) > 64 && u.has_cap(kCapMarch)) {
            Pos nav = w.safe_nav_cell(u.pos, patch, false);
            if (nav.valid() && book.add_req_cell("march", u.id, nav)) {
                tr.last_order_tick = static_cast<int>(w.tick);
                tr.stuck_ticks = 0;
                claimed.push_back(patch);
                continue;
            }
        }
        claimed.push_back(u.pos);
    }

    smin_trackers_.swap(next_trackers);
}

}  // namespace overmind
