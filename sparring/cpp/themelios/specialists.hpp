#ifndef RA_THEMELIOS_SPECIALISTS_HPP
#define RA_THEMELIOS_SPECIALISTS_HPP

#include "aerospace.hpp"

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
namespace spec_detail {
using namespace ra_sparring;

inline double dist(Point a, Point b) {
    return std::sqrt(static_cast<double>(dist2(a, b)));
}

inline int cell_key(Point p) { return p.y * 512 + p.x; }

inline bool saboteur(SV t) {
    return is_engineer(t) || one_of(t, {"SPY", "GHOST", "TANY", "SEAL"});
}

inline bool is_key_asset(SV t) {
    if (one_of(t, {"CAOILD", "CAAIRP"})) return true;
    const auto& bi = building_facts(t);
    return one_of(bi.kind, {"conyard", "production", "refinery", "radar", "tech", "power", "dock"});
}

struct GuardZone {
    Point at{};
    double r2 = 0.0;
    bool antiInf = false;
    bool antiArmor = false;
    bool antiAir = false;
};

inline std::vector<GuardZone> build_guards(const Value& view) {
    std::vector<GuardZone> guards;
    for (const auto& e : view["enemies"].array()) {
        const SV t = text(e, "type"), cat = text(e, "category");
        const auto& f = cat == "building" ? building_facts(t) : facts(t);
        if (f.role == "miner" || f.role == "agent" || f.role == "spy" || f.role == "mcv") continue;
        double range = 0.0;
        bool antiArm = false, antiInf = false, antiAir = f.vs[3] > 0;
        if (cat == "building") {
            if (f.kind != "defense") continue;
            range = f.range > 0.0 ? f.range : 6.0;
            antiArm = f.vs[1] >= 2;
            antiInf = f.vs[0] > 0 || antiArm;
        } else if (f.vs[0] > 0 || f.vs[1] > 0 || f.vs[3] > 0) {
            range = std::max(2.0, f.range > 0.0 ? f.range : 4.0);
            antiArm = f.vs[1] >= 2;
            antiInf = f.vs[0] > 0 || antiArm;
        } else if (f.crusher) {
            range = 0.5;
            antiInf = true;
        } else if (cat == "vehicle" || cat == "infantry") {
            range = 4.0;
            antiArm = cat == "vehicle";
            antiInf = true;
        }
        if (range > 0.0) {
            const double r = range + 1.0;
            guards.push_back({point(e), r * r, antiInf, antiArm, antiAir});
        }
    }
    return guards;
}

enum class ExposureMode { Foot, Armor, Air };

inline bool segment_exposed(Point a, Point b, ExposureMode mode, const std::vector<GuardZone>& guards) {
    const double dx = static_cast<double>(b.x - a.x);
    const double dy = static_cast<double>(b.y - a.y);
    const double den = std::max(1.0, dx * dx + dy * dy);
    for (const auto& g : guards) {
        const bool relevant = (mode == ExposureMode::Foot && g.antiInf) ||
            (mode == ExposureMode::Armor && g.antiArmor) ||
            (mode == ExposureMode::Air && g.antiAir);
        if (!relevant) continue;
        const double t = std::clamp(((g.at.x - a.x) * dx + (g.at.y - a.y) * dy) / den, 0.0, 1.0);
        const double px = a.x + t * dx, py = a.y + t * dy;
        const double rx = g.at.x - px, ry = g.at.y - py;
        if (rx * rx + ry * ry < g.r2) return true;
    }
    return false;
}

inline int capture_prize_value(SV type) {
    if (const int sv = site_value(type); sv > 0) return sv;
    const auto& bi = building_facts(type);
    if (const int cv = capture_value(bi.kind); cv > 0) return cv;
    return bi.kind == "defense" ? 10 : 18;
}

inline std::uint64_t unit_origin_key(SV type, Point at) {
    return (static_cast<std::uint64_t>(std::hash<SV>{}(type)) << 18) |
           static_cast<unsigned>(cell_key(at));
}

inline const Value* best_offered_move(const std::vector<const Value*>& actList, Point from, Point goal,
                                      bool urgent, const std::unordered_map<int, int>* visits = nullptr,
                                      int frame = 0) {
    const double startD = dist(from, goal);
    const Value* best = nullptr;
    double high = -1e9;
    for (const auto* a : actList) {
        if (text(*a, "kind") != "move" || !text(*a, "target").empty() ||
            !(*a)["x"].is_number() || !(*a)["y"].is_number()) continue;
        const Point ap = point(*a);
        if (ap == from) continue;
        const double d = dist(ap, goal);
        const double gain = startD - d;
        if (!(gain > 0.5 || (urgent && gain > -0.5))) continue;
        double score = urgent ? gain : -d;
        if (visits) {
            if (const auto it = visits->find(cell_key(ap)); it != visits->end() && frame - it->second < 180) {
                score -= 3.0;
            }
        }
        if (score > high) { high = score; best = a; }
    }
    return best;
}

} // namespace spec_detail

class Specialists {
    using Value = ra_arena::Value;
    using Orders = ra_sparring::Orders;
    using Point = ra_sparring::Point;
    using SV = ra_sparring::SV;
    using Waterways = ra_sparring::Waterways;

    struct TransportWatch {
        int seenFrame = 0;
        Point at{};
        std::optional<Point> ingress;
        std::string anchorId;
    };

    struct LiftMission {
        enum class Phase { Pickup, Drive, Drop, Capture, Return };
        Phase phase = Phase::Pickup;
        std::string engId;
        std::string carId;
        Point goal{};
        std::string goalType;
        int since = 0;
        int boardSent = -10000;
        int captureSent = -10000;
        bool boarded = false;
        std::string patientId;
        std::unordered_set<std::string> onFootBeforeDrop;
    };

    struct GunnerJob {
        std::string carId;
        std::string manId;
        int mode = 0;
        int startFrame = 0;
        int sentFrame = -10000;
        int lastPrizeFrame = -10000;
        bool loaded = false;
    };

    struct GarrisonTrack {
        std::string postId;
        int postCell = 0;
        int sentFrame = 0;
    };

    int lastFrame_ = -1000000;

    // Backdoor state
    std::unordered_map<std::string, TransportWatch> watch_;

    // Engineer / Lift state
    std::optional<LiftMission> lift_;
    int liftAfter_ = -10000;
    std::unordered_map<std::string, int> unitBorn_;
    std::unordered_map<std::string, int> engSent_;
    std::unordered_map<std::string, int> engCaptureSite_;
    std::unordered_map<std::string, Point> engLastPos_;
    std::unordered_map<int, int> skipCaptureSite_; // target cell -> until frame
    std::unordered_map<int, int> unitVisits_;

    // Gunner / Repair IFV state
    std::optional<GunnerJob> gunner_;
    int gunRetry_ = -10000;
    std::unordered_map<std::string, int> carSent_;
    std::unordered_map<std::string, std::string> carTarget_;

    // Garrison state
    std::unordered_map<int, int> neutralGarrisonOcc_;     // post cell -> confirmed own count
    std::unordered_map<int, int> garrisonCooldown_;       // post cell -> until frame
    std::unordered_map<std::string, GarrisonTrack> garrisonInFlight_;
    std::unordered_map<std::string, int> garrisonUnitSent_;

    // Miner cashout state
    std::unordered_set<int> knownOre_;
    std::unordered_map<std::string, int> cashoutDwell_;
    std::string cashoutMinerId_;
    std::string cashoutRefId_;
    int cashoutSent_ = -10000;
    int cashoutIncomeSnap_ = 0;

    void reset_if_new_match(int frame) {
        if (frame < lastFrame_) *this = Specialists{};
        lastFrame_ = frame;
    }

public:
    std::optional<ra_sparring::GunnerFacts> gunner_override(SV unitId) const {
        if (!gunner_ || !gunner_->loaded || gunner_->carId != unitId) return std::nullopt;
        const auto& gf = ra_sparring::gunner_facts(gunner_->mode);
        if (gf.blast || gf.range <= 0.0) return std::nullopt;
        return gf;
    }

