#ifndef RA_TURTLE_MODEL_HPP
#define RA_TURTLE_MODEL_HPP

#include "ra_deployment.hpp"
#include "ra_field.hpp"
#include "ra_knowledge.hpp"
#include "ra_opening.hpp"
#include "ra_shared.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace ra_turtle {

using ra_sparring::Deployment;
using ra_sparring::Facts;
using ra_sparring::Family;
using ra_sparring::Field;
using ra_sparring::Foundation;
using ra_sparring::Orders;
using ra_sparring::Point;
using ra_sparring::SV;
using ra_sparring::Target;
using ra_sparring::TargetLock;
using ra_sparring::Travel;
using ra_sparring::Value;

inline double dist(Point a, Point b) {
    return std::sqrt(static_cast<double>(ra_sparring::dist2(a, b)));
}

inline int cell_key(Point p) { return p.y * 512 + p.x; }

inline Point toward(Point from, Point to, double cells) {
    const double d = dist(from, to);
    if (d < 0.05) return from;
    return {
        std::clamp(static_cast<int>(std::lround(from.x + (to.x - from.x) * cells / d)), 0, 511),
        std::clamp(static_cast<int>(std::lround(from.y + (to.y - from.y) * cells / d)), 0, 511),
    };
}

inline const Facts& entity_facts(SV type, SV category) {
    return category == "building" ? ra_sparring::building_facts(type) : ra_sparring::facts(type);
}

inline double entity_range(SV type, SV category) {
    const auto& f = entity_facts(type, category);
    if (f.range > 0.0) return f.range;
    if (type == "GAPILL") return 5.5;
    if (category == "building" && f.kind == "defense") return 5.5;
    return 0.0;
}

inline int entity_cost(SV type) {
    if (type == "GAWALL") return 100;
    const auto* bf = ra_sparring::find_building(type);
    if (bf && bf->cost > 0) return bf->cost;
    const auto* uf = ra_sparring::find(type);
    if (uf && uf->cost > 0) return uf->cost;
    if (const auto* nf = ra_sparring::find_naval(type); nf && nf->cost > 0) return nf->cost;
    return 600;
}

inline bool is_air_entity(const Value& row) {
    return ra_sparring::target_class(ra_sparring::text(row, "type"), ra_sparring::text(row, "category")) == Target::Air;
}

inline bool is_mcv_type(SV type) {
    return ra_sparring::one_of(type, {"AMCV", "SMCV", "PCV"});
}

inline bool is_miner_type(SV type) {
    return ra_sparring::one_of(type, {"CMIN", "HARV", "SMIN"});
}

inline bool is_conyard_type(SV type) {
    return ra_sparring::one_of(type, {"GACNST", "NACNST", "YACNST"});
}

inline bool is_saboteur_type(SV type) {
    return ra_sparring::is_engineer(type) || ra_sparring::one_of(type, {"SPY", "TANY", "GHOST", "BORIS", "TERROR", "IVAN"});
}

inline bool is_artillery_type(SV type) {
    return ra_sparring::one_of(type, {"V3", "SREF", "TELE", "SCHP", "SCHD", "DRED", "CARRIER", "BSUB"});
}

inline bool is_mobile_combat(const Value& u) {
    const SV type = ra_sparring::text(u, "type");
    const SV cat = ra_sparring::text(u, "category");
    if (cat == "building" || cat == "naval") return false;
    if (is_mcv_type(type) || is_miner_type(type) || ra_sparring::is_engineer(type) || type == "SPY") return false;
    if (ra_sparring::text(u, "mode") == "repair") return false;
    const auto& f = ra_sparring::facts(type);
    return f.range > 0.0 || f.vs[0] > 0 || f.vs[1] > 0 || f.vs[2] > 0 || f.vs[3] > 0;
}

// =============================================================================
// In-game posture driven by visible resource flow, economy maturity & threats.
// Synthesizes:
//   - SC2 Ketroc (overlapping defenses + mobile QRF protecting base & expand)
//   - BW krasi0  (hold resource lines & approaches before timed mech push)
//   - OpenRA Turtle (resource protection, valid sites, separate MCV expansion)
//   - SupCom Sorian Turtle (explicit defense / tech / expansion budgeting)
// =============================================================================
enum class Posture {
    Opening,    // Deploy starting MCV, core power/rax/ref/factory, early scout/oil/garrison
    Hold,       // Fortify exits/mine/chokes, garrison, tech to GATECH + GTGCAN, build mech core
    Defend,     // Active raid/siege/air/saboteur threat at home, mine, or expansion
    Expand,     // Secure & deploy separate MCV (or forward ref) at secondary ore patch
    Advance,    // Timed mech siege push (SREF/MGTK/MTNK/FV) while retaining rear guard
    LastStand,  // Zero ConYards or catastrophic collapse: recover MCV or all-in defense
};

struct OrePatch {
    Point center{};
    int cells = 0;
    int gems = 0;
    double distHome = 0.0;
    double nearestRefDist = 999.0;
    double nearestYardDist = 999.0;
    int hazard = 0;
    double score = 0.0;
};

struct GarrisonPost {
    SV id; // Current-tick alias only (never stored across ticks)
    Point at{};
    int cell = 0;
    int occupants = 0;
    int capacity = 0;
    int desired = 0;
    int health = 100;
    bool isOwn = false;
    double score = 0.0;
};

struct RememberedBuilding {
    std::string type;
    Point at{};
    int seenFrame = -10000;
    int value = 10;
    bool poweredDefense = false;
    bool isDefense = false;
    bool isCore = false;
};

struct ResourceFlow {
    int credits = 0;
    int powerOutput = 0;
    int powerDrain = 0;
    int powerNet = 0;
    double incomePerMin = 0.0;      // Smoothed positive credit inflow estimate
    double spendPerMin = 0.0;       // Smoothed credit spend estimate
    int miners = 0;
    int refineries = 0;
    int ownedOils = 0;
    int safeNeutralOils = 0;
    int oreCellsNearHome = 0;
    int totalKnownOre = 0;
    int gemCellsKnown = 0;
    bool hasOreMap = false;
    bool ecoHealthy = false;
    bool ecoStrapped = false;
};

