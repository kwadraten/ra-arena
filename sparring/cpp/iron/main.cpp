#include "ra_cleanup.hpp"
#include "ra_doctrine.hpp"
#include "iron_types.hpp"
#include "ra_deployment.hpp"
#include "iron_air_naval.hpp"
#include "iron_eco.hpp"
#include "iron_ferry.hpp"
#include "iron_raids.hpp"

namespace {
using namespace ra_iron;

class Iron {
    std::unordered_map<std::string, Memory> memory_;
    Field field_;
    Deployment deployment_;
    std::array<int, 4096> navalVisits_{};  // 8x8-cell sectors; own naval exploration
    EcoIntel eco_;
    SortieState sortie_;
    FerryMission ferry_;
    TerrorRaid terrorRaid_;
    OpeningMcv opening_;

    static bool dispatch(const Bid& bid, Orders& orders, const ActionIndex& actions, bool& moving) {
        if (bid.action) {
            const auto kind = text(*bid.action, "kind");
            moving = one_of(kind, {"move", "attack_move"});
            if (kind == "attack" && bid.target && !bid.isSortie)
                moving = distance(point(*bid.actor), point(*bid.target)) > reach(*bid.actor) + 2.0;
            return orders.offer(*bid.action);
        }
        if (!bid.actor) return false;
        const auto& u = *bid.actor;
        if (bid.target && !bid.followRoute) {
            const auto enemy = text(*bid.target, "id");
            const auto* attack = find_action(actions, text(u, "id"), "attack", enemy);
            moving = distance(point(u), point(*bid.target)) > reach(u) + 2.0;
            if (moving && orders.request("attack_move_target", u, enemy)) return true;
            if (attack && orders.offer(*attack)) return true;
        }
        if (bid.hold) return orders.request("guard", u);
        if (bid.destination == point(u)) return false;
        moving = true;
        const bool retreat = bid.mode == Withdraw || bid.mode == Kite;
        const bool scout = bid.mode == Scout || bid.mode == Sortie;
        if (!retreat && (orders.march(!scout, u, bid.destination) || (!scout && orders.march(false, u, bid.destination))))
            return true;
        return (!retreat && orders.request("attack_move", u, bid.destination)) ||
            orders.request("move", u, bid.destination);
    }

public:
    void plan(const Value& view, const ra_arena::TerrainGrid& grid, Orders& orders) {
        const int tick = num(view, "tick");
        const int clock = clock_frame(view, tick);
        const auto& buildings = view["buildings"];
        const auto& enemies = view["enemies"].array();
        const auto& terrain = view["terrain"].array();
        const auto& f = opening_family(view);

        const auto anchor = [&](SV t) -> const Value* {
            for (const auto& b : buildings.array()) {
                if (text(b, "type") == t) return &b;
            }
            return nullptr;
        };
        const auto* base = anchor(f.yard);
        if (!base) base = anchor(f.factory);
        if (!base) base = anchor(f.refinery);
        const Point home = base ? point(*base) : rally(view);
        const bool captureRisk = base && early_capture_risk(view, home, clock);

        field_.observe(view, &grid);
        opening_.plan(view, grid, field_, orders, count_type(buildings, f.yard) > 0);
        deployment_.plan(view, orders, grid);
        eco_.observe(view, clock, home);
        sortie_.update(view, clock, eco_.enemyBldgs);

        Bucket assets;
        if (base) assets.push_back(base);
        for (const auto& b : buildings.array()) {
            if (&b != base && one_of(text(b, "type"), {f.refinery, f.factory, "CAOILD"})) {
                assets.push_back(&b);
            }
        }

        Bucket miners;
        for (const auto& u : view["units"].array())
            if (spec(u).role == "miner" && !naval_unit(u)) miners.push_back(&u);
        Bucket intruders;
        std::unordered_set<const Value*> miningRaids, gemMiners;
        int air = 0;
        for (const auto& e : enemies) {
            air += armor(e) == 3;
            int d = dist2(home, point(e));
            for (const auto* asset : assets) d = std::min(d, dist2(point(*asset), point(e)));
            const double threatRange = naval_unit(e) ? std::max(19.0, static_cast<double>(reach(e)) + 2.0) : 19.0;
            if (fighting(e)) {
                const bool minersAtRisk = std::any_of(miners.begin(), miners.end(), [&](const auto* miner) {
                    return matchup(e, *miner) > 0 &&
                        dist2(point(*miner), point(e)) <= std::max(64., threatRange * threatRange / 3.);
                });
                if (minersAtRisk) miningRaids.insert(&e);
                if (minersAtRisk || d <= threatRange * threatRange) intruders.push_back(&e);
            }
            if (spec(e).role == "miner") {
                const Point p = point(e);
                bool gems = false;
                for (int y = -3; y <= 3 && !gems; ++y) for (int x = -3; x <= 3 && !gems; ++x)
                    gems = field_.resource({p.x + x, p.y + y}) == 2;
                if (gems) gemMiners.insert(&e);
            }
        }
        const bool cleanup = clock >= 6500 && intruders.empty() &&
            std::none_of(enemies.begin(), enemies.end(), [](const Value& e) {
                return text(e, "category") != "building" && fighting(e);
            });

        // Track per-unit memory across land, air, naval, engineers, and repair IFVs
        Bucket army;
        for (const auto& u : view["units"].array()) {
            const SV type = text(u, "type");
            const SV cat = text(u, "category");
            const bool isLandCombat = fighting(u) && !air_unit(u) && one_of(cat, {"vehicle", "infantry"});
            const bool tracked = isLandCombat || air_unit(u) || naval_unit(u) || is_engineer(type) ||
                ferry_type(type) || text(u, "mode") == "repair";
            if (!tracked) continue;

            const auto id = text(u, "id");
            auto [it, added] = memory_.try_emplace(std::string(id));
            auto& mem = it->second;
            if (added) {
                const auto h = hash_id(id);
                const auto role = spec(u).role;
                mem.lane = role == "artillery" ? 2 : role == "flanker" ? (h % 2u ? 0 : 4) : static_cast<int>(h % 5u);
                mem.hp = hp(u);
            } else {
                const int curHp = hp(u);
                if (curHp < mem.hp) mem.hitTick = tick;
                mem.hp = curHp;
            }
            mem.stalled = mem.seen >= 0 && mem.moving && mem.last == point(u) ? std::min(30, mem.stalled + 1) : 0;
            mem.seen = tick;
            mem.last = point(u);
            mem.unitType = std::string(type);
            if (mem.siteKey >= 0) {
                const auto sit = eco_.sites.find(mem.siteKey);
                if (sit == eco_.sites.end() || sit->second.owner == SiteOwner::Own) {
                    mem.siteKey = -1;
                    mem.bestSiteDist = 999999;
                } else {
                    const int d = static_cast<int>(distance(mem.last, sit->second.p));
                    if (d < mem.bestSiteDist - 1) {
                        mem.bestSiteDist = d;
                        mem.siteProgressFrame = clock;
                    } else if (clock - mem.siteProgressFrame > 360) {
                        sit->second.retryUntilFrame = clock + 480;
                        mem.siteKey = -1;
                        mem.bestSiteDist = 999999;
                    }
                }
            }
            if (naval_unit(u)) navalVisits_[sector(mem.last)] = tick + 1;

            if (isLandCombat) army.push_back(&u);
        }
        std::erase_if(memory_, [&](const auto& p) {
            if (p.second.seen != tick) {
                if (SortieState::pad_hit(p.second.unitType) > 0) ++sortie_.losses;
                return true;
            }
            return false;
        });

        // Screen assignment for land army
        auto defenseDistance = [&](const Value& u) {
            int d = dist2(home, point(u));
            if (!intruders.empty()) {
                d = 1000000;
                for (const auto* e : intruders) d = std::min(d, dist2(point(*e), point(u)));
            }
            return d;
        };
        std::vector<std::pair<int, const Value*>> defenders;
        for (const auto* u : army) {
            if (hp(*u) < 32) continue;
            if (!intruders.empty() && std::none_of(intruders.begin(), intruders.end(), [&](const auto* e) { return matchup(*u, *e) > 0; })) {
                continue;
            }
            const auto& mem = memory_.at(std::string(text(*u, "id")));
            defenders.emplace_back(defenseDistance(*u) - 55 * (mem.mode == Screen) - 4 * hp(*u), u);
        }
        std::stable_sort(defenders.begin(), defenders.end(), [](const auto& a, const auto& b) { return a.first < b.first; });
        const int reserve = !intruders.empty()
            ? std::min<int>(static_cast<int>(army.size()), std::max<int>(2, 2 * static_cast<int>(intruders.size()) + 1))
            : 0;
        std::unordered_set<const Value*> screen;
        for (int i = 0; i < reserve && i < static_cast<int>(defenders.size()); ++i) {
            screen.insert(defenders[i].second);
        }

        // Terrain indexing: walkable ground + non-own walls for Stardust-style wall breach
        std::unordered_set<int> walk, walls, ownWalls;
        walk.reserve(terrain.size());
        for (const auto& tile : terrain) {
            const auto p = point(tile);
            if (!valid_cell(p)) continue;
            if (num(tile, "kind") == 4) walls.insert(cell_key(p));
            if (ground_cell(tile)) walk.insert(cell_key(p));
        }
        std::array<std::optional<Point>, 3> goals;
        std::array<bool, 3> assigned{};
        auto sweep_goal = [&](Point from, int lane) {
            if (!assigned[lane]) {
                goals[lane] = field_.sweep(from, Travel::Land, "lane" + std::to_string(lane));
                assigned[lane] = true;
            }
            return goals[lane].value_or(from);
        };

        ActionIndex actions;
        for (const auto& a : view["actions"].array()) {
            const auto kind = text(a, "kind");
            if (kind == "sell_wall" && valid_cell(point(a))) ownWalls.insert(cell_key(point(a)));
            if (one_of(kind, {"attack", "move", "attack_move", "force_attack", "board", "unload"})) {
                actions[text(a, "unit")].push_back(&a);
            }
        }

        // Shared ArmsPlan & Waterways used purely for admissibility, budget/dock/water checks
        const ArmsPlan arms(view, home);
        const Waterways water(view["terrain"]);
        AirThreatMap aaMap;
        aaMap.build(view, eco_.enemyBldgs);

        std::vector<Bid> bids;
        add_production_bids(view, tick, clock, home, static_cast<int>(intruders.size()), air, captureRisk,
                            arms, water, field_, eco_, sortie_, bids);
        ferry_.plan(view, home, clock, water, bids);
        terrorRaid_.plan(view, field_, actions, clock, home, static_cast<int>(intruders.size()), bids);
        add_territory_and_support_bids(view, tick, clock, home, eco_, memory_, actions, walk, ferry_.passenger(), bids);
        add_sortie_bids(view, tick, clock, home, memory_, actions, aaMap, sortie_, eco_.enemyBldgs,
                        static_cast<int>(intruders.size()), field_, bids);
        add_air_wing_bids(view, tick, home, intruders, memory_, actions, aaMap, eco_.enemyBldgs, field_, cleanup, bids);
        add_naval_bids(view, tick, home, water, eco_.observedCoast, eco_.enemyBldgs, memory_,
                       actions, navalVisits_, field_, bids);

        auto find_wall_breach = [&](const Value& u, Point here, Point goal, bool stalled) -> const Value* {
            if (spec(u).vs[2] <= 0) return nullptr;
            const auto ait = actions.find(text(u, "id"));
            if (ait == actions.end()) return nullptr;
            const int curGoalD2 = dist2(here, goal);
            bool hasCloserMove = false;
            if (!stalled) {
                for (const auto* a : ait->second) {
                    const SV k = text(*a, "kind");
                    if (one_of(k, {"move", "attack_move"}) && dist2(point(*a), goal) < curGoalD2) {
                        hasCloserMove = true;
                        break;
                    }
                }
                if (hasCloserMove) return nullptr;
            }
            const Value* breach = nullptr;
            int bestGain = 0;
            const int rangeLim = static_cast<int>((reach(u) + 1.5f) * (reach(u) + 1.5f));
            for (const auto* a : ait->second) {
                if (text(*a, "kind") != "force_attack" || !text(*a, "target").empty()) continue;
                const Point wp = point(*a);
                const int wkey = cell_key(wp);
                if (!walls.contains(wkey) || ownWalls.contains(wkey)) continue;
                const int gain = curGoalD2 - dist2(wp, goal);
                if (dist2(here, wp) <= rangeLim && gain > bestGain) {
                    bestGain = gain;
                    breach = a;
                }
            }
            return breach;
        };

        // Land army unit bids (preserving Iron's autonomous expert-priority model)
        std::sort(army.begin(), army.end(), [](const Value* a, const Value* b) {
            return text(*a, "id") < text(*b, "id");
        });
        Point center{};
        for (const auto* u : army) center = shifted(center, point(*u));
        if (!army.empty()) {
            center.x /= static_cast<int>(army.size());
            center.y /= static_cast<int>(army.size());
        }
        const Value* focus = nullptr;
        int focusRank = 1000000;
        if (army.size() >= 3) for (const auto& e : enemies) {
            if (air_unit(e) || naval_unit(e)) continue;
            const int rank = dist2(center, point(e)) - (armor(e) == 2 ? 72 : 0);
            if (rank < focusRank) { focus = &e; focusRank = rank; }
        }
        std::vector<Point> screenPosts, advancePosts;
        int screenSlot = 0, advanceSlot = 0, supportSlot = 0;
        int reconSlots = std::min<int>(2, static_cast<int>(army.size()) / 5);
        bool holeAssigned = false;
        const Point front = focus && dist2(center, point(*focus)) <= 22 * 22
            ? (has_cap(*army.front(), "march") ? field_.destination(center, point(*focus), Travel::Land, 4)
                                              : field_.waypoint(center, point(*focus), Travel::Land, 4)) : center;
        for (const auto* u : army) {
            if (terrorRaid_.uses(text(*u, "id"))) continue;
            auto& mem = memory_.at(std::string(text(*u, "id")));
            const bool guard = screen.contains(u) || (captureRisk && one_of(text(*u, "type"), {"DOG", "ADOG", "BRUTE"}) &&
                                                       dist2(home, point(*u)) <= 26 * 26);
            const Point here = point(*u);
            if (field_.inside_producer(here)) continue;
            if (mem.stalled >= 12 && mem.mode != Withdraw && mem.mode != Kite) {
                mem.unreachable = mem.target.id.empty() ? mem.destination : mem.target.at;
                mem.retryTick = tick + 90;
                mem.target = {};
                mem.stalled = 0;
            }
            const Value* threat = nullptr;
            const Value* target = nullptr;
            float friendly = 0.f, hostile = 0.f, hd = 100000.f, targetScore = -100000.f;
            int localEnemies = 0;

            for (const auto& e : enemies) {
                const float d2 = static_cast<float>(dist2(here, point(e)));
                const float r = reach(e) + 3.f;
                const float danger = matchup(e, *u);
                if (fighting(e) && danger > 0 && d2 <= r * r) {
                    hostile += (0.6f + hp(e) / 180.f) * std::min(1.8f, danger) * (1.f + std::min(2.f, value(e) / 1200.f));
                    if (d2 < hd) { hd = d2; threat = &e; }
                }
                if (d2 <= 144) ++localEnemies;
                const float fit = matchup(*u, e);
                if (fit <= 0) continue;
                const float myRange = reach(*u);
                if (guard && !intruders.empty() && d2 > 64 && std::find(intruders.begin(), intruders.end(), &e) == intruders.end()) continue;
                if (armor(e) != 2 && d2 > (mem.target.matches(e) ? 625 : 196) && !guard) continue;
                if (tick < mem.retryTick && dist2(point(e), mem.unreachable) < 9 && d2 > 81) continue;
                if (guard && intruders.empty() && d2 > (myRange + 4) * (myRange + 4)) continue;
                float score = 15 * fit - std::sqrt(d2) * 3 + (100 - hp(e)) / 6.f + (d2 <= myRange * myRange ? 28.f : 0.f);
                if (!guard && (mem.lane < 2 || mem.lane > 3)) score += civilian(e) ? 27.f : armor(e) == 2 ? 11.f : 0.f;
                if (guard && std::find(intruders.begin(), intruders.end(), &e) != intruders.end()) score += 40.f;
                if (miningRaids.contains(&e) && d2 <= 324) score += guard ? 25.f : 13.f;
                if (text(*u, "type") == "DRON" && armor(e) == 1 && !naval_unit(e) && !air_unit(e))
                    score += spec(e).role == "miner" ? 55.f : guard ? 30.f : 18.f;
                if (gemMiners.contains(&e) && spec(*u).speed == "fast") score += 18.f;
                if (!guard && &e == focus && d2 > myRange * myRange && dist2(here, center) < 225) score += 17.f;
                if (mem.target.matches(e)) score += 28.f;
                if (score > targetScore) { targetScore = score; target = &e; }
            }
            if (threat) {
                for (const auto* ally : army) {
                    const float fit = matchup(*ally, *threat);
                    if (fit > 0 && dist2(point(*ally), here) <= 64) {
                        friendly += (0.6f + hp(*ally) / 180.f) * std::min(1.8f, fit) * (1.f + std::min(2.f, value(*ally) / 1200.f));
                    }
                }
            }

            Bid bid;
            bid.priority = 390;
            bid.actor = u;
            if (reconSlots > 0 && !guard && !threat && localEnemies == 0 && intruders.empty() &&
                spec(*u).speed == "fast" && has_cap(*u, "march") && mem.stalled < 4) {
                auto probe = holeAssigned ? std::nullopt : field_.hole_probe(here);
                const bool hole = probe.has_value();
                if (!probe) probe = field_.sweep(here, Travel::Land, text(*u, "id"), true);
                if (probe) {
                    const Point end = field_.safe_destination(here, *probe, Travel::Land, 0, 0);
                    if (end != here) {
                        --reconSlots;
                        holeAssigned |= hole;
                        const int elapsed = tick - mem.sent;
                        if (mem.mode == Scout && mem.moving && end == mem.destination && elapsed < 24) continue;
                        if (elapsed >= 7) {
                            Bid scout;
                            scout.actor = u;
                            scout.mode = Scout;
                            scout.priority = 705;
                            scout.followRoute = true;
                            scout.destination = end;
                            bids.push_back(scout);
                        }
                    }
                }
            }
            const bool critical = hp(*u) <= 30 && threat;
            const bool outmatched = threat && hostile > friendly * (mem.mode == Withdraw ? 1.02f : 1.34f) &&
                (!guard || hp(*u) < 60 || hostile > friendly * 2.f);
            if (critical || (outmatched && (!cleanup || armor(*threat) != 2)) || (mem.mode == Withdraw && hp(*u) <= 38 && dist2(here, home) > 100) ||
                (tick < mem.retreatUntilTick && hp(*u) <= 55 && threat)) {
                bid.mode = Withdraw;
                bid.priority = critical ? 1370 : 1015;
                bid.destination = choose_land_waypoint(here, home, threat, walk, mem.stalled > 3 ? tick / 3 : 0);
            } else if (spec(*u).role == "artillery" && threat && std::sqrt(hd) <= reach(*u) * (mem.mode == Kite ? .73f : .48f) && hp(*u) < 90) {
                bid.mode = Kite;
                bid.priority = 980;
                bid.destination = choose_land_waypoint(here, home, threat, walk, mem.stalled > 3 ? tick / 3 : 0);
            } else if (target) {
                const Value* directAtk = find_action(actions, text(*u, "id"), "attack", text(*target, "id"));
                const Value* breach = !directAtk
                    ? find_wall_breach(*u, here, point(*target), mem.stalled >= 2)
                    : nullptr;
                if (breach) {
                    bid.action = breach;
                    bid.destination = point(*breach);
                    bid.mode = Engage;
                    bid.priority = guard ? 1050 : 760;
                } else {
                    bid.mode = guard ? Screen : (civilian(*target) && mem.lane != 2 && mem.lane != 3 ? Harass : Engage);
                    bid.target = target;
                    bid.destination = point(*target);
                    if (!guard && !threat && target == focus && front != center &&
                        dist2(here, center) <= 144 && distance(here, bid.destination) > reach(*u) + 2.0) {
                        const bool support = one_of(spec(*u).role, {"artillery", "aa"});
                        const Point post = field_.formation_post(front, bid.destination, here,
                            support ? supportSlot++ : advanceSlot++, support ? 4 : 0, advancePosts);
                        const Point wp = has_cap(*u, "march") && mem.stalled < 4
                            ? field_.destination(here, post, Travel::Land) : field_.waypoint(here, post, Travel::Land);
                        if (wp != here) { bid.destination = wp; bid.followRoute = true; }
                    }
                    if (!bid.followRoute && distance(here, bid.destination) > reach(*u) + 2.0 && (mem.stalled >= 3 || !directAtk)) {
                        const Point wp = field_.waypoint(here, bid.destination, Travel::Land, 2);
                        if (wp != here) { bid.destination = wp; bid.followRoute = mem.stalled >= 3; }
                    }
                    bid.priority = guard ? 1090 : localEnemies > 0 ? 955 : 690;
                }
            } else if (guard) {
                bid.mode = Screen;
                const Point nearHome{home.x + 8, home.y + 6};
                const Point axis = intruders.empty() ? nearHome : point(*intruders.front());
                Point line = field_.open_post(axis, here);
                int flank = 32 + dist2(axis, line);
                for (Point mouth : field_.necks(home)) {
                    const Point towardBase{mouth.x + (home.x - mouth.x) / 3, mouth.y + (home.y - mouth.y) / 3};
                    const Point post = field_.open_post(towardBase, here);
                    const int score = dist2(axis, mouth) / 2 + dist2(here, post) / 8;
                    if (score < flank && dist2(home, post) < dist2(home, mouth) &&
                        field_.clearance(post) == 4) {
                        line = post;
                        flank = score;
                    }
                }
                const Point goal = field_.formation_post(line, axis == line ? rally(view) : axis, here,
                                                         screenSlot++, 1, screenPosts);
                bid.destination = field_.waypoint(here, goal, Travel::Land);
                bid.followRoute = true;
                bid.hold = field_.clearance(here) == 4 && dist2(here, goal) <= 4;
                bid.priority = intruders.empty() ? 510 : 870;
            } else {
                bid.mode = mem.lane == 2 || mem.lane == 3 ? Advance : Harass;
                const int lane = mem.lane < 2 ? 0 : mem.lane < 4 ? 1 : 2;
                Point goal = here;
                int best = -100000;
                if (spec(*u).vs[2] > 0) for (const auto& [key, site] : eco_.enemyBldgs) {
                    (void)key;
                    if (tick < mem.retryTick && dist2(site.p, mem.unreachable) < 36) continue;
                    if (shipyard(site.type) && distance(here, site.p) > 18.) continue;
                    const int score = 2 * kill_value(site.type) - manhattan(here, site.p);
                    if (score > best) { best = score; goal = site.p; }
                }
                if (goal == here) goal = sweep_goal(here, (lane + (mem.stalled >= 4)) % 3);
                if (goal == here) continue;

                const Value* breach = find_wall_breach(*u, here, goal, mem.stalled >= 2 || !walk.contains(cell_key(goal)));
                if (breach) {
                    bid.action = breach;
                    bid.destination = point(*breach);
                    bid.mode = Engage;
                    bid.priority = 650;
                } else {
                    bid.destination = has_cap(*u, "march") && mem.stalled < 4
                        ? field_.destination(here, goal, Travel::Land) : field_.waypoint(here, goal, Travel::Land);
                    if (bid.destination == here && best > -100000)
                        bid.destination = field_.waypoint(here, sweep_goal(here, lane), Travel::Land);
                    bid.followRoute = true;
                    bid.priority = 580;
                }
            }

            if (bid.destination == here && !bid.target && !bid.hold && !bid.action) continue;
            if (bid.followRoute && mem.moving && mem.stalled == 0 && bid.destination == mem.destination &&
                (has_cap(*u, "march") || has_cap(*u, "attack_march")) && tick - mem.sent < 26) continue;
            const bool sameTarget = bid.target && mem.target.matches(*bid.target);
            if (sameTarget) mem.target.remember(*bid.target);
            const int cooldown = critical && mem.mode != Withdraw ? 1 :
                bid.target ? (sameTarget && !mem.moving ? 26 : 6) : bid.hold ? 42 : 7;
            if (tick - mem.sent < cooldown) continue;
            bid.priority += std::min(25, tick - mem.sent);
            bids.push_back(std::move(bid));
        }

        std::stable_sort(bids.begin(), bids.end(), [](const Bid& a, const Bid& b) {
            return a.priority > b.priority;
        });

        int budget = num(view["economy"], "credits", 10000);
        for (const auto& bid : bids) {
            if (!orders.remaining()) break;
            bool moving = false;
            if (bid.price > budget || !dispatch(bid, orders, actions, moving)) continue;
            budget -= bid.price;
            if (bid.action) {
                ferry_.record(*bid.action, clock);
                terrorRaid_.record(*bid.action, clock);
            }
            if (bid.isEngineerBuy) eco_.nextEngineerTick = tick + 18;
            if (bid.actor) {
                auto& mem = memory_.at(std::string(text(*bid.actor, "id")));
                mem.mode = bid.mode;
                mem.sent = tick;
                mem.destination = bid.destination;
                mem.moving = moving;
                if (bid.target) mem.target.remember(*bid.target);
                if (bid.mode == Withdraw) mem.retreatUntilTick = std::max(mem.retreatUntilTick, tick + 4);
                if (bid.claimSiteKey >= 0 && mem.siteKey != bid.claimSiteKey) {
                    mem.siteKey = bid.claimSiteKey;
                    mem.siteProgressFrame = clock;
                    mem.bestSiteDist = 999999;
                }
                if (bid.isSortie && bid.target) {
                    mem.rearmDist = static_cast<int>(distance(point(*bid.actor), point(*bid.target)));
                    mem.rearmUntilFrame = clock + SortieState::cooldown_for(mem.rearmDist);
                    sortie_.record_launch(clock, *bid.actor, point(*bid.target),
                                          text(*bid.target, "category") == "building");
                }
            }
        }
        field_.rally_producer(view, orders);
    }
};
} // namespace

int main() {
    ra_sparring::Cleanup cleanup;
    ra_sparring::Veterans veterans;
    ra_sparring::CountryDoctrines doctrines{ra_sparring::Doctrine::Cuba, ra_sparring::Doctrine::Russia};
    Iron iron;
    return ra_arena::run([&](const ra_arena::Value& view, const ra_arena::TerrainGrid& grid) {
        ra_sparring::Orders orders(view, &grid);
        veterans.plan(view, orders);
        cleanup.plan(view, orders);
        if (doctrines.plan(view, grid, orders)) return orders.take();
        iron.plan(view, grid, orders);
        return orders.take();
    }, {.name = "Iron", .version = "0.1.0", .binary_map_knowledge = true});
}
