#include "bot.hpp"

#include <climits>
#include <limits>

namespace bot {
namespace {

struct Site {
    int w, h;
};

Site foundation(Str t) {
    if (t == "GACNST" || t == "GAYARD" || t == "GACSPH") return {4, 4};
    if (t == "GAREFN") return {4, 3};
    if (t == "GAWEAP") return {5, 3};
    if (one_of(t, {"GAPILE", "GAAIRC", "GATECH", "GAWEAT", "GASPYSAT"})) return {3, 2};
    if (one_of(t, {"NASAM", "GAPILL"})) return {1, 1};
    return {2, 2};
}

int initial_cost(Str t) {
    if (t == "GAPOWR") return 800;
    if (one_of(t, {"GAREFN", "GAWEAP", "GATECH", "GTGCAN", "CARRIER", "BFRT"})) return 2000;
    if (one_of(t, {"GAYARD", "GAAIRC", "NASAM", "DEST", "GHOST"})) return 1000;
    if (one_of(t, {"GAPILE", "GAPILL", "ENGINEER", "DLPH"})) return 500;
    if (one_of(t, {"ADOG", "E1"})) return 200;
    if (t == "GGI") return 400;
    if (one_of(t, {"AEGIS", "SREF", "ORCA"})) return 1200;
    if (one_of(t, {"FV", "GAROBO", "JUMPJET", "ROBO"})) return 600;
    if (one_of(t, {"TANY", "GASPYSAT"})) return 1500;
    if (t == "CMIN") return 1400;
    if (t == "GAWEAT") return 5000;
    if (t == "AMCV") return 3000;
    return 700;
}

bool anti_air_threat(const Obj& e) {
    return one_of(e.type, {"BEAG", "ORCA", "JUMPJET", "DISK", "ZEP", "SCHP", "DRED", "BSUB", "CARRIER"});
}

bool pressure_camp(const Ctx& c) {
    return c.mode == Mode::Meat && c.frame >= 17000 && c.enemyBase.valid() &&
        c.ourForce >= 7.5 && c.enemyNear < 3.5 && c.count("GTGCAN") >= 1;
}

bool wet_foundation(const Nav& nav, Pos p) {
    for (int dy = 0; dy < 4; ++dy)
        for (int dx = 0; dx < 4; ++dx) {
            const Pos q{p.x+dx, p.y+dy};
            if (nav.kind(q) != 2 || nav.occupied(q) || !nav.traversable(q, Move::Water)) return false;
        }
    return true;
}

Pos dock_scout_goal(const Ctx& c, const Nav& n, const Obj& u, Pos water, const std::array<Pos, 12>& recent) {
    constexpr std::array<Pos, 16> samples{{{-6, -2}, {-6, 2}, {6, -2}, {6, 2}, {-2, -6}, {2, -6},
        {-2, 6}, {2, 6}, {-5, -5}, {-5, 5}, {5, -5}, {5, 5}, {-8, 0}, {8, 0}, {0, -8}, {0, 8}}};
    const Move m = mobility(u);
    Pos best;
    double bestScore = -1e9;
    for (const auto& t : c.v["terrain"].array()) {
        const Pos p = pos(t);
        const int gap = cheb(p, u.p);
        if (!p.valid() || gap < 3 || gap > 26 || cheb(c.home, p) > 27 ||
                !n.goal_ok(p) || !n.traversable(p, m, false) || n.blocked(p)) continue;
        const int rc = n.route(u.p, p, m);
        const int octile = 10 * gap + 4 * std::min(std::abs(u.p.x-p.x), std::abs(u.p.y-p.y));
        if (rc < 0 || (m == Move::Foot && rc > octile + 12)) continue;
        double score = -0.07 * rc;
        for (Pos q : samples) {
            q.x += p.x;
            q.y += p.y;
            if (n.interior(q) && n.kind(q) < 0) score += 8.0;
        }
        if (water.valid()) score -= 0.85 * dist(p, water);
        else score += 0.55 * dist(p, c.home);
        if (m == Move::Amphibious && n.kind(p) == 2) score += 18.0;
        for (const Pos visited : recent) {
            if (visited.valid()) score -= std::max(0, 5 - cheb(visited, p)) * 5.5;
        }
        if (score > bestScore) { bestScore = score; best = p; }
    }
    return best;
}

struct Layout {
    const Ctx& c;
    const Nav& nav;
    Pos direction;
    Pos mining;
    Pos coast;
    std::vector<Pos> ore;
    double dirlen = 1.0;