struct ThreatReport {
    int nearHome = 0;
    int nearMine = 0;
    int nearExpand = 0;
    int enemyArmor = 0;
    int enemyInfantry = 0;
    int enemyAir = 0;
    int enemyArtillery = 0;
    int enemyDesolators = 0;
    int enemyDrones = 0;
    int enemySaboteurs = 0;
    int enemyPoweredDefs = 0;
    int enemyBuildingsVisible = 0;
    double homeThreatPower = 0.0;
    double expandThreatPower = 0.0;
    bool airRecent = false;
    bool droneRecent = false;
    bool desoRecent = false;
    bool rushPressure = false;
    bool underAttack = false;
    bool heavyAssault = false;
    std::optional<Point> primaryThreatPos;
    std::optional<Point> airThreatAsset;
};

struct Budget {
    int defenseValueCap = 2500;     // Sorian cap on total static defense value
    int currentDefenseValue = 0;
    int reserveCash = 0;            // Reserved cash for next priority investment
    SV reserveTarget{};             // What we are reserving cash for
    int targetCannons = 0;
    int targetPillboxes = 0;
    int targetPrisms = 0;
    int targetPatriots = 0;
    int targetMiners = 0;
    int targetRefineries = 1;
    int targetFactories = 1;
    int targetGarrisonE1 = 0;
    int targetGGIs = 2;
    bool allowTech = false;
    bool allowDepot = false;
    bool allowExpandMcv = false;
    bool allowOrePurifier = false;
};

struct ActionIndex {
    std::unordered_map<SV, const Value*> produce;
    std::unordered_map<SV, const Value*> resume;
    std::unordered_map<SV, const Value*> cancel;
    std::unordered_map<SV, const Value*> hold;
    std::unordered_map<SV, const Value*> repair;
    std::unordered_map<SV, const Value*> sell;
    std::unordered_map<SV, std::vector<const Value*>> place;
    std::unordered_map<SV, std::vector<const Value*>> byUnit;
    std::vector<const Value*> deployMcv;
};

class TurtleIntel {
public:
    Posture posture = Posture::Opening;
    int postureSinceFrame = 0;
    int tick = 0;
    int frame = 0;
    int lastFrame = -1000000;

    const Family* family = &ra_sparring::allied_opening;
    Point home{52, 52};
    Point mapCenter{52, 52};
    Point enemyAxis{52, 52};
    Point primaryChoke{52, 52};
    Point rearGuardPost{52, 52};
    Point stagingPost{52, 52};
    std::optional<Point> homeYard;
    std::optional<Point> expandYard;
    std::optional<Point> activeMine;
    std::optional<Point> expansionTarget;
    std::optional<Point> enemyCore;
    std::vector<Point> chokes;
    std::vector<Point> baseExits;
    std::vector<Point> conyards;
    std::vector<Foundation> producerExits;

    ResourceFlow eco{};
    ThreatReport threat{};
    Budget budget{};
    ActionIndex actions{};

    std::unordered_map<SV, int> owned;
    std::unordered_map<SV, int> queued;
    std::unordered_map<SV, int> queuedByLane;
    std::unordered_map<SV, const Value*> ownUnits;
    std::unordered_map<SV, const Value*> ownBuildings;
    std::unordered_map<SV, const Value*> enemyMap;
    std::unordered_map<SV, const Value*> neutralMap;

    std::vector<OrePatch> orePatches;
    std::vector<GarrisonPost> garrisonPosts;
    std::unordered_map<int, RememberedBuilding> rememberedEnemies;

    // Persistent cross-tick state (only coordinates/counts, never entity aliases)
    std::unordered_map<int, int> knownOre; // cell -> 1 ore, 2 gems
    std::unordered_map<int, int> neutralGarrisonOcc;
    std::unordered_map<int, int> garrisonCooldown;
    int lastCreditSampleFrame = -1;
    int lastCredits = -1;
    double emaIncome = 0.0;
    double emaSpend = 0.0;
    int airSeenUntil = -10000;
    int droneSeenUntil = -10000;
    int desoSeenUntil = -10000;
    int raidAlertUntil = -10000;
    int oreSurveyAt = -1;
    int lastOreSeenFrame = -10000;
    int peakArmyValue = 0;
    int mobileArmyCount = 0;
    int mobileArmyValue = 0;
    int siegeUnitCount = 0;
    int aaUnitCount = 0;
    bool cannonOfferedEver = false;
    bool settledHome = false;
    bool hasPausedBuild = false;
    bool hasPausedVehicle = false;
    double constructionDebt = 0.0;

    int stock(SV t) const {
        int total = 0;
        if (const auto it = owned.find(t); it != owned.end()) total += it->second;
        if (const auto it = queued.find(t); it != queued.end()) total += it->second;
        return total;
    }

    int have(SV t) const {
        const auto it = owned.find(t);
        return it == owned.end() ? 0 : it->second;
    }

    int in_lane(SV t) const {
        const auto it = queued.find(t);
        return it == queued.end() ? 0 : it->second;
    }

    int lane_queued(SV lane) const {
        const auto it = queuedByLane.find(lane);
        return it == queuedByLane.end() ? 0 : it->second;
    }

    bool can_produce(SV t) const { return !t.empty() && actions.produce.contains(t); }

    std::optional<Point> best_enemy_building(Point from) const {
        std::optional<Point> best;
        double bestScore = -1e18;
        for (const auto& [_, b] : rememberedEnemies) {
            const double sc = b.value * 3.0 + (b.isCore ? 24.0 : 0.0) - dist(from, b.at) * 0.9;
            if (sc > bestScore) {
                bestScore = sc;
                best = b.at;
            }
        }
        return best;
    }

    void clear_step_views() {
        owned.clear();
        queued.clear();
        queuedByLane.clear();
        ownUnits.clear();
        ownBuildings.clear();
        enemyMap.clear();
        neutralMap.clear();
        conyards.clear();
        producerExits.clear();
        garrisonPosts.clear();
        actions = ActionIndex{};
        budget.reserveTarget = {};
    }

    void reset() {
        clear_step_views();
        *this = TurtleIntel{};
    }

