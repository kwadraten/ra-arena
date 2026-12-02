#ifndef RA_SPARRING_SPECIALIST_HPP
#define RA_SPARRING_SPECIALIST_HPP

#include "ra_field.hpp"
#include "ra_knowledge.hpp"
#include "ra_deployment.hpp"
#include "ra_opening.hpp"
#include "ra_shared.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace ra_sparring::doctrine {

inline double dist(Point a, Point b) {
    return std::sqrt(static_cast<double>(dist2(a, b)));
}

inline Point toward(Point from, Point to, double cells) {
    const double d = dist(from, to);
    if (d < 0.1) return from;
    return {
        std::clamp(static_cast<int>(std::lround(from.x + (to.x - from.x) * cells / d)), 0, 511),
        std::clamp(static_cast<int>(std::lround(from.y + (to.y - from.y) * cells / d)), 0, 511),
    };
}

inline int cell_key(Point p) { return p.y * 512 + p.x; }

inline bool is_wall_type(SV type) {
    return one_of(type, {"GAWALL", "NAWALL", "GAFWLL"});
}

inline const Facts& any_facts(SV type, SV category) {
    if (is_wall_type(type)) {
        static const Facts wall{.cost = 100, .role = "defense", .crushable = false,
                                .isBuilding = true, .kind = "defense", .armor = 2, .retention = 10};
        return wall;
    }
    return category == "building" ? building_facts(type) : facts(type);
}

inline int unit_cost(SV type) {
    if (is_wall_type(type)) return 100;
    const auto& bf = building_facts(type);
    if (bf.cost > 0) return bf.cost;
    const auto& uf = facts(type);
    return uf.cost > 0 ? uf.cost : 600;
}

inline bool is_aa_unit_or_bldg(SV type, SV category) {
    return any_facts(type, category).vs[3] > 0;
}

inline double aa_threat_dps(SV type, SV category) {
    if (type == "AEGIS") return 300.0;
    if (type == "NASAM" || type == "NAFLAK") return 140.0;
    if (type == "YAGGUN" || type == "YTNK") return 115.0;
    if (type == "FV") return 95.0;
    if (type == "HTK") return 90.0;
    if (type == "GGI") return 85.0;
    if (type == "FLAKT" || type == "APOC") return 55.0;
    if (type == "JUMPJET") return 40.0;
    const auto& f = any_facts(type, category);
    return f.vs[3] >= 2 ? 95.0 : (f.vs[3] > 0 ? 45.0 : 0.0);
}

inline bool is_deploy_choke_unit(SV type) {
    return one_of(type, {"GGI", "DESO"});
}

inline bool is_sortie_plane(SV type) {
    return one_of(type, {"BEAG", "ORCA"});
}

inline bool is_persistent_air(SV type) {
    return one_of(type, {"JUMPJET", "DISK", "SCHP", "ZEP"});
}

struct UnitSlot {
    SV type;
    int targetCount = 0;
    int priority = 100;
    int minCash = 0;
    bool requirePower = false;
    bool reserveCash = false;
};

struct SpecConfig {
    int side = 1;

    // Economy & infrastructure targets
    int targetRefineriesNoOre = 1;
    int targetRefineriesOre = 2;
    int targetMinersOre = 2;
    int targetBarracks = 1;
    int targetFactories = 1;
    int targetAirfields = 0;
    bool prioritizeAirfield = false; // Korea: rush GAAIRC before GAWEAP
    bool wantRadar = false;
    bool wantTech = false;
    bool wantDepot = false;
    int minPowerMargin = 40;

    // Static defense & choke control
    int targetChokeWalls = 0;
    int targetBaseDefenses = 0;
    int targetPowerDefenses = 0;
    int targetAaDefenses = 1;
    bool chokeWallBias = false;     // Korea: place walls/pillboxes directly at choke mouths
    bool frontCannonBias = false;   // France: place Grand Cannons on front edge facing enemies

    // Specialist unit & tactical behavior
    int engineers = 1;
    int scouts = 1;
    int chokeDeployers = 0;         // GGI / DESO count held & deployed at chokes
    int chokeYuris = 0;             // YURI count held behind chokes
    int minSortieWing = 2;          // Wait for N ready BEAG/ORCA when AA exists
    int minAirSwarm = 4;            // Wait for N JUMPJET/DISK before diving into defended base
    int rallySquadSize = 4;         // Ground push threshold
    bool aggressiveEarlyRush = false;
    bool terrorBus = false;         // Cuba: load TERROR into HTK and rush enemy structures
    bool huntPowerWithAir = false;  // Yuri/Korea: bonus for draining/sniping enemy power

    std::vector<UnitSlot> unitPlan;
};

class SpecialistBot {
    SpecConfig cfg_;
    Field field_;

    int lastFrame_ = -1000000;
    Point home_{52, 52};
    std::unordered_map<int, Point> oreCells_;
    Deployment deployment_;
    std::unordered_map<std::string, int> moveCooldown_;
    std::unordered_map<std::string, int> lastSortie_;
    std::unordered_map<int, int> inflightUntil_;
    std::unordered_map<int, int> inflightDmg_;
    std::unordered_map<std::string, TargetLock> locks_;
    TargetLock groundObjective_;
    int groundSeen_ = -10000;
    int gatherUntil_ = -1;
    bool groundReleased_ = false;
    struct RememberedBldg {
        std::string id;
        std::string type;
        Point at{};
        int seenFrame = -10000;
        int value = 0;
    };
    std::unordered_map<int, RememberedBldg> rememberedBldgs_;
    struct GroundMarch { Point goal, last; int progressFrame; };
    std::unordered_map<std::string, GroundMarch> groundMarch_;
    std::unordered_map<std::string, std::string> busDriver_;  // terrorId -> htkId
    std::unordered_set<std::string> loadedBuses_;
    std::unordered_map<std::string, std::pair<Point, int>> minerPos_;
    int nextEngineerFrame_ = 0;
    int mcvMoveFrame_ = -100;

    struct AAZone {
        Point at{};
        double range = 6.0;
        double dps = 0.0;
    };

    void reset_if_new_match(int frame) {
        if (frame >= lastFrame_) return;
        field_ = Field{};
        oreCells_.clear();
        deployment_ = Deployment{};
        moveCooldown_.clear();
        lastSortie_.clear();
        inflightUntil_.clear();
        inflightDmg_.clear();
        locks_.clear();
        groundObjective_ = {};
        groundSeen_ = -10000;
        gatherUntil_ = -1;
        groundReleased_ = false;
        rememberedBldgs_.clear();
        groundMarch_.clear();
        busDriver_.clear();
        loadedBuses_.clear();
        minerPos_.clear();
        nextEngineerFrame_ = 0;
        mcvMoveFrame_ = -100;
    }

    static Point explore_anchor(Point mapCenter, int lane, int frame) {
        static constexpr std::array<Point, 8> dirs{{
            {34, 0}, {26, 26}, {0, 34}, {-26, 26},
            {-34, 0}, {-26, -26}, {0, -34}, {26, -26},
        }};
        const int idx = (lane + (frame / 480)) & 7;
        return {
            std::clamp(mapCenter.x + dirs[idx].x, 4, 507),
            std::clamp(mapCenter.y + dirs[idx].y, 4, 507),
        };
    }

    bool threatens_home(const Value& enemy) const {
        const SV type = text(enemy, "type"), category = text(enemy, "category");
        const auto& weapon = any_facts(type, category);
        const double gap = dist(home_, point(enemy));
        if (is_engineer(type)) return gap <= 8.0;
        if (weapon.vs[2] <= 0) return false;
        if (category == "building") return gap <= weapon.range + 3.0;
        return gap <= 15.0;
    }

    std::optional<Point> best_remembered_bldg(Point from) const {
        std::optional<Point> best;
        double bestScore = -1e18;
        for (const auto& [_, b] : rememberedBldgs_) {
            const double sc = b.value * 2.5 - dist(from, b.at) * 1.2;
            if (sc > bestScore) { bestScore = sc; best = b.at; }
        }
        return best;
    }

    static std::vector<Point> detect_chokes(const Value& view, Point home, const std::vector<Point>& enemyCenters) {
        std::unordered_map<int, bool> rawPass;
        for (const auto& t : view["terrain"].array()) {
            const Point p = point(t);
            if (p.x < 0 || p.y < 0 || p.x >= 512 || p.y >= 512) continue;
            const int k = num(t, "kind");
            const bool pass = ((k == 0 || k == 1 || k == 7) || text(t, "overlay").starts_with("BRIDG")) &&
                text(t, "object").empty();
            rawPass[cell_key(p)] = pass;
        }
        const auto ok = [&](int x, int y) {
            const auto it = rawPass.find(y * 512 + x);
            return it != rawPass.end() && it->second;
        };

        std::vector<Point> raw;
        for (const auto& [k, pass] : rawPass) {
            if (!pass) continue;
            const Point p{k % 512, k / 512};
            const int d2 = dist2(p, home);
            if (d2 < 25 || d2 > 22 * 22) continue;
            const bool horiz = ok(p.x - 1, p.y) && ok(p.x + 1, p.y) &&
                ((!ok(p.x, p.y - 1) && (!ok(p.x, p.y + 1) || !ok(p.x, p.y + 2))) ||
                 (!ok(p.x, p.y + 1) && (!ok(p.x, p.y - 1) || !ok(p.x, p.y - 2))));
            const bool vert = ok(p.x, p.y - 1) && ok(p.x, p.y + 1) &&
                ((!ok(p.x - 1, p.y) && (!ok(p.x + 1, p.y) || !ok(p.x + 2, p.y))) ||
                 (!ok(p.x + 1, p.y) && (!ok(p.x - 1, p.y) || !ok(p.x - 2, p.y))));
            if (horiz || vert) raw.push_back(p);
        }

        // Cluster adjacent choke cells into distinct entrance centers.
        std::vector<Point> chokes;
        for (Point p : raw) {
            bool merged = false;
            for (Point& c : chokes) {
                if (dist2(p, c) <= 12) {
                    if (dist2(p, home) < dist2(c, home)) c = p;
                    merged = true;
                    break;
                }
            }
            if (!merged) chokes.push_back(p);
        }

        const Point focus = enemyCenters.empty() ? Point{52, 52} : enemyCenters.front();
        std::sort(chokes.begin(), chokes.end(), [&](Point a, Point b) {
            double da = enemyCenters.empty() ? dist(a, focus) : 1e9;
            double db = enemyCenters.empty() ? dist(b, focus) : 1e9;
            for (Point e : enemyCenters) {
                da = std::min(da, dist(a, e));
                db = std::min(db, dist(b, e));
            }
            return da < db;
        });
        if (chokes.size() > 4) chokes.resize(4);
        return chokes;
    }