    Layout(const Ctx& cx, const Nav& n) : c(cx), nav(n) {
        direction = c.enemyBase.valid() && cheb(c.home, c.enemyBase) > 8 ? c.enemyBase : nav.center();
        if (!direction.valid()) direction = c.rally;
        dirlen = std::max(1., dist(c.home, direction));
        for (Pos p : nav.ore_cells()) {
            if (d2(p, c.home) < 44 * 44 && nav.ore(p) > 2) ore.push_back(p);
        }
        std::sort(ore.begin(), ore.end(), [&](Pos a, Pos b) {
            const int ma = d2(c.home, a) - std::min(240, nav.ore(a)) / 3;
            const int mb = d2(c.home, b) - std::min(240, nav.ore(b)) / 3;
            return ma == mb ? d2(c.home, a) < d2(c.home, b) : ma < mb;
        });
        if (ore.size() > 60) ore.resize(60);
        mining = ore.empty() ? Pos{} : ore.front();
        if ((c.mode == Mode::Naval || c.mode == Mode::Wealth) && !c.count("GAYARD")) {
            int best = INT_MAX;
            for (const auto& t : c.v["terrain"].array()) {
                const int k = int(t["kind"].integer(-1));
                if (k != 2 && k != 6) continue;
                const Pos p = pos(t);
                if (!p.valid()) continue;
                const int d = d2(p, c.home) - (k == 6 ? 18 : 0);
                if (d < best) { best = d; coast = p; }
            }
        }
    }

    double projection(Pos p) const {
        return ((p.x - c.home.x) * (direction.x - c.home.x) +
                (p.y - c.home.y) * (direction.y - c.home.y)) / dirlen;
    }

    double danger(Pos p) const {
        double s = 0.;
        for (const auto& e : c.enemies) {
            const int d = cheb(e.p, p);
            if (d > 18 || !is_combat(e)) continue;
            s += strength(e) * (18 - d);
        }
        return s;
    }

    double score(Str t, Pos p) const {
        if (!p.valid()) return -1e9;
        const Site f = foundation(t);
        const Pos mid{p.x + (f.w - 1) / 2, p.y + (f.h - 1) / 2};
        const double base_dist = dist(mid, c.home);
        double score = -0.9 * base_dist - 2.5 * danger(mid);
        if (t == "GAYARD") {
            int exits = 0;
            int basin = 0;
            for (int y = -3; y < f.h + 3; ++y) {
                for (int x = -3; x < f.w + 3; ++x) {
                    if (x >= 0 && y >= 0 && x < f.w && y < f.h) continue;
                    const Pos q{p.x+x, p.y+y};
                    if (nav.traversable(q, Move::Water)) {
                        ++basin;
                        if (x >= -1 && y >= -1 && x <= f.w && y <= f.h) ++exits;
                    }
                }
            }
            return score + 4.3 * exits + 1.35 * basin + 0.17 * projection(mid);
        }
        for (int dy = 0; dy < f.h; ++dy) {
            for (int dx = 0; dx < f.w; ++dx) {
                const int amount = nav.ore({p.x + dx, p.y + dy});
                if (amount > 4) score -= 5 + std::min(amount, 320) / 24;
            }
        }
        if (t == "GAREFN") {
            const Pos exit{p.x - 1, p.y + 1};
            double best = 200.0, total = 0.;
            for (const Pos o : ore) {
                const double d = dist(exit, o);
                best = std::min(best, 2.1 * d - std::min(400, nav.ore(o)) / 40.);
                if (d < 12) total += (12 - d) * 0.14;
            }
            if (!ore.empty()) score += std::min(40., total) - 2.1 * best;
            if (nav.blocked(exit)) score -= 42.;
            for (const auto& b : c.buildings) {
                if (b.type != t) continue;
                if (cheb(b.p, p) < 7) score -= 28.;
            }
        } else if (t == "GTGCAN") {
            score += 3.5 * projection(mid);
            if (mining.valid()) score -= 1.8 * std::abs(dist(mid, mining) - 7.);
            for (const auto& b : c.buildings)
                if (b.type == t && cheb(b.p, mid) <= 6) score -= 24.;
            for (const auto& e : c.enemies) {
                const double d = dist(mid, e.p);
                if (d >= 6 && d < 15 && !is_air(e) && !is_ship(e)) score += 3. * strength(e);
            }
        } else if (t == "NASAM" || t == "GAPILL") {
            score += 2.3 * projection(mid);
            for (const auto& e : c.enemies) {
                if ((t == "NASAM") != is_air(e)) continue;
                score += 1.8 * std::max(0., 15. - dist(mid, e.p));
            }
        } else if (one_of(t, {"GAPOWR", "GATECH", "GAWEAT", "GASPYSAT"})) {
            score -= 1.05 * projection(mid);
            // Spread the power grid so splash damage cannot disable it all at once.
            for (const auto& b : c.buildings) {
                if (b.type == t && cheb(mid, b.p) < 5)
                    score -= 3.0 * (5 - cheb(mid, b.p));
            }
            if (mining.valid() && dist(mid, mining) < 8.) score -= 11.;
        } else {
            score += 1.2 * projection(mid);
            const Pos exit{p.x + f.w / 2, p.y + f.h};
            if (nav.blocked(exit)) score -= 19.;
        }
        if (coast.valid() && one_of(t, {"GAPOWR", "GAPILE", "GAREFN"})) {
            // The placed structures add both vision and construction influence.
            score -= (t == "GAREFN" ? 1.5 : 2.9) * dist(mid, coast);
        }
        if (pressure_camp(c) && one_of(t, {"GAPOWR", "GAPILE", "GTGCAN"})) {
            score += 4.5 * projection(mid) - 1.4 * std::abs(dist(mid, c.enemyBase) - (t == "GTGCAN" ? 14. : 17.));
        }
        return score;
    }
};

struct Planner {
    const Ctx& c;
    Book& b;
    int funds;
    int keep = 0;
    bool building = false, defense = false, infantry = false, naval = false, vehicle = false, aircraft = false;