    void update(const Value& view, const ra_arena::TerrainGrid& grid, const Field& field) {
        tick = ra_sparring::num(view, "tick");
        frame = ra_sparring::num(view, "frame", tick * 16);
        if (frame < lastFrame) reset();
        lastFrame = frame;

        family = &ra_sparring::opening_family(view);
        mapCenter = ra_sparring::rally(view);

        // Clear per-step tables
        clear_step_views();
        threat = ThreatReport{};
        eco = ResourceFlow{};
        mobileArmyCount = 0;
        mobileArmyValue = 0;
        siegeUnitCount = 0;
        aaUnitCount = 0;
        hasPausedBuild = false;
        hasPausedVehicle = false;
        constructionDebt = 0.0;

        // 1. Index own buildings & units
        const auto& buildings = view["buildings"].array();
        const auto& units = view["units"].array();
        const auto& enemies = view["enemies"].array();
        const auto& neutrals = view["neutralBuildings"].array();
        const auto& production = view["production"].array();
        const auto& actList = view["actions"].array();

        int installedPower = 0;
        int currentDefVal = 0;
        for (const auto& b : buildings) {
            const SV id = ra_sparring::text(b, "id");
            const SV type = ra_sparring::text(b, "type");
            const Point p = ra_sparring::point(b);
            ++owned[type];
            ownBuildings.emplace(id, &b);
            const auto& bf = ra_sparring::building_facts(type);
            if (bf.power > 0) {
                installedPower += bf.power * std::clamp(ra_sparring::num(b, "health", 100), 0, 100) / 100;
            }
            if (bf.kind == "defense") currentDefVal += bf.cost;
            if (type == "CAOILD") ++eco.ownedOils;
            if (is_conyard_type(type)) conyards.push_back(p);
            if (ra_sparring::ground_exit(type)) producerExits.push_back(ra_sparring::foundation(p, type));
        }

        // Anchor home & expansion ConYards cleanly
        if (!conyards.empty()) {
            if (!settledHome || !homeYard) {
                home = {conyards.front().x + 1, conyards.front().y + 1};
                homeYard = conyards.front();
                settledHome = true;
            } else {
                // Keep homeYard attached to nearest surviving ConYard
                const Point prevHome = home;
                Point closest = conyards.front();
                int bestD = ra_sparring::dist2(prevHome, closest);
                for (Point cy : conyards) {
                    const int d = ra_sparring::dist2(prevHome, cy);
                    if (d < bestD) { bestD = d; closest = cy; }
                }
                homeYard = closest;
                if (bestD > 144) home = {closest.x + 1, closest.y + 1};
            }
            expandYard.reset();
            for (Point cy : conyards) {
                if (homeYard && ra_sparring::dist2(cy, *homeYard) >= 100) {
                    expandYard = cy;
                    break;
                }
            }
        } else {
            homeYard.reset();
            expandYard.reset();
            if (!settledHome) home = ra_sparring::base_position(view, *family);
        }

        for (const auto& u : units) {
            const SV id = ra_sparring::text(u, "id");
            const SV type = ra_sparring::text(u, "type");
            ++owned[type];
            ownUnits.emplace(id, &u);
            if (is_miner_type(type)) ++eco.miners;
            if (is_mobile_combat(u)) {
                const auto& uf = ra_sparring::facts(type);
                const int val = uf.cost > 0 ? uf.cost : 400;
                if (type != "ADOG" && type != "DOG") {
                    ++mobileArmyCount;
                    mobileArmyValue += val;
                }
                if (ra_sparring::one_of(type, {"SREF", "MGTK", "BFRT"})) ++siegeUnitCount;
                if (uf.vs[3] > 0) ++aaUnitCount;
            }
        }
        peakArmyValue = std::max(peakArmyValue, mobileArmyValue);

        // 2. Index production queues
        for (const auto& q : production) {
            const SV type = ra_sparring::text(q, "type");
            const SV lane = ra_sparring::text(q, "category");
            const SV state = ra_sparring::text(q, "state");
            const int tail = std::max(0, ra_sparring::num(q, "queued"));
            const int count = tail + (state != "queued" ? 1 : 0);
            if (count <= 0) continue;
            queued[type] += count;
            queuedByLane[lane] += count;
            if (state == "paused") {
                if (lane == "building" || lane == "defense") hasPausedBuild = true;
                if (lane == "vehicle") hasPausedVehicle = true;
            }
            const double remFrac = ra_sparring::one_of(state, {"ready", "queued"})
                ? 0.0 : 1.0 - std::clamp(ra_sparring::num(q, "progress"), 0, 100) / 100.0;
            if (lane == "building" || lane == "defense") {
                constructionDebt += entity_cost(type) * remFrac;
                if (lane == "defense") currentDefVal += entity_cost(type) * count;
            }
        }

        // 3. Index actions
        for (const auto& a : actList) {
            const SV kind = ra_sparring::text(a, "kind");
            const SV type = ra_sparring::text(a, "type");
            if (kind == "produce") {
                actions.produce[type] = &a;
                if (type == "GTGCAN") cannonOfferedEver = true;
            } else if (kind == "resume") {
                actions.resume[type] = &a;
            } else if (kind == "cancel") {
                actions.cancel[type] = &a;
            } else if (kind == "hold") {
                actions.hold[type] = &a;
            } else if (kind == "place") {
                actions.place[type].push_back(&a);
            } else if (kind == "repair") {
                actions.repair[ra_sparring::text(a, "unit")] = &a;
            } else if (kind == "sell") {
                actions.sell[ra_sparring::text(a, "unit")] = &a;
            } else {
                const SV uid = ra_sparring::text(a, "unit");
                if (!uid.empty()) {
                    actions.byUnit[uid].push_back(&a);
                    if (kind == "deploy") {
                        if (const auto it = ownUnits.find(uid); it != ownUnits.end() &&
                            is_mcv_type(ra_sparring::text(*it->second, "type"))) {
                            actions.deployMcv.push_back(&a);
                        }
                    }
                }
            }
        }

        // 4. Economy & resource flow measurement
        const auto& ecoJson = view["economy"];
        eco.credits = ra_sparring::num(ecoJson, "credits");
        eco.powerOutput = ra_sparring::num(ecoJson, "powerOutput");
        eco.powerDrain = ra_sparring::num(ecoJson, "powerDrain");
        if (eco.powerOutput == 0 && installedPower > eco.powerDrain) {
            eco.powerOutput = installedPower;
        }
        eco.powerNet = eco.powerOutput - eco.powerDrain;
        eco.refineries = have(family->refinery);

        if (lastCreditSampleFrame >= 0 && frame > lastCreditSampleFrame) {
            const int df = frame - lastCreditSampleFrame;
            const int dc = eco.credits - lastCredits;
            const double perMin = 2700.0 / std::max(1, df);
            const double alpha = std::clamp(df / 450.0, 0.04, 0.35);
            if (dc > 0) emaIncome = (1.0 - alpha) * emaIncome + alpha * (dc * perMin);
            else emaIncome = (1.0 - alpha * 0.25) * emaIncome;
            if (dc < 0) emaSpend = (1.0 - alpha) * emaSpend + alpha * ((-dc) * perMin);
            else emaSpend = (1.0 - alpha * 0.25) * emaSpend;
        }
        lastCreditSampleFrame = frame;
        lastCredits = eco.credits;
        eco.incomePerMin = emaIncome;
        eco.spendPerMin = emaSpend;

        // 5. Update persistent ore map from TerrainGrid (works for binary VIEW1/GRID1 and JSON!)
        update_ore_memory(view, grid, field);

        // 6. Index enemies & threat assessment
        std::unordered_set<int> visibleEnemyCells;
        double closestEnemyCoreD = 1e18;
        double worstHomeThreatScore = -1.0;

        for (const auto& e : enemies) {
            const SV id = ra_sparring::text(e, "id");
            const SV type = ra_sparring::text(e, "type");
            const SV cat = ra_sparring::text(e, "category");
            const Point ep = ra_sparring::point(e);
            enemyMap.emplace(id, &e);

            const auto& ef = entity_facts(type, cat);
            const double erange = entity_range(type, cat);
            const double dHome = dist(home, ep);
            const double dMine = activeMine ? dist(*activeMine, ep) : 999.0;
            const double dExpand = expandYard ? dist(*expandYard, ep) : 999.0;

            if (cat == "building") {
                ++threat.enemyBuildingsVisible;
                const int ck = cell_key(ep);
                visibleEnemyCells.insert(ck);
                const bool core = ra_sparring::one_of(ef.kind, {"conyard", "production", "refinery", "tech"});
                int bval = ra_sparring::kill_value(type);
                if (core) bval += 20;
                else if (ef.kind == "power" || ef.kind == "defense") bval += 10;
                rememberedEnemies[ck] = RememberedBuilding{
                    std::string(type), ep, frame, bval, ef.kind == "defense" && ef.powered,
                    ef.kind == "defense", core};
                if (ef.kind == "defense" && ef.powered) ++threat.enemyPoweredDefs;
                if (core && dHome < closestEnemyCoreD) {
                    closestEnemyCoreD = dHome;
                    enemyCore = ep;
                }
                // Clear our neutral garrison count if enemy took a building at this cell
                neutralGarrisonOcc.erase(ck);
            }

            if (is_saboteur_type(type)) {
                ++threat.enemySaboteurs;
                if (dHome <= 22.0 || dExpand <= 18.0) raidAlertUntil = std::max(raidAlertUntil, frame + 700);
            }
            if (type == "DRON") {
                ++threat.enemyDrones;
                if (dHome <= 30.0 || dMine <= 18.0) droneSeenUntil = std::max(droneSeenUntil, frame + 600);
            }
            if (type == "DESO") {
                ++threat.enemyDesolators;
                if (dHome <= 34.0) desoSeenUntil = std::max(desoSeenUntil, frame + 900);
            }
            if (is_artillery_type(type)) ++threat.enemyArtillery;

            const bool flying = is_air_entity(e);
            if (flying) {
                ++threat.enemyAir;
                airSeenUntil = std::max(airSeenUntil, frame + 800);
            } else if (cat == "infantry" && !is_saboteur_type(type)) {
                ++threat.enemyInfantry;
            } else if (cat == "vehicle" && !is_miner_type(type) && !is_mcv_type(type)) {
                ++threat.enemyArmor;
            }

            const bool combatant = (cat != "building") && !is_miner_type(type) && !is_mcv_type(type) &&
                                   (ef.vs[0] > 0 || ef.vs[1] > 0 || ef.vs[2] > 0 || ef.vs[3] > 0 || is_saboteur_type(type));
            if (combatant || (cat == "building" && ef.kind == "defense" && dHome <= erange + 5.0)) {
                const double pwr = std::max(0.35, entity_cost(type) / 700.0) *
                    (std::clamp(ra_sparring::num(e, "health", 100), 10, 100) / 100.0);
                const bool hitsHome = dHome <= std::max(21.0, erange + 5.0);
                const bool hitsMine = activeMine && dMine <= std::max(14.0, erange + 4.0);
                const bool hitsExpand = expandYard && dExpand <= std::max(18.0, erange + 5.0);
                if (hitsHome) {
                    ++threat.nearHome;
                    threat.homeThreatPower += pwr;
                }
                if (hitsMine) ++threat.nearMine;
                if (hitsExpand) {
                    ++threat.nearExpand;
                    threat.expandThreatPower += pwr;
                }
                if (hitsHome || hitsMine || hitsExpand) {
                    const double urgency = pwr * 20.0 + (is_saboteur_type(type) ? 35.0 : 0.0) +
                        (is_artillery_type(type) ? 28.0 : 0.0) + (type == "DRON" ? 25.0 : 0.0) -
                        std::min({dHome, dMine, dExpand}) * 0.6;
                    if (urgency > worstHomeThreatScore) {
                        worstHomeThreatScore = urgency;
                        threat.primaryThreatPos = ep;
                    }
                }
            }
        }

        // Purge destroyed/cleared remembered enemy buildings
        std::erase_if(rememberedEnemies, [&](const auto& kv) {
            if (visibleEnemyCells.contains(kv.first)) return false;
            return field.visible(kv.second.at) || frame - kv.second.seenFrame > 18000;
        });
        if (enemyCore && field.visible(*enemyCore)) {
            const bool stillThere = std::any_of(enemies.begin(), enemies.end(), [&](const Value& e) {
                return ra_sparring::text(e, "category") == "building" &&
                       ra_sparring::dist2(ra_sparring::point(e), *enemyCore) <= 64;
            });
            if (!stillThere) enemyCore = best_enemy_building(home);
        }
        if (!enemyCore) enemyCore = best_enemy_building(home);
        enemyAxis = enemyCore.value_or(mapCenter);

        threat.airRecent = threat.enemyAir > 0 || frame < airSeenUntil;
        threat.droneRecent = threat.enemyDrones > 0 || frame < droneSeenUntil;
        threat.desoRecent = threat.enemyDesolators > 0 || frame < desoSeenUntil;
        threat.underAttack = threat.nearHome > 0 || threat.nearMine > 0 || threat.nearExpand > 0;
        threat.heavyAssault = threat.homeThreatPower >= 3.2 || threat.expandThreatPower >= 3.2 ||
                              threat.nearHome >= 4 || threat.enemyArtillery >= 2;
        threat.rushPressure = frame < 9500 && (threat.nearHome >= 2 || threat.enemyArmor >= 3);

        // Identify most exposed key asset if enemy air is present
        if (threat.enemyAir > 0) {
            double bestAirScore = -1.0;
            for (const auto& b : buildings) {
                const auto& bf = ra_sparring::building_facts(ra_sparring::text(b, "type"));
                if (!ra_sparring::one_of(bf.kind, {"conyard", "power", "refinery", "production", "tech", "defense"})) continue;
                const Point bp = ra_sparring::point(b);
                int attackers = 0;
                for (const auto& e : enemies) {
                    if (is_air_entity(e) && dist(bp, ra_sparring::point(e)) <= 18.0) ++attackers;
                }
                if (attackers == 0) continue;
                bool covered = false;
                for (const auto& aa : buildings) {
                    const auto& af = ra_sparring::building_facts(ra_sparring::text(aa, "type"));
                    if (af.vs[3] > 0 && dist(bp, ra_sparring::point(aa)) <= std::max(8.0, af.range - 2.0)) {
                        covered = true;
                        break;
                    }
                }
                if (!covered) {
                    const double sc = attackers * 10.0 + (bf.kind == "conyard" || bf.kind == "power" ? 8.0 : 0.0) -
                        dist(bp, home) * 0.1;
                    if (sc > bestAirScore) {
                        bestAirScore = sc;
                        threat.airThreatAsset = bp;
                    }
                }
            }
        }

        // 7. Index neutral buildings (oils & garrisonable structures)
        for (const auto& n : neutrals) {
            const SV id = ra_sparring::text(n, "id");
            const SV type = ra_sparring::text(n, "type");
            const Point np = ra_sparring::point(n);
            neutralMap.emplace(id, &n);
            if (ra_sparring::one_of(type, {"CAOILD", "CAAIRP"})) {
                if (dist(home, np) <= 44.0 && field.hazard(np, Travel::Land) < 30) {
                    bool enemyOnSite = false;
                    for (const auto& e : enemies) {
                        if (dist(np, ra_sparring::point(e)) <= 9.0) { enemyOnSite = true; break; }
                    }
                    if (!enemyOnSite) ++eco.safeNeutralOils;
                }
            }
        }

        // 8. Geometry: chokes, exits, guard & staging posts
        update_geometry(field);

        // 9. Garrisonable buildings survey (Urban Rush & urban map awareness)
        update_garrison_posts(view);

        // 10. Evaluate eco health & Posture state machine
        eco.ecoHealthy = (eco.miners >= 2 || eco.ownedOils >= 2 || !eco.hasOreMap) &&
                         eco.powerNet >= 0 && !hasPausedBuild;
        eco.ecoStrapped = eco.credits < 700 && (hasPausedBuild || hasPausedVehicle || eco.miners == 0);

        update_posture();

        // 11. Compute Sorian-inspired defense / tech / expansion budgets
        compute_budget(currentDefVal);
    }

private:
    void update_ore_memory(const Value& view, const ra_arena::TerrainGrid& grid, const Field& field) {
        for (const std::uint32_t packed : grid.samples()) {
            const Point p{static_cast<int>(packed % 512), static_cast<int>(packed / 512)};
            const int kind = grid.kind_at(p.x, p.y);
            const int k = cell_key(p);
            if (kind == 5) {
                knownOre[k] = grid.gems_at(p.x, p.y) > 0 ? 2 : 1;
                lastOreSeenFrame = frame;
            } else if (kind >= 0) {
                knownOre.erase(k);
            }
        }
        // Harvest offers also hint ore locations
        for (const auto& a : view["actions"].array()) {
            if (ra_sparring::text(a, "kind") == "harvest" && a["x"].is_number() && a["y"].is_number()) {
                const Point p = ra_sparring::point(a);
                if (ra_sparring::field_valid(p)) {
                    knownOre.try_emplace(cell_key(p), 1);
                    lastOreSeenFrame = frame;
                }
            }
        }

        eco.totalKnownOre = static_cast<int>(knownOre.size());
        eco.gemCellsKnown = 0;
        eco.oreCellsNearHome = 0;
        for (const auto& [k, flavor] : knownOre) {
            const Point p{k % 512, k / 512};
            if (flavor == 2) ++eco.gemCellsKnown;
            if (ra_sparring::dist2(p, home) <= 26 * 26) ++eco.oreCellsNearHome;
        }
        eco.hasOreMap = eco.totalKnownOre >= 4 || eco.miners > 0;

        if (frame < oreSurveyAt && !orePatches.empty()) return;
        oreSurveyAt = frame + 48;

        // Bin ore into 8x8 spatial clusters to find main mine & expansion patches
        struct Bin { int sx{}, sy{}, wsum{}, cells{}, gems{}; };
        std::map<int, Bin> bins;
        for (const auto& [k, flavor] : knownOre) {
            const int x = k % 512, y = k / 512;
            const int bk = (y / 8) * 64 + (x / 8);
            const int w = flavor == 2 ? 2 : 1;
            auto& b = bins[bk];
            b.sx += x * w;
            b.sy += y * w;
            b.wsum += w;
            ++b.cells;
            if (flavor == 2) ++b.gems;
        }

        std::vector<Point> refPos;
        for (const auto& b : view["buildings"].array()) {
            if (ra_sparring::text(b, "type") == family->refinery) refPos.push_back(ra_sparring::point(b));
        }

        orePatches.clear();
        activeMine.reset();
        expansionTarget.reset();

        double bestMainScore = 1e18;
        double bestExpScore = -1e18;
        const auto& enemies = view["enemies"].array();

        for (const auto& [_, b] : bins) {
            if (b.cells < 2) continue;
            OrePatch patch;
            patch.center = {b.sx / std::max(1, b.wsum), b.sy / std::max(1, b.wsum)};
            patch.cells = b.cells;
            patch.gems = b.gems;
            patch.distHome = dist(home, patch.center);
            patch.hazard = field.hazard(patch.center, Travel::Land);
            int liveEnemyNear = 0;
            for (const auto& e : enemies) {
                const SV et = ra_sparring::text(e, "type");
                if (is_miner_type(et) || is_mcv_type(et)) continue;
                const double de = dist(patch.center, ra_sparring::point(e));
                if (de <= 12.0) ++liveEnemyNear;
            }
            patch.hazard += liveEnemyNear * 22;
            for (Point rp : refPos) patch.nearestRefDist = std::min(patch.nearestRefDist, dist(rp, patch.center));
            for (Point cy : conyards) patch.nearestYardDist = std::min(patch.nearestYardDist, dist(cy, patch.center));

            // Avoid patches sitting right inside enemy base; Ketroc dynamic switch away from hot patches
            const double distEnemy = enemyCore ? dist(*enemyCore, patch.center) : 999.0;
            const double mainCost = patch.distHome + patch.hazard * 0.45 + liveEnemyNear * 14.0 -
                                    std::min(patch.cells, 16) * 0.35 - patch.gems * 0.6;
            if (patch.distHome <= 38.0 && mainCost < bestMainScore) {
                bestMainScore = mainCost;
                activeMine = patch.center;
            }

            // Expansion candidate: rich enough, distinct from existing refineries, not inside enemy main
            if (patch.cells >= 4 && patch.nearestRefDist >= 11.0 && patch.distHome >= 14.0 &&
                patch.distHome <= 78.0 && distEnemy >= 18.0 && patch.hazard <= 45) {
                patch.score = std::min(patch.cells, 28) * 1.4 + patch.gems * 2.5 +
                              std::min(patch.nearestRefDist, 26.0) * 1.2 - patch.distHome * 0.75 -
                              patch.hazard * 0.6;
                if (patch.score > bestExpScore) {
                    bestExpScore = patch.score;
                    expansionTarget = patch.center;
                }
            }
            orePatches.push_back(patch);
        }
    }