    void fill_hints(const Value& view, Point home, const Waterways& water,
                    const std::unordered_map<int, KnownSite>& sites, MacroHints& hints) {
        using namespace spec_detail;
        const int frame = num(view, "frame", num(view, "tick"));
        reset_if_new_match(frame);

        // Garrison rifle synergy
        int garrisonOpen = 0, freeGarrisonInf = 0;
        const auto& buildings = view["buildings"].array();
        const auto& neutrals = view["neutralBuildings"].array();
        for (const auto& b : buildings) {
            const int cap = num(b, "capacity");
            if (cap <= 0 || num(b, "health", 100) < 40) continue;
            const int occ = num(b, "occupants");
            if (occ < cap && dist(point(b), home) <= 38.0) {
                garrisonOpen += std::min(cap, 4) - std::min(occ, std::min(cap, 4));
            }
        }
        for (const auto& n : neutrals) {
            const int cap = num(n, "capacity");
            if (cap <= 0 || num(n, "health", 100) < 40) continue;
            const int occ = neutralGarrisonOcc_[cell_key(point(n))];
            if (occ < cap && dist(point(n), home) <= 38.0) {
                garrisonOpen += std::min(cap, 4) - std::min(occ, std::min(cap, 4));
            }
        }
        for (const auto& u : view["units"].array()) {
            if (has_cap(u, "garrison")) ++freeGarrisonInf;
        }
        if (garrisonOpen > freeGarrisonInf) hints.garrisonNeed = std::min(4, garrisonOpen - freeGarrisonInf);

        // Transport / ferry synergy for engineer lift
        bool hasTransport = false;
        int engineers = 0;
        for (const auto& u : view["units"].array()) {
            const SV t = text(u, "type");
            if (transport_facts(t).seats > 0) hasTransport = true;
            if (is_engineer(t)) ++engineers;
        }
        for (const auto& q : view["production"].array()) {
            if (transport_facts(text(q, "type")).seats > 0) hasTransport = true;
        }

        const auto guards = build_guards(view);
        if (!hasTransport) {
            for (const auto& a : view["actions"].array()) {
                if (text(a, "kind") != "produce") continue;
                const SV t = text(a, "type");
                if (transport_facts(t).buy <= 0) continue;
                for (const auto& n : neutrals) {
                    if (!one_of(text(n, "type"), {"CAOILD", "CAAIRP"})) continue;
                    const Point np = point(n);
                    if (dist(home, np) > 20.0 && !segment_exposed(np, np, ExposureMode::Armor, guards)) {
                        hints.wantTransport = t;
                        break;
                    }
                }
                if (!hints.wantTransport.empty()) break;
            }
        }

        const int launch = water.launch_region(home);
        if (engineers < 2) {
            for (const auto& n : neutrals) {
                if (!one_of(text(n, "type"), {"CAOILD", "CAAIRP"})) continue;
                const Point np = point(n);
                const bool waterReach = launch >= 0 && water.reaches(launch, np, 10);
                if ((dist(home, np) <= 38.0 || waterReach) && !segment_exposed(home, np, ExposureMode::Foot, guards)) {
                    hints.wantLiftEngineer = true;
                    break;
                }
            }
            if (!hints.wantLiftEngineer) {
                for (const auto& [_, s] : sites) {
                    if (building_facts(s.type).kind == "production" && dist(home, s.at) < 38.0 &&
                        !segment_exposed(home, s.at, ExposureMode::Foot, guards)) {
                        hints.wantLiftEngineer = true;
                        break;
                    }
                }
            }
        }
    }

    // Runs backdoor defense, engineer lift/capture/repair, repair IFV, and gunner IFV.
    void execute_urgent(const Value& view, Orders& orders, Point home, const Waterways& water,
                        const std::unordered_map<int, KnownSite>& sites,
                        std::unordered_map<SV, std::size_t>& ownIndex,
                        std::vector<bool>& stationed, bool crisis, bool lastStand) {
        using namespace spec_detail;
        const int frame = num(view, "frame", num(view, "tick"));
        reset_if_new_match(frame);

        // Update ore cells for miner cashout dwell tracking & visible terrain set.
        std::unordered_set<int> visibleTerrain;
        for (const auto& t : view["terrain"].array()) {
            const int k = cell_key(point(t));
            visibleTerrain.insert(k);
            if (num(t, "kind") == 5) knownOre_.insert(k);
            else knownOre_.erase(k);
        }
        for (const auto& a : view["actions"].array()) {
            if (text(a, "kind") == "harvest" && a["x"].is_number() && a["y"].is_number()) {
                knownOre_.insert(cell_key(point(a)));
            }
        }

        const auto& units = view["units"].array();
        const auto& buildings = view["buildings"].array();
        const auto& enemies = view["enemies"].array();
        const auto& neutrals = view["neutralBuildings"].array();
        const auto& actions = view["actions"].array();

        std::unordered_map<SV, const Value*> ownMap, enemyMap, neutralMap, bldgMap;
        for (const auto& u : units) {
            const SV id = text(u, "id");
            ownMap.emplace(id, &u);
            unitBorn_.try_emplace(std::string(id), frame);
        }
        for (const auto& b : buildings) bldgMap.emplace(text(b, "id"), &b);
        for (const auto& e : enemies) enemyMap.emplace(text(e, "id"), &e);
        for (const auto& n : neutrals) neutralMap.emplace(text(n, "id"), &n);

        // Prune dead units from bookkeeping.
        std::erase_if(unitBorn_, [&](const auto& kv) { return !ownMap.contains(kv.first); });
        std::erase_if(engSent_, [&](const auto& kv) { return !ownMap.contains(kv.first); });
        std::erase_if(engCaptureSite_, [&](const auto& kv) { return !ownMap.contains(kv.first); });
        std::erase_if(carSent_, [&](const auto& kv) { return !ownMap.contains(kv.first); });
        std::erase_if(carTarget_, [&](const auto& kv) { return !ownMap.contains(kv.first); });
        std::erase_if(skipCaptureSite_, [&](const auto& kv) { return frame >= kv.second; });
        std::erase_if(garrisonCooldown_, [&](const auto& kv) { return frame >= kv.second; });
        std::erase_if(unitVisits_, [&](const auto& kv) { return frame - kv.second > 300; });

        std::unordered_map<SV, std::vector<const Value*>> unitActions;
        std::unordered_map<SV, const Value*> unloadOffer, repairVehicleOffer, sellOffer;
        for (const auto& a : actions) {
            const SV k = text(a, "kind"), uid = text(a, "unit");
            if (uid.empty()) continue;
            unitActions[uid].push_back(&a);
            if (k == "unload") unloadOffer[uid] = &a;
            if (k == "sell") sellOffer[uid] = &a;
        }

        const auto guards = build_guards(view);

        // 1. Backdoor Watch (transport interdiction + saboteur intercept + doorstep emergency sell)
        run_backdoor_watch(view, orders, units, buildings, enemies, ownIndex, stationed,
                           unitActions, sellOffer, frame);

        // 2. Engineer Lift + Walking Engineer Safety/Capture/Repair + Repair IFV
        if (orders.remaining()) {
            run_engineer_lift_and_repair(view, orders, home, water, visibleTerrain, sites, units,
                                         buildings, enemies, neutrals, ownMap, enemyMap, neutralMap,
                                         ownIndex, stationed, unitActions, unloadOffer, guards,
                                         frame, crisis, lastStand);
        }

        // 3. Gunners (combat IFV pairing + blast IFV + profile override)
        if (orders.remaining()) {
            run_gunners(view, orders, home, units, enemies, ownMap, enemyMap, ownIndex, stationed,
                        unitActions, unloadOffer, frame);
        }

        for (const auto& u : units) {
            engLastPos_[std::string(text(u, "id"))] = point(u);
        }
        std::erase_if(engLastPos_, [&](const auto& kv) { return !ownMap.contains(kv.first); });
    }

    // Runs garrison and conservative manual miner cash-out after combat fire.
    void execute_support(const Value& view, Orders& orders, Point home,
                         const std::unordered_map<int, KnownSite>& sites,
                         const std::unordered_map<SV, std::size_t>& ownIndex,
                         const std::vector<bool>& stationed, bool crisis, bool lastStand) {
        using namespace spec_detail;
        if (!orders.remaining()) return;
        const int frame = num(view, "frame", num(view, "tick"));
        reset_if_new_match(frame);

        if (!lastStand) {
            run_garrison(view, orders, home, sites, ownIndex, stationed, frame, crisis);
        }
        if (orders.remaining() && !lastStand) {
            run_miner_cashout(view, orders, frame);
        }
    }

private:
    void mark_stationed(SV id, const std::unordered_map<SV, std::size_t>& ownIndex,
                        std::vector<bool>& stationed) {
        if (const auto it = ownIndex.find(id); it != ownIndex.end()) stationed[it->second] = true;
    }

    bool is_reserved_by_lift_or_gunner(SV id) const {
        if (lift_ && (lift_->carId == id || lift_->engId == id)) return true;
        if (gunner_ && (gunner_->carId == id || gunner_->manId == id)) return true;
        return false;
    }