    Planner(const Ctx& cx, Book& bk) : c(cx), b(bk), funds(std::min(c.cash, c.available +
            (c.mode == Mode::Wealth ? std::max(0, c.count("CAOILD") - 2) * 55 :
                std::max(0, c.count("CMIN") - 1) * 185))),
        building(c.busy("building")), defense(c.busy("defense")), infantry(c.busy("infantry")),
        naval(c.busy("naval")), vehicle(c.busy("vehicle")), aircraft(c.busy("aircraft")) {}

    bool start(Str t, int prio, int extra = 0) {
        const auto* a = c.offer(t);
        if (!a) return false;
        const auto lane = (*a)["category"].string();
        bool* busy = lane == "building" ? &building : lane == "defense" ? &defense : lane == "infantry" ? &infantry :
                     lane == "vehicle" ? &vehicle : lane == "naval" ? &naval : lane == "aircraft" ? &aircraft : nullptr;
        if (!busy || *busy) return false;
        const int cost = c.price(t, initial_cost(t));
        if (funds < cost + keep + extra) return false;
        b.add(*a, prio, cost);
        funds -= cost;
        *busy = true;
        return true;
    }

    bool reserve_build(Str t, int prio, bool reserve = true) {
        if (!c.offer(t) || building) return false;
        if (start(t, prio)) return true;
        if (reserve) keep = std::max(keep, c.price(t, initial_cost(t)));
        return false;
    }
};

} // namespace

void economy(const Ctx& c, const Nav& nav, Book& b) {
    struct EState {
        int tick = -1, yardReady = -1, yardRetry = 0, shoreOrder = -1200, shoreIndex = 0;
        std::array<Pos, 12> visited{};
    };
    static EState mem;
    if (c.tick == 0 || c.tick <= mem.tick) mem = EState{};
    mem.tick = c.tick;

    const bool wealth = c.mode == Mode::Wealth, naval = c.mode == Mode::Naval, meat = c.mode == Mode::Meat;
    const bool coastal = wealth || naval;
    const int base = c.count("GACNST") + c.count("NACNST") + c.count("YACNST");
    for (const auto& a : c.v["actions"].array()) {
        if (a["kind"].string() != "deploy") continue;
        const auto* u = c.own(a["unit"].string());
        if (u && is_mcv(u->type)) b.add(a, 1260);
    }
    if (base == 0) {
        for (const auto& u : c.units) {
            if (!is_mcv(u.type) || u.moving || one_of(u.mission, {"Unload", "Construction"})) continue;
            const Value* best = nullptr;
            int bestScore = INT_MIN;
            for (const auto& a : c.v["actions"].array()) {
                if (a["unit"].string() != u.id || a["kind"].string() != "move") continue;
                const Pos p = pos(a);
                if (!p.valid() || !nav.traversable(p, Move::Land, false) || cheb(u.p, p) < 2) continue;
                int score = -2 * cheb(u.p, p);
                for (int y=-2; y<=2; ++y)
                    for (int x=-2; x<=2; ++x)
                        if (nav.traversable({p.x+x, p.y+y}, Move::Land, false)) ++score;
                if (score > bestScore) { bestScore = score; best = &a; }
            }
            if (best) b.add(*best, 1110);
        }
    }

    const Value* normal_place = nullptr;
    const Value* defense_place = nullptr;
    double normal_score = -1e12, defense_score = -1e12;
    bool wantLayout = false;
    for (const auto& p : c.v["production"].array()) {
        if (p["state"].string() == "ready") wantLayout = true;
    }
    if (wantLayout) {
        const Layout layout(c, nav);
        for (const auto& a : c.v["actions"].array()) {
            if (a["kind"].string() != "place") continue;
            const double s = layout.score(a["type"].string(), pos(a));
            if (a["category"].string() == "defense") {
                if (s > defense_score) { defense_score = s; defense_place = &a; }
            } else if (s > normal_score) { normal_score = s; normal_place = &a; }
        }
    }
    if (normal_place) b.add(*normal_place, 1060);
    if (defense_place) b.add(*defense_place, 1070);
    for (const auto& p : c.v["production"].array()) {
        if (p["type"].string() != "GAYARD") continue;
        if (p["state"].string() == "ready" && !normal_place) {
            if (mem.yardReady < 0) mem.yardReady = c.frame;
            if (c.frame - mem.yardReady < 960) continue;
            for (const auto& a : c.v["actions"].array()) {
                if (a["kind"].string() == "cancel" && a["type"].string() == "GAYARD") b.add(a, 1040);
            }
            mem.yardRetry = c.frame + 1250;
            mem.yardReady = -1;
        } else mem.yardReady = -1;
    }

    Planner plan(c, b);
    const int ref = c.count("GAREFN"), miners = c.count("CMIN"), oil = c.count("CAOILD");
    const int radar = c.count("GAAIRC"), tech = c.count("GATECH"), yard = c.count("GAYARD");
    const int factory = c.count("GAWEAP"), rax = c.count("GAPILE"), powerplants = c.count("GAPOWR");
    const int tanks = c.count("MTNK") + c.count("ROBO"), dest = c.count("DEST"), dolphins = c.count("DLPH");
    const int guns = c.count("GTGCAN"), gis = c.count("E1") + c.count("GGI");
    const int aa = c.count("NASAM") + c.count("AEGIS");
    int airThreat = 0, zeppelins = 0, enemyInf = 0, enemyArmor = 0, enemySubs = 0;
    bool sovietTech = false;
    bool miningThreat = false;
    for (const auto& e : c.enemies) {
        if (anti_air_threat(e)) ++airThreat;
        if (e.type == "ZEP") ++zeppelins;
        if (one_of(e.type, {"SUB", "BSUB"})) ++enemySubs;
        if (e.type == "NATECH") sovietTech = true;
        if (cheb(e.p, c.home) <= 34) {
            if (e.category == "infantry" && is_combat(e)) ++enemyInf;
            if (e.category == "vehicle" && is_combat(e) && !is_air(e)) ++enemyArmor;
        }
        if (!coastal && is_combat(e) && cheb(e.p, c.home) <= 24) {
            for (const auto& u : c.units)
                if (is_miner(u.type) && cheb(e.p, u.p) < (meat ? (e.type == "DRON" ? 13 : 8) :
                    (e.type == "DRON" ? 14 : 10))) miningThreat = true;
        }
    }
    const bool pressured = c.enemyNear > std::max(1.8, c.ourForce * 0.58);
    const bool acute = c.enemyNear > std::max(3.2, c.ourForce * 0.92);
    bool dockPreview = false;
    Pos shoreBias;
    if (coastal && yard == 0) {
        int near = INT_MAX;
        for (const auto& t : c.v["terrain"].array()) {
            const int k = int(t["kind"].integer(-1));
            if (k != 2 && k != 6) continue;
            const Pos p = pos(t);
            if (!p.valid() || cheb(c.home, p) > 17) continue;
            if (!dockPreview && k == 2 && wet_foundation(nav, p)) {
                for (const auto& base : c.buildings) {
                    if (!one_of(base.type, {"GACNST", "GAPOWR", "GAPILE", "GAREFN", "GAAIRC", "GAWEAP"})) continue;
                    const Site f = foundation(base.type);
                    const int dx = std::max({0, p.x - base.p.x - f.w + 1, base.p.x - p.x - 3});
                    const int dy = std::max({0, p.y - base.p.y - f.h + 1, base.p.y - p.y - 3});
                    if (std::max(dx, dy) <= 13) { dockPreview = true; break; }
                }
            }
            const int score = d2(c.home, p) - (k == 6 ? 36 : 0);
            if (score < near) { near = score; shoreBias = p; }
        }
        if ((!dockPreview || (mem.yardReady >= 0 && c.frame - mem.yardReady > 120)) &&
                c.frame - mem.shoreOrder >= 120 && !acute) {
            const Obj* scout = nullptr;
            for (const auto& u : c.units) {
                if (!one_of(u.type, {"ADOG", "GHOST", "E1"}) || u.deployed) continue;
                if (!scout || u.type == "GHOST" || (u.type == "ADOG" && scout->type == "E1")) scout = &u;
                if (u.type == "GHOST") break;
            }
            if (scout && !scout->moving) {
                Pos goal = dock_scout_goal(c, nav, *scout, shoreBias, mem.visited);
                if (!goal.valid() && scout->type == "GHOST")
                    goal = nav.scout(scout->p, Move::Amphibious, nav.center(), mem.shoreIndex);
                if (goal.valid()) {
                    b.march(*scout, goal, false, 875);
                    mem.visited[mem.shoreIndex++ % mem.visited.size()] = goal;
                    mem.shoreOrder = c.frame;
                }
            }
        }
    }
    const bool navalContact = c.enemyShips >= dest + dolphins / 2 && c.enemyShips > 0;
    bool safeWater = true;
    for (const auto& e : c.enemies) {
        if (is_ship(e) && is_combat(e) && cheb(c.home, e.p) < 23 && dest < c.enemyShips + 1)
            safeWater = false;
    }
    int onLandOil = 0;
    for (const auto& o : c.neutrals) {
        if (o.type == "CAOILD" && cheb(o.p, c.home) <= 22 && nav.route(c.home, o.p, Move::Foot) >= 0)
            ++onLandOil;
    }
    const bool korea = c.enemyCountry == "Alliance" || c.enemyCountry == "Korean";
    const bool yuri = c.enemyCountry == "YuriCountry";
    const bool soviet = one_of(c.enemyCountry, {"Arabs", "Africans", "Confederation", "Russians"});
    const bool earlyAnchor = !coastal && ((meat && !korea) || soviet);
    const bool quietOpening = !coastal && c.frame < 6300 && c.enemyNear < 0.9;
    const int airCover = std::max(zeppelins >= 2 ? 3 : airThreat >= 3 ? 2 : airThreat > 0 ? 1 : 0,
        (korea && c.frame >= 4000) || (!coastal && !meat && soviet &&
            (sovietTech || (c.frame >= 8100 && guns >= 1))) ? 1 : 0);
    // Both Season 2 island modes start shrouded: nearby water is often still
    // invisible when the first power plant completes. Try the mode-legal dock,
    // then let its live placement offers and the retry timer govern recovery.
    const bool seaPlan = coastal && (yard != 0 || c.frame >= mem.yardRetry);
    const bool oilFunded = !wealth || oil >= 2 || (oil == 1 && c.frame >= 11000 && c.cash >= 1600);
    const bool canExpand = !acute && (c.ourForce >= 1.0 || c.enemyNear < 0.6);
    const int screenForSiege = c.enemyShips == 0 && naval ? 2 : 3;
    const bool wealthSiege = wealth && oilFunded && yard && c.frame >= 6300;
    const bool techWanted = !meat && (naval ? (dest >= screenForSiege && safeWater && (ref >= 2 || oil >= 2)) :
        wealth ? wealthSiege :
        (miners >= 3 && (tanks >= 6 || (c.ourForce >= 5.5 && c.frame >= 12400))));
    const int carrierEscort = wealth && c.enemyShips <= 2 ? 1 + int(c.enemyShips > 0) : (navalContact ? 5 : screenForSiege);
    const bool wantCarrier = coastal && tech && oilFunded && yard &&
        c.count("CARRIER") < (wealth ? 2 : 3) && dest >= carrierEscort && safeWater;
    const bool wantPrism = !coastal && tech && (c.count("SREF") * 3 < tanks + 1) && c.count("SREF") < 10 &&
        (tanks >= 3 || c.frame >= 10000 || yuri);
    const bool wantRobots = !meat && yuri && factory && oilFunded &&
        (coastal ? (dest >= 4 && tech && safeWater) : (ref >= 2 && c.frame > 6400)) && c.count("GAROBO") == 0;

    const bool openingBattery = earlyAnchor && (meat || (factory && ref >= 2 && (enemyArmor >= 2 || c.enemyNear >= 1.5))) && c.frame < 8300;
    const int earlyGuns = c.enemyNear >= 4.5 ? 2 : 1;
    const bool growBeforeSecondGun = openingBattery && meat && ref == 1 && !miningThreat && !acute && c.frame < 6400;
    if (openingBattery && radar && guns < earlyGuns && (guns == 0 || !growBeforeSecondGun) && c.power >= 100 && !plan.defense) {
        if (!plan.start("GTGCAN", guns == 0 ? 978 : 956, guns == 0 ? 0 : 60) && rax)
            plan.keep = std::max(plan.keep, guns == 0 ? 1750 : 1650);
    }
    const int priorityMiners = naval ? 3 : (tanks >= 2 || guns > 0 || c.frame >= 7800) ?
        (meat && c.frame >= 7500 ? std::min(4, ref + 2) : 3) : 2;
    if (!wealth && factory && ref && miners < priorityMiners && (miners == 0 || !miningThreat || (meat && guns && !acute)) &&
            (guns > 0 || naval || tanks >= (miners <= 1 ? 1 : 3) || c.frame >= 7600) &&
            (miners < 2 || (!acute && c.count("GAREFN") >= 2)))
        plan.start("CMIN", 948, miners == 0 ? 0 : 120);
    const bool camp = pressure_camp(c);
    double front = 900.;
    if (camp) {
        for (const auto& bld : c.buildings) {
            if (one_of(bld.type, {"GAPOWR", "GACNST", "GAPILE", "GAAIRC", "GAWEAP", "GAREFN"}))
                front = std::min(front, dist(bld.p, c.enemyBase));
        }
    }

    if (!plan.building && base > 0) {
        const auto build = [&](Str t, int prio = 920, bool reserve = true) { return plan.reserve_build(t, prio, reserve); };
        if (!powerplants && c.count("CAPOWR") == 0) build("GAPOWR", 1030);
        else if (c.power < 0) build("GAPOWR", 1000);
        else if (naval && !rax && !dockPreview) build("GAPILE", 960);
        else if (!wealth && ref == 0) build("GAREFN", 1010);
        else if (coastal && rax && !yard && !dockPreview && !radar && (naval || c.frame >= 1900))
            build("GAAIRC", 950);
        else if (seaPlan && yard == 0 && (dockPreview || (rax && (!naval || radar))) && c.offer("GAYARD"))
            build("GAYARD", 990);
        else if (earlyAnchor && meat && !radar && (c.frame < 5100 || (!guns && !acute && c.available >= 2450)))
            build("GAAIRC", 975);
        else if (!rax) build("GAPILE", 945);
        else if (openingBattery && radar && guns < earlyGuns && c.power < 100) {
            plan.keep = 0;
            build("GAPOWR", 972);
        }
        else if (meat && earlyAnchor && ref == 1 && factory == 0 && (guns || c.pending("GTGCAN")) &&
                 c.frame < 5400 && c.enemyNear < 1.8 && !miningThreat && c.available >= 1500)
            build("GAREFN", 957);
        else if (growBeforeSecondGun && factory && (guns || c.pending("GTGCAN")) && c.power >= 66) {
            build("GAREFN", 960, false);
        }
        else if (coastal && !yard && c.frame < mem.yardRetry && powerplants < 2 && shoreBias.valid())
            build("GAPOWR", 955);
        else if (!seaPlan && factory == 0) {
            if (!meat || !openingBattery || guns >= 1 || c.pending("GTGCAN") || plan.defense || c.frame >= 5400) {
                if (c.frame >= 5400) plan.keep = 0;
                build("GAWEAP", 962);
            }
        }
        else if (wealth && !radar && (yard || c.frame > 2200)) build("GAAIRC", 932);
        else if (naval && onLandOil > 0 && !radar && (c.cash >= 4200 || korea) && dest >= 1)
            build("GAAIRC", 910, false);
        else if (meat && !radar && !acute && (!guns || c.available >= 2850) &&
                (tanks >= 2 || enemyArmor > 0 || c.frame > 5700))
            build("GAAIRC", 920);
        else if (meat && radar && c.power < 108 && guns == 0) build("GAPOWR", 960);
        else if (!coastal && guns > 0 && c.power < 100 && c.enemyNear >= 3 && c.available >= 800 && guns < 3)
            build("GAPOWR", 949, false);
        else if (!wealth && ref < 2 && (canExpand || (guns > 0 && !miningThreat && c.power >= 0)) &&
                (naval ? (dest >= 2 || oil >= 2) :
                    ((!meat && factory) || tanks >= 1 || (guns > 0 && c.frame >= 4600) || c.frame >= 5200)))
            build("GAREFN", 875, c.frame > 6100);
        else if (!coastal && !meat && !radar && factory && ref >= 2 &&
                 (c.enemyNear > 1.5 || (soviet && tanks >= 3)) && c.frame >= 4800)
            build("GAAIRC", 927);
        else if (airCover > aa && !radar) build("GAAIRC", 960);
        else if (radar && airCover > aa && c.power < 50) build("GAPOWR", 950);
        else if (!coastal && ref == 2 && c.frame >= 7500 && !miningThreat && !acute &&
                 c.available >= 2250 && nav.ore_cells().size() >= 28)
            build("GAREFN", 916, false);
        else if (meat && ref == 2 && c.frame >= 11100 && miners >= 2 && !miningThreat && c.enemyNear < 3.2 &&
                 nav.ore_cells().size() >= 20)
            build("GAREFN", 908);
        else if (!coastal && factory == 1 && miners >= 4 && tanks >= 5 && c.available >= 3500 && !acute)
            build("GAWEAP", 902, false);
        else if (wantRobots && canExpand && c.available >= 1050) {
            if (c.power < 110) build("GAPOWR", 915, false);
            else build("GAROBO", 910, false);
        }
        else if (techWanted && !radar && canExpand) build("GAAIRC", 910);
        else if (techWanted && !factory && (canExpand || (wealthSiege && c.enemyNear < 3))) build("GAWEAP", 905);
        else if (techWanted && !tech && (canExpand || (wealthSiege && c.enemyNear < 3))) {
            if (c.power < 105) build("GAPOWR", 940);
            else build("GATECH", 905);
        } else if (!wealth && ref < 3 && c.frame > 8100 && (canExpand || (guns && !miningThreat)) &&
                   (miners < 4 || c.available >= 3500))
            build("GAREFN", 850, false);
        else if (camp && front > 16. && c.available >= 3200 && powerplants + rax < 15) {
            if (c.power < 135) build("GAPOWR", 840, false);
            else build("GAPILE", 824, false);
        }
        else if (c.frame >= 9200 && tech && !meat && !c.count("GASPYSAT") && c.available > 2600 && !pressured &&
                 (!wantCarrier || c.available >= 4200) && (!wantPrism || c.available >= 3200)) {
            if (c.power < 102) build("GAPOWR", 851, false);
            else build("GASPYSAT", 901, false);
        } else if (c.super && !meat && !naval && tech && !c.count("GAWEAT") && c.frame > 11500 &&
                   oilFunded && !pressured && c.ourForce > 8 && c.available >= 5200) {
            if (c.power < 202) build("GAPOWR", 857, false);
            else build("GAWEAT", 895, false);
        } else if (!wealth && c.available >= 4300 && c.frame > 9500 && !acute) {
            if (naval && yard < 2 && dest >= 6) build("GAYARD", 840, false);
            else if (factory && factory < 2 && tanks >= 6) build("GAWEAP", 840, false);
        }
    }
    if (base == 0 && !meat && !c.count("AMCV")) plan.start("AMCV", 970);

    if (!plan.defense) {
        const int cannon_cap = meat ? (camp && front < 22. ? 6 : c.frame < 7300 && c.enemyNear < 3 ? 1 : 3) :
            wealth ? (oil >= 3 && enemyArmor > 0 ? 1 : 0) :
            naval ? (c.enemyNear > 2.2 && !navalContact ? 1 : 0) :
            (earlyAnchor || c.frame >= 6100) && c.enemyNear > 1.2 ? (c.enemyNear >= 7 ? 3 : 2) : 0;
        if (radar && airCover > aa && c.count("NASAM") < airCover && c.power >= 48)
            plan.start("NASAM", 914, wealth ? 850 : 0);
        if (!plan.defense && radar && c.power >= 100 && guns < cannon_cap && (meat || tanks >= 2 || c.enemyNear > 3.5)) {
            if (!plan.start("GTGCAN", 914, guns == 0 ? 30 : 470) && meat && guns == 0 && !acute && tanks >= 2)
                plan.keep = std::max(plan.keep, 1850);
        }
        if (!plan.defense && rax && enemyInf >= 3 && c.count("GAPILL") < 2 && c.enemyNear > 0.7)
            plan.start("GAPILL", 866, wealth ? 600 : 100);
    }

    if (!plan.naval && yard) {
        const bool saveForWealthTech = wealthSiege && (!tech || c.pending("GATECH")) && safeWater && c.enemyNear < 2.5;
        const int maxDest = saveForWealthTech ? (c.enemyShips >= 2 ? 2 : 1) :
            wealth && oil < 2 ? (c.enemyShips > 0 ? 4 : 2) : (tech ? 10 : 7);
        if (wantCarrier) plan.start("CARRIER", 894, wealth ? 360 : 0);
        const bool saveForCarrier = wantCarrier && !plan.naval && (!navalContact || dest >= c.enemyShips + 1);
        if (!plan.naval && radar && dest >= 2 && c.count("AEGIS") < (airThreat >= 4 ? 2 : 1) && (airThreat || korea || c.enemyShips >= 4))
            plan.start("AEGIS", 880, (wealth ? 1200 : 0) + (saveForCarrier && !airThreat ? 1400 : 0));
        if (!plan.naval && tech && ((wealth && enemySubs > 0 && !saveForCarrier) || (naval && navalContact)) &&
                dest >= (wealth ? 1 : 2) && dolphins < std::min(5, c.enemyShips + 1))
            plan.start("DLPH", 873, wealth ? 550 : 0);
        if (!plan.naval && !saveForCarrier && (dest < maxDest || (navalContact && dest < 16))) {
            int reserve = wealth ? (saveForWealthTech ? (dest == 0 ? 650 : 2000) :
                                    dest < 1 ? 1350 : oil < 2 ? 1500 : 550) : (dest < 2 ? 0 : (techWanted && !tech ? 850 : 150));
            if (navalContact) reserve /= 2;
            plan.start("DEST", dest < 2 || navalContact ? 900 : 772, reserve);
        }
    }

    if (!plan.vehicle && factory) {
        int targetMiners = std::min(7, 2 + std::max(0, ref-1) + (c.frame > 8900) + (c.frame > 11600));
        if (nav.ore_cells().empty() && miners >= 1) targetMiners = miners;
        if (!wealth && ref && miners < targetMiners && (!pressured || !miners || (guns > 0 && !miningThreat && !acute)) &&
                (miners == 0 || naval || tanks >= 2 || (guns > 0 && !miningThreat) || c.frame > 6200) &&
                (miners < ref+1 || c.available >= 2200))
            plan.start("CMIN", miners == 0 ? 960 : 835, miners == 0 ? 0 : 170);
        if (!plan.vehicle && c.count("GAROBO") && c.power >= 0 && c.count("ROBO") < (yuri ? 10 : 5))
            plan.start("ROBO", 850, wealth ? 500 : 80);
        if (!plan.vehicle && wantPrism) plan.start("SREF", 860);
        if (!plan.vehicle && airCover > 0 && c.count("FV") < std::min(6, 1 + airThreat + zeppelins))
            plan.start("FV", 836, wealth ? 1000 : 50);
        if (!plan.vehicle && !coastal && (c.count("GGI") >= 3 || (c.count("E1") >= 2 && enemyInf >= 4)) &&
                c.count("FV") < (meat ? 4 : 3) &&
                (tanks >= 2 || (meat && guns > 0 && c.frame > 5200)) && (enemyArmor > 0 || c.frame > 6100))
            plan.start("FV", 821, acute ? 0 : 230);
        if (!plan.vehicle && (!wantPrism || acute || tanks < 3) && !naval &&
                (!wealth || !seaPlan || enemyArmor > 0)) {
            plan.start("MTNK", pressured ? 897 : 790, wealth ? (acute ? 0 : 960) : 0);
        }
    }

    if (!plan.infantry && rax) {
        if (coastal && !yard && !c.count("ADOG") && !dockPreview && c.frame < 6100 && !acute)
            plan.start("ADOG", 913);
        if (onLandOil > c.count("ENGINEER") && c.count("ENGINEER") < 3)
            plan.start("ENGINEER", 911, wealth ? 1250 : 170);
        if (!plan.infantry && !coastal && c.count("ADOG") == 0 && c.frame < 4500 && enemyInf < 4)
            plan.start("ADOG", 821, 150);
        if (!plan.infantry && !coastal && !meat && radar && c.count("GHOST") < 2 &&
                (enemyInf >= 4 || (yuri && c.frame >= 6400)))
            plan.start("GHOST", 876, pressured ? 50 : 330);
        const int ggi = c.count("GGI");
        const int maxGgi = naval ? (airThreat || enemyArmor ? 5 : 2) : wealth && seaPlan ? 1 :
            (quietOpening ? (meat ? 3 : 1) : pressured ? (meat && miners < 4 ? 6 : 12) : earlyAnchor ? 6 : meat ? 5 : 4);
        if (!plan.infantry && ggi < maxGgi && (enemyArmor > 0 || airCover > 0 || (!wealth && ggi < 2) || meat) &&
                (!coastal || dest >= 1 || acute || gis == 0))
            plan.start("GGI", pressured ? 870 : 652, wealth ? 1450 : 420);
        if (!plan.infantry && coastal && radar && (!yard || dest >= 2 || c.frame >= 5700)) {
            if (tech && !c.count("TANY") && (oil >= 2 || naval)) plan.start("TANY", 825, wealth ? 980 : 500);
            const int ghosts = c.count("GHOST");
            if (!plan.infantry && ghosts < (wealth && oil < 2 ? 1 : tech ? 2 : 3))
                plan.start("GHOST", 798, (wealth ? (ghosts ? 1500 : 850) : 550) + (wantCarrier ? 750 : 0));
        }
        if (!plan.infantry && c.count("E1") < (enemyInf > 5 ? 9 : quietOpening ? 1 : wealth ? 0 : coastal ? 2 : 4))
            plan.start("E1", enemyInf > 3 ? 807 : 620, wealth ? 1450 : 440);
    }
    if (!plan.aircraft && tech && !naval && c.count("ORCA") < (wealth ? 2 : 4) && c.ourForce >= 6 && !acute)
        plan.start("ORCA", 750, wealth ? 1500 : 1050);
    if (!plan.infantry && !naval && !meat && c.frame > 9500 && c.count("JUMPJET") == 0 && c.ourForce >= 4 && !c.enemyBase.valid())
        plan.start("JUMPJET", 685, wealth ? 1300 : 850);
}

} // namespace bot
