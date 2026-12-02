#ifndef RA_TURTLE_TACTICS_HPP
#define RA_TURTLE_TACTICS_HPP

#include "turtle_model.hpp"

namespace ra_turtle {

class TurtleTactics {
    struct UnitMem {
        Point lastPos{};
        Point goal{};
        Point failedGoal{-1, -1};
        int stallTicks = 0;
        int retryFrame = -10000;
        int lastCmdFrame = -10000;
        bool moving = false;
        TargetLock lock;
    };

    struct GarrisonFlight {
        int postCell = 0;
        int sentFrame = 0;
    };

    struct CaptureFlight {
        int siteCell = 0;
        int sentFrame = 0;
        Point lastPos{};
        int progressFrame = 0;
    };

    int lastFrame_ = -1000000;
    int mcvMoveFrame_ = -10000;
    int expandMcvRetryFrame_ = -10000;
    std::optional<Point> expandSpot_;
    std::unordered_map<std::string, UnitMem> mem_;
    std::unordered_map<std::string, GarrisonFlight> garrisonInFlight_;
    std::unordered_map<std::string, int> garrisonUnitSent_;
    std::unordered_map<std::string, CaptureFlight> captureInFlight_;
    std::unordered_map<int, int> captureCooldown_;
    std::string cashoutMinerId_;
    int cashoutSentFrame_ = -10000;
    int cashoutCreditsSnap_ = 0;

    static const Value* find_unit_action(const ActionIndex& idx, SV uid, SV kind, SV target = {}) {
        const auto it = idx.byUnit.find(uid);
        if (it == idx.byUnit.end()) return nullptr;
        for (const Value* a : it->second) {
            if (ra_sparring::text(*a, "kind") == kind &&
                (target.empty() || ra_sparring::text(*a, "target") == target)) {
                return a;
            }
        }
        return nullptr;
    }

    // Score offered move actions for 4x4 MCV deployment clearance using Field & TerrainGrid.
    static const Value* best_mcv_clear_move(const Value& view, const ra_arena::TerrainGrid& grid,
                                            const Field& field, const ActionIndex& idx,
                                            SV mcvId, Point cur, std::optional<Point> prefer) {
        const auto it = idx.byUnit.find(mcvId);
        if (it == idx.byUnit.end()) return nullptr;
        const int tick = ra_sparring::num(view, "tick");
        const Value* best = nullptr;
        double bestScore = -1e18;
        for (const Value* a : it->second) {
            if (ra_sparring::text(*a, "kind") != "move" || !ra_sparring::text(*a, "target").empty()) continue;
            const Point p = ra_sparring::point(*a);
            if (!ra_sparring::field_valid(p) || p == cur) continue;
            if (p.x < 2 || p.y < 2 || p.x > 508 || p.y > 508) continue;
            int open4x4 = 0;
            int orePenalty = 0;
            for (int dy = -1; dy <= 2; ++dy) {
                for (int dx = -1; dx <= 2; ++dx) {
                    const Point q{p.x + dx, p.y + dy};
                    if (field.pass(q, Travel::Land)) {
                        ++open4x4;
                        if (field.resource(q) > 0 || grid.kind_at(q.x, q.y) == 5) ++orePenalty;
                    }
                }
            }
            double sc = open4x4 * 25.0 - orePenalty * 14.0 - field.hazard(p, Travel::Land) * 0.6 +
                        static_cast<double>((p.x * 7 + p.y * 5 + tick) & 7);
            if (prefer) sc -= dist(p, *prefer) * 3.5;
            else sc -= dist(p, cur) * 0.5;
            if (sc > bestScore) { bestScore = sc; best = a; }
        }
        return best;
    }

    bool issue_move(const Value& unit, Point goal, bool attackMove, const Field& field,
                    Orders& orders, UnitMem& m, int frame, int standoff = 0, bool useDetour = true) {
        const Point pos = ra_sparring::point(unit);
        if (pos == goal) return false;
        if (m.moving && frame - m.lastCmdFrame < 72 && ra_sparring::dist2(m.goal, goal) <= 4)
            return true;
        const bool stalled = m.stallTicks >= 10;
        const Point dst = useDetour && !stalled
            ? field.detour(pos, goal, Travel::Land, standoff)
            : field.destination(pos, goal, Travel::Land, standoff);
        const Point stepTarget = (dst != pos) ? dst : field.waypoint(pos, goal, Travel::Land, standoff);
        if (stepTarget == pos) return false;

        bool sent = false;
        // Prefer long-range march when moving far across clear ground and not stalled
        if (!stalled && ra_sparring::dist2(pos, stepTarget) >= 25) {
            if (attackMove && orders.march(true, unit, stepTarget)) sent = true;
            else if (!attackMove && orders.march(false, unit, stepTarget)) sent = true;
        }
        if (!sent) {
            if (attackMove && orders.request("attack_move", unit, stepTarget)) sent = true;
            else if (orders.request("move", unit, stepTarget)) sent = true;
        }
        if (sent) {
            m.moving = true;
            m.goal = goal;
            m.lastCmdFrame = frame;
        }
        return sent;
    }

    bool issue_attack_or_approach(const Value& unit, const Value& enemy, const TurtleIntel& intel,
                                  const Field& field, Orders& orders, UnitMem& m, bool standoffOnly) {
        const SV uid = ra_sparring::text(unit, "id");
        const SV eid = ra_sparring::text(enemy, "id");
        const SV ut = ra_sparring::text(unit, "type");
        const Point up = ra_sparring::point(unit);
        const Point ep = ra_sparring::point(enemy);
        const double gap = dist(up, ep);
        const double range = entity_range(ut, ra_sparring::text(unit, "category"));

        const Value* atkOffer = find_unit_action(intel.actions, uid, "attack", eid);
        if (atkOffer) {
            // For standoff siege (SREF/MGTK), prefer direct attack when close to weapon range
            if (!standoffOnly || gap <= range + 2.5) {
                if (gap > range + 2.5 && orders.request("attack_move_target", unit, eid)) {
                    m.lock.remember(enemy);
                    m.moving = true;
                    m.goal = ep;
                    m.lastCmdFrame = intel.frame;
                    return true;
                }
                if (orders.offer(*atkOffer)) {
                    m.lock.remember(enemy);
                    m.moving = gap > range + 1.5;
                    m.goal = ep;
                    m.lastCmdFrame = intel.frame;
                    return true;
                }
            }
        }
        const int standoff = standoffOnly ? std::max(2, static_cast<int>(std::floor(range - 1.5))) : 0;
        return issue_move(unit, ep, true, field, orders, m, intel.frame, standoff, true);
    }