    void update_geometry(const Field& field) {
        chokes = field.necks(home, 24);
        if (!chokes.empty()) {
            std::stable_sort(chokes.begin(), chokes.end(), [&](Point a, Point b) {
                return ra_sparring::dist2(a, enemyAxis) < ra_sparring::dist2(b, enemyAxis);
            });
        }
        primaryChoke = chokes.empty() ? toward(home, enemyAxis, 8.5) : chokes.front();

        baseExits.clear();
        for (Point c : chokes) {
            if (baseExits.size() < 3) baseExits.push_back(c);
        }
        if (baseExits.empty()) {
            baseExits.push_back(toward(home, enemyAxis, 8.0));
            if (activeMine) baseExits.push_back(toward(home, *activeMine, 6.0));
        }

        // Rear guard sits between home exit and active mine (Ketroc mobile QRF)
        if (activeMine && dist(home, *activeMine) <= 26.0) {
            rearGuardPost = Point{(primaryChoke.x + activeMine->x + home.x) / 3,
                                  (primaryChoke.y + activeMine->y + home.y) / 3};
        } else {
            rearGuardPost = toward(home, primaryChoke, std::min(7.5, dist(home, primaryChoke)));
        }

        // Forward staging post outside our primary choke for timed Advance push
        stagingPost = toward(primaryChoke, enemyAxis, 5.0);
        if (field.hazard(stagingPost, Travel::Land) > 40) {
            stagingPost = toward(home, primaryChoke, std::max(4.0, dist(home, primaryChoke) - 2.0));
        }
    }

