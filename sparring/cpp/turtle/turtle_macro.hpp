#ifndef RA_TURTLE_MACRO_HPP
#define RA_TURTLE_MACRO_HPP

#include "turtle_walls.hpp"

namespace ra_turtle {

class TurtleMacro {
    std::unordered_map<std::string, int> placeStallTicks_;
    int nextEngineerFrame_ = 0;

    static bool overlaps_apron(Point at, SV type, const std::vector<Foundation>& exits) {
        const auto f = ra_sparring::foundation(at, type);
        for (const auto& ex : exits) {
            for (int y = 0; y < f.h; ++y) {
                for (int x = 0; x < f.w; ++x) {
                    const Point p{at.x + x, at.y + y};
                    const bool inRight = p.x >= ex.at.x + ex.w && p.x < ex.at.x + ex.w + 2 &&
                                         p.y >= ex.at.y && p.y < ex.at.y + ex.h + 2;
                    const bool inBot = p.y >= ex.at.y + ex.h && p.y < ex.at.y + ex.h + 2 &&
                                       p.x >= ex.at.x && p.x < ex.at.x + ex.w;
                    if (inRight || inBot) return true;
                }
            }
        }
        return false;
    }

    static bool has_nearby_building(const Value& view, Point center, SV type, double radius) {
        for (const auto& b : view["buildings"].array()) {
            if (ra_sparring::text(b, "type") == type && dist(ra_sparring::point(b), center) <= radius) {
                return true;
            }
        }
        return false;
    }

    static bool has_nearby_defense(const Value& view, Point center, double radius) {
        for (const auto& b : view["buildings"].array()) {
            const auto& bf = ra_sparring::building_facts(ra_sparring::text(b, "type"));
            if (bf.kind == "defense" && dist(ra_sparring::point(b), center) <= radius) return true;
        }
        return false;
    }

