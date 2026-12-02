#ifndef RA_SPARRING_IRON_AIR_NAVAL_HPP
#define RA_SPARRING_IRON_AIR_NAVAL_HPP

#include "iron_types.hpp"

namespace ra_iron {

struct AirThreat {
    Point p{};
    double range = 6.0;
    double power = 0.0;
    bool mobile = true;
};

struct AirThreatMap {
    std::vector<AirThreat> threats;

    void build(const Value& view, const std::unordered_map<int, EnemyBldg>& enemyBldgs) {
        threats.clear();
        std::unordered_set<int> seenCells;
        for (const auto& e : view["enemies"].array()) {
            const auto& s = spec(e);
            if (s.vs[3] <= 0 || s.range <= 0.0) continue;
            const Point p = point(e);
            const bool mobile = text(e, "category") != "building";
            const double w = static_cast<double>(s.vs[3]) * (mobile ? (0.55 + hp(e) / 180.0) : 1.5);
            threats.push_back({p, s.range, w, mobile});
            if (!mobile) seenCells.insert(cell_key(p));
        }
        for (const auto& [key, b] : enemyBldgs) {
            if (seenCells.contains(key)) continue;
            const auto& s = building_facts(b.type);
            if (s.vs[3] > 0 && s.range > 0.0) {
                threats.push_back({b.p, s.range, static_cast<double>(s.vs[3]) * 1.5, false});
            }
        }
    }

    double point_danger(Point at) const {
        double total = 0.0;
        for (const auto& t : threats) {
            const double r = t.range + 2.5;
            if (dist2(at, t.p) <= r * r) total += t.power;
        }
        return total;
    }

    double corridor_danger(Point from, Point to) const {
        const double dx = static_cast<double>(to.x - from.x);
        const double dy = static_cast<double>(to.y - from.y);
        const double len2 = std::max(1.0, dx * dx + dy * dy);
        double wear = 0.0;
        for (const auto& t : threats) {
            const double proj = std::clamp(((t.p.x - from.x) * dx + (t.p.y - from.y) * dy) / len2, 0.0, 1.0);
            const double cx = from.x + proj * dx;
            const double cy = from.y + proj * dy;
            const double ox = static_cast<double>(t.p.x) - cx;
            const double oy = static_cast<double>(t.p.y) - cy;
            const double routeR = t.range + (t.mobile ? 1.0 : 2.0);
            const double endR = t.range + 3.5;
            const double endD2 = static_cast<double>(dist2(t.p, to));
            if (ox * ox + oy * oy <= routeR * routeR || endD2 <= endR * endR) {
                wear += t.power * (t.mobile ? 1.0 : 1.8);
            }
        }
        return wear;
    }
};

struct SortieState {
    std::unordered_map<int, InflightStrike> inflight;
    int kills = 0;
    int losses = 0;

    static int pad_hit(SV type) {
        if (type == "BEAG") return 200;
        if (type == "ORCA") return 150;
        return 0;
    }

    static int cooldown_for(int dist) {
        return 150 + std::min(500, dist * 5);
    }

    void update(const Value& view, int clock, const std::unordered_map<int, EnemyBldg>& enemyBldgs) {
        std::unordered_set<SV> visibleEnemies;
        for (const auto& e : view["enemies"].array()) visibleEnemies.insert(text(e, "id"));

        for (auto it = inflight.begin(); it != inflight.end();) {
            auto& inf = it->second;
            if (!inf.counted && clock - inf.launchedFrame >= 24 && clock <= inf.untilFrame) {
                const bool stillThere = inf.isBldg ? enemyBldgs.contains(it->first) : false;
                if (inf.isBldg && !stillThere) {
                    ++kills;
                    inf.counted = true;
                }
            }
            if (clock > inf.untilFrame) it = inflight.erase(it);
            else ++it;
        }
    }