    static double aa_exposure(Point at, const std::vector<AAZone>& aa) {
        double sum = 0.0;
        for (const auto& z : aa) {
            const double reach = z.range + 2.5;
            if (static_cast<double>(dist2(at, z.at)) <= reach * reach) sum += z.dps;
        }
        return sum;
    }

    static double air_route_exposure(Point from, Point to, const std::vector<AAZone>& aa) {
        double wear = 0.0;
        const double dx = static_cast<double>(to.x - from.x);
        const double dy = static_cast<double>(to.y - from.y);
        const double len2 = std::max(1.0, dx * dx + dy * dy);
        for (const auto& z : aa) {
            const double t = std::clamp(((z.at.x - from.x) * dx + (z.at.y - from.y) * dy) / len2, 0.0, 1.0);
            const double px = from.x + t * dx;
            const double py = from.y + t * dy;
            const double rx = z.at.x - px, ry = z.at.y - py;
            if (rx * rx + ry * ry <= (z.range + 1.5) * (z.range + 1.5)) wear += z.dps;
        }
        return wear;
    }

    bool overlaps_own_apron(Point at, SV type, const std::vector<Foundation>& producerExits) const {
        if (is_wall_type(type)) {
            for (const auto& ex : producerExits) {
                const bool inRight = at.x >= ex.at.x + ex.w && at.x < ex.at.x + ex.w + 2 &&
                    at.y >= ex.at.y && at.y < ex.at.y + ex.h + 2;
                const bool inBot = at.y >= ex.at.y + ex.h && at.y < ex.at.y + ex.h + 2 &&
                    at.x >= ex.at.x && at.x < ex.at.x + ex.w;
                if (inRight || inBot) return true;
            }
            return false;
        }
        const auto f = foundation(at, type);
        for (const auto& ex : producerExits) {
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

public:
    explicit SpecialistBot(SpecConfig cfg) : cfg_(std::move(cfg)) {}

    void plan(const Value& view, const ra_arena::TerrainGrid& grid, Orders& orders) {
        const int tick = num(view, "tick");
        const int frame = num(view, "frame", tick * 16);
        reset_if_new_match(frame);
        lastFrame_ = frame;

        field_.observe(view, &grid);

        const auto& fam = opening_family(view);
        home_ = base_position(view, fam);

        const auto& units = view["units"].array();
        const auto& buildings = view["buildings"].array();
        const auto& enemies = view["enemies"].array();
        const auto& neutrals = view["neutralBuildings"].array();
        const auto& production = view["production"].array();
        const auto& actions = view["actions"].array();
        const int credits = num(view["economy"], "credits");
        const int powerNet = num(view["economy"], "powerOutput") - num(view["economy"], "powerDrain");

        // Purge expired inflight reservations.
        std::erase_if(inflightUntil_, [&](const auto& kv) { return frame > kv.second; });
        for (auto it = inflightDmg_.begin(); it != inflightDmg_.end();) {
            if (!inflightUntil_.contains(it->first)) it = inflightDmg_.erase(it);
            else ++it;
        }

        // Track ore cells near home (to distinguish plot vs plot-ore).
        oreCells_.clear();
        for (Point p : field_.ore_near(home_, 28)) oreCells_[cell_key(p)] = p;
        const bool hasOre = oreCells_.size() >= 3;

        // Index own objects and producer exits.
        std::unordered_map<SV, int> stock, buildingCounts, queuedByType, queuedByLane;
        std::unordered_map<SV, const Value*> ownUnitMap, ownBldgMap;
        std::vector<Foundation> producerExits;
        int wallCount = 0;
        for (const auto& a : actions) {
            if (text(a, "kind") == "sell_wall") ++wallCount;
        }
        for (const auto& b : buildings) {
            const SV bt = text(b, "type");
            ++stock[bt];
            ++buildingCounts[bt];
            ownBldgMap[text(b, "id")] = &b;
            if (ground_exit(bt)) producerExits.push_back(foundation(point(b), bt));
        }
        for (const auto& u : units) {
            const SV ut = text(u, "type");
            ++stock[ut];
            ownUnitMap[text(u, "id")] = &u;
        }
        for (const auto& q : production) {
            const int cnt = num(q, "queued") + (text(q, "state") != "queued" ? 1 : 0);
            if (cnt <= 0) continue;
            stock[text(q, "type")] += cnt;
            queuedByType[text(q, "type")] += cnt;
            queuedByLane[text(q, "category")] += cnt;
        }

        // Index enemies & AA threat profile, and maintain persistent memory of enemy buildings.
        std::unordered_map<SV, const Value*> enemyMap;
        std::vector<Point> enemyCenters;
        std::vector<AAZone> aaZones;
        std::unordered_set<int> visibleEnemyBldgCells;
        int enemyAir = 0, enemyNearHome = 0, enemyPowerPlants = 0, enemyPoweredDefs = 0;
        std::unordered_map<SV, int> enemyBldgCounts;
        for (const auto& e : enemies) {
            const SV eid = text(e, "id"), et = text(e, "type"), ecat = text(e, "category");
            enemyMap[eid] = &e;
            const Point ep = point(e);
            if (ecat == "building") {
                ++enemyBldgCounts[et];
                const int bk = cell_key(ep);
                visibleEnemyBldgCells.insert(bk);
                const auto& bf = building_facts(et);
                int bval = kill_value(et);
                if (bf.kind == "conyard" || bf.kind == "production" || bf.kind == "refinery") bval += 18;
                else if (bf.kind == "power" || bf.kind == "defense") bval += 10;
                rememberedBldgs_[bk] = RememberedBldg{std::string(eid), std::string(et), ep, frame, bval};
                if (bf.kind == "power") ++enemyPowerPlants;
                if (bf.kind == "defense" && bf.powered) ++enemyPoweredDefs;
                if (bf.kind == "conyard" || bf.kind == "production" || bf.kind == "refinery") {
                    enemyCenters.push_back(ep);
                }
            }
            if (target_class(et, ecat) == Target::Air) ++enemyAir;
            if (threatens_home(e)) ++enemyNearHome;
            if (is_aa_unit_or_bldg(et, ecat)) {
                const auto& f = any_facts(et, ecat);
                aaZones.push_back({ep, f.range > 0.0 ? f.range : 6.0, aa_threat_dps(et, ecat)});
            }
        }
        std::erase_if(rememberedBldgs_, [&](const auto& kv) {
            const auto& b = kv.second;
            if (visibleEnemyBldgCells.contains(kv.first)) return false;
            return field_.visible(b.at);
        });
        if (enemyCenters.empty()) {
            for (const auto& [_, b] : rememberedBldgs_) enemyCenters.push_back(b.at);
        }
        const Point mapCenter = rally(view);
        std::sort(enemyCenters.begin(), enemyCenters.end(), [&](Point a, Point b) {
            return dist2(a, home_) < dist2(b, home_);
        });
        const Point enemyAxis = enemyCenters.empty() ? mapCenter : enemyCenters.front();

        // Detect narrow 2-cell chokes around home.
        std::vector<Point> chokes = field_.necks(home_);
        if (chokes.empty()) chokes = detect_chokes(view, home_, enemyCenters);
        else if (!enemyCenters.empty()) {
            std::stable_sort(chokes.begin(), chokes.end(), [&](Point a, Point b) {
                return dist2(a, enemyCenters.front()) < dist2(b, enemyCenters.front());
            });
        }
        const Point primaryChoke = chokes.empty() ? toward(home_, enemyAxis, 7.0) : chokes.front();

        // Index actions by kind & unit.
        std::unordered_map<SV, const Value*> produceOffers, resumeOffers, cancelOffers, repairOffers, sellOffers;
        std::unordered_map<SV, std::vector<const Value*>> placeOffers, unitActions;
        std::vector<const Value*> deployMcvOffers;
        for (const auto& a : actions) {
            const SV kind = text(a, "kind");
            if (kind == "produce") produceOffers[text(a, "type")] = &a;
            else if (kind == "resume") resumeOffers[text(a, "type")] = &a;
            else if (kind == "cancel") cancelOffers[text(a, "type")] = &a;
            else if (kind == "place") placeOffers[text(a, "type")].push_back(&a);
            else if (kind == "repair") repairOffers[text(a, "unit")] = &a;
            else if (kind == "sell") sellOffers[text(a, "unit")] = &a;
            else if (kind == "deploy") {
                const SV uid = text(a, "unit");
                unitActions[uid].push_back(&a);
                if (const auto it = ownUnitMap.find(uid); it != ownUnitMap.end() &&
                    text(*it->second, "type") == fam.mcv) {
                    deployMcvOffers.push_back(&a);
                }
            } else {
                const SV uid = text(a, "unit");
                if (!uid.empty()) unitActions[uid].push_back(&a);
            }
        }

        const bool haveYard = buildingCounts[fam.yard] > 0;

        // 1. MCV deploy / reposition
        if (!haveYard) {
            if (!deployMcvOffers.empty()) {
                orders.offer(*deployMcvOffers.front());
            } else if (frame - mcvMoveFrame_ >= 32) {
                if (const Value* mv = mcv_reposition(view, fam.mcv)) {
                    if (orders.offer(*mv)) mcvMoveFrame_ = frame;
                }
            }
        }

        // 2. Place any ready buildings (choke-aware & front-cannon-aware)
        for (const auto& [ptype, candidates] : placeOffers) {
            if (!orders.remaining() || candidates.empty()) break;
            const auto& bf = building_facts(ptype);
            const bool isWall = is_wall_type(ptype);
            // Russia seals the bottleneck with coils and sentries instead of walls.
            const bool isChokeBlock = isWall || ((cfg_.chokeWallBias || cfg_.side == 8) &&
                one_of(ptype, {"GAPILL", "NALASR", "ATESLA", "TESLA", "YAGGUN", "YAPSYT"}));
            const bool isAA = one_of(ptype, {"NASAM", "NAFLAK", "YAGGUN"});
            const bool isCannon = cfg_.frontCannonBias && ptype == "GTGCAN";

            const Value* best = nullptr;
            double bestScore = -1e18;
            for (const Value* cand : candidates) {
                const Point p = point(*cand);
                if (overlaps_own_apron(p, ptype, producerExits)) continue;
                const auto spacing = field_.placement(*cand);
                // Normal interior structures avoid blocking passages; choke blockers deliberately plug them!
                if (!isChokeBlock && !spacing) continue;
                // Blockers still leave our mining lanes and the cell beside our own exits open.
                if (isChokeBlock && field_.lane_cut(foundation(p, ptype))) continue;

                double sc = 100.0 - dist(p, home_) * 2.0;
                if (isChokeBlock) {
                    double minChokeD = 1e9;
                    for (Point c : chokes) minChokeD = std::min(minChokeD, dist(p, c));
                    sc = 220.0 - minChokeD * 22.0 - dist(p, enemyAxis) * 1.5;
                    if (!isWall && dist(p, home_) < 3.0) sc -= 40.0;
                } else if (isCannon) {
                    // Cover the mouth from behind: inside reach of the choke, tree/cliff-screened, not on the lip.
                    const double mouth = dist(p, primaryChoke);
                    sc = 240.0 - dist(p, enemyAxis) * 8.0 - mouth * 4.0 + field_.tree_edge(p) * 2.0 +
                        (field_.screened(p, primaryChoke) ? 18.0 : 0.0) +
                        (mouth >= 4.0 && mouth <= 11.0 ? 30.0 : -30.0) -
                        field_.hazard(p, Travel::Land) * 0.05;
                    if (spacing) sc -= *spacing * 0.4;
                } else if (isAA) {
                    sc = 180.0 - dist(p, home_) * 3.5 - dist(p, primaryChoke) * 2.5;
                    if (spacing) sc -= *spacing * 0.5;
                } else if (bf.kind == "refinery" && !oreCells_.empty()) {
                    double bestOre = 1e9;
                    for (const auto& [_, op] : oreCells_) bestOre = std::min(bestOre, dist(p, op));
                    sc = 170.0 - bestOre * 5.0 - dist(p, home_) * 1.5;
                    if (spacing) sc -= *spacing;
                } else {
                    if (spacing) sc -= *spacing;
                    if (bf.kind == "production") sc -= dist(p, home_) * 2.0;
                }
                if (sc > bestScore) { bestScore = sc; best = cand; }
            }
            if (best) orders.offer(*best);
        }

        // 3. Emergency repair & doomed building sell
        for (const auto& b : buildings) {
            if (!orders.remaining()) break;
            const SV bid = text(b, "id"), bt = text(b, "type");
            if (orders.busy(bid)) continue;
            const int hpPct = num(b, "health", 100);
            if (hpPct <= 15 && buildings.size() > 1 && bt != fam.yard && bt != "CAOILD") {
                bool doomed = false;
                for (const auto& e : enemies) {
                    const auto& ef = any_facts(text(e, "type"), text(e, "category"));
                    if (ef.vs[2] > 0 && dist(point(b), point(e)) <= ef.range + 2.5) { doomed = true; break; }
                }
                if (doomed) {
                    if (const auto sit = sellOffers.find(bid); sit != sellOffers.end()) {
                        orders.offer(*sit->second);
                        continue;
                    }
                }
            }
            if (hpPct <= 82 && credits >= 250) {
                if (const auto rit = repairOffers.find(bid); rit != repairOffers.end()) {
                    orders.offer(*rit->second);
                }
            }
        }

        // 4. Resume paused production if funded
        for (const auto& q : production) {
            if (!orders.remaining()) break;
            if (text(q, "state") != "paused") continue;
            const SV qt = text(q, "type");
            if (credits >= 250) {
                if (const auto it = resumeOffers.find(qt); it != resumeOffers.end()) {
                    orders.offer(*it->second);
                }
            }
        }

        // 5. Macro production: buildings, defenses, and specialist units
        const int targetRefs = hasOre ? cfg_.targetRefineriesOre : cfg_.targetRefineriesNoOre;
        int availCash = credits;
        const auto try_produce = [&](SV type, int minCash = 0) -> bool {
            if (!orders.remaining()) return false;
            const auto it = produceOffers.find(type);
            if (it == produceOffers.end()) return false;
            const SV lane = text(*it->second, "category");
            if (queuedByLane[lane] > 0 && one_of(lane, {"building", "defense"})) return false;
            if (queuedByLane[lane] >= 2) return false;
            const int cost = unit_cost(type);
            if (availCash < std::max(minCash, cost)) return false;
            if (orders.offer(*it->second)) {
                ++queuedByLane[lane];
                ++queuedByType[type];
                ++stock[type];
                availCash -= cost;
                return true;
            }
            return false;
        };

        const SV aaDef = cfg_.side == 9 ? "YAGGUN" : (cfg_.side <= 4 ? "NASAM" : "NAFLAK");
        const SV baseDef = cfg_.side == 9 ? "YAGGUN" : (cfg_.side <= 4 ? "GAPILL" : "NALASR");
        const SV pwrDef = cfg_.side == 9 ? "YAPSYT" : (cfg_.side == 2 ? "GTGCAN" : (cfg_.side <= 4 ? "ATESLA" : "TESLA"));
        const SV wallType = cfg_.side == 9 ? "GAFWLL" : (cfg_.side <= 4 ? "GAWALL" : "NAWALL");

        const bool coreInfraReady =
            (cfg_.prioritizeAirfield ? stock[fam.radar] >= 1 : (cfg_.targetFactories == 0 || stock[fam.factory] >= 1)) &&
            (!cfg_.wantRadar || stock[fam.radar] >= 1) &&
            (!cfg_.wantTech || stock[fam.tech] >= 1);

        if (haveYard) {
            const bool lowPower = powerNet < 0;
            const bool needMargin = powerNet < cfg_.minPowerMargin;

            // Core economy & tech progression first (only 1 refinery until core infra is up!)
            if (lowPower || stock[fam.power] == 0) {
                try_produce(fam.power);
            }
            if (stock[fam.barracks] < cfg_.targetBarracks) {
                try_produce(fam.barracks);
            }
            if (stock[fam.refinery] < 1 && stock[fam.barracks] > 0) {
                try_produce(fam.refinery);
            }
            if (cfg_.prioritizeAirfield && stock[fam.radar] < std::max(1, cfg_.targetAirfields) &&
                stock[fam.refinery] > 0) {
                if (powerNet < 60) try_produce(fam.power);
                else try_produce(fam.radar);
            }
            if (cfg_.targetFactories > 0 && stock[fam.factory] < 1 && stock[fam.refinery] > 0 &&
                (!cfg_.prioritizeAirfield || stock[fam.radar] >= 1 || hasOre)) {
                if (powerNet < 30) try_produce(fam.power);
                else try_produce(fam.factory);
            }
            if ((cfg_.wantRadar || cfg_.targetAirfields > 0) && stock[fam.radar] < 1 && stock[fam.refinery] > 0) {
                if (powerNet < 60) try_produce(fam.power);
                else try_produce(fam.radar);
            }
            if (cfg_.wantTech && stock[fam.tech] < 1 && stock[fam.radar] > 0 && stock[fam.factory] > 0) {
                if (powerNet < 120) try_produce(fam.power);
                else try_produce(fam.tech);
            }
            // Extra airfields / 2nd refinery / 2nd factory: scale early on ore maps
            const bool canExpand = coreInfraReady ||
                (hasOre && (cfg_.prioritizeAirfield ? stock[fam.radar] >= 1 : stock[fam.factory] >= 1));
            if (canExpand && stock[fam.refinery] < targetRefs && availCash >= (hasOre ? 2000 : 2400)) {
                try_produce(fam.refinery);
            }
            if (cfg_.targetAirfields > 1 && stock[fam.radar] < cfg_.targetAirfields &&
                stock["BEAG"] + stock["ORCA"] >= 2) {
                if (powerNet < 60) try_produce(fam.power);
                else try_produce(fam.radar);
            }
            if (cfg_.targetFactories > 1 && canExpand && stock[fam.factory] < cfg_.targetFactories &&
                availCash >= (hasOre ? 2000 : 3200)) {
                if (powerNet < 40) try_produce(fam.power);
                else try_produce(fam.factory);
            }
            if (cfg_.wantDepot && coreInfraReady && stock[fam.depot] < 1 && stock[fam.factory] > 0 && availCash >= 2000) {
                try_produce(fam.depot);
            }
            if (needMargin && stock[fam.power] < 6 && (coreInfraReady || stock[fam.tech] == 0)) {
                try_produce(fam.power);
            }

            // Defenses: Grand Cannon / power defense ASAP once tech is up; reactive AA/base defense before coreInfraReady
            if (cfg_.targetPowerDefenses > 0 && stock[pwrDef] < cfg_.targetPowerDefenses &&
                produceOffers.contains(pwrDef)) {
                const int needP = -building_facts(pwrDef).power + 20;
                if (powerNet >= needP) try_produce(pwrDef);
                else try_produce(fam.power);
            }
            if (enemyAir > 0 && stock[aaDef] < std::max(1, cfg_.targetAaDefenses) && produceOffers.contains(aaDef)) {
                if (powerNet >= 50) try_produce(aaDef);
                else try_produce(fam.power);
            }
            if ((cfg_.chokeWallBias || coreInfraReady || enemyNearHome > 0) &&
                stock[baseDef] < cfg_.targetBaseDefenses && produceOffers.contains(baseDef)) {
                try_produce(baseDef);
            }
            if (coreInfraReady && stock[aaDef] < cfg_.targetAaDefenses && produceOffers.contains(aaDef)) {
                if (powerNet >= 50) try_produce(aaDef);
            }
            if (cfg_.targetChokeWalls > 0 && wallCount + queuedByType[wallType] < cfg_.targetChokeWalls &&
                stock[fam.barracks] > 0 && produceOffers.contains(wallType)) {
                try_produce(wallType);
            }
        }

        // Reserve cash only for immediately buildable core infra so unit queues don't stall waiting on prereqs
        if (haveYard && enemyNearHome == 0) {
            int buildReserve = 0;
            if (stock[fam.refinery] < 1 && produceOffers.contains(fam.refinery)) buildReserve = 1800;
            else if (cfg_.prioritizeAirfield && stock[fam.radar] < 1 && produceOffers.contains(fam.radar)) buildReserve = 1000;
            else if (cfg_.targetFactories > 0 && stock[fam.factory] < 1 && produceOffers.contains(fam.factory)) buildReserve = 1800;
            else if (cfg_.wantRadar && stock[fam.radar] < 1 && produceOffers.contains(fam.radar)) buildReserve = 1000;
            else if (cfg_.wantTech && stock[fam.tech] < 1 && produceOffers.contains(fam.tech)) buildReserve = 1200;
            else if (cfg_.frontCannonBias && stock["GTGCAN"] < 1 && produceOffers.contains("GTGCAN")) buildReserve = 1200;
            if (buildReserve > 0 && queuedByLane["building"] == 0 && queuedByLane["defense"] == 0) {
                availCash = std::max(0, availCash - buildReserve);
            }
        }

        // Infantry / Vehicle / Aircraft lanes: check oil capture engineer first
        bool unsafeNeutralOil = false;
        for (const auto& n : neutrals) {
            if (text(n, "type") != "CAOILD") continue;
            if (dist(point(n), home_) <= 16.0) { unsafeNeutralOil = true; break; }
        }
        const SV engType = cfg_.side == 9 ? "YENGINEER" : (cfg_.side <= 4 ? "ENGINEER" : "SENGINEER");
        const SV scoutType = cfg_.side == 9 ? "BRUTE" : (cfg_.side <= 4 ? "ADOG" : "DOG");
        if (unsafeNeutralOil && stock[engType] < cfg_.engineers && frame >= nextEngineerFrame_) {
            const int saved = availCash;
            availCash = credits; // Never let buildReserve delay capturing our own oil derrick!
            if (try_produce(engType)) nextEngineerFrame_ = frame + 320;
            availCash = std::min(availCash, saved);
        } else if (stock[scoutType] < cfg_.scouts) {
            try_produce(scoutType);
        }

        // Ore miners on plot-ore (start once factory is up)
        if (hasOre && stock[fam.miner] < cfg_.targetMinersOre && stock[fam.factory] > 0 &&
            (coreInfraReady || stock[fam.refinery] >= 2 || credits >= 2000)) {
            try_produce(fam.miner);
        }

        // Specialist unit production schedule (in priority order, honoring cash reservations)
        for (const auto& slot : cfg_.unitPlan) {
            if (!orders.remaining()) break;
            if (slot.requirePower && powerNet < 0) continue;
            if (is_sortie_plane(slot.type)) {
                const int padCap = 4 * std::max(0, stock["GAAIRC"] + stock["AMRADR"]);
                if (stock["BEAG"] + stock["ORCA"] >= padCap) continue;
            }
            if (stock[slot.type] < slot.targetCount && produceOffers.contains(slot.type)) {
                if (!try_produce(slot.type, slot.minCash) && slot.reserveCash) {
                    availCash -= std::min(availCash, unit_cost(slot.type));
                }
            }
        }
        // Continuous reinforcement overflow when floating credits so armies keep snowballing
        if (availCash >= 2400) {
            for (const auto& slot : cfg_.unitPlan) {
                if (!orders.remaining() || availCash < 1200) break;
                if (slot.requirePower && powerNet < 0) continue;
                if (is_sortie_plane(slot.type) || slot.type == "TERROR") continue;
                if (stock[slot.type] < slot.targetCount * 2 && produceOffers.contains(slot.type)) {
                    try_produce(slot.type, 0);
                }
            }
        }

        // 6. Set primary rally points outside producer aprons
        field_.rally_producer(view, orders);

        // 7. Engineer -> capture safe CAOILD
        std::unordered_set<std::string> stationed;
        for (const auto& u : units) {
            if (!orders.remaining()) break;
            const SV uid = text(u, "id"), ut = text(u, "type");
            if (!is_engineer(ut) || orders.busy(uid)) continue;
            const auto actIt = unitActions.find(uid);
            if (actIt == unitActions.end()) continue;

            const Value* bestCap = nullptr;
            double bestD = 1e9;
            for (const Value* a : actIt->second) {
                if (text(*a, "kind") != "capture") continue;
                const Point ap = point(*a);
                const double d = dist(point(u), ap);
                if (d < bestD && dist(home_, ap) <= 28.0) { bestD = d; bestCap = a; }
            }
            if (bestCap && orders.offer(*bestCap)) {
                stationed.insert(std::string(uid));
                continue;
            }
            // Walk toward nearest neutral CAOILD
            Point oilGoal = home_;
            double oilD = 1e9;
            for (const auto& n : neutrals) {
                if (text(n, "type") != "CAOILD") continue;
                const double d = dist(point(u), point(n));
                if (d < oilD) { oilD = d; oilGoal = point(n); }
            }
            if (oilD < 32.0 && oilD > 1.5) {
                const Point wp = field_.waypoint(point(u), oilGoal, Travel::Land, 1);
                if (wp != point(u) && orders.request("move", u, wp)) {
                    stationed.insert(std::string(uid));
                }
            }
        }

        // 8. Cuba Terror Bus (HTK + TERROR) micro
        if (cfg_.terrorBus) {
            run_terror_bus(view, orders, units, enemies, ownUnitMap, enemyMap, unitActions,
                           mapCenter, stationed, frame);
        }

        deployment_.plan(view, orders, grid);

        // 9. Position uncommitted specialists near the approaches.
        run_choke_guards(orders, units, enemies, unitActions, chokes, primaryChoke,
                         enemyNearHome > 0, stationed, frame);

        // 10. Sortie air wing (BEAG / ORCA) "飞机洗头"
        run_sortie_wing(view, orders, units, enemies, enemyMap, enemyBldgCounts, unitActions,
                        aaZones, enemyPowerPlants, enemyPoweredDefs,
                        queuedByType["BEAG"] + queuedByType["ORCA"], stationed, frame);

        // 11. Persistent airwing (JUMPJET / DISK / SCHP / ZEP) "飞行兵/飞碟洗头"
        run_persistent_air(view, orders, units, enemies, enemyMap, enemyBldgCounts, unitActions,
                           aaZones, enemyPowerPlants, enemyPoweredDefs, mapCenter, stationed, frame);

        // 12. Harvesters (on plot-ore) or idle unarmed CMIN/HARV
        run_miners(view, orders, units, unitActions, hasOre, primaryChoke, stationed, frame);

        // 13. Ground army, artillery (V3/SREF/TELE), AA screen (FV/HTK/YTNK), & cleanup sweep
        run_ground_army(orders, units, enemies, enemyMap, unitActions, primaryChoke,
                        enemyAxis, mapCenter, enemyNearHome, stationed, frame);

    }

private:
    void run_terror_bus(
        const Value& view, Orders& orders,
        const std::vector<Value>& units, const std::vector<Value>& enemies,
        const std::unordered_map<SV, const Value*>& ownUnitMap,
        const std::unordered_map<SV, const Value*>& enemyMap,
        const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
        Point mapCenter, std::unordered_set<std::string>& stationed, int frame) {

        std::unordered_set<std::string> hasUnload;
        for (const auto& a : view["actions"].array()) {
            if (text(a, "kind") == "unload") hasUnload.insert(std::string(text(a, "unit")));
        }
        loadedBuses_.clear();

        std::vector<const Value*> freeHtks, freeTerrors;
        for (const auto& u : units) {
            const SV uid = text(u, "id"), ut = text(u, "type");
            if (ut == "HTK") {
                if (hasUnload.contains(std::string(uid))) loadedBuses_.insert(std::string(uid));
                else freeHtks.push_back(&u);
            } else if (ut == "TERROR") {
                freeTerrors.push_back(&u);
            }
        }

        // Board free terrorists into nearby HTKs.
        for (const Value* t : freeTerrors) {
            if (!orders.remaining()) break;
            const SV tid = text(*t, "id");
            if (orders.busy(tid)) continue;
            const auto actIt = unitActions.find(tid);
            if (actIt == unitActions.end()) continue;

            // If an enemy building is right next to Terrorist, blow it up immediately!
            const Value* closeAtk = nullptr;
            double closeD = 6.5;
            for (const Value* a : actIt->second) {
                if (text(*a, "kind") != "attack") continue;
                const auto eit = enemyMap.find(text(*a, "target"));
                if (eit == enemyMap.end()) continue;
                const double d = dist(point(*t), point(*eit->second));
                if (d < closeD) { closeD = d; closeAtk = a; }
            }
            if (closeAtk && orders.offer(*closeAtk)) {
                stationed.insert(std::string(tid));
                continue;
            }

            // Otherwise board an empty HTK.
            const Value* boardAct = nullptr;
            double bestD = 1e9;
            for (const Value* a : actIt->second) {
                if (text(*a, "kind") != "board") continue;
                const auto hit = ownUnitMap.find(text(*a, "target"));
                if (hit == ownUnitMap.end() || text(*hit->second, "type") != "HTK") continue;
                if (hasUnload.contains(std::string(text(*hit->second, "id")))) continue;
                const double d = dist(point(*t), point(*hit->second));
                if (d < bestD) { bestD = d; boardAct = a; }
            }
            if (boardAct && orders.offer(*boardAct)) {
                stationed.insert(std::string(tid));
                busDriver_[std::string(tid)] = std::string(text(*boardAct, "target"));
            }
        }

        // Drive loaded HTKs straight to high-value enemy building (visible or remembered) and unload!
        int busIdx = 0;
        for (const auto& u : units) {
            if (!orders.remaining()) break;
            const SV uid = text(u, "id");
            if (text(u, "type") != "HTK" || !hasUnload.contains(std::string(uid)) || orders.busy(uid)) continue;
            stationed.insert(std::string(uid));
            const Point up = point(u);
            std::optional<Point> targetPos;
            bool visibleTarget = false;
            double bestScore = -1e18;
            for (const auto& e : enemies) {
                if (text(e, "category") != "building") continue;
                const SV et = text(e, "type");
                const int kv = kill_value(et);
                const double sc = kv * 3.0 - dist(up, point(e)) * 1.4;
                if (sc > bestScore) { bestScore = sc; targetPos = point(e); visibleTarget = true; }
            }
            if (!targetPos) targetPos = best_remembered_bldg(up);
            if (!targetPos) targetPos = field_.sweep(up, Travel::Land, uid).value_or(explore_anchor(mapCenter, busIdx, frame));
            ++busIdx;

            const double d = dist(up, *targetPos);
            if (visibleTarget && d <= 3.6) {
                for (const auto& a : view["actions"].array()) {
                    if (text(a, "kind") == "unload" && text(a, "unit") == uid) {
                        orders.offer(a);
                        loadedBuses_.erase(std::string(uid));
                        break;
                    }
                }
            } else if (frame - moveCooldown_[std::string(uid)] >= 24) {
                // The bus drives around remembered garrisons and defenses before it unloads.
                const Point goal = field_.detour(up, *targetPos, Travel::Land, visibleTarget ? 2 : 0);
                if (orders.march(false, u, goal)) {
                    moveCooldown_[std::string(uid)] = frame;
                } else {
                    const Point wp = field_.waypoint(up, goal, Travel::Land, 0);
                    if (wp != up && orders.request("move", u, wp)) {
                        moveCooldown_[std::string(uid)] = frame;
                    }
                }
            }
        }
    }

    void run_choke_guards(
        Orders& orders,
        const std::vector<Value>& units, const std::vector<Value>& enemies,
        const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
        const std::vector<Point>& chokes, Point primaryChoke,
        bool homeThreat, std::unordered_set<std::string>& stationed, int frame) {

        std::vector<const Value*> deployers, yuris;
        for (const auto& u : units) {
            const SV ut = text(u, "type");
            if (is_deploy_choke_unit(ut)) deployers.push_back(&u);
            else if (ut == "YURI") yuris.push_back(&u);
        }
        const auto byId = [](const Value* a, const Value* b) { return text(*a, "id") < text(*b, "id"); };
        std::sort(deployers.begin(), deployers.end(), byId);
        std::sort(yuris.begin(), yuris.end(), byId);
        std::vector<Point> guardPosts;

        // Release choke locks once pushing out without home threat; keep close-range crisis self-defense!
        const int activeGuards = homeThreat
            ? cfg_.chokeDeployers
            : (groundReleased_ || frame >= 3200 ? 0 : std::min(cfg_.chokeDeployers, 1));

        for (int idx = 0; idx < std::min(activeGuards, static_cast<int>(deployers.size())); ++idx) {
            const Value& u = *deployers[idx];
            const SV uid = text(u, "id");
            if (orders.busy(uid)) continue;
            const Point choke = chokes.empty() ? primaryChoke : chokes[idx % chokes.size()];
            const Point post = text(u, "type") == "DESO" ? choke :
                field_.formation_post(toward(choke, home_, 3.0), choke, point(u), idx + 2, 0, guardPosts);
            if (dist2(point(u), post) <= 6) {
                stationed.insert(std::string(uid));
            } else if (frame - moveCooldown_[std::string(uid)] >= 32) {
                const Point waypoint = field_.destination(point(u), post, Travel::Land);
                if (waypoint != point(u) && (orders.march(false, u, waypoint) || orders.request("move", u, waypoint))) {
                    moveCooldown_[std::string(uid)] = frame;
                    stationed.insert(std::string(uid));
                }
            }
        }

        // Assign Yuri Clones to wait 3-5 cells behind chokes and mind-control advancing armor/units.
        std::size_t yIdx = 0;
        for (const Value* u : yuris) {
            if (static_cast<int>(yIdx) >= cfg_.chokeYuris) break;
            if (!orders.remaining()) break;
            const SV uid = text(*u, "id");
            if (orders.busy(uid)) { ++yIdx; continue; }
            const Point choke = chokes.empty() ? primaryChoke : chokes[yIdx % chokes.size()];
            const Point post = field_.formation_post(toward(choke, home_, 5.), choke, point(*u),
                                                     static_cast<int>(yIdx) + 2, 0, guardPosts);
            stationed.insert(std::string(uid));

            const Value* bestShot = nullptr;
            double bestScore = -1e18;
            if (const auto it = unitActions.find(uid); it != unitActions.end()) {
                for (const Value* a : it->second) {
                    if (text(*a, "kind") != "attack") continue;
                    const SV tid = text(*a, "target");
                    for (const auto& e : enemies) {
                        if (text(e, "id") != tid) continue;
                        const SV et = text(e, "type"), ecat = text(e, "category");
                        if (ecat == "building" || target_class(et, ecat) == Target::Air) continue;
                        const double d = dist(point(*u), point(e));
                        if (d > 8.5) continue;
                        const double sc = unit_cost(et) - d * 30.0;
                        if (sc > bestScore) { bestScore = sc; bestShot = a; }
                    }
                }
            }
            if (bestShot && orders.offer(*bestShot)) {
                ++yIdx;
                continue;
            }
            if (dist(point(*u), post) > 2.5 && frame - moveCooldown_[std::string(uid)] >= 32) {
                const Point wp = field_.waypoint(point(*u), post, Travel::Land, 0);
                if (wp != point(*u) && orders.request("move", *u, wp)) {
                    moveCooldown_[std::string(uid)] = frame;
                }
            }
            ++yIdx;
        }
    }

    void run_sortie_wing(
        const Value& view, Orders& orders,
        const std::vector<Value>& units, const std::vector<Value>& enemies,
        const std::unordered_map<SV, const Value*>& enemyMap,
        const std::unordered_map<SV, int>& enemyBldgCounts,
        const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
        const std::vector<AAZone>& aaZones,
        int enemyPowerPlants, int enemyPoweredDefs, int queuedPlanes,
        std::unordered_set<std::string>& stationed, int frame) {
        (void)view;

        std::vector<const Value*> readyPlanes;
        int totalPlanes = 0;
        for (const auto& u : units) {
            const SV uid = text(u, "id"), ut = text(u, "type");
            if (!is_sortie_plane(ut)) continue;
            ++totalPlanes;
            stationed.insert(std::string(uid));
            if (orders.busy(uid)) continue;
            const auto it = lastSortie_.find(std::string(uid));
            if (it == lastSortie_.end() || frame - it->second >= 160) {
                readyPlanes.push_back(&u);
            }
        }
        if (readyPlanes.empty() || enemies.empty()) return;

        struct AirTarget {
            const Value* enemy;
            double score;
            int hpLeft;
            double aa;
        };
        std::vector<AirTarget> targets;
        for (const auto& e : enemies) {
            const SV et = text(e, "type"), ecat = text(e, "category");
            if (target_class(et, ecat) == Target::Air) continue;
            const Point ep = point(e);
            const double aa = aa_exposure(ep, aaZones);
            const int maxHp = hp(et) > 0 ? hp(et) : (ecat == "building" ? 800 : 300);
            const int curHp = maxHp * std::clamp(num(e, "health", 100), 5, 100) / 100;
            const int reserved = inflightDmg_[cell_key(ep)];
            if (curHp - reserved <= 0) continue;

            double val = 20.0;
            if (ecat == "building") {
                val = kill_value(et) * 3.5 + building_facts(et).cost / 80.0;
                if (one_of(et, {"GAAIRC", "AMRADR", "NARADR", "NAPSIS"})) val += 55.0;
                if (one_of(et, {"GACNST", "NACNST", "YACNST"})) val += 65.0;
                if (et == "GTGCAN") val += 60.0;
                if (building_facts(et).kind == "refinery") val += (cfg_.side == 1 ? 58.0 : 28.0);
                if (building_facts(et).kind == "power" && (enemyPoweredDefs >= 2 || enemyPowerPlants <= 3)) {
                    val += (cfg_.huntPowerWithAir ? 70.0 : 48.0);
                }
                if (et == "CAOILD") val += (cfg_.side == 1 ? 62.0 : 40.0);
                if (const auto cit = enemyBldgCounts.find(et); cit != enemyBldgCounts.end() && cit->second <= 1) {
                    val += 28.0;
                }
            } else {
                const auto& uf = facts(et);
                val = uf.cost / 60.0;
                if (uf.role == "miner") val += (cfg_.side == 1 ? 68.0 : 38.0);
                else if (uf.role == "artillery" || uf.role == "mcv") val += 35.0;
                if (uf.vs[3] > 0) val += 15.0;
            }
            const double sc = val - aa * 0.45 - dist(home_, ep) * 0.6;
            targets.push_back({&e, sc, curHp - reserved, aa});
        }
        if (targets.empty()) return;
        std::sort(targets.begin(), targets.end(), [](const AirTarget& a, const AirTarget& b) {
            return a.score > b.score;
        });

        // Hold wave only if best target has AA AND more planes are actually available/building.
        const bool safeTop = targets.front().aa <= 55.0;
        const bool canWaitForMore = (totalPlanes + queuedPlanes) >= cfg_.minSortieWing;
        if (!safeTop && canWaitForMore && static_cast<int>(readyPlanes.size()) < cfg_.minSortieWing) return;

        for (const Value* plane : readyPlanes) {
            if (!orders.remaining()) break;
            const SV uid = text(*plane, "id"), ut = text(*plane, "type");
            const int hit = (ut == "BEAG") ? 200 : 150;
            const auto actIt = unitActions.find(uid);
            if (actIt == unitActions.end()) continue;

            for (auto& tgt : targets) {
                if (tgt.hpLeft <= 0) continue;
                const SV tid = text(*tgt.enemy, "id");
                const Value* atk = nullptr;
                for (const Value* a : actIt->second) {
                    if (text(*a, "kind") == "attack" && text(*a, "target") == tid) { atk = a; break; }
                }
                if (!atk) continue;
                if (orders.offer(*atk)) {
                    lastSortie_[std::string(uid)] = frame;
                    const Point tp = point(*tgt.enemy);
                    const int k = cell_key(tp);
                    const double d = dist(point(*plane), tp);
                    inflightUntil_[k] = std::max(inflightUntil_[k], frame + 180 + static_cast<int>(d * 5.0));
                    inflightDmg_[k] += hit;
                    tgt.hpLeft -= hit;
                    break;
                }
            }
        }
        (void)enemyMap;
    }

    void run_persistent_air(
        const Value& view, Orders& orders,
        const std::vector<Value>& units, const std::vector<Value>& enemies,
        const std::unordered_map<SV, const Value*>& enemyMap,
        const std::unordered_map<SV, int>& enemyBldgCounts,
        const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
        const std::vector<AAZone>& aaZones,
        int enemyPowerPlants, int enemyPoweredDefs, Point mapCenter,
        std::unordered_set<std::string>& stationed, int frame) {

        std::vector<const Value*> wing;
        for (const auto& u : units) {
            const SV uid = text(u, "id"), ut = text(u, "type");
            if (!is_persistent_air(ut)) continue;
            stationed.insert(std::string(uid));
            wing.push_back(&u);
        }
        if (wing.empty()) return;

        // Staging point on flank/home edge before swarm forms
        const Point stage = toward(home_, mapCenter, 4.0);
        const bool crisis = std::any_of(enemies.begin(), enemies.end(), [&](const Value& e) {
            return dist(point(e), home_) <= 14.0;
        });

        // Pick a shared focus-fire target for the airwing!
        const Value* sharedGoal = nullptr;
        double bestGoalScore = -1e18;
        Point wingCenter{0, 0};
        for (const Value* u : wing) { wingCenter.x += point(*u).x; wingCenter.y += point(*u).y; }
        wingCenter.x /= static_cast<int>(wing.size());
        wingCenter.y /= static_cast<int>(wing.size());

        for (const auto& e : enemies) {
            const SV et = text(e, "type"), ecat = text(e, "category");
            const Point ep = point(e);
            const double aa = aa_exposure(ep, aaZones);
            const double routeAA = air_route_exposure(wingCenter, ep, aaZones);
            double val = 20.0;
            if (ecat == "building") {
                val = kill_value(et) * 3.0 + building_facts(et).cost / 90.0;
                if (building_facts(et).kind == "refinery") val += (cfg_.side == 1 ? 55.0 : 22.0);
                if (building_facts(et).kind == "power" && (cfg_.huntPowerWithAir || enemyPoweredDefs >= 1 || enemyPowerPlants <= 3)) {
                    val += 65.0;
                }
                if (one_of(et, {"GAAIRC", "AMRADR", "GACNST", "NACNST", "YACNST", "GTGCAN"})) val += 45.0;
                if (et == "CAOILD") val += (cfg_.side == 1 ? 58.0 : 36.0);
                if (const auto cit = enemyBldgCounts.find(et); cit != enemyBldgCounts.end() && cit->second <= 1) val += 22.0;
            } else if (target_class(et, ecat) == Target::Air) {
                val = (et == "BEAG" || et == "DISK" || et == "ZEP") ? 55.0 : 35.0;
            } else {
                const auto& uf = facts(et);
                val = uf.cost / 65.0 + (uf.role == "miner" ? (cfg_.side == 1 ? 62.0 : 32.0) : (uf.role == "artillery" ? 28.0 : 0.0));
            }
            if (cfg_.side == 8 && !groundObjective_.id.empty() && dist(ep, groundObjective_.at) <= 9.)
                val += 24.0;
            // Remembered AA beside the route counts too, so a fogged battery still weighs on the pick.
            const double sc = val - aa * 0.55 - routeAA * 0.2 - dist(wingCenter, ep) * 0.7 -
                field_.route_hazard(wingCenter, ep, Travel::Air) * 0.08;
            if (sc > bestGoalScore) { bestGoalScore = sc; sharedGoal = &e; }
        }

        const bool lowAaTarget = sharedGoal && aa_exposure(point(*sharedGoal), aaZones) <= 55.0;
        const bool readyToWash = crisis || static_cast<int>(wing.size()) >= cfg_.minAirSwarm ||
            lowAaTarget || frame >= 3200 || !sharedGoal;

        int wingIdx = 0;
        for (const Value* u : wing) {
            if (!orders.remaining()) break;
            const SV uid = text(*u, "id"), ut = text(*u, "type");
            ++wingIdx;
            if (orders.busy(uid)) continue;
            const Point up = point(*u);
            const int hpPct = num(*u, "health", 100);
            const auto actIt = unitActions.find(uid);
            if (actIt == unitActions.end()) continue;

            // Retreat low-HP persistent flyers out of heavy AA
            if (hpPct <= 40 && aa_exposure(up, aaZones) >= 85.0 && !crisis) {
                if (frame - moveCooldown_[std::string(uid)] >= 24) {
                    const Point wp = field_.waypoint(up, home_, Travel::Air, 0);
                    if (wp != up && orders.request("move", *u, wp)) moveCooldown_[std::string(uid)] = frame;
                }
                continue;
            }

            if (!readyToWash) {
                if (dist(up, stage) > 4.0 && frame - moveCooldown_[std::string(uid)] >= 32) {
                    const Point wp = field_.waypoint(up, stage, Travel::Air, 0);
                    if (wp != up && orders.request("move", *u, wp)) moveCooldown_[std::string(uid)] = frame;
                }
                continue;
            }

            if (!sharedGoal) {
                if (frame - moveCooldown_[std::string(uid)] >= 36) {
                    const auto rem = best_remembered_bldg(up);
                    const Point explore = rem.has_value()
                        ? *rem
                        : field_.sweep(up, Travel::Air, uid).value_or(explore_anchor(mapCenter, wingIdx, frame));
                    const Point wp = field_.waypoint(up, explore, Travel::Air, 0);
                    if (orders.march(false, *u, field_.safe_destination(up, explore, Travel::Air, 0, 40)) ||
                        (wp != up && orders.request("move", *u, wp))) moveCooldown_[std::string(uid)] = frame;
                }
                continue;
            }

            // Pick best legal attack target within short hop, heavily favoring sharedGoal
            const Value* bestAtk = nullptr;
            double bestScore = -1e18;
            const SV goalId = text(*sharedGoal, "id");
            const auto& uf = facts(ut);
            for (const Value* a : actIt->second) {
                if (text(*a, "kind") != "attack") continue;
                const SV tid = text(*a, "target");
                const auto eit = enemyMap.find(tid);
                if (eit == enemyMap.end()) continue;
                const Value& e = *eit->second;
                const SV et = text(e, "type"), ecat = text(e, "category");
                if (effect(uf, et, ecat) <= 0) continue;
                const Point ep = point(e);
                const double d = dist(up, ep);
                if (d > uf.range + 4.5 && tid != goalId) continue;
                double sc = (tid == goalId ? 140.0 : 40.0) - d * 2.5 - aa_exposure(ep, aaZones) * 0.25 +
                    (100 - num(e, "health", 100)) * 0.3;
                if (sc > bestScore) { bestScore = sc; bestAtk = a; }
            }
            if (bestAtk) {
                if (frame - moveCooldown_[std::string(uid)] >= 24 && orders.offer(*bestAtk)) {
                    moveCooldown_[std::string(uid)] = frame;
                    locks_[std::string(uid)].remember(*enemyMap.at(text(*bestAtk, "target")));
                }
            } else if (frame - moveCooldown_[std::string(uid)] >= 24) {
                const Point wp = field_.waypoint(up, point(*sharedGoal), Travel::Air, 3);
                if (orders.march(false, *u, field_.detour(up, point(*sharedGoal), Travel::Air, 3)) ||
                    (wp != up && orders.request("move", *u, wp))) moveCooldown_[std::string(uid)] = frame;
            }
        }
        (void)view;
    }

    void run_miners(
        const Value& view, Orders& orders,
        const std::vector<Value>& units,
        const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
        bool hasOre, Point primaryChoke,
        std::unordered_set<std::string>& stationed, int frame) {
        (void)view;
        for (const auto& u : units) {
            if (!orders.remaining()) break;
            const SV uid = text(u, "id"), ut = text(u, "type");
            if (!one_of(ut, {"CMIN", "HARV", "SMIN"})) continue;
            stationed.insert(std::string(uid));
            if (orders.busy(uid)) continue;
            const Point up = point(u);
            auto& track = minerPos_[std::string(uid)];
            if (track.first != up) track = {up, frame};
            if (hasOre) {
                const int cargo = num(u, "cargo", 0);
                if (cargo == 0 && frame - track.second >= 160 && frame - moveCooldown_[std::string(uid)] >= 96) {
                    if (const auto it = unitActions.find(uid); it != unitActions.end()) {
                        const Value* bestHarvest = nullptr;
                        double bestD = 1e9;
                        for (const Value* a : it->second) {
                            if (text(*a, "kind") != "harvest") continue;
                            const double d = dist(up, point(*a));
                            if (d < bestD) { bestD = d; bestHarvest = a; }
                        }
                        if (bestHarvest && orders.offer(*bestHarvest)) {
                            moveCooldown_[std::string(uid)] = frame;
                            track.second = frame;
                        }
                    }
                }
            } else if (ut == "HARV" && dist(up, primaryChoke) > 3.5 &&
                       frame - moveCooldown_[std::string(uid)] >= 48) {
                // On no-ore plot, armed War Miner helps guard the choke!
                const Point wp = field_.waypoint(up, toward(primaryChoke, home_, 1.5), Travel::Land, 0);
                if (wp != up && orders.request("move", u, wp)) moveCooldown_[std::string(uid)] = frame;
            }
        }
    }

    void run_ground_army(
        Orders& orders,
        const std::vector<Value>& units, const std::vector<Value>& enemies,
        const std::unordered_map<SV, const Value*>& enemyMap,
        const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
        Point primaryChoke, Point enemyAxis, Point mapCenter, int enemyNearHome,
        std::unordered_set<std::string>& stationed, int frame) {

        std::vector<const Value*> army;
        for (const auto& u : units) {
            const SV uid = text(u, "id"), ut = text(u, "type");
            if (stationed.contains(std::string(uid))) continue;
            if (is_engineer(ut) || one_of(ut, {"AMCV", "SMCV", "PCV", "CMIN", "HARV", "SMIN"})) continue;
            if (is_sortie_plane(ut) || is_persistent_air(ut) || field_.inside_producer(point(u))) continue;
            army.push_back(&u);
        }
        if (army.empty()) {
            groundReleased_ = false;
            gatherUntil_ = -1;
            return;
        }

        const Value* homeThreatEnemy = nullptr;
        double homeThreatDist = 18.5;
        for (const auto& e : enemies) {
            if (one_of(text(e, "category"), {"aircraft", "naval"}) || !threatens_home(e)) continue;
            const double d = dist(point(e), home_);
            if (d < homeThreatDist) { homeThreatDist = d; homeThreatEnemy = &e; }
        }
        const bool homeThreat = homeThreatEnemy != nullptr;
        const bool severeHomeThreat = homeThreat && enemyNearHome >= 4;

        std::sort(army.begin(), army.end(), [](const Value* a, const Value* b) {
            return text(*a, "id") < text(*b, "id");
        });
        Point center{};
        for (const auto* u : army) center = shifted(center, point(*u));
        center.x /= static_cast<int>(army.size());
        center.y /= static_cast<int>(army.size());

        const Value* objective = nullptr;
        double bestObjective = -1e9;
        for (const auto& e : enemies) {
            const SV category = text(e, "category"), et = text(e, "type");
            if (one_of(category, {"aircraft", "naval"})) continue;
            double bldgBonus = 0.0;
            if (category == "building" && !severeHomeThreat) {
                bldgBonus = 26.0;
                const auto& bf = building_facts(et);
                if (bf.kind == "conyard" || bf.kind == "production" || bf.kind == "refinery" || et == "GTGCAN")
                    bldgBonus += 16.0;
            }
            const double score = -dist(severeHomeThreat ? home_ : center, point(e)) +
                bldgBonus + (groundObjective_.matches(e) ? 22.0 : 0.);
            if (score > bestObjective) { bestObjective = score; objective = &e; }
        }

        const RememberedBldg* bestRem = nullptr;
        double bestRemScore = -1e9;
        if (!severeHomeThreat) {
            for (const auto& [_, b] : rememberedBldgs_) {
                const bool sticky = !groundObjective_.id.empty() && groundObjective_.at == b.at;
                const double sc = -dist(center, b.at) + 28.0 + b.value * 0.45 + (sticky ? 22.0 : 0.0);
                if (sc > bestRemScore) { bestRemScore = sc; bestRem = &b; }
            }
        }

        if (objective && (severeHomeThreat || text(*objective, "category") == "building" ||
                          !bestRem || bestObjective >= bestRemScore)) {
            groundObjective_.remember(*objective);
            groundSeen_ = frame;
        } else if (bestRem) {
            groundObjective_ = TargetLock{bestRem->id, bestRem->type, "", bestRem->at};
            groundSeen_ = bestRem->seenFrame;
        } else if (field_.visible(groundObjective_.at) || frame - groundSeen_ > 2400) {
            groundObjective_ = {};
        }

        const Point muster = field_.open_post(toward(primaryChoke, home_, 5.), home_);
        const int quota = cfg_.aggressiveEarlyRush ? std::max(2, cfg_.rallySquadSize - 1) : std::max(2, cfg_.rallySquadSize);
        const int size = static_cast<int>(army.size());
        const int assembled = static_cast<int>(std::count_if(army.begin(), army.end(), [&](const Value* u) {
            return dist(point(*u), muster) <= 12 || dist(point(*u), center) <= 6;
        }));
        if (size >= quota && gatherUntil_ < 0) gatherUntil_ = frame + 96;
        if (assembled >= quota || (gatherUntil_ >= 0 && frame >= gatherUntil_) ||
            (frame >= 3600 && size >= 1)) groundReleased_ = true;
        const bool pushOut = homeThreat || groundReleased_;
        const bool searching = pushOut && groundObjective_.id.empty();
        Point goalAt = groundObjective_.id.empty() ? enemyAxis : groundObjective_.at;
        if (searching) {
            goalAt = field_.sweep(center, Travel::Land, "ground-column").value_or(explore_anchor(mapCenter, 0, frame));
        }
        const Point column = !pushOut ? muster : has_cap(*army.front(), "march")
            ? field_.destination(center, goalAt, Travel::Land, 3)
            : field_.waypoint(center, goalAt, Travel::Land, 3);
        std::erase_if(groundMarch_, [&](const auto& row) {
            return frame - row.second.progressFrame > 1500;
        });
        std::vector<Point> posts;
        const Value* bus = nullptr;
        if (cfg_.terrorBus) for (const auto& u : units) {
            if (loadedBuses_.contains(std::string(text(u, "id")))) { bus = &u; break; }
        }
        std::vector<const Value*> escort;
        if (bus) {
            for (const auto* u : army) if (text(*u, "type") == "HTNK" && dist(point(*u), point(*bus)) <= 14.)
                escort.push_back(u);
            std::stable_sort(escort.begin(), escort.end(), [&](const Value* a, const Value* b) {
                return dist2(point(*a), point(*bus)) < dist2(point(*b), point(*bus));
            });
            if (escort.size() > 2) escort.resize(2);
        }
        int front = 0, rear = 0, scouts = 0, unitIdx = 0;
        for (const Value* u : army) {
            if (!orders.remaining()) break;
            const SV uid = text(*u, "id"), ut = text(*u, "type");
            const Point up = point(*u);
            const int myIdx = unitIdx++;
            const std::string unitKey(uid);
            auto route = groundMarch_.find(unitKey);
            if (route != groundMarch_.end() && route->second.last != up) {
                route->second.last = up;
                route->second.progressFrame = frame;
            }
            const auto& uf = facts(ut);
            const bool isArtillery = uf.role == "artillery";
            const bool isAA = uf.role == "aa";
            const int slot = isAA || isArtillery ? rear++ + 2 : front++ + 2;
            const bool localDefense = homeThreat && (dist(up, home_) <= 14.0 ||
                (severeHomeThreat && dist(up, point(*homeThreatEnemy)) <= 20.0));
            const bool recon = !localDefense && scouts < cfg_.scouts &&
                ((!pushOut && !objective && (one_of(uf.role, {"flanker", "scout"}) || size == 1)) ||
                 (pushOut && rememberedBldgs_.empty() && size >= 3 && one_of(uf.role, {"scout"})));
            if (recon) ++scouts;
            if (orders.busy(uid)) continue;

            // Find best targetable enemy within engagement or short intercept
            const Value* bestAtk = nullptr;
            double bestScore = -1e18;
            if (const auto actIt = unitActions.find(uid); actIt != unitActions.end()) {
                auto& lock = locks_[unitKey];
                for (const Value* a : actIt->second) {
                    if (text(*a, "kind") != "attack") continue;
                    const auto eit = enemyMap.find(text(*a, "target"));
                    if (eit == enemyMap.end()) continue;
                    const Value& e = *eit->second;
                    const SV et = text(e, "type"), ecat = text(e, "category");
                    const int eff = effect(uf, et, ecat);
                    if (eff <= 0) continue;
                    const Point ep = point(e);
                    const double d = dist(up, ep);
                    const double maxEngage = pushOut ? uf.range + 4.5 : uf.range + 2.0;
                    const bool defendHomeTarget = localDefense && dist(ep, home_) <= 18.0;
                    if (d > maxEngage && !defendHomeTarget) continue;

                    double sc = eff * 45.0 - d * 2.2 + (100 - num(e, "health", 100)) * 0.35;
                    if (defendHomeTarget) sc += 55.0;
                    if (isAA && target_class(et, ecat) == Target::Air) sc += 80.0;
                    // Fast raiders cut the mining line: harvesters first, and the ones away from their guns.
                    if (uf.speed == "fast" && facts(et).role == "miner")
                        sc += 45.0 - field_.hazard(ep, Travel::Land) * 0.1;
                    if (ut == "DRON" && (facts(et).role == "miner" || target_class(et, ecat) == Target::Arm)) sc += 75.0;
                    if (ecat == "building") {
                        sc += isArtillery ? 65.0 : (localDefense ? 8.0 : 24.0);
                        if (one_of(et, {"GACNST", "NACNST", "YACNST", "GAWEAP", "NAWEAP", "YAWEAP",
                                        "GAREFN", "NAREFN", "YAREFN", "GAAIRC", "AMRADR", "GTGCAN"})) sc += 32.0;
                        if (num(e, "health", 100) <= 50) sc += 18.0;
                    }
                    // Garrisoned buildings are worth cracking from range: prism/artillery take them first.
                    if (ecat == "building" && num(e, "occupants") > 0 && (isArtillery || ut == "MGTK" || uf.range >= 8.))
                        sc += 18.0 + 6.0 * num(e, "occupants");
                    // Fire from behind terrain that blocks the other side's approach; never trade into a screened cell.
                    if (isArtillery && field_.screened(up, ep)) sc += 20.0;
                    if (ut == "DESO" || ut == "V3") sc += field_.screened(up, ep) ? 14.0 : 0.0;
                    if (lock.matches(e)) sc += 25.0;
                    if (groundObjective_.matches(e)) sc += 20.0;
                    if (sc > bestScore) { bestScore = sc; bestAtk = a; }
                }
            }

            if (bestAtk) {
                const auto eit = enemyMap.find(text(*bestAtk, "target"));
                const Value& tgtEnemy = *eit->second;
                const Point tp = point(tgtEnemy);
                const double d = dist(up, tp);
                auto& lock = locks_[unitKey];
                const bool sameLock = lock.matches(tgtEnemy);

                const bool canReturnFire = effect(any_facts(text(tgtEnemy, "type"), text(tgtEnemy, "category")), ut,
                                                  text(*u, "category")) > 0;
                if (isArtillery && canReturnFire && d < uf.range * 0.45 && dist(up, home_) > 4.0) {
                    if (route != groundMarch_.end()) {
                        groundMarch_.erase(route);
                        route = groundMarch_.end();
                    }
                    // Standoff artillery steps back slightly if enemy closes in
                    if (frame - moveCooldown_[unitKey] >= 24) {
                        const Point wp = field_.waypoint(up, home_, Travel::Land, 0);
                        if (wp != up && orders.request("move", *u, wp)) moveCooldown_[unitKey] = frame;
                    }
                    continue;
                }
                if (d <= uf.range + 1.0) {
                    if (route != groundMarch_.end()) {
                        groundMarch_.erase(route);
                        route = groundMarch_.end();
                    }
                    const int fireCd = sameLock ? 64 : 32;
                    if (frame - moveCooldown_[unitKey] >= fireCd && orders.offer(*bestAtk)) {
                        lock.remember(tgtEnemy);
                        moveCooldown_[unitKey] = frame;
                    }
                    continue;
                }
                if (!isArtillery && d <= uf.range + 4.5) {
                    // Avoid spamming attack_move_target on the same locked target and interrupting movement.
                    if (sameLock && frame - moveCooldown_[unitKey] < 96) continue;
                    if (frame - moveCooldown_[unitKey] >= 32 &&
                        orders.request("attack_move_target", *u, text(*bestAtk, "target"))) {
                        if (route != groundMarch_.end()) {
                            groundMarch_.erase(route);
                            route = groundMarch_.end();
                        }
                        lock.remember(tgtEnemy);
                        moveCooldown_[unitKey] = frame;
                        continue;
                    }
                }
            }

            // Move toward attack goal, multi-lane endgame sweep, or defensive choke muster
            if (frame - moveCooldown_[unitKey] < 28) continue;
            const int rearDepth = isArtillery ? (cfg_.frontCannonBias ? 7 : 5) : isAA ? 3 : 0;
            Point unitGoalAt = localDefense ? point(*homeThreatEnemy) : goalAt;
            if (searching && !localDefense) {
                const bool soloSweep = one_of(uf.role, {"scout", "flanker"}) || uf.speed == "fast";
                const std::string laneKey = soloSweep ? unitKey : ("sweep-" + std::to_string(myIdx % 4));
                unitGoalAt = field_.sweep(up, Travel::Land, laneKey)
                    .value_or(explore_anchor(mapCenter, myIdx, frame));
            }
            const Point unitAnchor = localDefense ? unitGoalAt
                : (searching ? unitGoalAt : (pushOut && column == center ? unitGoalAt : column));
            // Scouts probe a low-confidence hole beside our own vision first; never asserted, only a witnessed neighbour cell.
            std::optional<Point> probe;
            if (recon) {
                probe = field_.hole_probe(up);
                if (!probe) probe = field_.sweep(up, Travel::Land, uid, true);
                if (!probe) probe = field_.sweep(up, Travel::Land, uid);
                if (!probe) probe = explore_anchor(mapCenter, myIdx, frame);
            }
            Point goal = recon ? probe.value_or(muster) :
                field_.formation_post(unitAnchor, (pushOut || localDefense) ? unitGoalAt : primaryChoke, up, slot, rearDepth, posts);
            if (const auto wing = std::find(escort.begin(), escort.end(), u); wing != escort.end())
                goal = field_.formation_post(point(*bus), unitGoalAt, up, 1 + 2 * static_cast<int>(wing - escort.begin()), 2, posts);
            const int standoff = (pushOut || localDefense) && goal == unitGoalAt && isArtillery ? std::max(4, static_cast<int>(uf.range) - 2) : 0;

            if (dist(up, goal) > std::max(2, standoff)) {
                if (has_cap(*u, "march")) {
                    // Raiders cut the mining line and keep to a tree flank; everyone else routes round remembered fire.
                    const bool fastRaider = uf.speed == "fast" && ut != "BEAG";
                    const Point end = (pushOut || localDefense) && fastRaider && !recon
                        ? field_.safe_destination(up, goal, Travel::Land, standoff, 30)
                        : field_.detour(up, goal, Travel::Land, standoff);
                    const bool same = route != groundMarch_.end() && dist2(end, route->second.goal) < 9;
                    if (same && frame - route->second.progressFrame < 128) continue;
                    if (!same && (orders.march(pushOut || localDefense, *u, end) ||
                                  ((pushOut || localDefense) && orders.march(false, *u, end)))) {
                        moveCooldown_[unitKey] = frame;
                        groundMarch_.insert_or_assign(unitKey, GroundMarch{end, up, frame});
                        continue;
                    }
                    if (same) groundMarch_.erase(route);
                }
                const Point wp = field_.waypoint(up, goal, Travel::Land, standoff);
                if (wp != up) {
                    const bool ok = (pushOut || localDefense) ? orders.request("attack_move", *u, wp) : orders.request("move", *u, wp);
                    if (ok || orders.request("move", *u, wp)) moveCooldown_[unitKey] = frame;
                }
            }
        }
    }
};

} // namespace ra_sparring::doctrine

#endif
