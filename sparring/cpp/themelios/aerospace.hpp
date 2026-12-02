#ifndef RA_THEMELIOS_AEROSPACE_HPP
#define RA_THEMELIOS_AEROSPACE_HPP

#include "ra_field.hpp"

#include "ra_opening.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace themelios {

struct MacroHints {
    bool wantFerry = false;
    bool sortieBleeding = false;
    bool sortieReadyTargets = false;
    bool sortieHasKills = false;
    int sortieWingSize = 0;
    int sortiePadRoom = 0;
    int sortieFlankTargets = 0;
    int garrisonNeed = 0;
    std::string_view wantTransport;
    bool wantLiftEngineer = false;
    std::string_view wantGunnerProduct;
    int wantGunnerCost = 0;
};

struct KnownSite {
    std::string owner;
    std::string type;
    ra_sparring::Point at{};
    int seen = 0;
};

namespace aero_detail {
using namespace ra_sparring;

inline double dist(Point a, Point b) {
    return std::sqrt(static_cast<double>(dist2(a, b)));
}

inline int cell_key(Point p) { return p.y * 512 + p.x; }
inline int sector_key(Point p) { return (p.y / 8) * 64 + (p.x / 8); }

inline bool is_pad_plane(SV type) { return one_of(type, {"ORCA", "BEAG"}); }
inline bool is_ferry(SV type) { return one_of(type, {"LCRF", "SAPC", "YHVR"}); }
inline bool is_aa_boat(SV type) { return one_of(type, {"AEGIS", "HYD"}); }

inline double shore_bombard_range(SV type) {
    if (type == "DEST") return 8.0;
    if (type == "BSUB") return 20.0;
    if (type == "DRED" || type == "CARRIER") return 25.0;
    return 0.0;
}

inline int plane_hit(SV type) { return type == "BEAG" ? 200 : 150; }
inline int plane_hp(SV type) { return type == "BEAG" ? 200 : 150; }
inline int plane_cost(SV type) { return 1200; }

// Round-trip rearm/flight cooldown estimate (BotView exposes no ammo/landed state).
inline int sortie_cooldown(double d) {
    return 150 + std::min(500, static_cast<int>(std::lround(d * 5.0)));
}

inline double aa_dps_est(SV type, const Facts& f) {
    if (type == "AEGIS") return 320.0;
    if (type == "NASAM" || type == "NAFLAK") return 140.0;
    if (type == "HYD") return 125.0;
    if (type == "YAGGUN" || type == "YTNK") return 115.0;
    if (type == "FV") return 95.0;
    if (type == "HTK") return 90.0;
    if (type == "GGI") return 85.0;
    if (type == "FLAKT" || type == "APOC") return 55.0;
    if (type == "JUMPJET") return 40.0;
    return f.vs[3] >= 2 ? 95.0 : f.vs[3] > 0 ? 45.0 : 0.0;
}

inline double unit_bld_dps(SV type, const Facts& f) {
    if (type == "ZEP") return 480.0;
    if (type == "BEAG") return 145.0;
    if (type == "DISK") return 120.0;
    if (type == "ORCA") return 110.0;
    if (type == "SCHP") return 80.0;
    if (type == "JUMPJET") return 25.0;
    return f.vs[2] >= 2 ? 120.0 : f.vs[2] > 0 ? 50.0 : 0.0;
}

struct AAProfile {
    Point at{};
    double range = 6.0;
    double dmg = 0.0;
    double dps = 0.0;
    double hp = 200.0;
    bool mobile = true;
};

inline std::vector<AAProfile> collect_aa(const Value& view,
                                         const std::unordered_map<int, KnownSite>& sites) {
    std::vector<AAProfile> out;
    std::unordered_set<int> seen;
    for (const auto& e : view["enemies"].array()) {
        const SV t = text(e, "type"), cat = text(e, "category");
        const auto& f = cat == "building" ? building_facts(t) : facts(t);
        if (f.vs[3] <= 0) continue;
        const double dps = aa_dps_est(t, f);
        if (dps <= 0.0) continue;
        const Point p = point(e);
        seen.insert(cell_key(p));
        const int maxHp = hp(t) > 0 ? hp(t) : (cat == "building" ? 800 : 250);
        const double curHp = maxHp * (std::clamp(num(e, "health", 100), 5, 100) / 100.0);
        out.push_back({p, f.range > 0.0 ? f.range : 6.0, dps * 0.55, dps, curHp, !f.isBuilding});
    }
    for (const auto& [k, s] : sites) {
        if (seen.contains(k)) continue;
        const auto& f = building_facts(s.type);
        if (f.vs[3] <= 0) continue;
        const double dps = aa_dps_est(s.type, f);
        if (dps <= 0.0) continue;
        const int maxHp = hp(s.type) > 0 ? hp(s.type) : 800;
        out.push_back({s.at, f.range > 0.0 ? f.range : 6.0, dps * 0.55, dps, static_cast<double>(maxHp), false});
    }
    return out;
}

inline double corridor_wear(Point from, Point to, const std::vector<AAProfile>& aa) {
    double wear = 0.0;
    const double dx = static_cast<double>(to.x - from.x);
    const double dy = static_cast<double>(to.y - from.y);
    const double len2 = std::max(1.0, dx * dx + dy * dy);
    for (const auto& a : aa) {
        const double t = std::clamp(((a.at.x - from.x) * dx + (a.at.y - from.y) * dy) / len2, 0.0, 1.0);
        const double px = from.x + t * dx;
        const double py = from.y + t * dy;
        const double rx = a.at.x - px, ry = a.at.y - py;
        const bool onRoute = (rx * rx + ry * ry) <= a.range * a.range;
        const double mr = a.range + 4.0;
        const bool inside = a.mobile && dist2(a.at, to) <= static_cast<int>(std::ceil(mr * mr));
        if (inside || onRoute) wear += a.dmg * (a.mobile ? 1.2 : 2.4);
    }
    return wear;
}

inline double point_aa_exposure(Point at, const std::vector<AAProfile>& aa) {
    double total = 0.0;
    for (const auto& a : aa) {
        const double reach = a.range + 2.5;
        if (static_cast<double>(dist2(at, a.at)) <= reach * reach) total += a.dps;
    }
    return total;
}

inline double sortie_target_value(const Value& e, Point home,
                                  const std::unordered_map<std::string_view, int>& enemyBldgCounts,
                                  int poweredDefenses, int powerPlants, int invaded) {
    const SV t = text(e, "type"), cat = text(e, "category");
    const Point p = point(e);
    double v = 8.0;
    if (cat == "building") {
        const auto& bi = building_facts(t);
        const int kv = kill_value(t) > 0 ? kill_value(t) : 8;
        v = kv * 3.0 + (bi.cost > 0 ? bi.cost : 800) / 120.0;
        if (bi.kind == "conyard") v += 24.0;
        if (one_of(t, {"GAAIRC", "AMRADR"})) v += 36.0;
        if (t == "GTGCAN") v += 28.0;
        if (bi.kind == "refinery") v += 18.0;
        if (t == "CAOILD") v += 20.0;
        if (bi.kind == "defense" && bi.powered) v += 26.0;
        if (bi.kind == "power" && (poweredDefenses >= 1 || powerPlants <= 3)) {
            v += (t == "NANRCT" ? 58.0 : poweredDefenses >= 2 ? 48.0 : 34.0);
        }
        if (bi.kind == "production") {
            const auto it = enemyBldgCounts.find(t);
            if (it != enemyBldgCounts.end() && it->second <= 1) v += 42.0;
        }
    } else {
        const auto& ui = facts(t);
        v = (ui.cost > 0 ? ui.cost : 400) / 120.0;
        if (one_of(t, {"TNKD", "TTNK"})) v += 34.0;
        else if (ui.role == "artillery") v += 26.0;
        else if (ui.role == "miner") v += 36.0;
        else if (ui.role == "mcv") v += 36.0;
        if (ui.vs[3] > 0) v += 10.0;
    }
    if (dist(p, home) < 30.0) v += 25.0;
    if (invaded >= 3 && dist(p, home) > 34.0) v -= 100.0;
    return v;
}

} // namespace aero_detail