    void run_backdoor_watch(const Value& view, Orders& orders,
                            const std::vector<Value>& units, const std::vector<Value>& buildings,
                            const std::vector<Value>& enemies,
                            const std::unordered_map<SV, std::size_t>& ownIndex,
                            std::vector<bool>& stationed,
                            const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
                            const std::unordered_map<SV, const Value*>& sellOffer, int frame) {
        using namespace spec_detail;
        std::vector<const Value*> keyAssets;
        for (const auto& b : buildings) {
            if (is_key_asset(text(b, "type"))) keyAssets.push_back(&b);
        }
        if (keyAssets.empty()) return;

        auto nearest_asset = [&](Point p) -> std::pair<const Value*, double> {
            const Value* best = nullptr;
            double bd = 1e9;
            for (const auto* b : keyAssets) {
                const double d = dist(p, point(*b));
                if (d < bd) { bd = d; best = b; }
            }
            return {best, bd};
        };

        // Layer 1: enemy transports closing on key buildings
        const Value* threatTransport = nullptr;
        double bestTransDist = 1e9;
        Point ingress{};
        Point anchorPos{};
        for (const auto& e : enemies) {
            const SV t = text(e, "type");
            if (transport_facts(t).seats <= 0 || text(e, "category") == "building") continue;
            const Point ep = point(e);
            const auto [asset, d] = nearest_asset(ep);
            if (!asset || d > 24.0) continue;
            const std::string eid(text(e, "id"));
            auto& w = watch_[eid];
            w.seenFrame = frame;
            w.at = ep;
            if (!w.ingress) {
                const Point ap = point(*asset);
                const double dx = static_cast<double>(ep.x - ap.x);
                const double dy = static_cast<double>(ep.y - ap.y);
                const double len = std::max(1.0, std::sqrt(dx * dx + dy * dy));
                w.ingress = Point{
                    std::clamp(static_cast<int>(std::lround(ap.x + dx * 5.0 / len)), 0, 511),
                    std::clamp(static_cast<int>(std::lround(ap.y + dy * 5.0 / len)), 0, 511)};
                w.anchorId = std::string(text(*asset, "id"));
            }
            if (d < bestTransDist) {
                bestTransDist = d;
                threatTransport = &e;
                ingress = *w.ingress;
                anchorPos = point(*asset);
            }
        }
        std::erase_if(watch_, [&](const auto& kv) { return frame - kv.second.seenFrame > 600; });

        if (threatTransport && orders.remaining()) {
            const SV tid = text(*threatTransport, "id"), tt = text(*threatTransport, "type"),
                     tcat = text(*threatTransport, "category");
            const Point tp = point(*threatTransport);
            struct ShotBid { const Value* unit; const Value* action; double rank; };
            std::vector<ShotBid> shots;
            for (const auto& u : units) {
                const SV uid = text(u, "id"), ut = text(u, "type");
                const auto& uf = facts(ut);
                if (orders.busy(uid) || uf.role == "miner" || uf.role == "mcv" ||
                    is_engineer(ut) || text(u, "mode") == "repair" ||
                    aero_detail::is_pad_plane(ut) || naval_unit(u) ||
                    is_reserved_by_lift_or_gunner(uid)) continue;
                const int eff = effect(uf, tt, tcat);
                if (eff <= 0) continue;
                if (const auto it = unitActions.find(uid); it != unitActions.end()) {
                    for (const auto* a : it->second) {
                        if (text(*a, "kind") == "attack" && text(*a, "target") == tid) {
                            shots.push_back({&u, a, eff * 120.0 - dist(point(u), tp)});
                            break;
                        }
                    }
                }
            }
            std::stable_sort(shots.begin(), shots.end(), [](const ShotBid& a, const ShotBid& b) {
                return a.rank > b.rank;
            });
            for (std::size_t i = 0; i < shots.size() && i < 4 && orders.remaining(); ++i) {
                if (orders.offer(*shots[i].action)) {
                    mark_stationed(text(*shots[i].unit, "id"), ownIndex, stationed);
                }
            }
            // Send 1 fast/AA picket to the pinned entrance point.
            if (orders.remaining()) {
                const Value* picket = nullptr;
                const Value* picketMove = nullptr;
                double picketScore = -1e9;
                for (const auto& u : units) {
                    const SV uid = text(u, "id"), ut = text(u, "type");
                    const auto& uf = facts(ut);
                    if (orders.busy(uid) || is_engineer(ut) || text(u, "mode") == "repair" ||
                        is_reserved_by_lift_or_gunner(uid)) continue;
                    const auto itIdx = ownIndex.find(uid);
                    if (itIdx != ownIndex.end() && stationed[itIdx->second]) continue;
                    if (!(uf.role == "aa" || (uf.speed == "fast" && (uf.role == "flanker" || uf.role == "brawler"))))
                        continue;
                    if (dist(point(u), anchorPos) > 26.0 || dist(point(u), ingress) <= 3.0) continue;
                    const auto actIt = unitActions.find(uid);
                    if (actIt == unitActions.end()) continue;
                    if (const auto* mv = best_offered_move(actIt->second, point(u), ingress, false)) {
                        const double sc = uf.vs[3] * 30.0 - dist(point(u), ingress);
                        if (sc > picketScore) { picketScore = sc; picket = &u; picketMove = mv; }
                    }
                }
                if (picket && picketMove && orders.offer(*picketMove)) {
                    mark_stationed(text(*picket, "id"), ownIndex, stationed);
                }
            }
        }

        // Layer 2: saboteur / engineer intercept near key buildings
        struct SabThreat { const Value* enemy; const Value* asset; double d; };
        std::vector<SabThreat> sabThreats;
        for (const auto& e : enemies) {
            if (!saboteur(text(e, "type"))) continue;
            const auto [asset, d] = nearest_asset(point(e));
            if (asset && d <= 14.0) sabThreats.push_back({&e, asset, d});
        }
        std::stable_sort(sabThreats.begin(), sabThreats.end(), [](const SabThreat& a, const SabThreat& b) {
            return a.d < b.d;
        });

        for (const auto& t : sabThreats) {
            if (!orders.remaining()) break;
            const SV eid = text(*t.enemy, "id"), et = text(*t.enemy, "type"), ecat = text(*t.enemy, "category");
            const Point ep = point(*t.enemy);

            struct ShotBid { const Value* unit; const Value* action; double rank; };
            struct MoveBid { const Value* unit; const Value* action; double d; };
            std::vector<ShotBid> shots;
            std::vector<MoveBid> movers;

            for (const auto& u : units) {
                const SV uid = text(u, "id"), ut = text(u, "type");
                const auto& uf = facts(ut);
                if (orders.busy(uid) || uf.role == "miner" || uf.role == "mcv" ||
                    is_engineer(ut) || text(u, "mode") == "repair" ||
                    aero_detail::is_pad_plane(ut) || naval_unit(u) ||
                    is_reserved_by_lift_or_gunner(uid)) continue;
                const auto itIdx = ownIndex.find(uid);
                if (itIdx != ownIndex.end() && stationed[itIdx->second]) continue;

                const double d = dist(point(u), ep);
                const auto actIt = unitActions.find(uid);
                if (actIt == unitActions.end()) continue;

                const Value* shot = nullptr;
                for (const auto* a : actIt->second) {
                    if (text(*a, "kind") == "attack" && text(*a, "target") == eid) { shot = a; break; }
                }
                const double interceptReach = (is_engineer(et) && (uf.role == "flanker" || uf.infantry)) ? 13.0
                    : (uf.range > 0.0 ? uf.range : 4.0) + 2.5;
                if (shot && d <= interceptReach && effect(uf, et, ecat) > 0) {
                    const double rank = 200.0 - d + (uf.role == "flanker" ? 26.0 : uf.infantry ? 8.0 : 0.0);
                    shots.push_back({&u, shot, rank});
                } else if (d <= 14.0 && (uf.role == "flanker" || uf.infantry)) {
                    if (const auto* mv = best_offered_move(actIt->second, point(u), ep, true)) {
                        movers.push_back({&u, mv, d});
                    }
                }
            }

            if (is_engineer(et) && t.d <= 2.2 && shots.empty() && buildings.size() > 1 &&
                building_facts(text(*t.asset, "type")).kind != "conyard") {
                const SV aid = text(*t.asset, "id");
                if (!orders.busy(aid)) {
                    if (const auto sIt = sellOffer.find(aid); sIt != sellOffer.end()) {
                        orders.offer(*sIt->second);
                    }
                }
            }

            if (!shots.empty()) {
                std::stable_sort(shots.begin(), shots.end(), [](const ShotBid& a, const ShotBid& b) {
                    return a.rank > b.rank;
                });
                for (std::size_t i = 0; i < shots.size() && i < 2 && orders.remaining(); ++i) {
                    if (orders.offer(*shots[i].action)) {
                        mark_stationed(text(*shots[i].unit, "id"), ownIndex, stationed);
                    }
                }
            } else {
                std::stable_sort(movers.begin(), movers.end(), [](const MoveBid& a, const MoveBid& b) {
                    return a.d < b.d;
                });
                for (std::size_t i = 0; i < movers.size() && i < 2 && orders.remaining(); ++i) {
                    if (orders.offer(*movers[i].action)) {
                        mark_stationed(text(*movers[i].unit, "id"), ownIndex, stationed);
                    }
                }
            }
        }
    }

