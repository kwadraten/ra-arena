#include "bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

namespace citadel {
namespace {

bool endsWith(Text s, Text suffix) {
    return s.size() >= suffix.size() &&
           s.compare(s.size() - suffix.size(), suffix.size(), suffix) == 0;
}
bool hasSub(Text s, Text part) { return s.find(part) != Text::npos; }

bool typeIsRefinery(Text t) { return endsWith(t, "REFN"); }
bool typeIsPower(Text t) { return endsWith(t, "POWR"); }
bool typeIsBarracks(Text t) {
    return endsWith(t, "PILE") || endsWith(t, "HAND") || t == "YABRCK";
}
bool typeIsFactory(Text t) { return endsWith(t, "WEAP"); }
bool typeIsRadar(Text t) {
    return endsWith(t, "AIRC") || endsWith(t, "ADR") || t == "NAPSIS";
}
bool typeIsLab(Text t) { return endsWith(t, "TECH"); }
bool typeIsNavalYard(Text t) { return endsWith(t, "YARD"); }
bool typeIsConyard(Text t) { return endsWith(t, "CNST"); }
bool typeIsCannon(Text t) { return t == "GTGCAN" || endsWith(t, "GCAN"); }
bool typeIsAA(Text t) {
    return t == "NASAM" || t == "NAFLAK" || endsWith(t, "SAM") || endsWith(t, "FLAK");
}
bool typeIsPillbox(Text t) {
    return hasSub(t, "PILL") || hasSub(t, "LASR") || hasSub(t, "TESLA");
}
bool typeIsOilWell(Text t) { return hasSub(t, "OIL"); }
bool typeIsSuper(Text t) { return hasSub(t, "CSPH") || hasSub(t, "WEAT"); }

Cell incomingGround(const World& w) {
    double x=0,y=0,weight=0;
    for (const auto& e : w.enemies) {
        if (isAir(e) || isShip(e) || isBuilding(e) || !e.p.valid() || !isCombat(e)) continue;
        const int d=dist(e.p,w.home);
        if (d>25) continue;
        const float k=(e.category=="infantry"?1.2f:.7f)/(1.f+.09f*d);
        x+=k*e.p.x; y+=k*e.p.y; weight+=k;
    }
    if (weight>0) return {int(std::lround(x/weight)),int(std::lround(y/weight))};
    if (w.enemyBaseKnown) return w.enemyBase;
    if (w.mode==Mode::Meat && w.home.valid() && w.rally.valid()) {
        // Orient to the center of the nearer fightable lane on the same
        // side of the river until the opening scouts reveal actual troops.
        const Cell c{w.rally.x-8,w.rally.y+13};
        const Cell d{w.rally.x+9,w.rally.y-13};
        return dist(w.home,c)<dist(w.home,d) ? c : d;
    }
    if (w.mode==Mode::Battle && w.home.valid() && !w.map.ore.empty()) {
        // An exposed mining approach is an early defensive reference until
        // opposing units are sighted. Use the nearest dense resource strip.
        std::vector<Cell> patch;
        int radius=24;
        for (const auto p : w.map.ore) if (dist(w.home,p)<radius && w.map.connected(w.home,p,Domain::Land)) radius=dist(w.home,p);
        for (const auto p : w.map.ore) if (dist(w.home,p)<=radius+4 && w.map.connected(w.home,p,Domain::Land)) patch.push_back(p);
        if (patch.size()>=7) {
            int px=0,py=0;
            for (const auto p : patch) { px+=p.x; py+=p.y; }
            const Cell center{px/int(patch.size()),py/int(patch.size())};
            if (dist(center,w.home)>=3) return center;
        }
    }
    return w.rally;
}

int popcount8(unsigned v) {
    int n = 0;
    while (v) { n += int(v & 1u); v >>= 1u; }
    return n;
}

const Object* findObj(const World& w, Text id) {
    if (id.empty()) return nullptr;
    if (const Object* p = w.object(id)) return p;
    auto scan = [&](const std::vector<Object>& v) -> const Object* {
        for (const Object& o : v)
            if (o.id == id) return &o;
        return nullptr;
    };
    if (auto* p = scan(w.units)) return p;
    if (auto* p = scan(w.buildings)) return p;
    if (auto* p = scan(w.enemies)) return p;
    if (auto* p = scan(w.neutrals)) return p;
    return nullptr;
}

bool containsId(const std::vector<Object>& v, Text id) {
    for (const Object& o : v)
        if (o.id == id) return true;
    return false;
}

int buildingImportance(Text t, const World* w = nullptr) {
    if (typeIsConyard(t)) return 10;
    if (typeIsCannon(t)) return 9;
    if (typeIsRefinery(t)) return 9;
    if (typeIsFactory(t)) return 9;
    if (typeIsNavalYard(t)) return 9;
    if (typeIsLab(t)) return 8;
    if (typeIsRadar(t)) return 8;
    if (typeIsSuper(t)) return 8;
    if (typeIsPower(t)) {
        int margin = w ? (w->powerOutput - w->powerDrain) : 60;
        return margin < 60 ? 9 : 7;
    }
    if (typeIsBarracks(t)) return 6;
    if (typeIsAA(t) || typeIsPillbox(t)) return 5;
    return 5;
}

Cell homeCell(const World& w) {
    if (w.home.valid()) return w.home;
    if (w.state.home.valid()) return w.state.home;
    for (const Object& b : w.buildings)
        if (typeIsConyard(b.type) && b.p.valid()) return b.p;
    for (const Object& b : w.buildings)
        if (b.p.valid()) return b.p;
    for (const Object& u : w.units)
        if (u.p.valid()) return u.p;
    return {-1, -1};
}

int distHome(const World& w, Cell p) {
    Cell h = homeCell(w);
    if (!h.valid() || !p.valid()) return -1;
    return dist(h, p);
}

float homeFit(int d, int ideal) {
    if (d < 0 || d > 60) return 0.0f;
    return std::clamp(12.0f - std::abs(d - ideal) * 0.9f, -10.0f, 12.0f);
}

struct Zone {
    int enemies = 0;
    int friends = 0;
    float enemyW = 0.0f;
    float friendW = 0.0f;
};

Zone zoneAt(const World& w, Cell p, int rad, const Object* ignore = nullptr) {
    Zone z;
    if (!p.valid()) return z;
    for (const Object& e : w.enemies) {
        if (&e == ignore || !e.p.valid()) continue;
        int d = dist(e.p, p);
        if (d > rad) continue;
        float base = (isCombat(e) || isBuilding(e)) ? 1.0f : 0.4f;
        float wgt = base * (1.0f + 0.5f * float(rad - d) / float(std::max(1, rad)));
        z.enemies++;
        z.enemyW += wgt;
    }
    for (const Object& u : w.units) {
        if (!u.p.valid() || !isCombat(u)) continue;
        int d = dist(u.p, p);
        if (d > rad) continue;
        int hp = std::clamp(u.hp, 0, 100);
        float wgt = 1.2f * (0.5f + 0.5f * float(hp) / 100.0f) *
                    (1.0f + 0.4f * float(rad - d) / float(std::max(1, rad)));
        z.friends++;
        z.friendW += wgt;
    }
    for (const Object& b : w.buildings) {
        if (!b.p.valid()) continue;
        if (dist(b.p, p) > rad) continue;
        if (typeIsCannon(b.type) || typeIsAA(b.type) || typeIsPillbox(b.type))
            z.friendW += 0.8f;
    }
    return z;
}

float exitOpenScore(const World& w, Cell p, Cell target) {
    Cell t = target;
    Cell home = homeCell(w);
    if (!t.valid() || dist(p, t) < 2) {
        if (home.valid() && p != home) {
            int dx = p.x - home.x, dy = p.y - home.y;
            double len = std::hypot(double(dx), double(dy));
            if (len > 0.5) t = Cell{p.x + int(std::lround(dx / len * 5.0)),
                                    p.y + int(std::lround(dy / len * 5.0))};
        } else if (w.rally.valid() && dist(p, w.rally) >= 2) {
            t = w.rally;
        }
    }
    if (!t.valid() || dist(p, t) < 1) return 0.0f;
    double dx = double(t.x - p.x), dy = double(t.y - p.y);
    double len = std::hypot(dx, dy);
    if (len < 0.5) return 0.0f;
    float s = 0.0f;
    for (int step = 2; step <= 6; ++step) {
        Cell q{p.x + int(std::lround(dx / len * step)),
               p.y + int(std::lround(dy / len * step))};
        if (q.valid() && w.map.passable(q, Domain::Land)) s += 2.5f;
        else s -= 1.0f;
    }
    return std::clamp(s, -5.0f, 15.0f);
}

Cell productionExitTarget(const World& w, Cell from) {
    if (w.rally.valid() && dist(w.rally, from) >= 3) return w.rally;
    if (w.enemyBaseKnown && w.enemyBase.valid() && dist(w.enemyBase, from) >= 3)
        return w.enemyBase;
    if (w.state.enemyContact.valid() && w.frame - w.state.contactSeen < 2000 &&
        dist(w.state.enemyContact, from) >= 3)
        return w.state.enemyContact;
    Cell h = homeCell(w);
    if (h.valid() && from.valid()) {
        int dx = from.x - h.x, dy = from.y - h.y;
        double len = std::hypot(double(dx), double(dy));
        if (len > 0.5) {
            Cell q{from.x + int(std::lround(dx / len * 5.0)),
                   from.y + int(std::lround(dy / len * 5.0))};
            if (q.valid()) return q;
        }
    }
    return {-1, -1};
}

Cell threatReference(const World& w) {
    Cell h = homeCell(w);
    if (w.enemyBaseKnown && w.enemyBase.valid()) return w.enemyBase;
    if (w.state.enemyContact.valid() && w.frame - w.state.contactSeen < 2400)
        return w.state.enemyContact;
    if (!w.enemies.empty()) {
        long sx = 0, sy = 0;
        int n = 0;
        for (const Object& e : w.enemies)
            if (e.p.valid()) { sx += e.p.x; sy += e.p.y; ++n; }
        if (n > 0) return Cell{int(sx / n), int(sy / n)};
    }
    if (w.rally.valid() && h.valid() && dist(w.rally, h) >= 3) return w.rally;
    return {-1, -1};
}

float behindBaseBonus(const World& w, Cell p, float maxBonus) {
    Cell h = homeCell(w);
    Cell t = threatReference(w);
    if (!h.valid() || !t.valid() || p == h) return 0.0f;
    double vx = double(p.x - h.x), vy = double(p.y - h.y);
    double tx = double(t.x - h.x), ty = double(t.y - h.y);
    double denom = std::hypot(vx, vy) * std::hypot(tx, ty);
    if (denom < 1e-3) return 0.0f;
    double dot = (vx * tx + vy * ty) / denom;
    return maxBonus * float(std::clamp(-dot, 0.0, 1.0));
}

int countOpen(const Map& m, Cell c, int rad, Domain d = Domain::Land) {
    if (!c.valid()) return 0;
    int n = 0;
    for (int dy = -rad; dy <= rad; ++dy) {
        for (int dx = -rad; dx <= rad; ++dx) {
            if (dx == 0 && dy == 0) continue;
            if (std::max(std::abs(dx), std::abs(dy)) > rad) continue;
            Cell q{c.x + dx, c.y + dy};
            if (q.valid() && m.passable(q, d)) ++n;
        }
    }
    return n;
}

void oreStats(const Map& m, Cell c, int& nearest, int& density) {
    nearest = 999;
    density = 0;
    auto add = [&](Cell o) {
        if (!o.valid()) return;
        int d = dist(c, o);
        if (d < nearest) nearest = d;
        if (d <= 8) ++density;
    };
    for (Cell o : m.ore) add(o);
    for (Cell o : m.gems) add(o);
}

Cell nearestOreCell(const Map& m, Cell c) {
    Cell best{-1, -1};
    int bd = 1 << 29;
    auto add = [&](Cell o) {
        if (!o.valid()) return;
        int d = dist(c, o);
        if (d < bd) { bd = d; best = o; }
    };
    for (Cell o : m.ore) add(o);
    for (Cell o : m.gems) add(o);
    return best;
}

Cell nearestWaterCell(const Map& m, Cell c, int rad) {
    Cell best{-1, -1};
    int bd = 1 << 29;
    if (!c.valid()) return best;
    for (int dy = -rad; dy <= rad; ++dy) {
        for (int dx = -rad; dx <= rad; ++dx) {
            if (dx == 0 && dy == 0) continue;
            if (std::max(std::abs(dx), std::abs(dy)) > rad) continue;
            Cell q{c.x + dx, c.y + dy};
            if (!q.valid() || !m.passable(q, Domain::Water)) continue;
            int d = dist(c, q);
            if (d < bd) { bd = d; best = q; }
        }
    }
    return best;
}

Cell foundation(Text type) {
    if (typeIsConyard(type) || typeIsNavalYard(type)) return {4,4};
    if (typeIsRefinery(type) || typeIsFactory(type)) return {4,3};
    if (typeIsBarracks(type) || typeIsRadar(type)) return {3,2};
    if (typeIsPower(type)) return {2,2};
    return {2,2};
}

int footprintGap(Cell a, Cell sa, Cell b, Cell sb) {
    return std::max({0,b.x-(a.x+sa.x),a.x-(b.x+sb.x),b.y-(a.y+sa.y),a.y-(b.y+sb.y)});
}

bool baseNormal(Text t) {
    return typeIsConyard(t) || typeIsRefinery(t) || typeIsFactory(t) ||
           typeIsBarracks(t) || typeIsRadar(t) || typeIsPower(t) || typeIsLab(t);
}

void surveyPort(const World& w) {
    const auto h=homeCell(w);
    if (!h.valid()) return;
    w.state.portSurveyFrame=w.frame;
    Cell water;
    int bestGap=1024;
    float best=-1e9f;
    for (int dy=-30;dy<=30;++dy) for (int dx=-30;dx<=30;++dx) {
        const Cell c{h.x+dx,h.y+dy};
        if (!w.map.passable(c,Domain::Water) || !w.map.visible(c)) continue;
        bool legal=true;
        for (int sy=0;sy<4;++sy) for (int sx=0;sx<4;++sx)
            legal&=w.map.passable({c.x+sx,c.y+sy},Domain::Water);
        if (!legal) continue;
        int gap=99;
        for (const auto& b : w.buildings) if (baseNormal(b.type))
            gap=std::min(gap,footprintGap(c,{4,4},b.p,foundation(b.type)));
        if (gap>20) continue;
        int open=0;
        for (int i=-1;i<=4;++i) {
            open+=w.map.passable({c.x+i,c.y-1},Domain::Water)+w.map.passable({c.x+i,c.y+4},Domain::Water);
            open+=w.map.passable({c.x-1,c.y+i},Domain::Water)+w.map.passable({c.x+4,c.y+i},Domain::Water);
        }
        const float score=(gap<=12?180:0)-gap*5.7f+open*.83f-dist(h,c)*.32f-2.7f*w.threat(c,9,Domain::Water);
        if (score>best) { best=score; water=c; bestGap=gap; }
    }
    if (!water.valid()) return;
    w.state.portWater=water;
    w.state.portGap=bestGap;
    if (bestGap<=12 || (w.state.portFailures<1 && w.frame<3400)) return;
    const Cell approach=w.map.nearby(water,Domain::Land,10,h);
    if (!approach.valid()) return;
    float site=-1e9f;
    for (int dy=-6;dy<=6;++dy) for (int dx=-6;dx<=6;++dx) {
        const Cell q{approach.x+dx,approach.y+dy};
        if (!w.map.passable(q,Domain::Land) || w.map.blocked(q) || !w.map.connected(h,q,Domain::Land)) continue;
        if (dist(h,q)<4 || dist(water,q)>13) continue;
        if (std::any_of(w.buildings.begin(),w.buildings.end(),[&](const auto& b){return dist(q,b.p)<3;})) continue;
        int clear=0;
        for (int yy=-1;yy<=2;++yy) for (int xx=-1;xx<=2;++xx) {
            const Cell p{q.x+xx,q.y+yy};
            clear+=w.map.passable(p,Domain::Land) && !w.map.blocked(p) && w.map.kind(p)!=5;
        }
        const float score=2.f*clear-dist(water,q)*1.6f-.15f*dist(h,q)-4.f*w.threat(q,8);
        if (score>site) { site=score; w.state.portApproach=q; }
    }
}

float exitBlockPenalty(const World& w, Cell c) {
    if (!c.valid()) return 0.0f;
    Cell home = homeCell(w);
    float pen = 0.0f;
    for (const Object& b : w.buildings) {
        if (!b.p.valid() || dist(b.p, c) > 10) continue;
        Cell t{-1, -1};
        float wt = 0.0f;
        if (typeIsFactory(b.type) || typeIsBarracks(b.type)) {
            t = productionExitTarget(w, b.p);
            wt = 1.0f;
        } else if (typeIsRefinery(b.type)) {
            t = nearestOreCell(w.map, b.p);
            if (!t.valid()) t = productionExitTarget(w, b.p);
            wt = 0.8f;
        } else if (typeIsNavalYard(b.type)) {
            t = nearestWaterCell(w.map, b.p, 5);
            wt = 1.0f;
        } else {
            continue;
        }
        if (!t.valid() || t == b.p) continue;
        (void)home;
        double dx = double(t.x - b.p.x), dy = double(t.y - b.p.y);
        double len = std::hypot(dx, dy);
        if (len < 0.5) continue;
        for (double s = 1.5; s <= 5.0; s += 1.0) {
            double fx = b.p.x + dx / len * s;
            double fy = b.p.y + dy / len * s;
            double dd = std::hypot(double(c.x) - fx, double(c.y) - fy);
            if (dd <= 2.5) {
                pen += wt * float(6.0 - 2.0 * dd);
                break;
            }
        }
    }
    return pen;
}

float crowdingPenalty(const World& w, Cell c, bool defense) {
    float pen = 0.0f;
    for (const Object& b : w.buildings) {
        int d = dist(c, b.p);
        if (d <= 1) pen += defense ? 2.5f : 6.0f;
        else if (d <= 2) pen += defense ? 1.2f : 3.0f;
        else if (d <= 3) pen += defense ? 0.4f : 1.0f;
    }
    return pen;
}

struct WaterInfo {
    int adj = 0;
    int local = 0;
    int far = 0;
    int dirs = 0;
    Cell sample{-1, -1};
    int comp = -1;
    bool connectedSea = false;
};

WaterInfo waterInfo(const World& w, Cell c) {
    WaterInfo wi;
    if (!c.valid()) return wi;
    const Map& m = w.map;
    unsigned mask = 0;
    for (int dy = -4; dy <= 4; ++dy) {
        for (int dx = -4; dx <= 4; ++dx) {
            int d = std::max(std::abs(dx), std::abs(dy));
            if (d == 0 || d > 4) continue;
            Cell q{c.x + dx, c.y + dy};
            if (!q.valid() || !m.passable(q, Domain::Water)) continue;
            if (d <= 2) wi.adj++;
            wi.local++;
            if (!wi.sample.valid() || d < dist(c, wi.sample)) wi.sample = q;
            double ang = std::atan2(double(dy), double(dx));
            int sector = int(std::floor((ang + 3.14159265358979) / 6.28318530717958 * 8.0)) & 7;
            mask |= (1u << unsigned(sector));
        }
    }
    wi.dirs = popcount8(mask);
    const int radii[3] = {6, 10, 14};
    for (int r : radii) {
        for (int k = 0; k < 16; ++k) {
            double ang = double(k) * 0.392699081698724;
            Cell q{c.x + int(std::lround(std::cos(ang) * r)),
                   c.y + int(std::lround(std::sin(ang) * r))};
            if (!q.valid() || !m.passable(q, Domain::Water)) continue;
            wi.far++;
            if (wi.sample.valid() && m.connected(wi.sample, q, Domain::Water))
                wi.connectedSea = true;
        }
    }
    if (wi.sample.valid()) {
        wi.comp = m.component(wi.sample, Domain::Water);
        if (w.enemyBaseKnown && w.enemyBase.valid()) {
            Cell ew = nearestWaterCell(m, w.enemyBase, 8);
            if (ew.valid() && m.connected(wi.sample, ew, Domain::Water))
                wi.connectedSea = true;
        }
    }
    return wi;
}

float expansionSiteScore(const World& w, Cell p) {
    int near = 999, dens = 0;
    oreStats(w.map, p, near, dens);
    float sc = 0.0f;
    if (near < 999) {
        if (near <= 6) sc += 10.0f;
        else if (near <= 10) sc += 7.0f;
        else if (near <= 15) sc += 3.0f;
        sc += std::min(dens, 10) * 0.5f;
    } else {
        sc += 4.0f;
    }
    int dh = distHome(w, p);
    if (dh >= 0) {
        if (dh >= 10 && dh <= 28) sc += 6.0f;
        else if (dh >= 6) sc += 2.0f;
        else sc -= 6.0f;
    } else {
        sc += 2.0f;
    }
    sc += std::min(countOpen(w.map, p, 4), 40) * 0.12f;
    sc -= zoneAt(w, p, 10).enemyW * 4.0f;
    Cell h = homeCell(w);
    if (h.valid() && !w.map.connected(p, h, Domain::Land)) sc -= 5.0f;
    return sc;
}

float scorePlacement(const World& w, const Action& act) {
    const Text type = act.type;
    const Cell p = act.p;
    if (!p.valid()) return -1000.0f;
    const Map& m = w.map;
    int dh = distHome(w, p);
    float sc = 30.0f;
    Zone z = zoneAt(w, p, 12);
    const bool secure=closeGroundStart(w) && w.frame<10600;
    const Cell approach=secure?incomingGround(w):Cell{};

    if (typeIsRefinery(type)) {
        int near = 999, dens = 0;
        oreStats(m, p, near, dens);
        sc = 30.0f;
        if (near < 999) {
            if (near <= 4) sc += 20.0f;
            else if (near <= 7) sc += 18.0f;
            else if (near <= 10) sc += 13.0f;
            else if (near <= 14) sc += 6.0f;
            else if (near <= 18) sc -= 2.0f;
            else sc -= 8.0f;
            sc += std::min(dens, 14) * 1.2f;
        }
        int gemDist=25;
        for (const auto gem : m.gems) if (m.connected(p,gem,Domain::Land)) gemDist=std::min(gemDist,dist(p,gem));
        if (gemDist<12) sc+=(12-gemDist)*1.15f;
        if (secure && approach.valid() && w.home.valid()) {
            const int advance=dist(w.home,approach)-dist(p,approach);
            sc-=std::max(0,advance-2)*2.9f;
            for (const auto& b : w.buildings) if (b.type=="GAPILL") {
                const int guard=dist(p,b.p);
                if (guard<=6) sc+=7.0f-.65f*guard;
            }
        }
        if (dh >= 0) {
            sc += homeFit(dh, 8);
            if (dh > 20) sc -= 8.0f;
        }
        sc += std::min(countOpen(m, p, 4), 40) * 0.12f;
        sc -= z.enemyW * 4.5f;
    } else if (typeIsCannon(type)) {
        sc = 25.0f;
        float cov = 0.0f;
        Cell h = homeCell(w);
        std::vector<std::pair<Cell, float>> refs;
        if (w.enemyBaseKnown && w.enemyBase.valid()) refs.push_back({w.enemyBase, 1.0f});
        if (w.state.enemyContact.valid() && w.frame - w.state.contactSeen < 2400)
            refs.push_back({w.state.enemyContact, 1.2f});
        int ec = 0;
        for (const Object& e : w.enemies) {
            if (e.p.valid() && ec < 8) { refs.push_back({e.p, 0.7f}); ++ec; }
        }
        if (w.rally.valid()) refs.push_back({w.rally, 0.4f});
        for (const auto& [r, wt] : refs) {
            int d = dist(p, r);
            if (d >= 3 && d <= 15) cov += 5.0f * wt;
            if (h.valid() && dist(r, h) >= 4) {
                const float fr[6] = {0.15f, 0.3f, 0.45f, 0.6f, 0.75f, 0.9f};
                for (float f : fr) {
                    Cell q = between(r, h, f);
                    if (!q.valid()) continue;
                    int dq = dist(p, q);
                    if (dq >= 3 && dq <= 15 && m.passable(q, Domain::Land))
                        cov += 1.7f * wt;
                }
            }
        }
        const int radii[4] = {4, 7, 10, 13};
        for (int k = 0; k < 16; ++k) {
            double ang = double(k) * 0.392699081698724;
            for (int r : radii) {
                Cell q{p.x + int(std::lround(std::cos(ang) * r)),
                       p.y + int(std::lround(std::sin(ang) * r))};
                if (!q.valid() || !m.passable(q, Domain::Land)) continue;
                float v = 0.45f;
                if (h.valid() && dist(q, h) > dist(p, h) + 1) v += 0.35f;
                cov += v;
            }
        }
        cov = std::min(cov, 50.0f);
        sc += cov * 0.75f;
        if (dh >= 0) sc += homeFit(dh, 9);
        sc -= z.enemyW * 4.0f;
    } else if (typeIsNavalYard(type)) {
        WaterInfo wi = waterInfo(w, p);
        sc = 30.0f;
        sc += std::min(wi.adj, 10) * 1.2f;
        sc += std::min(wi.local, 30) * 0.45f;
        sc += std::min(wi.far, 24) * 0.35f;
        sc += std::min(wi.dirs, 5) * 1.5f;
        if (wi.connectedSea) sc += 10.0f;
        else if (wi.local >= 10) sc += 3.0f;
        else if (wi.adj == 0) sc -= 4.0f;
        if (wi.comp >= 0) sc += 1.5f;
        if (dh >= 0) sc += homeFit(dh, 10);
        sc -= z.enemyW * 5.0f;
        if (w.mode==Mode::Naval && w.frame>7300) {
            for (const auto& ship : w.enemies) {
                const int range=ship.type=="DRED" ? 26 : ship.type=="BSUB" ? 21 : ship.type=="CARRIER" ? 25 : 0;
                if (range==0) continue;
                const float d=std::sqrt(float(d2(p,ship.p)));
                if (d<=range) sc-=std::min(14.f,5.0f+(range-d)*.6f);
            }
        }
        int near = 999, dens = 0;
        oreStats(m, p, near, dens);
        if (near <= 3) sc -= 8.0f;
    } else if (typeIsPower(type)) {
        sc = 32.0f;
        if (dh >= 0) sc += homeFit(dh, 7);
        sc += std::min(countOpen(m, p, 3), 30) * 0.08f;
        sc -= z.enemyW * 8.0f;
        for (const Object& b : w.buildings) {
            if (!typeIsPower(b.type)) continue;
            int d = dist(p, b.p);
            if (d <= 5) sc -= (6.0f - float(d)) * 3.5f;
        }
        sc += behindBaseBonus(w, p, 6.0f);
    } else if (typeIsFactory(type)) {
        sc = 32.0f;
        if (dh >= 0) sc += homeFit(dh, 9);
        sc += std::min(countOpen(m, p, 5), 80) * 0.08f;
        sc += exitOpenScore(w, p, productionExitTarget(w, p));
        sc -= z.enemyW * 4.5f;
        int near = 999, dens = 0;
        oreStats(m, p, near, dens);
        if (near <= 2) sc -= 12.0f;
        else if (near <= 4) sc -= 4.0f;
    } else if (typeIsBarracks(type)) {
        sc = 32.0f;
        if (dh >= 0) sc += homeFit(dh, 7);
        sc += std::min(countOpen(m, p, 4), 50) * 0.06f;
        sc += exitOpenScore(w, p, productionExitTarget(w, p)) * 0.7f;
        sc -= z.enemyW * 4.5f;
        if (secure && approach.valid()) {
            const int advance=dist(w.home,approach)-dist(p,approach);
            sc+=std::clamp(advance,0,5)*2.1f;
            if (dist(p,w.home)>8) sc-=2.4f*(dist(p,w.home)-8);
            for (const auto& n : w.neutrals)
                if (n.capacity>0 && dist(n.p,p)<=10) { sc+=5.f; break; }
        }
    } else if (typeIsRadar(type) || typeIsLab(type)) {
        sc = 34.0f;
        if (dh >= 0) sc += homeFit(dh, 6);
        sc += std::min(countOpen(m, p, 3), 30) * 0.07f;
        sc -= z.enemyW * 7.0f;
        sc += behindBaseBonus(w, p, 5.0f);
    } else if (typeIsAA(type)) {
        sc = 30.0f;
        if (dh >= 0) sc += homeFit(dh, 5);
        sc += std::min(countOpen(m, p, 3), 30) * 0.05f;
        for (const Object& b : w.buildings) {
            int d = dist(p, b.p);
            if (d >= 1 && d <= 8)
                sc += (buildingImportance(b.type, &w) >= 7) ? 0.9f : 0.35f;
        }
        sc = std::min(sc, 46.0f);
        sc -= z.enemyW * 5.0f;
    } else if (typeIsPillbox(type)) {
        sc = 30.0f;
        if (dh >= 0) sc += homeFit(dh, 6);
        sc += std::min(countOpen(m, p, 4), 40) * 0.05f;
        Cell h = homeCell(w);
        std::vector<std::pair<Cell, float>> refs;
        if (w.enemyBaseKnown && w.enemyBase.valid()) refs.push_back({w.enemyBase, 0.5f});
        if (w.state.enemyContact.valid() && w.frame - w.state.contactSeen < 2400)
            refs.push_back({w.state.enemyContact, 0.7f});
        if (w.rally.valid()) refs.push_back({w.rally, 0.6f});
        int ec = 0;
        for (const Object& e : w.enemies) {
            if (e.p.valid() && ec < 6) { refs.push_back({e.p, 1.0f}); ++ec; }
        }
        float cov = 0.0f;
        for (const auto& [r, wt] : refs) {
            int d = dist(p, r);
            if (d >= 1 && d <= 7) cov += (8.0f - float(d)) * 0.8f * wt;
            if (h.valid() && dist(r, h) >= 4) {
                const float fr[5] = {0.2f, 0.4f, 0.6f, 0.8f, 1.0f};
                for (float f : fr) {
                    Cell q = between(r, h, f);
                    if (!q.valid() || !m.passable(q, Domain::Land)) continue;
                    int dq = dist(p, q);
                    if (dq >= 1 && dq <= 7) cov += 0.8f * wt;
                }
            }
        }
        sc += std::min(cov, 24.0f);
        if (!w.has(type)) {
            for (const auto& b : w.buildings) if (typeIsConyard(b.type)) {
                const int d=dist(p,{b.p.x+1,b.p.y+1});
                if (d>=2 && d<=5) sc+=18.f-2.f*d;
                else if (d>6) sc-=4.f;
            }
        }
        for (const auto& b : w.buildings) {
            if (typeIsRefinery(b.type)) {
                const auto ore=nearestOreCell(m,b.p);
                if (ore.valid()) {
                    const int d=dist(p,between(b.p,ore,.50));
                    if (d<=6) sc+=13.f-1.55f*d;
                }
            } else if (b.type==type && dist(p,b.p)<5) {
                sc-=(5-dist(p,b.p))*3.25f;
            }
        }
        for (const auto& e : w.enemies) {
            if (e.category=="infantry" && dist(p,e.p)<=5) sc+=2.5f;
        }
        sc -= z.enemyW * 2.5f;
        if (secure && approach.valid() && h.valid()) {
            const int length=std::max(1,dist(h,approach));
            const Cell intercept=between(h,approach,std::clamp(5.0/length,.17,.75));
            const int d=dist(intercept,p);
            sc+=std::max(0,9-d)*3.f;
            for (const auto& b : w.buildings) if (b.type=="GAPILL") {
                const int pair=dist(p,b.p);
                if (pair>=3 && pair<=6) sc+=7.2f;
                if (pair>9) sc-=4.0f;
            }
            // Under attack an exposed anchor is useful only once the gun can
            // cover the threatened structure. Preserve a supporting line.
            if (w.landThreat>2.0f) sc-=std::max(0,dist(h,p)-9)*2.0f;
        }
    } else {
        sc = 35.0f;
        if (dh >= 0) sc += homeFit(dh, 7);
        sc += std::min(countOpen(m, p, 3), 30) * 0.05f;
        sc -= z.enemyW * 4.5f;
    }

    sc -= exitBlockPenalty(w, p);
    bool defense = act.category == "defense" || typeIsAA(type) || typeIsPillbox(type);
    sc -= crowdingPenalty(w, p, defense);
    if (!defense && baseNormal(type) && w.state.portGap>12 && w.state.portWater.valid() && !w.has("GAYARD")) {
        const int gap=footprintGap(w.state.portWater,{4,4},p,foundation(type));
        const int delta=w.state.portGap-gap;
        sc+=std::max(0,std::min(110,delta*24))+(gap<=12?85.f:0.f);
    }
    if (w.mode==Mode::Wealth && w.frame<2980 && !w.has("GAYARD") && !defense && baseNormal(type)) {
        const Cell h=homeCell(w);
        const Cell towards=w.state.portWater.valid() ? w.state.portWater : w.rally;
        if (h.valid() && towards.valid()) {
            const auto size=foundation(type);
            const Cell anchor{p.x+size.x/2,p.y+size.y/2};
            const int advance=dist(h,towards)-dist(anchor,towards);
            sc+=4.5f*std::clamp(advance,-5,11);
        }
    }
    return sc;
}

float scoreMcvMove(const World& w, const Object& mcv, Cell p, bool hasConyard) {
    if (!p.valid()) return -1e9f;
    if (w.map.blocked(p)) return -1e9f;
    if (w.map.visible(p) && !w.map.passable(p, Domain::Land)) return -1e9f;
    if (w.map.sampled(p) && w.map.kind(p) == 5) return -1e9f;
    if (!w.map.connected(mcv.p, p, Domain::Land)) return -1e9f;
    Zone z = zoneAt(w, p, 10);
    float sc = 0.0f;
    if (!hasConyard) {
        sc = 40.0f - float(dist(mcv.p, p)) * 3.0f;
        if (w.map.passable(p, Domain::Land)) sc += 8.0f;
        if (w.map.sampled(p)) sc += 4.0f;
        if (w.map.visible(p)) sc += 2.0f;
        sc += std::min(countOpen(w.map, p, 3), 30) * 0.6f;
        sc -= z.enemyW * 5.0f;
        if (w.map.kind(p) == 5) sc -= 5.0f;
    } else {
        sc = expansionSiteScore(w, p) * 1.2f - float(dist(mcv.p, p)) * 0.5f;
        sc -= z.enemyW * 3.0f;
    }
    return sc;
}

bool orderInProgressTo(const World& w, Text kind, Cell dest, int maxAge,
                       const Object* exclude = nullptr) {
    for (const Object& u : w.units) {
        if (exclude && u.id == exclude->id) continue;
        const Memory& m = w.memory(u);
        if (Text(m.order) != kind) continue;
        int age = w.frame - m.issued;
        if (age < 0 || age > maxAge) continue;
        if (!dest.valid() || dist(m.destination, dest) <= 2) return true;
    }
    return false;
}

struct PlaceState {
    std::string type;
    std::string category;
    int readySince = -1;
    int attempts = 0;
    int lastTryFrame = -100000;
    bool reported = false;
};

struct BaseMemory {
    int lastFrame = -1;
    std::unordered_map<std::string, PlaceState> place;
};

BaseMemory& baseMemory(const World& w) {
    static BaseMemory mem;
    if (w.tick == 0 || (mem.lastFrame >= 0 && w.frame < mem.lastFrame)) {
        mem.place.clear();
    }
    mem.lastFrame = w.frame;
    return mem;
}

bool productionReadyFor(const World& w, Text category, Text type) {
    for (const Production& pr : w.production) {
        if (pr.state != "ready") continue;
        if (!type.empty() && pr.type != type) continue;
        if (!category.empty() && pr.category != category) continue;
        return true;
    }
    return false;
}

void handleMcv(const World& w, Orders& o, bool hasConyard) {
    if (hasConyard && w.buildings.size()>=3 && w.frame-w.state.escapeAt>3100 &&
        w.rules.options()["mcvRedeploy"].boolean(true)) {
        for (const auto& a : w.actions) {
            if (a.kind!="undeploy") continue;
            const auto* cy=w.object(a.actor);
            if (!cy || cy->type!="GACNST") continue;
            const Object* closest=nullptr;
            int nearby=0;
            for (const auto& e : w.enemies) if (isEngineer(e.type) && buildingDistance(e.p,*cy)<=4) {
                ++nearby;
                if (!closest || buildingDistance(e.p,*cy)<buildingDistance(closest->p,*cy)) closest=&e;
            }
            if (!closest) break;
            bool covered=false;
            for (const auto& u : w.units) if ((u.type=="ADOG" || u.type=="DOG") && dist(u.p,closest->p)<=4) covered=true;
            if (nearby<2 && (covered || buildingDistance(closest->p,*cy)>2)) break;
            Cell escape;
            float best=-1e9f;
            for (int dx=-10;dx<=10;dx+=2) for (int dy=-10;dy<=10;dy+=2) {
                const Cell c{cy->p.x+dx,cy->p.y+dy};
                if (std::max(std::abs(dx),std::abs(dy))<5 || !w.map.connected(cy->p,c,Domain::Land) ||
                    dist(c,closest->p)<9 || !w.map.passable(c,Domain::Land) || w.map.blocked(c)) continue;
                int clear=0;
                for (int i=-1;i<=2;++i) for (int j=-1;j<=2;++j) {
                    const Cell q{c.x+i,c.y+j};
                    if (w.map.passable(q,Domain::Land) && !w.map.blocked(q) && w.map.kind(q)!=5 &&
                        std::none_of(w.buildings.begin(),w.buildings.end(),[&](const auto& b){return buildingDistance(q,b)==0;})) ++clear;
                }
                if (clear<11) continue;
                const float value=1.2f*clear+dist(c,closest->p)*.66f-5.3f*w.threat(c,8)-.36f*dist(c,cy->p);
                if (value>best) { best=value; escape=c; }
            }
            if (escape.valid() && o.candidate(a,1002)) {
                w.state.escapeHome=escape;
                w.state.escapeAt=w.frame;
            }
            break;
        }
    }
    const bool strandedPort=w.state.portGap>12 && w.state.portWater.valid() &&
        ((w.frame>5700 && w.count("GAPOWR")>=3) || w.frame>7600);
    if (hasConyard && !w.state.portMoved && (w.state.portFailures>=2 || strandedPort) && w.state.portApproach.valid() &&
        !w.underAttack && !w.has("GAYARD") && w.buildings.size()>=4 && w.frame>4100 &&
        w.frame-w.state.portRelocateFrame>320 && dist(w.home,w.state.portApproach)>3 &&
        w.threat(w.state.portApproach,12)<1.3f) {
        for (const auto& a : w.actions) {
            const auto* b=w.object(a.actor);
            if (a.kind=="undeploy" && b && b->type=="GACNST" && b->hp>=75 && o.candidate(a,924)) {
                w.state.portRelocateFrame=w.frame;
                break;
            }
        }
    }
    for (const Object& u : w.units) {
        if (!isMcv(u.type) || !u.p.valid()) continue;
        const Action* deployAct = nullptr;
        std::vector<const Action*> moves;
        for (const Action& act : w.actions) {
            if (act.kind == "deploy" && act.actor == u.id) deployAct = &act;
            else if (act.kind == "move" && act.actor == u.id && act.p.valid())
                moves.push_back(&act);
        }
        const Memory& mem = w.memory(u);
        if (!hasConyard && w.frame-w.state.escapeAt<560 && w.state.escapeHome.valid() &&
            dist(u.p,w.state.escapeHome)>2 && w.map.connected(u.p,w.state.escapeHome,Domain::Land)) {
            const auto next=w.map.nearby(w.state.escapeHome,Domain::Land,2,u.p);
            if (next.valid() && next!=u.p) {
                o.march(u,next,986,false,152);
                continue;
            }
        }
        if (!hasConyard && w.frame-w.state.portRelocateFrame<960 && w.state.portApproach.valid()) {
            w.state.portMoved=true;
            if (dist(u.p,w.state.portApproach)>2 && w.frame-w.state.portRelocateFrame<650 &&
                w.map.connected(u.p,w.state.portApproach,Domain::Land) && w.threat(u.p,8)<1.6f) {
                const auto next=w.map.nearby(w.state.portApproach,Domain::Land,3,u.p);
                if (next.valid() && next!=u.p && (mem.lastMoved>=w.frame-160 || w.frame-mem.issued>120)) {
                    o.march(u,next,954,false,156);
                    continue;
                }
            }
        }
        if (mem.order == "deploy" && w.frame - mem.issued < 176) continue;
        int age = w.frame - mem.birth;
        float site = hasConyard ? expansionSiteScore(w, u.p) : 100.0f;
        bool shouldDeploy = false;
        int deployPrio = 890;
        if (deployAct) {
            if (!hasConyard) {
                shouldDeploy = true;
                deployPrio = 990;
            } else if (site >= 13.0f || age > 1500 || moves.empty()) {
                shouldDeploy = true;
                deployPrio = site >= 13.0f ? 930 : 890;
            }
        }
        if (shouldDeploy) {
            o.candidate(*deployAct, deployPrio, 0, 30);
            continue;
        }
        if (!moves.empty()) {
            const Action* best = nullptr;
            float bs = -1e8f;
            for (const Action* act : moves) {
                float s = scoreMcvMove(w, u, act->p, hasConyard);
                if (s > bs) { bs = s; best = act; }
            }
            if (best) {
                int prio = !hasConyard ? 940 : 660;
                o.candidate(*best, prio, 0, 30);
                continue;
            }
        }
        if (deployAct) {
            o.candidate(*deployAct, hasConyard ? 890 : 990, 0, 30);
            continue;
        }
        if (u.can("move") || u.can("march")) {
            Cell best{-1, -1};
            float bs = -1e8f;
            for (int dy = -3; dy <= 3; ++dy) {
                for (int dx = -3; dx <= 3; ++dx) {
                    if (std::max(std::abs(dx), std::abs(dy)) > 3) continue;
                    if (dx == 0 && dy == 0) continue;
                    Cell q{u.p.x + dx, u.p.y + dy};
                    if (!q.valid() || !w.map.passable(q, Domain::Land)) continue;
                    if (w.map.blocked(q)) continue;
                    float s = scoreMcvMove(w, u, q, hasConyard);
                    if (s > bs) { bs = s; best = q; }
                }
            }
            if (best.valid()) {
                int prio = !hasConyard ? 930 : 650;
                if (u.can("move")) o.cell(u, "move", best, prio, 45);
                else o.march(u, best, prio, false, 45);
            }
        }
    }
}

void handlePlacement(const World& w, Orders& o, BaseMemory& bm) {
    for (const Production& pr : w.production) {
        if (pr.state != "ready") continue;
        std::string key = std::string(pr.category) + "|" + std::string(pr.type);
        PlaceState& st = bm.place[key];
        if (st.type.empty()) {
            st.type = std::string(pr.type);
            st.category = std::string(pr.category);
        }
        if (st.readySince < 0) st.readySince = w.frame;
    }

    struct Cand { const Action* act = nullptr; float score = -1e9f; };
    std::unordered_map<std::string, std::vector<Cand>> byCat;
    for (const Action& act : w.actions) {
        if (act.kind != "place") continue;
        if (!act.p.valid()) continue;
        std::string cat = act.category.empty() ? std::string("building")
                                               : std::string(act.category);
        float s = scorePlacement(w, act);
        byCat[cat].push_back(Cand{&act, s});
    }
    for (auto& kv : byCat) {
        auto& list = kv.second;
        std::sort(list.begin(), list.end(),
                  [](const Cand& a, const Cand& b) { return a.score > b.score; });
        std::string key;
        const Action* top = list.front().act;
        std::string catTop = top->category.empty() ? std::string("building")
                                                   : std::string(top->category);
        key = catTop + "|" + std::string(top->type);
        PlaceState& st = bm.place[key];
        if (st.type.empty()) { st.type = std::string(top->type); st.category = catTop; }
        size_t lim = std::min<size_t>(list.size(), 3);
        size_t idx = lim > 0 ? (size_t(st.attempts) % lim) : 0;
        const Cand& chosen = list[idx];
        int prio = 900 + std::clamp(int(std::lround(chosen.score)), 0, 80);
        if (o.candidate(*chosen.act, prio, 0, 0)) {
            st.attempts++;
            st.lastTryFrame = w.frame;
        }
    }

    for (auto& kv : bm.place) {
        PlaceState& st = kv.second;
        if (st.type.empty()) continue;
        if (!productionReadyFor(w, st.category, st.type)) {
            st.readySince = -1;
            st.attempts = 0;
            st.lastTryFrame = -100000;
            st.reported = false;
            continue;
        }
        int duration = st.readySince >= 0 ? (w.frame - st.readySince) : 0;
        bool hasPlace = false;
        for (const Action& act : w.actions) {
            if (act.kind != "place") continue;
            if (act.type != st.type) continue;
            if (!act.category.empty() && act.category != st.category) continue;
            hasPlace = true;
            break;
        }
        bool stuckNoSpot = !hasPlace && duration > 300;
        bool stuckRepeat = duration > 2700 && st.attempts >= 5;
        if (!stuckNoSpot && !stuckRepeat) continue;
        for (const Action& act : w.actions) {
            if (act.kind != "cancel") continue;
            if (act.type != st.type) continue;
            if (!act.category.empty() && act.category != st.category) continue;
            if (o.candidate(act, 875, 0, 90) && st.type=="GAYARD" && !st.reported && !w.has("GAYARD")) {
                st.reported=true;
                ++w.state.portFailures;
                w.state.portFailureFrame=w.frame;
                w.state.portBuildCount=int(w.buildings.size());
                surveyPort(w);
            }
            break;
        }
    }

}

void handleCapture(const World& w, Orders& o) {
    struct Cap { const Action* act = nullptr; const Object* eng = nullptr;
                 const Object* tgt = nullptr; Cell tp{-1, -1}; float score = 0; };
    std::vector<Cap> cands;
    std::vector<Text> usedActors;
    std::vector<Cell> claimed;
    for (const auto& eng : w.units) {
        if (!isEngineer(eng.type)) continue;
        const auto& m = w.memory(eng);
        if (m.order != "capture" || !m.destination.valid()) continue;
        const int age = w.frame-m.issued;
        if (age >= 1450 || (age >= 240 && w.frame-m.lastMoved >= 176)) continue;
        if (std::any_of(w.buildings.begin(),w.buildings.end(),[&](const auto& b){ return b.p==m.destination; })) continue;
        usedActors.push_back(eng.id);
        claimed.push_back(m.destination);
    }
    const auto actorUsed = [&](Text a) { return std::find(usedActors.begin(),usedActors.end(),a)!=usedActors.end(); };
    const auto occupied = [&](Cell p) {
        return std::any_of(claimed.begin(),claimed.end(),[&](Cell q){return dist(p,q)<=1;});
    };
    for (const Action& act : w.actions) {
        if (act.kind != "capture") continue;
        const Object* eng = findObj(w, act.actor);
        if (!eng || !isEngineer(eng->type) || actorUsed(eng->id)) continue;
        if (eng->hp > 0 && eng->hp < 40) continue;
        const Object* tgt = findObj(w, act.target);
        Cell tp = (tgt && tgt->p.valid()) ? tgt->p : act.p;
        if (!tp.valid()) continue;
        bool neutral = containsId(w.neutrals, act.target);
        bool enemy = containsId(w.enemies, act.target);
        if (!neutral && !enemy) {
            if (!tgt || containsId(w.buildings, act.target)) continue;
            neutral = true;
        }
        int d = dist(eng->p, tp);
        if (d > 80) continue;
        if (!w.map.connected(eng->p, tp, Domain::Land)) continue;
        if (w.mode==Mode::Wealth && d>12) {
            const int group=w.map.component(eng->p,Domain::Land);
            if (!group || group!=w.map.component(tp,Domain::Land)) continue;
        }
        Zone zT = zoneAt(w, tp, 8, tgt);
        Zone zE = zoneAt(w, eng->p, 6, tgt);
        Cell mid = between(eng->p, tp, 0.5);
        Zone zM = zoneAt(w, mid, 6, tgt);
        float sc = 0.0f;
        const bool oil=tgt && typeIsOilWell(tgt->type);
        if (neutral) {
            bool pow = tgt && typeIsPower(tgt->type);
            if (oil) sc += (w.mode == Mode::Wealth ? 62.0f : 40.0f);
            else if (pow) {
                int margin = w.powerOutput - w.powerDrain;
                sc += margin < 70 ? 48.0f : 26.0f;
            } else if (tgt) {
                sc += 18.0f + float(buildingImportance(tgt->type, &w)) * 2.0f;
            } else {
                sc += 24.0f;
            }
            if (tgt) sc += (float(std::clamp(tgt->hp, 0, 100)) - 50.0f) * 0.12f;
            if (zT.enemies > 0) {
                if (zT.friendW < zT.enemyW && (!oil || w.threat(tp,7)>(w.mode==Mode::Wealth?.65f:.35f))) continue;
                sc -= zT.enemyW * 6.0f;
            }
            if (zM.enemies > 0) {
                if (zM.friendW < zM.enemyW * 0.8f && (!oil || w.threat(mid,6)>.65f)) continue;
                sc -= zM.enemyW * 4.0f;
            }
            if (zE.enemies > 0) {
                if (zE.friendW < zE.enemyW * 0.8f && (!oil || w.threat(eng->p,6)>.65f)) continue;
                sc -= zE.enemyW * 3.0f;
            }
            if (w.enemyBaseKnown && w.enemyBase.valid() && dist(tp, w.enemyBase) < 12) {
                if (zT.friendW < 1.0f) sc -= 15.0f;
            }
            if (w.mode == Mode::Wealth && oil) {
                sc += 6.0f;
                if (zT.enemies == 0 && zM.enemies == 0) sc += 5.0f;
            }
        } else {
            if (w.threat(tp,7)>std::max(.75f,zT.friendW*.65f)) continue;
            if (w.threat(mid,6)>std::max(.80f,zM.friendW*.55f)) continue;
            if (w.threat(eng->p,6)>std::max(1.05f,zE.friendW)) continue;
            if (eng->hp > 0 && eng->hp < 55) continue;
            int imp = oil && (w.mode==Mode::Wealth || w.mode==Mode::Naval) ? 9 : tgt ? buildingImportance(tgt->type, &w) : 4;
            sc = 14.0f + float(imp) * 3.2f;
            if (oil && w.mode==Mode::Wealth) sc+=35.f;
            if (tgt) sc += float(std::clamp(tgt->hp, 0, 100)) * 0.08f;
            if (w.mode == Mode::Wealth) sc *= 0.8f;
            if (imp <= 5) continue;
        }
        sc -= float(d) * 0.25f;
        if (d > 50) sc -= 10.0f;
        cands.push_back(Cap{&act, eng, tgt, tp, sc});
    }
    std::sort(cands.begin(), cands.end(),
              [](const Cap& a, const Cap& b) { return a.score > b.score; });
    for (const Cap& c : cands) {
        if (actorUsed(c.eng->id) || occupied(c.tp)) continue;
        int prio = std::clamp(650 + int(std::lround(c.score * 1.6f)), 640, 830);
        if (w.mode==Mode::Wealth && c.tgt && typeIsOilWell(c.tgt->type) && dist(c.eng->p,c.tp)<=10) prio=892;
        if (o.candidate(*c.act, prio, 0, 160)) {
            usedActors.push_back(c.eng->id);
            claimed.push_back(c.tp);
        }
    }

    // A visible derrick can be known before a capture offer fits in the local
    // candidate budget. Move towards its safe side, then wait for authorization.
    for (const auto& eng : w.units) {
        if (!isEngineer(eng.type) || actorUsed(eng.id) || eng.hp < 50) continue;
        const Object* well = nullptr;
        int best = 45;
        for (const auto& n : w.neutrals) {
            if (n.type != "CAOILD" || occupied(n.p) || !w.map.connected(eng.p,n.p,Domain::Land)) continue;
            const int d = dist(eng.p,n.p);
            if (d <= 4 || d >= best || w.threat(n.p,8) > .6f ||
                w.threat(between(eng.p,n.p,.5),6) > .7f) continue;
            best = d; well = &n;
        }
        if (!well) continue;
        const auto p = w.map.nearby(between(well->p,eng.p,3.0/best),Domain::Land,3,eng.p);
        if (o.march(eng,p,w.mode==Mode::Wealth?720:615,false,128)) claimed.push_back(well->p);
    }
}

void handleEngineerRepair(const World& w, Orders& o,
                          std::vector<Cell>& suppressedRepair) {
    struct ER { const Action* act = nullptr; const Object* tgt = nullptr;
                Cell p{-1, -1}; float score = 0; };
    std::vector<ER> cands;
    for (const Action& act : w.actions) {
        if (act.kind != "engineer_repair") continue;
        const Object* eng = findObj(w, act.actor);
        const Object* b = findObj(w, act.target);
        if (!eng || !isEngineer(eng->type) || !b) continue;
        if (!containsId(w.buildings, act.target)) continue;
        int hp = std::clamp(b->hp, 0, 100);
        if (hp <= 0 || hp > 60) continue;
        int imp = buildingImportance(b->type, &w);
        bool worth = (imp >= 7 && hp <= 40) || (imp >= 9 && hp <= 55) ||
                     (imp >= 5 && hp <= 25);
        if (!worth) continue;
        if (eng->hp > 0 && eng->hp < 50) continue;
        Zone zT = zoneAt(w, b->p, 8);
        if (zT.enemies > 0 && zT.friendW < zT.enemyW * 0.6f) continue;
        Cell mid = between(eng->p, b->p, 0.5);
        Zone zM = zoneAt(w, mid, 6);
        if (zM.enemies > 0 && zM.friendW < zM.enemyW) continue;
        float sc = 40.0f + float(imp) * 4.0f + float(100 - hp) * 0.6f;
        if (zT.enemies > 0) sc += 14.0f;
        sc -= zoneAt(w, eng->p, 6).enemyW * 6.0f;
        cands.push_back(ER{&act, b, b->p, sc});
    }
    std::sort(cands.begin(), cands.end(),
              [](const ER& a, const ER& b) { return a.score > b.score; });
    std::vector<std::string> usedTargets;
    std::vector<std::string> usedActors;
    for (const ER& c : cands) {
        std::string tid = std::string(c.act->target);
        std::string aid = std::string(c.act->actor);
        if (std::find(usedTargets.begin(), usedTargets.end(), tid) != usedTargets.end())
            continue;
        if (std::find(usedActors.begin(), usedActors.end(), aid) != usedActors.end())
            continue;
        if (orderInProgressTo(w, "engineer_repair", c.p, 300)) continue;
        usedTargets.push_back(tid);
        usedActors.push_back(aid);
        suppressedRepair.push_back(c.p);
        int prio = std::clamp(650 + int(std::lround(c.score * 3.0f)), 680, 935);
        o.candidate(*c.act, prio, 0, 180);
    }
}

void handleRepair(const World& w, Orders& o,
                  const std::vector<Cell>& suppressedRepair) {
    for (const Action& act : w.actions) {
        if (act.kind != "repair") continue;
        const Object* b = findObj(w, act.actor);
        if (!b && !act.target.empty()) b = findObj(w, act.target);
        if (!b) continue;
        Text bid = act.actor.empty() ? act.target : act.actor;
        if (!containsId(w.buildings, bid)) continue;
        int hp = std::clamp(b->hp, 0, 100);
        if (hp >= 100 || hp <= 0) continue;
        int imp = buildingImportance(b->type, &w);
        Zone z = zoneAt(w, b->p, 10);
        bool threatNear = z.enemies > 0;
        if (!threatNear && w.underAttack) {
            Cell h = homeCell(w);
            if (h.valid() && dist(b->p, h) <= 12 && imp >= 8) threatNear = true;
        }
        bool want = false;
        if (threatNear) want = hp <= (imp >= 8 ? 85 : (imp >= 6 ? 75 : 65));
        else want = hp <= (imp >= 8 ? 70 : (imp >= 6 ? 60 : 45));
        if (hp >= 88 && !threatNear) want = false;
        if (hp >= 96) want = false;
        if (!want) continue;
        if (w.credits < 60 || (w.credits < 300 && !(threatNear && imp >= 8 && hp <= 50))) continue;
        if (w.credits < 850 && hp > 61 && b->type!="GACNST" && b->type!="GTGCAN") continue;
        if (!threatNear && w.credits < 300 && hp > 55) continue;
        if (w.mode == Mode::Wealth && !threatNear && w.credits < 500 && hp > 65)
            continue;
        if (hp <= 35 && imp >= 9) {
            bool covered = false;
            for (Cell q : suppressedRepair)
                if (dist(q, b->p) <= 1) { covered = true; break; }
            if (covered) continue;
        }
        float sc = 560.0f + float(imp) * 22.0f + float(100 - hp) * 2.2f;
        if (threatNear) sc += 90.0f;
        if (hp <= 35) sc += 50.0f;
        if (z.friendW > z.enemyW) sc += 5.0f;
        if (imp <= 5 && hp >= 65 && !threatNear) sc -= 100.0f;
        int prio = std::clamp(int(std::lround(sc)), 620, 950);
        o.candidate(act, prio, 0, 180);
    }
}

void handleHarvest(const World& w, Orders& o) {
    for (const Object& h : w.units) {
        if (!isHarvester(h.type) || !h.p.valid()) continue;
        const Memory& mem = w.memory(h);
        if (h.hp<=50 && w.threat(h.p,6)>=1.2f && (h.cargo<13 || h.hp<25) &&
            (mem.order!="move" || w.frame-mem.issued>144)) {
            const Action* escape=nullptr;
            float best=w.threat(h.p,6)*-3.8f;
            const auto [first,last]=w.actorActions.equal_range(h.id);
            for (auto i=first;i!=last;++i) {
                const auto* a=i->second;
                if (a->kind!="move" || !a->p.valid() || !w.map.passable(a->p,Domain::Land) || w.map.blocked(a->p)) continue;
                float score=-3.8f*w.threat(a->p,6)+.36f*(dist(h.p,w.home)-dist(a->p,w.home))-.10f*dist(h.p,a->p);
                if (score>best+1.5f) { best=score; escape=a; }
            }
            if (escape && o.candidate(*escape,888,0,128)) continue;
        }
        bool haveHarvest = Text(mem.order) == "harvest";
        bool moving = (w.frame - mem.lastMoved) < 150;
        bool stuck = haveHarvest && !moving && (w.frame - mem.issued) > 415 && w.frame-mem.lastLoaded>340;
        bool idle = false;
        if (!haveHarvest) {
            if (mem.order.empty() && !moving && w.frame-mem.lastLoaded>220) idle = true;
            else if (Text(mem.order) != "harvest" &&
                     (w.frame - mem.issued) > 180 && (w.frame - mem.lastMoved) > 180)
                idle = true;
        }
        const bool gemBias=haveHarvest==false && w.frame-mem.birth<145 && h.cargo<=1 && !w.map.gems.empty();
        if (!stuck && !idle && !gemBias) continue;
        if (h.cargo>=13 && w.frame-mem.lastLoaded<800) continue;

        Cell refPos{-1, -1};
        int bestNearRef = 1 << 29;
        for (const Object& b : w.buildings) {
            if (!typeIsRefinery(b.type) || !b.p.valid()) continue;
            int d = dist(b.p, h.p);
            if (d < bestNearRef) { bestNearRef = d; refPos = b.p; }
        }

        const Action* best = nullptr;
        Cell bestCell{-1, -1};
        float bs = -1e9f;
        for (const Action& act : w.actions) {
            if (act.kind != "harvest") continue;
            if (act.actor != h.id) continue;
            Cell p = act.p;
            if (!p.valid()) continue;
            if (w.map.blocked(p)) continue;
            if (w.map.visible(p) && !w.map.passable(p, Domain::Land)) continue;
            Zone zp = zoneAt(w, p, 7);
            if (zp.enemies > 0 && zp.friendW < zp.enemyW * 1.2f) continue;
            Cell mid = between(h.p, p, 0.5);
            Zone zm = zoneAt(w, mid, 5);
            if (zm.enemies > 0 && zm.friendW < zm.enemyW) continue;
            Zone zh = zoneAt(w, h.p, 6);
            if (zh.enemies > 3 && zh.friendW < zh.enemyW * 0.5f) continue;

            int near = 999, dens = 0;
            oreStats(w.map, p, near, dens);
            float sc = 30.0f;
            sc -= float(dist(h.p, p)) * 0.4f;
            if (refPos.valid()) sc -= float(dist(refPos, p)) * 0.35f;
            if (w.map.kind(p) == 5) sc += 6.0f;
            if (w.map.isGem(p)) sc+=13.0f;
            if (near <= 1) sc += 5.0f;
            else if (near <= 5) sc += 2.0f;
            sc += std::min(dens, 8) * 0.4f;
            sc -= zp.enemyW * 6.0f;
            if (zp.enemies == 0 && zm.enemies == 0) sc += 8.0f;
            if (stuck && mem.destination.valid() && dist(mem.destination, p) <= 1)
                sc -= 12.0f;
            if (sc > bs) { bs = sc; best = &act; bestCell = p; }
        }
        if (!best) continue;
        int prio = std::clamp(690 + int(std::lround(bs * 0.8f)), 680, 790);
        if (w.credits < 300) prio = std::max(prio, 780);
        o.candidate(*best, prio, 0, 60);
        (void)bestCell;
    }
}

void recoverMining(const World& w,Orders& o) {
    if (w.mode==Mode::Wealth || w.frame<5900 || w.credits>=1960 ||
        w.buildings.size()<5 || (!w.has("GACNST") && (!w.has("GAWEAP") || !w.has("GAREFN"))) ||
        w.queued("CMIN") || w.queued("GAREFN")) return;
    for (const auto& u : w.units) if (isHarvester(u.type)) return;
    if (w.has("GAWEAP") && w.has("GAREFN") && w.credits>=w.price("CMIN")) return;
    const Action* chosen=nullptr;
    int best=0;
    const int refineries=w.count("GAREFN"), powers=w.count("GAPOWR");
    for (const auto& a : w.actions) if (a.kind=="sell") {
        const auto* b=w.object(a.actor);
        if (!b) continue;
        int value=0;
        if (b->type=="GAREFN" && refineries>=2) value=95;
        else if (b->type=="GAAIRC" && w.airThreat<1.25f && w.count("ORCA")<1) value=62;
        else if (b->type=="GAOREP" || b->type=="GASPYSAT") value=66;
        else if (b->type=="GAPILL" && w.landThreat<2.4f) value=24;
        else if (b->type=="GAPOWR" && powers>=2 && w.power>235) value=33;
        else if (b->type=="GTGCAN" && w.landThreat<.9f) value=79;
        if (value>best) { best=value; chosen=&a; }
    }
    if (chosen) o.candidate(*chosen,906);
}

void releaseSiegeFunds(const World& w, Orders& o) {
    if (w.mode!=Mode::Wealth || w.frame<27000 || !w.enemyBaseKnown || !w.has("GAPILE") ||
        !w.has("GAAIRC") || w.underAttack || w.buildings.size()<5 || w.has("CAOILD") ||
        w.count("GHOST")+w.count("TANY")+w.count("CARRIER")+w.count("ORCA")>0 ||
        w.queued("GHOST")+w.queued("TANY")+w.queued("CARRIER")+w.queued("ORCA")>0 ||
        !w.offer("GHOST") || w.credits>=w.price("GHOST") ||
        w.threat(w.enemyBase,10)>=4.7f) return;
    const Action* best=nullptr;
    int value=0;
    const bool noAir=!std::any_of(w.enemies.begin(),w.enemies.end(),[](const Object& e){ return isAir(e) && isCombat(e); });
    for (const auto& a : w.actions) if (a.kind=="sell") {
        const auto* b=w.object(a.actor);
        if (!b) continue;
        if (w.credits+w.price(b->type)*std::clamp(b->hp,10,100)/200<w.price("GHOST")+20) continue;
        int v=0;
        if (b->type=="GAPOWR" && w.count("GAPOWR")>=2 && w.power>=212) v=79;
        else if (b->type=="GAPILL" && w.landThreat<.4f) v=73;
        else if (b->type=="GAROBO" && !w.has("ROBO")) v=67;
        else if (b->type=="NASAM" && noAir && w.airThreat<.3f) v=57;
        else if (b->type=="GATECH" && w.credits>=220 && !w.has("GACSPH") && !w.has("GAWEAT")) v=26;
        if (v>value) { value=v; best=&a; }
    }
    if (best) o.candidate(*best,902);
}

void clearExits(const World& w, Orders& o) {
    const Cell direction=w.enemyBaseKnown ? w.enemyBase : w.rally;
    for (const auto& u : w.units) {
        if (!isCombat(u) || isAir(u) || !u.p.valid() || u.type=="LCRF" || u.type=="SAPC" || u.type=="YHVR") continue;
        const auto& mem=w.memory(u);
        if (mem.deployed || (mem.order=="move" && w.frame-mem.issued<78)) continue;
        const bool opening=w.frame-mem.birth<=175 && mem.lastMoved==mem.birth;
        const bool stuck=w.frame-mem.lastMoved>=185 &&
            (mem.order=="march" || mem.order=="attack_march") && dist(u.p,mem.destination)>=5;
        if (!opening && !stuck) continue;
        const auto d=domain(u);
        if (w.threat(u.p,4,d==Domain::Water?Domain::Water:Domain::Land)>1.9f) continue;
        const Object* factory=nullptr;
        for (const auto& b : w.buildings) {
            if (dist(b.p,u.p)>5) continue;
            if ((d==Domain::Water && typeIsNavalYard(b.type)) || (u.category=="vehicle" && typeIsFactory(b.type)) ||
                (u.category=="infantry" && typeIsBarracks(b.type))) {
                factory=&b; break;
            }
        }
        if (!factory && (opening || w.frame-mem.lastMoved<320)) continue;
        const Cell want=mem.destination.valid() && dist(mem.destination,u.p)>4 ? mem.destination : direction;
        const auto [first,last]=w.actorActions.equal_range(u.id);
        const Action* bestAction=nullptr;
        float score=-1e9f;
        for (auto it=first;it!=last;++it) {
            const Action* a=it->second;
            if (a->kind!="move" || !a->p.valid() || !w.map.passable(a->p,d) || w.map.blocked(a->p)) continue;
            float value=want.valid()?1.45f*(dist(u.p,want)-dist(a->p,want)):0.f;
            value+=1.25f*dist(a->p,u.p);
            if (factory) value+=.9f*dist(a->p,factory->p);
            for (const auto& n : w.units) if (n.p==a->p) value-=8.f;
            for (const auto& b : w.buildings) if (dist(a->p,b.p)<=1) value-=6.f;
            if (mem.order=="move" && a->p==mem.destination) value-=9.f;
            if (value>score) { score=value; bestAction=a; }
        }
        if (bestAction) o.candidate(*bestAction,factory?835:682,0,84);
    }
}

}  // namespace

void base(const World& w, Orders& o) {
    BaseMemory& bm = baseMemory(w);

    bool hasConyard = false;
    for (const Object& b : w.buildings)
        if (typeIsConyard(b.type)) { hasConyard = true; break; }

    if ((w.mode==Mode::Naval || w.mode==Mode::Wealth) && !w.has("GAYARD") && w.frame-w.state.portSurveyFrame>=96) surveyPort(w);
    handleMcv(w, o, hasConyard);
    clearExits(w, o);
    handlePlacement(w, o, bm);
    handleHarvest(w, o);
    recoverMining(w,o);
    releaseSiegeFunds(w,o);

    std::vector<Cell> suppressedRepair;
    handleEngineerRepair(w, o, suppressedRepair);
    handleRepair(w, o, suppressedRepair);
    handleCapture(w, o);
}

}  // namespace citadel