    void record_launch(int clock, const Value& actor, Point targetPos, bool isBldg) {
        const int dist = static_cast<int>(distance(point(actor), targetPos));
        const int hit = pad_hit(text(actor, "type"));
        const int key = cell_key(targetPos);
        const int untilF = clock + cooldown_for(dist) + 120;
        auto& inf = inflight[key];
        if (clock <= inf.untilFrame) {
            inf.dmg += hit;
            inf.untilFrame = std::max(inf.untilFrame, untilF);
        } else {
            inf = {hit, untilF, clock, isBldg, false};
        }
    }
};

inline double sortie_target_value(const Value& e, Point home, const std::unordered_map<int, EnemyBldg>& enemyBldgs) {
    const SV type = text(e, "type");
    const auto& s = spec(e);
    double v = 0.0;
    if (text(e, "category") == "building") {
        const int kv = kill_value(type);
        v = (kv > 0 ? kv : 8) * 3.0 + (s.cost > 0 ? s.cost : 800) / 120.0;
        if (s.kind == "defense" && s.powered) v += 26.0;
        if (s.kind == "production") {
            int sameCount = 0;
            for (const auto& [_, b] : enemyBldgs) if (b.type == type) ++sameCount;
            if (sameCount <= 1) v += 40.0;
        }
    } else {
        v = (s.cost > 0 ? s.cost : 400) / 120.0;
        if (type == "TNKD" || type == "TTNK") v += 34.0;
        else if (s.role == "artillery") v += 22.0;
        else if (s.role == "miner") v += 14.0;
        else if (s.role == "mcv") v += 30.0;
        if (s.vs[3] > 0) v += 10.0;
    }
    if (dist2(point(e), home) <= 900) v += 25.0;
    return v;
}

inline void add_sortie_bids(const Value& view, int tick, int clock, Point home,
                            const std::unordered_map<std::string, Memory>& memory,
                            const ActionIndex& actions, const AirThreatMap& aaMap,
                            const SortieState& sortie, const std::unordered_map<int, EnemyBldg>& enemyBldgs,
                            int intrudersCount, Field& field, std::vector<Bid>& bids) {
    std::vector<const Value*> readyPlanes;
    for (const auto& u : view["units"].array()) {
        const SV type = text(u, "type");
        if (SortieState::pad_hit(type) <= 0) continue;
        const auto it = memory.find(std::string(text(u, "id")));
        if (it == memory.end()) continue;
        if (clock >= it->second.rearmUntilFrame) readyPlanes.push_back(&u);
    }
    if (readyPlanes.empty()) return;

    struct Cand {
        const Value* enemy;
        double effHp;
        double score;
        std::vector<std::pair<const Value*, const Value*>> offers; // (plane, attackAction)
    };
    std::vector<Cand> cands;
    for (const auto& e : view["enemies"].array()) {
        if (air_unit(e)) continue;
        const SV eid = text(e, "id");
        std::vector<std::pair<const Value*, const Value*>> offers;
        for (const auto* u : readyPlanes) {
            if (const Value* act = find_action(actions, text(*u, "id"), "attack", eid)) {
                offers.emplace_back(u, act);
            }
        }
        if (offers.empty()) continue;
        double eff = unit_max_hp(e) * hp(e) / 100.0;
        if (const auto infIt = sortie.inflight.find(cell_key(point(e))); infIt != sortie.inflight.end()) {
            eff -= infIt->second.dmg;
        }
        if (eff <= 0.0) continue;
        double val = sortie_target_value(e, home, enemyBldgs) - distance(point(e), home) * 0.15;
        if (intrudersCount >= 3 && dist2(point(e), home) > 1156) val -= 90.0;
        if (val > 0.0) cands.push_back({&e, eff, val, std::move(offers)});
    }
    std::stable_sort(cands.begin(), cands.end(), [](const Cand& a, const Cand& b) {
        return a.score > b.score;
    });

    std::unordered_set<SV> reservedPlanes;
    for (std::size_t ci = 0; ci < cands.size() && ci < 20; ++ci) {
        const auto& c = cands[ci];
        std::vector<std::pair<const Value*, const Value*>> pool;
        for (const auto& pair : c.offers) {
            if (!reservedPlanes.contains(text(*pair.first, "id"))) pool.push_back(pair);
        }
        if (pool.empty()) continue;

        std::stable_sort(pool.begin(), pool.end(), [](const auto& a, const auto& b) {
            const int ha = SortieState::pad_hit(text(*a.first, "type"));
            const int hb = SortieState::pad_hit(text(*b.first, "type"));
            if (ha != hb) return ha > hb;
            return hp(*a.first) > hp(*b.first);
        });

        int need = 0, dmg = 0;
        double minPlaneHp = 1e9;
        for (const auto& [plane, _] : pool) {
            if (dmg >= c.effHp || need >= 4) break;
            ++need;
            dmg += SortieState::pad_hit(text(*plane, "type"));
            minPlaneHp = std::min(minPlaneHp, unit_max_hp(*plane) * hp(*plane) / 100.0);
        }
        if (need == 0) continue;

        const double wear = aaMap.corridor_danger(home, point(*c.enemy)) * 18.0;
        const bool canKill = dmg >= c.effHp;
        const bool safeSingleChip = (wear <= 1.0 && c.score >= 12.0);
        const bool groupChip = (!canKill && pool.size() >= 2 && c.score >= 55.0 && dmg >= c.effHp * 0.6);
        if (!canKill && !safeSingleChip && !groupChip) continue;

        const double hpBudget = minPlaneHp * 0.9;
        const double riskCost = (wear / std::max(1.0, unit_max_hp(*pool[0].first))) * 1200.0 * need;
        const double gain = c.score * 40.0;
        if (wear > 1.0 && (wear >= hpBudget || gain <= riskCost * 1.2)) continue;

        const bool defendingHome = dist2(point(*c.enemy), home) <= 900;
        const int prio = (defendingHome ? 985 : 930) + std::min(40, static_cast<int>(c.score));
        for (int i = 0; i < need; ++i) {
            const Value* plane = pool[i].first;
            const Value* act = pool[i].second;
            const auto it = memory.find(std::string(text(*plane, "id")));
            if (it != memory.end() && tick - it->second.sent < 3) continue;
            reservedPlanes.insert(text(*plane, "id"));
            Bid bid;
            bid.priority = prio;
            bid.action = act;
            bid.actor = plane;
            bid.target = c.enemy;
            bid.destination = point(*c.enemy);
            bid.mode = Sortie;
            bid.isSortie = true;
            bids.push_back(std::move(bid));
        }
    }
    for (const auto* plane : readyPlanes) {
        const SV id = text(*plane, "id");
        if (reservedPlanes.contains(id) || tick - memory.at(std::string(id)).sent < 17) continue;
        const Point from = point(*plane);
        Point goal = from;
        double nearest = 1e9;
        for (const auto& [key, site] : enemyBldgs) {
            (void)key;
            if (site.seenFrame == clock) continue;
            const double score = distance(from, site.p) + aaMap.corridor_danger(from, site.p) * 4.0;
            if (score < nearest) { nearest = score; goal = site.p; }
        }
        if (goal == from && view["enemies"].array().empty()) goal = field.sweep(from, Travel::Air, id).value_or(from);
        const Point next = has_cap(*plane, "march") ? field.destination(from, goal, Travel::Air)
                                                    : field.waypoint(from, goal, Travel::Air);
        if (next == from) continue;
        Bid bid;
        bid.actor = plane;
        bid.mode = Scout;
        bid.priority = 625;
        bid.destination = next;
        bid.followRoute = true;
        bids.push_back(std::move(bid));
    }
}

inline void add_air_wing_bids(const Value& view, int tick, Point home,
                              const Bucket& intruders, const std::unordered_map<std::string, Memory>& memory,
                              const ActionIndex& actions, const AirThreatMap& aaMap,
                              const std::unordered_map<int, EnemyBldg>& enemyBldgs, Field& field, bool cleanup,
                              std::vector<Bid>& bids) {
    std::vector<const Value*> flyers;
    double wingPower = 0.0;
    for (const auto& u : view["units"].array()) {
        if (!air_unit(u) || !fighting(u)) continue;
        const auto& s = spec(u);
        if (s.pad || s.role == "transport") continue;
        flyers.push_back(&u);
        wingPower += (0.5 + hp(u) / 150.0) * (s.cost / 600.0);
    }
    if (flyers.empty()) return;

    for (const auto* u : flyers) {
        const SV id = text(*u, "id");
        const auto memIt = memory.find(std::string(id));
        if (memIt == memory.end()) continue;
        const Memory& mem = memIt->second;
        const Point here = point(*u);
        const auto& s = spec(*u);
        const bool isZep = text(*u, "type") == "ZEP";
        const double hereDanger = aaMap.point_danger(here);
        const bool tookHit = tick - mem.hitTick <= 2;

        // 1. Danger-aware withdrawal
        const bool critical = hp(*u) <= 35 && (hereDanger > 0.0 || tookHit);
        const bool overmatched = !isZep && ((hp(*u) <= 55 && hereDanger >= 3.5) ||
            (mem.mode == Withdraw && hp(*u) <= 68 && dist2(here, home) > 100));
        if (critical || overmatched || (tick < mem.retreatUntilTick && dist2(here, home) > 64)) {
            const Value* bestMove = nullptr;
            double bestScore = -1e9;
            if (const auto it = actions.find(id); it != actions.end()) {
                for (const auto* a : it->second) {
                    if (text(*a, "kind") != "move") continue;
                    const Point p = point(*a);
                    const double gain = distance(here, home) - distance(p, home);
                    const double safety = (hereDanger - aaMap.point_danger(p)) * 4.0;
                    const double sc = gain + safety;
                    if (sc > bestScore) { bestScore = sc; bestMove = a; }
                }
            }
            if (bestMove && tick - mem.sent >= (critical ? 1 : 3)) {
                Bid bid;
                bid.priority = (critical ? 1365 : 1010) + std::min(20, tick - mem.sent);
                bid.action = bestMove;
                bid.actor = u;
                bid.destination = point(*bestMove);
                bid.mode = Withdraw;
                bids.push_back(std::move(bid));
            }
            continue;
        }

        // 2. Kiting fast ranged flyers away from AA weapons closing inside range
        if (!isZep && s.range >= 4.5 && (hereDanger >= (mem.mode == Kite ? 1.5 : 2.5) || tookHit)) {
            const Value* nearestAA = nullptr;
            int minD2 = 999999;
            for (const auto& e : view["enemies"].array()) {
                if (spec(e).vs[3] <= 0 || spec(e).range <= 0.0) continue;
                const int d2 = dist2(here, point(e));
                if (d2 < minD2) { minD2 = d2; nearestAA = &e; }
            }
            if (nearestAA && minD2 <= static_cast<int>((spec(*nearestAA).range + (mem.mode == Kite ? 2.0 : 1.0)) * (spec(*nearestAA).range + (mem.mode == Kite ? 2.0 : 1.0)))) {
                const Value* kiteMove = nullptr;
                double bestScore = 0.0;
                const double curD = std::sqrt(static_cast<double>(minD2));
                if (const auto it = actions.find(id); it != actions.end()) {
                    for (const auto* a : it->second) {
                        if (text(*a, "kind") != "move") continue;
                        const Point p = point(*a);
                        const double nd = distance(p, point(*nearestAA));
                        const double sc = (nd - curD) * 2.0 + (hereDanger - aaMap.point_danger(p)) * 3.5;
                        if (sc > bestScore) { bestScore = sc; kiteMove = a; }
                    }
                }
                if (kiteMove && tick - mem.sent >= 3) {
                    Bid bid;
                    bid.priority = 965 + std::min(15, tick - mem.sent);
                    bid.action = kiteMove;
                    bid.actor = u;
                    bid.destination = point(*kiteMove);
                    bid.mode = Kite;
                    bids.push_back(std::move(bid));
                    continue;
                }
            }
        }

        // 3. Target evaluation (Screen home intruders OR Harass/Engage)
        // Prefer targets with a live legal attack offer this step; fall back to approach targets only if no attack is offered.
        const Value* bestAttack = nullptr;
        const Value* bestAttackTarget = nullptr;
        double bestAttackScore = -1e9;
        bool attackIsIntruder = false;

        const Value* bestApproachTarget = nullptr;
        double bestApproachScore = -1e9;
        bool approachIsIntruder = false;

        for (const auto& e : view["enemies"].array()) {
            const float fit = matchup(*u, e);
            if (fit <= 0.f) continue;
            const Point ep = point(e);
            const double gap = distance(here, ep);
            const bool isIntruder = std::find(intruders.begin(), intruders.end(), &e) != intruders.end();
            const SV eid = text(e, "id");
            const Value* atk = find_action(actions, id, "attack", eid);
            const double aaExposure = (atk || gap <= s.range + 0.5) ? hereDanger : aaMap.corridor_danger(here, ep);
            const double aaLimit = (cleanup ? 3.0 : 0.0) + (isZep ? 8.5 : (isIntruder ? 6.5 : 3.5 + wingPower * 1.4));
            if (!atk && gap > s.range + 0.5 && aaExposure >= aaLimit) continue;
            if (atk && aaExposure >= aaLimit * 1.35) continue;

            const auto& es = spec(e);
            double val = (es.cost > 0 ? es.cost / 160.0 : 4.0) + fit * 10.0 + (100 - hp(e)) * 0.08;
            if (es.role == "miner" || es.role == "artillery") val += 14.0;
            if (text(e, "category") == "building") val += 6.0;
            if (air_unit(e)) val += 16.0;
            if (isIntruder) val += 36.0;
            val -= std::max(0.0, gap - s.range) * 1.15 + aaExposure * (isZep ? 1.0 : 3.2);

            if (mem.target.matches(e)) val += 24.0;
            if (atk && val > bestAttackScore) {
                bestAttackScore = val;
                bestAttack = atk;
                bestAttackTarget = &e;
                attackIsIntruder = isIntruder;
            }
            if (val > bestApproachScore) {
                bestApproachScore = val;
                bestApproachTarget = &e;
                approachIsIntruder = isIntruder;
            }
        }

        Bid bid;
        bid.actor = u;
        if (bestAttack && bestAttackTarget) {
            bid.action = bestAttack;
            bid.target = bestAttackTarget;
            bid.destination = point(*bestAttackTarget);
            bid.mode = attackIsIntruder ? Screen : (civilian(*bestAttackTarget) ? Harass : Engage);
            bid.priority = attackIsIntruder ? 1085 : (dist2(here, bid.destination) <= 225 ? 945 : 835);
            if (tick - mem.sent < (mem.target.matches(*bestAttackTarget) ? 22 : 6)) continue;
            bid.priority += std::min(20, tick - mem.sent);
            bids.push_back(std::move(bid));
            continue;
        }
        if (bestApproachTarget) {
            const Value* moveAct = nullptr;
            double bestM = 0.0;
            const Point goalPos = point(*bestApproachTarget);
            if (const auto it = actions.find(id); it != actions.end()) {
                for (const auto* a : it->second) {
                    const SV k = text(*a, "kind");
                    if (k != "move" && k != "attack_move") continue;
                    const Point p = point(*a);
                    const double prog = distance(here, goalPos) - distance(p, goalPos);
                    const double sc = prog - 1.5 * (aaMap.point_danger(p) - hereDanger) + (k == "attack_move" ? 0.1 : 0.0);
                    if (sc > bestM) { bestM = sc; moveAct = a; }
                }
            }
            if (moveAct) {
                bid.action = moveAct;
                bid.destination = point(*moveAct);
                bid.mode = approachIsIntruder ? Screen : (civilian(*bestApproachTarget) ? Harass : Engage);
                bid.priority = approachIsIntruder ? 885 : 745;
                bid.target = bestApproachTarget;
                if (tick - mem.sent < 7) continue;
                bid.priority += std::min(20, tick - mem.sent);
                bids.push_back(std::move(bid));
                continue;
            }
        }

        if (tick - mem.sent < 8) continue;
        Point goal = here;
        double best = -1e9;
        if (!intruders.empty()) {
            goal = point(*intruders.front());
            bid.mode = Screen;
        } else {
            if (s.vs[2] > 0) for (const auto& [key, site] : enemyBldgs) {
                (void)key;
                const double wear = aaMap.corridor_danger(here, site.p);
                const double score = kill_value(site.type) - distance(here, site.p) - wear * (cleanup ? 1.5 : 4.);
                if (dist2(here, site.p) > 4 && score > best) { best = score; goal = site.p; }
            }
            if (goal == here) goal = field.sweep(here, Travel::Air, id).value_or(here);
            bid.mode = Scout;
        }
        bid.destination = has_cap(*u, "march") ? field.destination(here, goal, Travel::Air)
                                                : field.waypoint(here, goal, Travel::Air);
        if (bid.destination == here) continue;
        bid.priority = bid.mode == Screen ? 840 : 635;
        bid.followRoute = true;
        bids.push_back(std::move(bid));
    }
}

inline void add_naval_bids(const Value& view, int tick, Point home,
                           const Waterways& water, const std::unordered_set<int>& observedCoast,
                           const std::unordered_map<int, EnemyBldg>& enemyBldgs,
                           const std::unordered_map<std::string, Memory>& memory,
                           const ActionIndex& actions, const std::array<int, 4096>& navalVisits,
                           Field& field, std::vector<Bid>& bids) {
    Bucket ships;
    Point dockHome = home;
    for (const auto& b : view["buildings"].array()) {
        if (shipyard(text(b, "type"))) { dockHome = point(b); break; }
    }
    for (const auto& u : view["units"].array()) {
        if (naval_unit(u) && fighting(u) && spec(u).role != "transport") ships.push_back(&u);
    }
    if (ships.empty()) return;

    // Select at most 1-2 light hulls as designated scouts when idle
    SV primaryScout;
    int scoutScore = -100000;
    for (const auto* u : ships) {
        const SV t = text(*u, "type");
        const int sc = (t == "HYD" ? 30 : t == "DEST" ? 20 : t == "SUB" ? 15 : 0) + hp(*u) / 10;
        if (sc > scoutScore) { scoutScore = sc; primaryScout = text(*u, "id"); }
    }

    auto resolvePart = [&](Point p) -> int {
        int part = water.region(p);
        if (part >= 0) return part;
        for (int dy = -2; dy <= 2 && part < 0; ++dy) {
            for (int dx = -2; dx <= 2 && part < 0; ++dx) {
                part = water.region({p.x + dx, p.y + dy});
            }
        }
        return part;
    };

    for (const auto* u : ships) {
        const SV id = text(*u, "id");
        const SV type = text(*u, "type");
        const auto memIt = memory.find(std::string(id));
        if (memIt == memory.end()) continue;
        const Memory& mem = memIt->second;
        const Point here = point(*u);
        const auto& s = spec(*u);
        const int part = resolvePart(here);
        const bool isAA = (type == "AEGIS" || type == "HYD");
        const bool isSiege = (type == "DRED" || type == "CARRIER" || type == "BSUB");
        const bool isSub = (type == "SUB");

        // 1. Local naval threat & friendly support check
        double hostileNaval = 0.0, friendlyNaval = 0.0;
        const Value* closestThreat = nullptr;
        int closestThreatD2 = 999999;
        for (const auto& e : view["enemies"].array()) {
            const float danger = matchup(e, *u);
            if (danger <= 0.f || !fighting(e)) continue;
            const int d2 = dist2(here, point(e));
            const double r = reach(e) + 3.5;
            if (static_cast<double>(d2) <= r * r) {
                hostileNaval += (0.6 + hp(e) / 180.0) * std::min(1.8f, danger) * (1.0 + std::min(2.0, value(e) / 1200.0));
                if (d2 < closestThreatD2) { closestThreatD2 = d2; closestThreat = &e; }
            }
        }
        if (closestThreat) {
            for (const auto* ally : ships) {
                if (dist2(point(*ally), here) <= 100 && can_hit(*ally, *closestThreat)) {
                    friendlyNaval += (0.6 + hp(*ally) / 180.0) * (1.0 + std::min(2.0, value(*ally) / 1200.0));
                }
            }
        }

        const auto admissibleWater = [&](Point at) {
            if (part >= 0) return water.region(at) == part;
            return water.region(at) >= 0;
        };

        // 2. Danger-aware withdrawal
        const bool critical = hp(*u) <= 30 && closestThreat;
        const bool outmatched = closestThreat && hostileNaval > friendlyNaval * (mem.mode == Withdraw ? 1.05 : 1.35) && hp(*u) < 82;
        if (critical || outmatched || (mem.mode == Withdraw && hp(*u) <= 45 && dist2(here, dockHome) > 64)) {
            const Value* retreatMove = nullptr;
            double bestScore = -1e9;
            if (const auto it = actions.find(id); it != actions.end()) {
                for (const auto* a : it->second) {
                    if (text(*a, "kind") != "move") continue;
                    const Point p = point(*a);
                    if (!admissibleWater(p)) continue;
                    double sc = distance(here, dockHome) - distance(p, dockHome);
                    if (closestThreat) sc += (distance(p, point(*closestThreat)) - distance(here, point(*closestThreat))) * 1.6;
                    if (sc > bestScore) { bestScore = sc; retreatMove = a; }
                }
            }
            if (retreatMove && tick - mem.sent >= (critical ? 1 : 3)) {
                Bid bid;
                bid.priority = (critical ? 1365 : 1005) + std::min(20, tick - mem.sent);
                bid.action = retreatMove;
                bid.actor = u;
                bid.destination = point(*retreatMove);
                bid.mode = Withdraw;
                bids.push_back(std::move(bid));
            }
            continue;
        }

        // 3. Standoff kiting for long-range siege ships (DRED / CARRIER / BSUB)
        if (isSiege && closestThreat && closestThreatD2 <= static_cast<int>((s.range * 0.55) * (s.range * 0.55))) {
            const Value* kiteMove = nullptr;
            double bestScore = 0.0;
            const double curD = std::sqrt(static_cast<double>(closestThreatD2));
            if (const auto it = actions.find(id); it != actions.end()) {
                for (const auto* a : it->second) {
                    if (text(*a, "kind") != "move") continue;
                    const Point p = point(*a);
                    if (!admissibleWater(p)) continue;
                    const double gain = distance(p, point(*closestThreat)) - curD;
                    if (gain > bestScore) { bestScore = gain; kiteMove = a; }
                }
            }
            if (kiteMove && tick - mem.sent >= 4) {
                Bid bid;
                bid.priority = 925 + std::min(15, tick - mem.sent);
                bid.action = kiteMove;
                bid.actor = u;
                bid.destination = point(*kiteMove);
                bid.mode = Kite;
                bids.push_back(std::move(bid));
                continue;
            }
        }

        // 4. Attack offers & reachable naval/coastal targets
        const Value* bestAttack = nullptr;
        const Value* bestTarget = nullptr;
        double bestAttackScore = -1e9;
        if (const auto it = actions.find(id); it != actions.end()) {
            for (const auto* a : it->second) {
                if (text(*a, "kind") != "attack") continue;
                const Value* enemy = object(view["enemies"], text(*a, "target"));
                if (!enemy || !can_hit(*u, *enemy)) continue;
                const double gap = distance(here, point(*enemy));
                const bool enemyNaval = naval_unit(*enemy) || shipyard(text(*enemy, "type"));
                if (!enemyNaval && !isAA && gap > s.range + 2.0) {
                    if (part < 0 || !water.reaches(part, point(*enemy), static_cast<int>(s.range))) continue;
                }
                if (isSub && !enemyNaval) continue;

                const SV etype = text(*enemy, "type");
                double sc = 30.0 + matchup(*u, *enemy) * 12.0 + (100 - hp(*enemy)) * 0.15 - std::max(0.0, gap - s.range) * 1.2;
                if (mem.target.matches(*enemy)) sc += 30.0;
                if (isAA && air_unit(*enemy)) sc += (etype == "ZEP" ? 45.0 : etype == "DISK" ? 35.0 : 24.0);
                if (enemyNaval) sc += shipyard(etype) ? 26.0 : 20.0;
                if (text(*enemy, "category") == "building" && !shipyard(etype)) {
                    sc += std::min(24.0, kill_value(etype) * 0.8);
                }
                if (sc > bestAttackScore) { bestAttackScore = sc; bestAttack = a; bestTarget = enemy; }
            }
        }

        if (bestAttack && bestTarget) {
            const SV eid = text(*bestTarget, "id");
            const Mode mode = (text(*bestTarget, "category") == "building" && !shipyard(text(*bestTarget, "type")) && isSiege)
                ? Siege : Engage;
            const bool changed = mem.mode != mode || mem.target.id != std::string(eid);
            if (tick - mem.sent >= (changed ? 6 : 22)) {
                Bid bid;
                bid.priority = (isAA && air_unit(*bestTarget) ? 975 : (naval_unit(*bestTarget) ? 955 : 915))
                    + std::min(20, tick - mem.sent);
                bid.action = bestAttack;
                bid.actor = u;
                bid.target = bestTarget;
                bid.destination = point(*bestTarget);
                bid.mode = mode;
                bids.push_back(std::move(bid));
            }
            continue;
        }

        // 5. No immediate attack offer: pursue reachable sea/shore target or scout coastline
        Point goal = here;
        bool hasGoal = false;
        Mode moveMode = Engage;
        double bestGoalRank = -1e9;
        for (const auto& e : view["enemies"].array()) {
            if (!can_hit(*u, e)) continue;
            const Point ep = point(e);
            const bool enemyNaval = naval_unit(e) || shipyard(text(e, "type"));
            if (isSub && !enemyNaval) continue;
            if (!isAA && !enemyNaval) {
                if (part < 0 || !water.reaches(part, ep, static_cast<int>(s.range))) continue;
            } else if (enemyNaval && part >= 0 && water.region(ep) >= 0 && water.region(ep) != part) {
                if (!water.reaches(part, ep, static_cast<int>(s.range))) continue;
            }
            const double d = distance(here, ep);
            const double rank = (enemyNaval ? 50.0 : isAA && air_unit(e) ? 60.0 : 25.0) - d;
            if (rank > bestGoalRank) {
                bestGoalRank = rank;
                goal = ep;
                hasGoal = true;
                moveMode = (!enemyNaval && isSiege) ? Siege : Engage;
            }
        }

        // Check remembered enemy buildings along reachable shoreline if no live target
        if (!hasGoal && !isSub && !isAA && part >= 0) {
            for (const auto& [_, b] : enemyBldgs) {
                if (!water.reaches(part, b.p, static_cast<int>(s.range))) continue;
                const double rank = kill_value(b.type) * 1.5 - distance(here, b.p);
                if (rank > bestGoalRank) {
                    bestGoalRank = rank;
                    goal = b.p;
                    hasGoal = true;
                    moveMode = Siege;
                }
            }
        }

        // Fleet scouting when idle (designated scout or unengaged patrol hull)
        if (!hasGoal && (id == primaryScout || !isSiege)) {
            int bestSecScore = -100000;
            for (int skey : observedCoast) {
                const Point cp{skey % 512, skey / 512};
                if (part >= 0 && water.region(cp) != part && !water.reaches(part, cp, 3)) continue;
                const int d = static_cast<int>(distance(here, cp));
                if (d <= 5) continue;
                const int vis = navalVisits[sector(cp)];
                const int age = vis == 0 ? 400 : std::min(300, tick - vis);
                const int sc = age * 2 - d;
                if (sc > bestSecScore) {
                    bestSecScore = sc;
                    goal = cp;
                    hasGoal = true;
                    moveMode = Scout;
                }
            }
        }

        if (!hasGoal) {
            if (const auto probe = field.sweep(here, Travel::Water, id)) {
                goal = *probe;
                hasGoal = true;
                moveMode = Scout;
            }
        }
        if (!hasGoal || goal == here) continue;

        const Value* moveAct = nullptr;
        double bestMoveScore = 0.0;
        if (const auto it = actions.find(id); it != actions.end()) {
            for (const auto* a : it->second) {
                const SV k = text(*a, "kind");
                if (k != "move" && k != "attack_move") continue;
                const Point p = point(*a);
                if (!admissibleWater(p)) continue;
                const double prog = distance(here, goal) - distance(p, goal);
                const double sc = prog + (k == "attack_move" && !isSiege ? 0.1 : 0.0);
                if (sc > bestMoveScore) { bestMoveScore = sc; moveAct = a; }
            }
        }
        const Point next = field.waypoint(here, goal, Travel::Water);
        if (!moveAct && next == here) continue;
        if (tick - mem.sent < 8) continue;
        Bid bid;
        bid.priority = (moveMode == Scout ? 665 : moveMode == Siege ? 745 : 795) + std::min(20, tick - mem.sent);
        bid.action = moveAct;
        bid.actor = u;
        bid.destination = moveAct ? point(*moveAct) : next;
        bid.followRoute = !moveAct;
        bid.mode = moveMode;
        bids.push_back(std::move(bid));
    }
}

} // namespace ra_iron

#endif