class Aerospace {
    using Value = ra_arena::Value;
    using Orders = ra_sparring::Orders;
    using Point = ra_sparring::Point;
    using SV = ra_sparring::SV;
    using Waterways = ra_sparring::Waterways;

    struct PlaneRec {
        std::string type;
        int lastStrike = -10000;
        double dist = 10.0;
        int aliveFrame = -10000;
    };
    struct InflightRec {
        int dmg = 0;
        int untilFrame = 0;
        std::string targetId;
        int atFrame = 0;
        bool isBldg = false;
        bool counted = false;
    };
    struct AssignRec {
        std::string targetId;
        Point pos{};
        int posKey = 0;
        int frame = 0;
        int hit = 150;
        bool isBldg = false;
    };
    struct WingLoss {
        Point at{};
        int extra = 0;
    };
    struct WingAssault {
        Point at{};
        int size = 0;
        int frame = 0;
    };

    int lastFrame_ = -1000000;
    // Sortie state
    std::unordered_map<std::string, PlaneRec> planes_;
    std::unordered_map<int, InflightRec> inflight_;
    std::unordered_map<std::string, AssignRec> assign_;
    int sortieStrikes_ = 0, sortieKills_ = 0, sortieLosses_ = 0;

    // Persistent airwing state (DISK / ZEP / SCHP / JUMPJET)
    std::optional<Point> wingGoal_;
    std::optional<WingLoss> wingLoss_;
    std::optional<WingAssault> wingAssault_;
    std::unordered_map<std::string, int> airRecent_;
    std::unordered_map<std::string, ra_sparring::TargetLock> combatTargets_;

    // Naval state
    std::unordered_map<int, int> coastVisited_;
    std::optional<Point> navalLeg_;
    int navalLegFrame_ = -10000;
    std::unordered_map<std::string, int> navalRecent_;

    void reset_if_new_match(int frame) {
        if (frame < lastFrame_) {
            *this = Aerospace{};
        }
        lastFrame_ = frame;
    }

public:
    void fill_hints(const Value& view, Point home, const Waterways& water,
                    const std::unordered_map<int, KnownSite>& sites,
                    int invaded, MacroHints& hints) {
        using namespace aero_detail;
        const int frame = num(view, "frame", num(view, "tick"));
        reset_if_new_match(frame);

        int pads = 0, wingCount = 0, queuedAir = 0, docks = 0, ferries = 0;
        for (const auto& b : view["buildings"].array()) {
            const SV t = text(b, "type");
            if (one_of(t, {"GAAIRC", "AMRADR"})) ++pads;
            if (shipyard(t)) ++docks;
        }
        for (const auto& u : view["units"].array()) {
            const SV t = text(u, "type");
            if (is_pad_plane(t)) ++wingCount;
            if (is_ferry(t)) ++ferries;
        }
        for (const auto& q : view["production"].array()) {
            const SV t = text(q, "type");
            const int n = std::max(0, num(q, "queued")) + (text(q, "state") != "queued");
            if (is_pad_plane(t)) queuedAir += n;
            if (is_ferry(t)) ferries += n;
        }

        hints.sortieWingSize = wingCount;
        hints.sortiePadRoom = std::max(0, pads * 4 - wingCount - queuedAir);
        hints.sortieBleeding = sortieLosses_ >= 3 && sortieLosses_ > sortieKills_ + 1;
        hints.sortieHasKills = sortieKills_ > 0;
        if (pads > 0) {
            const auto aa = collect_aa(view, sites);
            for (const auto& e : view["enemies"].array()) {
                const SV t = text(e, "type"), cat = text(e, "category");
                const auto& ef = cat == "building" ? building_facts(t) : facts(t);
                if (cat == "building" || one_of(t, {"TNKD", "TTNK"}) ||
                    one_of(ef.role, {"artillery", "miner", "mcv"})) {
                    const Point ep = point(e);
                    if (invaded < 3 || dist(ep, home) <= 34.0) {
                        hints.sortieReadyTargets = true;
                        const bool flankAsset = one_of(t, {"CAOILD", "GAAIRC", "AMRADR", "GTGCAN"}) ||
                            one_of(ef.kind, {"power", "refinery", "tech", "conyard"}) ||
                            one_of(ef.role, {"miner", "artillery", "mcv"});
                        if (flankAsset && point_aa_exposure(ep, aa) <= 145.0) {
                            ++hints.sortieFlankTargets;
                        }
                    }
                }
            }
        }

        const int launch = water.launch_region(home);
        if (docks > 0 && ferries == 0 && launch >= 0 && water.region_size(launch) >= 24) {
            for (const auto& n : view["neutralBuildings"].array()) {
                if (one_of(text(n, "type"), {"CAOILD", "CAAIRP"}) && water.reaches(launch, point(n), 10)) {
                    hints.wantFerry = true;
                    break;
                }
            }
            if (!hints.wantFerry) {
                for (const auto& [_, s] : sites) {
                    if (one_of(s.type, {"CAOILD", "CAAIRP"}) && water.reaches(launch, s.at, 10)) {
                        hints.wantFerry = true;
                        break;
                    }
                }
            }
        }
    }

