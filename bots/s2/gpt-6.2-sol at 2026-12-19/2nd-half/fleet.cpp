#include "bot.hpp"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <vector>

namespace citadel {
namespace {

constexpr int P_EMERGENCY = 900;
constexpr int P_DECISIVE = 860;
constexpr int P_FIRE = 780;
constexpr int P_MANEUVER = 660;
constexpr int P_EXPLORE = 550;

template<class... S>
bool oneOf(Text t, S... s) { return ((t == s) || ...); }

bool yardType(Text t) { return oneOf(t, "GAYARD", "NAYARD", "YAYARD"); }
bool transportType(Text t) { return oneOf(t,"LCRF","SAPC","YHVR"); }
bool conyardType(Text t) { return oneOf(t, "GACNST", "NACNST", "YACNST"); }
bool navalType(Text t) {
    return oneOf(t, "DEST", "AEGIS", "CARRIER", "DLPH", "LCRF", "DRED", "SUB", "BSUB",
                 "SQD", "HYD", "SAPC", "YHVR");
}
bool underwaterType(Text t) { return oneOf(t, "SUB", "BSUB", "SQD", "DLPH"); }

float buildingValue(Text t) {
    if (yardType(t)) return 1500.f;
    if (conyardType(t)) return 1400.f;
    if (oneOf(t, "GACSPH", "GAWEAT", "NAMISL", "NAIRON", "YAPPET", "YAGNTC")) return 1350.f;
    if (oneOf(t, "GATECH", "NATECH", "YATECH", "NAPSIS")) return 1150.f;
    if (oneOf(t, "GTGCAN", "ATESLA", "TESLA", "NAFLAK", "NASAM", "YAPSYT", "GAPILL")) return 820.f;
    if (oneOf(t, "GAAIRC", "NARADR", "GAREFN", "NAREFN", "YAREFN", "GAOREP")) return 900.f;
    if (t.ends_with("POWR") || t == "NANRCT") return 780.f;
    return 620.f;
}

bool cellOk(const World& w, Cell c, Domain d) {
    return c.valid() && w.map.passable(c, d) && !w.map.blocked(c);
}
bool cellReach(const World& w, Cell from, Cell to, Domain d) {
    return cellOk(w, to, d) && (!from.valid() || w.map.connected(from, to, d));
}
float edist(Cell a, Cell b) {
    return a.valid() && b.valid() ? std::sqrt(float(d2(a, b))) : 1e6f;
}
Cell aimAt(const Object& u) {
    if (!isBuilding(u)) return u.p;
    const Cell rect=footprint(u.type);
    return {u.p.x+(rect.x-1)/2,u.p.y+(rect.y-1)/2};
}
Cell snapCell(const World& w, Cell desired, Domain d, Cell from, int radius) {
    if (!desired.valid()) return {};
    Cell c = w.map.nearby(desired, d, radius, from);
    if (cellReach(w, from, c, d)) return c;
    const int rmax = std::clamp(radius, 1, 12);
    for (int r = 1; r <= rmax; ++r) {
        for (int dy = -r; dy <= r; ++dy) for (int dx = -r; dx <= r; ++dx) {
            if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
            Cell q{desired.x + dx, desired.y + dy};
            if (cellReach(w, from, q, d)) return q;
        }
    }
    return {};
}
int waterClearance(const World& w, Cell c, int maxR) {
    if (!cellOk(w, c, Domain::Water)) return -1;
    int best = maxR;
    for (int dy = -1; dy <= 1; ++dy) for (int dx = -1; dx <= 1; ++dx) {
        if (!dx && !dy) continue;
        int k = 1;
        while (k <= maxR && cellOk(w, Cell{c.x + dx * k, c.y + dy * k}, Domain::Water)) ++k;
        best = std::min(best, k - 1);
    }
    return best;
}

struct Enemies {
    std::vector<const Object*> all, ships, surface, subs, air, buildings, ground, infantry;
};
Enemies collectEnemies(const World& w) {
    Enemies es;
    for (const Object& e : w.enemies) {
        if (!e.p.valid()) continue;
        const Object* p = &e;
        es.all.push_back(p);
        const bool bld = isBuilding(e);
        const bool air = !bld && (isAir(e) || e.category == "aircraft");
        const bool shp = !bld && !air && isShip(e);
        if (bld) es.buildings.push_back(p);
        else if (air) es.air.push_back(p);
        else if (shp) {
            es.ships.push_back(p);
            if (underwaterType(e.type)) es.subs.push_back(p);
            else es.surface.push_back(p);
        } else {
            es.ground.push_back(p);
            if (e.category == "infantry" ||
                oneOf(e.type, "E1", "E2", "INIT", "ENGINEER", "GGI", "FLAKT", "SHK", "DESO",
                      "GHOST", "TANY", "YURI", "BRUTE", "VIRUS", "SPY", "CLEG", "ADOG", "DOG"))
                es.infantry.push_back(p);
        }
    }
    return es;
}

struct Own {
    std::vector<const Object*> ships, lcrfs, amphs;
};
Own collectOwn(const World& w) {
    Own own;
    for (const Object& u : w.units) {
        if (!u.p.valid()) continue;
        if (isShip(u) || navalType(u.type) || u.category == "naval") {
            if (u.type == "LCRF") own.lcrfs.push_back(&u);
            else own.ships.push_back(&u);
        } else if (w.mode == Mode::Naval && oneOf(u.type, "GHOST", "TANY")) {
            own.amphs.push_back(&u);
        }
    }
    return own;
}

bool enemyGoal(const World& w, Cell& goal) {
    if (w.enemyBaseKnown && w.enemyBase.valid()) { goal = w.enemyBase; return true; }
    const Object* best=nullptr;
    float value=-1e9f;
    for (const Object& e : w.enemies)
        if (e.p.valid() && !isAir(e)) {
            if (!isBuilding(e) && !isShip(e) && !isHarvester(e.type)) continue;
            const float v=(isBuilding(e)?100.f+buildingValue(e.type)*.06f:isShip(e)?80.f:18.f)-.28f*dist(w.home,e.p);
            if (v>value) { best=&e; value=v; }
        }
    if (best) { goal=best->p; return true; }
    if (w.state.enemyContact.valid() && w.frame - w.state.contactSeen <= 1600) {
        goal = w.state.enemyContact;
        return true;
    }
    return false;
}

Cell homeWater(const World& w, const std::vector<const Object*>& ships) {
    Cell best;
    float bestScore = -1e9f;
    auto consider = [&](Cell c, float bonus) {
        if (!cellOk(w, c, Domain::Water) || !w.map.contains(c)) return;
        float sc = bonus - dist(c, w.home.valid() ? w.home : c) * 0.25f;
        if (sc > bestScore) { bestScore = sc; best = c; }
    };
    for (const Object& b : w.buildings) {
        if (!isBuilding(b)) continue;
        if (yardType(b.type)) {
            Cell c = w.map.nearby(b.p, Domain::Water, 12, b.p);
            consider(c, 80.f - dist(c, b.p));
        } else if (conyardType(b.type) || b.type.ends_with("WEAP") || b.type.ends_with("REFN") ||
                   b.type.ends_with("POWR")) {
            Cell c = w.map.nearby(b.p, Domain::Water, 20, b.p);
            consider(c, 15.f - dist(c, b.p) * 0.2f);
        }
    }
    if (w.rally.valid()) consider(w.map.nearby(w.rally, Domain::Water, 12, w.home), 8.f);
    if (w.home.valid()) consider(w.map.nearby(w.home, Domain::Water, 32, w.home), 0.f);
    if (!best.valid())
        for (const Object* s : ships) if (s && cellOk(w, s->p, Domain::Water)) { best = s->p; break; }
    return best;
}

Cell forwardWater(const World& w, Cell home, const std::vector<const Object*>& ships) {
    Cell goal;
    if (!enemyGoal(w, goal)) return {};
    for (int r : {4, 8, 12, 16, 22, 28, 36}) {
        Cell c = w.map.nearby(goal, Domain::Water, r, home);
        if (!cellOk(w, c, Domain::Water)) continue;
        if (home.valid() && !w.map.connected(home, c, Domain::Water)) continue;
        bool reach = ships.empty();
        for (const Object* s : ships)
            if (s && cellReach(w, s->p, c, Domain::Water)) { reach = true; break; }
        if (reach) return c;
    }
    return {};
}

Cell exploreGoal(const World& w) {
    Cell g;
    if (enemyGoal(w, g)) return g;
    if (w.rally.valid()) return w.rally;
    if (w.map.known > 0 && w.map.minX <= w.map.maxX && w.map.minY <= w.map.maxY)
        return Cell{(w.map.minX + w.map.maxX) / 2, (w.map.minY + w.map.maxY) / 2};
    return w.home.valid() ? w.home : w.rally;
}

Cell sweepHeading(const World& w,const Object& s) {
    Cell center=exploreGoal(w);
    if ((w.mode!=Mode::Naval && w.mode!=Mode::Wealth) || w.frame<12800 || !w.rally.valid()) return center;
    if (enemyGoal(w,center)) return center;
    static constexpr std::array<Cell,8> arc{{{31,4},{20,24},{-1,32},{-24,20},{-33,-2},{-21,-22},{4,-33},{23,-19}}};
    const auto q=arc[(unsigned(s.track)+unsigned(w.frame/1440))&7];
    return {w.rally.x+q.x,w.rally.y+q.y};
}

bool recentMoveOrder(const World& w, const Object& actor, int cd) {
    const Memory& m = w.memory(actor);
    if (w.frame - m.issued >= std::max(1, cd)) return false;
    return oneOf(m.order, "move", "march", "attack_move", "attack_march");
}

bool moveTo(const World& w, Orders& o, const Object& actor, Cell dest, int priority,
             bool aggressive, int cooldown) {
    if (!dest.valid() || dest == actor.p) return false;
    const auto& mem=w.memory(actor);
    if (w.mode==Mode::Naval && recentMoveOrder(w,actor,410) && w.frame-mem.lastMoved<140 &&
        dist(actor.p,mem.destination)>3 && dist(dest,mem.destination)<= (priority>=850?2:5)) return true;
    if (o.march(actor, dest, priority, aggressive, cooldown)) return true;
    if (aggressive && actor.can("march") && !(w.map.visible(dest) || w.map.sampled(dest)) &&
        !recentMoveOrder(w, actor, cooldown))
        return o.march(actor, dest, priority, false, cooldown);
    return false;
}

bool hasAttack(const World& w, const Object& actor, const Object& target) {
    const auto [first, last] = w.actorActions.equal_range(actor.id);
    for (auto it = first; it != last; ++it) {
        const Action* a = it->second;
        if (a->kind == "attack" && a->target == target.id) return true;
    }
    return false;
}
bool issueAttack(const World& w, Orders& o, const Object& actor, const Object& target,
                 int priority, int cooldown) {
    if (!hasAttack(w, actor, target)) return false;
    const auto& m=w.memory(actor);
    if (m.order=="attack" && m.targetType==target.type && w.frame-m.issued<cooldown &&
        dist(m.destination,target.p)<=5) return true;
    o.attack(actor, target, priority, cooldown);
    return true;
}

bool hasActorAction(const World& w, const Object& actor, Text kind) {
    const auto [first, last] = w.actorActions.equal_range(actor.id);
    for (auto it = first; it != last; ++it)
        if (it->second->kind == kind) return true;
    return false;
}

Cell retreatCell(const World& w, const Object& unit, const Enemies& es, Cell home, Domain d) {
    Cell best;
    float bestScore = -1e9f;
    auto consider = [&](Cell c, float movePenalty) {
        if (!cellReach(w, unit.p, c, d)) return;
        float sc = -w.threat(c, 8, d == Domain::Water ? Domain::Water : Domain::Land) * 4.f - dist(c, unit.p) * movePenalty;
        if (home.valid()) sc -= dist(c, home) * 0.3f;
        if (d == Domain::Water) sc += waterClearance(w, c, 2) * 0.6f;
        for (const Object* e : es.all) {
            if (oneOf(e->type, "DRED", "BSUB") && dist(c, e->p) <= 7) sc -= 8.f;
        }
        if (sc > bestScore) { bestScore = sc; best = c; }
    };
    consider(unit.p, 0.1f);
    for (int r : {4, 8, 12}) {
        for (int k = 0; k < 8; ++k) {
            const double a = k * 0.7853981633974483;
            Cell c{unit.p.x + int(std::lround(std::cos(a) * r)),
                   unit.p.y + int(std::lround(std::sin(a) * r))};
            consider(c, 0.3f);
        }
    }
    if (home.valid()) {
        Cell h = snapCell(w, between(unit.p, home, 0.65), d, unit.p, 5);
        consider(h, 0.25f);
    }
    return best;
}

bool nearEnemy(const Enemies& es, Cell p, int radius) {
    for (const Object* e : es.all) if (dist(p, e->p) <= radius) return true;
    return false;
}

void fallbackIdle(const World& w, Orders& o, const Object& s, const Own& own, const Enemies& es,
                  Cell home, Cell forward, bool pushReady) {
    const Domain d = Domain::Water;
    Cell last = s.p;
    Cell goal = sweepHeading(w,s);
    if (pushReady) {
        const auto& mem=w.memory(s);
        if (!forward.valid() && recentMoveOrder(w,s,480) && w.frame-mem.lastMoved<160 &&
            dist(s.p,mem.destination)>3) return;
        if (forward.valid() && dist(s.p, forward) > 3 && cellReach(w, s.p, forward, d)) {
            if (moveTo(w, o, s, forward, P_MANEUVER, true, 64)) return;
        }
        const bool wide=w.mode==Mode::Wealth && !w.enemyBaseKnown && w.frame>8000 && (s.track&3)==0;
        auto wp=w.map.probe(s.p,goal,d,mem.destination,s.track+(w.frame/800)*7,wide);
        if (wp.valid()) { moveTo(w,o,s,wp,P_EXPLORE,true,192); return; }
        wp = w.map.explore(s.p, goal, d, s.track);
        if (cellReach(w, s.p, wp, d) && dist(wp, s.p) > 2) {
            moveTo(w, o, s, wp, P_EXPLORE, true, 96);
            return;
        }
        return;
    }
    if (home.valid()) {
        if (dist(s.p, home) > 6) {
            Cell g = snapCell(w, home, d, s.p, 5);
            if (g.valid() && dist(g, s.p) > 1) {
                moveTo(w, o, s, g, P_MANEUVER, true, 64);
                return;
            }
        }
        if (s.type == "DLPH" && !es.all.empty()) {
            Cell wp = w.map.explore(s.p, goal, d, (s.p.x + s.p.y * 3) & 7);
            if (cellReach(w, s.p, wp, d) && dist(wp, s.p) > 2) {
                moveTo(w, o, s, wp, P_EXPLORE, true, 96);
                return;
            }
        }
        return;
    }
    Cell wp = w.map.explore(s.p, goal, d, (s.p.x + s.p.y * 3) & 7);
    if (cellReach(w, s.p, wp, d) && dist(wp, s.p) > 2) moveTo(w, o, s, wp, P_EXPLORE, true, 96);
    (void)own;
    (void)last;
}

const Object* pickShipTarget(const World& w, const Object& s, const Enemies& es, bool pushReady,
                             bool dolphin) {
    const Object* best = nullptr;
    float bestScore = -1e9f;
    for (const Object* e : es.all) {
        if (isAir(*e)) continue;
        float sc = -1e9f;
        const int d = dist(s.p, e->p);
        if (isBuilding(*e)) {
            if (dolphin) continue;
            if (!pushReady && d > 14) continue;
            Cell wc = w.map.nearby(aimAt(*e), Domain::Water, 8, s.p);
            if (!cellOk(w, wc, Domain::Water) || d2(wc,aimAt(*e))>65) continue;
            sc = 250.f + buildingValue(e->type) * 0.12f - d * 8.f;
            if (oneOf(e->type, "GTGCAN", "NASAM", "ATESLA", "TESLA", "NAFLAK", "YAPSYT")) sc += 100.f;
        } else if (isShip(*e)) {
            if (!pushReady && d>10 && !transportType(e->type)) continue;
            if (d>8 && !w.map.connected(s.p,e->p,Domain::Water)) {
                const auto near=w.map.nearby(e->p,Domain::Water,dolphin?6:8,s.p);
                if (!near.valid() || d2(near,e->p)>(dolphin?36:64)) continue;
            }
            if (transportType(e->type)) sc=(w.mode==Mode::Wealth && w.frame<7400 ? 1790.f : 1230.f)-d*9.f;
            else if (e->type == "DRED") sc = 1560.f;
            else if (e->type == "BSUB") sc = 1660.f;
            else if (e->type == "SUB") sc = 1420.f;
            else if (e->type == "SQD" || e->type == "DLPH") sc = 1200.f;
            else if (e->type == "CARRIER") sc = 1050.f;
            else if (e->type == "DEST") sc = dolphin ? 520.f : 920.f;
            else if (e->type == "AEGIS") sc = dolphin ? 450.f : 860.f;
            else sc = 700.f;
            if (underwaterType(e->type)) sc += 140.f;
            if (dolphin && oneOf(e->type, "DEST", "AEGIS") && e->hp > 55) sc -= 250.f;
            sc += (100 - std::clamp(e->hp, 0, 100)) * 1.4f - d * 7.f;
            if (w.mode==Mode::Naval && edist(s.p,e->p)<=(dolphin?6.35f:8.35f)) sc+=255.f;
            if (w.mode==Mode::Naval && d>8) {
                sc-=d*6.f;
                if (dolphin && !underwaterType(e->type)) sc-=180.f;
            }
            if (d > 34) sc -= 140.f;
            if (w.enemyBaseKnown && dist(e->p, w.enemyBase) <= 14) sc += 50.f;
        } else {
            if (dolphin || !pushReady || d > 12) continue;
            Cell wc = w.map.nearby(e->p, Domain::Water, 7, s.p);
            if (!cellOk(w, wc, Domain::Water) || d2(wc,e->p)>68) continue;
            sc = 190.f + (100 - std::clamp(e->hp, 0, 100)) * 0.6f - d * 9.f;
        }
        if (sc > bestScore) { bestScore = sc; best = e; }
    }
    return best;
}

Cell closestReachableWater(const World& w, Cell desired, Cell from, int maxR) {
    Cell best;
    int bestScore = 1000000;
    for (int dy = -maxR; dy <= maxR; ++dy) for (int dx = -maxR; dx <= maxR; ++dx) {
        Cell c{desired.x + dx, desired.y + dy};
        if (!cellReach(w, from, c, Domain::Water)) continue;
        const int sc = dist(c, desired) * 100 + dist(c, from);
        if (sc < bestScore) { bestScore = sc; best = c; }
    }
    return best;
}

Cell firingWater(const World& w, const Object& s, const Object& t, float range) {
    Cell p;
    float best=-1e9f;
    const int radius=int(std::floor(range));
    const Cell aim=aimAt(t);
    for (int dy=-radius;dy<=radius;++dy) for (int dx=-radius;dx<=radius;++dx) {
        const float r2=float(dx*dx+dy*dy);
        if (r2>range*range || r2<4.f) continue;
        const Cell c{aim.x+dx,aim.y+dy};
        if (!cellReach(w,s.p,c,Domain::Water) || w.map.occupied(c)) continue;
        const auto j=static_cast<unsigned>(c.x*3109+c.y*9091)^static_cast<unsigned>(s.track*1379);
        float value = -.8f*dist(s.p,c)+.28f*r2 + float(j%17)*.47f;
        value += waterClearance(w,c,2)*.75f;
        if (w.mode==Mode::Naval) value-=1.7f*w.threat(c,7,Domain::Water);
        for (const auto& u : w.units) if (u.p==c && u.id!=s.id) value-=12.f;
        if (value>best) { best=value; p=c; }
    }
    return p;
}

void runDEST(const World& w, Orders& o, const Object& s, const Enemies& es, const Own& own,
              Cell home, Cell forward, Cell assembly, bool pushReady, bool dolphin) {
    const Domain d = Domain::Water;
    if (s.hp <= 25 && nearEnemy(es, s.p, 10)) {
        Cell r = retreatCell(w, s, es, home, d);
        if (r.valid() && dist(r, s.p) > 1) {
            moveTo(w, o, s, r, P_EMERGENCY, false, 48);
            return;
        }
    }
    const Object* target = pickShipTarget(w, s, es, pushReady, dolphin);
    if (target) {
        const bool urgent = oneOf(target->type, "DRED", "BSUB", "SUB") ||
                            (transportType(target->type) && w.mode==Mode::Wealth) ||
                            dist(s.p, target->p) <= 10 ||
                            (w.underAttack && dist(target->p, w.home) <= 18);
        const int prio = urgent ? P_DECISIVE : P_FIRE;
        const float range=dolphin?6.f:8.f;
        if (edist(s.p,aimAt(*target))<=range+.12f && issueAttack(w,o,s,*target,prio,urgent?80:132)) return;
        if (w.mode==Mode::Naval && isShip(*target) && !transportType(target->type) &&
            dist(s.p,target->p)>9 && dist(s.p,w.home)<=32) {
            float force=0, opposition=0;
            for (const auto* u : own.ships) if (dist(s.p,u->p)<=13)
                force+=u->type=="DEST" ? .62f+.009f*u->hp : u->type=="DLPH" ? .9f : u->type=="CARRIER" ? .82f : .08f;
            for (const auto* e : es.ships) if (dist(e->p,target->p)<=12)
                opposition+=oneOf(e->type,"SUB","BSUB","DEST","SQD","DLPH") ? 1.45f :
                    e->type=="DRED" ? .66f : .45f;
            if (force+1.15f<opposition*.79f && opposition>3.f) {
                const auto form=assembly.valid()?assembly:home;
                if (form.valid() && dist(s.p,form)>6) moveTo(w,o,s,snapCell(w,form,d,s.p,6),707,false,140);
                return;
            }
        }
        const Cell firing=firingWater(w,s,*target,range-.30f);
        if (firing.valid() && firing!=s.p) {
            const auto& m=w.memory(s);
            if (!(recentMoveOrder(w,s,240) && w.frame-m.lastMoved<120 && dist(m.destination,firing)<=2))
                moveTo(w,o,s,firing,prio-35,false,105);
            return;
        }
        if (issueAttack(w,o,s,*target,prio,126)) return;
    }
    fallbackIdle(w, o, s, own, es, !pushReady && assembly.valid()?assembly:home, forward,
                 pushReady || (w.mode==Mode::Wealth && w.frame<7450 && !w.enemyBaseKnown));
}

const Object* pickCarrierTarget(const World& w, const Object& s, const Enemies& es, bool pushReady) {
    const Object* best = nullptr;
    float bestScore = -1e9f;
    for (const Object* e : es.all) {
        if (isAir(*e) || underwaterType(e->type)) continue;
        float sc = -1e9f;
        const int d = dist(s.p, e->p);
        if (isBuilding(*e)) {
            if (!pushReady && d > 28) continue;
            sc = 280.f + buildingValue(e->type) * 0.50f - d * 4.f;
            sc-=58.f*w.threat(e->p,7,Domain::Air);
            if (yardType(e->type) && w.mode==Mode::Naval) sc+=245.f;
            if ((e->type.ends_with("POWR") || e->type=="NANRCT") && !es.air.empty()) sc+=135.f;
        } else if (isShip(*e)) {
            if (e->type == "DRED") sc = 1550.f;
            else if (e->type == "CARRIER") sc = 1120.f;
            else if (e->type == "SUB") sc = 980.f;
            else if (e->type == "DEST") sc = 860.f;
            else if (e->type == "AEGIS") sc = 560.f;
            else sc = 700.f;
            sc += (100 - std::clamp(e->hp, 0, 100)) - d * 4.5f;
        } else {
            if (!pushReady || d > 24) continue;
            sc = 230.f + (100 - std::clamp(e->hp, 0, 100)) * 0.3f - d * 5.f;
        }
        if (dist(e->p,w.home) <= 16 && d <= 24) sc += 42.f;
        if (w.mode==Mode::Naval) {
            if (edist(s.p,aimAt(*e))<=24.8f) sc+=136.f;
            else if (d>33 && es.ships.size()>1) sc-=140.f;
        }
        if (sc > bestScore) { bestScore = sc; best = e; }
    }
    return best;
}

float carrierDanger(const World& w, const Enemies& es, Cell c) {
    float s = .55f*w.threat(c,12)+1.7f*w.threat(c,11,Domain::Water);
    for (const Object* e : es.buildings) {
        const int d = dist(c, e->p);
        if (d <= 9) s += 1.5f * (10 - d);
        else if (d <= 14) s += 0.35f * (15 - d);
    }
    for (const Object* e : es.ships) {
        if (!oneOf(e->type, "DRED", "BSUB", "CARRIER")) continue;
        const float d=edist(c,e->p);
        if (d >= 8 && d <= 25.f) s += d>21.f ? 1.15f : 2.3f;
        else if (d < 8) s += 3.f;
    }
    return s;
}

Cell carrierFiringCell(const World& w, const Object& s, const Object& target, const Enemies& es) {
    Cell best;
    float bestScore = -1e9f;
    auto consider = [&](Cell c) {
        if (!cellReach(w, s.p, c, Domain::Water) || w.map.occupied(c)) return;
        const float e = edist(c, target.p);
        if (e < 9.f || e > 24.65f) return;
        const int clear = waterClearance(w, c, 2);
        if (clear < 1) return;
        const float ideal=w.mode==Mode::Naval?23.2f:21.f;
        const float sc = -std::abs(e - ideal) * 7.f + clear * 4.f -
                          carrierDanger(w, es, c) * 7.f - dist(c, s.p) * 0.46f;
        if (sc > bestScore) { bestScore = sc; best = c; }
    };
    consider(s.p);
    for (int r : {18, 22, 24}) {
        for (int k = 0; k < 16; ++k) {
            const double a = k * 0.39269908169872414;
            consider(Cell{target.p.x + int(std::lround(std::cos(a) * r)),
                          target.p.y + int(std::lround(std::sin(a) * r))});
        }
    }
    Cell nearest = w.map.nearby(target.p, Domain::Water, 24, s.p);
    if (cellReach(w, s.p, nearest, Domain::Water)) consider(nearest);
    return best;
}

void runCarrier(const World& w, Orders& o, const Object& s, const Enemies& es, const Own& own,
                Cell home, Cell forward, bool pushReady) {
    if (s.hp<=45 && std::any_of(es.ships.begin(),es.ships.end(),[&](const auto* e){ return dist(s.p,e->p)<=9; })) {
        const auto safe=retreatCell(w,s,es,home,Domain::Water);
        if (safe.valid() && dist(s.p,safe)>1 && moveTo(w,o,s,safe,906,false,85)) return;
    }
    const Object* target = pickCarrierTarget(w, s, es, pushReady);
    if (target) {
        const float e = edist(s.p, target->p);
        const int clear = waterClearance(w, s.p, 2);
        const bool window = e >= 9.f && e <= 24.65f && clear >= 1;
        const int prio = target->type == "DRED" || dist(target->p, w.home) <= 18 ? P_DECISIVE : P_FIRE;
        if (window && issueAttack(w, o, s, *target, prio, prio == P_DECISIVE ? 138 : 190)) return;
        Cell fc = carrierFiringCell(w, s, *target, es);
        if (fc.valid() && dist(fc, s.p) > 2) {
            moveTo(w, o, s, fc, P_MANEUVER, false, 64);
            return;
        }
        if (!fc.valid() && e < 24.f && issueAttack(w,o,s,*target,prio,36)) return;
        if (!window) {
            Cell wp = w.map.explore(s.p, target->p, Domain::Water, (s.p.x + s.p.y) & 7);
            if (cellReach(w, s.p, wp, Domain::Water) && dist(wp, s.p) > 2) {
                moveTo(w, o, s, wp, P_EXPLORE, false, 96);
                return;
            }
        }
        if (window) return;
    }
    if (pushReady) {
        Cell stage = home.valid() && forward.valid() ? between(home, forward, 0.72) : forward;
        Cell c = snapCell(w, stage, Domain::Water, s.p, 8);
        if (!c.valid()) c = forward;
        if (c.valid() && dist(s.p, c) > 6) {
            moveTo(w, o, s, c, P_MANEUVER, false, 80);
            return;
        }
        Cell wp = w.map.explore(s.p,sweepHeading(w,s),Domain::Water,s.track+int(w.frame/1250));
        if (cellReach(w, s.p, wp, Domain::Water) && edist(s.p, wp) > 5) {
            moveTo(w, o, s, wp, P_EXPLORE, false, 96);
        }
        return;
    }
    if (home.valid() && dist(s.p, home) > 8) {
        Cell c = snapCell(w, home, Domain::Water, s.p, 8);
        if (c.valid() && dist(c, s.p) > 3) moveTo(w, o, s, c, P_MANEUVER, false, 80);
    }
    (void)own;
}

void runAEGIS(const World& w, Orders& o, const Object& s, const Enemies& es, const Own& own,
              Cell home) {
    const Object* air = nullptr;
    float best = -1e9f;
    for (const Object* e : es.air) {
        const int d = dist(s.p, e->p);
        float sc = (100 - std::clamp(e->hp, 0, 100)) * 0.7f - d * 5.f;
        if (w.enemyBaseKnown && dist(e->p, w.enemyBase) <= 18) sc += 40.f;
        if (dist(e->p, w.home) <= 18) sc += 80.f;
        if (sc > best) { best = sc; air = e; }
    }
    if (air) {
        const int d = dist(s.p, air->p);
        if ((d<=13 || w.mode!=Mode::Naval) && issueAttack(w, o, s, *air, d <= 12 ? P_DECISIVE : P_FIRE, d <= 12 ? 55 : 112)) return;
        if (d <= 16 && (w.mode!=Mode::Naval || dist(air->p,home)<=9)) {
            Cell c = closestReachableWater(w, air->p, s.p, 6);
            if (c.valid()) moveTo(w, o, s, c, P_FIRE, false, 48);
            return;
        }
    }
    const Object* protect = nullptr;
    for (const Object* x : own.ships) {
        if (!x || x == &s) continue;
        if (x->type == "CARRIER" && (!protect || protect->type != "CARRIER" ||
            (w.mode==Mode::Naval?dist(x->p,s.p)<dist(protect->p,s.p):x->hp<protect->hp)))
            protect = x;
        else if (x->type == "DEST" && (!protect || protect->type != "CARRIER") &&
                 (protect == nullptr || x->hp < protect->hp))
            protect = x;
    }
    if (protect) {
        if (dist(s.p, protect->p) > 5) {
            const auto middle=home.valid()?between(protect->p,home,.08):protect->p;
            Cell c = snapCell(w, middle, Domain::Water, s.p, 5);
            if (c.valid() && dist(c, s.p) > 1) moveTo(w, o, s, c, P_MANEUVER, false, 64);
        }
        return;
    }
    if (home.valid() && dist(s.p, home) > 4) {
        Cell c = snapCell(w, home, Domain::Water, s.p, 5);
        if (c.valid() && dist(c, s.p) > 1) moveTo(w, o, s, c, P_MANEUVER, false, 80);
    }
}

Cell c4Spot(const World& w, const Object& unit, const Object& b) {
    return approachBuilding(w,unit,b);
}

void runAmphibian(const World& w, Orders& o, const Object& s, const Enemies& es, const Own& own,
                  Cell home) {
    const Object* inf = nullptr;
    int infD = 8;
    for (const Object* e : es.infantry) {
        const int d = dist(s.p, e->p);
        if (d < infD) { infD = d; inf = e; }
    }
    if (inf && infD<=5 && issueAttack(w, o, s, *inf, P_FIRE, 54)) return;
    const Object* building = nullptr;
    float best = -1e9f;
    for (const Object* b : es.buildings) {
        if (!isBuilding(*b)) continue;
        const int d = buildingDistance(s.p,*b);
        float sc = buildingValue(b->type) - d * 3.5f - w.threat(b->p, 7) * 91.f;
        if (d <= 3) sc += 180.f;
        if (yardType(b->type) && w.frame<17500) sc+=210.f;
        if (w.frame<9800 && (b->type.ends_with("POWR") || b->type=="NATECH") && !es.ships.empty()) sc+=85.f;
        if (sc > best) { best = sc; building = b; }
    }
    if (building && s.can("plant_c4")) {
        if (buildingDistance(s.p,*building) <= 2 && (yardType(building->type) || w.map.passable(s.p,Domain::Land))) {
            const auto& m=w.memory(s);
            if (m.order=="plant_c4" && dist(m.destination,building->p)<=1 && w.frame-m.issued<165) return;
            if (o.target(s, "plant_c4", *building, P_DECISIVE, 164)) return;
        }
        const Cell approach=c4Spot(w,s,*building);
        if (cellReach(w, s.p, approach, Domain::Amphibious)) {
            if (moveTo(w, o, s, approach, P_MANEUVER, false, 64)) return;
        }
    }
    if (s.hp <= 30 && nearEnemy(es, s.p, 7)) {
        Cell r = retreatCell(w, s, es, home, Domain::Amphibious);
        if (r.valid() && dist(r, s.p) > 1) {
            moveTo(w, o, s, r, P_EMERGENCY, false, 48);
            return;
        }
    }
    Cell goal = exploreGoal(w);
    if (w.enemyBaseKnown && w.enemyBase.valid()) {
        Cell nearBase = snapCell(w, w.enemyBase, Domain::Amphibious, s.p, 12);
        if (nearBase.valid()) goal = nearBase;
    }
    const auto& mem=w.memory(s);
    if (recentMoveOrder(w,s,540) && w.frame-mem.lastMoved<155 && dist(s.p,mem.destination)>3) return;
    Cell wp=w.map.probe(s.p,goal,Domain::Amphibious,mem.destination,s.track+(w.frame/790)*19);
    if (wp.valid()) { moveTo(w,o,s,wp,P_EXPLORE,false,194); return; }
    wp = w.map.explore(s.p, goal, Domain::Amphibious, s.track);
    if (cellReach(w, s.p, wp, Domain::Amphibious) && dist(wp, s.p) > 2)
        moveTo(w, o, s, wp, P_EXPLORE, false, 80);
    (void)own;
}

void runLCRF(const World& w, Orders& o, const Object& s, const Enemies& es, Cell home) {
    if (s.occupants > 0) {
        bool close = false;
        if (w.enemyBaseKnown && w.enemyBase.valid() && dist(s.p, w.enemyBase) <= 16) close = true;
        for (const Object* e : es.buildings)
            if (dist(s.p, e->p) <= 14) { close = true; break; }
        if (close && hasActorAction(w, s, "unload")) {
            const auto [first, last] = w.actorActions.equal_range(s.id);
            for (auto it = first; it != last; ++it)
                if (it->second->kind == "unload" && o.candidate(*it->second, P_FIRE, 0, 32)) return;
        }
        Cell goal;
        if (enemyGoal(w, goal)) {
            Cell c = closestReachableWater(w, goal, s.p, 10);
            if (c.valid() && dist(c, s.p) > 2) {
                moveTo(w, o, s, c, P_MANEUVER, false, 64);
                return;
            }
        }
    }
    if (home.valid() && dist(s.p, home) > 6) {
        Cell c = snapCell(w, home, Domain::Water, s.p, 6);
        if (c.valid() && dist(c, s.p) > 1) moveTo(w, o, s, c, P_MANEUVER, false, 80);
    }
}

bool carryEngineer(const World& w, Orders& o, const Object& ship, Cell harbor) {
    if ((w.mode!=Mode::Wealth && w.mode!=Mode::Naval) || !harbor.valid()) return false;
    int engineers=0;
    const Object* passenger=nullptr;
    for (const auto& u : w.units) if (isEngineer(u.type)) {
        ++engineers;
        if (w.map.connected(w.home,u.p,Domain::Land) && u.hp>=45 &&
            (!passenger || dist(u.p,harbor)<dist(passenger->p,harbor))) passenger=&u;
    }
    const auto [first,last]=w.actorActions.equal_range(ship.id);
    const Action* unload=nullptr;
    for (auto i=first;i!=last;++i) if (i->second->kind=="unload") { unload=i->second; break; }
    const bool loaded=ship.occupants>0 || unload ||
        (w.frame-w.state.boardedAt<1450 && engineers<w.state.engineersAtBoard && w.state.boardedAt>w.state.unloadedAt);

    const Object* well=nullptr;
    Cell landing;
    float best=-1e9f;
    for (const auto& n : w.neutrals) {
        if (n.type!="CAOILD" || w.map.connected(w.home,n.p,Domain::Land) || w.threat(n.p,8)>1.5f) continue;
        const auto sea=w.map.nearby(n.p,Domain::Water,10,harbor);
        if (!sea.valid()) continue;
        const auto shore=w.map.nearby(sea,Domain::Land,5,n.p);
        if (!shore.valid() || dist(shore,n.p)>12 || w.threat(shore,7)>1.2f) continue;
        const float score=-.56f*dist(n.p,harbor)-.85f*dist(shore,n.p)-2.7f*w.threat(sea,8,Domain::Water)
            +(n.p==w.state.ferryObjective ? 22.f : 0.f);
        if (score>best) { best=score; well=&n; landing=shore; }
    }
    if (well) w.state.ferryObjective=well->p;

    if (loaded && well) {
        if (unload && dist(ship.p,landing)<=4 && w.map.connected(ship.p,landing,Domain::Land)) {
            if (o.candidate(*unload,858,0,105)) w.state.unloadedAt=w.frame;
            return true;
        }
        const auto& m=w.memory(ship);
        if (!(recentMoveOrder(w,ship,350) && dist(m.destination,landing)<=1 && w.frame-m.lastMoved<112))
            moveTo(w,o,ship,landing,753,false,136);
        return true;
    }
    if (!well) return false;
    if (w.frame-w.state.unloadedAt<200) return true;

    if (passenger) {
        const auto [a,z]=w.actorActions.equal_range(passenger->id);
        for (auto i=a;i!=z;++i) if (i->second->kind=="board" && i->second->target==ship.id) {
            const auto& m=w.memory(*passenger);
            if (m.order=="board" && w.frame-m.issued<220) return true;
            if (o.candidate(*i->second,842,0,125)) {
                w.state.boardedAt=w.frame;
                w.state.engineersAtBoard=engineers;
                return true;
            }
        }
    }
    if (w.frame-w.state.boardedAt<180 && w.state.boardedAt>w.state.unloadedAt) return true;
    const auto dock=w.map.nearby(harbor,Domain::Land,9,w.home);
    if (!dock.valid()) return false;
    if (dist(ship.p,dock)>2) moveTo(w,o,ship,dock,707,false,138);
    if (passenger && dist(passenger->p,dock)>2 && !recentMoveOrder(w,*passenger,192)) {
        const auto rendezvous=w.map.nearby(dock,Domain::Land,2,passenger->p);
        moveTo(w,o,*passenger,rendezvous,714,false,132);
    }
    return true;
}

} // namespace

void fleet(const World& w, Orders& o) {
    Own own = collectOwn(w);
    if (own.ships.empty() && own.lcrfs.empty() && own.amphs.empty()) return;
    Enemies es = collectEnemies(w);
    const Cell home = homeWater(w, own.ships);
    const Cell forward = forwardWater(w, home, own.ships);
    int surfaceAttackers = 0;
    for (const Object* s : own.ships)
        if (s && !oneOf(s->type, "AEGIS")) ++surfaceAttackers;
    Cell assembly;
    bool pushReady=surfaceAttackers>=2;
    if (surfaceAttackers>0 && forward.valid() && home.valid()) {
        const float length=edist(home,forward);
        const Cell center=between(home,forward,std::min(.58,25.0/std::max(1.f,length)));
        assembly=w.map.nearby(center,Domain::Water,11,home);
        if (!assembly.valid() || w.navalThreat>2.8f) assembly=home;
        int gathered=0, together=0, carriers=0;
        for (const auto* s : own.ships) if (s && s->type!="AEGIS") {
            gathered+=dist(s->p,assembly)<=10;
            together+=dist(s->p,forward)<=17;
            carriers+=s->type=="CARRIER";
        }
        const int need=carriers?2:std::clamp(2+int(es.ships.size())/3,2,w.mode==Mode::Wealth?3:4);
        if (gathered>=need || together>=need || (carriers && es.ships.empty()) || w.frame>=85000)
            w.state.navalPushUntil=w.frame+1490;
        pushReady=w.frame<w.state.navalPushUntil;
    } else if (w.frame>11400 && surfaceAttackers>=1) pushReady=true;
    const std::size_t limit=std::min<std::size_t>(78,own.ships.size());
    const std::size_t start=limit<own.ships.size()?static_cast<std::size_t>(w.tick)*59u%own.ships.size():0;
    for (std::size_t i=0;i<limit;++i) {
        const Object* s=own.ships[(i+start)%own.ships.size()];
        if (!s) continue;
        if (s->type == "CARRIER") runCarrier(w, o, *s, es, own, home, forward, pushReady);
        else if (s->type == "AEGIS") runAEGIS(w, o, *s, es, own, home);
        else if (s->type == "DLPH") runDEST(w, o, *s, es, own, home, forward, assembly, pushReady, true);
        else runDEST(w, o, *s, es, own, home, forward, assembly, pushReady, false);
    }
    for (const Object* s : own.lcrfs)
        if (s && !wealthFerry(w,o,*s,home) && !carryEngineer(w,o,*s,home)) runLCRF(w, o, *s, es, home);
    if (w.mode == Mode::Naval)
        for (const Object* s : own.amphs) if (s) runAmphibian(w, o, *s, es, own, home);
}

} // namespace citadel