    void update_garrison_posts(const Value& view) {
        std::erase_if(garrisonCooldown, [&](const auto& kv) { return frame >= kv.second; });

        auto evaluate = [&](const Value& b, bool isOwn) {
            const int cap = ra_sparring::num(b, "capacity");
            const int hp = ra_sparring::num(b, "health", 100);
            if (cap <= 0 || hp < 45) return;
            const Point bp = ra_sparring::point(b);
            const int ck = cell_key(bp);
            if (const auto it = garrisonCooldown.find(ck); it != garrisonCooldown.end() && frame < it->second) return;

            const int reportedOcc = ra_sparring::num(b, "occupants");
            const int occ = isOwn ? reportedOcc : std::max(reportedOcc, neutralGarrisonOcc[ck]);
            if (occ >= cap) return;

            const double dHome = dist(bp, home);
            const double dChoke = dist(bp, primaryChoke);
            const double dMine = activeMine ? dist(bp, *activeMine) : 999.0;
            const double dExpand = expandYard ? dist(bp, *expandYard) : (expansionTarget ? dist(bp, *expansionTarget) : 999.0);

            bool nearOil = false;
            for (const auto& ob : view["buildings"].array()) {
                if (ra_sparring::text(ob, "type") == "CAOILD" && dist(bp, ra_sparring::point(ob)) <= 12.0) {
                    nearOil = true;
                    break;
                }
            }
            if (dHome > 34.0 && dMine > 14.0 && dExpand > 16.0 && !nearOil) return;

            // Score by actual defensive coverage: choke/exit, mine, expansion, forward axis
            double sc = 42.0 - std::min(38.0, dHome * 0.75) + std::min(cap, 6) * 2.0;
            if (dChoke <= 12.0) sc += (12.0 - dChoke) * 2.4;
            if (dMine <= 12.0) sc += (12.0 - dMine) * 2.0;
            if (dExpand <= 14.0) sc += (14.0 - dExpand) * 1.5;
            if (nearOil) sc += 14.0;
            if (occ > 0) sc += 10.0; // Finish filling an active bunker
            if (dist(bp, enemyAxis) < dist(home, enemyAxis)) {
                sc += std::min(16.0, (dist(home, enemyAxis) - dist(bp, enemyAxis)) * 0.85);
            }
            // Don't garrison directly under heavy enemy tank/turret fire if empty
            if (occ == 0) {
                for (const auto& e : view["enemies"].array()) {
                    const double de = dist(bp, ra_sparring::point(e));
                    if (de <= 7.0) { sc -= 28.0; break; }
                }
            }
            if (sc > 12.0) {
                const int want = std::min(cap, dChoke <= 11.0 || dMine <= 10.0 ? 4 : 3);
                garrisonPosts.push_back({ra_sparring::text(b, "id"), bp, ck, occ, cap, want, hp, isOwn, sc});
            }
        };

        for (const auto& b : view["buildings"].array()) evaluate(b, true);
        for (const auto& n : view["neutralBuildings"].array()) evaluate(n, false);

        std::stable_sort(garrisonPosts.begin(), garrisonPosts.end(), [](const GarrisonPost& a, const GarrisonPost& b) {
            if (a.score != b.score) return a.score > b.score;
            return a.cell < b.cell;
        });
        if (garrisonPosts.size() > 3) garrisonPosts.resize(3);
    }