    double score_placement(const Value& view, const TurtleIntel& intel, const Field& field,
                           SV type, const Value& cand, std::optional<int> spacing) const {
        const Point p = ra_sparring::point(cand);
        const auto& bf = ra_sparring::building_facts(type);
        const double dHome = dist(p, intel.home);
        const double dEnemy = dist(p, intel.enemyAxis);
        const double dChoke = dist(p, intel.primaryChoke);
        const double dMine = intel.activeMine ? dist(p, *intel.activeMine) : 999.0;
        const int haz = field.hazard(p, Travel::Land);

        const bool expandNeedsRef = intel.expandYard &&
            !has_nearby_building(view, *intel.expandYard, intel.family->refinery, 12.0);
        const bool expandNeedsDef = intel.expandYard &&
            !has_nearby_defense(view, *intel.expandYard, 12.0);

        double sc = 120.0 - dHome * 1.6 - haz * 0.25;
        if (spacing) sc -= *spacing * 0.65;

        if (type == "GTGCAN") {
            // France Grand Cannon (range 15, 2x2): cover actual choke, mine, and/or expansion!
            // Ideal: sit 4-11 cells behind choke/exit so range 15 reaches across the choke and mine,
            // screened by terrain/front buildings, and spread from existing cannons.
            Point targetChoke = intel.primaryChoke;
            Point targetMine = intel.activeMine.value_or(intel.primaryChoke);
            if (intel.expandYard && intel.have("GTGCAN") >= 1 &&
                !has_nearby_building(view, *intel.expandYard, "GTGCAN", 14.0)) {
                targetChoke = toward(*intel.expandYard, intel.enemyAxis, 6.0);
                targetMine = intel.expansionTarget.value_or(*intel.expandYard);
            }
            const double dFocus = dist(p, targetChoke);
            const double dMineFocus = dist(p, targetMine);
            sc = 260.0 - dEnemy * 1.4 - haz * 0.35;
            // Optimal standoff behind choke (range 15 covers choke + 5-10 cells beyond it)
            if (dFocus >= 3.5 && dFocus <= 11.0) sc += 48.0 - std::abs(dFocus - 6.5) * 3.5;
            else sc -= std::abs(dFocus - 7.0) * 6.0;
            // Bonus for also covering active mine/ore line within cannon range (15)
            if (dMineFocus <= 13.5) sc += 32.0 - dMineFocus * 1.2;
            // Bonus for covering a second choke or expansion
            for (Point c : intel.chokes) {
                if (dist(p, c) <= 13.0) sc += 10.0;
            }
            if (intel.expandYard && dist(p, *intel.expandYard) <= 13.0) sc += 22.0;
            // Terrain screen bonus (trees / cliffs in front)
            sc += std::min(16.0, field.tree_edge(p) * 2.0);
            if (field.screened(p, targetChoke)) sc += 14.0;
            // Spread cannons so splash/artillery doesn't kill both and coverage overlaps nicely
            for (const auto& b : view["buildings"].array()) {
                if (ra_sparring::text(b, "type") == "GTGCAN") {
                    const double dOther = dist(p, ra_sparring::point(b));
                    if (dOther < 4.5) sc -= 45.0;
                    else if (dOther >= 6.0 && dOther <= 12.0) sc += 12.0;
                }
            }
            if (spacing) sc -= *spacing * 0.45;
        } else if (type == "GAPILL" || type == "ATESLA") {
            // Overlapping Ketroc defense: protect unscreened expansion first, else choke/mine/exit
            Point anchor = intel.primaryChoke;
            if (expandNeedsDef && intel.expandYard) {
                anchor = intel.expansionTarget
                    ? toward(*intel.expandYard, *intel.expansionTarget, 4.0)
                    : toward(*intel.expandYard, intel.enemyAxis, 5.0);
            } else if (intel.threat.primaryThreatPos && dist(*intel.threat.primaryThreatPos, intel.home) <= 22.0) {
                anchor = toward(intel.home, *intel.threat.primaryThreatPos, 6.0);
            } else if (intel.activeMine && !has_nearby_defense(view, *intel.activeMine, 9.0) &&
                       dist(intel.home, *intel.activeMine) <= 18.0) {
                anchor = toward(intel.home, *intel.activeMine, std::min(8.0, dist(intel.home, *intel.activeMine) - 2.0));
            }
            const double dAnc = dist(p, anchor);
            sc = 210.0 - dAnc * 9.0 - haz * 0.25;
            if (dMine <= 10.0) sc += 18.0;
            if (dChoke <= 8.0) sc += 16.0;
            // Slight spread between same-type turrets for broader overlapping arcs
            for (const auto& b : view["buildings"].array()) {
                if (ra_sparring::text(b, "type") == type) {
                    const double dOther = dist(p, ra_sparring::point(b));
                    if (dOther < 3.5) sc -= 28.0;
                }
            }
            if (spacing) sc -= *spacing * 0.5;
        } else if (type == "NASAM") {
            // Patriot AA (range 12): protect threatened air asset or central ConYard/Power/Cannon core
            const Point anchor = intel.threat.airThreatAsset.value_or(
                intel.expandYard && !has_nearby_building(view, *intel.expandYard, "NASAM", 12.0) && intel.have("NASAM") >= 1
                    ? *intel.expandYard
                    : toward(intel.home, intel.primaryChoke, 4.0));
            sc = 200.0 - dist(p, anchor) * 7.5 - haz * 0.2;
            if (spacing) sc -= *spacing * 0.5;
        } else if (bf.kind == "refinery") {
            // OpenRA Turtle: place refinery close to active or expansion ore without cutting ore lanes
            Point targetOre = intel.activeMine.value_or(intel.home);
            if (expandNeedsRef && intel.expandYard) {
                targetOre = intel.expansionTarget.value_or(*intel.expandYard);
                if (dist(p, *intel.expandYard) <= 13.0) sc += 55.0;
            } else if (intel.have(intel.family->refinery) >= 1 && intel.expansionTarget &&
                       dist(p, *intel.expansionTarget) <= 12.0) {
                targetOre = *intel.expansionTarget;
            }
            double bestOreD = dist(p, targetOre);
            for (const auto& patch : intel.orePatches) {
                if (patch.hazard <= 40 && dist(p, patch.center) < bestOreD) {
                    bestOreD = dist(p, patch.center);
                }
            }
            sc = 220.0 - bestOreD * 6.5 - haz * 0.4;
            if (intel.expandYard && expandNeedsRef && dist(p, *intel.expandYard) <= 12.0) sc += 65.0;
            if (spacing) sc -= *spacing * 1.1;
        } else if (bf.kind == "power" || bf.kind == "tech" || bf.kind == "radar" ||
                   bf.kind == "repair" || bf.kind == "economy") {
            // Tuck power & high-tech behind ConYard (away from enemy axis!)
            const Point backAnchor = toward(intel.home, intel.enemyAxis, -5.0);
            sc = 180.0 - dist(p, backAnchor) * 4.5 - dHome * 1.8 - haz * 0.6;
            if (dEnemy > dist(intel.home, intel.enemyAxis)) sc += 18.0;
            if (spacing) sc -= *spacing * 0.9;
        } else if (bf.kind == "production") {
            // Factories / Barracks near home, slightly forward of rear power, wide apron
            const Point prodAnchor = toward(intel.home, intel.primaryChoke, 3.5);
            sc = 190.0 - dist(p, prodAnchor) * 4.5 - dHome * 2.2 - haz * 0.4;
            if (spacing) sc -= *spacing * 1.1;
        }
        return sc;
    }

public:
    void reset() {
        placeStallTicks_.clear();
        nextEngineerFrame_ = 0;
    }