    void run_engineer_lift_and_repair(
        const Value& view, Orders& orders, Point home, const Waterways& water,
        const std::unordered_set<int>& visibleTerrain,
        const std::unordered_map<int, KnownSite>& sites,
        const std::vector<Value>& units, const std::vector<Value>& buildings,
        const std::vector<Value>& enemies, const std::vector<Value>& neutrals,
        const std::unordered_map<SV, const Value*>& ownMap,
        const std::unordered_map<SV, const Value*>& enemyMap,
        const std::unordered_map<SV, const Value*>& neutralMap,
        const std::unordered_map<SV, std::size_t>& ownIndex,
        std::vector<bool>& stationed,
        const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
        const std::unordered_map<SV, const Value*>& unloadOffer,
        const std::vector<spec_detail::GuardZone>& guards,
        int frame, bool crisis, bool lastStand) {
        using namespace spec_detail;
        (void)buildings;

        struct LiftTarget {
            std::string id;
            std::string type;
            Point at{};
            int cell = 0;
            bool hasOffer = false;
            bool isEnemy = false;
            bool isProd = false;
            int val = 18;
        };
        std::unordered_map<int, LiftTarget> targets;
        auto add_target = [&](SV id, SV type, Point p, bool hasOffer, bool isEnemy) {
            const auto& bi = building_facts(type);
            const int val = capture_prize_value(type);
            if (!hasOffer && val <= 0) return;
            const int k = cell_key(p);
            const bool prod = one_of(bi.kind, {"conyard", "production"});
            auto it = targets.find(k);
            if (it == targets.end()) {
                targets.emplace(k, LiftTarget{std::string(id), std::string(type), p, k, hasOffer, isEnemy, prod, val});
            } else {
                if (!id.empty()) it->second.id = std::string(id);
                it->second.hasOffer |= hasOffer;
            }
        };

        for (const auto& n : neutrals) {
            add_target(text(n, "id"), text(n, "type"), point(n), false, false);
        }
        for (const auto& e : enemies) {
            if (text(e, "category") == "building") add_target(text(e, "id"), text(e, "type"), point(e), false, true);
        }
        for (const auto& [k, s] : sites) {
            if (targets.contains(k)) continue;
            const auto& bi = building_facts(s.type);
            if (one_of(bi.kind, {"conyard", "production"}) && frame - s.seen < 920) {
                add_target("", s.type, s.at, false, true);
            }
        }
        for (const auto& u : units) {
            if (!is_engineer(text(u, "type"))) continue;
            const auto actIt = unitActions.find(text(u, "id"));
            if (actIt == unitActions.end()) continue;
            for (const auto* a : actIt->second) {
                if (text(*a, "kind") != "capture") continue;
                const SV tid = text(*a, "target");
                if (const auto it = neutralMap.find(tid); it != neutralMap.end()) {
                    add_target(tid, text(*it->second, "type"), point(*it->second), true, false);
                } else if (const auto it = enemyMap.find(tid); it != enemyMap.end()) {
                    add_target(tid, text(*it->second, "type"), point(*it->second), true, true);
                }
            }
        }

        // Count air threat to avoid pulling the sole AA IFV into transport duty.
        int enemyAir = 0;
        for (const auto& e : enemies) {
            if (target_class(text(e, "type"), text(e, "category")) == Target::Air) ++enemyAir;
        }
        std::unordered_map<SV, int> typeCounts;
        int repairCount = 0;
        for (const auto& u : units) {
            ++typeCounts[text(u, "type")];
            if (text(u, "mode") == "repair") ++repairCount;
        }

        auto find_offer = [&](SV uid, SV kind, SV target) -> const Value* {
            const auto it = unitActions.find(uid);
            if (it == unitActions.end()) return nullptr;
            for (const auto* a : it->second) {
                if (text(*a, "kind") == kind && (target.empty() || text(*a, "target") == target)) return a;
            }
            return nullptr;
        };

        auto pick_target_for = [&](Point from, SV engId, bool walking) -> const LiftTarget* {
            std::vector<std::pair<double, const LiftTarget*>> cands;
            for (const auto& [cell, t] : targets) {
                if (const auto skIt = skipCaptureSite_.find(cell); skIt != skipCaptureSite_.end() && frame < skIt->second) {
                    continue;
                }
                if (walking && !t.id.empty() && !engId.empty() && !find_offer(engId, "capture", t.id)) {
                    const auto csIt = engCaptureSite_.find(std::string(engId));
                    if (csIt == engCaptureSite_.end() || csIt->second != cell) continue;
                }
                const double d = dist(from, t.at);
                double score = static_cast<double>(t.val) - 0.7 * d;
                if (!t.isEnemy && one_of(t.type, {"CAOILD", "CAAIRP"})) score += 12.0;
                if (t.isEnemy && one_of(t.type, {"CAOILD", "CAAIRP"})) score += 14.0;
                if (t.isProd && frame < 3600 && d < 38.0) score += 22.0;
                if (walking && d < 15.0) score += 1.4 * (15.0 - d);
                if (!engId.empty()) {
                    if (const auto csIt = engCaptureSite_.find(std::string(engId));
                        csIt != engCaptureSite_.end() && csIt->second == cell) {
                        score += 12.0 + (d < 13.0 ? 18.0 : 0.0);
                    }
                }
                cands.push_back({score, &t});
            }
            std::stable_sort(cands.begin(), cands.end(), [](const auto& a, const auto& b) {
                if (a.first != b.first) return a.first > b.first;
                return a.second->cell < b.second->cell;
            });
            const std::size_t limit = frame < 3600 ? 20 : 8;
            for (std::size_t i = 0; i < cands.size() && i < limit; ++i) {
                const auto* t = cands[i].second;
                if (!segment_exposed(walking ? from : t->at, t->at, ExposureMode::Foot, guards)) return t;
            }
            return nullptr;
        };

        auto segment_crosses_water = [&](Point a, Point b) -> bool {
            for (int step = 1; step <= 4; ++step) {
                const Point p{a.x + (b.x - a.x) * step / 5, a.y + (b.y - a.y) * step / 5};
                if (water.region(p) >= 0) return true;
            }
            return false;
        };

        // Form a new transport lift mission before executing so board fires on the same tick.
        if (!lift_ && frame >= liftAfter_ && !crisis && !lastStand) {
            const Value* bestCar = nullptr;
            const Value* bestEng = nullptr;
            const LiftTarget* bestGoal = nullptr;
            double bestBenefit = 0.0;

            for (const auto& u : units) {
                const SV uid = text(u, "id");
                if (!is_engineer(text(u, "type")) || orders.busy(uid)) continue;
                const LiftTarget* goal = pick_target_for(point(u), uid, false);
                if (!goal) continue;
                const double walk = dist(point(u), goal->at);
                const bool footDanger = segment_exposed(point(u), goal->at, ExposureMode::Foot, guards);
                const bool waterCrossing = segment_crosses_water(point(u), goal->at);

                for (const auto& v : units) {
                    const SV vid = text(v, "id"), vt = text(v, "type");
                    const auto& cap = transport_facts(vt);
                    if (cap.seats <= 0 || orders.busy(vid) || text(v, "mode") == "repair" ||
                        unloadOffer.contains(vid) || (gunner_ && gunner_->carId == vid)) continue;
                    const bool keepAA = enemyAir > 0 && facts(vt).role == "aa" && typeCounts[vt] < 2;
                    if (keepAA) continue;
                    const bool hasBoard = find_offer(uid, "board", vid) != nullptr;
                    if (!hasBoard && dist(point(u), point(v)) >= 12.0) continue;
                    if (segment_exposed(point(u), point(v), ExposureMode::Foot, guards)) continue;

                    const bool amphibious = cap.flies || one_of(vt, {"LCRF", "SAPC", "YHVR"});
                    const double liftTime = dist(point(u), point(v)) + cap.travel * dist(point(v), goal->at) + 6.0;
                    double benefit = walk - liftTime + (footDanger ? 14.0 : 0.0)
                        + (waterCrossing && amphibious ? 22.0 : 0.0);
                    if (hasBoard && walk > 8.0) benefit += 4.0;
                    if (segment_exposed(point(v), goal->at, cap.flies ? ExposureMode::Air : ExposureMode::Armor, guards)) {
                        benefit -= 80.0;
                    }
                    if (benefit > bestBenefit && walk > 5.0) {
                        bestBenefit = benefit;
                        bestCar = &v;
                        bestEng = &u;
                        bestGoal = goal;
                    }
                }
            }

            if (bestCar && bestEng && bestGoal) {
                lift_ = LiftMission{LiftMission::Phase::Pickup, std::string(text(*bestEng, "id")),
                                    std::string(text(*bestCar, "id")), bestGoal->at, bestGoal->type, frame};
            } else {
                // Reuse an already-loaded repair IFV for a quick safe drop if not needed for repairs.
                for (const auto& v : units) {
                    const SV vid = text(v, "id");
                    if (text(v, "mode") != "repair" || orders.busy(vid) || (gunner_ && gunner_->carId == vid)) continue;
                    if (find_offer(vid, "repair_vehicle", "")) continue;
                    if (const LiftTarget* e = pick_target_for(point(v), "", false)) {
                        if (dist(point(v), e->at) < 24.0 &&
                            !segment_exposed(point(v), e->at, ExposureMode::Armor, guards)) {
                            lift_ = LiftMission{LiftMission::Phase::Drive, "", std::string(vid), e->at, e->type, frame};
                            break;
                        }
                    }
                }
            }
        }

        // Manage active transport lift mission
        if (lift_) {
            const auto carIt = ownMap.find(lift_->carId);
            if (carIt == ownMap.end()) {
                lift_.reset();
                liftAfter_ = frame + 300;
            } else {
                const Value& car = *carIt->second;
                const auto engIt = lift_->engId.empty() ? ownMap.end() : ownMap.find(lift_->engId);
                const Value* eng = engIt != ownMap.end() ? engIt->second : nullptr;
                const int goalCell = cell_key(lift_->goal);
                auto curTargetIt = targets.find(goalCell);
                const LiftTarget* curTarget =
                    (curTargetIt != targets.end() && curTargetIt->second.type == lift_->goalType)
                    ? &curTargetIt->second : nullptr;
                const bool foggedGoal = !curTarget && !visibleTerrain.contains(goalCell);
                const bool secure = (curTarget && !segment_exposed(curTarget->at, curTarget->at, ExposureMode::Foot, guards)) ||
                    (foggedGoal && lift_->phase == LiftMission::Phase::Drive);
                const auto& carCap = transport_facts(text(car, "type"));
                const ExposureMode carMode = carCap.flies ? ExposureMode::Air : ExposureMode::Armor;

                if (lift_->phase == LiftMission::Phase::Pickup) {
                    const bool hasUnload = unloadOffer.contains(lift_->carId) || text(car, "mode") == "repair";
                    if (!eng && lift_->boarded && (hasUnload || frame - lift_->boardSent <= 180)) {
                        lift_->phase = LiftMission::Phase::Drive;
                        lift_->since = frame;
                    } else if (!eng || !secure || frame - lift_->since > 520) {
                        lift_.reset();
                        liftAfter_ = frame + 300;
                    }
                } else if (lift_->phase == LiftMission::Phase::Drive) {
                    if (!secure || segment_exposed(point(car), lift_->goal, carMode, guards) ||
                        num(car, "health", 100) < 45 || frame - lift_->since > 1200) {
                        lift_->phase = LiftMission::Phase::Return;
                    }
                } else if (lift_->phase == LiftMission::Phase::Drop) {
                    if (!eng) {
                        for (const auto& u : units) {
                            const SV uid = text(u, "id");
                            if (is_engineer(text(u, "type")) && !lift_->onFootBeforeDrop.contains(std::string(uid)) &&
                                dist(point(u), point(car)) <= 5.5) {
                                lift_->engId = std::string(uid);
                                eng = &u;
                                break;
                            }
                        }
                    }
                    if (eng) {
                        lift_->phase = LiftMission::Phase::Capture;
                        lift_->since = frame;
                    } else if (frame - lift_->since > 150) {
                        lift_->phase = LiftMission::Phase::Return;
                    }
                } else if (lift_->phase == LiftMission::Phase::Capture) {
                    if (!eng || !secure || frame - lift_->since > 220) {
                        lift_.reset();
                        liftAfter_ = frame + 320;
                    }
                }

                // Repair IFV opportunity while driving/returning
                if (lift_ && (lift_->phase == LiftMission::Phase::Drive || lift_->phase == LiftMission::Phase::Return) &&
                    text(car, "mode") == "repair") {
                    const Value* patient = nullptr;
                    double bestP = -1e9;
                    if (const auto actIt = unitActions.find(lift_->carId); actIt != unitActions.end()) {
                        for (const auto* a : actIt->second) {
                            if (text(*a, "kind") != "repair_vehicle") continue;
                            const auto pIt = ownMap.find(text(*a, "target"));
                            if (pIt == ownMap.end()) continue;
                            const Value& pv = *pIt->second;
                            const int php = num(pv, "health", 100);
                            const double pd = dist(point(car), point(pv));
                            if (php < 80 && pd < 14.0 && !segment_exposed(point(car), point(pv), ExposureMode::Armor, guards)) {
                                const double sc = patient_score(text(pv, "type"), php, pd);
                                if (sc > bestP) { bestP = sc; patient = &pv; }
                            }
                        }
                    }
                    if (patient && (lift_->phase == LiftMission::Phase::Return ||
                        (dist(point(car), lift_->goal) > 8.0 && bestP > 28.0))) {
                        lift_->patientId = std::string(text(*patient, "id"));
                    } else if (!lift_->patientId.empty() && find_offer(lift_->carId, "repair_vehicle", lift_->patientId)) {
                        const auto pIt = ownMap.find(lift_->patientId);
                        if (pIt == ownMap.end() || num(*pIt->second, "health", 100) >= 95 ||
                            dist(point(car), point(*pIt->second)) >= 15.0 ||
                            segment_exposed(point(car), point(*pIt->second), ExposureMode::Armor, guards)) {
                            lift_->patientId.clear();
                        }
                    } else {
                        lift_->patientId.clear();
                    }
                }

                // Execute lift orders
                if (lift_) {
                    if (!lift_->engId.empty()) mark_stationed(lift_->engId, ownIndex, stationed);
                    mark_stationed(lift_->carId, ownIndex, stationed);

                    if (eng && !orders.busy(lift_->engId) && orders.remaining()) {
                        const auto actIt = unitActions.find(lift_->engId);
                        if (lift_->phase == LiftMission::Phase::Pickup) {
                            const Value* act = find_offer(lift_->engId, "board", lift_->carId);
                            if (act && orders.offer(*act)) {
                                lift_->boarded = true;
                                lift_->boardSent = frame;
                            } else if (!act && dist(point(*eng), point(car)) > 3.0 && actIt != unitActions.end()) {
                                if (const Value* mv = best_offered_move(actIt->second, point(*eng), point(car), false,
                                                                        &unitVisits_, frame)) {
                                    if (orders.offer(*mv)) {
                                        engSent_[lift_->engId] = frame;
                                        unitVisits_[cell_key(point(*mv))] = frame;
                                    }
                                }
                            }
                        } else if (lift_->phase == LiftMission::Phase::Capture && dist(point(*eng), lift_->goal) <= 7.0) {
                            if (curTarget && !curTarget->id.empty() &&
                                (lift_->captureSent < 0 || frame - lift_->captureSent > 140)) {
                                if (const Value* cap = find_offer(lift_->engId, "capture", curTarget->id)) {
                                    if (orders.offer(*cap)) {
                                        lift_->captureSent = frame;
                                        engSent_[lift_->engId] = frame;
                                        engCaptureSite_[lift_->engId] = goalCell;
                                    }
                                }
                            }
                        }
                    }

                    if (!orders.busy(lift_->carId) && orders.remaining()) {
                        const auto actIt = unitActions.find(lift_->carId);
                        if (lift_->phase == LiftMission::Phase::Pickup && !lift_->boarded &&
                            eng && !find_offer(lift_->engId, "board", lift_->carId)) {
                            if (frame - unitBorn_[lift_->carId] > 150 && actIt != unitActions.end()) {
                                if (const Value* mv = best_offered_move(actIt->second, point(car), point(*eng), false,
                                                                        &unitVisits_, frame)) {
                                    if (orders.offer(*mv)) unitVisits_[cell_key(point(*mv))] = frame;
                                }
                            }
                        } else if (!lift_->patientId.empty() &&
                                   (lift_->phase == LiftMission::Phase::Drive || lift_->phase == LiftMission::Phase::Return)) {
                            if (const Value* rep = find_offer(lift_->carId, "repair_vehicle", lift_->patientId)) {
                                if (carTarget_[lift_->carId] != lift_->patientId || frame - carSent_[lift_->carId] > 100) {
                                    if (orders.offer(*rep)) {
                                        carSent_[lift_->carId] = frame;
                                        carTarget_[lift_->carId] = lift_->patientId;
                                    }
                                }
                            }
                        } else if (lift_->phase == LiftMission::Phase::Drive) {
                            const Value* unl = unloadOffer.contains(lift_->carId) ? unloadOffer.at(lift_->carId) : nullptr;
                            if (unl && curTarget && !curTarget->id.empty() &&
                                dist(point(car), lift_->goal) <= 4.5 &&
                                !segment_exposed(point(car), lift_->goal, ExposureMode::Foot, guards)) {
                                if (orders.offer(*unl)) {
                                    lift_->phase = LiftMission::Phase::Drop;
                                    lift_->since = frame;
                                    lift_->onFootBeforeDrop.clear();
                                    for (const auto& u : units) lift_->onFootBeforeDrop.insert(std::string(text(u, "id")));
                                }
                            } else if (actIt != unitActions.end() && frame - carSent_[lift_->carId] >= 48) {
                                if (const Value* mv = best_offered_move(actIt->second, point(car), lift_->goal, false,
                                                                        &unitVisits_, frame)) {
                                    if (orders.offer(*mv)) {
                                        carSent_[lift_->carId] = frame;
                                        unitVisits_[cell_key(point(*mv))] = frame;
                                    }
                                }
                            }
                        } else if (lift_->phase == LiftMission::Phase::Capture) {
                            if (dist(point(car), home) > 7.0 && actIt != unitActions.end() &&
                                frame - carSent_[lift_->carId] >= 48) {
                                if (const Value* mv = best_offered_move(actIt->second, point(car), home, false)) {
                                    if (orders.offer(*mv)) carSent_[lift_->carId] = frame;
                                }
                            }
                        } else if (lift_->phase == LiftMission::Phase::Return) {
                            if (dist(point(car), home) > 7.0 && actIt != unitActions.end() &&
                                frame - carSent_[lift_->carId] >= 48) {
                                if (const Value* mv = best_offered_move(actIt->second, point(car), home, true)) {
                                    if (orders.offer(*mv)) carSent_[lift_->carId] = frame;
                                }
                            } else if (text(car, "mode") == "repair") {
                                lift_.reset();
                                liftAfter_ = frame + 450;
                            } else if (const auto unlIt = unloadOffer.find(lift_->carId); unlIt != unloadOffer.end()) {
                                if (orders.offer(*unlIt->second)) {
                                    lift_.reset();
                                    liftAfter_ = frame + 450;
                                }
                            } else {
                                lift_.reset();
                                liftAfter_ = frame + 450;
                            }
                        }
                    }
                }
            }
        }

        // Walking engineers (all engineers not reserved by lift)
        std::unordered_set<int> claimedCells;
        if (lift_) claimedCells.insert(cell_key(lift_->goal));
        for (const auto& [eid, cs] : engCaptureSite_) {
            if (frame - engSent_[eid] < 420) claimedCells.insert(cs);
        }

        for (const auto& u : units) {
            if (!orders.remaining()) break;
            const SV uid = text(u, "id");
            if (!is_engineer(text(u, "type"))) continue;
            mark_stationed(uid, ownIndex, stationed);
            if (orders.busy(uid) || (lift_ && lift_->engId == uid)) continue;

            const auto actIt = unitActions.find(uid);
            if (actIt == unitActions.end()) continue;
            const Point up = point(u);

            // Doorstep commit rule: if a legal capture offer exists <= 6.5 cells away, ALWAYS commit.
            const Value* doorstepAct = nullptr;
            double doorstepDist = 1e9;
            int doorstepCell = 0;
            for (const auto* a : actIt->second) {
                if (text(*a, "kind") != "capture") continue;
                const SV tid = text(*a, "target");
                const Value* obj = nullptr;
                if (const auto it = neutralMap.find(tid); it != neutralMap.end()) obj = it->second;
                else if (const auto it = enemyMap.find(tid); it != enemyMap.end()) obj = it->second;
                if (!obj) continue;
                const int oc = cell_key(point(*obj));
                if (claimedCells.contains(oc) && engCaptureSite_[std::string(uid)] != oc) continue;
                const double d = dist(up, point(*obj));
                if (d <= 6.5 && d < doorstepDist) {
                    doorstepDist = d;
                    doorstepAct = a;
                    doorstepCell = oc;
                }
            }
            if (doorstepAct) {
                if (frame - engSent_[std::string(uid)] >= 160 && orders.offer(*doorstepAct)) {
                    engSent_[std::string(uid)] = frame;
                    engCaptureSite_[std::string(uid)] = doorstepCell;
                    claimedCells.insert(doorstepCell);
                }
                continue;
            }

            const LiftTarget* goal = pick_target_for(up, uid, true);
            const bool hereExposed = segment_exposed(up, up, ExposureMode::Foot, guards);

            if (goal && !hereExposed) {
                if (!goal->id.empty()) {
                    if (const Value* cap = find_offer(uid, "capture", goal->id)) {
                        if (engCaptureSite_[std::string(uid)] != goal->cell || frame - engSent_[std::string(uid)] >= 180) {
                            if (orders.offer(*cap)) {
                                engSent_[std::string(uid)] = frame;
                                engCaptureSite_[std::string(uid)] = goal->cell;
                                claimedCells.insert(goal->cell);
                            }
                        }
                        continue;
                    }
                }
                if (frame - engSent_[std::string(uid)] >= 64) {
                    if (const Value* mv = best_offered_move(actIt->second, up, goal->at, false, &unitVisits_, frame)) {
                        if (orders.offer(*mv)) {
                            engSent_[std::string(uid)] = frame;
                            unitVisits_[cell_key(point(*mv))] = frame;
                        }
                    }
                }
                continue;
            }

            // Exposed or unsafe: put target on cooldown and retreat toward home.
            if (hereExposed) {
                if (goal) skipCaptureSite_[goal->cell] = frame + (goal->isEnemy ? 600 : 220);
                if (dist(up, home) > 4.0) {
                    if (const Value* mv = best_offered_move(actIt->second, up, home, true)) {
                        if (orders.offer(*mv)) engSent_[std::string(uid)] = frame;
                    }
                }
                continue;
            }

            // Safe idle engineer near home: check engineer_repair for damaged critical buildings.
            if (!goal && dist(up, home) <= 22.0) {
                const Value* bestRepair = nullptr;
                double repairRank = -1e9;
                for (const auto* a : actIt->second) {
                    if (text(*a, "kind") != "engineer_repair") continue;
                    const SV tid = text(*a, "target");
                    for (const auto& b : buildings) {
                        if (text(b, "id") != tid) continue;
                        const int hp = num(b, "health", 100);
                        if (hp > 75) break;
                        const auto& bi = building_facts(text(b, "type"));
                        const double r = (100 - hp) + (bi.kind == "conyard" ? 30.0 : bi.kind == "production" ? 20.0 : 10.0)
                            - dist(up, point(b));
                        if (!segment_exposed(up, point(b), ExposureMode::Foot, guards) && r > repairRank) {
                            repairRank = r;
                            bestRepair = a;
                        }
                        break;
                    }
                }
                if (bestRepair && frame - engSent_[std::string(uid)] >= 96 && orders.offer(*bestRepair)) {
                    engSent_[std::string(uid)] = frame;
                    continue;
                }
            }
        }

        // Repair IFVs (mode == "repair") not in active lift
        if (repairCount > 0) {
            for (const auto& u : units) {
                if (!orders.remaining()) break;
                const SV uid = text(u, "id");
                if (text(u, "mode") != "repair") continue;
                mark_stationed(uid, ownIndex, stationed);
                if (orders.busy(uid) || (lift_ && lift_->carId == uid)) continue;

                const Point up = point(u);
                const auto actIt = unitActions.find(uid);
                if (actIt == unitActions.end()) continue;

                double nearestThreat = 1e9;
                for (const auto& e : enemies) {
                    const SV et = text(e, "type"), ecat = text(e, "category");
                    const auto& ef = ecat == "building" ? building_facts(et) : facts(et);
                    if (ef.role == "miner" || ef.role == "agent" || ef.role == "spy") continue;
                    if (ecat == "building" && ef.kind != "defense") continue;
                    nearestThreat = std::min(nearestThreat, dist(up, point(e)));
                }
                const Value* bestRepairAct = nullptr;
                double bestPatientScore = -1e9;
                SV bestPatientId;
                if (nearestThreat >= 4.0) for (const auto* a : actIt->second) {
                    if (text(*a, "kind") != "repair_vehicle") continue;
                    const SV tid = text(*a, "target");
                    const auto pIt = ownMap.find(tid);
                    if (pIt == ownMap.end()) continue;
                    const Value& pv = *pIt->second;
                    const int php = num(pv, "health", 100);
                    const double pd = dist(up, point(pv));
                    if (php <= 85 && pd <= 14.0) {
                        const double sc = patient_score(text(pv, "type"), php, pd);
                        if (sc > bestPatientScore) {
                            bestPatientScore = sc;
                            bestRepairAct = a;
                            bestPatientId = tid;
                        }
                    }
                }
                if (bestRepairAct) {
                    if (carTarget_[std::string(uid)] != bestPatientId || frame - carSent_[std::string(uid)] >= 100) {
                        if (orders.offer(*bestRepairAct)) {
                            carSent_[std::string(uid)] = frame;
                            carTarget_[std::string(uid)] = std::string(bestPatientId);
                        }
                    }
                    continue;
                }
                // Follow slightly behind home/rally safe staging if no patient in range.
                if (dist(up, home) > 9.0 && frame - carSent_[std::string(uid)] >= 48) {
                    if (const Value* mv = best_offered_move(actIt->second, up, home, false)) {
                        if (orders.offer(*mv)) carSent_[std::string(uid)] = frame;
                    }
                }
            }
        }
    }

