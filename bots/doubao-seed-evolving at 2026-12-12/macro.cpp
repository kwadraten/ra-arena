#include "macro.h"

#include <algorithm>
#include <cstdlib>

namespace volk {

bool opening_phase(const Brain& b) {
    return b.count_building(is_construction) == 0;
}

// ---------------------------------------------------------------------------
// Opening: get the MCV deployed. On some maps/spawns (notably ice) the deploy
// action is not offered until the MCV has moved onto clear ground and stopped.
// ---------------------------------------------------------------------------
static void handle_deploy(Brain& b, OrderBook& book) {
    if (b.units.empty()) return;
    const Obj* mcv = nullptr;
    for (const auto& u : b.units)
        if (is_mcv(u.type)) { mcv = &u; break; }
    if (!mcv) return;

    const Act* deploy = b.find_action("deploy");

    // A deploy we already ordered is unpacking: do nothing that could cancel
    // it. The construction yard appears within a handful of ticks.
    if (b.deployed) {
        if (b.tick - b.mcv_stop_tick < 12) return;
        // Yard still missing after a long wait: the order was lost; retry.
        b.deployed = false;
    }

    if (deploy) {
        if (book.add_action(*deploy)) {
            b.deployed = true;
            b.mcv_stop_tick = b.tick;
            b.mcv_moving = false;
        }
        return;
    }

    // No deploy candidate (e.g. ice spawn): nudge the MCV along offered move
    // cells, then stop and settle so the engine makes deploy legal.
    const long long settle_ticks = 3;  // ~0.5s of no-move orders
    if (b.mcv_moving && b.tick - b.mcv_move_tick >= 6) {
        if (b.tick - b.mcv_stop_tick > settle_ticks) {
            const Act* stop = nullptr;
            for (const auto& a : b.actions)
                if (a.kind == "stop" && a.unit == mcv->id) { stop = &a; break; }
            if (stop) {
                book.add_action(*stop);
                b.mcv_stop_tick = b.tick;
            }
        }
        if (b.tick - b.mcv_stop_tick <= settle_ticks + 2) return;
        b.mcv_moving = false;  // settle window over: try another cell
    }

    if (!b.mcv_moving || b.tick - b.mcv_move_tick >= 6) {
        const Act* best = nullptr;
        int best_d = -1;
        for (const auto& a : b.actions) {
            if (a.kind != "move" || a.unit != mcv->id) continue;
            const int d = manhattan(a.x, a.y, mcv->x, mcv->y);
            if (d > best_d) { best_d = d; best = &a; }
        }
        if (best && book.add_action(*best)) {
            b.mcv_moving = true;
            b.mcv_move_tick = b.tick;
        }
    }
}

// ---------------------------------------------------------------------------
// Placement: accept exactly one place candidate per ready building.
// Candidates are pre-validated by the engine; prefer cells near the yard and
// away from refinery exits by just taking the first offered cell.
// ---------------------------------------------------------------------------
// Count currently open (explored kind-0) cells within r of a center.
static int open_cells_around(const Brain& b, int cx, int cy, int r) {
    int open = 0;
    for (int dy = -r; dy <= r; ++dy)
        for (int dx = -r; dx <= r; ++dx)
            if (b.terrain_kind_at(cx + dx, cy + dy) == 0) ++open;
    return open;
}

static void handle_place(Brain& b, OrderBook& book) {
    // Choose, per ready building, the placement cell that keeps the base tight
    // while preserving open buildable ground (critical on cramped ice spawns).
    std::unordered_map<std::string, const Act*> best;
    std::unordered_map<std::string, const Act*> fallback;
    for (const auto& a : b.actions) {
        if (a.kind != "place") continue;
        const long long key = static_cast<long long>(a.y) * kMapSize + a.x;
        const bool on_ore = b.ore_cells.count(key) > 0;
        auto& slot = on_ore ? fallback : best;
        auto it = slot.find(a.type);
        if (it == slot.end()) {
            slot.emplace(a.type, &a);
            continue;
        }
        auto score = [&](const Act& c) {
            // Compact placement for most structures; refineries are special:
            // they need a clear docking apron, so pick the cell with the most
            // open neighbors and keep several cells away from other buildings.
            const int dist = b.base_x >= 0
                                 ? manhattan(c.x, c.y, b.base_x, b.base_y)
                                 : 0;
            const int open = open_cells_around(b, c.x, c.y, 3);
            if (is_refinery(c.type)) {
                int nearest_building = 99;
                for (const auto& bl : b.buildings)
                    nearest_building = std::min(
                        nearest_building, manhattan(c.x, c.y, bl.x, bl.y));
                // Keep close enough to the base for reliable harvester pathing,
                // but still prefer cells with an open docking apron.
                return dist * 2 - nearest_building * 20 - open * 4;
            }
            // Keep a wide, clear docking apron around existing refineries.
            int ref_penalty = 0;
            for (const auto& bl : b.buildings) {
                if (!is_refinery(bl.type)) continue;
                const int dd = manhattan(c.x, c.y, bl.x, bl.y);
                if (dd <= 3) ref_penalty += 120;
                else if (dd <= 5) ref_penalty += 40;
            }
            int crowd = 0;
            for (const auto& bl : b.buildings) {
                if (manhattan(c.x, c.y, bl.x, bl.y) <= 1) crowd += 6;
            }
            return dist * 4 - open + ref_penalty + crowd;
        };
        if (score(a) < score(*it->second)) it->second = &a;
    }
    for (const auto& [type, a] : best) {
        (void)type;
        if (book.add_action(*a)) {
            if (static_cast<int>(book.orders().size()) >= b.max_orders) return;
        }
    }
    for (const auto& [type, a] : fallback) {
        (void)type;
        if (best.count(type)) continue;
        if (book.add_action(*a)) {
            if (static_cast<int>(book.orders().size()) >= b.max_orders) return;
        }
    }
}

// ---------------------------------------------------------------------------
// Build order. Returns the rule type predicate we want to start next, or null.
// Uses a staged plan that adapts to starting credits and random starting army.
// ---------------------------------------------------------------------------
struct BuildGoal {
    bool (*pred)(SV);
    int max_count;
};

static const BuildGoal kBuildPlan[] = {
    {is_power, 1},
    {is_refinery, 1},
    {is_barracks, 1},
    {is_war_factory, 1},
    {is_power, 2},
    {is_refinery, 2},
    {is_war_factory, 2},
    {is_power, 3},
    {is_refinery, 3},
    {is_war_factory, 3},
    {is_radar, 1},
    {is_lab, 1},
    {is_repair_depot, 1},
    {is_power, 4},
};

static bool low_power(const Brain& b) {
    if (!b.have_economy) return false;
    return b.power_out < b.power_drain + 40;
}

// A ready structure with no place candidate (cramped ice spawn). Extend the
// buildable footprint with cheap power plants until the structure fits.
static bool placement_blocked(const Brain& b) {
    for (const auto& p : b.prod) {
        if (p.state != "ready") continue;
        bool placeable = false;
        for (const auto& a : b.actions)
            if (a.kind == "place" && a.type == p.type) { placeable = true; break; }
        if (!placeable) return true;
    }
    return false;
}

static bool (*next_building(const Brain& b))(SV) {
    // Emergency: always queue a power plant when running low.
    if (low_power(b) && !b.building_present_or_queued(is_power))
        return is_power;

    // Cramped base: bridge outward with a couple of power plants to grow the
    // buildable radius, but don't spiral into endless plant spam.
    if (placement_blocked(b) && b.count_building(is_power) < 3) {
        bool power_in_lane = false;
        for (const auto& pp : b.prod)
            if (is_power(pp.type)) { power_in_lane = true; break; }
        if (!power_in_lane) return is_power;
    }

    for (const auto& goal : kBuildPlan) {
        const int have = b.count_building(goal.pred);
        if (have < goal.max_count) {
            // Already building/queued this type: let the lane finish first.
            for (const auto& p : b.prod)
                if (goal.pred(p.type)) return nullptr;
            // Skip a type we recently cancelled as unplaceable; keep bridging.
            bool cancelled = false;
            for (const auto& [type, until] : b.cancelled_until_tick) {
                if (b.tick < until && goal.pred(type)) { cancelled = true; break; }
            }
            if (cancelled) {
                // Bridge outward: queue another power plant unless one is
                // already in the production lane (existing plants don't count).
                bool power_in_lane = false;
                for (const auto& pp : b.prod)
                    if (is_power(pp.type)) { power_in_lane = true; break; }
                if (!power_in_lane && b.count_building(is_power) < 6)
                    return is_power;
                return nullptr;
            }
            return goal.pred;
        }
    }
    // Plan exhausted: keep up with power/drain and add refineries/war factories.
    if (low_power(b)) return is_power;
    if (b.count_building(is_refinery) < 4) return is_refinery;
    if (b.count_building(is_war_factory) < 3) return is_war_factory;
    if (b.count_building(is_power) < 6) return is_power;
    return nullptr;
}

// Approximate rule costs so the build queue never commits to a structure the
// economy cannot finish (a paused building stalls the whole base).
static long long building_cost_estimate(SV type) {
    if (is_power(type)) return 800;
    if (is_refinery(type)) return 2000;
    if (is_barracks(type)) return 500;
    if (is_war_factory(type)) return 2000;
    if (is_radar(type)) return 1000;
    if (is_lab(type)) return 2000;
    if (is_repair_depot(type)) return 800;
    if (is_construction(type)) return 2500;
    return 1000;
}

static void handle_buildings(Brain& b, OrderBook& book) {
    if (book.lane_used("building")) return;
    bool (*want)(SV) = next_building(b);
    if (!want) return;
    for (const auto& a : b.actions) {
        if (a.kind != "produce" || a.category != "building") continue;
        if (want(a.type)) {
            // Keep a working reserve so unit production does not stall on us.
            if (b.credits < building_cost_estimate(a.type) + 300) return;
            book.add_lane(a, "building");
            return;
        }
    }
}

// Static defenses: only after the war factory exists and the first tanks are
// out, so they never delay the opening. One structure at a time, cash-gated.
static void handle_defenses(Brain& b, OrderBook& book) {
    if (b.count_building(is_war_factory) == 0) return;
    if (b.count_units(is_combat_vehicle) < 2) return;
    if (book.lane_used("defense")) return;
    for (const auto& p : b.prod)
        if (p.category == "defense") return;  // one defense order at a time

    const int flak = b.count_building([](SV t) { return t == "NAFLAK"; });
    const int sentry = b.count_building([](SV t) { return t == "NALASR"; });
    const int tesla = b.count_building([](SV t) { return t == "TESLA"; });
    const int refs = b.count_building(is_refinery);

    const Act* pick = nullptr;
    if (sentry < 1) pick = b.find_produce("defense", "NALASR");
    if (!pick && flak < 1 + refs / 3) pick = b.find_produce("defense", "NAFLAK");
    if (!pick && refs >= 2 && tesla < 2) pick = b.find_produce("defense", "TESLA");
    if (pick && b.credits >= 1500) book.add_lane(*pick, "defense");
}

// ---------------------------------------------------------------------------
// Unit production. One order per lane per step, never queue-spam: check the
// production array first. Economy first (harvesters), then a Rhino-based army.
// ---------------------------------------------------------------------------
static int harvester_count(const Brain& b) {
    return b.count_units(is_harvester);
}

// Any order already occupying this production lane (building/paused/ready/
// queued all count). The lane accepts at most one outstanding order.
static bool lane_busy(const Brain& b, SV category) {
    for (const auto& p : b.prod)
        if (p.category == category) return true;
    return false;
}

// Count owned units of a type plus any same-type order already in the lane.
static int effective_count(const Brain& b, SV type) {
    int n = b.count_unit_type(type);
    for (const auto& p : b.prod) if (p.type == type) ++n;
    return n;
}

static void handle_vehicle_production(Brain& b, OrderBook& book) {
    if (b.count_building(is_war_factory) == 0) return;
    if (book.lane_used("vehicle")) return;
    if (lane_busy(b, "vehicle")) return;  // one outstanding order per lane

    const int refs = b.count_building(is_refinery);
    const int harvs = harvester_count(b);
    const int rhinos = effective_count(b, "HTNK");
    const int flak_tracks = effective_count(b, "HTK");

    // Harvester plan: 2 early, a third only much later when two refineries and
    // a real tank force already exist. Over-harvesting starves the army.
    int want_harv = refs >= 1 ? 2 : 1;
    if (refs >= 2 && rhinos >= 6 && b.tick > 2400) want_harv = 3;
    const Act* pick = nullptr;

    // Economy first only until the second harvester is out; tanks take over.
    if (refs > 0 && harvs < want_harv &&
        (rhinos < 1 || harvs < 2)) {
        pick = b.find_produce("vehicle", "HARV");
    }

    if (!pick) {
        // Flak tracks shred massed GGI/conscript infantry; keep roughly one
        // per three Rhinos, and get the first one early.
        const int want_htk = std::max(1, rhinos / 3);
        if (flak_tracks < want_htk)
            pick = b.find_produce("vehicle", "HTK");
    }
    if (!pick) {
        // Main battle line: Rhino heavy tanks.
        pick = b.find_produce("vehicle", "HTNK");
    }
    if (!pick) {
        // Tech/map fallback: any armed vehicle.
        for (const auto& a : b.actions) {
            if (a.kind != "produce" || a.category != "vehicle") continue;
            if (is_combat_vehicle(a.type)) { pick = &a; break; }
        }
    }
    // Keep only a small reserve so tank production runs even on a cramped,
    // low-income base; sitting on idle credits while the army starves loses.
    const long long min_reserve = is_harvester(pick ? SV(pick->type) : SV{}) ? 200 : 250;
    if (pick && b.credits >= min_reserve) book.add_lane(*pick, "vehicle");
}

static void handle_infantry_production(Brain& b, OrderBook& book) {
    if (b.count_building(is_barracks) == 0) return;
    if (book.lane_used("infantry")) return;
    if (lane_busy(b, "infantry")) return;

    // Infantry stays a supporting arm so it never drains the tank economy.
    const int dogs = effective_count(b, "DOG");
    const int tesla = effective_count(b, "SHK");
    const int flakt = effective_count(b, "FLAKT");
    int total_inf = 0;
    for (const auto& u : b.units) if (u.category == "infantry") ++total_inf;
    for (const auto& p : b.prod) if (p.category == "infantry") ++total_inf;

    const Act* pick = nullptr;
    if (dogs < 1 && b.tick < 900) {
        pick = b.find_produce("infantry", "DOG");
    }
    // A compact, cheap supporting screen only — tanks remain the core army.
    if (!pick && flakt < 4 && total_inf < 6)
        pick = b.find_produce("infantry", "FLAKT");
    if (!pick && tesla < 3 && total_inf < 6)
        pick = b.find_produce("infantry", "SHK");
    if (!pick && b.count_unit_type("E2") < 4 && total_inf < 7)
        pick = b.find_produce("infantry", "E2");
    // Only buy infantry with clearly spare cash so tank production never stalls.
    if (pick && b.credits >= 1100) book.add_lane(*pick, "infantry");
}

// Repair damaged buildings via their wrench action (one per step, lane-free).
static void handle_building_repairs(Brain& b, OrderBook& book) {
    if (b.credits < 300) return;
    const Obj* worst = nullptr;
    for (const auto& u : b.buildings) {
        if (u.health < 0 || u.health >= 55) continue;  // quantized 5% steps
        if (!worst || u.health < worst->health) worst = &u;
    }
    if (!worst) return;
    for (const auto& a : b.actions) {
        if (a.kind == "repair" && a.unit == worst->id) {
            book.add_action(a);
            return;
        }
    }
}

// Send damaged vehicles to a repair depot when one exists.
static void handle_vehicle_repairs(Brain& b, OrderBook& book) {
    if (b.count_building(is_repair_depot) == 0) return;
    if (b.credits < 400) return;
    for (const auto& u : b.units) {
        if (u.category != "vehicle" || is_harvester(u.type) || is_mcv(u.type))
            continue;
        if (u.health < 0 || u.health > 35) continue;
        if (book.actor_used(u.id)) continue;
        auto last = b.last_order.find(u.id);
        if (last != b.last_order.end() && b.tick - last->second < 40) continue;
        // The engine surfaces a repair_vehicle capability at the depot.
        for (const auto& a : b.actions) {
            if (a.unit == u.id && a.kind == "repair_vehicle") {
                if (book.add_action(a)) {
                    b.last_order[u.id] = b.tick;
                    break;
                }
            }
        }
    }
}

// If a ready structure has had no placement cell for a long time (cramped ice
// spawn), cancel it so the building lane frees up; we then build cheaper
// bridging structures toward open ground and rebuild it later.
static void handle_stuck_placement(Brain& b, OrderBook& book) {
    const ProdItem* stuck = nullptr;
    for (const auto& p : b.prod) {
        if (p.state != "ready") continue;
        bool placeable = false;
        for (const auto& a : b.actions)
            if (a.kind == "place" && a.type == p.type) { placeable = true; break; }
        if (!placeable) { stuck = &p; break; }
    }
    if (!stuck) {
        b.placement_stuck_since = -1;
        b.stuck_building_type.clear();
        return;
    }
    if (b.placement_stuck_since < 0) {
        b.placement_stuck_since = b.tick;
        b.stuck_building_type = stuck->type;
    }
    // Give the scout ~400 ticks to reveal adjacent ground first.
    if (b.tick - b.placement_stuck_since < 400) return;
    for (const auto& a : b.actions) {
        if (a.kind == "cancel" && a.type == stuck->type) {
            if (book.add_action(a)) {
                b.cancelled_until_tick[stuck->type] = b.tick + 500;
                b.placement_stuck_since = -1;
                b.stuck_building_type.clear();
            }
            return;
        }
    }
}

void run_macro(Brain& b, OrderBook& book) {
    if (opening_phase(b)) {
        handle_deploy(b, book);
        return;  // nothing else possible before the yard exists
    }

    // Cache base location from the construction yard and pick an open rally
    // cell nearby (kind 0 clear ground, not occupied by one of our buildings).
    if (b.base_x < 0) {
        for (const auto& u : b.buildings)
            if (is_construction(u.type)) { b.base_x = u.x; b.base_y = u.y; break; }
    }
    if (b.base_x >= 0 && b.rally_x < 0) {
        auto occupied = [&](int x, int y) {
            for (const auto& bl : b.buildings)
                if (std::abs(bl.x - x) <= 2 && std::abs(bl.y - y) <= 2) return true;
            return false;
        };
        for (int r = 3; r <= 9 && b.rally_x < 0; ++r) {
            for (int dy = -r; dy <= r && b.rally_x < 0; ++dy) {
                for (int dx = -r; dx <= r && b.rally_x < 0; ++dx) {
                    if (std::abs(dx) != r && std::abs(dy) != r) continue;
                    const int x = b.base_x + dx, y = b.base_y + dy;
                    if (b.terrain_kind_at(x, y) == 0 && !occupied(x, y)) {
                        b.rally_x = x;
                        b.rally_y = y;
                    }
                }
            }
        }
        if (b.rally_x < 0) { b.rally_x = b.base_x + 4; b.rally_y = b.base_y + 4; }
    }

    handle_place(b, book);
    handle_stuck_placement(b, book);
    handle_building_repairs(b, book);
    handle_buildings(b, book);
    handle_defenses(b, book);
    handle_vehicle_production(b, book);
    handle_infantry_production(b, book);
    handle_vehicle_repairs(b, book);
}

}  // namespace volk