    // Runs sortie (ORCA/BEAG), persistent airwing (DISK/ZEP/SCHP/JUMPJET), and naval.
    void execute(const Value& view, Orders& orders, Point home, const Waterways& water,
                 const std::unordered_map<int, KnownSite>& sites,
                 const std::unordered_map<SV, int>& enemyBldgCounts,
                 int poweredDefenses, int powerPlants, int invaded, bool crisis, bool lastStand, ra_sparring::Field& field) {
        using namespace aero_detail;
        const int frame = num(view, "frame", num(view, "tick"));
        reset_if_new_match(frame);

        std::erase_if(airRecent_, [&](const auto& kv) { return frame - kv.second > 600; });
        std::erase_if(navalRecent_, [&](const auto& kv) { return frame - kv.second > 600; });

        std::unordered_map<SV, const Value*> ownMap, enemyMap;
        for (const auto& u : view["units"].array()) ownMap.emplace(text(u, "id"), &u);
        for (const auto& e : view["enemies"].array()) enemyMap.emplace(text(e, "id"), &e);
        std::erase_if(combatTargets_, [&](const auto& row) { return !ownMap.contains(row.first); });

        std::unordered_map<SV, std::vector<const Value*>> unitActions;
        for (const auto& a : view["actions"].array()) {
            const SV uid = text(a, "unit");
            if (!uid.empty()) unitActions[uid].push_back(&a);
        }

        const auto aa = collect_aa(view, sites);

        execute_sorties(view, orders, home, sites, enemyBldgCounts, poweredDefenses, powerPlants,
                        invaded, frame, ownMap, enemyMap, unitActions, aa, field);

        if (orders.remaining()) {
            execute_naval(view, orders, home, water, sites, frame, ownMap, enemyMap, unitActions,
                          crisis, lastStand, field);
        }

        if (orders.remaining()) {
            execute_airwing(view, orders, home, sites, poweredDefenses, powerPlants, frame, ownMap, enemyMap,
                            unitActions, aa, crisis, lastStand, field);
        }
    }

private:
    void execute_sorties(const Value& view, Orders& orders, Point home,
                         const std::unordered_map<int, KnownSite>& sites,
                         const std::unordered_map<SV, int>& enemyBldgCounts,
                         int poweredDefenses, int powerPlants, int invaded, int frame,
                         const std::unordered_map<SV, const Value*>& ownMap,
                         const std::unordered_map<SV, const Value*>& enemyMap,
                         const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
                         const std::vector<aero_detail::AAProfile>& aa, ra_sparring::Field& field) {
        using namespace aero_detail;
        std::vector<const Value*> wing, ready;
        std::unordered_set<SV> readyIds;

        for (const auto& u : view["units"].array()) {
            const SV t = text(u, "type");
            if (!is_pad_plane(t)) continue;
            const SV id = text(u, "id");
            const std::string sid(id);
            auto& rec = planes_[sid];
            if (rec.aliveFrame < -5000) {
                rec.type = std::string(t);
                rec.lastStrike = -10000;
                rec.dist = 10.0;
            }
            rec.type = std::string(t);
            rec.aliveFrame = frame;
            wing.push_back(&u);
            if (frame - rec.lastStrike >= sortie_cooldown(rec.dist)) {
                ready.push_back(&u);
                readyIds.insert(id);
            }
        }

        for (auto it = planes_.begin(); it != planes_.end();) {
            if (!ownMap.contains(it->first) && frame - it->second.aliveFrame > 4) {
                ++sortieLosses_;
                assign_.erase(it->first);
                it = planes_.erase(it);
            } else {
                ++it;
            }
        }

        for (auto it = inflight_.begin(); it != inflight_.end();) {
            auto& inf = it->second;
            if (!inf.targetId.empty() && !inf.counted && frame - inf.atFrame >= 24 && frame <= inf.untilFrame) {
                bool alive = enemyMap.contains(inf.targetId);
                if (!alive && inf.isBldg) alive = sites.contains(it->first);
                if (!alive) {
                    ++sortieKills_;
                    inf.counted = true;
                }
            }
            if (frame > inf.untilFrame) it = inflight_.erase(it);
            else ++it;
        }

        if (wing.empty()) return;

        // Collect all legal attack offers for pad planes.
        std::unordered_map<SV, std::vector<const Value*>> offeredByTarget;
        for (const auto* u : wing) {
            const SV uid = text(*u, "id");
            const auto it = unitActions.find(uid);
            if (it == unitActions.end()) continue;
            for (const auto* a : it->second) {
                if (text(*a, "kind") == "attack") {
                    offeredByTarget[text(*a, "target")].push_back(u);
                }
            }
        }

        // Preserve valid pending assignments across steps (up to 60 frames).
        std::unordered_set<SV> used;
        std::unordered_map<int, int> pendingDmg;
        for (auto it = assign_.begin(); it != assign_.end();) {
            const auto uIt = ownMap.find(it->first);
            const auto eIt = enemyMap.find(it->second.targetId);
            bool stillValid = false;
            if (uIt != ownMap.end() && eIt != enemyMap.end() && readyIds.contains(it->first) &&
                frame - it->second.frame <= 60) {
                const auto actIt = unitActions.find(it->first);
                if (actIt != unitActions.end()) {
                    for (const auto* a : actIt->second) {
                        if (text(*a, "kind") == "attack" && text(*a, "target") == it->second.targetId) {
                            stillValid = true;
                            break;
                        }
                    }
                }
            }
            if (stillValid) {
                used.insert(text(*uIt->second, "id"));
                pendingDmg[it->second.posKey] += it->second.hit;
                ++it;
            } else {
                it = assign_.erase(it);
            }
        }

        int queuedAir = 0;
        for (const auto& q : view["production"].array()) {
            if (!is_pad_plane(text(q, "type"))) continue;
            queuedAir += std::max(0, num(q, "queued")) + (text(q, "state") != "queued");
        }
        int soonReady = 0;
        for (const auto* u : wing) {
            const SV uid = text(*u, "id");
            if (readyIds.contains(uid)) continue;
            const auto& rec = planes_[std::string(uid)];
            const int rem = sortie_cooldown(rec.dist) - (frame - rec.lastStrike);
            if (rem > 0 && rem <= 64) ++soonReady;
        }

        struct Candidate {
            const Value* enemy;
            double eff;
            double val;
            double wear;
            double strikeRank;
            Point pos;
            int posKey;
            const std::vector<const Value*>* carriers;
        };
        std::vector<Candidate> candidates;
        for (const auto& e : view["enemies"].array()) {
            const SV eid = text(e, "id");
            const auto offIt = offeredByTarget.find(eid);
            if (offIt == offeredByTarget.end() || offIt->second.empty()) continue;

            const SV t = text(e, "type"), cat = text(e, "category");
            const auto& ef = cat == "building" ? building_facts(t) : facts(t);
            const Point pos = point(e);
            if (cat == "infantry" && (ef.cost < 600 || dist(pos, home) > 28.0)) continue;
            const int maxHp = hp(t);
            const int pct = std::clamp(num(e, "health", 100), 5, 100);
            double eff = 0.0;
            if (maxHp > 0) {
                eff = maxHp * (pct / 100.0);
            } else if (cat == "building") {
                eff = 600.0 * (pct / 100.0);
            } else if (ef.vs[1] >= 2 || ef.role == "artillery") {
                eff = 300.0 * (pct / 100.0);
            }
            const int pk = cell_key(pos);
            if (const auto infIt = inflight_.find(pk); infIt != inflight_.end()) eff -= infIt->second.dmg;
            if (const auto pdIt = pendingDmg.find(pk); pdIt != pendingDmg.end()) eff -= pdIt->second;
            if (eff <= 0.0) continue;

            const double val = sortie_target_value(e, home, enemyBldgCounts, poweredDefenses, powerPlants, invaded) -
                               dist(pos, home) * 0.15;
            if (val <= 0.0) continue;
            const double wear = corridor_wear(home, pos, aa) +
                static_cast<double>(field.route_hazard(home, pos, Travel::Air)) * 0.12;
            const double targetAA = point_aa_exposure(pos, aa);
            const double flankBonus = wear <= 0.5 ? 16.0 : 0.0;
            const double strikeRank = val + flankBonus - wear * 0.18 - targetAA * 0.10;
            candidates.push_back({&e, eff, val, wear, strikeRank, pos, pk, &offIt->second});
        }

        std::stable_sort(candidates.begin(), candidates.end(), [](const Candidate& a, const Candidate& b) {
            return a.strikeRank > b.strikeRank;
        });

        const int wingTotal = static_cast<int>(wing.size()) + queuedAir;
        for (std::size_t ci = 0; ci < candidates.size() && ci < 20; ++ci) {
            const auto& c = candidates[ci];
            std::vector<const Value*> pool;
            for (const auto* u : *c.carriers) {
                const SV uid = text(*u, "id");
                if (!used.contains(uid) && readyIds.contains(uid) && !orders.busy(uid)) pool.push_back(u);
            }
            if (pool.empty()) continue;

            std::stable_sort(pool.begin(), pool.end(), [](const Value* a, const Value* b) {
                const int ha = plane_hit(text(*a, "type")), hb = plane_hit(text(*b, "type"));
                if (ha != hb) return ha > hb;
                return num(*a, "health", 100) > num(*b, "health", 100);
            });

            const SV eType = text(*c.enemy, "type"), eCat = text(*c.enemy, "category");
            const bool keyHeavyTarget = one_of(eType, {"GACNST", "NACNST", "YACNST", "GAREFN", "NAREFN", "YAREFN",
                                                       "GAWEAP", "NAWEAP", "YAWEAP", "GTGCAN"}) ||
                one_of(facts(eType).role, {"miner", "mcv"});
            const std::size_t maxVolley = (wing.size() >= 5 && keyHeavyTarget) ? 6 : 4;
            std::size_t need = 0;
            double dmg = 0.0;
            for (const auto* u : pool) {
                if (dmg < c.eff && need < maxVolley) {
                    ++need;
                    dmg += plane_hit(text(*u, "type"));
                }
            }
            if (need == 0) continue;

            const double wear = c.wear;
            const bool canKill = dmg >= c.eff;
            const bool homeUrgent = invaded >= 2 && dist(c.pos, home) <= 30.0;
            // Synchronize multi-plane volleys when AA is present or a wingmate is almost rearmed.
            if (!homeUrgent && wingTotal >= 2) {
                if (wear > 0.5 && !canKill && static_cast<int>(pool.size()) < std::min(4, wingTotal)) continue;
                if (wear > 60.0 && pool.size() == 1 && static_cast<int>(wing.size()) >= 2) continue;
                if (wear <= 0.5 && !canKill && soonReady > 0 && c.val >= 45.0) {
                    const double leadHit = plane_hit(text(*pool[0], "type"));
                    if (dmg + soonReady * leadHit >= c.eff) continue;
                }
            }

            const bool chip = !canKill && pool.size() >= 2 && c.val >= 55.0 && dmg >= c.eff * 0.6;
            const bool highValueFreeTarget = eCat == "building" || eCat == "naval" ||
                one_of(facts(eType).role, {"miner", "artillery", "mcv"}) || facts(eType).vs[1] >= 2;
            const bool safeUndefendedHit = !canKill && wear <= 0.5 && highValueFreeTarget && c.val >= 15.0;

            if (!canKill && !chip && !safeUndefendedHit) continue;

            double minHp = 1e9;
            for (std::size_t i = 0; i < need; ++i) {
                const SV pt = text(*pool[i], "type");
                const double uhp = plane_hp(pt) * (std::clamp(num(*pool[i], "health", 100), 5, 100) / 100.0);
                minHp = std::min(minHp, uhp);
            }
            const SV leadType = text(*pool[0], "type");
            // Synchronized multi-plane strikes divide single-target AA exposure across the volley.
            const double split = 1.0 + 0.55 * static_cast<double>(need - 1);
            const double perPlaneWear = wear / split;
            const double totalWear = perPlaneWear * (1.0 + 0.35 * static_cast<double>(need - 1));
            const double hpBudget = minHp * (need >= 3 ? 1.15 : 0.95);
            const double riskCost = totalWear / plane_hp(leadType) * plane_cost(leadType);
            const double gain = c.val * 40.0 + (canKill ? 250.0 : 0.0);
            if (perPlaneWear < hpBudget && gain > riskCost * 1.2) {
                const bool isBldg = eCat == "building";
                for (std::size_t i = 0; i < need; ++i) {
                    const SV uid = text(*pool[i], "id");
                    assign_.insert_or_assign(
                        std::string(uid),
                        AssignRec{std::string(text(*c.enemy, "id")), c.pos, c.posKey, frame,
                                  plane_hit(text(*pool[i], "type")), isBldg});
                    used.insert(uid);
                }
            }
        }

        // Emit legal attack orders for assigned ready pad planes; unassigned planes stay parked.
        for (const auto* u : wing) {
            if (!orders.remaining()) break;
            const SV uid = text(*u, "id");
            if (orders.busy(uid)) continue;
            const auto asIt = assign_.find(std::string(uid));
            if (asIt == assign_.end()) continue;
            const auto& asn = asIt->second;
            const auto actIt = unitActions.find(uid);
            if (actIt == unitActions.end()) continue;
            const Value* attack = nullptr;
            for (const auto* a : actIt->second) {
                if (text(*a, "kind") == "attack" && text(*a, "target") == asn.targetId) {
                    attack = a;
                    break;
                }
            }
            if (!attack) continue;
            auto& rec = planes_[std::string(uid)];
            if (frame - rec.lastStrike < 60) continue;
            if (!orders.offer(*attack)) continue;

            const double d = dist(point(*u), asn.pos);
            rec.lastStrike = frame;
            rec.dist = d;
            ++sortieStrikes_;
            const int untilF = frame + sortie_cooldown(d) + 120;
            auto& inf = inflight_[asn.posKey];
            if (frame <= inf.untilFrame) {
                inf.dmg += asn.hit;
                inf.untilFrame = std::max(inf.untilFrame, untilF);
                inf.targetId = asn.targetId;
                inf.atFrame = frame;
            } else {
                inf = InflightRec{asn.hit, untilF, asn.targetId, frame, asn.isBldg, false};
            }
            assign_.erase(asIt);
        }
        if (enemyMap.empty()) for (const auto* u : ready) {
            const auto id = text(*u, "id");
            if (orders.busy(id)) continue;
            const std::string key(id);
            const auto last = airRecent_.find(key);
            if (last != airRecent_.end() && frame - last->second < 220) continue;
            const Point from = point(*u);
            Point goal = from;
            double best = 1e9;
            for (const auto& [_, site] : sites) {
                if (site.seen == frame) continue;
                if (point_aa_exposure(site.at, aa) > 1.0 || field.hazard(site.at, Travel::Air) > 0) continue;
                const double rank = dist(from, site.at);
                if (rank < best) { best = rank; goal = site.at; }
            }
            if (goal == from) goal = field.sweep(from, Travel::Air, id).value_or(from);
            if (goal == from) continue;
            const Point safeEnd = field.safe_destination(from, goal, Travel::Air, 0, 20);
            const Point next = field.waypoint(from, safeEnd, Travel::Air);
            if (orders.march(false, *u, safeEnd) ||
                (next != from && orders.request("move", *u, next))) {
                airRecent_[key] = frame;
                break;
            }
        }
    }