    // Check if an offered force_attack can breach a blocking enemy wall along path
    bool try_breach_wall(const Value& view, const Value& unit, const TurtleIntel& intel,
                         const ra_arena::TerrainGrid& grid, Orders& orders, Point goal) {
        const SV uid = ra_sparring::text(unit, "id");
        const SV ut = ra_sparring::text(unit, "type");
        const auto& uf = ra_sparring::facts(ut);
        if (uf.vs[2] <= 0) return false;
        const auto it = intel.actions.byUnit.find(uid);
        if (it == intel.actions.byUnit.end()) return false;
        const Point up = ra_sparring::point(unit);
        const double goalD = dist(up, goal);
        const double range = entity_range(ut, "vehicle");

        const Value* best = nullptr;
        double bestSc = 0.0;
        for (const Value* a : it->second) {
            if (ra_sparring::text(*a, "kind") != "force_attack" || !ra_sparring::text(*a, "target").empty()) continue;
            const Point wp = ra_sparring::point(*a);
            if (grid.kind_at(wp.x, wp.y) != 4) continue; // wall cell
            const double dUnit = dist(up, wp);
            const double dBeyond = dist(wp, goal);
            if (dUnit > range + 0.8 || dBeyond >= goalD) continue;
            const double sc = (goalD - dBeyond) - 0.3 * dUnit;
            if (sc > bestSc) { bestSc = sc; best = a; }
        }
        return best && orders.offer(*best);
    }

    // Find clear 4x4-friendly build anchor near an expansion ore patch
    std::optional<Point> pick_expand_spot(const TurtleIntel& intel, const Field& field,
                                          const ra_arena::TerrainGrid& grid) const {
        if (!intel.expansionTarget) return std::nullopt;
        const Point ore = *intel.expansionTarget;
        // Stand 5-6 cells from ore center toward home so MCV deploys off the ore with room for refinery
        const Point seed = toward(ore, intel.home, 6.0);
        std::optional<Point> best;
        double bestSc = -1e18;
        for (int dy = -6; dy <= 6; ++dy) {
            for (int dx = -6; dx <= 6; ++dx) {
                const Point p{seed.x + dx, seed.y + dy};
                if (!ra_sparring::field_valid(p) || !field.pass(p, Travel::Land)) continue;
                if (field.resource(p) > 0 || grid.kind_at(p.x, p.y) == 5) continue;
                const double dOre = dist(p, ore);
                if (dOre < 3.5 || dOre > 10.5) continue;
                int openCount = 0;
                for (int cy = -1; cy <= 2; ++cy) {
                    for (int cx = -1; cx <= 2; ++cx) {
                        const Point q{p.x + cx, p.y + cy};
                        if (field.pass(q, Travel::Land) && field.resource(q) == 0) ++openCount;
                    }
                }
                const double sc = openCount * 10.0 - std::abs(dOre - 5.5) * 4.0 - field.hazard(p, Travel::Land) * 0.8;
                if (sc > bestSc) { bestSc = sc; best = p; }
            }
        }
        return best.has_value() ? best : std::optional<Point>(seed);
    }

    void update_memory(const Value& view, const TurtleIntel& intel) {
        std::unordered_set<std::string> alive;
        for (const auto& u : view["units"].array()) {
            const std::string id(ra_sparring::text(u, "id"));
            alive.insert(id);
            const Point p = ra_sparring::point(u);
            auto& m = mem_[id];
            if (m.moving && m.lastPos == p) ++m.stallTicks;
            else m.stallTicks = 0;
            m.lastPos = p;
            if (m.stallTicks >= 14) {
                m.failedGoal = m.goal;
                m.retryFrame = intel.frame + 160;
                m.stallTicks = 0;
                m.moving = false;
                m.lock = {};
            }
        }
        std::erase_if(mem_, [&](const auto& kv) { return !alive.contains(kv.first); });
        std::erase_if(garrisonUnitSent_, [&](const auto& kv) { return !alive.contains(kv.first); });
        std::erase_if(captureCooldown_, [&](const auto& kv) { return intel.frame >= kv.second; });
    }

    // -------------------------------------------------------------------------
    // 1. MCV Management: Starting MCV deploy + OpenRA separate Expansion MCV
    // -------------------------------------------------------------------------
    std::optional<Point> handle_mcvs(const Value& view, const ra_arena::TerrainGrid& grid,
                                     const TurtleIntel& intel, const Field& field, Orders& orders) {
        std::optional<Point> activeExpandMcvPos;
        const bool haveYard = !intel.conyards.empty();

        for (const auto& u : view["units"].array()) {
            if (!orders.remaining()) break;
            const SV uid = ra_sparring::text(u, "id");
            const SV ut = ra_sparring::text(u, "type");
            if (!is_mcv_type(ut) || orders.busy(uid)) continue;
            const Point pos = ra_sparring::point(u);
            auto& m = mem_[std::string(uid)];

            const Value* depOffer = find_unit_action(intel.actions, uid, "deploy");

            // Case A: 0 ConYards -> deploy immediately or reposition for 4x4 clearance
            if (!haveYard) {
                if (depOffer && orders.offer(*depOffer)) continue;
                if (intel.frame - mcvMoveFrame_ >= 32) {
                    const Value* mv = best_mcv_clear_move(view, grid, field, intel.actions, uid, pos, std::nullopt);
                    if (!mv) mv = ra_sparring::mcv_reposition(view, ut);
                    if (mv && orders.offer(*mv)) mcvMoveFrame_ = intel.frame;
                }
                continue;
            }

            // Case B: Separate Expansion MCV (OpenRA Turtle)
            activeExpandMcvPos = pos;
            if (!expandSpot_ || !intel.expansionTarget || dist(*expandSpot_, *intel.expansionTarget) > 13.0) {
                expandSpot_ = pick_expand_spot(intel, field, grid);
            }
            const Point target = expandSpot_.value_or(
                intel.expansionTarget.value_or(toward(intel.home, intel.mapCenter, 18.0)));

            // Check distance to existing ConYards so we don't deploy right next to main ConYard
            double minYardDist = 999.0;
            for (Point cy : intel.conyards) minYardDist = std::min(minYardDist, dist(pos, cy));

            // Check if target is currently hot with enemies
            bool hotAtMcv = false;
            for (const auto& e : view["enemies"].array()) {
                if (ra_sparring::text(e, "category") != "building" && dist(pos, ra_sparring::point(e)) <= 10.0) {
                    hotAtMcv = true;
                    break;
                }
            }

            if (hotAtMcv && minYardDist >= 10.0 && depOffer && ra_sparring::num(u, "health", 100) <= 65) {
                // Under fire far from main base: deploy immediately or retreat!
                orders.offer(*depOffer);
                continue;
            }
            if (hotAtMcv && dist(pos, target) > 8.0) {
                // Hold/pull back toward home so escort can clear first
                issue_move(u, intel.rearGuardPost, false, field, orders, m, intel.frame, 2, true);
                continue;
            }

            const bool arrived = dist(pos, target) <= 7.5 && minYardDist >= 11.0;
            if (arrived) {
                if (depOffer && orders.offer(*depOffer)) {
                    expandSpot_.reset();
                    continue;
                }
                // Deploy not offered here -> step to nearby clear 4x4 cell
                if (intel.frame >= expandMcvRetryFrame_) {
                    const Value* mv = best_mcv_clear_move(view, grid, field, intel.actions, uid, pos, target);
                    if (mv && orders.offer(*mv)) {
                        expandMcvRetryFrame_ = intel.frame + 40;
                    }
                }
            } else if (intel.frame - m.lastCmdFrame >= 32 || !m.moving) {
                issue_move(u, target, false, field, orders, m, intel.frame, 1, true);
            }
        }
        return activeExpandMcvPos;
    }

