#ifndef RA_SPARRING_IRON_ECO_HPP
#define RA_SPARRING_IRON_ECO_HPP

#include "iron_types.hpp"
#include "iron_air_naval.hpp"

namespace ra_iron {

struct EcoIntel {
    std::unordered_map<int, OreBin> oreBins;
    std::unordered_map<int, EnemyBldg> enemyBldgs;
    std::unordered_map<int, SiteInfo> sites;
    std::unordered_set<int> observedCoast; // sector-sampled water/beach anchors for fleet scouting
    std::array<bool, 3> seenFactions{};    // allied, soviet, yuri
    int armorSpecHigh = 0;
    int lastAirFrame = -10000;
    int yuriSeenFrame = -10000;
    int tanksBuiltPeak = 0;
    int nextEngineerTick = 0;
    bool firstWave = false;
    bool sawEnemyLand = false;

    void observe(const Value& view, int clock, Point home) {
        const auto& f = opening_family(view);
        std::unordered_set<int> visibleCells;

        for (const auto& cell : view["terrain"].array()) {
            const Point p = point(cell);
            if (!valid_cell(p)) continue;
            const int key = cell_key(p);
            visibleCells.insert(key);
            const int kind = num(cell, "kind");
            if (kind == 5) {
                const int bkey = sector(p);
                auto& bin = oreBins[bkey];
                if (clock - bin.lastSeenFrame >= 32 || bin.count == 0) {
                    bin.sumX += p.x;
                    bin.sumY += p.y;
                    ++bin.count;
                    if (cell["gems"].boolean()) ++bin.gems;
                    bin.lastSeenFrame = clock;
                }
            } else if ((kind == 2 && !text(cell, "overlay").starts_with("BRIDG")) || kind == 6) {
                // Keep one representative cell per 8x8 coastal/water sector.
                const int skey = sector(p);
                if (observedCoast.size() < 512) {
                    bool haveSector = false;
                    for (int existing : observedCoast) {
                        if (sector({existing % 512, existing / 512}) == skey) { haveSector = true; break; }
                    }
                    if (!haveSector) observedCoast.insert(key);
                }
            }
        }

        // Update remembered enemy buildings & sites
        std::unordered_set<int> liveEnemyBldgs;
        int curArmorSpec = 0;
        bool curAir = false, curYuri = false;
        for (const auto& e : view["enemies"].array()) {
            const SV type = text(e, "type");
            const SV cat = text(e, "category");
            const Point p = point(e);
            const SV ef = unit_faction(type);
            if (ef == "allied") seenFactions[0] = true;
            else if (ef == "soviet") seenFactions[1] = true;
            else if (ef == "yuri") seenFactions[2] = true;

            if (type == "TNKD" || type == "TTNK") ++curArmorSpec;
            if (air_unit(e)) curAir = true;
            if (one_of(type, {"YURI", "YURIPR", "MIND", "YAPSYT"})) curYuri = true;

            if (cat == "building") {
                const int key = cell_key(p);
                liveEnemyBldgs.insert(key);
                enemyBldgs[key] = {p, std::string(type), clock};
                if (!shipyard(type)) sawEnemyLand = true;
                if (site_value(type) > 0) {
                    auto& site = sites[key];
                    site.p = p;
                    site.type = std::string(type);
                    site.owner = SiteOwner::Enemy;
                    site.seenFrame = clock;
                }
            }
        }
        armorSpecHigh = std::max(armorSpecHigh, curArmorSpec);
        if (curAir) lastAirFrame = clock;
        if (curYuri) yuriSeenFrame = clock;

        for (const auto& b : view["buildings"].array()) {
            const Point p = point(b);
            const int key = cell_key(p);
            enemyBldgs.erase(key);
            if (site_value(text(b, "type")) > 0) {
                auto& site = sites[key];
                site.p = p;
                site.type = std::string(text(b, "type"));
                site.owner = SiteOwner::Own;
                site.seenFrame = clock;
            }
        }
        for (const auto& nb : view["neutralBuildings"].array()) {
            const SV type = text(nb, "type");
            const Point p = point(nb);
            enemyBldgs.erase(cell_key(p));
            if (site_value(type) <= 0) continue;
            const int key = cell_key(p);
            auto& site = sites[key];
            site.p = p;
            site.type = std::string(type);
            site.owner = SiteOwner::Neutral;
            site.seenFrame = clock;
        }
        for (auto it = enemyBldgs.begin(); it != enemyBldgs.end();) {
            if (!liveEnemyBldgs.contains(it->first) && visibleCells.contains(it->first)) {
                it = enemyBldgs.erase(it);
            } else {
                ++it;
            }
        }

        // Evaluate risk around remembered capturable sites
        for (auto& [key, site] : sites) {
            site.risk = 0;
            if (site.owner == SiteOwner::Own) continue;
            for (const auto& e : view["enemies"].array()) {
                if (civilian(e)) continue;
                const Point ep = point(e);
                if (ep == site.p) continue;
                if (dist2(ep, site.p) <= 64 &&
                    (text(e, "category") != "building" || one_of(text(e, "type"), {"GAPILL", "NALASR", "TESLA", "ATESLA", "YAGGUN", "YAPSYT"}))) {
                    site.risk += 24;
                }
            }
        }

        const int tanks = count_type(view["units"], f.tank);
        tanksBuiltPeak = std::max(tanksBuiltPeak, tanks);
        if (tanksBuiltPeak >= 2 || dist2(home, rally(view)) > 0 && count_type(view["buildings"], f.factory) > 0 && tanks >= 1) {
            firstWave = true;
        }
    }