    void execute_naval(const Value& view, Orders& orders, Point home, const Waterways& water,
                       const std::unordered_map<int, KnownSite>& sites, int frame,
                       const std::unordered_map<SV, const Value*>& ownMap,
                       const std::unordered_map<SV, const Value*>& enemyMap,
                       const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
                       bool crisis, bool lastStand, ra_sparring::Field& field) {
        using namespace aero_detail;
        (void)ownMap;
        std::vector<const Value*> ships;
        for (const auto& u : view["units"].array()) {
            const SV t = text(u, "type");
            if (naval_unit(u) || find_naval(t) != nullptr) ships.push_back(&u);
        }
        if (ships.empty()) return;

        // Track coastal / water sectors for patrol scouting.
        std::vector<std::pair<int, Point>> coastSectors;
        std::unordered_set<int> coastSeen;
        for (const auto& tile : view["terrain"].array()) {
            const int k = num(tile, "kind");
            if (k != 2 && k != 6) continue;
            const Point p = point(tile);
            const int sk = sector_key(p);
            if (coastSeen.insert(sk).second) coastSectors.push_back({sk, p});
        }

        // Designate one surface striker as scout when no live target exists.
        SV scoutId;
        double scoutScore = 1e9;
        for (const auto* s : ships) {
            const SV t = text(*s, "type");
            const double rank = (is_aa_boat(t) ? 30.0 : 0.0) + dist(point(*s), home);
            if (rank < scoutScore) { scoutScore = rank; scoutId = text(*s, "id"); }
        }

        for (const auto* u : ships) {
            if (!orders.remaining()) break;
            const SV uid = text(*u, "id"), type = text(*u, "type");
            if (orders.busy(uid)) continue;
            const Point from = point(*u);
            const auto& gun = naval_facts(type);
            const int part = water.region(from);
            const double landRange = shore_bombard_range(type);
            const bool aaBoat = is_aa_boat(type);
            const int hpPct = std::clamp(num(*u, "health", 100), 5, 100);

            const auto can_hit = [&](const Value& e) -> bool {
                const SV et = text(e, "type"), ecat = text(e, "category");
                const bool enemySea = naval_unit(e) || shipyard(et) || is_ferry(et);
                if (type == "SUB") return enemySea;
                if (aaBoat) {
                    if (target_class(et, ecat) == Target::Air) return true;
                    return type == "HYD" && ecat != "building" && effect(gun, et, ecat) > 0;
                }
                if (enemySea) return effect(gun, et, ecat) > 0;
                if (landRange <= 0.0) return false;
                return effect(gun, et, ecat) > 0;
            };

            const std::string key(uid);
            auto& lock = combatTargets_[key];
            const Value* bestAttack = nullptr;
            double bestScore = -1e9;
            if (const auto actIt = unitActions.find(uid); actIt != unitActions.end()) {
                for (const auto* a : actIt->second) {
                    if (text(*a, "kind") != "attack") continue;
                    const auto eIt = enemyMap.find(text(*a, "target"));
                    if (eIt == enemyMap.end()) continue;
                    const auto& e = *eIt->second;
                    if (!can_hit(e)) continue;
                    const SV et = text(e, "type"), ecat = text(e, "category");
                    const Point ep = point(e);
                    const double d = dist(from, ep);
                    const bool enemySea = naval_unit(e) || shipyard(et) || is_ferry(et);
                    const bool enemyAir = target_class(et, ecat) == Target::Air;

                    if (!enemyAir && !enemySea && d > std::max(gun.range, landRange) + 2.0) continue;
                    if (enemySea && part >= 0 && water.region(ep) >= 0 && part != water.region(ep) &&
                        d > gun.range + 2.0) continue;

                    double score = 0.0;
                    if (enemyAir) {
                        score = 134.0 + (et == "ZEP" ? 12.0 : et == "DISK" ? 10.0 : 0.0)
                            + (dist(ep, home) <= 22.0 ? 12.0 : 0.0) - std::min(10.0, d * 0.15);
                    } else if (enemySea) {
                        score = 126.0 + (shipyard(et) ? 8.0 : is_ferry(et) ? 6.0 : 0.0)
                            + (dist(ep, home) <= 24.0 ? 12.0 : 0.0) - std::min(10.0, d * 0.1);
                    } else {
                        const int kv = ecat == "building" ? (kill_value(et) > 0 ? kill_value(et) : 8) : 6;
                        const bool coastalThreat = ecat == "building" && building_facts(et).kind == "defense";
                        score = 100.0 + std::min(16.0, kv * 0.5) + (coastalThreat ? 10.0 : 0.0)
                            + (dist(ep, home) <= 22.0 ? 10.0 : 0.0) - std::min(20.0, d * 0.4);
                    }
                    score += (100 - num(e, "health", 100)) * 0.12 + (lock.matches(e) ? 25.0 : 0.0);
                    if (score > bestScore) { bestScore = score; bestAttack = a; }
                }
            }

            if (bestAttack) {
                const auto lastIt = navalRecent_.find(key);
                if (lastIt == navalRecent_.end() || frame - lastIt->second >= 170) {
                    if (orders.offer(*bestAttack)) {
                        navalRecent_[key] = frame;
                        lock.remember(*enemyMap.at(text(*bestAttack, "target")));
                        continue;
                    }
                } else {
                    continue;
                }
            }

            // Retreat badly damaged capital hulls if threatened and not lastStand.
            bool retreating = false;
            Point goal = home;
            if (!lastStand && hpPct <= 35 && gun.cost >= 1000) {
                for (const auto& e : view["enemies"].array()) {
                    const SV et = text(e, "type"), ecat = text(e, "category");
                    const auto& ef = ecat == "building" ? building_facts(et) : facts(et);
                    if (ef.vs[1] > 0 && dist(from, point(e)) <= std::max(6.0, ef.range) + 2.0) {
                        retreating = true;
                        break;
                    }
                }
            }

            bool hasLiveGoal = retreating;
            if (!retreating) {
                double bestGoalRank = -1e9;
                for (const auto& e : view["enemies"].array()) {
                    if (!can_hit(e)) continue;
                    const SV et = text(e, "type"), ecat = text(e, "category");
                    const Point ep = point(e);
                    const bool enemySea = naval_unit(e) || shipyard(et) || is_ferry(et);
                    const bool enemyAir = target_class(et, ecat) == Target::Air;
                    if (part >= 0 && !enemyAir) {
                        if (enemySea) {
                            const int ePart = water.region(ep);
                            if (ePart >= 0 && ePart != part && !water.reaches(part, ep, static_cast<int>(gun.range))) continue;
                        } else if (!water.reaches(part, ep, static_cast<int>(std::max(1.0, landRange)))) {
                            continue;
                        }
                    }
                    double rank = 50.0 - dist(from, ep);
                    if (dist(ep, home) <= 24.0) rank += 30.0;
                    if (enemySea) rank += 20.0;
                    if (enemyAir && aaBoat) rank += 35.0;
                    if (rank > bestGoalRank) { bestGoalRank = rank; goal = ep; hasLiveGoal = true; }
                }
                if (!hasLiveGoal && !crisis) {
                    // Remembered coastal docks or shore targets within reach.
                    double bestSiteRank = -1e9;
                    for (const auto& [_, s] : sites) {
                        if (type == "SUB" && !shipyard(s.type)) continue;
                        if (aaBoat) continue;
                        if (part >= 0 && !water.reaches(part, s.at, static_cast<int>(std::max(4.0, landRange)))) continue;
                        const double rank = (shipyard(s.type) ? 40.0 : 15.0) - dist(from, s.at);
                        if (rank > bestSiteRank) { bestSiteRank = rank; goal = s.at; hasLiveGoal = true; }
                    }
                }
                if (!hasLiveGoal && uid == scoutId && !coastSectors.empty()) {
                    if (!navalLeg_ || dist(from, *navalLeg_) < 5.0 || frame - navalLegFrame_ > 280) {
                        if (navalLeg_) coastVisited_[sector_key(*navalLeg_)] = frame;
                        std::optional<Point> bestCoast;
                        double high = -1e9;
                        for (const auto& [sk, cp] : coastSectors) {
                            if (part >= 0 && water.region(cp) >= 0 && water.region(cp) != part) continue;
                            if (dist(from, cp) <= 4.0) continue;
                            const auto visIt = coastVisited_.find(sk);
                            if (visIt != coastVisited_.end() && frame - visIt->second <= 900) continue;
                            const double v = -dist(from, cp);
                            if (v > high) { high = v; bestCoast = cp; }
                        }
                        navalLeg_ = bestCoast;
                        navalLegFrame_ = frame;
                    }
                    if (navalLeg_) { goal = *navalLeg_; hasLiveGoal = true; }
                }
            }

            if (!hasLiveGoal) {
                const auto probe = field.sweep(from, Travel::Water, uid);
                if (!probe) continue;
                goal = *probe;
            }
            if (from == goal) continue;

            const auto lastIt = navalRecent_.find(key);
            if (lastIt != navalRecent_.end() && frame - lastIt->second < (retreating ? 24 : 48)) continue;

            const auto actIt = unitActions.find(uid);
            const Value* bestMove = nullptr;
            double moveScore = 1.0;
            const double startDist = dist(from, goal);
            if (actIt != unitActions.end()) for (const auto* a : actIt->second) {
                const SV k = text(*a, "kind");
                if (k != "move" && (k != "attack_move" || retreating)) continue;
                const Point ap = point(*a);
                if (ap == from) continue;
                if (part >= 0 && water.region(ap) >= 0 && water.region(ap) != part) continue;
                const double progress = startDist - dist(ap, goal) + (k == "attack_move" ? 0.1 : 0.0);
                if (progress > moveScore) { moveScore = progress; bestMove = a; }
            }
            const Point wp = field.waypoint(from, goal, Travel::Water);
            if ((bestMove && orders.offer(*bestMove)) || (wp != from && orders.request("move", *u, wp)))
                navalRecent_[key] = frame;
        }
    }