    void update_posture() {
        const Posture prev = posture;
        const bool haveYard = !conyards.empty();
        const bool haveMcv = have(family->mcv) > 0 || in_lane(family->mcv) > 0;
        const bool haveProd = have(family->factory) > 0 || have(family->barracks) > 0;
        const bool canRebuildMcv = haveMcv || can_produce(family->mcv);

        if (!haveYard && !haveMcv && (!haveProd || !canRebuildMcv)) {
            posture = Posture::LastStand;
        } else if (!haveYard || have(family->refinery) == 0 || have(family->factory) == 0) {
            posture = Posture::Opening;
        } else {
            const bool haveTech = have(family->tech) > 0;
            const bool haveCannon = have("GTGCAN") > 0 || have("ATESLA") > 0;
            const bool strongDefenseShell = haveCannon || (have("GAPILL") >= 2 && have("GGI") >= 2);

            // Timed krasi0 mech push readiness (dynamic by army strength + economy/ore pacing)
            const bool mechCriticalMass =
                (haveTech && siegeUnitCount >= 3 && mobileArmyCount >= 6 && mobileArmyValue >= 5200) ||
                (mobileArmyCount >= 8 && mobileArmyValue >= 6200) ||
                (frame >= 15000 && siegeUnitCount >= 2 && mobileArmyCount >= 5 && mobileArmyValue >= 4600) ||
                (frame >= 20000 && mobileArmyCount >= 5 && mobileArmyValue >= 4200);

            const bool oreRunningDry = eco.hasOreMap && eco.oreCellsNearHome <= 10 && !expandYard &&
                                       mobileArmyCount >= 5 && frame >= 9500;
            const bool enemyWeakened = enemyCore.has_value() && threat.enemyBuildingsVisible > 0 &&
                                       threat.enemyArmor <= 2 && mobileArmyCount >= 6 && frame >= 8500;

            const bool wantExpand = !expandYard && expansionTarget.has_value() && eco.hasOreMap &&
                                    !threat.heavyAssault && eco.powerNet >= 0 &&
                                    have(family->refinery) >= 1 && mobileArmyCount >= 2 &&
                                    (haveTech || have(family->radar) > 0 || eco.oreCellsNearHome <= 24 ||
                                     eco.credits >= 2400 || frame >= 7500);

            // Hysteresis so posture doesn't thrash every tick
            if (threat.heavyAssault || (threat.underAttack && posture != Posture::Advance) ||
                (posture == Posture::Advance && (threat.homeThreatPower >= 2.2 || threat.expandThreatPower >= 2.2))) {
                posture = Posture::Defend;
            } else if (posture == Posture::Advance) {
                // Stay in Advance until push force is depleted or major threat hits home
                const bool pushExhausted = mobileArmyCount < 4 || mobileArmyValue < 2600;
                if (pushExhausted && frame - postureSinceFrame >= 240) {
                    posture = Posture::Hold;
                }
            } else if ((mechCriticalMass || oreRunningDry || enemyWeakened) &&
                       !threat.underAttack && eco.powerNet >= 0 &&
                       (strongDefenseShell || !eco.hasOreMap || frame >= 16000)) {
                posture = Posture::Advance;
            } else if (wantExpand && (have(family->mcv) > 0 || in_lane(family->mcv) > 0 ||
                                      have(family->depot) > 0 || eco.credits >= 1900 || frame >= 8500)) {
                posture = Posture::Expand;
            } else {
                posture = Posture::Hold;
            }
        }

        if (posture != prev) postureSinceFrame = frame;
    }

