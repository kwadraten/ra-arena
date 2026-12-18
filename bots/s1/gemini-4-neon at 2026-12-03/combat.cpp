#include "combat.hpp"

#include <algorithm>
#include <cmath>
#include <limits>

namespace overmind {

static bool is_civilian_garrison_building(std::string_view t) {
    return t.size() >= 4 && t[0] == 'C' && t[1] == 'A' &&
           t != "CAOILD" && t != "CAAIRP" && t != "CAMACH" &&
           t != "CAHOSP" && t != "CAOUTP" && t != "CAPOWR";
}

void CombatAI::step(const WorldState& w, OrderBook& book) {
    handle_superweapons(w, book);
    handle_engineers(w, book);
    handle_garrison(w, book);
    handle_scouts(w, book);
    handle_discs(w, book);
    handle_ground_combat(w, book);
}

Pos CombatAI::pick_best_sw_cluster(const WorldState& w, bool infantry_only) const {
    struct Cand {
        Pos p;
        double val;
    };
    std::vector<Cand> items;
    for (const auto& e : w.enemies) {
        if (infantry_only) {
            if (e.category != "infantry" && !is_infantry_type(e.type)) continue;
            double v = (e.type == "SLAV") ? 8.0 : static_cast<double>(unit_power_value(e.type) * 3);
            items.push_back({e.pos, v});
        } else {
            double v = 0.0;
            if (e.category == "building" || e.category == "defense") {
                if (is_conyard(e.type)) v = 90.0;
                else if (is_superweapon_building(e.type)) v = 85.0;
                else if (is_war_factory(e.type)) v = 65.0;
                else if (is_refinery(e.type) || is_tech_building(e.type)) v = 50.0;
                else if (is_power_building(e.type)) v = 45.0;
                else if (is_defense_building(e.type)) v = 40.0;
                else v = 25.0;
            } else {
                v = static_cast<double>(unit_power_value(e.type) * 4);
                if (e.type == "APOC" || e.type == "BFRT" || e.type == "SREF" ||
                    e.type == "MGTK" || e.type == "HTNK" || e.type == "MIND") {
                    v += 30.0;
                }
            }
            items.push_back({e.pos, v});
        }
    }
    if (!infantry_only) {
        for (const auto& kb : w.known_enemy_buildings) {
            double v = 25.0;
            if (is_conyard(kb.type)) v = 85.0;
            else if (is_superweapon_building(kb.type)) v = 80.0;
            else if (is_war_factory(kb.type)) v = 60.0;
            else if (is_power_building(kb.type)) v = 40.0;
            else if (is_refinery(kb.type)) v = 45.0;
            items.push_back({kb.pos, v});
        }
    }
    if (items.empty()) return {-1, -1};

    Pos best{-1, -1};
    double best_score = 0.0;
    for (const auto& c : items) {
        double sum = 0.0;
        for (const auto& o : items) {
            if (cheb(c.p, o.p) <= 3) sum += o.val;
        }
        for (const auto& b : w.buildings) {
            if (cheb(c.p, b.pos) <= 4) sum -= 200.0;
        }
        for (const auto& u : w.units) {
            if (u.type != "SLAV" && cheb(c.p, u.pos) <= 3) sum -= 25.0;
        }
        if (sum > best_score) {
            best_score = sum;
            best = c.p;
        }
    }
    return best_score >= (infantry_only ? 20.0 : 35.0) ? best : Pos{-1, -1};
}

void CombatAI::handle_superweapons(const WorldState& w, OrderBook& book) {
    if (w.superweapons.empty() || book.sw_used()) return;

    for (const auto& sw : w.superweapons) {
        if (book.sw_used()) break;
        const std::string& t = sw.type;

        if (t.find("ForceShield") != std::string::npos) {
            for (const auto& b : w.buildings) {
                if ((is_conyard(b.type) && (w.conyard_critical_hit || b.health <= 65)) ||
                    (is_superweapon_building(b.type) && b.health <= 65)) {
                    if (w.base_under_attack || b.health <= 50) {
                        Pos target = w.nearest_visible_cell(b.pos, 2);
                        if (target.valid()) {
                            book.add_superweapon(t, sw.target, target);
                            return;
                        }
                    }
                }
            }
            continue;
        }

        if (t.find("PsychicReveal") != std::string::npos || t.find("Reveal") != std::string::npos) {
            Pos desired = w.rally;
            int oldest = std::numeric_limits<int>::max();
            for (std::size_t i = 0; i < w.scout_targets.size(); ++i) {
                if (w.scout_visited_tick[i] < oldest) {
                    oldest = w.scout_visited_tick[i];
                    desired = w.scout_targets[i];
                }
            }
            // CRITICAL: VERA rejects superweapon cell targets that are NOT currently visible!
            // Always fire on a guaranteed currently-visible shroud-frontier cell so it both
            // passes engine validation 100% and reveals new shroud toward unvisited waypoints.
            Pos target = w.pick_visible_shroud_frontier(desired);
            if (target.valid()) {
                book.add_superweapon(t, sw.target, target);
                return;
            }
            continue;
        }

        if (t.find("Dominator") != std::string::npos || t.find("PsychicDom") != std::string::npos) {
            Pos best = pick_best_sw_cluster(w, false);
            if (!best.valid() && w.enemy_base_confirmed) best = w.enemy_base_est;
            Pos target = w.nearest_visible_cell(best, 3);
            if (target.valid()) {
                book.add_superweapon(t, sw.target, target);
                return;
            }
            continue;
        }

        if (t.find("Mutator") != std::string::npos || t.find("Genetic") != std::string::npos) {
            Pos best = pick_best_sw_cluster(w, true);
            Pos target = w.nearest_visible_cell(best, 3);
            if (target.valid()) {
                book.add_superweapon(t, sw.target, target);
                return;
            }
            continue;
        }

        if (sw.target == "none") {
            book.add_superweapon(t, sw.target, {-1, -1});
            return;
        } else if (w.enemy_base_confirmed && w.enemy_base_est.valid()) {
            Pos target = w.nearest_visible_cell(w.enemy_base_est, 4);
            if (target.valid()) {
                book.add_superweapon(t, sw.target, target);
                return;
            }
        }
    }
}

void CombatAI::handle_engineers(const WorldState& w, OrderBook& book) {
    for (const auto& u : w.units) {
        if (!is_engineer(u.type) || book.unit_used(u.id)) continue;

        auto it = w.actions_by_unit.find(u.id);
        if (it != w.actions_by_unit.end()) {
            const ActionInfo* best_cap = nullptr;
            int best_pri = -1;
            Pos best_cap_pos{-1, -1};
            const ActionInfo* best_rep = nullptr;
            int best_rep_pri = -1;

            for (int idx : it->second) {
                const ActionInfo& a = w.actions[idx];
                if (a.kind == "capture") {
                    int pri = 10;
                    Pos tpos{-1, -1};
                    bool skip_cap = false;
                    auto nit = w.neutral_idx.find(a.target);
                    if (nit != w.neutral_idx.end()) {
                        const auto& nb = w.neutrals[nit->second];
                        tpos = nb.pos;
                        if (w.near_any_enemy(nb.pos, 9)) skip_cap = true;
                        if (nb.type == "CAOILD") pri = 100;
                        else if (nb.type == "CAAIRP") pri = 95;
                        else if (nb.type == "CAMACH") pri = 90;
                        else if (is_capturable_tech_neutral(nb.type)) pri = 80;
                    } else {
                        auto eit = w.enemy_idx.find(a.target);
                        if (eit != w.enemy_idx.end()) {
                            const auto& eb = w.enemies[eit->second];
                            tpos = eb.pos;
                            if (dist2(u.pos, eb.pos) > 100) skip_cap = true;
                            if (is_conyard(eb.type)) pri = 150;
                            else if (is_superweapon_building(eb.type)) pri = 140;
                            else if (is_war_factory(eb.type)) pri = 130;
                            else if (is_refinery(eb.type)) pri = 110;
                            else pri = 70;
                        }
                    }
                    if (!skip_cap && pri > best_pri) {
                        best_pri = pri;
                        best_cap = &a;
                        best_cap_pos = tpos;
                    }
                } else if (a.kind == "engineer_repair") {
                    auto bit = w.bld_idx.find(a.target);
                    if (bit != w.bld_idx.end()) {
                        const auto& b = w.buildings[bit->second];
                        if (b.health <= 55 && (is_conyard(b.type) || is_superweapon_building(b.type) ||
                                               b.type == "YAWEAP")) {
                            int pri = (is_conyard(b.type) ? 100 : 60) + (100 - b.health);
                            if (pri > best_rep_pri) {
                                best_rep_pri = pri;
                                best_rep = &a;
                            }
                        }
                    }
                }
            }
            if (best_cap) {
                if (!best_cap_pos.valid() || dist2(u.pos, best_cap_pos) <= 25 || w.tick % 4 == 0) {
                    if (book.add_action(*best_cap)) continue;
                } else {
                    continue;
                }
            }
            if (best_rep && book.add_action(*best_rep)) continue;
        }

        Pos goal{-1, -1};
        int best_d2 = std::numeric_limits<int>::max();
        for (const auto& kn : w.known_neutrals) {
            if (!is_capturable_tech_neutral(kn.type)) continue;
            if (w.near_any_enemy(kn.pos, 9)) continue;
            int d2 = dist2(u.pos, kn.pos);
            if (kn.type == "CAOILD") d2 = d2 * 3 / 4;
            if (d2 < best_d2) {
                best_d2 = d2;
                goal = kn.pos;
            }
        }
        if (goal.valid() && u.has_cap(kCapMarch) && (w.tick % 4 == 0 || dist2(u.pos, goal) <= 100)) {
            Pos nav = w.safe_nav_cell(u.pos, goal, false);
            if (nav.valid()) book.add_req_cell("march", u.id, nav);
        }
    }
}

void CombatAI::handle_garrison(const WorldState& w, OrderBook& book) {
    if (w.base_crisis && w.base_threat_power >= 30) return;

    // 1. Execute any offered garrison action for INITs near strategic buildings!
    int garrison_orders = 0;
    auto it = w.actions_by_kind.find("garrison");
    if (it != w.actions_by_kind.end()) {
        for (int idx : it->second) {
            if (garrison_orders >= 3) break;
            const ActionInfo& a = w.actions[idx];
            if (book.unit_used(a.unit)) continue;
            auto uit = w.unit_idx.find(a.unit);
            if (uit == w.unit_idx.end()) continue;
            const UnitInfo& u = w.units[uit->second];
            if (u.type != "INIT" && u.type != "E1" && u.type != "E2") continue;

            auto nit = w.neutral_idx.find(a.target);
            if (nit == w.neutral_idx.end()) continue;
            const NeutralInfo& nb = w.neutrals[nit->second];
            if (nb.capacity <= 0) continue;
            bool strategic = (w.home_pos.valid() && dist2(nb.pos, w.home_pos) <= 900) ||
                             (dist2(nb.pos, w.rally) <= 484);
            if (!strategic) continue;
            // Keep at least 1 INIT free early if enemy base not yet found
            if (!w.enemy_base_confirmed && w.tick < 150 && w.count_unit("INIT") <= 1) continue;
            if (book.add_action(a)) ++garrison_orders;
        }
    }

    // 2. Actively walk up to 2 spare INITs toward nearby uncaptured strategic garrison buildings
    if (!w.home_pos.valid() || w.tick > 350) return;
    Pos best_nb{-1, -1};
    int best_d2 = 576;  // within 24 tiles of home
    for (const auto& nb : w.neutrals) {
        if (nb.capacity < 4) continue;
        int d2 = dist2(nb.pos, w.home_pos);
        if (d2 < best_d2) {
            best_d2 = d2;
            best_nb = nb.pos;
        }
    }
    if (!best_nb.valid()) return;

    int walked = 0;
    int total_inits = w.count_unit("INIT");
    for (const auto& u : w.units) {
        if (walked >= 2) break;
        if (u.type != "INIT" || book.unit_used(u.id)) continue;
        if (!w.enemy_base_confirmed && total_inits - walked <= 1) break;
        if (dist2(u.pos, best_nb) > 9 && u.has_cap(kCapMarch) && w.tick % 4 == 0) {
            Pos nav = w.safe_nav_cell(u.pos, best_nb, false);
            if (nav.valid() && book.add_req_cell("march", u.id, nav)) ++walked;
        }
    }
}

void CombatAI::handle_scouts(const WorldState& w, OrderBook& book) {
    // With fogOfWar=false, once enemy_base_confirmed is true we have permanent vision of their base!
    if (w.enemy_base_confirmed) return;
    if (w.scout_targets.empty()) return;

    int max_scouts = (w.tick < 300) ? 3 : 2;
    int assigned = 0;

    std::vector<int> order(w.scout_targets.size());
    for (std::size_t i = 0; i < order.size(); ++i) order[i] = static_cast<int>(i);
    std::sort(order.begin(), order.end(), [&](int a, int b) {
        return w.scout_visited_tick[a] < w.scout_visited_tick[b];
    });

    auto assign_scout = [&](const UnitInfo& u) {
        if (assigned >= max_scouts || book.unit_used(u.id) || !u.has_cap(kCapMarch)) return;
        int tgt_idx = order[assigned % order.size()];
        Pos desired = w.scout_targets[tgt_idx];
        if (w.scout_visited_tick[tgt_idx] > -5000 && !w.shroud_frontier_targets.empty()) {
            desired = w.shroud_frontier_targets[
                static_cast<std::size_t>(assigned + (w.tick / 30)) % w.shroud_frontier_targets.size()];
        }
        Pos nav = w.safe_nav_cell(u.pos, desired, is_air_unit(u.type));
        if (nav.valid()) {
            if (w.tick % 4 == 0 || dist2(u.pos, nav) <= 49) {
                book.add_req_cell("march", u.id, nav);
            }
            ++assigned;
        }
    };

    // Prefer cheap INIT scouts; if none left and enemy still unfound by tick 220, send 1 fast tank
    for (const auto& u : w.units) {
        if (u.type == "INIT") assign_scout(u);
        if (assigned >= max_scouts) return;
    }
    if (assigned == 0 && w.tick >= 220 && w.own_ground_combat_count() >= 3) {
        for (const auto& u : w.units) {
            if (w.is_inside_friendly_war_factory(u)) continue;
            if (u.type == "YTNK" || u.type == "LTNK") {
                assign_scout(u);
                if (assigned >= 1) return;
            }
        }
    }
}

bool CombatAI::issue_attack_or_move(const WorldState& w, const UnitInfo& u,
                                    const EnemyInfo& target, OrderBook& book) const {
    if (book.unit_used(u.id)) return false;
    if (const ActionInfo* atk = w.find_unit_attack_target(u.id, target.id)) {
        return book.add_action(*atk);
    }
    Pos nav = w.safe_nav_cell(u.pos, target.pos, is_air_unit(u.type));
    if (nav.valid()) {
        if (u.has_cap(kCapAttackMarch)) return book.add_req_cell("attack_march", u.id, nav);
        if (u.has_cap(kCapMarch)) return book.add_req_cell("march", u.id, nav);
    }
    return false;
}

Pos CombatAI::pick_attack_objective(const WorldState& w, Pos from, bool is_disc, int unit_ord) const {
    if (!w.known_enemy_buildings.empty()) {
        bool enemy_has_powered_def = false;
        for (const auto& kb : w.known_enemy_buildings) {
            if (kb.type == "GTGCAN" || kb.type == "ATESLA" || kb.type == "TESLA" ||
                kb.type == "YAPSYT" || kb.type == "YAGGUN" || kb.type == "NASAM" ||
                kb.type == "NAFLAK" || is_superweapon_building(kb.type)) {
                enemy_has_powered_def = true;
                break;
            }
        }

        Pos best = w.known_enemy_buildings[0].pos;
        double best_score = -1e18;
        for (const auto& kb : w.known_enemy_buildings) {
            double sc = 0.0;
            if (is_disc) {
                if (is_power_building(kb.type)) {
                    sc = enemy_has_powered_def ? 280.0 : 150.0;
                    if (kb.type == "NANRCT") sc += 70.0;
                } else if (is_superweapon_building(kb.type)) {
                    sc = 240.0;
                } else if (is_conyard(kb.type)) {
                    sc = 230.0;
                } else if (is_war_factory(kb.type)) {
                    sc = 190.0;
                } else if (is_refinery(kb.type)) {
                    sc = 175.0;
                } else if (is_tech_building(kb.type)) {
                    sc = 155.0;
                } else if (is_aa_defense(kb.type)) {
                    sc = 40.0;
                } else {
                    sc = 115.0;
                }
            } else {
                if (is_conyard(kb.type)) sc = 210.0;
                else if (is_superweapon_building(kb.type)) sc = 190.0;
                else if (is_war_factory(kb.type)) sc = 180.0;
                else if (is_refinery(kb.type)) sc = 160.0;
                else if (is_defense_building(kb.type)) sc = 150.0;
                else if (is_power_building(kb.type)) sc = 140.0;
                else sc = 115.0;
            }
            sc -= dist(from, kb.pos) * (is_disc ? 0.7 : 1.5);
            if (sc > best_score) {
                best_score = sc;
                best = kb.pos;
            }
        }
        return best;
    }

    if (w.last_enemy_seen.valid() && w.tick - w.last_enemy_seen_tick <= 250) {
        return w.last_enemy_seen;
    }

    if (!w.shroud_frontier_targets.empty()) {
        // Keep the main ground army cohesive before endgame sweep (only split up after tick 750 or for Discs!)
        int idx_pick = (is_disc || w.tick >= 750)
                           ? static_cast<int>(static_cast<std::size_t>(unit_ord + (w.tick / 40)) %
                                              w.shroud_frontier_targets.size())
                           : static_cast<int>(static_cast<std::size_t>(w.tick / 120) %
                                              w.shroud_frontier_targets.size());
        return w.shroud_frontier_targets[idx_pick];
    }

    if (!w.scout_targets.empty()) {
        std::vector<int> order(w.scout_targets.size());
        for (std::size_t i = 0; i < order.size(); ++i) order[i] = static_cast<int>(i);
        std::sort(order.begin(), order.end(), [&](int a, int b) {
            return w.scout_visited_tick[a] < w.scout_visited_tick[b];
        });
        int pick = (is_disc || w.tick >= 750)
                       ? order[static_cast<std::size_t>(unit_ord) % order.size()]
                       : order[0];
        return w.scout_targets[pick];
    }

    return w.rally;
}

void CombatAI::handle_discs(const WorldState& w, OrderBook& book) {
    std::vector<const UnitInfo*> discs;
    for (const auto& u : w.units) {
        if (u.type == "DISK" && !book.unit_used(u.id)) discs.push_back(&u);
    }
    if (discs.empty()) {
        disc_strike_active_ = false;
        return;
    }

    // Launch Discs as a wolfpack (3+ Discs, or 2+ alongside our ground push) so single Discs
    // never fly alone into enemy AA and feed $1,750 one-by-one!
    if (!disc_strike_active_) {
        if (discs.size() >= 3 ||
            (discs.size() >= 2 && (attack_mode_ || w.tick >= 900)) ||
            (!w.enemy_base_confirmed && w.tick >= 450)) {
            disc_strike_active_ = true;
        }
    }
    const bool strike_ready = disc_strike_active_;

    bool enemy_has_powered_def = false;
    for (const auto& kb : w.known_enemy_buildings) {
        if (kb.type == "GTGCAN" || kb.type == "ATESLA" || kb.type == "TESLA" ||
            kb.type == "YAPSYT" || kb.type == "YAGGUN" || kb.type == "NASAM" ||
            kb.type == "NAFLAK" || is_superweapon_building(kb.type)) {
            enemy_has_powered_def = true;
            break;
        }
    }

    for (std::size_t i = 0; i < discs.size(); ++i) {
        const UnitInfo& d = *discs[i];

        if (w.base_crisis && w.base_threat_power >= 20) {
            const EnemyInfo* best_e = nullptr;
            double best_sc = -1e18;
            for (const auto& e : w.enemies) {
                if (is_air_unit(e.type) || e.type == "SLAV") continue;
                if (w.home_pos.valid() && dist2(e.pos, w.home_pos) > 784) continue;
                double sc = unit_power_value(e.type) * 10.0 - dist(d.pos, e.pos) * 2.0 +
                            (100 - e.health) * 0.5;
                if (sc > best_sc) {
                    best_sc = sc;
                    best_e = &e;
                }
            }
            if (best_e && issue_attack_or_move(w, d, *best_e, book)) continue;
        }

        if (!strike_ready && !w.base_crisis) {
            Pos stage = pick_staging_point(w);
            if (dist2(d.pos, stage) > 64 && w.tick % 4 == 0 && d.has_cap(kCapMarch)) {
                Pos nav = w.safe_nav_cell(d.pos, stage, true);
                if (nav.valid()) book.add_req_cell("march", d.id, nav);
            }
            continue;
        }

        const EnemyInfo* best_e = nullptr;
        double best_sc = -1e18;
        for (const auto& e : w.enemies) {
            if (is_air_unit(e.type) || e.type == "SLAV") continue;
            double dm = dist(d.pos, e.pos);
            double sc = -dm * 2.5;
            if (is_power_building(e.type)) {
                sc += enemy_has_powered_def ? 305.0 : 165.0;
                if (e.type == "NANRCT") sc += 75.0;
            } else if (is_superweapon_building(e.type)) {
                sc += 310.0;
            } else if (is_conyard(e.type)) {
                sc += 250.0;
            } else if (is_war_factory(e.type)) {
                sc += 195.0;
            } else if (is_refinery(e.type)) {
                sc += 175.0;
            } else if (is_harvester(e.type)) {
                sc += 145.0;
            } else if (e.type == "SREF" || e.type == "MGTK" || e.type == "APOC" ||
                       e.type == "BFRT" || e.type == "MIND" || e.type == "TELE") {
                sc += 165.0;
            } else if (is_civilian_garrison_building(e.type)) {
                sc += 160.0;
            } else if (is_aa_defense(e.type) || is_aa_unit(e.type)) {
                sc += 105.0;
            } else if (e.category == "building" || e.category == "defense") {
                sc += 130.0;
            } else {
                sc += unit_power_value(e.type) * 7.0;
            }
            sc += (100 - e.health) * 0.4;
            if (dm <= 24.0 && sc > best_sc) {
                best_sc = sc;
                best_e = &e;
            }
        }

        if (best_e && best_sc > 80.0) {
            if (issue_attack_or_move(w, d, *best_e, book)) continue;
        }

        Pos obj = pick_attack_objective(w, d.pos, true, static_cast<int>(i));
        Pos nav = w.safe_nav_cell(d.pos, obj, true);
        if (nav.valid() && (w.tick % 3 == 0 || dist2(d.pos, nav) <= 49)) {
            if (d.has_cap(kCapAttackMarch)) {
                book.add_req_cell("attack_march", d.id, nav);
            } else if (d.has_cap(kCapMarch)) {
                book.add_req_cell("march", d.id, nav);
            }
        }
    }
}

Pos CombatAI::pick_staging_point(const WorldState& w) const {
    Pos home = w.home_pos.valid() ? w.home_pos : w.rally;
    Pos toward = w.enemy_base_est.valid() ? w.enemy_base_est : w.rally;

    // Anchor right beside our front Psychic Tower / Gattling Cannon so army + turrets fight TOGETHER!
    Pos best_def{-1, -1};
    double best_d = 1e9;
    for (const auto& b : w.buildings) {
        if (b.type == "YAPSYT" || b.type == "YAGGUN") {
            double d = dist(b.pos, toward);
            if (d < best_d) {
                best_d = d;
                best_def = b.pos;
            }
        }
    }
    if (best_def.valid()) {
        return w.safe_nav_cell(home, best_def, false);
    }

    // Otherwise stay TIGHT to our base (7-9 tiles toward enemy — NEVER 15+ tiles out in ambush range!)
    double dx = static_cast<double>(toward.x - home.x);
    double dy = static_cast<double>(toward.y - home.y);
    double len = std::sqrt(dx * dx + dy * dy);
    if (len < 1.0) return home;
    double step_d = std::min(8.5, len * 0.22);
    Pos p{home.x + static_cast<int>(std::round(dx / len * step_d)),
          home.y + static_cast<int>(std::round(dy / len * step_d))};
    return w.safe_nav_cell(home, p, false);
}

double CombatAI::score_enemy_target(const WorldState& w, const UnitInfo& u,
                                    const EnemyInfo& e) const {
    const std::string& ut = u.type;
    const std::string& et = e.type;
    const double dm = dist(u.pos, e.pos);
    const bool is_bld = (e.category == "building" || e.category == "defense");
    const bool is_air = is_air_unit(et);
    const bool is_inf = (e.category == "infantry" || is_infantry_type(et));
    const bool is_garrison = is_civilian_garrison_building(et);

    if (ut == "YURI" || ut == "MIND") {
        if (is_mind_control_immune(et, e.category)) return -1e9;
        double sc = 0.0;
        if (is_mcv(et)) sc = 280.0;
        else if (et == "APOC" || et == "BFRT") sc = 255.0;
        else if (et == "SREF" || et == "MGTK") sc = 230.0;
        else if (et == "HTNK" || et == "MIND" || et == "TELE") sc = 210.0;
        else if (et == "MTNK" || et == "LTNK" || et == "YTNK" || et == "V3" || et == "DTRUCK") sc = 175.0;
        else if (et == "FV" || et == "HTK" || et == "CAOS") sc = 150.0;
        else if (et == "DESO" || et == "VIRUS" || et == "BRUTE" || et == "CLEG") sc = 125.0;
        else sc = 70.0;
        sc += e.health * 0.35 - dm * 7.5;
        return sc;
    }

    if (ut == "YURIPR") {
        if (is_air || is_dog(et) || et == "DRON" || is_harvester(et) ||
            et == "YURI" || et == "YURIPR" || et == "SLAV" || is_wall_type(et)) {
            return -1e9;
        }
        double sc = 0.0;
        if (is_conyard(et)) sc = 350.0;
        else if (is_superweapon_building(et)) sc = 300.0;
        else if (is_war_factory(et)) sc = 270.0;
        else if (et == "GTGCAN" || et == "ATESLA" || et == "TESLA" || et == "YAPSYT") sc = 260.0;
        else if (is_refinery(et)) sc = 220.0;
        else if (is_power_building(et)) sc = 190.0;
        else if (et == "APOC" || et == "BFRT" || et == "SREF" || et == "MGTK" || et == "HTNK") sc = 230.0;
        else if (is_bld) sc = 150.0;
        else sc = 120.0;
        sc += e.health * 0.25 - dm * 6.0;
        return sc;
    }

    if (ut == "TELE") {
        if (is_air || is_inf) return -1e9;
        double sc = 0.0;
        if (et == "GTGCAN") sc = 300.0;
        else if (et == "ATESLA" || et == "TESLA" || et == "YAPSYT") sc = 270.0;
        else if (is_garrison) sc = 250.0;  // Clear enemy garrisoned buildings from out of range!
        else if (et == "YAGGUN" || et == "NASAM" || et == "NAFLAK") sc = 225.0;
        else if (is_defense_building(et)) sc = 195.0;
        else if (is_conyard(et)) sc = 245.0;
        else if (is_superweapon_building(et)) sc = 230.0;
        else if (is_war_factory(et)) sc = 205.0;
        else if (is_power_building(et) || is_refinery(et)) sc = 175.0;
        else if (et == "APOC" || et == "BFRT" || et == "SREF" || et == "MGTK" || et == "HTNK") sc = 190.0;
        else if (is_bld) sc = 140.0;
        else sc = 110.0;
        sc += (100 - e.health) * 0.4 - dm * 5.0;
        return sc;
    }

    if (ut == "VIRUS") {
        if (!is_inf || is_air) return -1e9;
        double sc = 100.0;
        if (et == "DESO") sc = 275.0;
        else if (et == "YURI" || et == "YURIPR") sc = 255.0;
        else if (et == "TANY" || et == "BORIS" || et == "GHOST" || et == "CLEG") sc = 245.0;
        else if (is_engineer(et) || et == "SPY") sc = 225.0;
        else if (et == "VIRUS" || et == "GGI" || et == "BRUTE") sc = 185.0;
        else if (et == "E1" || et == "INIT" || et == "FLAKT" || et == "SHK" || et == "E2") sc = 160.0;
        else if (is_dog(et)) sc = 175.0;
        else if (et == "SLAV") sc = 60.0;
        sc += (100 - e.health) * 0.3 - dm * 6.0;
        return sc;
    }

    if (ut == "YTNK") {
        double sc = 50.0;
        if (is_air) {
            sc = 280.0;
            if (et == "ZEP" || et == "DISK" || et == "BEAG" || et == "JUMPJET") sc += 45.0;
        } else if (et == "DRON") {
            sc = 240.0;
        } else if (is_inf) {
            sc = 185.0;
            if (et == "DESO" || et == "YURI" || et == "YURIPR" || et == "TANY" || et == "BORIS") sc = 250.0;
            else if (is_engineer(et) || et == "SPY" || is_dog(et)) sc = 215.0;
            else if (et == "SLAV") sc = (w.enemy_faction == EnemyFaction::Yuri) ? 165.0 : 70.0;
        } else if (et == "SREF" || et == "MGTK" || et == "TELE" || et == "MIND" ||
                   et == "V3" || et == "FV" || et == "HTK" || et == "DTRUCK") {
            sc = 160.0;
        } else if (!is_bld) {
            sc = 115.0;
        } else {
            if (is_garrison) sc = 145.0;
            else if (is_conyard(et)) sc = 155.0;
            else if (is_superweapon_building(et) || is_war_factory(et)) sc = 140.0;
            else if (is_defense_building(et)) sc = 130.0;
            else if (is_power_building(et) || is_refinery(et)) sc = 115.0;
            else sc = 85.0;
        }
        sc += (100 - e.health) * 0.75 - dm * 6.5;
        return sc;
    }

    if (is_air) {
        if (!is_aa_unit(ut)) return -1e9;
        return 225.0 + (100 - e.health) * 0.5 - dm * 6.0;
    }
    double sc = 60.0;
    if (et == "DRON" || et == "DTRUCK") sc = 225.0;
    else if (et == "SREF" || et == "MGTK" || et == "MIND" || et == "TELE" || et == "V3") sc = 200.0;
    else if (et == "APOC" || et == "BFRT" || et == "HTNK" || et == "MTNK" || et == "LTNK" || et == "YTNK") sc = 170.0;
    else if (et == "DESO" || et == "YURI" || et == "YURIPR" || et == "TANY" || et == "BORIS") sc = 195.0;
    else if (is_garrison) sc = 175.0;
    else if (is_harvester(et)) sc = 150.0;
    else if (is_conyard(et)) sc = 190.0;
    else if (is_superweapon_building(et) || is_war_factory(et)) sc = 170.0;
    else if (is_defense_building(et)) sc = 165.0;
    else if (is_refinery(et) || is_power_building(et)) sc = 140.0;
    else if (is_bld) sc = 105.0;
    else if (et == "SLAV") sc = 55.0;
    else sc = 115.0;

    sc += (100 - e.health) * 0.95 - dm * 7.0;
    if (w.base_under_attack && w.home_pos.valid() && dist2(e.pos, w.home_pos) <= 400) {
        sc += 50.0;
    }
    return sc;
}

void CombatAI::handle_ground_combat(const WorldState& w, OrderBook& book) {
    const int my_power = w.own_combat_power();
    const bool has_mc = (w.count_unit("YURI") >= 2 || w.count_unit("MIND") >= 1);
    const bool has_siege = (w.count_unit("TELE") >= 1 || w.count_unit("MIND") >= 1 ||
                            w.count_unit("DISK") >= 2);
    const bool vs_french_def = (w.enemy_country == "French") ||
                               (w.tick - w.enemy_heavy_def_seen_tick < 900);

    int attack_thresh = has_mc ? 62 : 76;
    if (w.tick >= 400) attack_thresh = has_siege ? 70 : 90;
    if (vs_french_def && !has_siege && w.tick < 700) attack_thresh = 100;
    if (w.initial_combat_units >= 5 && w.tick < 220) attack_thresh = 64;

    // With fogOfWar=false, we can see live enemy combat power — make sure we push with superiority!
    if (w.enemy_current_combat_power > 0) {
        int needed = static_cast<int>(w.enemy_current_combat_power * 1.15) + 18;
        if (has_mc) needed -= 15;  // Mind control doubles effective army swing!
        attack_thresh = std::max(attack_thresh, std::min(needed, 160));
    }

    if (!attack_mode_) {
        bool all_in_no_eco = (w.count_slaves() == 0 && w.credits < 300 && my_power >= 20 && w.tick > 500);
        bool stale_push = (w.tick - last_wave_switch_tick_ > 320 && my_power >= 42 && !w.base_crisis);
        if ((my_power >= attack_thresh &&
             (!w.base_crisis || my_power >= w.base_threat_power + 45)) ||
            all_in_no_eco || stale_push) {
            attack_mode_ = true;
            last_wave_switch_tick_ = static_cast<int>(w.tick);
        } else if (w.enemy_base_confirmed && my_power >= 50 && w.tick >= 650 && !w.base_crisis) {
            attack_mode_ = true;
            last_wave_switch_tick_ = static_cast<int>(w.tick);
        }
    } else {
        bool all_in_no_eco = (w.count_slaves() == 0 && w.credits < 300 && my_power >= 12 && w.tick > 500);
        if (!all_in_no_eco &&
            (my_power < 26 || (w.base_crisis && my_power < w.base_threat_power + 20)) &&
            w.tick - last_wave_switch_tick_ > 25) {
            attack_mode_ = false;
            last_wave_switch_tick_ = static_cast<int>(w.tick);
        }
    }

    const Pos stage = pick_staging_point(w);
    const Pos home = w.home_pos.valid() ? w.home_pos : w.rally;

    std::vector<const UnitInfo*> army;
    army.reserve(w.units.size());
    int front_sx = 0, front_sy = 0, front_cnt = 0;
    for (const auto& u : w.units) {
        if (book.unit_used(u.id)) continue;
        if (w.is_inside_friendly_war_factory(u)) continue;
        if (is_mcv(u.type) || is_harvester(u.type) || u.type == "SLAV" ||
            is_engineer(u.type) || u.type == "DISK") {
            continue;
        }
        army.push_back(&u);
        if (u.type == "LTNK" || u.type == "YTNK" || !is_yuri_native_unit(u.type)) {
            front_sx += u.pos.x;
            front_sy += u.pos.y;
            ++front_cnt;
        }
    }
    if (army.empty()) return;

    Pos front_center = (front_cnt > 0) ? Pos{front_sx / front_cnt, front_sy / front_cnt} : stage;

    std::sort(army.begin(), army.end(), [](const UnitInfo* a, const UnitInfo* b) {
        return unit_power_value(a->type) > unit_power_value(b->type);
    });

    // Unjam units that got bunched on the exact same tile (e.g., factory exit congestion)
    if (w.tick % 12 == 0) {
        std::unordered_map<int, int> tile_cnt;
        for (const UnitInfo* u : army) {
            int key = u->pos.y * kMapSize + u->pos.x;
            if (++tile_cnt[key] >= 3 && u->has_cap(kCapScatter) && !book.unit_used(u->id)) {
                book.add_req_self("scatter", u->id);
            }
        }
    }

    // Focus-fire tracker: concentrate volleys to kill enemy units fast without over-killing 10% HP infantry
    std::vector<int> focus_count(w.enemies.size(), 0);

    for (std::size_t idx = 0; idx < army.size(); ++idx) {
        if (book.full()) break;
        const UnitInfo& u = *army[idx];
        const bool is_vip = (u.type == "MIND" || u.type == "TELE" || u.type == "YURIPR" ||
                             u.type == "YURI" || u.type == "VIRUS");
        const bool is_stolen = !is_yuri_native_unit(u.type);

        // A. YURI / YURIPR Psychic Wave (deploy) if >=2 enemy infantry right next to them
        if (u.type == "YURI" || u.type == "YURIPR") {
            int close_inf = 0;
            for (const auto& e : w.enemies) {
                if ((e.category == "infantry" || is_infantry_type(e.type)) &&
                    !is_air_unit(e.type) && cheb(u.pos, e.pos) <= 3) {
                    ++close_inf;
                }
            }
            if (close_inf >= 2) {
                if (const ActionInfo* dep = w.find_unit_action(u.id, "deploy")) {
                    if (book.add_action(*dep)) continue;
                }
            }
        }

        // B. Wounded VIP survival kite (ONLY step back from point-blank enemy combat units
        //    when we have frontline tanks to retreat behind — never infinite ping-pong!)
        if (is_vip && u.health <= 35 && front_cnt >= 2 && w.tick % 3 == 0) {
            bool danger_close = false;
            for (const auto& e : w.enemies) {
                if (e.category == "building" || e.category == "defense" || e.type == "SLAV") continue;
                if (dist2(u.pos, e.pos) <= 16) {
                    danger_close = true;
                    break;
                }
            }
            if (danger_close && u.has_cap(kCapMarch)) {
                Pos safe = w.safe_nav_cell(u.pos, home, false);
                if (safe.valid() && dist2(u.pos, safe) > 9) {
                    if (book.add_req_cell("march", u.id, safe)) continue;
                }
            }
        }

        // C. Emergency Home Defense Check
        bool must_defend_home = false;
        if (w.base_under_attack && w.base_threat_pos.valid()) {
            int d_home2 = dist2(u.pos, home);
            if (!attack_mode_ || d_home2 <= 1600 || w.base_crisis) {
                must_defend_home = true;
            }
        }

        // D. HOLD THE LINE when !attack_mode_: NEVER chase lone scouts 25 tiles away into an ambush!
        if (!attack_mode_ && !is_stolen) {
            int d_home2 = dist2(u.pos, home);
            // If unit drifted too far from base while defending/staging, pull it right back!
            if (d_home2 > 289 && (!must_defend_home || dist2(u.pos, w.base_threat_pos) > 144)) {
                if (u.has_cap(kCapMarch) && w.tick % 3 == static_cast<int>(idx % 3)) {
                    Pos back = w.safe_nav_cell(u.pos, stage, false);
                    if (back.valid() && book.add_req_cell("march", u.id, back)) continue;
                }
            }
        }

        // E. Target Selection with strict defensive leash when !attack_mode_
        double engage_r = attack_mode_ ? 24.0 : 12.0;
        if (u.type == "TELE" || u.type == "VIRUS" || u.type == "YURIPR") engage_r += 4.0;
        if (must_defend_home) engage_r = std::max(engage_r, 22.0);

        int best_e_idx = -1;
        double best_sc = -1e18;

        for (int ei = 0; ei < static_cast<int>(w.enemies.size()); ++ei) {
            const EnemyInfo& e = w.enemies[ei];
            double dm = dist(u.pos, e.pos);
            if (dm > engage_r) continue;

            // STRICT DEFENSIVE LEASH: When staging (!attack_mode_), ONLY engage enemies within
            // 16 tiles of home_pos (inside YAGGUN/YAPSYT umbrella!) or 10 tiles of our miners!
            if (!attack_mode_ && !is_stolen) {
                if (is_civilian_garrison_building(e.type) && u.type != "TELE") continue;
                bool near_us = (dist2(e.pos, home) <= 256);  // within 16 tiles of home
                if (!near_us) {
                    for (const auto& b : w.buildings) {
                        if (is_capturable_tech_neutral(b.type)) continue;
                        if (dist2(b.pos, home) > 529 && b.type != "YAREFN") continue;
                        if (dist2(e.pos, b.pos) <= 100) {  // within 10 tiles of core building/YAREFN
                            near_us = true;
                            break;
                        }
                    }
                }
                if (!near_us && dm > 7.0) continue;
            }

            double sc = score_enemy_target(w, u, e);
            if (sc <= -1e8) continue;

            // Focus-fire coordination bonus (avoid wasting 10 shots on a dying soldier)
            if (u.type != "YURI" && u.type != "MIND" && u.type != "YURIPR") {
                int fc = focus_count[ei];
                int cap_focus = (e.category == "infantry") ? 2 : 5;
                if (fc > 0 && fc < cap_focus) sc += 22.0;
                else if (fc >= cap_focus && e.health <= 35) sc -= 35.0;
            } else {
                // Mind controllers should NEVER double-target the exact same enemy tank!
                if (focus_count[ei] > 0) sc -= 120.0;
            }

            if (sc > best_sc) {
                best_sc = sc;
                best_e_idx = ei;
            }
        }

        if (best_e_idx >= 0) {
            if (issue_attack_or_move(w, u, w.enemies[best_e_idx], book)) {
                focus_count[best_e_idx]++;
                continue;
            }
        }

        // F. Movement: Defend Base / Coordinated Attack Wave / Tight Staging Formation
        if (must_defend_home && w.base_threat_pos.valid()) {
            // If outnumbered and enemy is still > 10 tiles from our ConYard, anchor AT our turrets
            // (YAPSYT + YAGGUN) instead of charging 1 tank out alone to get farmed!
            Pos def_goal = w.base_threat_pos;
            if (my_power + 10 < w.base_threat_power && dist2(w.base_threat_pos, home) > 121) {
                def_goal = stage;
            }
            Pos nav = w.safe_nav_cell(u.pos, def_goal, false);
            if (nav.valid() && (w.tick % 2 == 0 || dist2(u.pos, nav) <= 36)) {
                if (u.has_cap(kCapAttackMarch)) book.add_req_cell("attack_march", u.id, nav);
                else if (u.has_cap(kCapMarch)) book.add_req_cell("march", u.id, nav);
            }
            continue;
        }

        if (attack_mode_ || is_stolen) {
            Pos obj = pick_attack_objective(w, u.pos, false, static_cast<int>(idx));
            // Keep squishy VIPs slightly behind our tank frontline while marching across map!
            if (is_vip && front_cnt >= 3 && dist2(u.pos, obj) > 144) {
                if (dist2(u.pos, obj) < dist2(front_center, obj)) {
                    obj = front_center;
                }
            }
            Pos nav = w.safe_nav_cell(u.pos, obj, false);
            if (nav.valid() && (w.tick % 4 == static_cast<int>(idx % 4) || dist2(u.pos, nav) <= 36)) {
                if (u.has_cap(kCapAttackMarch)) book.add_req_cell("attack_march", u.id, nav);
                else if (u.has_cap(kCapMarch)) book.add_req_cell("march", u.id, nav);
            }
        } else {
            Pos dest = stage;
            if (is_vip && home.valid()) {
                dest = {(stage.x * 2 + home.x) / 3, (stage.y * 2 + home.y) / 3};
                dest = w.safe_nav_cell(u.pos, dest, false);
            }
            if (dest.valid() && dist2(u.pos, dest) > 36 &&
                (w.tick % 5 == static_cast<int>(idx % 5))) {
                if (u.has_cap(kCapAttackMarch)) book.add_req_cell("attack_march", u.id, dest);
                else if (u.has_cap(kCapMarch)) book.add_req_cell("march", u.id, dest);
            }
        }
    }
}

}  // namespace overmind