    void plan(const Value& view, const TurtleIntel& intel, const Field& field,
              const Perimeter& perimeter, Orders& orders) {
        if (intel.tick == 0) reset();
        const auto& fam = *intel.family;
        const bool haveYard = !intel.conyards.empty();

        // ---------------------------------------------------------------------
        // 1. Place ready buildings first (unblocks build/defense lanes!)
        //    Handles unavailable/blocked ideal sites via staged relaxation.
        // ---------------------------------------------------------------------
        std::unordered_set<std::string> seenPlaceTypes;
        for (const auto& [ptype, candidates] : intel.actions.place) {
            if (!orders.remaining() || candidates.empty()) break;
            if (ptype == "GAWALL") continue;
            const std::string key(ptype);
            seenPlaceTypes.insert(key);
            const int stall = placeStallTicks_[key];

            const Value* bestStrict = nullptr;
            double bestStrictScore = -1e18;
            const Value* bestRelaxed = nullptr;
            double bestRelaxedScore = -1e18;
            const Value* bestFallback = nullptr;
            double bestFallbackScore = -1e18;

            for (const Value* cand : candidates) {
                const Point p = ra_sparring::point(*cand);
                const bool apronHit = overlaps_apron(p, ptype, intel.producerExits);
                const auto spacing = field.placement(*cand);
                const double sc = score_placement(view, intel, field, ptype, *cand, spacing) +
                                  perimeter.extension_bonus(intel, field, p, ptype);

                if (spacing && !apronHit) {
                    if (sc > bestStrictScore) { bestStrictScore = sc; bestStrict = cand; }
                }
                if (!apronHit && !field.lane_cut(ra_sparring::foundation(p, ptype))) {
                    if (sc > bestRelaxedScore) { bestRelaxedScore = sc; bestRelaxed = cand; }
                }
                if (sc > bestFallbackScore) { bestFallbackScore = sc; bestFallback = cand; }
            }

            const Value* chosen = bestStrict;
            if (!chosen && stall >= 2) chosen = bestRelaxed;
            if (!chosen && stall >= 5) chosen = bestFallback;

            if (chosen && orders.offer(*chosen)) {
                placeStallTicks_.erase(key);
            } else {
                ++placeStallTicks_[key];
            }
        }
        std::erase_if(placeStallTicks_, [&](const auto& kv) { return !seenPlaceTypes.contains(kv.first); });

        // ---------------------------------------------------------------------
        // 2. Emergency building repair & doomed building sell
        // ---------------------------------------------------------------------
        for (const auto& b : view["buildings"].array()) {
            if (!orders.remaining()) break;
            const SV bid = ra_sparring::text(b, "id");
            const SV bt = ra_sparring::text(b, "type");
            if (orders.busy(bid)) continue;
            const int hp = ra_sparring::num(b, "health", 100);
            const auto& bf = ra_sparring::building_facts(bt);

            // Sell doomed non-critical structures at <= 15% HP only when actively being killed
            if (hp <= 15 && view["buildings"].size() > 1 && !is_conyard_type(bt) && bt != "CAOILD") {
                bool doomed = false;
                for (const auto& e : view["enemies"].array()) {
                    const double er = entity_range(ra_sparring::text(e, "type"), ra_sparring::text(e, "category"));
                    if (er > 0.0 && dist(ra_sparring::point(b), ra_sparring::point(e)) <= er + 2.5) {
                        doomed = true;
                        break;
                    }
                }
                if (doomed) {
                    if (const auto sit = intel.actions.sell.find(bid); sit != intel.actions.sell.end()) {
                        orders.offer(*sit->second);
                        continue;
                    }
                }
            }

            // Repair priority: power plants (low HP lowers power!), ConYards, Cannons, Core infra
            const int repairThreshold = (bf.kind == "power" || is_conyard_type(bt) || bt == "GTGCAN") ? 90 : 80;
            if (hp <= repairThreshold && intel.eco.credits >= 200) {
                if (const auto rit = intel.actions.repair.find(bid); rit != intel.actions.repair.end()) {
                    orders.offer(*rit->second);
                }
            }
        }

        // ---------------------------------------------------------------------
        // 3. Production queue hygiene: resume paused / cancel luxury in crisis
        // ---------------------------------------------------------------------
        for (const auto& q : view["production"].array()) {
            if (!orders.remaining()) break;
            const SV qt = ra_sparring::text(q, "type");
            const SV qlane = ra_sparring::text(q, "category");
            const SV qstate = ra_sparring::text(q, "state");
            const auto& bf = ra_sparring::building_facts(qt);

            if (intel.posture == Posture::LastStand && !is_mcv_type(qt) &&
                ra_sparring::one_of(qlane, {"building", "defense"})) {
                if (const auto cit = intel.actions.cancel.find(qt); cit != intel.actions.cancel.end()) {
                    orders.offer(*cit->second);
                    continue;
                }
            }
            if (intel.threat.heavyAssault && intel.eco.credits < 900 &&
                ra_sparring::one_of(bf.kind, {"tech", "economy", "repair"}) && qstate == "paused") {
                if (const auto cit = intel.actions.cancel.find(qt); cit != intel.actions.cancel.end()) {
                    orders.offer(*cit->second);
                    continue;
                }
            }
            if (qstate == "paused" && intel.eco.credits >= 250) {
                if (const auto rit = intel.actions.resume.find(qt); rit != intel.actions.resume.end()) {
                    orders.offer(*rit->second);
                }
            }
        }

        // ---------------------------------------------------------------------
        // 4. Budgeted macro production
        // ---------------------------------------------------------------------
        int availCash = intel.eco.credits;
        int simPowerNet = intel.eco.powerNet;
        int simDefVal = intel.budget.currentDefenseValue;
        std::unordered_map<SV, int> extraStock;
        std::unordered_map<SV, int> extraLane;

        auto cur_stock = [&](SV t) {
            const auto it = extraStock.find(t);
            return intel.stock(t) + (it == extraStock.end() ? 0 : it->second);
        };
        auto cur_lane = [&](SV lane) {
            const auto it = extraLane.find(lane);
            return intel.lane_queued(lane) + (it == extraLane.end() ? 0 : it->second);
        };

        auto try_produce = [&](SV type, int minCashFloor = 0, bool ignoreReserve = false) -> bool {
            if (!orders.remaining() || type.empty()) return false;
            const auto it = intel.actions.produce.find(type);
            if (it == intel.actions.produce.end()) return false;
            const SV lane = ra_sparring::text(*it->second, "category");
            if (ra_sparring::one_of(lane, {"building", "defense"}) && cur_lane(lane) > 0) return false;
            const int laneCap = (availCash >= 3400 && !intel.eco.ecoStrapped) ? 3 : 2;
            if (cur_lane(lane) >= laneCap) return false;

            const int cost = entity_cost(type);
            int effectiveCash = availCash;
            if (!ignoreReserve && intel.budget.reserveCash > 0 && type != intel.budget.reserveTarget &&
                type != fam.power && type != fam.miner && !ra_sparring::is_engineer(type)) {
                effectiveCash = std::max(0, effectiveCash - intel.budget.reserveCash);
            }
            if (effectiveCash < std::max(minCashFloor, cost)) return false;

            if (orders.offer(*it->second)) {
                ++extraStock[type];
                ++extraLane[lane];
                availCash = std::max(0, availCash - cost);
                if (lane == "defense") simDefVal += cost;
                const auto& bf = ra_sparring::building_facts(type);
                if (bf.isBuilding) simPowerNet += bf.power;
                return true;
            }
            return false;
        };

        // Helper: ensure enough power before building a power-draining structure
        auto produce_with_power = [&](SV type, int margin, int minCashFloor = 0, bool ignoreReserve = false) -> bool {
            if (!intel.can_produce(type)) return false;
            const auto& bf = ra_sparring::building_facts(type);
            const int needed = (bf.power < 0 ? -bf.power : 0) + margin;
            if (simPowerNet < needed) {
                return try_produce(fam.power, 0, true);
            }
            return try_produce(type, minCashFloor, ignoreReserve);
        };

        // LastStand recovery: rebuild MCV if possible, else spend everything on defenders
        if (intel.posture == Posture::LastStand) {
            if (!haveYard && cur_stock(fam.mcv) == 0 && intel.can_produce(fam.mcv)) {
                try_produce(fam.mcv, 0, true);
            }
            for (SV t : {"MGTK", "SREF", "MTNK", "FV", "GGI", "E1"}) {
                if (!orders.remaining()) break;
                try_produce(t, 0, true);
            }
            return;
        }

        const SV radarType = intel.can_produce("AMRADR") || intel.have("AMRADR") > 0 ? SV("AMRADR") : fam.radar;
        const int radarStock = cur_stock(fam.radar) + (radarType != fam.radar ? cur_stock(radarType) : 0);

        // ---- 4A. Building lane (Core Eco -> Power -> Tech -> Expansion Depot -> Purifier) ----
        if (haveYard && cur_lane("building") == 0) {
            if (simPowerNet < 0 || cur_stock(fam.power) == 0) {
                try_produce(fam.power, 0, true);
            } else if (cur_stock(fam.barracks) == 0 && intel.can_produce(fam.barracks)) {
                try_produce(fam.barracks, 0, true);
            } else if (cur_stock(fam.refinery) == 0 && intel.can_produce(fam.refinery)) {
                produce_with_power(fam.refinery, 0, 0, true);
            } else if (cur_stock(fam.factory) == 0 && intel.can_produce(fam.factory)) {
                produce_with_power(fam.factory, 10, 0, true);
            } else if (intel.expandYard &&
                       !has_nearby_building(view, *intel.expandYard, fam.refinery, 12.0) &&
                       cur_stock(fam.refinery) < intel.budget.targetRefineries &&
                       intel.can_produce(fam.refinery)) {
                // Newly deployed expansion ConYard immediately gets a local refinery!
                produce_with_power(fam.refinery, 10, 0, true);
            } else if (cur_stock(fam.refinery) < std::min(2, intel.budget.targetRefineries) &&
                       intel.eco.hasOreMap && !intel.threat.heavyAssault &&
                       (intel.mobileArmyCount >= 1 || intel.have("GAPILL") >= 1 || intel.eco.credits >= 2400) &&
                       (radarStock > 0 || intel.frame < 4500)) {
                produce_with_power(fam.refinery, 10, 0, true);
            } else if (radarStock == 0 && cur_stock(fam.factory) >= 1 &&
                       (cur_stock(fam.refinery) >= std::min(2, intel.budget.targetRefineries) ||
                        !intel.eco.hasOreMap || intel.frame >= 4500 || intel.eco.ownedOils >= 1 ||
                        intel.eco.credits >= 1800) &&
                       !intel.threat.heavyAssault) {
                produce_with_power(radarType, 20, 0, true);
            } else if (intel.can_produce("GTGCAN") && cur_stock("GTGCAN") < intel.budget.targetCannons &&
                       simPowerNet < 120 && intel.can_produce(fam.power)) {
                // Keep the first cannon powered as soon as radar unlocks it.
                try_produce(fam.power, 0, true);
            } else if (intel.budget.allowDepot && cur_stock(fam.depot) == 0 && intel.can_produce(fam.depot) &&
                       (intel.threat.droneRecent ||
                        ((cur_stock("GTGCAN") >= 1 || !intel.can_produce("GTGCAN")) &&
                         (intel.posture == Posture::Expand ||
                          (intel.expansionTarget.has_value() && intel.eco.oreCellsNearHome <= 22))))) {
                produce_with_power(fam.depot, 15, 0, true);
            } else if (intel.budget.allowTech && cur_stock(fam.tech) == 0 && intel.can_produce(fam.tech)) {
                produce_with_power(fam.tech, 25, 0, true);
            } else if (intel.budget.allowDepot && cur_stock(fam.depot) == 0 && intel.can_produce(fam.depot)) {
                produce_with_power(fam.depot, 15, 0, true);
            } else if (cur_stock(fam.factory) < intel.budget.targetFactories && !intel.threat.underAttack &&
                       availCash >= 2400) {
                produce_with_power(fam.factory, 25, 2200, false);
            } else if (intel.budget.allowOrePurifier && cur_stock("GAOREP") == 0 && intel.can_produce("GAOREP")) {
                produce_with_power("GAOREP", 40, 2800, false);
            } else if (simPowerNet < 60 && cur_stock(fam.power) < 8 && intel.can_produce(fam.power)) {
                try_produce(fam.power, 0, true);
            }
        }

        // ---- 4B. Defense lane (Sorian-budgeted Ketroc overlapping ring + France Grand Cannon) ----
        if (haveYard && cur_lane("defense") == 0) {
            const bool coreInfraUp = cur_stock(fam.factory) >= 1 && cur_stock(fam.refinery) >= 1;
            const bool urgentDef = intel.threat.underAttack || intel.threat.rushPressure ||
                                   intel.threat.droneRecent || intel.threat.enemySaboteurs > 0;
            const auto underCap = [&](SV defType) {
                return simDefVal + entity_cost(defType) <= intel.budget.defenseValueCap;
            };

            // Priority 1: Reactive AA (NASAM) against active air threats (e.g. Kirov / Siege Chopper)
            if (intel.threat.airRecent && cur_stock("NASAM") < intel.budget.targetPatriots &&
                intel.can_produce("NASAM")) {
                produce_with_power("NASAM", 10, 0, true);
            }
            // Priority 2: France Grand Cannon (GTGCAN) with power & cash reserve!
            else if (cur_stock("GTGCAN") < intel.budget.targetCannons && intel.can_produce("GTGCAN") &&
                     (underCap("GTGCAN") || cur_stock("GTGCAN") == 0)) {
                if (std::min(simPowerNet, intel.eco.powerNet) >= 120) {
                    try_produce("GTGCAN", 0, true);
                } else if (cur_lane("building") == 0) {
                    try_produce(fam.power, 0, true);
                }
            }
            // Priority 3: Pillbox (GAPILL) — 0 power! Great early exit/mine anchor & anti-drone/dog/saboteur
            else if ((coreInfraUp || urgentDef) && cur_stock("GAPILL") < intel.budget.targetPillboxes &&
                     intel.can_produce("GAPILL") && (underCap("GAPILL") || urgentDef)) {
                try_produce("GAPILL", 0, urgentDef);
            }
            else if (coreInfraUp && intel.can_produce("GAWALL") && perimeter.wants_wall(intel, field) &&
                     underCap("GAWALL")) {
                try_produce("GAWALL", 0, false);
            }
            // Priority 4: Prism Tower (ATESLA) — anti-armor overlap before cannon or at expansion
            else if (coreInfraUp && cur_stock("ATESLA") < intel.budget.targetPrisms &&
                     intel.can_produce("ATESLA") && underCap("ATESLA")) {
                produce_with_power("ATESLA", 20, 0, intel.posture == Posture::Defend);
            }
            // Priority 5: Precautionary Patriot AA once tech & economy are solid
            else if (coreInfraUp && cur_stock("NASAM") < intel.budget.targetPatriots &&
                     intel.can_produce("NASAM") && underCap("NASAM")) {
                produce_with_power("NASAM", 25, 1600, false);
            }
        }

        // ---- 4C. Infantry lane (Engineer for Oil -> Dog Recon -> Garrison E1 -> GGI) ----
        if (intel.have(fam.barracks) > 0 && cur_lane("infantry") < 2) {
            const bool needOilEng = intel.eco.safeNeutralOils > 0 && cur_stock("ENGINEER") < 1 &&
                                    intel.frame >= nextEngineerFrame_ && intel.can_produce("ENGINEER");
            const bool needRepairEng = intel.have("GTGCAN") >= 1 && cur_stock("ENGINEER") == 0 &&
                                       intel.eco.credits >= 2200 && intel.frame >= nextEngineerFrame_ &&
                                       intel.can_produce("ENGINEER") &&
                                       std::any_of(view["buildings"].array().begin(), view["buildings"].array().end(),
                                                   [](const Value& b) {
                                                       return ra_sparring::num(b, "health", 100) <= 50 &&
                                                              ra_sparring::one_of(ra_sparring::text(b, "type"),
                                                                                  {"GACNST", "GTGCAN", "GATECH"});
                                                   });
            const int wantDogs = (intel.threat.enemySaboteurs > 0 || intel.threat.enemyInfantry >= 4) ? 2 : 1;

            if (needOilEng || needRepairEng) {
                if (try_produce("ENGINEER", 0, true)) nextEngineerFrame_ = intel.frame + 360;
            } else if (cur_stock("ADOG") < wantDogs && intel.can_produce("ADOG")) {
                try_produce("ADOG", 0, intel.threat.enemySaboteurs > 0);
            } else if (cur_stock("GGI") < intel.budget.targetGGIs && intel.can_produce("GGI") &&
                       (intel.have(fam.refinery) >= 1 || intel.threat.underAttack)) {
                try_produce("GGI", 0, intel.threat.underAttack || intel.threat.airRecent);
            } else if (cur_stock("E1") < intel.budget.targetGarrisonE1 && intel.can_produce("E1") &&
                       !intel.garrisonPosts.empty() && intel.have(fam.refinery) >= 1) {
                try_produce("E1", 0, intel.threat.rushPressure);
            } else if ((intel.threat.droneRecent || intel.threat.enemySaboteurs > 0) &&
                       cur_stock("E1") < 2 && intel.can_produce("E1")) {
                try_produce("E1", 0, true);
            }
        }

        // ---- 4D. Vehicle lane (Miners -> Expansion MCV -> Mobile QRF -> Timed Mech Push) ----
        if (intel.have(fam.factory) > 0 && cur_lane("vehicle") < 2) {
            const bool minerRecovery = intel.eco.hasOreMap && intel.eco.miners < 2 &&
                                       cur_stock(fam.miner) < 2 && intel.can_produce(fam.miner);

            // 1. Harvester recovery or scaling
            if (minerRecovery) {
                try_produce(fam.miner, 0, true);
            } else if (intel.budget.allowExpandMcv && intel.can_produce(fam.mcv)) {
                // OpenRA Turtle separate MCV expansion!
                try_produce(fam.mcv, 0, true);
            } else if (intel.eco.hasOreMap && cur_stock(fam.miner) < intel.budget.targetMiners &&
                       !intel.threat.heavyAssault && intel.can_produce(fam.miner) &&
                       (intel.mobileArmyCount >= 2 || intel.eco.credits >= 2200)) {
                try_produce(fam.miner, 0, false);
            } else {
                // Combat vehicle composition:
                //   - FV (IFV): AA + anti-drone + anti-infantry escort
                //   - SREF (Prism Tank): siege core for timed krasi0 Advance
                //   - MGTK (Mirage Tank): anti-armor/ambush & Prism screen
                //   - MTNK (Grizzly): early/mid mobile QRF & frontline buffer
                const int wantFv = std::clamp(
                    (intel.threat.airRecent ? 3 : 1) + (intel.threat.droneRecent ? 1 : 0) +
                        (intel.threat.enemyAir / 2) + (intel.posture == Posture::Advance ? 1 : 0),
                    1, 5);
                const bool haveTech = intel.have(fam.tech) > 0;
                const int wantSref = haveTech ? (intel.eco.credits >= 3200 ? 6 : 4) : 0;
                const int wantMgtk = haveTech ? (intel.eco.credits >= 3200 ? 6 : 4) : 0;
                const int wantMtnk = haveTech ? 3 : (intel.posture == Posture::Defend ? 6 : 4);

                const bool urgentVeh = intel.posture == Posture::Defend || intel.threat.underAttack ||
                                       intel.threat.airRecent || intel.mobileArmyCount < 3;

                if (cur_stock("FV") < wantFv && intel.can_produce("FV") &&
                    (intel.threat.airRecent || intel.threat.droneRecent || intel.mobileArmyCount >= 2)) {
                    try_produce("FV", 0, urgentVeh);
                } else if (haveTech && cur_stock("SREF") < wantSref &&
                           cur_stock("SREF") <= cur_stock("MGTK") && intel.can_produce("SREF")) {
                    try_produce("SREF", 0, intel.posture == Posture::Advance);
                } else if (haveTech && cur_stock("MGTK") < wantMgtk && intel.can_produce("MGTK")) {
                    try_produce("MGTK", 0, urgentVeh || intel.posture == Posture::Advance);
                } else if (cur_stock("MTNK") < wantMtnk && intel.can_produce("MTNK")) {
                    try_produce("MTNK", 0, urgentVeh);
                } else if (availCash >= 2400) {
                    // Surplus credits -> snowball mech push!
                    if (haveTech && cur_stock("SREF") <= cur_stock("MGTK") && intel.can_produce("SREF")) {
                        try_produce("SREF", 1400, false);
                    } else if (haveTech && intel.can_produce("MGTK")) {
                        try_produce("MGTK", 1200, false);
                    } else if (intel.can_produce("MTNK")) {
                        try_produce("MTNK", 1000, false);
                    }
                }
            }
        }
    }
};

} // namespace ra_turtle

#endif