    // -------------------------------------------------------------------------
    // 2. Urgent Backdoor & Terror Drone / Saboteur Intercept
    // -------------------------------------------------------------------------
    void handle_backdoor(const Value& view, const TurtleIntel& intel, const Field& field, Orders& orders) {
        std::vector<const Value*> urgentFoes;
        for (const auto& e : view["enemies"].array()) {
            const SV et = ra_sparring::text(e, "type");
            if (!is_saboteur_type(et) && et != "DRON") continue;
            const Point ep = ra_sparring::point(e);
            bool closeToAsset = dist(ep, intel.home) <= 18.0 ||
                                (intel.expandYard && dist(ep, *intel.expandYard) <= 16.0) ||
                                (intel.activeMine && dist(ep, *intel.activeMine) <= 13.0);
            if (!closeToAsset) {
                for (const auto& b : view["buildings"].array()) {
                    if (dist(ep, ra_sparring::point(b)) <= 12.0) { closeToAsset = true; break; }
                }
            }
            if (closeToAsset) urgentFoes.push_back(&e);
        }
        if (urgentFoes.empty()) return;

        for (const Value* foe : urgentFoes) {
            if (!orders.remaining()) break;
            const SV eid = ra_sparring::text(*foe, "id");
            const SV et = ra_sparring::text(*foe, "type");
            const SV ecat = ra_sparring::text(*foe, "category");
            const Point ep = ra_sparring::point(*foe);

            for (const auto& building : view["buildings"].array()) {
                if (ra_sparring::text(building, "type") != "GAPILL" ||
                    dist(ra_sparring::point(building), ep) > entity_range("GAPILL", "building")) continue;
                if (const auto offers = intel.actions.byUnit.find(ra_sparring::text(building, "id"));
                    offers != intel.actions.byUnit.end()) {
                    for (const Value* offer : offers->second) {
                        if (ra_sparring::text(*offer, "kind") == "attack" &&
                            ra_sparring::text(*offer, "target") == eid && orders.offer(*offer)) break;
                    }
                }
            }

            struct Responder { const Value* unit; double rank; };
            std::vector<Responder> cands;
            for (const auto& u : view["units"].array()) {
                const SV uid = ra_sparring::text(u, "id");
                const SV ut = ra_sparring::text(u, "type");
                if (orders.busy(uid) || !is_mobile_combat(u)) continue;
                const auto& uf = ra_sparring::facts(ut);
                if (ra_sparring::effect(uf, et, ecat) <= 0) continue;
                const double d = dist(ra_sparring::point(u), ep);
                if (d > 16.0) continue;
                double r = 100.0 - d * 6.0;
                if (et == "DRON" && ra_sparring::one_of(ut, {"FV", "MTNK", "E1"})) r += 25.0;
                if (is_saboteur_type(et) && ra_sparring::one_of(ut, {"ADOG", "E1", "FV", "MGTK"})) r += 30.0;
                cands.push_back({&u, r});
            }
            std::stable_sort(cands.begin(), cands.end(), [](const Responder& a, const Responder& b) {
                return a.rank > b.rank;
            });
            for (std::size_t i = 0; i < cands.size() && i < 2 && orders.remaining(); ++i) {
                auto& m = mem_[std::string(ra_sparring::text(*cands[i].unit, "id"))];
                issue_attack_or_approach(*cands[i].unit, *foe, intel, field, orders, m, false);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 3. Engineers: Safe Oil/Airport Capture & Critical Building Repair
    // -------------------------------------------------------------------------
    void handle_engineers(const Value& view, const TurtleIntel& intel, const Field& field, Orders& orders) {
        // Track stalled captures & apply cooldown if an engineer fails to reach/capture
        for (auto it = captureInFlight_.begin(); it != captureInFlight_.end();) {
            const auto uIt = intel.ownUnits.find(it->first);
            if (uIt == intel.ownUnits.end()) {
                it = captureInFlight_.erase(it);
                continue;
            }
            const Point cur = ra_sparring::point(*uIt->second);
            if (cur != it->second.lastPos) {
                it->second.lastPos = cur;
                it->second.progressFrame = intel.frame;
            }
            if (intel.frame - it->second.progressFrame > 180) {
                captureCooldown_[it->second.siteCell] = intel.frame + 480;
                it = captureInFlight_.erase(it);
            } else {
                ++it;
            }
        }

        for (const auto& u : view["units"].array()) {
            if (!orders.remaining()) break;
            const SV uid = ra_sparring::text(u, "id");
            const SV ut = ra_sparring::text(u, "type");
            if (!ra_sparring::is_engineer(ut) || orders.busy(uid)) continue;
            const Point pos = ra_sparring::point(u);
            auto& m = mem_[std::string(uid)];

            // Priority 1: Emergency engineer_repair on critically damaged key building
            if (const auto actIt = intel.actions.byUnit.find(uid); actIt != intel.actions.byUnit.end()) {
                const Value* bestRepair = nullptr;
                double bestRepScore = -1e18;
                for (const Value* a : actIt->second) {
                    if (ra_sparring::text(*a, "kind") != "engineer_repair") continue;
                    const SV tid = ra_sparring::text(*a, "target");
                    const auto bIt = intel.ownBuildings.find(tid);
                    if (bIt == intel.ownBuildings.end()) continue;
                    const Value& b = *bIt->second;
                    const SV bt = ra_sparring::text(b, "type");
                    const int hp = ra_sparring::num(b, "health", 100);
                    if (hp > 60) continue;
                    if (!ra_sparring::one_of(bt, {"GACNST", "GTGCAN", "GATECH", "GAWEAP", "GAREFN"})) continue;
                    const double d = dist(pos, ra_sparring::point(b));
                    if (d > 14.0) continue;
                    const double sc = (100 - hp) * 2.0 + (is_conyard_type(bt) || bt == "GTGCAN" ? 40.0 : 10.0) - d * 3.0;
                    if (sc > bestRepScore) { bestRepScore = sc; bestRepair = a; }
                }
                if (bestRepair && orders.offer(*bestRepair)) continue;
            }

            // Priority 2: Capture safe neutral CAOILD / CAAIRP (or offered safe capture)
            const Value* bestCapOffer = nullptr;
            double bestCapScore = -1e18;
            int bestCapCell = 0;
            if (const auto actIt = intel.actions.byUnit.find(uid); actIt != intel.actions.byUnit.end()) {
                for (const Value* a : actIt->second) {
                    if (ra_sparring::text(*a, "kind") != "capture") continue;
                    const SV tid = ra_sparring::text(*a, "target");
                    Point tp{};
                    SV tt{};
                    bool isNeutral = false;
                    if (const auto nIt = intel.neutralMap.find(tid); nIt != intel.neutralMap.end()) {
                        tp = ra_sparring::point(*nIt->second);
                        tt = ra_sparring::text(*nIt->second, "type");
                        isNeutral = true;
                    } else if (const auto eIt = intel.enemyMap.find(tid); eIt != intel.enemyMap.end()) {
                        tp = ra_sparring::point(*eIt->second);
                        tt = ra_sparring::text(*eIt->second, "type");
                    } else {
                        continue;
                    }
                    const int ck = cell_key(tp);
                    if (const auto cd = captureCooldown_.find(ck); cd != captureCooldown_.end() && intel.frame < cd->second) {
                        continue;
                    }
                    const double d = dist(pos, tp);
                    if (d > 42.0 || field.route_hazard(pos, tp, Travel::Land) > 40) continue;
                    const int sv = ra_sparring::site_value(tt);
                    const int cv = ra_sparring::capture_value(ra_sparring::building_facts(tt).kind);
                    const double sc = std::max(sv, cv) * 2.0 + (isNeutral ? 25.0 : 0.0) - d * 1.8;
                    if (sc > bestCapScore) {
                        bestCapScore = sc;
                        bestCapOffer = a;
                        bestCapCell = ck;
                    }
                }
            }
            if (bestCapOffer) {
                const auto flIt = captureInFlight_.find(std::string(uid));
                const bool needReissue = flIt == captureInFlight_.end() || flIt->second.siteCell != bestCapCell ||
                                         intel.frame - flIt->second.sentFrame >= 120;
                if (needReissue && orders.offer(*bestCapOffer)) {
                    captureInFlight_[std::string(uid)] = CaptureFlight{bestCapCell, intel.frame, pos, intel.frame};
                } else {
                    orders.reserve(uid);
                }
                continue;
            }

            // Walk toward nearest safe neutral oil derrick/airport
            std::optional<Point> bestSite;
            double bestSiteD = 1e18;
            for (const auto& n : view["neutralBuildings"].array()) {
                const SV nt = ra_sparring::text(n, "type");
                if (!ra_sparring::one_of(nt, {"CAOILD", "CAAIRP"})) continue;
                const Point np = ra_sparring::point(n);
                if (const auto cd = captureCooldown_.find(cell_key(np));
                    cd != captureCooldown_.end() && intel.frame < cd->second) continue;
                const double d = dist(pos, np);
                if (d < bestSiteD && d <= 46.0 && field.route_hazard(pos, np, Travel::Land) <= 40) {
                    bestSiteD = d;
                    bestSite = np;
                }
            }
            if (bestSite && bestSiteD > 1.8) {
                issue_move(u, *bestSite, false, field, orders, m, intel.frame, 1, true);
            } else if (dist(pos, intel.home) > 7.0) {
                // Keep idle engineer safe behind base
                issue_move(u, intel.home, false, field, orders, m, intel.frame, 2, true);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 4. Garrison Infantry (Urban Rush & urban map defense)
    // -------------------------------------------------------------------------
    void handle_garrison(const Value& view, TurtleIntel& intel, Orders& orders) {
        // Confirm entries & timeout failed/rejected garrison attempts
        for (auto it = garrisonInFlight_.begin(); it != garrisonInFlight_.end();) {
            if (!intel.ownUnits.contains(it->first)) {
                ++intel.neutralGarrisonOcc[it->second.postCell];
                it = garrisonInFlight_.erase(it);
            } else if (intel.frame - it->second.sentFrame > 220) {
                intel.garrisonCooldown[it->second.postCell] = intel.frame + 360;
                it = garrisonInFlight_.erase(it);
            } else {
                ++it;
            }
        }
        if (intel.garrisonPosts.empty() || intel.posture == Posture::LastStand) return;

        std::unordered_map<int, int> inFlightCount;
        for (const auto& [_, fl] : garrisonInFlight_) ++inFlightCount[fl.postCell];

        for (const auto& u : view["units"].array()) {
            if (!orders.remaining()) break;
            const SV uid = ra_sparring::text(u, "id");
            if (orders.busy(uid) || !ra_sparring::has_cap(u, "garrison")) continue;
            if (const auto sit = garrisonUnitSent_.find(std::string(uid));
                sit != garrisonUnitSent_.end() && intel.frame - sit->second < 110) {
                orders.reserve(uid);
                continue;
            }
            const Point up = ra_sparring::point(u);

            const GarrisonPost* bestPost = nullptr;
            double bestScore = -1e18;
            for (const auto& post : intel.garrisonPosts) {
                const int infl = inFlightCount[post.cell];
                if (post.occupants + infl >= post.desired || post.occupants + infl >= post.capacity) continue;
                const double d = dist(up, post.at);
                if (d > 38.0) continue;
                const double sc = post.score - d * 1.3;
                if (sc > bestScore) { bestScore = sc; bestPost = &post; }
            }
            if (bestPost && orders.request("garrison", u, bestPost->id)) {
                ++inFlightCount[bestPost->cell];
                garrisonUnitSent_[std::string(uid)] = intel.frame;
                garrisonInFlight_[std::string(uid)] = GarrisonFlight{bestPost->cell, intel.frame};
            }
        }
    }

    // -------------------------------------------------------------------------
    // 5. Limited Recon (ADOG scouting + cautious probe if enemy base unfound)
    // -------------------------------------------------------------------------
    void handle_recon(const Value& view, const TurtleIntel& intel, Field& field, Orders& orders) {
        std::vector<const Value*> dogs;
        for (const auto& u : view["units"].array()) {
            const SV uid = ra_sparring::text(u, "id");
            const SV ut = ra_sparring::text(u, "type");
            if (!orders.busy(uid) && (ut == "ADOG" || ut == "DOG")) dogs.push_back(&u);
        }

        // First dog patrols/sweeps fog frontiers to discover ore, expansions, oils, & enemy axis;
        // second dog (if any) guards base exits against spies/engineers/infantry.
        for (std::size_t i = 0; i < dogs.size() && orders.remaining(); ++i) {
            const Value& dog = *dogs[i];
            const SV uid = ra_sparring::text(dog, "id");
            const Point pos = ra_sparring::point(dog);
            auto& m = mem_[std::string(uid)];

            // Attack nearby enemy infantry / saboteur immediately
            const Value* nearInf = nullptr;
            double nearD = 12.0;
            for (const auto& e : view["enemies"].array()) {
                if (ra_sparring::text(e, "category") != "infantry") continue;
                const double d = dist(pos, ra_sparring::point(e));
                if (d < nearD) { nearD = d; nearInf = &e; }
            }
            if (nearInf) {
                issue_attack_or_approach(dog, *nearInf, intel, field, orders, m, false);
                continue;
            }

            if (i == 0 && !intel.threat.heavyAssault) {
                // Limited recon via Field::hole_probe or Field::sweep(recon=true)
                std::optional<Point> probe = field.hole_probe(pos);
                if (!probe) probe = field.sweep(pos, Travel::Land, uid, !intel.enemyCore.has_value());
                if (probe && field.hazard(*probe, Travel::Land) <= 45) {
                    issue_move(dog, *probe, false, field, orders, m, intel.frame, 0, true);
                    continue;
                }
            }
            // Guard home exit / choke
            const Point guardPt = intel.baseExits.empty() ? intel.primaryChoke : intel.baseExits[i % intel.baseExits.size()];
            if (dist(pos, guardPt) > 4.5) {
                issue_move(dog, guardPt, false, field, orders, m, intel.frame, 1, true);
            } else {
                orders.request("guard", dog);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 6. Unstationed GGI Positioning (pairs with shared Deployment)
    // -------------------------------------------------------------------------
    void handle_ggis(const Value& view, const TurtleIntel& intel, const Field& field,
                     const Deployment& deployment, Orders& orders, std::vector<Point>& claimed) {
        std::vector<Point> posts;
        posts.push_back(toward(intel.home, intel.primaryChoke, std::max(3.0, dist(intel.home, intel.primaryChoke) - 2.0)));
        if (intel.activeMine && dist(intel.home, *intel.activeMine) <= 24.0) {
            posts.push_back(toward(*intel.activeMine, intel.enemyAxis, 3.0));
        }
        if (intel.expandYard) {
            posts.push_back(toward(*intel.expandYard, intel.enemyAxis, 4.5));
        }
        for (Point c : intel.baseExits) {
            if (posts.size() < 4 && dist(c, posts.front()) >= 5.0) posts.push_back(c);
        }

        std::size_t idx = 0;
        for (const auto& u : view["units"].array()) {
            if (!orders.remaining()) break;
            const SV uid = ra_sparring::text(u, "id");
            const SV ut = ra_sparring::text(u, "type");
            if (ut != "GGI" || orders.busy(uid) || deployment.stationed(uid)) continue;
            const Point pos = ra_sparring::point(u);
            auto& m = mem_[std::string(uid)];

            // Avoid standing in Desolator radiation if a DESO is right next to us
            const Value* nearDeso = nullptr;
            for (const auto& e : view["enemies"].array()) {
                if (ra_sparring::text(e, "type") == "DESO" && dist(pos, ra_sparring::point(e)) <= 7.0) {
                    nearDeso = &e;
                    break;
                }
            }
            if (nearDeso) {
                const Point back = toward(pos, intel.home, 5.0);
                issue_move(u, back, false, field, orders, m, intel.frame, 0, false);
                continue;
            }

            const Point anchor = posts[idx++ % posts.size()];
            const Point slot = field.formation_post(anchor, intel.enemyAxis, pos, static_cast<int>(idx), 1, claimed);
            if (dist(pos, slot) > 3.5) {
                issue_move(u, slot, true, field, orders, m, intel.frame, 0, true);
            } else {
                // Shoot any armor/air/infantry within range or hold guard so Deployment triggers cleanly
                const Value* bestFoe = nullptr;
                double bestD = 9.5;
                for (const auto& e : view["enemies"].array()) {
                    const double d = dist(pos, ra_sparring::point(e));
                    if (d < bestD && ra_sparring::effect(ra_sparring::facts("GGI"),
                                                         ra_sparring::text(e, "type"),
                                                         ra_sparring::text(e, "category")) > 0) {
                        bestD = d;
                        bestFoe = &e;
                    }
                }
                if (bestFoe) {
                    issue_attack_or_approach(u, *bestFoe, intel, field, orders, m, true);
                } else {
                    orders.request("guard", u);
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 7. Mobile Force: Expand Escort + Rear Guard QRF + Timed Mech Siege Push
    // -------------------------------------------------------------------------
    double score_target(const Value& unit, const Value& enemy, const TurtleIntel& intel,
                        const UnitMem& m, bool isPushGroup) const {
        const SV ut = ra_sparring::text(unit, "type");
        const SV et = ra_sparring::text(enemy, "type");
        const SV ecat = ra_sparring::text(enemy, "category");
        const auto& uf = ra_sparring::facts(ut);
        const int eff = ra_sparring::effect(uf, et, ecat);
        if (eff <= 0) return -1e9;

        const Point up = ra_sparring::point(unit);
        const Point ep = ra_sparring::point(enemy);
        const double gap = dist(up, ep);
        const double range = entity_range(ut, ra_sparring::text(unit, "category"));
        const int hp = ra_sparring::num(enemy, "health", 100);
        const auto& ef = entity_facts(et, ecat);

        double sc = eff * 42.0 + (100 - hp) * 0.45 - std::max(0.0, gap - range) * 3.8;
        if (m.lock.matches(enemy)) sc += 22.0;

        // Role-specific target priorities
        if (ut == "FV") {
            if (is_air_entity(enemy)) sc += 75.0; // Priority #1: shoot down Kirov/Siege Chopper/Jumpjet!
            if (et == "DRON" || et == "DESO") sc += 48.0;
            if (ecat == "infantry") sc += 18.0;
        } else if (ut == "SREF") {
            // Prism Tank excels at dismantling defenses, garrisons, power & production from range 10
            if (ecat == "building") {
                sc += 34.0 + ra_sparring::kill_value(et) * 1.1;
                if (ef.kind == "defense") sc += 28.0;
                if (ra_sparring::num(enemy, "occupants") > 0) sc += 32.0;
            }
            if (et == "DESO") sc += 30.0;
        } else if (ut == "MGTK") {
            // Mirage Tank shreds armor, Desolators, and artillery
            if (ecat == "vehicle" && !is_miner_type(et)) sc += 32.0;
            if (et == "DESO" || is_artillery_type(et)) sc += 36.0;
        } else {
            if (is_artillery_type(et)) sc += 36.0;
            if (et == "DRON" || is_saboteur_type(et)) sc += 30.0;
            if (ecat == "vehicle" && !is_miner_type(et)) sc += 18.0;
        }

        if (!isPushGroup) {
            // QRF / Rear Guard strongly prioritizes enemies closest to home, mine, or expansion
            double dAsset = dist(ep, intel.home);
            if (intel.activeMine) dAsset = std::min(dAsset, dist(ep, *intel.activeMine));
            if (intel.expandYard) dAsset = std::min(dAsset, dist(ep, *intel.expandYard));
            sc += std::max(0.0, 24.0 - dAsset) * 2.2;
        } else if (ecat == "building") {
            sc += ra_sparring::kill_value(et) * 0.65;
        }
        return sc;
    }

    void handle_mobile_force(const Value& view, const ra_arena::TerrainGrid& grid,
                             const TurtleIntel& intel, Field& field, Orders& orders,
                             std::optional<Point> expandMcvPos, std::vector<Point>& claimed) {
        std::vector<const Value*> combatUnits;
        for (const auto& u : view["units"].array()) {
            const SV uid = ra_sparring::text(u, "id");
            const SV ut = ra_sparring::text(u, "type");
            if (orders.busy(uid) || !is_mobile_combat(u)) continue;
            if (ut == "ADOG" || ut == "DOG" || ut == "GGI") continue;
            combatUnits.push_back(&u);
        }
        if (combatUnits.empty()) return;

        // Partition units cleanly into: Expand Escort, Harvester Escort, Counter-Raid, Rear Guard, and Siege Push Group
        std::unordered_set<SV> escortIds;
        std::unordered_set<SV> minerEscortIds;
        std::unordered_set<SV> raidIds;
        std::unordered_set<SV> pushIds;

        // 7A. Assign up to 2 mobile escorts when an expansion MCV is traveling
        if (expandMcvPos && !intel.threat.heavyAssault) {
            std::vector<const Value*> escCands = combatUnits;
            std::stable_sort(escCands.begin(), escCands.end(), [&](const Value* a, const Value* b) {
                const bool aSref = ra_sparring::text(*a, "type") == "SREF";
                const bool bSref = ra_sparring::text(*b, "type") == "SREF";
                if (aSref != bSref) return !aSref; // Prefer MTNK/FV/MGTK over slow SREF for MCV escort
                return dist(ra_sparring::point(*a), *expandMcvPos) < dist(ra_sparring::point(*b), *expandMcvPos);
            });
            for (std::size_t i = 0; i < escCands.size() && i < 2; ++i) {
                escortIds.insert(ra_sparring::text(*escCands[i], "id"));
            }
        }

        // 7A-2. OpenRA Turtle Harvester Escort: guard the most exposed harvester mining away from home
        std::optional<Point> exposedMinerPos;
        double maxMinerDist = 13.0;
        for (const auto& u : view["units"].array()) {
            if (!is_miner_type(ra_sparring::text(u, "type"))) continue;
            const Point mp = ra_sparring::point(u);
            const double dm = dist(mp, intel.home);
            if (dm > maxMinerDist && dm <= 42.0) {
                maxMinerDist = dm;
                exposedMinerPos = mp;
            }
        }
        if (exposedMinerPos && !intel.threat.heavyAssault && combatUnits.size() >= 2) {
            const Value* bestGuard = nullptr;
            double bestD = 1e18;
            for (const Value* u : combatUnits) {
                const SV uid = ra_sparring::text(*u, "id");
                const SV ut = ra_sparring::text(*u, "type");
                if (escortIds.contains(uid) || ut == "SREF") continue;
                const double d = dist(ra_sparring::point(*u), *exposedMinerPos) - (ut == "FV" || ut == "MTNK" ? 4.0 : 0.0);
                if (d < bestD) { bestD = d; bestGuard = u; }
            }
            if (bestGuard) minerEscortIds.insert(ra_sparring::text(*bestGuard, "id"));
        }

        // 7A-3. krasi0 Counter-Harass: when stable in Hold/Expand with >=5 mobile units, raid exposed enemy miners/expansions
        std::optional<Point> raidTarget;
        if ((intel.posture == Posture::Hold || intel.posture == Posture::Expand) &&
            !intel.threat.underAttack && combatUnits.size() >= 5) {
            double bestRaidSc = -1e18;
            for (const auto& e : view["enemies"].array()) {
                const SV et = ra_sparring::text(e, "type");
                const SV ecat = ra_sparring::text(e, "category");
                const Point ep = ra_sparring::point(e);
                const bool isMiner = is_miner_type(et);
                const bool outlyingBldg = (ecat == "building") &&
                    (!intel.enemyCore || dist(ep, *intel.enemyCore) >= 12.0) &&
                    ra_sparring::one_of(ra_sparring::building_facts(et).kind, {"refinery", "conyard", "economy", "power"});
                if (!isMiner && !outlyingBldg) continue;
                if (field.hazard(ep, Travel::Land) > 55) continue;
                const double sc = (isMiner ? 60.0 : 45.0) - dist(intel.home, ep) * 0.6;
                if (sc > bestRaidSc) { bestRaidSc = sc; raidTarget = ep; }
            }
            if (raidTarget) {
                std::vector<const Value*> raidCands;
                for (const Value* u : combatUnits) {
                    const SV uid = ra_sparring::text(*u, "id");
                    const SV ut = ra_sparring::text(*u, "type");
                    if (escortIds.contains(uid) || minerEscortIds.contains(uid) || ut == "SREF") continue;
                    raidCands.push_back(u);
                }
                std::stable_sort(raidCands.begin(), raidCands.end(), [&](const Value* a, const Value* b) {
                    return dist(ra_sparring::point(*a), *raidTarget) < dist(ra_sparring::point(*b), *raidTarget);
                });
                for (std::size_t i = 0; i < raidCands.size() && i < 2; ++i) {
                    raidIds.insert(ra_sparring::text(*raidCands[i], "id"));
                }
            }
        }

        // 7B. In Advance posture, partition into Siege Push Group while RETAINING a Rear Guard!
        if (intel.posture == Posture::Advance || intel.posture == Posture::LastStand) {
            std::vector<const Value*> pool;
            for (const Value* u : combatUnits) {
                const SV uid = ra_sparring::text(*u, "id");
                if (!escortIds.contains(uid) && !minerEscortIds.contains(uid)) pool.push_back(u);
            }
            const int totalPool = static_cast<int>(pool.size());
            // Retain ~30% (min 2 units when pool >= 5, 0 in LastStand) as Rear Guard
            const int retainCount = (intel.posture == Posture::LastStand)
                ? 0
                : (totalPool >= 5 ? std::max(2, totalPool * 3 / 10) : 0);

            // Rank candidates for Rear Guard: prefer MTNK/FV closest to home/expansion, NEVER keep SREF in rear
            std::stable_sort(pool.begin(), pool.end(), [&](const Value* a, const Value* b) {
                auto guardFit = [&](const Value* u) {
                    const SV t = ra_sparring::text(*u, "type");
                    double s = -dist(ra_sparring::point(*u), intel.home);
                    if (t == "SREF") s -= 200.0;
                    else if (t == "MGTK") s -= 30.0;
                    else if (t == "MTNK" || t == "FV") s += 25.0;
                    return s;
                };
                return guardFit(a) > guardFit(b);
            });
            for (int i = retainCount; i < totalPool; ++i) {
                pushIds.insert(ra_sparring::text(*pool[i], "id"));
            }
        }

        // Compute Push Group centroid & cohesion to avoid trickling into enemy defenses
        Point pushCenter = intel.stagingPost;
        double pushSpread = 0.0;
        int pushCount = 0;
        if (!pushIds.empty()) {
            long long sx = 0, sy = 0;
            for (const Value* u : combatUnits) {
                if (pushIds.contains(ra_sparring::text(*u, "id"))) {
                    const Point p = ra_sparring::point(*u);
                    sx += p.x; sy += p.y; ++pushCount;
                }
            }
            if (pushCount > 0) {
                pushCenter = {static_cast<int>(sx / pushCount), static_cast<int>(sy / pushCount)};
                for (const Value* u : combatUnits) {
                    if (pushIds.contains(ra_sparring::text(*u, "id"))) {
                        pushSpread += dist(ra_sparring::point(*u), pushCenter);
                    }
                }
                pushSpread /= pushCount;
            }
        }
        const Point pushObjective = intel.enemyCore.value_or(
            intel.best_enemy_building(pushCenter).value_or(intel.enemyAxis));
        const bool pushRegroup = pushCount >= 4 && pushSpread > 10.5 && dist(pushCenter, pushObjective) > 16.0;

        // Locate own GADEPT (Service Depot) for pulling back damaged tech armor
        std::optional<Point> depotPos;
        for (const auto& b : view["buildings"].array()) {
            if (ra_sparring::text(b, "type") == intel.family->depot) {
                depotPos = ra_sparring::point(b);
                break;
            }
        }

        int guardOrdinal = 0;
        int pushOrdinal = 0;

        for (const Value* uPtr : combatUnits) {
            if (!orders.remaining()) break;
            const Value& u = *uPtr;
            const SV uid = ra_sparring::text(u, "id");
            const SV ut = ra_sparring::text(u, "type");
            const Point pos = ra_sparring::point(u);
            const int hp = ra_sparring::num(u, "health", 100);
            auto& m = mem_[std::string(uid)];

            const bool isEscort = escortIds.contains(uid);
            const bool isMinerEscort = minerEscortIds.contains(uid);
            const bool isRaider = raidIds.contains(uid);
            const bool isPush = pushIds.contains(uid);
            const bool isPrism = (ut == "SREF");
            const bool isMirage = (ut == "MGTK");
            const bool isExpensive = isPrism || isMirage || ut == "BFRT";

            // Damaged valuable tech units retreat to depot / behind cannons to stay alive!
            if (intel.posture != Posture::LastStand &&
                ((isExpensive && hp <= 40) || (!isExpensive && hp <= 25 && dist(pos, intel.home) > 10.0))) {
                const Point safePt = depotPos.value_or(toward(intel.home, intel.enemyAxis, -3.0));
                if (dist(pos, safePt) > 3.5) {
                    issue_move(u, safePt, false, field, orders, m, intel.frame, 1, true);
                    continue;
                }
            }

            // Prism Tank standoff kite: if enemy armor closes inside 5.5 cells, step back behind screen!
            if (isPrism) {
                const Value* closeThreat = nullptr;
                double minD = 5.5;
                for (const auto& e : view["enemies"].array()) {
                    const SV ecat = ra_sparring::text(e, "category");
                    if (ecat == "building" || is_air_entity(e) || is_miner_type(ra_sparring::text(e, "type"))) continue;
                    const double d = dist(pos, ra_sparring::point(e));
                    if (d < minD) { minD = d; closeThreat = &e; }
                }
                if (closeThreat) {
                    const Point away = toward(pos, intel.home, 4.5);
                    if (issue_move(u, away, false, field, orders, m, intel.frame, 0, false)) continue;
                }
            }

            // Pick best visible enemy within role leash
            const double leash = (isPush || isRaider) ? 28.0 : (isEscort || isMinerEscort ? 16.0 : (intel.threat.underAttack ? 26.0 : 18.0));
            const Value* bestEnemy = nullptr;
            double bestScore = -1e8;
            for (const auto& e : view["enemies"].array()) {
                const Point ep = ra_sparring::point(e);
                const double dUnit = dist(pos, ep);
                if (dUnit > leash) continue;
                // Rear Guard / QRF respects defensive perimeter, but sallies further to snipe enemy artillery!
                if (!isPush && !isEscort && !isRaider && !isMinerEscort) {
                    const double dHome = dist(ep, intel.home);
                    const double dMine = intel.activeMine ? dist(ep, *intel.activeMine) : 999.0;
                    const double dExp = intel.expandYard ? dist(ep, *intel.expandYard) : 999.0;
                    const bool isArty = is_artillery_type(ra_sparring::text(e, "type"));
                    const double maxPerimeter = isArty ? 34.0 : 23.0;
                    if (std::min({dHome, dMine, dExp}) > maxPerimeter) continue;
                    if (!isArty && field.hazard(ep, Travel::Land) > 90 && dHome > 16.0) continue;
                }
                const double sc = score_target(u, e, intel, m, isPush || isRaider);
                if (sc > bestScore) { bestScore = sc; bestEnemy = &e; }
            }

            if (bestEnemy) {
                const bool standoff = isPrism || (isMirage && !isPush);
                if (issue_attack_or_approach(u, *bestEnemy, intel, field, orders, m, standoff)) continue;
            }

            // No immediate combat target -> execute role movement / formation
            if (isEscort && expandMcvPos) {
                const Point escGoal = intel.expansionTarget
                    ? toward(*expandMcvPos, *intel.expansionTarget, 4.0)
                    : *expandMcvPos;
                if (dist(pos, escGoal) > 4.5) {
                    issue_move(u, escGoal, true, field, orders, m, intel.frame, 2, true);
                } else {
                    orders.request("guard", u);
                }
            } else if (isMinerEscort && exposedMinerPos) {
                const Point guardPt = toward(*exposedMinerPos, intel.enemyAxis, 3.0);
                if (dist(pos, guardPt) > 4.5) {
                    issue_move(u, guardPt, true, field, orders, m, intel.frame, 1, true);
                } else {
                    if (!orders.request("guard_cell", u, guardPt)) orders.request("guard", u);
                }
            } else if (isRaider && raidTarget) {
                if (dist(pos, *raidTarget) > 4.0) {
                    issue_move(u, *raidTarget, true, field, orders, m, intel.frame, 2, true);
                } else {
                    orders.request("guard", u);
                }
            } else if (isPush) {
                // If enemy base hasn't been spotted yet, sweep fog with 1 fast unit while rest stage
                Point goal = pushRegroup ? intel.stagingPost : pushObjective;
                if (!intel.enemyCore.has_value() && view["enemies"].array().empty()) {
                    if (pushOrdinal == 0) {
                        if (auto sw = field.sweep(pos, Travel::Land, uid, false)) goal = *sw;
                    } else {
                        goal = intel.stagingPost;
                    }
                }
                const int rearOffset = isPrism ? 4 : (ut == "FV" ? 2 : 0);
                const Point formGoal = dist(pos, goal) <= 14.0
                    ? field.formation_post(goal, intel.enemyAxis, pos, pushOrdinal, rearOffset, claimed)
                    : goal;
                ++pushOrdinal;
                if (m.stallTicks >= 6 && try_breach_wall(view, u, intel, grid, orders, goal)) continue;
                if (dist(pos, formGoal) > 3.5) {
                    issue_move(u, formGoal, true, field, orders, m, intel.frame, isPrism ? 7 : 2, true);
                } else {
                    orders.request("guard", u);
                }
            } else {
                // Ketroc Rear Guard / QRF: cover active threat, expansion, mine, and primary choke!
                Point post = intel.rearGuardPost;
                if (intel.threat.primaryThreatPos) {
                    post = toward(intel.home, *intel.threat.primaryThreatPos,
                                  std::min(14.0, dist(intel.home, *intel.threat.primaryThreatPos)));
                } else if (intel.expandYard && (guardOrdinal % 3 == 2)) {
                    post = toward(*intel.expandYard, intel.enemyAxis, 5.0);
                } else if (intel.activeMine && (guardOrdinal % 3 == 1) && dist(intel.home, *intel.activeMine) <= 24.0) {
                    post = toward(*intel.activeMine, intel.enemyAxis, 3.5);
                }
                const int rearOffset = isPrism ? 3 : 1;
                const Point slot = field.formation_post(post, intel.enemyAxis, pos, guardOrdinal++, rearOffset, claimed);
                if (dist(pos, slot) > 3.5) {
                    issue_move(u, slot, true, field, orders, m, intel.frame, 0, true);
                } else {
                    if (!orders.request("guard_cell", u, slot)) orders.request("guard", u);
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 8. Harvester Protection & Emergency Cashout
    // -------------------------------------------------------------------------
    void handle_miners(const Value& view, const TurtleIntel& intel, Orders& orders) {
        std::vector<const Value*> refs;
        for (const auto& b : view["buildings"].array()) {
            if (ra_sparring::text(b, "type") == intel.family->refinery) refs.push_back(&b);
        }
        if (refs.empty()) return;

        // Clear cashout latch
        if (!cashoutMinerId_.empty()) {
            if (!intel.ownUnits.contains(cashoutMinerId_) || intel.frame - cashoutSentFrame_ >= 480 ||
                intel.eco.credits > cashoutCreditsSnap_) {
                cashoutMinerId_.clear();
            }
        }

        for (const auto& u : view["units"].array()) {
            if (!orders.remaining()) break;
            const SV uid = ra_sparring::text(u, "id");
            const SV ut = ra_sparring::text(u, "type");
            if (!is_miner_type(ut) || orders.busy(uid)) continue;
            const Point pos = ra_sparring::point(u);

            // If strapped for cash and miner has cargo, cash out early at nearest refinery
            if (intel.eco.ecoStrapped && cashoutMinerId_.empty() && intel.eco.miners <= 2 &&
                u["cargo"].is_number() && ra_sparring::num(u, "cargo") >= 2 &&
                ra_sparring::has_cap(u, "enter")) {
                const Value* bestRef = nullptr;
                double bestD = 1e18;
                for (const Value* r : refs) {
                    const double d = dist(pos, ra_sparring::point(*r));
                    if (d < bestD) { bestD = d; bestRef = r; }
                }
                if (bestRef && bestD > 5.0) {
                    if (const Value* enterOffer = find_unit_action(intel.actions, uid, "enter", ra_sparring::text(*bestRef, "id"));
                        enterOffer && orders.offer(*enterOffer)) {
                        cashoutMinerId_ = std::string(uid);
                        cashoutSentFrame_ = intel.frame;
                        cashoutCreditsSnap_ = intel.eco.credits;
                        continue;
                    }
                }
            }

            // Ketroc safe-patch switch: if enemies are harassing this miner and a safer activeMine exists, redirect immediately
            bool harassed = false;
            for (const auto& e : view["enemies"].array()) {
                if (ra_sparring::text(e, "category") != "building" && dist(pos, ra_sparring::point(e)) <= 10.0) {
                    harassed = true;
                    break;
                }
            }
            auto& m = mem_[std::string(uid)];
            const bool switchSafeMine = harassed && intel.activeMine && dist(pos, *intel.activeMine) > 12.0 &&
                                        intel.frame - m.lastCmdFrame >= 64;
            if (switchSafeMine ||
                (intel.frame - m.lastCmdFrame >= 180 &&
                 (m.stallTicks >= 8 || (intel.activeMine && dist(pos, *intel.activeMine) > 18.0 &&
                                        u["cargo"].is_number() && ra_sparring::num(u, "cargo") == 0)))) {
                if (const auto actIt = intel.actions.byUnit.find(uid); actIt != intel.actions.byUnit.end()) {
                    const Value* bestHarv = nullptr;
                    double bestSc = -1e18;
                    for (const Value* a : actIt->second) {
                        if (ra_sparring::text(*a, "kind") != "harvest") continue;
                        const Point hp = ra_sparring::point(*a);
                        const double sc = (intel.activeMine ? -dist(hp, *intel.activeMine) * 2.0 : -dist(hp, intel.home)) -
                                          (intel.knownOre.contains(cell_key(hp)) && intel.knownOre.at(cell_key(hp)) == 2 ? -12.0 : 0.0);
                        if (sc > bestSc) { bestSc = sc; bestHarv = a; }
                    }
                    if (bestHarv && orders.offer(*bestHarv)) m.lastCmdFrame = intel.frame;
                }
            }
        }
    }

public:
    void reset() { *this = TurtleTactics{}; }

    void execute(const Value& view, const ra_arena::TerrainGrid& grid, TurtleIntel& intel,
                 Field& field, const Deployment& deployment, Orders& orders) {
        if (intel.frame < lastFrame_) reset();
        lastFrame_ = intel.frame;

        update_memory(view, intel);

        // 1. MCV deployment (starting MCV + OpenRA separate Expansion MCV)
        const auto expandMcvPos = handle_mcvs(view, grid, intel, field, orders);

        // 2. Urgent backdoor / saboteur / drone defense
        if (orders.remaining()) handle_backdoor(view, intel, field, orders);

        // 3. Engineers (oil derricks & critical building repair)
        if (orders.remaining()) handle_engineers(view, intel, field, orders);

        // 4. Garrison infantry into urban/choke buildings
        if (orders.remaining()) handle_garrison(view, intel, orders);

        // 5. Unstationed GGI positioning (shared Deployment already reserved stationed GGIs)
        std::vector<Point> claimed;
        if (orders.remaining()) handle_ggis(view, intel, field, deployment, orders, claimed);

        // 6. Mobile force: Expand escort, Ketroc QRF / Rear Guard, and krasi0 Timed Mech Push
        if (orders.remaining()) handle_mobile_force(view, grid, intel, field, orders, expandMcvPos, claimed);

        // 7. Limited recon (ADOG)
        if (orders.remaining()) handle_recon(view, intel, field, orders);

        // 8. Harvester cashout & redirection
        if (orders.remaining()) handle_miners(view, intel, orders);

        // 9. Keep producer rally points clear of aprons
        if (orders.remaining()) field.rally_producer(view, orders);
    }
};

} // namespace ra_turtle

#endif
