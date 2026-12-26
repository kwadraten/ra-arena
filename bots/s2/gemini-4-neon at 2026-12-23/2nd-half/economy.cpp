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
    int xmin = std::max(0, from.x - 36);
    int xmax = std::min(MapMemory::kSide - 1, from.x + 36);
    int ymin = std::max(0, from.y - 36);
    int ymax = std::min(MapMemory::kSide - 1, from.y + 36);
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

bool have_water_in_build_radius(const BotState& s) {
    for (const auto& b : s.buildings) {
        if (s.home_base.valid() && dist(b.pos(), s.home_base) > 28.0) continue;
        int xmin = std::max(0, b.x - 13), xmax = std::min(MapMemory::kSide - 1, b.x + 13);
        int ymin = std::max(0, b.y - 13), ymax = std::min(MapMemory::kSide - 1, b.y + 13);
        for (int y = ymin; y <= ymax; y += 2) {
            for (int x = xmin; x <= xmax; x += 2) {
                if (s.map.is_water(x, y) && dist2(b.pos(), {x, y}) <= 12 * 12) return true;
            }
        }
    }
    return false;
}

int count_uncaptured_home_oils(const BotState& s) {
    int n = 0;
    for (const auto& ko : s.known_oils) {
        if (ko.last_owner != "own" && dist(ko.pos, s.home_base) <= 24.0) n++;
    }
    return n;
}

int count_uncaptured_remote_oils(const BotState& s) {
    int n = 0;
    for (const auto& ko : s.known_oils) {
        if (ko.last_owner != "own" && dist(ko.pos, s.home_base) > 24.0) n++;
    }
    return n;
}

int score_placement(const BotState& s, const ActionInfo& act) {
    Point p{act.x, act.y};
    Point enemy = s.primary_enemy_target();
    Point base = s.home_base.valid() ? s.home_base : s.initial_spawn;
    const std::string_view t = act.type;
    int score = 0;

    if (t == "NAYARD") {
        // Place Shipyard on open water near home island, STRONGLY preferring the INNER side facing map_center!
        // On Megawealth wp2 (44,87), bias strongly toward `(43, 73)` (north shore, distance 13 from NACNST!) so NAYARD
        // places IMMEDIATELY at frame 1280 without waiting for building-chaining!
        int water_nearby = 0;
        for (int dy = -6; dy <= 6; dy += 2) {
            for (int dx = -6; dx <= 6; dx += 2) {
                if (s.map.is_water(p.x + dx, p.y + dy)) water_nearby++;
            }
        }
        score += water_nearby * 20;
        if (base.valid() && dist(p, base) > 26.0) score -= 5000;
        Point goal = s.map_center;
        if (s.mode == GameMode::Megawealth && base.x < 60 && base.y > 70) goal = {50, 74};
        if (goal.valid()) score -= static_cast<int>(dist(p, goal) * 30.0);
        return score;
    }

    // Keep core buildings on our HOME island (never place NAWEAP/NATECH/NAPOWR on central oil island!)
    if (s.island_map && base.valid() &&
        (t == "NAWEAP" || t == "NAHAND" || t == "NARADR" || t == "NATECH" || t == "NAPOWR" ||
         t == "NANRCT" || t == "NAINDP" || t == "NAMISL" || t == "NAIRON" || t == "NAREFN")) {
        if (dist(p, base) > 25.0) score -= 6000;
    }

    // On island maps BEFORE NAYARD is built, place NAPOWR & NAHAND toward inner coast!
    // On Megawealth wp2 (44,87), placing NAHAND north toward `(43, 78)` makes `(43, 73)` water IMMEDIATELY within Adjacent=12!
    if (s.island_map && s.count_building("NAYARD") == 0 &&
        (t == "NAPOWR" || t == "NAHAND" || t == "NALASR" || t == "NARADR")) {
        Point goal = s.map_center.valid() ? s.map_center : nearest_explored_water_from(s, base);
        if (s.mode == GameMode::Megawealth && base.x < 60 && base.y > 70) {
            goal = {44, 72};
        }
        score -= static_cast<int>(dist(p, goal) * 40.0);
        if (base.valid() && dist(p, base) > 24.0) score -= 5000;
        for (const auto& b : s.buildings) {
            if (dist2(p, b.pos()) < 14) score -= 50;
        }
        return score;
    }

    if (t == "NAREFN") {
        double best_ore = 1e9;
        for (const Point& g : s.map.gem_samples) {
            double d = dist(p, g) * 0.85;
            if (d < best_ore) best_ore = d;
        }
        for (const Point& o : s.map.ore_samples) {
            double d = dist(p, o);
            if (d < best_ore) best_ore = d;
        }
        if (best_ore < 1e8) score -= static_cast<int>(best_ore * 42.0);
        for (const auto& b : s.buildings) {
            if (b.type == "NAREFN" && dist2(p, b.pos()) < 36) score -= 80;
        }
        return score;
    }

    if (t == "NALASR" || t == "TESLA") {
        // MEGAWEALTH SECRET WEAPON: Once we own central island Oil Derricks (`CAOILD` near map_center),
        // place our FIRST 2 Sentry Guns ON THE CENTRAL ISLAND RIGHT NEXT TO OUR OILS!!
        // That makes enemy Dogs/Engineers/Conscripts trying to steal our central oils INSTANTLY DIE!
        if (s.mode == GameMode::Megawealth && s.count_building("CAOILD") >= 2 && s.count_building("NALASR") < 3) {
            double d_center = dist(p, s.map_center);
            if (d_center <= 22.0) {
                score += 4000 - static_cast<int>(d_center * 40.0);
                for (const auto& b : s.buildings) {
                    if (is_base_defense(b.type) && dist2(p, b.pos()) < 25) score -= 600;
                }
                return score;
            }
        }
        if (s.island_map && base.valid() && dist(p, base) > 26.0) {
            if (s.count_building("NALASR") < 2 && s.mode != GameMode::Megawealth) score -= 4000;
        }
        if (enemy.valid()) score -= static_cast<int>(dist(p, enemy) * 18.0);
        double db = dist(p, base);
        if (db < 3.5) score -= 100;
        if (!s.island_map && db > 15.0) score -= 60;
        for (const auto& b : s.buildings) {
            if (is_base_defense(b.type) && dist2(p, b.pos()) < 14) score -= 90;
        }
        return score;
    }

    if (t == "NAFLAK") {
        if (s.island_map && base.valid() && dist(p, base) > 24.0) score -= 4000;
        if (enemy.valid()) score -= static_cast<int>(dist(p, enemy) * 10.0);
        for (const auto& b : s.buildings) {
            if (b.type == "NACNST" || b.type == "NAWEAP" || b.type == "NATECH") {
                score -= static_cast<int>(dist(p, b.pos()) * 4.0);
            }
            if (b.type == "NAFLAK" && dist2(p, b.pos()) < 36) score -= 120;
        }
        return score;
    }

    if (t == "NAPOWR" || t == "NATECH" || t == "NANRCT" || t == "NAINDP" || t == "NAMISL" || t == "NAIRON") {
        if (enemy.valid()) score += static_cast<int>(dist(p, enemy) * 14.0);
        score -= static_cast<int>(dist(p, base) * 4.0);
        for (const auto& b : s.buildings) {
            if (dist2(p, b.pos()) < 16) score -= 50;
        }
        return score;
    }

    if (t == "NAWEAP" || t == "NAHAND" || t == "NARADR") {
        if (enemy.valid()) {
            if (t == "NARADR") score += static_cast<int>(dist(p, enemy) * 8.0);
            else score -= static_cast<int>(dist(p, enemy) * 6.0);
        }
        // Keep War Factories & Barracks tightly protected near ConYard (within 10 cells!) so we don't expose NAWEAP in the front line!
        if (base.valid()) {
            double db = dist(p, base);
            if (db > 11.0) score -= static_cast<int>((db - 11.0) * 60.0);
        }
        for (const auto& b : s.buildings) {
            if (dist2(p, b.pos()) < 18) score -= 70;
        }
        return score;
    }

    return score;
}