    void execute_airwing(const Value& view, Orders& orders, Point home,
                         const std::unordered_map<int, KnownSite>& sites,
                         int poweredDefenses, int powerPlants, int frame,
                         const std::unordered_map<SV, const Value*>& ownMap,
                         const std::unordered_map<SV, const Value*>& enemyMap,
                         const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
                         const std::vector<aero_detail::AAProfile>& aa, bool crisis, bool lastStand, ra_sparring::Field& field) {
        using namespace aero_detail;
        (void)ownMap;
        std::vector<const Value*> wing;
        double wingHp = 0.0;
        for (const auto& u : view["units"].array()) {
            const SV t = text(u, "type"), cat = text(u, "category");
            if (is_pad_plane(t)) continue;
            const auto& f = facts(t);
            if (f.role == "transport" || target_class(t, cat) != Target::Air) continue;
            if (f.vs[0] + f.vs[1] + f.vs[2] + f.vs[3] <= 0) continue;
            wing.push_back(&u);
            const int maxHp = hp(t) > 0 ? hp(t) : 200;
            wingHp += maxHp * (std::clamp(num(u, "health", 100), 5, 100) / 100.0);
        }
        if (wing.empty()) return;

        if (wingAssault_ && wing.size() < static_cast<std::size_t>(std::max(2, (wingAssault_->size + 1) / 2))) {
            const int extra = wingLoss_ ? std::min(3, wingLoss_->extra + 1) : 1;
            wingLoss_ = WingLoss{wingAssault_->at, extra};
            wingAssault_.reset();
        }

        const bool cleanup = frame >= 6500 && !crisis &&
            std::none_of(view["enemies"].array().begin(), view["enemies"].array().end(), [](const Value& e) {
                return text(e, "category") != "building" && facts(text(e, "type")).range > 0;
            });

        // Select best airwing objective across live contacts and remembered sites.
        struct Objective {
            Point at{};
            SV targetId{};
            Target cls = Target::Bld;
            double score = -1e9;
            int need = 1;
            double threat = 0.0;
            bool undefended = true;
        };
        std::optional<Objective> bestObj;
        const auto& leadType = text(*wing.front(), "type");
        const auto& leadFacts = facts(leadType);
        const double leadHp = hp(leadType) > 0 ? hp(leadType) : 200.0;
        const double leadBldDps = std::max(25.0, unit_bld_dps(leadType, leadFacts));

        auto consider_target = [&](Point ep, SV eid, SV et, SV ecat, Target cls, double baseVal) {
            if (leadFacts.vs[static_cast<std::size_t>(cls)] <= 0 && cls != Target::Air) return;
            const double dx = static_cast<double>(ep.x - home.x);
            const double dy = static_cast<double>(ep.y - home.y);
            const double len2 = std::max(1.0, dx * dx + dy * dy);
            double ah = 0.0, ad = 0.0;
            for (const auto& a : aa) {
                const double t = std::clamp(((a.at.x - home.x) * dx + (a.at.y - home.y) * dy) / len2, 0.0, 1.0);
                const double px = home.x + t * dx, py = home.y + t * dy;
                const double r = a.range + 5.0;
                if ((a.at.x - px) * (a.at.x - px) + (a.at.y - py) * (a.at.y - py) <= r * r) {
                    ah += a.hp;
                    ad += a.dps;
                }
            }
            int demand = 1;
            if (ad > 0.0) {
                const int reserve = std::clamp(static_cast<int>(std::ceil(750.0 / leadHp)), 3, 6);
                demand = std::clamp(
                    static_cast<int>(std::ceil(std::sqrt(ah * ad * 1.5 / std::max(1.0, leadHp * leadBldDps)))),
                    reserve, 12);
                if (wingLoss_ && dist(ep, wingLoss_->at) < 16.0) {
                    demand = std::min(12, demand + wingLoss_->extra);
                }
            }
            double v = baseVal - dist(ep, home) * 0.35 - demand * (ad > 0.0 ? 12.0 : 0.0);
            if (wingGoal_ && dist(ep, *wingGoal_) < 2.0) v += 8.0;
            if (!bestObj || v > bestObj->score) {
                bestObj = Objective{ep, eid, cls, v, demand, std::sqrt(ah * ad), ad <= 0.0};
            }
        };

        for (const auto& e : view["enemies"].array()) {
            const SV et = text(e, "type"), ecat = text(e, "category"), eid = text(e, "id");
            const Target cls = target_class(et, ecat);
            const auto& ef = ecat == "building" ? building_facts(et) : facts(et);
            const bool valid = ecat == "building" || ef.vs[3] > 0 || ecat == "naval" ||
                is_ferry(et) || ef.role == "artillery" || ef.role == "miner" || crisis || lastStand;
            if (!valid) continue;
            double val = (ecat == "building" ? (kill_value(et) > 0 ? kill_value(et) : 12.0) : 14.0)
                + (ef.vs[3] > 0 ? 55.0 : 0.0)
                + (dist(point(e), home) <= 24.0 ? 45.0 : 0.0);
            if (one_of(et, {"CAOILD", "GAAIRC", "AMRADR", "GTGCAN"})) val += 22.0;
            else if (ef.kind == "power" && (poweredDefenses >= 1 || powerPlants <= 3)) val += 26.0;
            else if (ef.role == "miner") val += 20.0;
            consider_target(point(e), eid, et, ecat, cls, val);
        }
        if (!bestObj) {
            for (const auto& [_, s] : sites) {
                const double val = kill_value(s.type) > 0 ? kill_value(s.type) : 12.0;
                consider_target(s.at, {}, s.type, "building", Target::Bld, val);
            }
        }

        if (bestObj) wingGoal_ = bestObj->at;

        double totalDps = 0.0;
        int staged = 0;
        for (const auto* u : wing) {
            const SV t = text(*u, "type");
            totalDps += unit_bld_dps(t, facts(t));
            if (dist(point(*u), home) <= 10.0) ++staged;
        }
        Point stageCenter = home;
        if (bestObj && !bestObj->undefended && frame >= 12000 &&
            static_cast<int>(wing.size()) >= bestObj->need && staged < bestObj->need) {
            for (std::size_t i = 0; i < wing.size() && i < 12; ++i) {
                const Point c = point(*wing[i]);
                int count = 0;
                for (const auto* u : wing) if (dist(point(*u), c) <= 9.0) ++count;
                if (count > staged) { staged = count; stageCenter = c; }
            }
        }

        bool ready = !bestObj ? false :
            (bestObj->undefended || lastStand ||
             (staged >= bestObj->need && std::sqrt(wingHp * totalDps) >= bestObj->threat * 1.1) ||
             staged >= 12 || (cleanup && bestObj->cls == Target::Bld));
        if (bestObj && wingAssault_ && dist(bestObj->at, wingAssault_->at) < 12.0 &&
            static_cast<int>(wing.size()) >= std::max(2, (wingAssault_->size + 1) / 2) &&
            frame - wingAssault_->frame < 2400) {
            ready = true;
        }
        if (ready && bestObj) {
            if (!wingAssault_ || dist(bestObj->at, wingAssault_->at) >= 2.0) {
                wingAssault_ = WingAssault{bestObj->at, static_cast<int>(wing.size()), frame};
            }
        } else if (bestObj && !bestObj->undefended) {
            wingAssault_.reset();
        }

        for (const auto* u : wing) {
            if (!orders.remaining()) break;
            const SV uid = text(*u, "id"), ut = text(*u, "type");
            if (orders.busy(uid)) continue;
            const Point from = point(*u);
            const auto& uf = facts(ut);
            const int uhp = std::clamp(num(*u, "health", 100), 5, 100);
            const double localAA = point_aa_exposure(from, aa);
            const std::string ok(uid);
            auto& lock = combatTargets_[ok];
            const auto actIt = unitActions.find(uid);
            const std::vector<const Value*> empty;
            const auto& available = actIt == unitActions.end() ? empty : actIt->second;

            // Retreat badly damaged flyers out of AA unless lastStand.
            const bool retreat = !lastStand && localAA > 0.0 && uhp <= (ut == "ZEP" ? 30 : 45);
            if (retreat && dist(from, home) > 6.0) {
                const auto lastIt = airRecent_.find(ok);
                if (lastIt == airRecent_.end() || frame - lastIt->second >= 32) {
                    const Value* back = nullptr;
                    double bestGain = 0.5;
                    for (const auto* a : available) {
                        if (text(*a, "kind") != "move") continue;
                        const Point ap = point(*a);
                        const double gain = dist(from, home) - dist(ap, home)
                            - 0.04 * (point_aa_exposure(ap, aa) - localAA);
                        if (gain > bestGain) { bestGain = gain; back = a; }
                    }
                    if (back && orders.offer(*back)) { airRecent_[ok] = frame; continue; }
                }
                continue;
            }

            // Attack best reachable target if ready or defending home.
            const Value* bestShot = nullptr;
            double shotScore = -1e9;
            for (const auto* a : available) {
                if (text(*a, "kind") != "attack") continue;
                const auto eIt = enemyMap.find(text(*a, "target"));
                if (eIt == enemyMap.end()) continue;
                const auto& e = *eIt->second;
                const SV et = text(e, "type"), ecat = text(e, "category");
                const int eff = effect(uf, et, ecat);
                if (eff <= 0) continue;
                const Point ep = point(e);
                const bool nearHome = dist(ep, home) <= 24.0;
                if (!ready && !nearHome && !crisis) continue;
                const double d = dist(from, ep);
                if (d > std::max(1.5, uf.range) + (ecat == "building" ? 3.5 : 2.5)) continue;
                double s = 110.0 + eff * 10.0 + (ecat == "building" ? kill_value(et) * 0.6 : facts(et).cost / 100.0)
                    + (nearHome ? 25.0 : 0.0) + (bestObj && dist(ep, bestObj->at) <= 6.0 ? 20.0 : 0.0)
                    + (100 - num(e, "health", 100)) * 0.15 - d * 0.6 + (lock.matches(e) ? 27.0 : 0.0);
                if (s > shotScore) { shotScore = s; bestShot = a; }
            }
            if (bestShot) {
                const auto lastIt = airRecent_.find(ok);
                if (lastIt == airRecent_.end() || frame - lastIt->second >= 145) {
                    if (orders.offer(*bestShot)) {
                        airRecent_[ok] = frame;
                        lock.remember(*enemyMap.at(text(*bestShot, "target")));
                        continue;
                    }
                } else {
                    continue;
                }
            }

            const auto lastIt = airRecent_.find(ok);
            if (lastIt != airRecent_.end() && frame - lastIt->second < 110) continue;
            const Point goal = !bestObj ? field.sweep(from, Travel::Air, uid).value_or(from) :
                (ready || crisis) ? bestObj->at : stageCenter;
            if (goal == from || (!ready && bestObj && dist(from, goal) <= 6.0)) continue;

            const Value* bestMove = nullptr;
            double moveScore = 0.8;
            const double startD = dist(from, goal);
            for (const auto* a : available) {
                const SV k = text(*a, "kind");
                if (k != "move" && (k != "attack_move" || !ready)) continue;
                const Point ap = point(*a);
                const double gain = startD - dist(ap, goal)
                    - (ready ? 0.0 : 0.05 * point_aa_exposure(ap, aa))
                    + (k == "attack_move" ? 0.2 : 0.0);
                if (gain > moveScore) { moveScore = gain; bestMove = a; }
            }
            const Point dest = ready ? field.detour(from, goal, Travel::Air)
                                     : field.safe_destination(from, goal, Travel::Air, 0, 20);
            const Point wp = field.waypoint(from, dest, Travel::Air);
            if (orders.march(ready, *u, dest) ||
                (bestMove && orders.offer(*bestMove)) ||
                (wp != from && orders.request("move", *u, wp))) airRecent_[ok] = frame;
        }
    }
};

} // namespace themelios

#endif