    void run_gunners(const Value& view, Orders& orders, Point home,
                     const std::vector<Value>& units, const std::vector<Value>& enemies,
                     const std::unordered_map<SV, const Value*>& ownMap,
                     const std::unordered_map<SV, const Value*>& enemyMap,
                     const std::unordered_map<SV, std::size_t>& ownIndex,
                     std::vector<bool>& stationed,
                     const std::unordered_map<SV, std::vector<const Value*>>& unitActions,
                     const std::unordered_map<SV, const Value*>& unloadOffer, int frame) {
        using namespace spec_detail;

        auto blast_value = [&](const Value& e, SV carId) -> double {
            if (target_class(text(e, "type"), text(e, "category")) == Target::Air) return 0.0;
            const Point ep = point(e);
            double worth = 0.0;
            for (const auto& v : enemies) {
                if (target_class(text(v, "type"), text(v, "category")) == Target::Air) continue;
                if (dist2(ep, point(v)) <= 9) {
                    const SV vt = text(v, "type"), vcat = text(v, "category");
                    const auto& vf = vcat == "building" ? building_facts(vt) : facts(vt);
                    worth += std::min(1200, vf.cost > 0 ? vf.cost : 200) * (vcat == "building" ? 0.55 : 0.85);
                }
            }
            if (worth < 1250.0) return 0.0;
            for (const auto& b : view["buildings"].array()) if (dist(point(b), ep) < 6.0) return 0.0;
            for (const auto& u : units) if (text(u, "id") != carId && dist(point(u), ep) < 6.0) return 0.0;
            return worth;
        };

        if (gunner_) {
            const auto carIt = ownMap.find(gunner_->carId);
            if (carIt == ownMap.end() || text(*carIt->second, "mode") == "repair") {
                gunner_.reset();
            } else if (!gunner_->loaded) {
                const bool manAlive = ownMap.contains(gunner_->manId);
                if (gunner_->sentFrame > -5000 && !manAlive && unloadOffer.contains(gunner_->carId)) {
                    gunner_->loaded = true;
                    gunner_->lastPrizeFrame = frame;
                } else if (!manAlive || frame - gunner_->startFrame > 420) {
                    gunner_.reset();
                    gunRetry_ = frame + 240;
                }
            } else if (ownMap.contains(gunner_->manId)) {
                gunner_.reset();
            }
        }

        // Form a new gunner pair when idle FV + compatible combat infantry exist
        if (!gunner_ && frame >= gunRetry_) {
            std::array<int, 4> mix{};
            int fvCount = 0, airCount = 0;
            for (const auto& u : units) if (text(u, "type") == "FV") ++fvCount;
            for (const auto& e : enemies) {
                const auto tc = target_class(text(e, "type"), text(e, "category"));
                ++mix[static_cast<std::size_t>(tc)];
                if (tc == Target::Air) ++airCount;
            }
            const int totalThreat = mix[0] + mix[1] + mix[3] + std::min(2, mix[2]);
            if (totalThreat > 0) {
                std::vector<const Value*> freeCars;
                for (const auto& u : units) {
                    const SV uid = text(u, "id");
                    if (text(u, "type") == "FV" && text(u, "mode") != "repair" &&
                        !unloadOffer.contains(uid) && !(lift_ && lift_->carId == uid)) {
                        freeCars.push_back(&u);
                    }
                }
                if (!freeCars.empty()) {
                    const Value* bestCar = nullptr;
                    const Value* bestMan = nullptr;
                    int bestMode = 0;
                    double bestScore = 80.0;

                    for (const auto& u : units) {
                        const SV ut = text(u, "type"), uid = text(u, "id");
                        const int mode = gunner_mode(ut);
                        if (mode <= 0 || orders.busy(uid)) continue;
                        const auto& gf = gunner_facts(mode);
                        if (airCount > 0 && fvCount <= 1 && gf.vs[3] <= 0) continue;

                        double fit = 0.0;
                        if (gf.blast) {
                            for (const auto& e : enemies) {
                                if (blast_value(e, "") >= 1250.0) { fit = 122.0; break; }
                            }
                        } else {
                            fit = 55.0 + 26.0 * (gf.vs[0] * mix[0] + gf.vs[1] * mix[1] +
                                gf.vs[3] * mix[3] + gf.vs[2] * std::min(2, mix[2])) / totalThreat
                                + std::min(gf.range, 14.0) * 0.4;
                        }
                        if (fit < 96.0) continue;

                        const auto actIt = unitActions.find(uid);
                        if (actIt == unitActions.end()) continue;
                        for (const auto* car : freeCars) {
                            const SV cid = text(*car, "id");
                            for (const auto* a : actIt->second) {
                                if (text(*a, "kind") == "board" && text(*a, "target") == cid) {
                                    const double sc = fit - dist(point(u), point(*car)) * 1.2;
                                    if (sc > bestScore) {
                                        bestScore = sc;
                                        bestCar = car;
                                        bestMan = &u;
                                        bestMode = mode;
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    if (bestCar && bestMan) {
                        gunner_ = GunnerJob{std::string(text(*bestCar, "id")), std::string(text(*bestMan, "id")),
                                            bestMode, frame};
                    }
                }
            }
        }

        if (!gunner_) return;

        if (!gunner_->loaded) {
            mark_stationed(gunner_->carId, ownIndex, stationed);
            mark_stationed(gunner_->manId, ownIndex, stationed);
            if (!orders.busy(gunner_->manId) && orders.remaining()) {
                if (const auto actIt = unitActions.find(gunner_->manId); actIt != unitActions.end()) {
                    for (const auto* a : actIt->second) {
                        if (text(*a, "kind") == "board" && text(*a, "target") == gunner_->carId) {
                            if (gunner_->sentFrame < -5000 || frame - gunner_->sentFrame > 140) {
                                if (orders.offer(*a)) gunner_->sentFrame = frame;
                            }
                            break;
                        }
                    }
                }
            }
            return;
        }

        const auto& gf = gunner_facts(gunner_->mode);
        if (!gf.blast) {
            // Non-blast gunner IFV fights via normal Tactics with its upgraded gunner_override().
            return;
        }

        // Blast gunner IFV (e.g., IVAN/TERROR): strike dense safe clusters only, else pull home & unload.
        mark_stationed(gunner_->carId, ownIndex, stationed);
        if (orders.busy(gunner_->carId) || !orders.remaining()) return;
        const Value& car = *ownMap.at(gunner_->carId);
        const auto actIt = unitActions.find(gunner_->carId);
        if (actIt == unitActions.end()) return;

        const Value* bestShot = nullptr;
        double bestShotScore = 60.0;
        for (const auto* a : actIt->second) {
            if (text(*a, "kind") != "attack") continue;
            const auto eIt = enemyMap.find(text(*a, "target"));
            if (eIt == enemyMap.end()) continue;
            const double worth = blast_value(*eIt->second, gunner_->carId);
            if (worth < 1250.0) continue;
            const double sc = 88.0 + std::min(32.0, worth / 85.0)
                + (100 - num(*eIt->second, "health", 100)) * 0.18 - dist(point(car), point(*eIt->second)) * 0.65;
            if (sc > bestShotScore) { bestShotScore = sc; bestShot = a; }
        }
        if (bestShot) {
            gunner_->lastPrizeFrame = frame;
            if (carTarget_[gunner_->carId] != text(*bestShot, "target") || frame - carSent_[gunner_->carId] >= 120) {
                if (orders.offer(*bestShot)) {
                    carSent_[gunner_->carId] = frame;
                    carTarget_[gunner_->carId] = std::string(text(*bestShot, "target"));
                }
            }
            return;
        }
        if (frame - gunner_->lastPrizeFrame > 200) {
            if (dist(point(car), home) < 7.0) {
                const bool clear = std::none_of(enemies.begin(), enemies.end(), [&](const Value& e) {
                    return dist(point(car), point(e)) < 9.0;
                });
                if (clear) {
                    if (const auto unlIt = unloadOffer.find(gunner_->carId); unlIt != unloadOffer.end()) {
                        if (orders.offer(*unlIt->second)) {
                            gunner_.reset();
                            gunRetry_ = frame + 400;
                        }
                    }
                }
                return;
            }
            if (frame - carSent_[gunner_->carId] >= 48) {
                if (const Value* mv = best_offered_move(actIt->second, point(car), home, true)) {
                    if (orders.offer(*mv)) carSent_[gunner_->carId] = frame;
                }
            }
        }
    }

    void run_garrison(const Value& view, Orders& orders, Point home,
                      const std::unordered_map<int, KnownSite>& sites,
                      const std::unordered_map<SV, std::size_t>& ownIndex,
                      const std::vector<bool>& stationed, int frame, bool crisis) {
        using namespace spec_detail;
        const auto& units = view["units"].array();
        const auto& buildings = view["buildings"].array();
        const auto& neutrals = view["neutralBuildings"].array();

        std::unordered_map<SV, const Value*> ownMap;
        for (const auto& u : units) ownMap.emplace(text(u, "id"), &u);

        // Track confirmed neutral garrison entries vs failed timeouts.
        for (auto it = garrisonInFlight_.begin(); it != garrisonInFlight_.end();) {
            if (!ownMap.contains(it->first)) {
                ++neutralGarrisonOcc_[it->second.postCell];
                it = garrisonInFlight_.erase(it);
            } else if (frame - it->second.sentFrame > 240) {
                garrisonCooldown_[it->second.postCell] = frame + 360;
                it = garrisonInFlight_.erase(it);
            } else {
                ++it;
            }
        }
        std::erase_if(garrisonUnitSent_, [&](const auto& kv) { return !ownMap.contains(kv.first); });

        struct Post {
            SV id;
            Point at{};
            int cell = 0;
            int occ = 0;
            int cap = 0;
            int want = 0;
            int assigned = 0;
            double score = 0.0;
        };
        std::vector<Post> posts;
        auto consider = [&](const Value& b, bool isOwn) {
            const int cap = num(b, "capacity");
            if (cap <= 0 || num(b, "health", 100) < 40) return;
            const Point bp = point(b);
            const int bc = cell_key(bp);
            if (const auto cdIt = garrisonCooldown_.find(bc); cdIt != garrisonCooldown_.end() && frame < cdIt->second) {
                return;
            }
            const int occ = isOwn ? num(b, "occupants") : neutralGarrisonOcc_[bc];
            if (occ >= cap) return;
            const double dHome = dist(bp, home);
            bool nearOwnedSite = false;
            for (const auto& ob : buildings) {
                if (one_of(text(ob, "type"), {"CAOILD", "CAAIRP"}) && dist(bp, point(ob)) <= 16.0) {
                    nearOwnedSite = true;
                    break;
                }
            }
            bool nearEnemy = false;
            for (const auto& [_, s] : sites) {
                if (dist(bp, s.at) <= 22.0) { nearEnemy = true; break; }
            }
            if (dHome > 38.0 && !nearOwnedSite && !nearEnemy) return;
            if (crisis && dHome > 16.0) return;
            double sc = 36.0 - std::min(36.0, dHome * 0.65) + std::min(10, cap) * 1.5;
            if (nearOwnedSite) sc += 16.0;
            if (nearEnemy) sc += 22.0;
            if (occ > 0) sc += 10.0;
            const Point rp = rally(view);
            if (dist(bp, rp) < dist(home, rp)) sc += std::min(20.0, (dist(home, rp) - dist(bp, rp)) * 0.9);
            if (sc > 10.0) {
                posts.push_back({text(b, "id"), bp, bc, occ, cap, std::min(cap, 4), 0, sc});
            }
        };
        for (const auto& b : buildings) consider(b, true);
        for (const auto& n : neutrals) consider(n, false);
        if (posts.empty()) return;

        std::stable_sort(posts.begin(), posts.end(), [](const Post& a, const Post& b) {
            if (a.score != b.score) return a.score > b.score;
            return a.id < b.id;
        });
        if (posts.size() > 3) posts.resize(3);

        for (const auto& [uid, tr] : garrisonInFlight_) {
            (void)uid;
            for (auto& p : posts) {
                if (p.cell == tr.postCell) { ++p.assigned; break; }
            }
        }

        for (const auto& u : units) {
            if (!orders.remaining()) break;
            const SV uid = text(u, "id");
            if (!has_cap(u, "garrison") || orders.busy(uid)) continue;
            if (const auto idxIt = ownIndex.find(uid); idxIt != ownIndex.end() && stationed[idxIt->second]) continue;
            if (const auto sentIt = garrisonUnitSent_.find(std::string(uid));
                sentIt != garrisonUnitSent_.end() && frame - sentIt->second < 120) continue;

            Post* best = nullptr;
            double bestScore = -1e9;
            for (auto& p : posts) {
                if (p.occ + p.assigned >= p.want || p.occ + p.assigned >= p.cap) continue;
                const double d = dist(point(u), p.at);
                if (d > 42.0) continue;
                const double sc = p.score - d * 1.4;
                if (sc > bestScore) { bestScore = sc; best = &p; }
            }
            if (!best) continue;
            if (orders.request("garrison", u, best->id)) {
                ++best->assigned;
                garrisonUnitSent_[std::string(uid)] = frame;
                garrisonInFlight_[std::string(uid)] = GarrisonTrack{std::string(best->id), best->cell, frame};
            }
        }
    }

    void run_miner_cashout(const Value& view, Orders& orders, int frame) {
        using namespace spec_detail;
        const auto& units = view["units"].array();
        const auto& buildings = view["buildings"].array();
        const auto& eco = view["economy"];
        const int cash = num(eco, "credits");

        // Maintain ore dwell clocks every step.
        std::unordered_set<SV> aliveMiners;
        for (const auto& u : units) {
            const SV t = text(u, "type");
            if (!one_of(t, {"CMIN", "HARV"})) continue;
            const SV uid = text(u, "id");
            aliveMiners.insert(uid);
            const std::string suid(uid);
            if (knownOre_.contains(cell_key(point(u)))) {
                cashoutDwell_.try_emplace(suid, frame);
            } else {
                cashoutDwell_.erase(suid);
            }
        }
        std::erase_if(cashoutDwell_, [&](const auto& kv) { return !aliveMiners.contains(kv.first); });

        // Strapped check
        bool strapped = false;
        for (const auto& p : view["production"].array()) {
            const SV st = text(p, "state");
            if (st != "building" && st != "paused") continue;
            if (cash < 100) { strapped = true; break; }
            if (cash < 600 && num(p, "progress") > 0 && facts(text(p, "type")).role != "miner") {
                strapped = true;
                break;
            }
        }
        if (!strapped) return;
        if (num(eco, "powerOutput") < num(eco, "powerDrain")) return;

        // Latch expiry / income clear
        if (!cashoutMinerId_.empty()) {
            if (!aliveMiners.contains(cashoutMinerId_) || frame - cashoutSent_ >= 560 || cash > cashoutIncomeSnap_) {
                cashoutMinerId_.clear();
            } else {
                return;
            }
        }

        // Single dockable miner only (avoids hidden refinery radio-link contention)
        if (aliveMiners.size() != 1) return;

        std::vector<const Value*> refs;
        for (const auto& b : buildings) {
            if (one_of(text(b, "type"), {"GAREFN", "NAREFN"})) refs.push_back(&b);
        }
        if (refs.empty()) return;

        for (const auto& u : units) {
            const SV ut = text(u, "type"), uid = text(u, "id");
            if (!one_of(ut, {"CMIN", "HARV"}) || orders.busy(uid) || !has_cap(u, "enter")) continue;
            const Point up = point(u);
            const int maxFull = ut == "CMIN" ? 18 : 36;
            const bool hasCargo = u["cargo"].is_number();
            const int cargo = num(u, "cargo");
            if (hasCargo && cargo >= maxFull) continue;

            bool nearRef = false;
            const Value* bestRef = nullptr;
            double bestD = 1e9;
            for (const auto* r : refs) {
                const Point rp = point(*r);
                if (std::abs(up.x - (rp.x + 2)) <= 5 && std::abs(up.y - (rp.y + 2)) <= 5) {
                    nearRef = true;
                    break;
                }
                const double d = dist(up, rp);
                if (d < bestD) { bestD = d; bestRef = r; }
            }
            if (nearRef || !bestRef) continue;

            const auto dwellIt = cashoutDwell_.find(std::string(uid));
            const int dwell = dwellIt != cashoutDwell_.end() ? frame - dwellIt->second : 0;
            const bool loaded = hasCargo && cargo >= 2;
            const bool biting = knownOre_.contains(cell_key(up)) && dwell >= 240;
            if (!loaded && !biting) continue;

            if (orders.request("enter", u, text(*bestRef, "id"))) {
                cashoutMinerId_ = std::string(uid);
                cashoutRefId_ = std::string(text(*bestRef, "id"));
                cashoutSent_ = frame;
                cashoutIncomeSnap_ = cash;
            }
            break;
        }
    }
};

} // namespace themelios

#endif