void handle_mcv_deploy(BotState& s, OrderBook& book) {
    int conyards = s.count_building("NACNST");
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
    auto rit = s.actions_by_kind.find("resume");
    if (rit != s.actions_by_kind.end()) {
        for (int idx : rit->second) book.push_candidate_lane(s.actions[idx]);
    }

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
        if (s.frame - s.yard_ready_since_frame >= 160) {
            auto cit = s.actions_by_kind.find("cancel");
            if (cit != s.actions_by_kind.end()) {
                for (int idx : cit->second) {
                    if (s.actions[idx].category == "building") {
                        if (book.push_candidate_lane(s.actions[idx])) {
                            if (bprod->type == "NAYARD") s.yard_cancelled_need_expand = true;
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
            if (s.actions[idx].type == "NAYARD") s.yard_cancelled_need_expand = false;
        }
    }
}

void handle_repair_and_emergency_sell(BotState& s, OrderBook& book) {
    // Emergency sell nearly dead non-ConYard building (avoid selling NAYARD or NACNST!)
    auto sit = s.actions_by_kind.find("sell");
    if (sit != s.actions_by_kind.end()) {
        for (int idx : sit->second) {
            const ActionInfo& act = s.actions[idx];
            auto bit = s.building_by_id.find(act.unit);
            if (bit == s.building_by_id.end()) continue;
            const UnitInfo& b = s.buildings[bit->second];
            if (is_conyard(b.type) && s.count_building("NACNST") <= 1) continue;
            if (b.type == "CAOILD") continue;
            if (b.health <= 15 && book.actor_free(b.id)) {
                bool enemy_close = false;
                for (const auto& e : s.enemies) {
                    if (e.category != "building" && dist2(b.pos(), e.pos()) <= 10 * 10) {
                        enemy_close = true; break;
                    }
                }
                if (enemy_close) book.push_candidate_actor(act);
            }
        }
    }

    if (s.credits < 250) return;
    auto rit = s.actions_by_kind.find("repair");
    if (rit == s.actions_by_kind.end()) return;

    std::vector<int> repairs = rit->second;
    std::sort(repairs.begin(), repairs.end(), [&](int a, int b) {
        auto prio = [&](int idx) {
            auto bit = s.building_by_id.find(s.actions[idx].unit);
            if (bit == s.building_by_id.end()) return 0;
            const auto& u = s.buildings[bit->second];
            if (is_conyard(u.type)) return 1000;
            if (u.type == "NAYARD" || u.type == "NAWEAP" || u.type == "NATECH" || u.type == "NARADR") return 900;
            if (u.type == "NAREFN" || u.type == "CAOILD" || is_base_defense(u.type)) return 800;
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
        if (b.health <= 80 && book.actor_free(b.id)) {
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
        if (b.type == "NAWEAP" || b.type == "NAHAND") {
            if (book.push_raw_actor(b.id, ra_arena::request::set_rally(s.tick, b.id, land_rally.x, land_rally.y))) {
                any_set = true;
            }
        } else if (b.type == "NAYARD") {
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

bool ensure_power(const BotState& s, OrderBook& book, int reserve = 40) {
    if (s.power_output >= s.power_drain + reserve && !s.low_power) return false;
    // Prefer Nuclear Reactor (+2000 power for $1000!) if NATECH exists and we haven't built one yet
    if (s.has_building("NATECH") && s.count_building("NANRCT") == 0 && s.can_produce_type("NANRCT")) {
        if (try_produce(s, book, "NANRCT")) return true;
    }
    return try_produce(s, book, "NAPOWR");
}

void build_buildings_battle(BotState& s, OrderBook& book) {
    if (s.lane_busy("building") || !book.lane_free("building")) return;

    const int powr = s.count_building("NAPOWR") + s.count_building("NANRCT");
    const int hand = s.count_building("NAHAND");
    const int refn = s.count_building("NAREFN");
    const int weap = s.count_building("NAWEAP");
    const int radr = s.count_building("NARADR");
    const int tech = s.count_building("NATECH");
    const int indp = s.count_building("NAINDP");
    const int iron = s.count_building("NAIRON");
    const int misl = s.count_building("NAMISL");
    const int nrct = s.count_building("NANRCT");
    const int htnk = s.count_unit("HTNK");

    if (powr == 0) { try_produce(s, book, "NAPOWR"); return; }
    if (ensure_power(s, book, 35)) return;

    // IRAQ BATTLE POWERHOUSE — EXACT GRANDMASTER TEMPO (Beats Astra, Opus56, Fable, Sol!):
    // Power -> Ref1 -> Barracks -> WarFac1 -> Ref2 -> Ref3 -> WarFac2 -> Radar -> Tech -> Reactor -> IndPlant -> WarFac3..4 -> Kirovs/Apocs!
    // KEY INSIGHT: Build Tech + Reactor + Industrial Plant (-25% ALL VEHICLE COSTS!) as soon as Ref3 + WarFac2 + Radar are up
    // (around 04:30, frame 11500!), NOT gated on `htnk >= 9` which delayed our tech by 5 full minutes vs Astra!
    if (refn == 0) { try_produce(s, book, "NAREFN"); return; }
    if (hand == 0) { try_produce(s, book, "NAHAND"); return; }
    if (weap == 0) { try_produce(s, book, "NAWEAP"); return; }
    if (s.enemy_inf_rush_detected && radr == 0) {
        if (try_produce(s, book, "NARADR")) return;
    }
    if (refn < 2) { try_produce(s, book, "NAREFN"); return; }
    if (radr == 0 && (s.enemy_is_korea || s.enemy_air_threat > 0)) {
        if (try_produce(s, book, "NARADR")) return;
    }
    if (refn < 3 && (htnk >= 2 || s.credits >= 1200)) { try_produce(s, book, "NAREFN"); return; }
    if (weap < 2 && refn >= 3 && (htnk >= 3 || s.credits >= 1400)) { try_produce(s, book, "NAWEAP"); return; }
    if (radr == 0 && weap >= 2) { try_produce(s, book, "NARADR"); return; }
    if (tech == 0 && weap >= 2 && radr > 0 && s.frame >= 10800) {
        if (ensure_power(s, book, 110)) return;
        if (try_produce(s, book, "NATECH")) return;
    }
    if (tech > 0 && nrct == 0) {
        if (try_produce(s, book, "NANRCT")) return;
    }
    if (tech > 0 && indp == 0 && nrct > 0) {
        if (try_produce(s, book, "NAINDP")) return;
    }
    if (refn < 4 && indp > 0 && s.credits >= 1600) { try_produce(s, book, "NAREFN"); return; }
    if (weap < 3 && indp > 0 && s.credits >= 1600) { try_produce(s, book, "NAWEAP"); return; }
    if (tech > 0 && indp > 0 && iron == 0 && s.credits >= 1800) {
        if (try_produce(s, book, "NAIRON")) return;
    }
    if (weap < 4 && indp > 0 && s.credits >= 2200) {
        if (try_produce(s, book, "NAWEAP")) return;
    }
    if (tech > 0 && indp > 0 && misl == 0 && s.frame >= 20000 && s.credits >= 3000) {
        try_produce(s, book, "NAMISL");
    }
}

void build_buildings_meatgrind(BotState& s, OrderBook& book) {
    if (s.lane_busy("building") || !book.lane_free("building")) return;

    const int powr = s.count_building("NAPOWR");
    const int hand = s.count_building("NAHAND");
    const int refn = s.count_building("NAREFN");
    const int weap = s.count_building("NAWEAP");
    const int radr = s.count_building("NARADR");
    const int htnk = s.count_unit("HTNK");

    if (powr == 0) { try_produce(s, book, "NAPOWR"); return; }
    if (ensure_power(s, book, 35)) return;

    // IRAQ MEATGRIND KING — EXACT GRANDMASTER RHINO + DESOLATOR TEMPO:
    // Power -> Ref1 -> Barracks -> WarFac1 -> Ref2 -> (HARV#3+#4 -> nonstop RHINOS!) ->
    // Ref3 (once >=2 Rhinos) -> WarFac2 (2x Rhino!) -> Radar (DESO! or earlier vs Conscript rush / Korea!) -> Ref4 -> WarFac3..5!
    if (refn == 0) { try_produce(s, book, "NAREFN"); return; }
    if (hand == 0) { try_produce(s, book, "NAHAND"); return; }
    if (weap == 0) { try_produce(s, book, "NAWEAP"); return; }
    if (s.enemy_inf_rush_detected && radr == 0) {
        if (try_produce(s, book, "NARADR")) return;
    }
    if (refn < 2) { try_produce(s, book, "NAREFN"); return; }
    if (radr == 0 && (s.enemy_is_korea || s.enemy_air_threat > 0)) {
        if (try_produce(s, book, "NARADR")) return;
    }
    if (refn < 3 && (htnk >= 2 || s.credits >= 1400)) { try_produce(s, book, "NAREFN"); return; }
    if (weap < 2 && refn >= 3 && (htnk >= 3 || s.credits >= 1500)) { try_produce(s, book, "NAWEAP"); return; }
    if (radr == 0 && weap >= 2 && (s.enemy_inf_threat >= 4 || s.credits >= 1500)) { try_produce(s, book, "NARADR"); return; }
    if (refn < 4 && weap >= 2 && s.credits >= 1600) { try_produce(s, book, "NAREFN"); return; }
    if (weap < 3 && refn >= 4 && s.credits >= 1600) { try_produce(s, book, "NAWEAP"); return; }
    if (weap < 5 && refn >= 4 && s.credits >= 2500) { try_produce(s, book, "NAWEAP"); return; }
}

void build_buildings_navalwar(BotState& s, OrderBook& book) {
    if (s.lane_busy("building") || !book.lane_free("building")) return;

    const int powr = s.count_building("NAPOWR") + s.count_building("NANRCT");
    const int hand = s.count_building("NAHAND");
    const int refn = s.count_building("NAREFN");
    const int yard = s.count_building("NAYARD");
    const int radr = s.count_building("NARADR");
    const int weap = s.count_building("NAWEAP");
    const int tech = s.count_building("NATECH");
    const int nrct = s.count_building("NANRCT");
    const int indp = s.count_building("NAINDP");

    if (powr == 0) { try_produce(s, book, "NAPOWR"); return; }
    if (ensure_power(s, book, 35)) return;

    // IRAQ NAVALWAR (XTsunami):
    // Power -> Barracks (2 SENGINEER for home oils + 1 DOG for coastline!) -> Ref1 -> NAYARD (SUBS + SAPC!) ->
    // Ref2 -> Radar (Sea Scorpions + Desolators + Spy Plane!) -> WarFac (Flak Tracks!) -> Tech (DREADNOUGHTS!) -> Reactor -> IndPlant -> 2nd Shipyard!
    if (hand == 0) { try_produce(s, book, "NAHAND"); return; }
    if (refn == 0) { try_produce(s, book, "NAREFN"); return; }

    if (yard == 0) {
        if (have_water_in_build_radius(s) && !s.yard_cancelled_need_expand) {
            if (try_produce(s, book, "NAYARD")) return;
        }
        // Extend toward inner coast if NAYARD not yet in reach!
        if (radr == 0 && s.frame >= 1600) {
            if (try_produce(s, book, "NARADR")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (refn < 2) {
            if (try_produce(s, book, "NAREFN")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (powr < 2) {
            if (try_produce(s, book, "NAPOWR")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (have_water_in_build_radius(s)) {
            if (try_produce(s, book, "NAYARD")) { s.yard_cancelled_need_expand = false; return; }
        }
    }

    // Build Radar -> WarFac -> Tech -> Reactor -> IndPlant as fast as possible for early Dreadnoughts!
    // (Don't rebuild NAYARD blindly if enemy has subs camping our water and we have < 2000 credits!)
    if (yard == 0 && s.frame >= 9000 && s.credits < 1800) {
        // Wait for cash cushion or defense before risking another Shipyard!
    }
    if (refn < 2) { try_produce(s, book, "NAREFN"); return; }
    if (radr == 0) { try_produce(s, book, "NARADR"); return; }
    if (weap == 0) { try_produce(s, book, "NAWEAP"); return; }
    if (tech == 0) {
        if (ensure_power(s, book, 110)) return;
        if (try_produce(s, book, "NATECH")) return;
    }
    if (tech > 0 && nrct == 0) {
        if (try_produce(s, book, "NANRCT")) return;
    }
    if (tech > 0 && indp == 0 && nrct > 0 && s.frame >= 11000) {
        if (try_produce(s, book, "NAINDP")) return;
    }
    if (yard < 2 && yard > 0 && s.frame >= 15000 && s.credits >= 2000) {
        try_produce(s, book, "NAYARD");
    }
}

void build_buildings_megawealth(BotState& s, OrderBook& book) {
    if (s.lane_busy("building") || !book.lane_free("building")) return;

    const int powr = s.count_building("NAPOWR") + s.count_building("NANRCT");
    const int hand = s.count_building("NAHAND");
    const int yard = s.count_building("NAYARD");
    const int radr = s.count_building("NARADR");
    const int weap = s.count_building("NAWEAP");
    const int tech = s.count_building("NATECH");
    const int nrct = s.count_building("NANRCT");
    const int own_oils = s.count_building("CAOILD");

    if (powr == 0) { try_produce(s, book, "NAPOWR"); return; }
    if (ensure_power(s, book, 30)) return;

    // IRAQ MEGAWEALTH (XMP10S4) — ULTRA-FAST OIL GRAB + DREADNOUGHT FINISHER!
    // Power ($600, placed toward center!) -> Barracks ($500, placed toward center! -> 1 DOG + 6 SENGINEER!) ->
    // NAYARD ($1000 IMMEDIATELY! -> SAPC #1 -> grabs ALL 6 center oils by 01:30!) ->
    // Radar ($1000 -> Spy Plane + unlocks WarFac/Tech!) -> WarFac ($2000) -> Tech ($2000 -> DREADNOUGHTS!) -> Reactor!
    // CRITICAL: Keep $10000 budget focused on OIL GRAB + SUBS + TECH + DREADNOUGHTS!
    // Do NOT bleed cash into NAFLAK/DESO/2nd NALASR before NATECH is DONE!
    if (hand == 0) { try_produce(s, book, "NAHAND"); return; }

    if (yard == 0) {
        if (have_water_in_build_radius(s) && !s.yard_cancelled_need_expand) {
            if (try_produce(s, book, "NAYARD")) return;
        }
        if (radr == 0 && s.frame >= 1100) {
            if (try_produce(s, book, "NARADR")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (powr < 2 && s.frame >= 1500) {
            if (try_produce(s, book, "NAPOWR")) { s.yard_cancelled_need_expand = false; return; }
        }
        if (have_water_in_build_radius(s)) {
            if (try_produce(s, book, "NAYARD")) { s.yard_cancelled_need_expand = false; return; }
        }
    }

    if (radr == 0 && yard > 0) { try_produce(s, book, "NARADR"); return; }
    // Start NAWEAP immediately after Radar (just like Astra at frame 1920!) so we unlock NATECH -> DREADNOUGHTS by 02:30!
    if (weap == 0 && radr > 0 && (s.count_unit("SAPC") > 0 || own_oils >= 2)) {
        if (try_produce(s, book, "NAWEAP")) return;
    }
    if (weap > 0 && tech == 0) {
        if (ensure_power(s, book, 110)) return;
        if (try_produce(s, book, "NATECH")) return;
    }
    if (tech > 0 && nrct == 0) {
        if (try_produce(s, book, "NANRCT")) return;
    }
    if (tech > 0 && nrct > 0 && s.count_building("NAMISL") == 0 && own_oils >= 4 && s.credits >= 4000) {
        try_produce(s, book, "NAMISL");
    }
}

void build_defenses(BotState& s, OrderBook& book) {
    if (s.lane_busy("defense") || !book.lane_free("defense")) return;
    if (!s.has_building("NAHAND")) return;

    const int lasr = s.count_building("NALASR");
    const int flak = s.count_building("NAFLAK");
    const int tesla = s.count_building("TESLA");

    // On island maps if NAYARD isn't built yet and water isn't in reach, a $500 NALASR (Adjacent=4!) leaps toward the coast!
    if (s.island_map && s.count_building("NAYARD") == 0 && !have_water_in_build_radius(s) &&
        lasr < 2 && s.frame >= 850) {
        if (try_produce(s, book, "NALASR")) { s.yard_cancelled_need_expand = false; return; }
    }

    if (s.mode == GameMode::Megawealth) {
        // MEGAWEALTH CENTER LOCKDOWN:
        // As soon as we own >= 1 Oil Derrick on the central island, IMMEDIATELY build 2 Sentry Guns ON THE CENTRAL ISLAND!
        // They cost only $500 each, take 0 power, and SLAUGHTER Astra's & Opus56's Dogs/Engineers/Conscripts!
        int want_lasr = 0;
        if (s.count_building("CAOILD") >= 1) want_lasr = 2;
        if (s.enemy_inf_near_base >= 2 || s.enemy_inf_rush_detected) want_lasr = 3;
        if (lasr < want_lasr && s.has_building("NAYARD")) {
            if (try_produce(s, book, "NALASR")) return;
        }
        // Flak Cannons ONLY vs Allied or actual buildable aircraft (ZERO Flak Cannons vs Soviet Subs/Dreads!)
        int want_flak = (s.enemy_is_allied || s.enemy_air_threat > 0) ? 2 : 0;
        if (flak < want_flak && s.has_building("NARADR") && s.power_output >= s.power_drain + 60 &&
            (s.count_building("CAOILD") >= 2 || s.enemy_air_threat > 0)) {
            if (try_produce(s, book, "NAFLAK")) return;
        }
        return;
    }

    if (s.mode == GameMode::Navalwar) {
        // 1. 1 Sentry Gun ONLY if enemy infantry landing threat exists near home base!
        int want_lasr = (s.enemy_inf_near_base >= 2 || s.enemy_inf_rush_detected) ? 2 : 0;
        if (lasr < want_lasr && s.has_building("NAYARD") && s.frame >= 2600) {
            if (try_produce(s, book, "NALASR")) return;
        }
        // 2. Flak Cannons ONLY vs Allied or actual buildable aircraft (NEVER vs Soviet Subs/Dreads!)
        int want_flak = (s.enemy_is_allied || s.enemy_air_threat > 0) ? 2 : 0;
        if (flak < want_flak && s.has_building("NARADR") && s.power_output >= s.power_drain + 60) {
            if (try_produce(s, book, "NAFLAK")) return;
        }
        if (tesla < 2 && s.has_building("NANRCT") && s.frame >= 14000 && s.credits >= 2000) {
            try_produce(s, book, "TESLA");
        }
        return;
    }

    // Battle & Meatgrind:
    // NEVER waste $1000 early on 2 Sentry Guns when enemy is NOT infantry-rushing!
    // Build 1 Sentry Gun ONLY if infantry rush detected (or 2-3 if heavy Conscript rush like opus56!)
    int want_lasr = 0;
    if (s.enemy_inf_rush_detected || s.enemy_inf_near_base >= 3) want_lasr = 3;
    else if (s.early_rush_defense && s.enemy_inf_threat >= 4) want_lasr = 2;
    else if (s.mode == GameMode::Meatgrind && s.frame >= 2600 && s.enemy_inf_threat >= 3) want_lasr = 1;
    if (lasr < want_lasr && s.has_building("NAREFN")) {
        if (try_produce(s, book, "NALASR")) return;
    }
    // Against Korea / Allied air (Black Eagles, Rocketeers, Nighthawks), build 2 Flak Cannons once Radar is up!
    int want_flak = (s.enemy_is_korea || s.enemy_air_threat >= 2) ? 2 : (s.enemy_is_allied ? 1 : 0);
    if (flak < want_flak && s.has_building("NARADR") && s.power_output >= s.power_drain + 60 && s.frame >= 4000) {
        if (try_produce(s, book, "NAFLAK")) return;
    }
    if (s.mode == GameMode::Battle && tesla < 2 && s.has_building("NANRCT") && s.frame >= 14000 && s.credits >= 2200) {
        try_produce(s, book, "TESLA");
    }
}

void build_naval(BotState& s, OrderBook& book) {
    if (s.lane_busy("naval") || !book.lane_free("naval")) return;
    if (!s.has_building("NAYARD")) return;

    const int sapc = s.count_unit("SAPC");
    const int sub = s.count_unit("SUB");
    const int hyd = s.count_unit("HYD");
    const int dred = s.count_unit("DRED");
    const int sqd = s.count_unit("SQD");
    const bool have_radr = s.has_building("NARADR");
    const bool have_tech = s.has_building("NATECH");

    if (s.mode == GameMode::Megawealth) {
        // #1: Immediate SAPC ($900) to rush our 6 SENGINEERs onto ALL 6 central Oil Derricks!
        if (sapc < 1 && count_uncaptured_remote_oils(s) > 0) {
            if (try_produce(s, book, "SAPC")) return;
        }
        // #2: Once NATECH is up -> MASS DREADNOUGHTS (range 25!) IMMEDIATELY!
        if (have_tech && dred < 5 && s.credits >= 250) {
            if (try_produce(s, book, "DRED")) return;
        }
        // #3: 3 Typhoon Subs ($1000) to sink enemy transports, subs & Destroyers!
        if (sub < 3 && s.credits >= 200) {
            if (try_produce(s, book, "SUB")) return;
        }
        // #4: Sea Scorpions ONLY vs Allied / enemy air (NEVER waste $600 on HYD vs Soviet Subs!)
        if (have_radr && (s.enemy_is_allied || s.enemy_air_threat > 0) && hyd < 2 && s.credits >= 250) {
            if (try_produce(s, book, "HYD")) return;
        }
        // #5: Second SAPC only if we already have Dreadnoughts and extra oils exist
        if (sapc < 1 && have_tech && dred >= 1 && count_uncaptured_remote_oils(s) > 0 && s.credits >= 900) {
            if (try_produce(s, book, "SAPC")) return;
        }
        if (sub < 5 && s.credits >= 300) {
            try_produce(s, book, "SUB");
        }
        return;
    }

    // Navalwar (XTsunami):
    // 1. 4 Typhoon Subs first for total sea control!
    if (sub < 4 && !have_tech && s.credits >= 200) {
        if (try_produce(s, book, "SUB")) return;
    }
    // 2. 1-2 Sea Scorpions ONLY if enemy is Allied or has air threat (do NOT waste $2400 on 4 Sea Scorpions vs Soviet!)
    int want_hyd = (s.enemy_is_allied || s.enemy_air_threat > 0) ? 2 : 0;
    if (have_radr && hyd < want_hyd && s.credits >= 200) {
        if (try_produce(s, book, "HYD")) return;
    }
    // 3. Once NATECH is up -> MASS DREADNOUGHTS (range 25!) IMMEDIATELY!
    if (have_tech && dred < 6 && s.credits >= 250) {
        if (try_produce(s, book, "DRED")) return;
    }
    // 4. Keep 5-7 Typhoon Subs to sink enemy Dreadnoughts/Subs/Destroyers!
    if (sub < 7 && s.credits >= 250) {
        if (try_produce(s, book, "SUB")) return;
    }
    if (have_tech && sqd < 2 && s.enemy_is_allied && s.enemy_naval_threat >= 2 && s.credits >= 400) {
        if (try_produce(s, book, "SQD")) return;
    }
    // 5. Build 1 SAPC ONLY if we have strong economy and want extra remote oils (NOT before Tech/Dreadnoughts!)
    if (sapc < 1 && have_tech && dred >= 2 && count_uncaptured_remote_oils(s) >= 2 && s.credits >= 1000) {
        if (try_produce(s, book, "SAPC")) return;
    }
    if (have_tech && dred < 10 && s.credits >= 300) {
        try_produce(s, book, "DRED");
    }
}

void build_vehicles(BotState& s, OrderBook& book) {
    if (s.lane_busy("vehicle") || !book.lane_free("vehicle")) return;
    if (!s.has_building("NAWEAP")) return;

    const int harv = s.count_unit("HARV");
    const int htnk = s.count_unit("HTNK");
    const int htk = s.count_unit("HTK");
    const int v3 = s.count_unit("V3");
    const int apoc = s.count_unit("APOC");
    const int zep = s.count_unit("ZEP");
    const int refn = s.count_building("NAREFN");
    const bool have_radr = s.has_building("NARADR");
    const bool have_tech = s.has_building("NATECH");

    // Megawealth: Once NATECH + NANRCT are up and we have 2+ Dreadnoughts, build 2 KIROVS (`ZEP`) AND/OR NUCLEAR MISSILE (`NAMISL`)!
    // Kirovs fly OVER islands to delete any far-inland enemy ConYard/Power/Barracks that Dreadnoughts can't reach from one side!
    if (s.mode == GameMode::Megawealth) {
        int want_htk = (s.enemy_is_allied || s.enemy_air_threat > 0 || s.enemy_inf_near_base >= 2) ? 2 : 0;
        if (htk < want_htk && (s.has_building("NATECH") || s.enemy_air_threat > 0 || s.enemy_inf_near_base >= 2) && s.credits >= 300) {
            if (try_produce(s, book, "HTK")) return;
        }
        if (have_tech && zep < 3 && (s.count_unit("DRED") >= 2 || s.frame >= 18000) && s.credits >= 600) {
            try_produce(s, book, "ZEP");
        }
        return;
    }

    if (s.mode == GameMode::Navalwar) {
        // Keep 3 War Miners (only build 3rd after Tech/Dreadnoughts start rolling)
        int want_harv = s.has_building("NATECH") ? std::min(4, std::max(3, refn + 1)) : std::min(3, refn + 1);
        if (refn > 0 && harv < want_harv && s.credits >= 300) {
            if (try_produce(s, book, "HARV")) return;
        }
        // Flak Tracks ONLY vs Allied / air / active landing on home island!
        int want_htk = (s.enemy_is_allied || s.enemy_air_threat > 0 || s.enemy_inf_near_base >= 2) ? 3 : 0;
        if (htk < want_htk && (s.has_building("NATECH") || s.enemy_air_threat > 0 || s.enemy_inf_near_base >= 2) && s.credits >= 400) {
            try_produce(s, book, "HTK");
        }
        return;
    }

    // Land modes: Battle & Meatgrind!
    // MACRO SECRET (exact Astra-beating curve!):
    // Ref1 gives HARV#1, WarFac1 builds HARV#2, Ref2 gives HARV#3, build HARV#4 -> then NONSTOP RHINOS (HTNK)!
    // Build HARV#5 once we have 6+ Rhinos and Ref3, HARV#6 once we have 10+ Rhinos and Ref4!
    if (refn > 0 && harv < 3 && !s.enemy_inf_rush_detected && s.credits >= 150) {
        if (try_produce(s, book, "HARV")) return;
    }
    if (refn >= 2 && harv < 4 && !s.enemy_inf_rush_detected && s.credits >= 150) {
        if (try_produce(s, book, "HARV")) return;
    }
    if (refn >= 3 && harv < 5 && htnk >= 5 && !s.early_rush_defense && s.credits >= 600) {
        if (try_produce(s, book, "HARV")) return;
    }
    if (refn >= 4 && harv < 6 && htnk >= 9 && !s.early_rush_defense && s.credits >= 1000) {
        if (try_produce(s, book, "HARV")) return;
    }

    // Flak Tracks: ONLY build vs air threat (Korea/Allied) or Conscript rush! Against Soviet tanks (Astra/Fable), 100% RHINOS!
    int want_htk = 0;
    if (s.enemy_is_korea || s.enemy_air_threat >= 2) want_htk = std::max(3, (htnk + apoc) / 4);
    else if (s.enemy_inf_rush_detected) want_htk = 2;
    else if (s.enemy_is_allied && htnk >= 4) want_htk = 2;
    if (htk < want_htk && s.credits >= 150) {
        if (try_produce(s, book, "HTK")) return;
    }

    // Battle mode: ONLY build V3 Rocket Launchers vs France (Grand Cannon!) or heavy base defenses once we have 10+ Rhinos!
    // Once NATECH + NAINDP are up: mix Apocalypse Tanks + 2 Kirov Airships (with -25% discount = $1500 Kirovs!) + nonstop Rhinos!
    if (s.mode == GameMode::Battle) {
        if (have_radr && v3 < 2 && htnk >= 10 && (s.enemy_is_france || s.enemy_is_allied) && s.credits >= 800) {
            if (try_produce(s, book, "V3")) return;
        }
        if (have_tech && s.has_building("NAINDP") && zep < 2 && htnk >= 6 && s.credits >= 800) {
            if (try_produce(s, book, "ZEP")) return;
        }
        if (have_tech && apoc < std::max(3, htnk / 3) && s.credits >= 400) {
            if (try_produce(s, book, "APOC")) return;
        }
    }

    // Core backbone: MASS RHINO TANKS (HTNK)! Best tank per dollar in Red Alert 2!
    if (s.credits >= 150) {
        try_produce(s, book, "HTNK");
    }
}

void build_infantry(BotState& s, OrderBook& book) {
    if (s.lane_busy("infantry") || !book.lane_free("infantry")) return;
    if (!s.has_building("NAHAND")) return;

    const int eng = s.count_unit("SENGINEER");
    const int dog = s.count_unit("DOG");
    const int e2 = s.count_unit("E2");
    const int flakt = s.count_unit("FLAKT");
    const int deso = s.count_unit("DESO");
    const bool have_radr = s.has_building("NARADR");

    if (s.mode == GameMode::Megawealth) {
        // 1. Capture our central oils FIRST!
        // Train 1 DOG + 6 SENGINEERs cleanly — AND train 2nd DOG right after 6th Engineer to clear enemy Engineers on central island!
        if (dog < 1 && s.count_building("NAYARD") == 0 && s.frame < 2000 && s.credits >= 200) {
            if (try_produce(s, book, "DOG")) return;
        }
        int remote_oils = count_uncaptured_remote_oils(s);
        int want_eng = (s.frame < 2500) ? std::min(6, remote_oils) : 0;
        if (s.frame >= 5500 && remote_oils >= 2 && s.count_building("CAOILD") < 4) want_eng = std::min(3, remote_oils);
        if (eng < want_eng && s.total_engineers_trained < 9 && s.credits >= 200) {
            if (try_produce(s, book, "SENGINEER")) return;
        }
        if (dog < 2 && s.total_engineers_trained >= 6 && s.frame < 2800 && s.credits >= 200) {
            if (try_produce(s, book, "DOG")) return;
        }
        // 4. Once Radar is up: 1-2 DESOLATORS ONLY if enemy infantry drop threat exists OR after NATECH is done!
        if (have_radr && deso < 2 &&
            (s.enemy_inf_near_base >= 2 || s.enemy_inf_threat >= 6 || (s.has_building("NATECH") && s.count_building("CAOILD") >= 3)) &&
            s.credits >= 300) {
            if (try_produce(s, book, "DESO")) return;
        }
        int want_flakt = (s.enemy_is_allied || s.enemy_air_threat > 0) ? 4 : 0;
        if (have_radr && flakt < want_flakt && s.count_building("CAOILD") >= 2 && s.credits >= 250) {
            if (try_produce(s, book, "FLAKT")) return;
        }
        return;
    }

    if (s.mode == GameMode::Navalwar) {
        // 1. Capture our 2 home island Oil Derricks (+$2,000 instant cash!)
        int home_oils = count_uncaptured_home_oils(s);
        if (eng < std::min(2, home_oils) && s.credits >= 200) {
            if (try_produce(s, book, "SENGINEER")) return;
        }
        // 2. 1 DOG to clear home inner coast shroud so NAYARD places ASAP!
        if (dog < 1 && s.count_building("NAYARD") == 0 && s.frame < 2500 && s.credits >= 200) {
            if (try_produce(s, book, "DOG")) return;
        }
        // 3. 2 DESOLATORS on home island ONLY once NATECH is up or enemy infantry landing spotted!
        if (have_radr && deso < 2 && (s.has_building("NATECH") || s.enemy_inf_near_base >= 2) && s.credits >= 400) {
            if (try_produce(s, book, "DESO")) return;
        }
        // 4. Flak Troopers ONLY vs Allied or actual air units (NEVER count enemy Spy Plane as air threat!)
        int want_flakt = (s.enemy_is_allied || s.enemy_air_threat >= 2) ? 3 : 0;
        if (have_radr && flakt < want_flakt && s.credits >= 300) {
            if (try_produce(s, book, "FLAKT")) return;
        }
        if (s.count_unit("SAPC") > 0 && count_uncaptured_remote_oils(s) > 0 && eng < 2 && s.credits >= 800) {
            try_produce(s, book, "SENGINEER");
        }
        return;
    }

    // Battle & Meatgrind (Land modes):
    // 1. 2 Fast Dogs ONLY early (never waste money rebuilding 6 dogs!)
    if (dog < 2 && s.frame < 2600 && !s.enemy_base_found && s.credits >= 150) {
        if (try_produce(s, book, "DOG")) return;
    }
    // 2. IRAQ SECRET WEAPON: DESOLATORS!
    //    Keep 2 Desolators normally (or 5 vs Conscript rush!). NEVER drain cash into Desolators while vehicle lane needs Rhinos!
    int want_deso = s.enemy_inf_rush_detected ? 5 : 2;
    if (have_radr && deso < want_deso && (s.enemy_inf_rush_detected || (s.count_unit("HTNK") >= 5 && s.credits >= 1200))) {
        if (try_produce(s, book, "DESO")) return;
    }
    // 3. Flak Troopers vs Korea Black Eagles / Allied air!
    int want_flakt = (s.enemy_is_korea || s.enemy_air_threat >= 2) ? 4 : (s.enemy_is_allied ? 2 : 0);
    if (have_radr && flakt < want_flakt && s.credits >= 600) {
        if (try_produce(s, book, "FLAKT")) return;
    }
    // 4. Early Conscripts ($100!) ONLY 2-3 early (or 6 if infantry rush)
    int want_e2 = s.enemy_inf_rush_detected ? 6 : 3;
    if (e2 < want_e2 && s.frame < 2600 && s.credits >= 150) {
        try_produce(s, book, "E2");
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
        build_naval(s, book);
        build_infantry(s, book);
        build_vehicles(s, book);
    } else {
        build_vehicles(s, book);
        build_infantry(s, book);
        build_naval(s, book);
    }

    set_factory_rallies(s, book);
}

}  // namespace valkyrie
