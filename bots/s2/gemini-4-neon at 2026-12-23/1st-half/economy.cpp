#include "bot_state.hpp"

#include <cmath>

namespace valkyrie {

namespace {

bool try_produce(const BotState& s, OrderBook& book, std::string_view type) {
    const ActionInfo* act = s.get_produce_action(type);
    if (!act) return false;
    if (!book.lane_free(act->category)) return false;
    if (s.lane_busy(act->category)) return false;
    return book.push_candidate_lane(*act);
}

Point nearest_explored_water_from(const BotState& s, Point from) {
    Point best{0, 0};
    int best_d2 = std::numeric_limits<int>::max();
    int xmin = std::max(0, from.x - 35);
    int xmax = std::min(MapMemory::kSide - 1, from.x + 35);
    int ymin = std::max(0, from.y - 35);
    int ymax = std::min(MapMemory::kSide - 1, from.y + 35);
    for (int y = ymin; y <= ymax; y += 2) {
        for (int x = xmin; x <= xmax; x += 2) {
            if (s.map.is_water(x, y)) {
                int d2 = dist2(from, {x, y});
                if (d2 < best_d2) { best_d2 = d2; best = {x, y}; }
            }
        }
    }
    return best;
}

int score_placement(const BotState& s, const ActionInfo& act) {
    Point p{act.x, act.y};
    Point enemy = s.primary_enemy_target();
    Point base = s.home_base.valid() ? s.home_base : s.initial_spawn;
    const std::string_view t = act.type;

    int score = 0;

    if (t == "GAYARD") {
        // Maximize open water around shipyard so ships never get trapped in coves, and keep near home island!
        int water_nearby = 0;
        for (int dy = -6; dy <= 6; dy += 2) {
            for (int dx = -6; dx <= 6; dx += 2) {
                if (s.map.is_water(p.x + dx, p.y + dy)) water_nearby++;
            }
        }
        score += water_nearby * 30;
        if (base.valid() && dist(p, base) > 26.0) score -= 4000;
        if (enemy.valid()) {
            score -= static_cast<int>(dist(p, enemy) * 3.0);
        }
        return score;
    }

    // If we are on an island map and do NOT yet have a GAYARD, chain buildings toward the nearest coast/water
    // (or toward center of map if water not yet explored) so GAYARD (Adjacent=12) becomes placeable!
    if (s.island_map && s.count_building("GAYARD") == 0 &&
        (t == "GAPOWR" || t == "GAPILE" || t == "GAAIRC" || t == "GAWEAP" || t == "GAPILL")) {
        Point coast = nearest_explored_water_from(s, base);
        Point goal = coast.valid() ? coast : Point{90, 90};
        score -= static_cast<int>(dist(p, goal) * 35.0);
        // Keep slight spacing from existing buildings
        for (const auto& b : s.buildings) {
            if (dist2(p, b.pos()) < 16) score -= 50;
        }
        return score;
    }

    if (t == "GAREFN") {
        // Place as close as possible to ore/gems!
        double best_ore = 1e9;
        for (const Point& g : s.map.gem_samples) {
            double d = dist(p, g) * 0.85;
            if (d < best_ore) best_ore = d;
        }
        for (const Point& o : s.map.ore_samples) {
            double d = dist(p, o);
            if (d < best_ore) best_ore = d;
        }
        if (best_ore < 1e8) {
            score -= static_cast<int>(best_ore * 40.0);
        }
        for (const auto& b : s.buildings) {
            if (b.type == "GAREFN" && dist2(p, b.pos()) < 36) score -= 80;
        }
        return score;
    }

    if (t == "GAPILL" || t == "ATESLA") {
        if (enemy.valid()) score -= static_cast<int>(dist(p, enemy) * 18.0);
        double db = dist(p, base);
        if (db < 4.0) score -= 100;
        if (db > 15.0) score -= 60;
        for (const auto& b : s.buildings) {
            if (is_base_defense(b.type) && dist2(p, b.pos()) < 16) score -= 90;
        }
        return score;
    }

    if (t == "NASAM") {
        if (enemy.valid()) score -= static_cast<int>(dist(p, enemy) * 6.0);
        for (const auto& b : s.buildings) {
            if (b.type == "GAAIRC" || b.type == "GACNST") score -= static_cast<int>(dist(p, b.pos()) * 4.0);
            if (b.type == "NASAM" && dist2(p, b.pos()) < 36) score -= 120;
        }
        return score;
    }

    // Keep factories and bases on our HOME island! (Never accidentally place GAWEAP on the central island around captured CAOILD!)
    if (s.island_map && s.home_base.valid() &&
        (t == "GAWEAP" || t == "GAPILE" || t == "GAAIRC" || t == "GATECH" || t == "GAPOWR" ||
         t == "GAWEAT" || t == "GACSPH" || t == "GAROBO" || t == "GAOREP")) {
        double d_home = dist(p, s.home_base);
        if (d_home > 24.0) score -= 5000;
    }

    if (t == "GAPOWR" || t == "GATECH" || t == "GAOREP" || t == "GAWEAT" || t == "GACSPH" || t == "GAROBO") {
        if (enemy.valid()) score += static_cast<int>(dist(p, enemy) * 14.0);
        score -= static_cast<int>(dist(p, base) * 4.0);
        for (const auto& b : s.buildings) {
            if (dist2(p, b.pos()) < 16) score -= 50;
        }
        return score;
    }

    if (t == "GAWEAP" || t == "GAPILE" || t == "GAAIRC") {
        if (enemy.valid()) {
            if (t == "GAAIRC") score += static_cast<int>(dist(p, enemy) * 8.0);
            else score -= static_cast<int>(dist(p, enemy) * 6.0);
        }
        for (const auto& b : s.buildings) {
            if (dist2(p, b.pos()) < 20) score -= 70;
        }
        return score;
    }

    return score;
}

void handle_mcv_deploy(BotState& s, OrderBook& book) {
    int conyards = s.count_building("GACNST");
    auto it = s.actions_by_kind.find("deploy");
    if (it != s.actions_by_kind.end()) {
        for (int idx : it->second) {
            const ActionInfo& act = s.actions[idx];
            auto uit = s.unit_by_id.find(act.unit);
            if (uit == s.unit_by_id.end()) continue;
            const UnitInfo& u = s.units[uit->second];
            if (!is_mcv(u.type)) continue;
            if (conyards == 0 || (s.frame - s.last_mcv_expand_frame > 300 && dist(u.pos(), s.home_base) > 18.0)) {
                book.push_candidate_actor(act);
            }
        }
    }

    if (conyards == 0) {
        for (const auto& u : s.units) {
            if (!is_mcv(u.type) || !book.actor_free(u.id)) continue;
            if (u.mission == "Unload") continue;
            auto mit = s.actions_by_unit.find(u.id);
            if (mit != s.actions_by_unit.end()) {
                for (int aidx : mit->second) {
                    if (s.actions[aidx].kind == "move") {
                        book.push_candidate_actor(s.actions[aidx]);
                        break;
                    }
                }
            }
        }
    }
}

void handle_placement_resume_and_unstick(BotState& s, OrderBook& book) {
    // Resume any paused production
    auto rit = s.actions_by_kind.find("resume");
    if (rit != s.actions_by_kind.end()) {
        for (int idx : rit->second) {
            book.push_candidate_lane(s.actions[idx]);
        }
    }

    // Track if a ready building (especially GAYARD) has NO valid placement!
    const ProdInfo* bprod = s.find_prod_category("building");
    bool has_building_place = false;
    auto pit = s.actions_by_kind.find("place");
    if (pit != s.actions_by_kind.end()) {
        for (int idx : pit->second) {
            if (s.actions[idx].category == "building") { has_building_place = true; break; }
        }
    }

    if (bprod && bprod->state == "ready" && !has_building_place) {
        if (s.yard_ready_since_frame < 0) s.yard_ready_since_frame = s.frame;
        // If GAYARD (or any building) is stuck ready with 0 placement options for > 180 frames (4s), CANCEL it
        // and mark yard_cancelled_need_expand so we build a coastal stepping building first!
        if (s.frame - s.yard_ready_since_frame >= 180) {
            auto cit = s.actions_by_kind.find("cancel");
            if (cit != s.actions_by_kind.end()) {
                for (int idx : cit->second) {
                    if (s.actions[idx].category == "building") {
                        if (book.push_candidate_lane(s.actions[idx])) {
                            if (bprod->type == "GAYARD") s.yard_cancelled_need_expand = true;
                            s.yard_ready_since_frame = -1;
                        }
                        break;
                    }
                }
            }
        }
    } else {
        s.yard_ready_since_frame = -1;
    }

    // Place ready buildings/defenses using best scored candidate
    if (pit == s.actions_by_kind.end()) return;

    std::unordered_map<std::string, int> best_idx_by_cat;
    std::unordered_map<std::string, int> best_score_by_cat;

    for (int idx : pit->second) {
        const ActionInfo& act = s.actions[idx];
        if (!act.has_xy || act.category.empty()) continue;
        if (!book.lane_free(act.category)) continue;
        int sc = score_placement(s, act);
        auto bit = best_score_by_cat.find(act.category);
        if (bit == best_score_by_cat.end() || sc > bit->second) {
            best_score_by_cat[act.category] = sc;
            best_idx_by_cat[act.category] = idx;
        }
    }

    for (const auto& [cat, idx] : best_idx_by_cat) {
        if (book.push_candidate_lane(s.actions[idx])) {
            if (s.actions[idx].type == "GAYARD") {
                s.yard_cancelled_need_expand = false;
            }
        }
    }
}

void handle_repair_and_emergency_sell(BotState& s, OrderBook& book) {
    auto sit = s.actions_by_kind.find("sell");
    if (sit != s.actions_by_kind.end()) {
        for (int idx : sit->second) {
            const ActionInfo& act = s.actions[idx];
            auto bit = s.building_by_id.find(act.unit);
            if (bit == s.building_by_id.end()) continue;
            const UnitInfo& b = s.buildings[bit->second];
            if (is_conyard(b.type) && s.count_building("GACNST") <= 1) continue;
            if (b.health <= 15 && book.actor_free(b.id)) {
                bool enemy_close = false;
                for (const auto& e : s.enemies) {
                    if (e.category != "building" && dist2(b.pos(), e.pos()) <= 10 * 10) {
                        enemy_close = true;
                        break;
                    }
                }
                if (enemy_close) book.push_candidate_actor(act);
            }
        }
    }

    if (s.credits < 350) return;
    auto rit = s.actions_by_kind.find("repair");
    if (rit == s.actions_by_kind.end()) return;

    std::vector<int> repairs = rit->second;
    std::sort(repairs.begin(), repairs.end(), [&](int a, int b) {
        auto prio = [&](int idx) {
            auto bit = s.building_by_id.find(s.actions[idx].unit);
            if (bit == s.building_by_id.end()) return 0;
            const auto& u = s.buildings[bit->second];
            if (is_conyard(u.type)) return 1000;
            if (is_superweapon_building(u.type)) return 950;
            if (u.type == "GAAIRC" || u.type == "GAWEAP" || u.type == "GAYARD" || u.type == "GATECH") return 850;
            if (u.type == "GAREFN" || is_base_defense(u.type)) return 750;
            return 500;
        };
        return prio(a) > prio(b);
    });

    int repaired = 0;
    for (int idx : repairs) {
        if (repaired >= 2) break;
        const ActionInfo& act = s.actions[idx];
        auto bit = s.building_by_id.find(act.unit);
        if (bit == s.building_by_id.end()) continue;
        const UnitInfo& b = s.buildings[bit->second];
        if (b.health <= 75 && book.actor_free(b.id)) {
            if (book.push_candidate_actor(act)) repaired++;
        }
    }
}

void set_factory_rallies(BotState& s, OrderBook& book) {
    if (s.frame - s.last_rally_set_frame < 900) return;
    if (!s.home_base.valid()) return;

    Point land_rally = s.rally_point();
    bool any_set = false;

    for (const auto& b : s.buildings) {
        if (!book.actor_free(b.id) || !b.has_cap("set_rally")) continue;
        if (b.type == "GAWEAP" || b.type == "GAPILE") {
            if (book.push_raw_actor(b.id, ra_arena::request::set_rally(s.tick, b.id, land_rally.x, land_rally.y))) {
                any_set = true;
            }
        } else if (b.type == "GAYARD") {
            Point enemy = s.primary_enemy_target();
            Point best = b.pos();
            int best_sc = -100000;
            for (int dy = -12; dy <= 12; dy += 2) {
                for (int dx = -12; dx <= 12; dx += 2) {
                    int nx = b.x + dx, ny = b.y + dy;
                    if (!MapMemory::in_bounds(nx, ny) || !s.map.is_water(nx, ny)) continue;
                    int d2 = dx * dx + dy * dy;
                    if (d2 < 25 || d2 > 144) continue;
                    int sc = -static_cast<int>(dist({nx, ny}, enemy) * 3.0);
                    if (sc > best_sc) { best_sc = sc; best = {nx, ny}; }
                }
            }
            if (best != b.pos()) {
                if (book.push_raw_actor(b.id, ra_arena::request::set_rally(s.tick, b.id, best.x, best.y))) {
                    any_set = true;
                }
            }
        }
    }
    if (any_set) s.last_rally_set_frame = s.frame;
}

int count_uncaptured_home_oils(const BotState& s) {
    int n = 0;
    for (const auto& ko : s.known_oils) {
        if (ko.last_owner != "own" && dist(ko.pos, s.home_base) <= 26.0) n++;
    }
    return n;
}

int count_uncaptured_remote_oils(const BotState& s) {
    int n = 0;
    for (const auto& ko : s.known_oils) {
        if (ko.last_owner != "own" && dist(ko.pos, s.home_base) > 26.0) n++;
    }
    return n;
}

// Check whether any own building is within 13 cells of an explored water cell!
bool have_water_in_build_radius(const BotState& s) {
    for (const auto& b : s.buildings) {
        int xmin = std::max(0, b.x - 13), xmax = std::min(MapMemory::kSide - 1, b.x + 13);
        int ymin = std::max(0, b.y - 13), ymax = std::min(MapMemory::kSide - 1, b.y + 13);
        for (int y = ymin; y <= ymax; y += 2) {
            for (int x = xmin; x <= xmax; x += 2) {
                if (s.map.is_water(x, y) && dist2(b.pos(), {x, y}) <= 12 * 12) {
                    return true;
                }
            }
        }
    }
    return false;
}

void build_buildings_battle(BotState& s, OrderBook& book) {
    if (s.lane_busy("building") || !book.lane_free("building")) return;

    const int powr = s.count_building("GAPOWR");
    const int pile = s.count_building("GAPILE");
    const int refn = s.count_building("GAREFN");
    const int weap = s.count_building("GAWEAP");
    const int airc = s.count_building("GAAIRC");
    const int tech = s.count_building("GATECH");
    const int orep = s.count_building("GAOREP");
    const int robo = s.count_building("GAROBO");
    const int csph = s.count_building("GACSPH");
    const int weat = s.count_building("GAWEAT");
    const int dept = s.count_building("GADEPT");
    const int cmin = s.count_unit("CMIN");

    if (powr == 0) { try_produce(s, book, "GAPOWR"); return; }
    if (s.low_power || s.power_output < s.power_drain + 50) {
        if (try_produce(s, book, "GAPOWR")) return;
    }

    // GRANDMASTER BATTLE BOOM + TECH:
    // 1. Power -> Ref1 -> Barracks -> WarFac1 -> Ref2 -> AirHQ1 -> Tech -> Purifier (+25% eco!) -> WarFac2 -> AirHQ2 -> Weather!
    // Cap refineries at 3 (don't waste $2000 on 4th ref when credits < 2500!) so our 6 Chrono Miners feed continuous Prism+Mirage+BEAG production!
    if (refn == 0) { try_produce(s, book, "GAREFN"); return; }
    if (pile == 0) { try_produce(s, book, "GAPILE"); return; }
    if (weap == 0) { try_produce(s, book, "GAWEAP"); return; }
    if (refn < 2) { try_produce(s, book, "GAREFN"); return; }
    if (airc == 0) { try_produce(s, book, "GAAIRC"); return; }
    if (tech == 0) {
        if (s.power_output < s.power_drain + 110) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GATECH")) return;
    }
    if (orep == 0 && tech > 0) {
        if (s.power_output < s.power_drain + 210) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GAOREP")) return;
    }
    if (refn < 3 && orep > 0 && cmin >= 4 && s.credits >= 800) {
        if (try_produce(s, book, "GAREFN")) return;
    }
    if (weap < 2 && orep > 0 && s.credits >= 1200) {
        if (try_produce(s, book, "GAWEAP")) return;
    }
    if (airc < 2 && weap >= 2 && s.credits >= 1200) {
        if (try_produce(s, book, "GAAIRC")) return;
    }
    if (s.enemy_is_yuri && robo == 0 && tech > 0) {
        if (s.power_output < s.power_drain + 110) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GAROBO")) return;
    }
    if (tech > 0 && weat == 0 && orep > 0 && weap >= 2 && s.frame >= 14000 && s.credits >= 2500) {
        if (s.power_output < s.power_drain + 210) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GAWEAT")) return;
    }
    if (tech > 0 && airc < 3 && weat > 0 && s.credits >= 3000) {
        if (try_produce(s, book, "GAAIRC")) return;
    }
    if (tech > 0 && csph == 0 && weat > 0 && s.credits >= 3500) {
        if (s.power_output < s.power_drain + 210) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GACSPH")) return;
    }
    if (dept == 0 && weap >= 2 && s.credits >= 2200) {
        try_produce(s, book, "GADEPT");
    }
}

void build_buildings_meatgrind(BotState& s, OrderBook& book) {
    if (s.lane_busy("building") || !book.lane_free("building")) return;

    const int powr = s.count_building("GAPOWR");
    const int pile = s.count_building("GAPILE");
    const int refn = s.count_building("GAREFN");
    const int weap = s.count_building("GAWEAP");
    const int airc = s.count_building("GAAIRC");
    const int dept = s.count_building("GADEPT");

    if (powr == 0) { try_produce(s, book, "GAPOWR"); return; }
    if (s.low_power || s.power_output < s.power_drain + 50) {
        if (try_produce(s, book, "GAPOWR")) return;
    }

    // GRANDMASTER MEATGRIND:
    // Power -> Barracks -> Ref1 -> WarFac1 -> Ref2 -> AirHQ1 (Korea BEAG!) -> WarFac2 -> AirHQ2 (8 BEAGs!) -> Ref3!
    // Never gate buildings on high lump-sum cash because RA2 pays incrementally!
    if (pile == 0) { try_produce(s, book, "GAPILE"); return; }
    if (refn == 0) { try_produce(s, book, "GAREFN"); return; }
    if (weap == 0) { try_produce(s, book, "GAWEAP"); return; }
    if (refn < 2) { try_produce(s, book, "GAREFN"); return; }
    if (airc == 0) { try_produce(s, book, "GAAIRC"); return; }
    if (weap < 2) { try_produce(s, book, "GAWEAP"); return; }
    if (airc < 2) { try_produce(s, book, "GAAIRC"); return; }
    if (refn < 3 && s.frame >= 6500) { try_produce(s, book, "GAREFN"); return; }
    if (airc < 3 && s.count_unit("BEAG") >= 7 && s.credits >= 1800) {
        if (try_produce(s, book, "GAAIRC")) return;
    }
    if (dept == 0 && s.credits >= 2500 && s.frame >= 9000) {
        try_produce(s, book, "GADEPT");
    }
}

void build_buildings_navalwar(BotState& s, OrderBook& book) {
    if (s.lane_busy("building") || !book.lane_free("building")) return;

    const int powr = s.count_building("GAPOWR");
    const int pile = s.count_building("GAPILE");
    const int refn = s.count_building("GAREFN");
    const int yard = s.count_building("GAYARD");
    const int airc = s.count_building("GAAIRC");
    const int weap = s.count_building("GAWEAP");
    const int tech = s.count_building("GATECH");
    const int robo = s.count_building("GAROBO");
    const int orep = s.count_building("GAOREP");

    if (powr == 0) { try_produce(s, book, "GAPOWR"); return; }
    if (s.low_power || s.power_output < s.power_drain + 50) {
        if (try_produce(s, book, "GAPOWR")) return;
    }

    // XTsunami: Build Power -> Barracks -> Ref1 -> AirHQ1 (BEAG works immediately even before coast is reached!) ->
    // Chain toward coast & place GAYARD ONLY once water is within build radius!
    if (pile == 0) { try_produce(s, book, "GAPILE"); return; }
    if (refn == 0) { try_produce(s, book, "GAREFN"); return; }
    if (airc == 0) { try_produce(s, book, "GAAIRC"); return; }

    // If GAYARD is not yet built:
    if (yard == 0) {
        if (have_water_in_build_radius(s) && !s.yard_cancelled_need_expand) {
            if (try_produce(s, book, "GAYARD")) return;
        }
        // Build toward the coast to extend build radius AND unlock tech!
        if (weap == 0) {
            if (try_produce(s, book, "GAWEAP")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (refn < 2) {
            if (try_produce(s, book, "GAREFN")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (powr < 3) {
            if (try_produce(s, book, "GAPOWR")) { s.yard_cancelled_need_expand = false; return; }
        }
        // Retry GAYARD after expanding!
        if (have_water_in_build_radius(s)) {
            if (try_produce(s, book, "GAYARD")) { s.yard_cancelled_need_expand = false; return; }
        }
    }

    if (refn < 2) { try_produce(s, book, "GAREFN"); return; }
    if (weap == 0) { try_produce(s, book, "GAWEAP"); return; }

    if (tech == 0 && s.power_output < s.power_drain + 110) {
        if (try_produce(s, book, "GAPOWR")) return;
    }
    if (tech == 0) {
        if (try_produce(s, book, "GATECH")) return;
    }
    if (tech > 0 && orep == 0) {
        if (s.power_output < s.power_drain + 210) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GAOREP")) return;
    }
    if (airc < 2) {
        if (try_produce(s, book, "GAAIRC")) return;
    }
    if (robo == 0 && weap > 0) {
        if (s.power_output < s.power_drain + 110) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GAROBO")) return;
    }
    if (airc < 3 && s.credits >= 1800 && s.frame >= 9000) {
        if (try_produce(s, book, "GAAIRC")) return;
    }
    if (yard < 2 && yard > 0 && s.credits >= 2200 && s.frame >= 10000) {
        try_produce(s, book, "GAYARD");
    }
}

void build_buildings_megawealth(BotState& s, OrderBook& book) {
    if (s.lane_busy("building") || !book.lane_free("building")) return;

    const int powr = s.count_building("GAPOWR");
    const int pile = s.count_building("GAPILE");
    const int yard = s.count_building("GAYARD");
    const int airc = s.count_building("GAAIRC");
    const int weap = s.count_building("GAWEAP");
    const int tech = s.count_building("GATECH");
    const int robo = s.count_building("GAROBO");
    const int weat = s.count_building("GAWEAT");
    const int own_oils = s.count_building("CAOILD");

    if (powr == 0) { try_produce(s, book, "GAPOWR"); return; }
    if (s.low_power || s.power_output < s.power_drain + 45) {
        if (try_produce(s, book, "GAPOWR")) return;
    }

    // XMP10S4 Megawealth:
    // 1. Power -> Barracks (1 ADOG to reveal coast + 3 Engineers for center 6 oils!)
    // 2. AirHQ ($1000) placed toward coast -> unlocks BEAG + JUMPJET + extends build radius toward water!
    // 3. GAYARD once coast is explored & in build radius -> IMMEDIATELY build LCRF ($900) BEFORE spending cash on BEAGs!
    // Total before LCRF launches: GAPOWR(800) + GAPILE(500) + ADOG(200) + 3xENG(1500) + GAAIRC(1000) + GAYARD(1000) + LCRF(900) = $5,900!
    // That leaves $4,100 CASH IN BANK while 3 Engineers sail to capture +$6,000 central oils!
    if (pile == 0) { try_produce(s, book, "GAPILE"); return; }
    if (airc == 0) { try_produce(s, book, "GAAIRC"); return; }

    // If enemy has heavy naval presence attacking our shipyard (or shipyard was recently killed), build 1-2 DEST or BEAGs
    // before blindly re-spending $1000 on an undefended GAYARD!
    if (yard == 0 && s.frame >= 6000 && s.count_unit("BEAG") < 2 && s.credits < 2200) {
        // Let aircraft rebuild first to kill enemy subs/ships before placing another shipyard!
    } else if (yard == 0) {
        if (have_water_in_build_radius(s) && !s.yard_cancelled_need_expand) {
            if (try_produce(s, book, "GAYARD")) return;
        }
        if (powr < 2 && s.frame >= 1500) {
            if (try_produce(s, book, "GAPOWR")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (weap == 0 && s.frame >= 2400 && !have_water_in_build_radius(s)) {
            if (try_produce(s, book, "GAWEAP")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (have_water_in_build_radius(s)) {
            if (try_produce(s, book, "GAYARD")) { s.yard_cancelled_need_expand = false; return; }
        }
    }

    if (airc < 2 && (own_oils >= 2 || s.credits >= 3200) && s.count_unit("BEAG") >= 2) {
        if (try_produce(s, book, "GAAIRC")) return;
    }
    if (weap == 0 && (own_oils >= 2 || s.credits >= 3500) && s.frame >= 3500) {
        if (try_produce(s, book, "GAWEAP")) return;
    }
    if (weap > 0 && tech == 0 && (own_oils >= 3 || s.credits >= 3200)) {
        if (s.power_output < s.power_drain + 110) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GATECH")) return;
    }
    if (weap > 0 && robo == 0 && own_oils >= 2 && s.credits >= 1800) {
        if (s.power_output < s.power_drain + 110) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GAROBO")) return;
    }
    if (tech > 0 && weat == 0 && own_oils >= 3 && s.credits >= 5200) {
        if (s.power_output < s.power_drain + 210) {
            if (try_produce(s, book, "GAPOWR")) return;
        }
        if (try_produce(s, book, "GAWEAT")) return;
    }
}

void build_defenses(BotState& s, OrderBook& book) {
    if (s.lane_busy("defense") || !book.lane_free("defense")) return;

    const int pill = s.count_building("GAPILL");
    const int sam = s.count_building("NASAM");
    const int prism = s.count_building("ATESLA");
    const bool have_airc = s.has_building("GAAIRC");

    // On island maps when trying to reach water for GAYARD, a $500 GAPILL placed toward water extends build radius by 8+ cells!
    if (s.island_map && s.count_building("GAYARD") == 0 && s.has_building("GAPILE") &&
        !have_water_in_build_radius(s) && pill < 2 && s.credits >= 600 && s.frame >= 1100) {
        if (try_produce(s, book, "GAPILL")) { s.yard_cancelled_need_expand = false; return; }
    }

    if (s.mode == GameMode::Megawealth) {
        if (sam < 1 && (s.enemy_air_threat > 0 || (s.count_building("CAOILD") >= 2 && s.credits >= 2200))) {
            if (s.power_output >= s.power_drain + 60) try_produce(s, book, "NASAM");
        } else if (sam < 2 && s.enemy_air_threat >= 2 && s.credits >= 2000 && s.power_output >= s.power_drain + 60) {
            try_produce(s, book, "NASAM");
        }
        return;
    }

    if (s.mode == GameMode::Meatgrind) {
        // 2-3 early Pillboxes placed forward shred brutal AI's early Conscript/Dog/Drone/Rhino waves!
        int want_pill = (s.early_rush_defense || s.threat_near_base >= 2) ? 3 : (s.frame >= 1200 ? 2 : 1);
        if (pill < want_pill && s.credits >= 200 && s.has_building("GAREFN")) {
            if (try_produce(s, book, "GAPILL")) return;
        }
        if ((s.enemy_is_korea || s.enemy_air_threat > 0) && sam < 2 && s.credits >= 600 &&
            s.power_output >= s.power_drain + 60) {
            try_produce(s, book, "NASAM");
        }
        return;
    }

    if (s.mode == GameMode::Navalwar) {
        if (sam < 1 && have_airc && s.credits >= 1600 && s.power_output >= s.power_drain + 60) {
            if (try_produce(s, book, "NASAM")) return;
        }
        if (sam < 2 && s.enemy_air_threat >= 2 && s.credits >= 1800 && s.power_output >= s.power_drain + 60) {
            if (try_produce(s, book, "NASAM")) return;
        }
        if (prism < 1 && have_airc && s.frame >= 4500 && s.credits >= 2500 && s.power_output >= s.power_drain + 90) {
            try_produce(s, book, "ATESLA");
        }
        return;
    }

    // Battle: build 2 Pillboxes early after Ref1 to shred early Conscript/Engineer/Drone/Dog rushes!
    int want_pill = (s.early_rush_defense || s.enemy_inf_threat >= 3 || s.frame >= 1800) ? 2 : 1;
    if (pill < want_pill && s.credits >= 600 && s.has_building("GAREFN")) {
        if (try_produce(s, book, "GAPILL")) return;
    }
    if ((s.enemy_air_threat > 0 || s.enemy_is_korea || (have_airc && s.frame > 6000)) &&
        sam < (s.enemy_air_threat >= 3 ? 2 : 1) && s.credits >= 1500 && s.power_output >= s.power_drain + 60) {
        if (try_produce(s, book, "NASAM")) return;
    }
    if (have_airc && prism < 2 && s.frame >= 6500 && s.credits >= 2600 && s.power_output >= s.power_drain + 90) {
        try_produce(s, book, "ATESLA");
    }
}

void build_aircraft(BotState& s, OrderBook& book) {
    if (s.lane_busy("aircraft") || !book.lane_free("aircraft")) return;
    int airc = s.count_building("GAAIRC");
    if (airc == 0) return;

    int beags = s.count_unit("BEAG");
    int max_beags = std::min(12, airc * 4);
    if (beags >= max_beags) return;

    // In Megawealth: DO NOT spend cash on BEAG until LCRF (or SHAD) is built & sailing for oils!
    if (s.mode == GameMode::Megawealth && s.count_building("CAOILD") < 2) {
        if (s.count_unit("LCRF") == 0 && s.count_unit("SHAD") == 0 && s.credits < 2600) return;
        if (beags >= 2 && s.credits < 1800) return;
    }

    // In Navalwar: keep modest cushion for CARRIER once GATECH is up and we have < 2 Carriers!
    if (s.mode == GameMode::Navalwar && s.has_building("GATECH") &&
        s.count_unit("CARRIER") < 2 && beags >= 4 && s.credits < 1500) {
        return;
    }

    // In Battle: don't rebuild BEAGs into heavy enemy AA if we are low on cash (< 1200) and have GATECH — spend on Prism+Mirage!
    if (s.mode == GameMode::Battle && s.has_building("GATECH") && beags >= 4 && s.credits < 1800) {
        return;
    }
    if (s.mode == GameMode::Battle && s.has_building("GATECH") && s.total_beags_lost >= 6 && s.credits < 2200) {
        return;
    }

    // RA2 pays incrementally! Start building BEAG as soon as we have 250+ credits (never stall at 1100!)
    if (s.credits >= 250) {
        try_produce(s, book, "BEAG");
    }
}

void build_naval(BotState& s, OrderBook& book) {
    if (s.lane_busy("naval") || !book.lane_free("naval")) return;
    if (!s.has_building("GAYARD")) return;

    const int dest = s.count_unit("DEST");
    const int aegis = s.count_unit("AEGIS");
    const int carrier = s.count_unit("CARRIER");
    const int dlph = s.count_unit("DLPH");
    const int lcrf = s.count_unit("LCRF");
    const bool have_tech = s.has_building("GATECH");
    const bool have_airc = s.has_building("GAAIRC");

    if (s.mode == GameMode::Megawealth) {
        int remote_oils = count_uncaptured_remote_oils(s);
        if (lcrf == 0 && remote_oils > 0 && s.credits >= 200) {
            if (try_produce(s, book, "LCRF")) return;
        }
        if (dest < 2 && s.credits >= 250) {
            if (try_produce(s, book, "DEST")) return;
        }
        if (have_airc && aegis < 1 && (s.enemy_air_threat > 0 || s.enemy_is_soviet) && s.credits >= 300) {
            if (try_produce(s, book, "AEGIS")) return;
        }
        if (have_tech && carrier < 3 && s.credits >= 400) {
            if (try_produce(s, book, "CARRIER")) return;
        }
        if (have_airc && aegis < 2 && (carrier >= 1 || s.enemy_air_threat >= 2) && s.credits >= 300) {
            if (try_produce(s, book, "AEGIS")) return;
        }
        if (dest < 5 && s.credits >= 300) {
            try_produce(s, book, "DEST");
        }
        return;
    }

    // Navalwar (XTsunami): Carriers (range 25!) are the ultimate island-siege game-ender!
    // Because RA2 pays incrementally, queue CARRIER immediately once GATECH is up & credits >= 350!
    if (have_tech && carrier < 3 && dest >= 2 && s.credits >= 350) {
        if (try_produce(s, book, "CARRIER")) return;
    }
    if (dest < 3 && s.credits >= 200) {
        if (try_produce(s, book, "DEST")) return;
    }
    if (have_airc && aegis < 1 && s.credits >= 250) {
        if (try_produce(s, book, "AEGIS")) return;
    }
    if (have_tech && carrier < 4 && s.credits >= 350) {
        if (try_produce(s, book, "CARRIER")) return;
    }
    if (have_airc && aegis < 2 && (carrier >= 1 || s.enemy_air_threat > 0 || s.enemy_is_soviet || s.enemy_is_yuri) &&
        s.credits >= 300) {
        if (try_produce(s, book, "AEGIS")) return;
    }
    if (lcrf == 0 && count_uncaptured_remote_oils(s) >= 2 && s.frame >= 4500 && s.credits >= 400) {
        if (try_produce(s, book, "LCRF")) return;
    }
    if (have_tech && dlph < 3 && s.enemy_naval_threat >= 2 && s.credits >= 250) {
        if (try_produce(s, book, "DLPH")) return;
    }
    if (dest < 6 && s.credits >= 300) {
        if (try_produce(s, book, "DEST")) return;
    }
    if (have_airc && aegis < 3 && s.credits >= 300) {
        try_produce(s, book, "AEGIS");
    }
}

void build_vehicles(BotState& s, OrderBook& book) {
    if (s.lane_busy("vehicle") || !book.lane_free("vehicle")) return;
    if (!s.has_building("GAWEAP")) return;

    const int cmin = s.count_unit("CMIN");
    const int mtnk = s.count_unit("MTNK");
    const int fv = s.count_unit("FV");
    const int sref = s.count_unit("SREF");
    const int mgtk = s.count_unit("MGTK");
    const int robo = s.count_unit("ROBO");
    const int bfrt = s.count_unit("BFRT");
    const int refn = s.count_building("GAREFN");
    const bool have_tech = s.has_building("GATECH");
    const bool have_robo = s.has_building("GAROBO");

    if (s.mode == GameMode::Megawealth) {
        // SHAD Nighthawk air transport can ferry Engineers to center 6 oils even without Shipyard!
        if (s.count_unit("SHAD") == 0 && s.count_unit("LCRF") == 0 && count_uncaptured_remote_oils(s) >= 2 && s.credits >= 1000) {
            if (try_produce(s, book, "SHAD")) return;
        }
        if (fv < 1 && s.enemy_air_threat > 0 && s.credits >= 1200) {
            if (try_produce(s, book, "FV")) return;
        }
        if (have_robo && !s.low_power && robo < 10 && s.credits >= 900) {
            if (try_produce(s, book, "ROBO")) return;
        }
        return;
    }

    if (s.mode == GameMode::Navalwar) {
        int want_cmin = std::min(4, std::max(3, refn * 2));
        if (refn > 0 && cmin < want_cmin && s.credits >= 200) {
            if (try_produce(s, book, "CMIN")) return;
        }
        if (fv < 2 && s.credits >= 200) {
            if (try_produce(s, book, "FV")) return;
        }
        if (have_robo && !s.low_power && robo < 12 && s.credits >= 200) {
            if (try_produce(s, book, "ROBO")) return;
        }
        if (have_tech && bfrt < 1 && s.threat_near_base > 0 && s.credits >= 1000) {
            try_produce(s, book, "BFRT");
        }
        return;
    }

    // Land modes: Battle & Meatgrind
    // Build 4-5 Chrono Miners smoothly (cap at 5 so we don't starve tanks!), then focus 100% on Prism+Mirage+IFV!
    int combat = mtnk + fv + sref + mgtk + robo;
    int want_cmin = (s.mode == GameMode::Battle) ? std::min(5, std::max(3, refn + 2))
                                                 : std::min(4, std::max(3, refn + 1));
    if (refn > 0 && cmin < 2 && s.credits >= 200) {
        if (try_produce(s, book, "CMIN")) return;
    }
    if (refn > 0 && cmin < want_cmin && combat >= 2 && !s.early_rush_defense && s.credits >= 250) {
        if (try_produce(s, book, "CMIN")) return;
    }

    if (s.mode == GameMode::Meatgrind) {
        // Reserve modest cash for BEAG only if we already have >= 3 tanks
        if (s.has_building("GAAIRC") && s.count_unit("BEAG") < std::min(4, s.count_building("GAAIRC") * 4) &&
            combat >= 3 && s.credits < 400) {
            return;
        }
        int want_fv_ratio = (s.enemy_is_korea || s.enemy_air_threat > 0) ? 2 : 4;
        if ((fv == 0 || (fv * want_fv_ratio < mtnk)) && s.credits >= 150) {
            if (try_produce(s, book, "FV")) return;
        }
        if (s.credits >= 150) {
            try_produce(s, book, "MTNK");
        }
        return;
    }

    // Battle mode: SREF Prism Tanks (range 10, destroys Teslas/Flak/buildings!) + MGTK Mirage Tanks (shreds Rhinos/inf!) + FV AA!
    if (have_tech) {
        int want_fv = std::max(2, combat / 5 + (s.enemy_air_threat > 0 ? 2 : 0));
        if (fv < want_fv && s.credits >= 150) {
            if (try_produce(s, book, "FV")) return;
        }
        if (s.enemy_is_yuri && have_robo && !s.low_power && robo < 4 && s.credits >= 150) {
            if (try_produce(s, book, "ROBO")) return;
        }
        if (sref <= mgtk && s.credits >= 150) {
            if (try_produce(s, book, "SREF")) return;
        }
        if (s.credits >= 150) {
            if (try_produce(s, book, "MGTK")) return;
        }
        if (s.credits >= 150) {
            try_produce(s, book, "SREF");
        }
        return;
    }

    // Pre-GATECH Battle
    if ((fv == 0 && mtnk >= 1) || (fv < 2 && mtnk >= 3) || (s.enemy_air_threat > 0 && fv < 4)) {
        if (s.credits >= 150 && try_produce(s, book, "FV")) return;
    }
    if (s.credits >= 150) {
        try_produce(s, book, "MTNK");
    }
}

void build_infantry(BotState& s, OrderBook& book) {
    if (s.lane_busy("infantry") || !book.lane_free("infantry")) return;
    if (!s.has_building("GAPILE")) return;

    const int eng = s.count_unit("ENGINEER");
    const int dog = s.count_unit("ADOG");
    const int e1 = s.count_unit("E1");
    const int ggi = s.count_unit("GGI");
    const int jj = s.count_unit("JUMPJET");
    const int ghost = s.count_unit("GHOST");
    const int tany = s.count_unit("TANY");
    const bool have_airc = s.has_building("GAAIRC");
    const bool have_tech = s.has_building("GATECH");

    if (s.mode == GameMode::Megawealth) {
        // 1st unit: 1 ADOG ($200) to immediately explore the island coastline so GAYARD can be placed!
        if (dog < 1 && s.count_building("GAYARD") == 0 && s.frame < 2500 && s.credits >= 200) {
            if (try_produce(s, book, "ADOG")) return;
        }
        int remote_oils = count_uncaptured_remote_oils(s);
        int want_eng = std::min(3, remote_oils);
        if (eng < want_eng && s.credits >= 500 && (s.count_building("CAOILD") < 4 || s.count_unit("LCRF") > 0 || s.count_unit("SHAD") > 0)) {
            if (try_produce(s, book, "ENGINEER")) return;
        }
        if (ggi < 2 && s.credits >= 900) {
            if (try_produce(s, book, "GGI")) return;
        }
        if (have_airc && jj < 6 && s.credits >= 1200 && (s.count_unit("LCRF") > 0 || s.count_unit("SHAD") > 0 || s.count_building("CAOILD") >= 2)) {
            if (try_produce(s, book, "JUMPJET")) return;
        }
        if (have_tech && tany == 0 && s.credits >= 2500) {
            if (try_produce(s, book, "TANY")) return;
        }
        if (have_airc && ghost < 2 && s.credits >= 2200 && s.count_building("CAOILD") >= 3) {
            try_produce(s, book, "GHOST");
        }
        return;
    }

    if (s.mode == GameMode::Navalwar) {
        // Immediately capture the 2 home island Oil Derricks (+2000 instant cash!)
        int home_oils = count_uncaptured_home_oils(s);
        if (eng < std::min(2, home_oils) && s.credits >= 500) {
            if (try_produce(s, book, "ENGINEER")) return;
        }
        // Train 1 ADOG to reveal the home island coastline so GAYARD can be placed!
        if (dog < 1 && s.count_building("GAYARD") == 0 && s.frame < 3000 && s.credits >= 200) {
            if (try_produce(s, book, "ADOG")) return;
        }
        if (s.count_unit("LCRF") > 0 && count_uncaptured_remote_oils(s) > 0 && eng < 2 && s.credits >= 1200) {
            if (try_produce(s, book, "ENGINEER")) return;
        }
        if (ggi < 3 && s.credits >= 800) {
            if (try_produce(s, book, "GGI")) return;
        }
        if (have_tech && tany == 0 && s.credits >= 2400) {
            if (try_produce(s, book, "TANY")) return;
        }
        if (have_airc && ghost < 2 && s.frame >= 5000 && s.credits >= 2200) {
            try_produce(s, book, "GHOST");
        }
        return;
    }

    if (s.mode == GameMode::Meatgrind) {
        if (dog < 2 && s.frame < 4000 && !s.enemy_base_found && s.credits >= 200) {
            if (try_produce(s, book, "ADOG")) return;
        }
        // Only train E1 early (for pyramid garrison & early anti-infantry defense), NOT endlessly into Iraq Desolators!
        if (e1 < 4 && s.frame < 5000 && s.credits >= 400) {
            if (try_produce(s, book, "E1")) return;
        }
        // GGIs are great vs tanks/air, keep up to 4 when cash is healthy (don't starve BEAG/Tank production!)
        int want_ggi = s.early_rush_defense ? 6 : 4;
        if (ggi < want_ggi && s.credits >= 1200) {
            if (try_produce(s, book, "GGI")) return;
        }
        return;
    }

    // Battle mode: 2 Dogs -> 3 E1 -> 3 GGI -> Rocketeers once eco is rich!
    // Never spam GGI endlessly when we have War Factory & Prism/Mirage tanks!
    if (dog < 2 && s.frame < 4000 && !s.enemy_base_found && s.credits >= 200) {
        if (try_produce(s, book, "ADOG")) return;
    }
    if (e1 < 3 && s.frame < 3500 && s.credits >= 200) {
        if (try_produce(s, book, "E1")) return;
    }
    if (ggi < (s.early_rush_defense ? 6 : 3) && s.frame < 9000 && s.credits >= 300) {
        if (try_produce(s, book, "GGI")) return;
    }
    if (have_airc && jj < 5 && s.frame >= 8000 && s.credits >= 1500) {
        if (try_produce(s, book, "JUMPJET")) return;
    }
    if (have_tech && tany == 0 && s.frame >= 10000 && s.credits >= 2200) {
        try_produce(s, book, "TANY");
    }
}

}  // namespace

void run_economy_and_production(BotState& s, OrderBook& book) {
    handle_mcv_deploy(s, book);
    handle_placement_resume_and_unstick(s, book);
    handle_repair_and_emergency_sell(s, book);

    switch (s.mode) {
        case GameMode::Meatgrind:  build_buildings_meatgrind(s, book); break;
        case GameMode::Navalwar:   build_buildings_navalwar(s, book); break;
        case GameMode::Megawealth: build_buildings_megawealth(s, book); break;
        case GameMode::Battle:
        case GameMode::Unknown:
        default:                   build_buildings_battle(s, book); break;
    }

    build_defenses(s, book);

    if (s.mode == GameMode::Megawealth || s.mode == GameMode::Navalwar) {
        build_infantry(s, book);
        build_naval(s, book);
        build_aircraft(s, book);
        build_vehicles(s, book);
    } else {
        build_aircraft(s, book);
        build_vehicles(s, book);
        build_infantry(s, book);
        build_naval(s, book);
    }

    set_factory_rallies(s, book);
}

}  // namespace valkyrie