    int available_sites(int clock) const {
        int n = 0;
        for (const auto& [_, s] : sites) {
            if (s.owner == SiteOwner::Neutral && s.risk < 48 && clock >= s.retryUntilFrame) ++n;
        }
        return n;
    }

    int owned_oil_count() const {
        int n = 0;
        for (const auto& [_, s] : sites) if (s.owner == SiteOwner::Own && s.type == "CAOILD") ++n;
        return n;
    }

    int refinery_placement_bonus(Point at, const Value& view, SV refType) const {
        if (oreBins.empty()) return 0;
        int bestDist = 48;
        int refCount = count_type(view["buildings"], refType);
        for (const auto& [_, bin] : oreBins) {
            if (bin.count <= 0) continue;
            const Point center{bin.sumX / bin.count, bin.sumY / bin.count};
            int d = static_cast<int>(distance(at, center));
            if (refCount >= 1) {
                int nearExisting = 40;
                for (const auto& b : view["buildings"].array()) {
                    if (text(b, "type") == refType) nearExisting = std::min(nearExisting, static_cast<int>(distance(point(b), center)));
                }
                if (nearExisting < 8) d += 10; // prefer less crowded expansion ore
            }
            d -= std::min(6, bin.gems);
            bestDist = std::min(bestDist, d);
        }
        return std::max(0, 32 - bestDist) * 4;
    }
};

inline bool engineer_exposed(const Value& view, Point from, Point to) {
    const double dx = static_cast<double>(to.x - from.x);
    const double dy = static_cast<double>(to.y - from.y);
    const double len2 = std::max(1.0, dx * dx + dy * dy);
    for (const auto& e : view["enemies"].array()) {
        const auto& s = spec(e);
        if (text(e, "category") == "building" && s.kind != "defense") continue;
        if (s.vs[0] <= 0 && !s.crusher) continue;
        const double r = std::max(3.0, s.range + 2.0);
        const Point ep = point(e);
        const double proj = std::clamp(((ep.x - from.x) * dx + (ep.y - from.y) * dy) / len2, 0.0, 1.0);
        const double cx = from.x + proj * dx;
        const double cy = from.y + proj * dy;
        const double ox = static_cast<double>(ep.x) - cx;
        const double oy = static_cast<double>(ep.y) - cy;
        if (ox * ox + oy * oy <= r * r) return true;
    }
    return false;
}

inline bool early_capture_risk(const Value& view, Point home, int frame) {
    if (frame >= 3200) return false;
    for (const auto& enemy : view["enemies"].array()) {
        const SV type = text(enemy, "type");
        const int gap = dist2(home, point(enemy));
        if ((gap <= 18 * 18 && one_of(type, {"GACNST", "NACNST", "YACNST", "AMCV", "SMCV", "PCV"})) ||
            (gap <= 22 * 22 && is_engineer(type))) return true;
    }
    return false;
}

inline void add_production_bids(const Value& view, int tick, int clock, Point home,
                                int pressure, int airCount, bool captureRisk, const ArmsPlan& arms,
                                const Waterways& water, const Field& field, const EcoIntel& ecoIntel,
                                const SortieState& sortie, int& lastMcvMove,
                                std::vector<Bid>& bids) {
    const auto& f = opening_family(view);
    const auto& units = view["units"];
    const auto& buildings = view["buildings"];
    const auto& economy = view["economy"];
    const int credits = num(economy, "credits", 10000);
    const auto have = [&](SV t) { return count_type(buildings, t); };
    const int yards = have(f.yard), refs = have(f.refinery), factories = have(f.factory);
    const int miners = count_type(units, f.miner), tanks = count_type(units, f.tank);
    const int radarCount = have(f.radar) + (f.radar == "GAAIRC" ? have("AMRADR") : 0);
    const int padsCount = have("GAAIRC") + have("AMRADR");
    const bool lowPower = num(economy, "powerOutput", 10000) < num(economy, "powerDrain") + 25;
    const bool core = yards && refs && factories && have(f.barracks) && have(f.power);
    const bool recentAir = airCount > 0 || (clock - ecoIntel.lastAirFrame <= 400);
    const bool armorSpecThreat = ecoIntel.armorSpecHigh >= 2;
    const bool yuriThreat = (clock - ecoIntel.yuriSeenFrame <= 700);
    const int multiEnemy = (ecoIntel.seenFactions[0] + ecoIntel.seenFactions[1] + ecoIntel.seenFactions[2]) >= 2;
    const int launchRegion = water.launch_region(home);
    const int seaSize = water.region_size(launchRegion);
    const bool bleedingSortie = sortie.losses >= 3 && sortie.losses > sortie.kills + 1;
    const int powerMargin = num(economy, "powerOutput", 10000) - num(economy, "powerDrain");
    const bool cuba = std::any_of(view["players"].array().begin(), view["players"].array().end(),
        [](const Value& p) { return p["own"].boolean() && text(p, "country") == "Confederation"; });
    const bool russia = std::any_of(view["players"].array().begin(), view["players"].array().end(),
        [](const Value& p) { return p["own"].boolean() && text(p, "country") == "Russians"; });
    const auto& foes = view["enemies"].array();
    const int groundArmor = static_cast<int>(std::count_if(foes.begin(), foes.end(), [](const Value& e) {
        return text(e, "category") == "vehicle" && !air_unit(e) && !civilian(e);
    }));
    const bool enemyIndustry = std::any_of(foes.begin(), foes.end(), [](const Value& e) {
        return text(e, "category") == "building" &&
            one_of(building_facts(text(e, "type")).kind, {"production", "refinery", "conyard"});
    });

    int repairIfvs = 0;
    for (const auto& u : units.array()) {
        if (text(u, "mode") == "repair") ++repairIfvs;
    }

    std::unordered_set<SV> congested;
    std::unordered_map<SV, int> queuedByType;
    for (const auto& row : view["production"].array()) {
        const auto state = text(row, "state"), lane = text(row, "category"), ptype = text(row, "type");
        queuedByType[ptype] += num(row, "queued") + (state != "queued" ? 1 : 0);
        if (one_of(state, {"queued", "ready", "paused"}) || num(row, "queued") > 0 ||
            (state == "building" && (one_of(lane, {"building", "defense"}) || num(row, "progress") < 75))) {
            congested.insert(lane);
        }
    }

    // Check if an owned oil derrick has an unguarded enemy nearby
    Point oilGuardSite{};
    bool needOilDefense = false;
    for (const auto& [_, site] : ecoIntel.sites) {
        if (site.owner != SiteOwner::Own) continue;
        bool covered = false;
        for (const auto& b : buildings.array()) {
            if (building_facts(text(b, "type")).kind == "defense" && dist2(point(b), site.p) <= 64) {
                covered = true;
                break;
            }
        }
        if (covered) continue;
        for (const auto& e : view["enemies"].array()) {
            if (!civilian(e) || is_engineer(text(e, "type"))) {
                if (dist2(point(e), site.p) <= 324) {
                    needOilDefense = true;
                    oilGuardSite = site.p;
                    break;
                }
            }
        }
        if (needOilDefense) break;
    }

    bool canDeploy = false;
    for (const auto& a : view["actions"].array()) {
        const auto kind = text(a, "kind"), lane = text(a, "category"), t = text(a, "type");
        const auto* b = kind == "repair" ? object(buildings, text(a, "unit")) : nullptr;
        const auto* deployer = kind == "deploy" && !yards ? object(units, text(a, "unit")) : nullptr;
        int score = 0, price = 0;
        bool isEngBuy = false;

        if (kind == "deploy" && !yards && (t == f.mcv || (deployer && text(*deployer, "type") == f.mcv))) {
            score = 2000;
            canDeploy = true;
        } else if (b && hp(*b) < 70 && credits >= 400) {
            score = (text(*b, "type") == f.yard && pressure ? 1040 : 375) - hp(*b);
        } else if (kind == "place") {
            const auto spacing = field.placement(a);
            if (!spacing) continue;
            const Point p = point(a);
            const int d = dist2(home, p);
            score = 1200 - std::min(180, std::abs(d - 38) * 2) - (d < 9 ? 240 : 0) - *spacing;
            if (shipyard(t)) score += 6 * arms.dock_placement(p);
            else if (t == f.refinery) score += ecoIntel.refinery_placement_bonus(p, view, f.refinery);
            else if (t == "TESLA" && russia && !field.necks(home).empty()) {
                const Point choke = field.necks(home).front();
                score += std::max(0, 140 - 9 * std::abs(static_cast<int>(distance(p, choke)) - 4));
                if (dist2(p, home) > dist2(choke, home)) score -= 40;
            }
            else if (needOilDefense && one_of(t, {"NALASR", "GAPILL", "YAGGUN"})) {
                score += std::max(0, 140 - static_cast<int>(distance(p, oilGuardSite)) * 8);
            }
        } else if (kind == "resume" && credits >= 100) {
            score = 790;
        } else if (kind == "produce" && !congested.contains(lane)) {
            const int combined = arms.production(a, core);
            if (lane == "building") {
                if (t == f.power && (!have(t) || lowPower ||
                    (russia && pressure && groundArmor >= 2 && !have("TESLA") && radarCount && powerMargin < 95))) score = 1070;
                else if (captureRisk && have(f.power) && t == f.barracks && !have(t)) score = 1080;
                else if (t == f.refinery && !refs) score = 1050;
                else if (t == f.barracks && !have(t)) score = 1010;
                else if (t == f.factory && !factories) score = 1000;
                else if (core && t == f.refinery && refs < 2 && credits >= 2800 && !pressure) score = 760;
                else if (core && (t == f.radar || (f.radar == "GAAIRC" && t == "AMRADR")) && !radarCount &&
                         ((armorSpecThreat && miners >= 2 && ecoIntel.firstWave && credits >= 1200) || credits >= 2900 ||
                          ((cuba && enemyIndustry || russia && groundArmor >= 2) && miners >= 2 && credits >= 1650))) {
                    score = armorSpecThreat || cuba || russia ? 890 : 560;
                } else if (shipyard(t) && (combined > 0 || (core && !have(t) && recentAir && seaSize >= 24 && credits >= 2400 && !lowPower))) {
                    score = combined > 0 ? (720 + combined) : 740;
                } else if (core && t == f.factory && factories < 3 && credits >= 5000) score = 640;
                else if (core && t == f.tech && !have(t) && credits >= 4800) score = 475;
                else if (core && t == f.depot && !have(t) && credits >= 4500) score = 420;
            } else if (lane == "vehicle") {
                if (t == f.mcv && !yards && !count_type(units, t)) score = 1100;
                else if (t == f.miner && refs && miners < std::min(5, refs * 2 + 1) && (miners < 1 || !pressure)) {
                    score = miners ? 840 : 1080;
                } else if (t == f.aa && recentAir && count_type(units, t) < std::min(4, (airCount + 2) / 2 + 1)) {
                    score = 885;
                } else if (core && t == "DRON" && groundArmor > 0 && miners >= 2 &&
                           count_type(units, t) + queuedByType[t] < (groundArmor >= 5 ? 2 : 1)) {
                    score = pressure ? 845 : 770;
                } else if (core && t == "HTK" && cuba && enemyIndustry && pressure < 3 &&
                           count_type(units, t) + queuedByType[t] < 1 && miners >= 2) {
                    score = 775;
                } else if (core && t == "TTNK" && russia && groundArmor >= 2 && radarCount &&
                           count_type(units, t) + queuedByType[t] < 2 && tanks >= 2) {
                    score = 810;
                } else if (core && t == "SCHP" && russia && enemyIndustry && !pressure && tanks >= 3 &&
                           !bleedingSortie && credits >= 1900 && count_type(units, t) + count_type(units, "SCHD") < 2) {
                    score = 810;
                } else if (combined && one_of(t, {"SCHP", "ZEP", "DISK"})) {
                    if (!bleedingSortie && !(t == "ZEP" && pressure)) score = 735 + combined;
                } else if (core && armorSpecThreat && one_of(t, {"SCHP", "DISK"}) && count_type(units, t) < 3 && !bleedingSortie) {
                    score = 785;
                } else if (t == f.tank) {
                    score = pressure ? 815 : 700;
                } else if (t == f.artillery && tanks >= 4 && count_type(units, t) * 3 < std::max(3, tanks)) {
                    score = 730;
                } else if (t == f.heavy && tanks >= 5 && credits > 2600 && count_type(units, t) * 3 < tanks) {
                    score = 745;
                } else if (t == "MGTK" && have(f.tech) && count_type(units, t) < 6 && credits >= 2000) {
                    score = 755;
                }
            } else if (lane == "naval") {
                if (combined > 0 && (seaSize >= 24 || count_type(units, t) == 0)) {
                    score = (recentAir && one_of(t, {"AEGIS", "HYD"})) ? 855 : (725 + combined);
                }
            } else if (lane == "aircraft") {
                const int padRoom = padsCount * 4 - (count_type(units, "ORCA") + count_type(units, "BEAG") + queuedByType["ORCA"] + queuedByType["BEAG"]);
                if (padRoom > 0 && !bleedingSortie) {
                    if (combined > 0) score = 720 + combined;
                    else if (core && armorSpecThreat && one_of(t, {"ORCA", "BEAG"}) && credits >= 1800) score = 795;
                }
            } else if (lane == "infantry") {
                if (captureRisk && one_of(t, {"DOG", "ADOG", "BRUTE"}) && count_type(units, t) + queuedByType[t] < 1) {
                    score = 970;
                } else if (is_engineer(t) && have(f.barracks) && tick >= ecoIntel.nextEngineerTick) {
                    const int avail = ecoIntel.available_sites(clock);
                    if (avail > 0 && count_type(units, t) + queuedByType[t] < std::min(2, avail) && credits >= 600) {
                        score = 825;
                        isEngBuy = true;
                    } else if (f.yard == "GACNST" && tanks >= 5 && repairIfvs == 0 && have("FV") == 0 &&
                               count_type(units, "FV") > 0 && count_type(units, t) == 0 && credits >= 1200) {
                        score = 685;
                        isEngBuy = true;
                    }
                } else if (t == "TERROR" && cuba && enemyIndustry && pressure < 3 &&
                           count_type(units, "HTK") > 0 && count_type(units, t) + queuedByType[t] == 0) {
                    score = 790;
                } else if (combined > 0 && t == "JUMPJET") {
                    score = 720 + combined;
                } else if (t == "JUMPJET" && core && yuriThreat && radarCount && count_type(units, t) < 3 && credits >= 1400) {
                    score = 760;
                } else if (one_of(t, {"GGI", "SHK"}) && (armorSpecThreat || recentAir) &&
                           count_type(units, t) < std::min(6, std::max(3, ecoIntel.armorSpecHigh * 2))) {
                    score = 855;
                } else if (t == "FLAKT" && recentAir && count_type(units, t) < std::min(4, airCount + 1)) {
                    score = 835;
                } else if (one_of(t, {"ADOG", "DOG"}) && (yuriThreat || (core && tanks >= 4)) &&
                           count_type(units, t) < (yuriThreat ? 4 : 2)) {
                    score = yuriThreat ? 790 : 520;
                } else if (t == f.rifle && (core || pressure || credits >= 2900) &&
                           count_type(units, t) < std::min(22, 4 + tanks)) {
                    score = pressure ? 700 : 490;
                }
            } else if (lane == "defense" && core && !lowPower) {
                if (recentAir && one_of(t, {"NAFLAK", "NASAM", "YAGGUN"}) && have(t) < std::min(3, (airCount + 1) / 2 + 1)) {
                    score = 830;
                } else if (needOilDefense && one_of(t, {"NALASR", "GAPILL", "YAGGUN"}) && have(t) < 3) {
                    score = 815;
                } else if ((armorSpecThreat || multiEnemy || (t == "TESLA" && russia && groundArmor >= 2 && pressure)) &&
                           one_of(t, {"ATESLA", "TESLA", "YAPSYT", "GTGCAN"}) &&
                           radarCount && have(t) < 2) {
                    score = 795;
                } else if ((pressure || multiEnemy) && one_of(t, {"NALASR", "GAPILL", "YAGGUN"}) && have(t) < 2) {
                    score = 710;
                }
            }
            price = std::max(value(a), 100);
            if (score < 1000 && credits < price + (core ? 100 : 950)) score = 0;
        }
        if (score > 0) {
            Bid bid;
            bid.priority = score;
            bid.action = &a;
            bid.price = price;
            bid.isEngineerBuy = isEngBuy;
            bids.push_back(std::move(bid));
        }
    }

    if (!yards && !canDeploy && tick - lastMcvMove >= 8) {
        if (const auto* move = mcv_reposition(view, f.mcv)) {
            Bid bid;
            bid.priority = 1850;
            bid.action = move;
            bid.mcvMove = true;
            bids.push_back(std::move(bid));
        }
    }
}

inline void add_territory_and_support_bids(const Value& view, int tick, int clock, Point home,
                                           EcoIntel& ecoIntel,
                                           const std::unordered_map<std::string, Memory>& memory,
                                           const ActionIndex& actions,
                                           const std::unordered_set<int>& walk,
                                           SV ferryPassenger,
                                           std::vector<Bid>& bids) {
    // 1. Backdoor saboteur & transport intercept near own key buildings
    Bucket keyBuildings;
    for (const auto& b : view["buildings"].array()) {
        if (one_of(building_facts(text(b, "type")).kind, {"conyard", "production", "refinery", "tech"})) {
            keyBuildings.push_back(&b);
        }
    }
    for (const auto& e : view["enemies"].array()) {
        const SV etype = text(e, "type");
        const bool saboteur = is_engineer(etype) || one_of(etype, {"SPY", "TANY", "GHOST", "BORIS", "SHAD", "LCRF", "SAPC", "YHVR"});
        if (!saboteur) continue;
        bool nearAsset = false;
        for (const auto* b : keyBuildings) {
            if (dist2(point(*b), point(e)) <= 225) { nearAsset = true; break; }
        }
        if (!nearAsset) continue;
        const SV eid = text(e, "id");
        int shots = 0;
        for (const auto& u : view["units"].array()) {
            if (!fighting(u) || !can_hit(u, e)) continue;
            if (const Value* atk = find_action(actions, text(u, "id"), "attack", eid)) {
                const auto memIt = memory.find(std::string(text(u, "id")));
                if (memIt != memory.end() && tick - memIt->second.sent < 2) continue;
                Bid bid;
                bid.priority = 1220 - shots * 10;
                bid.action = atk;
                bid.actor = &u;
                bid.target = &e;
                bid.destination = point(e);
                bid.mode = Screen;
                bids.push_back(std::move(bid));
                if (++shots >= 2) break;
            }
        }
    }

    // 2. Engineer autonomous capture / danger withdrawal / repair / IFV boarding
    std::unordered_map<int, SV> siteOwners;
    for (const auto& u : view["units"].array()) {
        if (!is_engineer(text(u, "type")) || text(u, "id") == ferryPassenger) continue;
        const auto memIt = memory.find(std::string(text(u, "id")));
        if (memIt == memory.end() || memIt->second.siteKey < 0) continue;
        const auto sit = ecoIntel.sites.find(memIt->second.siteKey);
        if (sit != ecoIntel.sites.end() && sit->second.owner != SiteOwner::Own && clock >= sit->second.retryUntilFrame) {
            siteOwners.try_emplace(memIt->second.siteKey, text(u, "id"));
        }
    }

    for (const auto& u : view["units"].array()) {
        const SV id = text(u, "id");
        const auto memIt = memory.find(std::string(id));
        if (memIt == memory.end()) continue;
        const Memory& mem = memIt->second;
        const Point here = point(u);

        // Repair IFV medic behavior
        if (text(u, "mode") == "repair") {
            const Value* bestHeal = nullptr;
            double bestHealScore = 0.0;
            for (const auto& a : view["actions"].array()) {
                if (text(a, "unit") != id || text(a, "kind") != "repair_vehicle") continue;
                const Value* patient = object(view["units"], text(a, "target"));
                if (!patient || hp(*patient) > 85) continue;
                const double d = distance(here, point(*patient));
                if (d > 14.0) continue;
                const double sc = patient_score(text(*patient, "type"), hp(*patient), d);
                if (sc > bestHealScore) { bestHealScore = sc; bestHeal = &a; }
            }
            if (bestHeal && tick - mem.sent >= 6) {
                Bid bid;
                bid.priority = 500 + static_cast<int>(std::min(100.0, bestHealScore));
                bid.action = bestHeal;
                bid.actor = &u;
                bid.destination = point(*bestHeal);
                bid.mode = RepairBldg;
                bids.push_back(std::move(bid));
            } else if (!bestHeal && tick - mem.sent >= 8) {
                Point centroid = home;
                int cnt = 0;
                for (const auto& ally : view["units"].array()) {
                    if (fighting(ally) && !air_unit(ally) && !naval_unit(ally)) {
                        centroid.x += point(ally).x;
                        centroid.y += point(ally).y;
                        ++cnt;
                    }
                }
                if (cnt > 0) centroid = {centroid.x / (cnt + 1), centroid.y / (cnt + 1)};
                const Point wp = choose_land_waypoint(here, centroid, nullptr, walk, 0);
                if (wp != here && dist2(here, centroid) > 25) {
                    Bid bid;
                    bid.priority = 360;
                    bid.actor = &u;
                    bid.destination = wp;
                    bid.mode = Advance;
                    bids.push_back(std::move(bid));
                }
            }
            continue;
        }

        if (!is_engineer(text(u, "type")) || id == ferryPassenger) continue;

        // Doorstep capture offer (dist <= 6.5) wins immediately
        const Value* doorstepCap = nullptr;
        int doorstepDist2 = 43;
        int doorstepSiteKey = -1;
        for (const auto& a : view["actions"].array()) {
            if (text(a, "unit") != id || text(a, "kind") != "capture") continue;
            const SV tid = text(a, "target");
            const Value* obj = object(view["neutralBuildings"], tid);
            if (!obj) obj = object(view["enemies"], tid);
            if (!obj) continue;
            const int skey = cell_key(point(*obj));
            const auto oit = siteOwners.find(skey);
            if (oit != siteOwners.end() && oit->second != id) continue;
            const int d2 = dist2(here, point(*obj));
            if (d2 <= doorstepDist2) {
                doorstepDist2 = d2;
                doorstepCap = &a;
                doorstepSiteKey = skey;
            }
        }
        if (doorstepCap) {
            if (tick - mem.sent < 8 && mem.mode == Capture && mem.siteKey == doorstepSiteKey) continue;
            Bid bid;
            bid.priority = 1350;
            bid.action = doorstepCap;
            bid.actor = &u;
            bid.destination = point(*doorstepCap);
            bid.mode = Capture;
            bid.claimSiteKey = doorstepSiteKey;
            bids.push_back(std::move(bid));
            continue;
        }

        // Danger retreat if exposed and not on doorstep
        if (engineer_exposed(view, here, here) || tick < mem.retreatUntilTick) {
            if (mem.siteKey >= 0) {
                if (auto sit = ecoIntel.sites.find(mem.siteKey); sit != ecoIntel.sites.end()) {
                    sit->second.retryUntilFrame = std::max(sit->second.retryUntilFrame, clock + 320);
                }
            }
            const Point wp = choose_land_waypoint(here, home, nullptr, walk, tick / 3);
            if (wp != here && tick - mem.sent >= 3) {
                Bid bid;
                bid.priority = 1320;
                bid.actor = &u;
                bid.destination = wp;
                bid.mode = Withdraw;
                bids.push_back(std::move(bid));
            }
            continue;
        }

        // Pick best unclaimed safe capturable site
        int bestSiteKey = -1;
        double bestSiteScore = -1e9;
        Point bestSitePos{};
        for (const auto& [skey, site] : ecoIntel.sites) {
            if (site.owner == SiteOwner::Own || clock < site.retryUntilFrame || site.risk >= 48) continue;
            if (const auto oit = siteOwners.find(skey); oit != siteOwners.end() && oit->second != id) continue;
            const double d = distance(here, site.p);
            double sc = static_cast<double>(site_value(site.type)) - d * 0.7;
            if (site.owner == SiteOwner::Neutral && site.type == "CAOILD") sc += 22.0;
            if (mem.siteKey == skey) sc += 10.0;
            if (sc > bestSiteScore) { bestSiteScore = sc; bestSiteKey = skey; bestSitePos = site.p; }
        }

        if (bestSiteKey >= 0 && !engineer_exposed(view, here, bestSitePos)) {
            siteOwners[bestSiteKey] = id;
            const Value* capAct = nullptr;
            for (const auto& a : view["actions"].array()) {
                if (text(a, "unit") != id || text(a, "kind") != "capture") continue;
                if (dist2(point(a), bestSitePos) <= 4) { capAct = &a; break; }
            }
            if (capAct) {
                if (tick - mem.sent < 10 && mem.mode == Capture && mem.siteKey == bestSiteKey) continue;
                Bid bid;
                bid.priority = 845;
                bid.action = capAct;
                bid.actor = &u;
                bid.destination = point(*capAct);
                bid.mode = Capture;
                bid.claimSiteKey = bestSiteKey;
                bids.push_back(std::move(bid));
                continue;
            }
            const Point wp = choose_land_waypoint(here, bestSitePos, nullptr, walk, mem.stalled > 3 ? tick / 3 : 0);
            if (wp != here && tick - mem.sent >= 6) {
                Bid bid;
                bid.priority = 820;
                bid.actor = &u;
                bid.destination = wp;
                bid.mode = Capture;
                bid.claimSiteKey = bestSiteKey;
                bids.push_back(std::move(bid));
                continue;
            }
        }

        // Fallback 1: engineer_repair a damaged own key building
        const Value* bestRepair = nullptr;
        int bestRepairScore = 0;
        for (const auto& a : view["actions"].array()) {
            if (text(a, "unit") != id || text(a, "kind") != "engineer_repair") continue;
            const Value* b = object(view["buildings"], text(a, "target"));
            if (!b || hp(*b) > 65) continue;
            const int sc = 100 - hp(*b) - static_cast<int>(distance(here, point(*b)));
            if (sc > bestRepairScore) { bestRepairScore = sc; bestRepair = &a; }
        }
        if (bestRepair && tick - mem.sent >= 8) {
            Bid bid;
            bid.priority = 460 + bestRepairScore;
            bid.action = bestRepair;
            bid.actor = &u;
            bid.destination = point(*bestRepair);
            bid.mode = RepairBldg;
            bids.push_back(std::move(bid));
            continue;
        }

        // Fallback 2: board an empty FV to form a repair IFV if vehicles are damaged
        bool needMedic = false;
        for (const auto& v : view["units"].array()) {
            if (text(v, "category") == "vehicle" && hp(v) < 75) { needMedic = true; break; }
        }
        if (needMedic) {
            for (const auto& a : view["actions"].array()) {
                if (text(a, "unit") != id || text(a, "kind") != "board") continue;
                const Value* car = object(view["units"], text(a, "target"));
                if (car && text(*car, "type") == "FV" && text(*car, "mode") != "repair" && tick - mem.sent >= 6) {
                    Bid bid;
                    bid.priority = 450;
                    bid.action = &a;
                    bid.actor = &u;
                    bid.destination = point(*car);
                    bid.mode = Board;
                    bids.push_back(std::move(bid));
                    break;
                }
            }
        }
    }
}

} // namespace ra_iron

#endif