    void compute_budget(int currentDefVal) {
        budget = Budget{};
        budget.currentDefenseValue = currentDefVal;

        const bool haveRadar = have(family->radar) > 0 || have("AMRADR") > 0;
        const bool haveTech = have(family->tech) > 0;
        const int baseCount = std::max(1, static_cast<int>(conyards.size()));

        // Economy targets driven by visible ore & map type
        if (eco.hasOreMap) {
            budget.targetRefineries = expandYard ? 3 : 2;
            budget.targetMiners = expandYard ? 4 : (eco.refineries >= 2 ? 3 : 2);
            if (eco.credits >= 3600 && eco.totalKnownOre >= 30) {
                budget.targetMiners = std::min(5, budget.targetMiners + 1);
            }
        } else {
            // No-ore map (e.g. plot): don't waste money on extra refineries/miners
            budget.targetRefineries = 1;
            budget.targetMiners = 0;
        }
        budget.targetFactories = (haveTech && (eco.miners >= 3 || eco.credits >= 3200 || eco.ownedOils >= 2)) ? 2 : 1;

        // Garrison E1 target based ONLY on actual open high-value garrison slots
        int openSlots = 0;
        for (const auto& g : garrisonPosts) {
            openSlots += std::max(0, g.desired - g.occupants);
        }
        const int existingGarrisonCapable = std::min(8, stock("E1"));
        budget.targetGarrisonE1 = std::min(7, existingGarrisonCapable + std::min(4, openSlots));
        if (threat.desoRecent && openSlots == 0) budget.targetGarrisonE1 = std::min(budget.targetGarrisonE1, 2);

        // GGI target: core choke/mine anti-armor & AA screen using shared Deployment
        budget.targetGGIs = threat.airRecent ? 4 : (threat.enemyArmor >= 3 || posture == Posture::Defend ? 3 : 2);
        if (expandYard) budget.targetGGIs = std::min(5, budget.targetGGIs + 1);

        // Sorian defense budget cap: scales with live cashflow (incomePerMin/spendPerMin), eco, army & bases
        const int flowWeight = std::clamp(static_cast<int>(eco.incomePerMin * 0.45), 0, 3600);
        const bool burningCash = eco.spendPerMin > eco.incomePerMin * 1.15 + 400.0 && eco.credits < 1800;
        const int ecoWeight = eco.miners * 900 + eco.ownedOils * 800 + eco.credits / 2 + flowWeight;
        const int armyWeight = std::max(1600, mobileArmyValue);
        int cap = 1500 + (ecoWeight + armyWeight) / 3 + (baseCount - 1) * 1800;
        if (burningCash && posture != Posture::Defend) cap -= 600;
        if (posture == Posture::Defend) cap += 1500;
        if (posture == Posture::Advance) cap = std::min(cap, currentDefVal + 1000);
        budget.defenseValueCap = std::clamp(cap, 1500, 7500);

        // Specific overlapping defense targets (Ketroc + France Grand Cannon)
        budget.targetPillboxes = (threat.droneRecent || threat.enemyInfantry >= 3 || threat.enemySaboteurs > 0 ||
                                  posture == Posture::Defend) ? (baseCount + 1) : baseCount;
        budget.targetPillboxes = std::clamp(budget.targetPillboxes, 1, 3);

        // France Grand Cannon (GTGCAN): 1 at main choke/mine, +1 when eco/expand supports it
        if (can_produce("GTGCAN") || cannonOfferedEver || haveTech) {
            int wantC = 1;
            if (expandYard) wantC = 2;
            else if (eco.credits >= 3200 && (eco.miners >= 3 || eco.ownedOils >= 2)) wantC = 2;
            if (expandYard && eco.credits >= 4200 && eco.miners >= 4) wantC = 3;
            budget.targetCannons = std::min(3, wantC);
        }

        // Prism tower (ATESLA) as mid-tier anti-armor overlap before cannon or at expansion
        if (haveRadar && have("GTGCAN") == 0 && (threat.enemyArmor >= 2 || posture == Posture::Defend)) {
            budget.targetPrisms = 1;
        } else if (expandYard && have("GTGCAN") < 2 && eco.credits >= 2400) {
            budget.targetPrisms = 1;
        }

        // Patriot AA (NASAM): reactive to air, plus 1 precautionary once tech is up
        if (threat.airRecent) {
            budget.targetPatriots = std::clamp(1 + threat.enemyAir / 2 + (expandYard ? 1 : 0), 1, 3);
        } else if (haveTech && (eco.credits >= 2400 || eco.miners >= 3)) {
            budget.targetPatriots = 1;
        }

        // Tech, Depot, MCV Expansion, Ore Purifier permissions (Sorian cashflow gating)
        budget.allowTech = have(family->factory) > 0 && haveRadar &&
                           (eco.refineries >= 1 || !eco.hasOreMap || eco.credits >= 2200) &&
                           (mobileArmyCount >= 2 || have("GAPILL") >= 1 || eco.credits >= 2200 || eco.incomePerMin >= 1800.0) &&
                           !threat.heavyAssault;
        budget.allowDepot = have(family->factory) > 0 &&
                            (threat.droneRecent || posture == Posture::Expand ||
                             (expansionTarget.has_value() && eco.hasOreMap && (haveRadar || frame >= 7500)) ||
                             (haveTech && (eco.credits >= 1800 || expansionTarget.has_value())));
        budget.allowExpandMcv = !expandYard && expansionTarget.has_value() && eco.hasOreMap &&
                                have(family->depot) > 0 && !threat.heavyAssault &&
                                eco.powerNet >= 0 && eco.credits >= 1800 &&
                                have(family->mcv) == 0 && in_lane(family->mcv) == 0 &&
                                dist(home, *expansionTarget) >= 15.0 &&
                                (posture == Posture::Expand ||
                                 (posture == Posture::Hold && (eco.credits >= 2400 || eco.oreCellsNearHome <= 24 || frame >= 9000)));
        budget.allowOrePurifier = haveTech && eco.hasOreMap && eco.miners >= 3 &&
                                  have("GTGCAN") >= 1 && eco.credits >= 3600 &&
                                  eco.powerNet >= 240 && !threat.underAttack;

        // Cash reservation for next critical investment (so unit spam doesn't starve tech/cannon/expand)
        if (!threat.heavyAssault && lane_queued("building") == 0 && lane_queued("defense") == 0) {
            if (eco.powerNet < 0 && can_produce(family->power)) {
                budget.reserveTarget = family->power;
                budget.reserveCash = 800;
            } else if (have(family->refinery) == 0 && can_produce(family->refinery)) {
                budget.reserveTarget = family->refinery;
                budget.reserveCash = 2000;
            } else if (have(family->factory) == 0 && can_produce(family->factory)) {
                budget.reserveTarget = family->factory;
                budget.reserveCash = 2000;
            } else if (stock("GTGCAN") < budget.targetCannons && can_produce("GTGCAN") &&
                       budget.currentDefenseValue + 2000 <= budget.defenseValueCap + 1000) {
                budget.reserveTarget = "GTGCAN";
                budget.reserveCash = eco.powerNet >= 120 ? 2000 : 800;
            } else if (budget.allowExpandMcv && can_produce(family->mcv)) {
                budget.reserveTarget = family->mcv;
                budget.reserveCash = 2400;
            } else if (budget.allowTech && have(family->tech) == 0 && can_produce(family->tech)) {
                budget.reserveTarget = family->tech;
                budget.reserveCash = eco.powerNet >= 110 ? 2000 : 800;
            } else if (budget.allowDepot && have(family->depot) == 0 && can_produce(family->depot)) {
                budget.reserveTarget = family->depot;
                budget.reserveCash = 800;
            }
        }
    }
};

} // namespace ra_turtle

#endif
