#pragma once

#include "core.hpp"

namespace tide {

struct Site {
    void run(World& w);

private:
    struct ReadyTrack {
        string type;
        int age = 0, noCand = 0, attempts = 0, totalIssues = 0, moved = 0;
        int lastKey = -1, lastIssue = -1000;
    };

    struct HarvTrack {
        Pos last;
        Pos pos;
        int still = 0, cargoStable = 0, lastCargo = -2, lastIssue = -1000;
        int targetKey = -1, stuckRounds = 0, lastSeen = -1;
    };

    struct Ctx {
        Pos base, goal;
        double gx = 1.0, gy = 0.0;
        Pos conyard, refinery, factory, yard;
        Pos nearRes;
        bool hasRes = false;
        Pos nearSea;
        bool hasSea = false;
        double seaW = 0.45;
        vector<const Unit*> blds;
        vector<Pos> refineries;
        vector<pair<Pos, Pos>> flowSegs;
    };

    vector<uint8_t> resCell, waterCell, openCell;
    vector<int> oreCnt, oreSx, oreSy, gemCnt, gemSx, gemSy;
    vector<int> resBlocks;
    vector<uint8_t> resMark;
    vector<int> watCnt, watSx, watSy;
    vector<int> watBlocks;
    vector<uint8_t> watMark;

    unordered_map<string, ReadyTrack> readyTrack;
    unordered_map<int, HarvTrack> harv;
    unordered_map<int, int> badOre, badPlace;

    static bool hasPart(SV t, initializer_list<SV> parts) {
        for (SV p : parts) if (t.find(p) != SV::npos) return true;
        return false;
    }
    static bool isRefinery(SV t) { return hasPart(t, {"REFN"}) || t == "GAOREP"; }
    static bool isBarracks(SV t) { return hasPart(t, {"HAND", "PILE", "BRCK"}); }
    static bool isFactory(SV t) { return hasPart(t, {"WEAP"}); }
    static bool isRadar(SV t) { return hasPart(t, {"RADR", "RADAR", "AIRC", "PSIS"}); }
    static bool isLab(SV t) { return hasPart(t, {"TECH"}); }
    static bool isDepot(SV t) { return hasPart(t, {"DEPT"}) || t == "YAGRND"; }
    static bool isIndPlant(SV t) { return hasPart(t, {"INDP"}); }
    static bool isWall(SV t) { return hasPart(t, {"WALL"}); }
    static bool isNuclear(SV t) { return t == "NANRCT"; }
    static bool isPower(SV t) { return hasPart(t, {"POWR"}) || isNuclear(t); }
    static bool isSuper(SV t) { return hasPart(t, {"MISL", "IRON", "WEAT", "CSPH", "YAPPET", "YAGNTC"}); }
    static bool isDefType(SV t, SV cat) {
        if (cat == "defense") return true;
        return hasPart(t, {"LASR", "PILL", "TESLA", "FLAK", "BNKR", "SAM"});
    }
    static bool isOilWell(SV t) { return hasPart(t, {"OILD", "OIL"}); }
    static bool isReady(const Prod& q) {
        return q.state == "ready" || q.state.find("ready") != SV::npos;
    }
    static bool idleMission(SV m) {
        return m.empty() || m == "Guard" || m == "None" || m == "Unknown";
    }

    void ensure();
    void learn(World& w);
    Ctx context(const World& w) const;
    double spaceWeight(const World& w, Pos p) const;
    double openSum(const World& w, Pos c, int r) const;
    double laneScore(const World& w, Pos c, double dx, double dy, int len) const;
    double exitScore(const World& w, Pos c, double gx, double gy) const;
    double waterWeight(const World& w, Pos p) const;
    void resNearest(const World& w, Pos from, double& dOre, double& dGem, Pos& nearAny) const;
    void seaNearest(const World& w, Pos from, Pos& nearSea, bool& ok) const;
    int resNearCount(const World& w, Pos c, int r) const;
    double spacingBonus(const Ctx& ctx, Pos c, double desired) const;
    double enemyMin(const World& w, Pos c) const;
    double flowPenalty(const Ctx& ctx, Pos c) const;
    double waterAround(const World& w, Pos c, double gx, double gy, double& wc, double& dirDot) const;
    double jitter(int key) const;

    double scorePlace(World& w, const Ctx& ctx, const Action& a) const;
    double scorePower(const World& w, const Ctx& ctx, Pos c) const;
    double scoreNuclear(const World& w, const Ctx& ctx, Pos c) const;
    double scoreRefinery(const World& w, const Ctx& ctx, Pos c) const;
    double scoreBarracks(const World& w, const Ctx& ctx, Pos c) const;
    double scoreFactory(const World& w, const Ctx& ctx, Pos c) const;
    double scoreShipyard(const World& w, const Ctx& ctx, Pos c) const;
    double scoreDefense(const World& w, const Ctx& ctx, Pos c, SV t) const;
    double scoreSupport(const World& w, const Ctx& ctx, Pos c, SV t) const;

    void placePhase(World& w, const Ctx& ctx);
    void tryRecover(World& w, const Ctx& ctx, ReadyTrack& t, bool hadCands);
    int moveBlockers(World& w, const Ctx& ctx, int maxN);
    void harvestPhase(World& w, const Ctx& ctx);
    bool dispatchHarv(World& w, const Unit& u, HarvTrack& t, const Ctx& ctx);
    bool fallbackMove(World& w, const Unit& u, HarvTrack& t, const Ctx& ctx);
    Pos findOpenNear(const World& w, Pos center, int r) const;
};

inline void Site::ensure() {
    const size_t N = 512u * 512u;
    if (resCell.size() == N) return;
    resCell.assign(N, 0);
    waterCell.assign(N, 0);
    openCell.assign(N, 0);
    oreCnt.assign(4096, 0);
    oreSx.assign(4096, 0);
    oreSy.assign(4096, 0);
    gemCnt.assign(4096, 0);
    gemSx.assign(4096, 0);
    gemSy.assign(4096, 0);
    resBlocks.clear();
    resMark.assign(4096, 0);
    watCnt.assign(4096, 0);
    watSx.assign(4096, 0);
    watSy.assign(4096, 0);
    watBlocks.clear();
    watMark.assign(4096, 0);
}

inline void Site::learn(World& w) {
    for (Pos p : w.samples) {
        if (!p.valid()) continue;
        int k = p.key();
        const Cell& c = w.cell(p);
        uint8_t nw = 0;
        if (c.kind == 5) nw = c.gems ? 2 : (resCell[k] == 2 ? 2 : 1);
        if (resCell[k] != nw) {
            uint8_t old = resCell[k];
            int bid = ((p.y >> 3) << 6) | (p.x >> 3);
            auto apply = [&](int kind, int sign) {
                if (kind == 1) {
                    oreCnt[bid] += sign;
                    oreSx[bid] += sign * p.x;
                    oreSy[bid] += sign * p.y;
                } else if (kind == 2) {
                    gemCnt[bid] += sign;
                    gemSx[bid] += sign * p.x;
                    gemSy[bid] += sign * p.y;
                }
            };
            apply(old, -1);
            apply(nw, +1);
            resCell[k] = nw;
            if (oreCnt[bid] + gemCnt[bid] > 0 && !resMark[bid]) {
                resMark[bid] = 1;
                resBlocks.push_back(bid);
            }
        }
        if (c.pass >= 0) {
            bool land = (c.pass & (1 | 2 | 4)) != 0;
            bool flt = (c.pass & (32 | 128)) != 0;
            uint8_t wv = 0;
            if (flt) wv = land ? 2 : 1;
            if (waterCell[k] != wv) {
                uint8_t old = waterCell[k];
                int bid = ((p.y >> 3) << 6) | (p.x >> 3);
                auto wapply = [&](uint8_t kind, int sign) {
                    if (!kind) return;
                    int wgt = kind == 1 ? 2 : 1;
                    watCnt[bid] += sign * wgt;
                    watSx[bid] += sign * wgt * p.x;
                    watSy[bid] += sign * wgt * p.y;
                };
                wapply(old, -1);
                wapply(wv, +1);
                waterCell[k] = wv;
                if (watCnt[bid] > 0 && !watMark[bid]) {
                    watMark[bid] = 1;
                    watBlocks.push_back(bid);
                }
            }
            uint8_t ov = 3;
            if (wv) ov = 3;
            else if (c.blocked) ov = 3;
            else if (c.kind == 5 || resCell[k]) ov = 2;
            else if (c.pass & (1 | 2)) ov = 1;
            openCell[k] = ov;
        }
    }
}

inline void Site::resNearest(const World&, Pos from, double& dOre, double& dGem, Pos& nearAny) const {
    double bo = 1e30, bg = 1e30, ba = 1e30;
    dOre = dGem = 1e9;
    nearAny = {-1, -1};
    for (int bid : resBlocks) {
        int oc = oreCnt[bid], gc = gemCnt[bid];
        if (oc <= 0 && gc <= 0) continue;
        if (oc > 0) {
            double cx = double(oreSx[bid]) / oc, cy = double(oreSy[bid]) / oc;
            double dx = cx - from.x, dy = cy - from.y;
            double q = dx * dx + dy * dy;
            if (q < bo) bo = q;
            if (q < ba) {
                ba = q;
                nearAny = {int(lround(cx)), int(lround(cy))};
            }
        }
        if (gc > 0) {
            double cx = double(gemSx[bid]) / gc, cy = double(gemSy[bid]) / gc;
            double dx = cx - from.x, dy = cy - from.y;
            double q = dx * dx + dy * dy;
            if (q < bg) bg = q;
            double m = q / 1.6;
            if (m < ba) {
                ba = m;
                nearAny = {int(lround(cx)), int(lround(cy))};
            }
        }
    }
    if (bo < 1e29) dOre = sqrt(bo);
    if (bg < 1e29) dGem = sqrt(bg);
}

inline void Site::seaNearest(const World&, Pos from, Pos& nearSea, bool& ok) const {
    nearSea = {-1, -1};
    ok = false;
    double best = 1e30;
    for (int bid : watBlocks) {
        int cnt = watCnt[bid];
        if (cnt <= 0) continue;
        double cx = double(watSx[bid]) / cnt, cy = double(watSy[bid]) / cnt;
        double dx = cx - from.x, dy = cy - from.y;
        double q = dx * dx + dy * dy;
        if (q < best) {
            best = q;
            nearSea = {int(lround(cx)), int(lround(cy))};
            ok = true;
        }
    }
}

inline Site::Ctx Site::context(const World& w) const {
    Ctx ctx;
    for (const Unit& b : w.buildings) {
        ctx.blds.push_back(&b);
        if (conyard(b.type) && !ctx.conyard.valid()) ctx.conyard = b.p;
        if (isRefinery(b.type)) {
            ctx.refineries.push_back(b.p);
            if (!ctx.refinery.valid()) ctx.refinery = b.p;
        }
        if (isFactory(b.type) && !ctx.factory.valid()) ctx.factory = b.p;
        if (shipyard(b.type) && !ctx.yard.valid()) ctx.yard = b.p;
    }
    if (ctx.conyard.valid()) ctx.base = ctx.conyard;
    else if (w.home.valid()) ctx.base = w.home;
    else if (!w.buildings.empty()) ctx.base = w.buildings.front().p;
    else ctx.base = {0, 0};

    ctx.goal = w.goal;
    if (!ctx.goal.valid() || ctx.goal == ctx.base) {
        if (w.center.valid() && w.center != ctx.base) ctx.goal = w.center;
        else if (w.firstGuess.valid() && w.firstGuess != ctx.base) ctx.goal = w.firstGuess;
        else ctx.goal = {ctx.base.x + 8, ctx.base.y};
    }
    double dx = ctx.goal.x - ctx.base.x, dy = ctx.goal.y - ctx.base.y;
    double len = sqrt(dx * dx + dy * dy);
    if (len < 1.0) {
        ctx.gx = 1.0;
        ctx.gy = 0.0;
    } else {
        ctx.gx = dx / len;
        ctx.gy = dy / len;
    }

    double dO, dG;
    Pos nr;
    resNearest(w, ctx.base, dO, dG, nr);
    if (dO < 1e8 || dG < 1e8) {
        ctx.hasRes = true;
        ctx.nearRes = nr;
    }
    Pos ns;
    bool ok = false;
    seaNearest(w, ctx.base, ns, ok);
    if (ok) {
        ctx.hasSea = true;
        ctx.nearSea = ns;
        double sd = dist(ctx.base, ns);
        ctx.seaW = w.mode == Naval ? 0.9 : (sd < 38.0 ? 0.55 : 0.25);
    }
    if (ctx.hasRes) {
        for (Pos rp : ctx.refineries) {
            double ro, rg;
            Pos rn;
            resNearest(w, rp, ro, rg, rn);
            if (ro < 1e8 || rg < 1e8) ctx.flowSegs.push_back({rp, rn});
        }
    }
    return ctx;
}

inline double Site::spaceWeight(const World& w, Pos p) const {
    if (!p.valid()) return 0.0;
    const Cell& c = w.cell(p);
    if (c.blocked) return 0.0;
    uint8_t o = openCell[p.key()];
    if (o == 1) return 1.0;
    if (o == 2) return 0.55;
    if (o == 3) return 0.0;
    if (c.kind < 0) return 0.08;
    if (c.kind == 5) return 0.55;
    if (c.pass >= 0) return (c.pass & (1 | 2)) ? 1.0 : 0.0;
    return 0.45;
}

inline double Site::openSum(const World& w, Pos c, int r) const {
    double s = 0.0;
    for (int dx = -r; dx <= r; ++dx) {
        int my = r - abs(dx);
        for (int dy = -my; dy <= my; ++dy) s += spaceWeight(w, {c.x + dx, c.y + dy});
    }
    return s;
}

inline double Site::laneScore(const World& w, Pos c, double dx, double dy, int len) const {
    double s = 0.0;
    int n = 0;
    for (int d = 2; d <= len; ++d) {
        for (int lat = -1; lat <= 1; ++lat) {
            int px = c.x + int(lround(dx * d - dy * lat));
            int py = c.y + int(lround(dy * d + dx * lat));
            s += spaceWeight(w, {px, py});
            ++n;
        }
    }
    return n ? s / n : 0.0;
}

inline double Site::exitScore(const World& w, Pos c, double gx, double gy) const {
    static const int dirs[8][2] = {{1, 0}, {1, 1}, {0, 1}, {-1, 1}, {-1, 0}, {-1, -1}, {0, -1}, {1, -1}};
    double best = -1e9;
    for (const auto& d : dirs) {
        double vx = d[0], vy = d[1];
        double l = sqrt(vx * vx + vy * vy);
        vx /= l;
        vy /= l;
        double sc = 0.85 * laneScore(w, c, vx, vy, 6) + 0.15 * (vx * gx + vy * gy);
        if (sc > best) best = sc;
    }
    return best;
}

inline double Site::waterWeight(const World& w, Pos p) const {
    if (!p.valid()) return 0.0;
    uint8_t wv = waterCell[p.key()];
    if (wv == 1) return 1.0;
    if (wv == 2) return 0.4;
    const Cell& c = w.cell(p);
    if (c.pass >= 0 && (c.pass & 32) && !(c.pass & 6)) return 1.0;
    return 0.0;
}

inline int Site::resNearCount(const World& w, Pos c, int r) const {
    (void)w;
    int n = 0;
    for (int dx = -r; dx <= r; ++dx) {
        for (int dy = -r; dy <= r; ++dy) {
            Pos p{c.x + dx, c.y + dy};
            if (p.valid() && resCell[p.key()]) ++n;
        }
    }
    return n;
}

inline double Site::spacingBonus(const Ctx& ctx, Pos c, double desired) const {
    double closest = 1e9;
    int nearCount = 0;
    for (const Unit* b : ctx.blds) {
        double d = dist(c, b->p);
        if (d < closest) closest = d;
        if (d < 5.0) ++nearCount;
    }
    if (closest > 1e8) return 0.0;
    double s = 1.4 * min(closest, desired);
    if (closest < 1.8) s -= 20.0;
    else if (closest < 2.2) s -= 6.0;
    if (desired >= 6.0) {
        if (closest < 6.0) s -= 3.5 * (6.0 - closest);
        if (nearCount > 1) s -= 1.2 * (nearCount - 1);
    } else if (nearCount > 4) {
        s -= 0.8 * (nearCount - 4);
    }
    return s;
}

inline double Site::enemyMin(const World& w, Pos c) const {
    double m = 1e9;
    for (const Unit& e : w.enemies) {
        if (!e.p.valid()) continue;
        double d = dist(c, e.p);
        if (d < m) m = d;
    }
    return m;
}

inline double Site::flowPenalty(const Ctx& ctx, Pos c) const {
    double worst = 0.0;
    for (const auto& seg : ctx.flowSegs) {
        Pos a = seg.first, b = seg.second;
        double vx = b.x - a.x, vy = b.y - a.y;
        double l2 = vx * vx + vy * vy;
        double t = l2 > 0.01 ? ((c.x - a.x) * vx + (c.y - a.y) * vy) / l2 : 0.0;
        t = max(0.0, min(1.0, t));
        double dx = c.x - (a.x + vx * t), dy = c.y - (a.y + vy * t);
        double d = sqrt(dx * dx + dy * dy);
        if (d < 3.0) worst = max(worst, 3.0 - d);
    }
    return worst;
}

inline double Site::waterAround(const World& w, Pos c, double gx, double gy, double& wc, double& dirDot) const {
    const int R = 7;
    double wx = 0.0, wy = 0.0, lane = 0.0;
    wc = 0.0;
    dirDot = 0.0;
    for (int dx = -R; dx <= R; ++dx) {
        int my = R - abs(dx);
        for (int dy = -my; dy <= my; ++dy) {
            if (dx == 0 && dy == 0) continue;
            double wgt = waterWeight(w, {c.x + dx, c.y + dy});
            if (wgt <= 0.0) continue;
            wc += wgt;
            wx += wgt * dx;
            wy += wgt * dy;
            double along = dx * gx + dy * gy;
            double cross = fabs(-dx * gy + dy * gx);
            if (along >= 2.0 && along <= R + 1.0 && cross <= 2.0) lane += wgt;
        }
    }
    double wl = sqrt(wx * wx + wy * wy);
    if (wl > 0.5) dirDot = (wx * gx + wy * gy) / wl;
    return lane;
}

inline double Site::jitter(int key) const {
    uint32_t h = uint32_t(key) * 2654435761u;
    h ^= h >> 15;
    h *= 2246822519u;
    h ^= h >> 13;
    return double(h & 1023u) * (0.04 / 1023.0);
}

inline double Site::scorePower(const World& w, const Ctx& ctx, Pos c) const {
    double d = dist(c, ctx.base);
    double s = -0.5 * fabs(d - 9.0);
    double ex = ctx.gx * 0.30, ey = ctx.gy * 0.30;
    if (ctx.hasRes) {
        double rx = ctx.nearRes.x - ctx.base.x, ry = ctx.nearRes.y - ctx.base.y;
        double rl = sqrt(rx * rx + ry * ry);
        if (rl > 1.0) {
            ex += 0.60 * rx / rl;
            ey += 0.60 * ry / rl;
        }
    }
    if (ctx.hasSea) {
        double sx = ctx.nearSea.x - ctx.base.x, sy = ctx.nearSea.y - ctx.base.y;
        double sl = sqrt(sx * sx + sy * sy);
        if (sl > 1.0) {
            ex += ctx.seaW * sx / sl;
            ey += ctx.seaW * sy / sl;
        }
    }
    double el = sqrt(ex * ex + ey * ey);
    double ux = c.x - ctx.base.x, uy = c.y - ctx.base.y;
    double ul = sqrt(ux * ux + uy * uy);
    if (ul > 0.5 && el > 0.01) s += 8.0 * (ux * ex + uy * ey) / (ul * el);
    s += spacingBonus(ctx, c, 4.5);
    s += 0.22 * openSum(w, c, 3);
    s -= 0.6 * resNearCount(w, c, 2);
    if (d < 3.5) s -= 8.0;
    return s;
}

inline double Site::scoreNuclear(const World& w, const Ctx& ctx, Pos c) const {
    double d = dist(c, ctx.base);
    double ux = d > 0.5 ? (c.x - ctx.base.x) / d : 0.0;
    double uy = d > 0.5 ? (c.y - ctx.base.y) / d : 0.0;
    double dotG = ux * ctx.gx + uy * ctx.gy;
    double s = -0.9 * fabs(d - 15.0);
    s += spacingBonus(ctx, c, 8.5);
    s += 0.15 * openSum(w, c, 3);
    s -= 6.0 * dotG;
    s -= 0.8 * resNearCount(w, c, 2);
    if (d < 9.0) s -= 2.0 * (9.0 - d);
    return s;
}

inline double Site::scoreRefinery(const World& w, const Ctx& ctx, Pos c) const {
    double dO, dG;
    Pos nr;
    resNearest(w, c, dO, dG, nr);
    double dn = min(dO, dG);
    double s = 0.0;
    if (dn < 1e8) s += max(0.0, 62.0 - 1.25 * dn);
    if (dG < 1e8) s += max(0.0, 30.0 - 0.9 * dG);
    s -= (dn < 1e8 ? 0.35 : 0.70) * dist(c, ctx.base);
    s += spacingBonus(ctx, c, 3.5);
    s += 0.25 * openSum(w, c, 3);
    if (dn < 1e8 && nr.valid()) {
        double lx = nr.x - c.x, ly = nr.y - c.y;
        double ll = sqrt(lx * lx + ly * ly);
        if (ll > 0.5) s += 6.0 * laneScore(w, c, lx / ll, ly / ll, 7);
    }
    for (Pos rp : ctx.refineries) {
        double dr = dist(c, rp);
        if (dr < 8.0) s -= 1.2 * (8.0 - dr);
    }
    Pos dock=c+Pos{4,1};
    if(w.cell(dock).blocked) s-=20;
    if(nr.valid()) s-=dist(nr,dock)*.7;
    if(w.mode==Battle && dG<28 && ctx.refineries.size()<=1) s-=2.4*dG;
    if(w.resource().valid() && ctx.refineries.empty()) s-=2.5*dist(w.resource(),c+Pos{2,1});
    if(w.mode==Battle && !ctx.refineries.empty()) {
        // Some nearby fields are at the foot of a cliff. Treat those as a
        // different route, even if the ore is only a few cells from the dock.
        int height=w.cell(c).height;
        double mass=0, unreachable=0;
        for(int id:resBlocks) {
            int n=oreCnt[id]+gemCnt[id];
            if(n==0) continue;
            Pos p{(oreSx[id]+gemSx[id])/n,(oreSy[id]+gemSy[id])/n};
            double d=dist(dock,p);
            if(d>24) continue;
            int h=w.cell(p).height;
            if(height>=0 && h>=0 && abs(height-h)>2) {
                unreachable+=max(0.,12.-d)*1.4;
                continue;
            }
            double closest=40;
            for(Pos r:ctx.refineries) closest=min(closest,dist(p,r+Pos{3,1}));
            double overlap=clamp(closest/10.,.2,1.);
            double value=min(42.,oreCnt[id]+gemCnt[id]*3.8);
            mass+=overlap*value*100./(80.+d*d);
        }
        s=.4*s+mass-unreachable*.9;
    } else if(!ctx.refineries.empty()) {
        double fresh=0;
        for(int id:resBlocks) {
            if(oreCnt[id]<5 && gemCnt[id]<6) continue;
            Pos q{(id%64)*8+4,(id/64)*8+4};
            double closest=100;
            for(auto r:ctx.refineries) closest=min(closest,dist(r+Pos{3,1},q));
            double gain=min(25.,closest)-dist(q,dock);
            fresh=max(fresh,min(1.,(oreCnt[id]+2*gemCnt[id])/17.)*gain);
        }
        s+=fresh*2.9;
    }
    return s;
}

inline double Site::scoreBarracks(const World& w, const Ctx& ctx, Pos c) const {
    double d = dist(c, ctx.base);
    double ux = d > 0.5 ? (c.x - ctx.base.x) / d : 0.0;
    double uy = d > 0.5 ? (c.y - ctx.base.y) / d : 0.0;
    double dotG = ux * ctx.gx + uy * ctx.gy;
    double s = 32.0 - 1.6 * fabs(d - 8.0) + 5.0 * dotG;
    s += spacingBonus(ctx, c, 3.5);
    s += 0.25 * openSum(w, c, 3);
    s += 4.0 * exitScore(w, c, ctx.gx, ctx.gy);
    s -= 1.2 * resNearCount(w, c, 2);
    s -= 1.2 * flowPenalty(ctx, c);
    return s;
}

inline double Site::scoreFactory(const World& w, const Ctx& ctx, Pos c) const {
    double d = dist(c, ctx.base);
    double ux = d > 0.5 ? (c.x - ctx.base.x) / d : 0.0;
    double uy = d > 0.5 ? (c.y - ctx.base.y) / d : 0.0;
    double dotG = ux * ctx.gx + uy * ctx.gy;
    double s = 34.0 - 1.5 * fabs(d - 9.0) + 4.0 * dotG;
    s += 8.0 * exitScore(w, c, ctx.gx, ctx.gy);
    s += 0.35 * openSum(w, c, 4);
    s += spacingBonus(ctx, c, 4.5);
    s -= 1.5 * resNearCount(w, c, 2);
    s -= 2.2 * flowPenalty(ctx, c);
    return s;
}

inline double Site::scoreShipyard(const World& w, const Ctx& ctx, Pos c) const {
    double wc = 0.0, dirDot = 0.0;
    double lane = waterAround(w, c, ctx.gx, ctx.gy, wc, dirDot);
    double s = 0.0;
    if (wc > 0.0) {
        s += min(16.0, 1.1 * wc);
        s += 2.4 * min(10.0, lane);
        s += 5.0 * dirDot;
    } else {
        s -= 6.0;
    }
    double d = dist(c, ctx.base);
    s -= 0.30 * min(30.0, d);
    double along = (c.x - ctx.base.x) * ctx.gx + (c.y - ctx.base.y) * ctx.gy;
    s += 0.10 * max(-20.0, min(20.0, along));
    s += spacingBonus(ctx, c, 5.0);
    for (const Unit* b : ctx.blds) {
        if (shipyard(b->type)) {
            double db = dist(c, b->p);
            if (db < 10.0) s -= 2.0 * (10.0 - db);
        }
    }
    return s;
}

inline double Site::scoreDefense(const World& w, const Ctx& ctx, Pos c, SV t) const {
    double along = (c.x - ctx.base.x) * ctx.gx + (c.y - ctx.base.y) * ctx.gy;
    double lat = fabs(-(c.x - ctx.base.x) * ctx.gy + (c.y - ctx.base.y) * ctx.gx);
    bool aa = hasPart(t, {"FLAK", "SAM"});
    bool tesla = hasPart(t, {"TESLA"});
    bool bunker = hasPart(t, {"BNKR"});
    double s = 0.0;
    if (aa) {
        double cov = 0.0;
        for (const Unit* b : ctx.blds) {
            double d = dist(c, b->p);
            if (d >= 11.0) continue;
            double wgt = isOilWell(b->type) ? 0.6 : (isRefinery(b->type) || isFactory(b->type) || conyard(b->type) || isLab(b->type) ? 1.0 : 0.5);
            cov += wgt * (1.0 - d / 13.0);
        }
        s = 14.0 * min(4.0, cov) - 0.5 * dist(c, ctx.base);
        s += spacingBonus(ctx, c, 3.0);
        s += 0.10 * openSum(w, c, 2);
        s -= 0.8 * resNearCount(w, c, 2);
        if (ctx.yard.valid() && dist(c, ctx.yard) < 11.0) s += 2.0;
    } else {
        double ideal = tesla ? 9.5 : (bunker ? 7.5 : 6.5);
        s = 34.0 - 2.2 * fabs(along - ideal) - 0.7 * max(0.0, lat - 5.0);
        s += 5.0 * laneScore(w, c, ctx.gx, ctx.gy, 7);
        double cov = 0.0;
        for (const Unit* b : ctx.blds) {
            if (isOilWell(b->type)) {
                double d = dist(c, b->p);
                if (d < 11.0) cov = max(cov, 0.9 * (1.0 - d / 12.0));
            } else if (conyard(b->type) || isRefinery(b->type) || isFactory(b->type)) {
                double d = dist(c, b->p);
                if (d < 12.0) cov = max(cov, 1.0 - d / 12.0);
            }
        }
        s += 8.0 * cov;
        if (ctx.hasRes) {
            double dO, dG;
            Pos nr;
            resNearest(w, c, dO, dG, nr);
            double dn = min(dO, dG);
            if (dn > 3.0 && dn < 12.0) s += 4.0 * (1.0 - fabs(dn - 7.0) / 5.0);
        }
        s += spacingBonus(ctx, c, 3.2);
        if(t=="NALASR" || t=="NABNKR") {
            double cover=0;
            for(auto& e:w.enemies) if(e.inf() && d2(e.p,ctx.base)<900) {
                double d=dist(c,e.p);
                cover+=clamp((10.-d)*.24,0.,1.2)+(engineer(e.type) && d<6?6:0);
            }
            s+=cover*3.1;
            if(t=="NABNKR" && ctx.factory.valid()) s-=1.6*dist(c,ctx.factory);
        }
        s += 0.15 * openSum(w, c, 2);
    }
    return s;
}

inline double Site::scoreSupport(const World& w, const Ctx& ctx, Pos c, SV t) const {
    double d = dist(c, ctx.base);
    double ux = d > 0.5 ? (c.x - ctx.base.x) / d : 0.0;
    double uy = d > 0.5 ? (c.y - ctx.base.y) / d : 0.0;
    double dotG = ux * ctx.gx + uy * ctx.gy;
    if (isRadar(t)) {
        double s = 30.0 - 1.3 * fabs(d - 8.5) - 1.0 * dotG;
        s += spacingBonus(ctx, c, 3.5);
        s += 0.25 * openSum(w, c, 3);
        s -= 1.2 * flowPenalty(ctx, c);
        s -= 1.2 * resNearCount(w, c, 2);
        return s;
    }
    if (isLab(t)) {
        double s = 30.0 - 1.1 * fabs(d - 10.5) - 4.0 * dotG;
        s += spacingBonus(ctx, c, 5.0);
        s -= 1.2 * flowPenalty(ctx, c);
        s -= 1.2 * resNearCount(w, c, 2);
        s += 0.15 * openSum(w, c, 3);
        return s;
    }
    if (isDepot(t)) {
        double df = ctx.factory.valid() ? dist(c, ctx.factory) : d;
        double s = 30.0 - 1.5 * fabs(df - 6.0) - 2.0 * dotG;
        s += spacingBonus(ctx, c, 3.5);
        s += 0.20 * openSum(w, c, 3);
        s -= 1.2 * flowPenalty(ctx, c);
        s -= 1.0 * resNearCount(w, c, 2);
        return s;
    }
    if (isIndPlant(t)) {
        double df = ctx.factory.valid() ? dist(c, ctx.factory) : d;
        double s = 30.0 - 1.4 * fabs(df - 6.5) - 3.0 * dotG;
        s += spacingBonus(ctx, c, 4.0);
        s += 0.20 * openSum(w, c, 3);
        s -= 1.2 * flowPenalty(ctx, c);
        s -= 1.0 * resNearCount(w, c, 2);
        return s;
    }
    if (isWall(t)) {
        double along = (c.x - ctx.base.x) * ctx.gx + (c.y - ctx.base.y) * ctx.gy;
        double lat = fabs(-(c.x - ctx.base.x) * ctx.gy + (c.y - ctx.base.y) * ctx.gx);
        double s = 25.0 - 2.0 * fabs(along - 7.0) - 0.5 * fabs(lat - 2.0);
        s += spacingBonus(ctx, c, 2.5);
        return s;
    }
    double s = 28.0 - 1.4 * fabs(d - 8.0);
    s += spacingBonus(ctx, c, 3.5);
    s += 0.20 * openSum(w, c, 3);
    s -= 1.2 * flowPenalty(ctx, c);
    s -= 1.2 * resNearCount(w, c, 2);
    return s;
}

inline double Site::scorePlace(World& w, const Ctx& ctx, const Action& a) const {
    Pos c = a.p;
    SV t = a.type;
    bool def = isDefType(t, a.cat);
    double s = 0.0;
    if (shipyard(t)) s = scoreShipyard(w, ctx, c);
    else if (isRefinery(t)) s = scoreRefinery(w, ctx, c);
    else if (isNuclear(t)) s = scoreNuclear(w, ctx, c);
    else if (isPower(t)) s = scorePower(w, ctx, c);
    else if (def) s = scoreDefense(w, ctx, c, t);
    else if (isBarracks(t)) s = scoreBarracks(w, ctx, c);
    else if (isFactory(t)) s = scoreFactory(w, ctx, c);
    else if (isSuper(t)) {
        double d = dist(c, ctx.base);
        double ux = d > 0.5 ? (c.x - ctx.base.x) / d : 0.0;
        double uy = d > 0.5 ? (c.y - ctx.base.y) / d : 0.0;
        double dotG = ux * ctx.gx + uy * ctx.gy;
        s = 28.0 - 0.9 * fabs(d - 15.0) - 5.0 * dotG + spacingBonus(ctx, c, 8.5) - 1.0 * resNearCount(w, c, 2) + 0.1 * openSum(w, c, 3);
        if (d < 9.0) s -= 2.0 * (9.0 - d);
    }
    else s = scoreSupport(w, ctx, c, t);
    if((w.mode==Naval || w.mode==Mega) && w.coast().valid() && !w.count("NAYARD") &&
       (t=="NAPOWR" || t=="NAHAND" || t=="NARADR" || (t=="NAWEAP" && w.frame>5000))) {
        s-=6*dist(c+Pos{1,1},w.coast());
    }
    if(t=="NAPOWR" && w.resource().valid() && !w.count("NAREFN"))
        s-=5*dist(c+Pos{1,1},w.resource());
    if(w.besieged() && (t=="NAHAND" || t=="NAWEAP" || t=="NARADR")) {
        double forward=(c.x+2-ctx.base.x)*ctx.gx+(c.y+1-ctx.base.y)*ctx.gy;
        s-=3.5*forward;
    }
    if(w.mode==Mega && (t=="NALASR" || (t=="NAFLAK" && w.korea()))) {
        int groups=0;
        for(const Unit& b:w.buildings) if(b.type=="CAOILD" && d2(b.p,c)<32) ++groups;
        if(groups) s+=175+groups*25;
        for(const Unit& b:w.buildings) if(b.type==t && d2(b.p,c)<156) s-=270;
    }
    if(w.mode==Mega && t=="NAHAND" && w.count("NAHAND") && d2(c,w.center)<25*25) s+=270;
    if(w.mode==Naval && d2(c,w.home)>32*32) {
        if(t=="NAREFN" && w.count("NAREFN")>=2) s+=140;
        else if(t=="NANRCT" || t=="NAINDP") s+=125;
        else if(t!="NAYARD") s-=125;
    }
    if(t!="NAREFN" && t!="NAYARD") {
        for(Pos r:ctx.refineries) if(d2(c,r+Pos{4,1})<8) s-=30;
    }
    double me = enemyMin(w, c);
    if (def) {
        if (me < 4.0) s -= 4.0 * (4.0 - me);
    } else if (!shipyard(t)) {
        if (me < 10.0) s -= 2.0 * (10.0 - me);
    }
    return s;
}

inline void Site::placePhase(World& w, const Ctx& ctx) {
    unordered_map<SV, vector<const Action*>> groups;
    for (const Action& a : w.actions) {
        if (a.kind == "place" && a.p.valid() && !a.cat.empty()) groups[a.cat].push_back(&a);
    }
    unordered_map<SV, const Prod*> readyProd;
    for (const Prod& q : w.prod) {
        if (!isReady(q) || !oneOf(q.cat,{"building","defense"})) continue;
        if (!readyProd.count(q.cat)) readyProd[q.cat] = &q;
    }
    unordered_set<string> seen;
    for (const auto& kv : readyProd) {
        string key(kv.first);
        seen.insert(key);
        auto& t = readyTrack[key];
        if (t.type != string(kv.second->type)) {
            t = ReadyTrack{};
            t.type = string(kv.second->type);
        }
        t.age++;
    }
    for (auto it = readyTrack.begin(); it != readyTrack.end();) {
        if (!seen.count(it->first)) it = readyTrack.erase(it);
        else ++it;
    }

    unordered_set<SV> issuedCats;
    for (auto& kv : groups) {
        SV cat = kv.first;
        auto& list = kv.second;
        const Action* pick = nullptr;
        double best = -1e18;
        for (const Action* a : list) {
            if (!a->p.valid()) continue;
            if(w.mode==Mega && w.frame<5350 && a->type=="NALASR" && d2(a->p,w.center)>25*25) continue;
            double s = scorePlace(w, ctx, *a);
            auto it = badPlace.find(a->p.key());
            if (it != badPlace.end() && it->second > w.tick) s -= 80.0;
            s += jitter(a->p.key());
            if (s > best) {
                best = s;
                pick = a;
            }
        }
        if (!pick) continue;
        if (w.issue(*pick)) {
            issuedCats.insert(cat);
            auto& t = readyTrack[string(cat)];
            if (t.type.empty()) t.type = string(pick->type);
            if (t.type == string(pick->type)) {
                if (t.lastKey == pick->p.key()) t.attempts++;
                else {
                    t.attempts = 1;
                    t.lastKey = pick->p.key();
                }
                t.lastIssue = w.tick;
                t.totalIssues++;
                t.noCand = 0;
            }
        }
    }

    for (const auto& kv : readyProd) {
        SV cat = kv.first;
        auto& t = readyTrack[string(cat)];
        if (issuedCats.count(cat)) {
            if (t.attempts >= 2 && t.lastKey >= 0) badPlace[t.lastKey] = w.tick + 10;
            if (t.attempts >= 3 || t.totalIssues >= 4 || t.age >= 6) tryRecover(w, ctx, t, true);
            continue;
        }
        auto git = groups.find(cat);
        if (git != groups.end() && !git->second.empty()) continue;
        t.noCand++;
        tryRecover(w, ctx, t, false);
    }
}

inline void Site::tryRecover(World& w, const Ctx& ctx, ReadyTrack& t, bool hadCands) {
    if (hadCands) {
        if (t.moved < 2 && t.totalIssues >= 3) {
            int mv = moveBlockers(w, ctx, 1);
            t.moved += mv;
        }
        bool cancel = (t.totalIssues >= 5 && t.age >= 5) || t.age >= 12;
        if (cancel && !t.type.empty() && w.control("cancel", t.type)) {
            t.age = 0;
            t.noCand = 0;
            t.attempts = 0;
            t.totalIssues = 0;
            t.moved = 0;
            t.lastKey = -1;
            t.lastIssue = w.tick;
        }
        return;
    }
    if (t.moved < 4) {
        int mv = moveBlockers(w, ctx, w.limit >= 16 ? 2 : 1);
        t.moved += mv;
    }
    bool cancel = t.noCand >= 3 || t.age >= 10;
    if (cancel && !t.type.empty() && w.control("cancel", t.type)) {
        t.age = 0;
        t.noCand = 0;
        t.attempts = 0;
        t.totalIssues = 0;
        t.moved = 0;
        t.lastKey = -1;
        t.lastIssue = w.tick;
    }
}

inline int Site::moveBlockers(World& w, const Ctx& ctx, int maxN) {
    if (maxN <= 0 || int(w.orders.size()) >= w.limit) return 0;
    vector<const Unit*> cands;
    for (const Unit& u : w.units) {
        if (miner(u.type) || u.building || u.deployed) continue;
        if (u.air() || u.sea()) continue;
        if (!u.target.empty()) continue;
        if (!idleMission(u.mission)) continue;
        if (!u.cap("move")) continue;
        if (w.actors.count(u.id) || !w.free(u)) continue;
        double db = dist(u.p, ctx.base);
        if (db > 8.0) continue;
        cands.push_back(&u);
    }
    if (cands.empty()) return 0;
    sort(cands.begin(), cands.end(), [&](const Unit* a, const Unit* b) {
        return dist(a->p, ctx.base) < dist(b->p, ctx.base);
    });

    vector<Pos> ring;
    for (Pos p : w.samples) {
        if (!p.valid()) continue;
        double db = dist(p, ctx.base);
        if (db < 7.0 || db > 14.0) continue;
        if (spaceWeight(w, p) < 0.9) continue;
        if (resCell[p.key()]) continue;
        bool occ = false;
        for (const Unit& u : w.units) {
            if (d2(u.p, p) <= 1) {
                occ = true;
                break;
            }
        }
        if (occ) continue;
        for (const Unit& b : w.buildings) {
            if (d2(b.p, p) <= 2) {
                occ = true;
                break;
            }
        }
        if (occ) continue;
        ring.push_back(p);
    }
    if (ring.empty()) return 0;

    unordered_set<int> used;
    int moved = 0;
    for (const Unit* up : cands) {
        if (moved >= maxN || int(w.orders.size()) >= w.limit) break;
        const Unit& u = *up;
        Pos best{-1, -1};
        double bs = -1e18;
        for (Pos p : ring) {
            if (used.count(p.key())) continue;
            double db = dist(p, ctx.base);
            double ux = db > 0.5 ? (p.x - ctx.base.x) / db : 0.0;
            double uy = db > 0.5 ? (p.y - ctx.base.y) / db : 0.0;
            double dotG = ux * ctx.gx + uy * ctx.gy;
            double sc = -0.9 * fabs(db - 9.5) - 1.0 * max(0.0, dotG) - 0.8 * resNearCount(w, p, 1) - 0.35 * dist(u.p, p);
            if (sc > bs) {
                bs = sc;
                best = p;
            }
        }
        if (!best.valid() || !w.free(u)) continue;
        bool ok = false;
        if (u.cap("march")) ok=w.march(u,best);
        if (!ok) {
            const Action* bm = nullptr;
            double bd = 1e18;
            for (const Action* a : w.forUnit(u)) {
                if (a->kind != "move" || !a->p.valid()) continue;
                double dd = d2(a->p, best);
                if (dd < bd) {
                    bd = dd;
                    bm = a;
                }
            }
            if (bm && w.free(u)) ok = w.issue(*bm);
        }
        if (ok) {
            used.insert(best.key());
            ++moved;
        }
    }
    return moved;
}

inline Pos Site::findOpenNear(const World& w, Pos center, int r) const {
    Pos best{-1, -1};
    double bs = -1e18;
    if (!center.valid()) return best;
    for (int dx = -r; dx <= r; ++dx) {
        for (int dy = -r; dy <= r; ++dy) {
            Pos p{center.x + dx, center.y + dy};
            if (!p.valid()) continue;
            double d = sqrt(double(dx * dx + dy * dy));
            if (d < 0.5) continue;
            double sp = spaceWeight(w, p);
            if (sp < 0.9) continue;
            if (resCell[p.key()]) continue;
            double sc = 2.0 * sp - 0.15 * d;
            if (sc > bs) {
                bs = sc;
                best = p;
            }
        }
    }
    return best;
}

inline void Site::harvestPhase(World& w, const Ctx& ctx) {
    int maxIss = w.limit <= 4 ? 1 : (w.limit <= 16 ? 2 : 3);
    int issued = 0;
    for (const Unit& u : w.units) {
        if (!miner(u.type) || u.building) continue;
        if (u.air() || u.sea()) continue;
        auto& t = harv[u.uid];
        t.lastSeen = w.tick;
        bool moved = !t.last.valid() || !(t.last == u.p);
        if (moved) {
            t.still = 0;
            t.cargoStable = 0;
            t.stuckRounds = 0;
        } else {
            t.still++;
        }
        t.last = u.p;
        t.pos = u.p;
        bool cargoChanged = false;
        if (u.cargo >= 0) {
            if (t.lastCargo >= 0 && u.cargo != t.lastCargo) cargoChanged = true;
            t.lastCargo = u.cargo;
        }
        if (cargoChanged) {
            t.cargoStable = 0;
            t.stuckRounds = 0;
        } else if (!moved) {
            t.cargoStable++;
        }

        const int FULL = (u.type == "HARV") ? 40 : 20;
        bool fullCargo = (u.cargo >= FULL) || (u.cargo < 0 && u.mission == "Unload");
        bool missionHarvest = u.mission == "Harvest";
        bool missionUnload = u.mission == "Unload";
        bool idle = idleMission(u.mission);
        bool fighting = !u.target.empty();
        int sinceIssue = w.tick - t.lastIssue;

        // Intercept a long detour on the outbound leg only. Keep unload
        // reservations and partially filled miners on their native missions.
        if(w.mode==Battle && missionHarvest && u.dest.valid() && u.moving && u.cargo<8 &&
           !fighting && sinceIssue>=26 && w.cell(u.dest).height>=0 && w.cell(u.p).height>=0 &&
           abs(w.cell(u.dest).height-w.cell(u.p).height)>2 && w.cell(u.p).height>=w.cell(w.home).height-1) {
            int h=w.cell(u.p).height;
            double bs=1e6; Pos target;
            for(Pos p:w.samples) {
                const Cell& c=w.cell(p);
                if(c.kind!=5 || c.blocked || abs(h-c.height)>1 || d2(p,u.p)>28*28) continue;
                double s=dist(u.p,p)-min(300,c.ore)*.012-(c.gems?10:0);
                if(s<bs) {bs=s;target=p;}
            }
            if(target.valid() && d2(u.p,target)>3 && w.march(u,target)) {
                t.lastIssue=w.tick; ++issued; continue;
            }
        }
        bool need = false;
        if (fighting) need = false;
        else if (missionUnload) {
            if (t.cargoStable >= 20 && t.still >= 20 && sinceIssue >= 20) need = true;
        } else if (idle) {
            need = true;
        } else if (missionHarvest) {
            int lim = fullCargo ? 12 : 8;
            if (t.cargoStable >= lim && t.still >= lim && sinceIssue >= lim) need = true;
        } else if (u.mission == "Move") {
            if (t.still >= 8 && sinceIssue >= 8) need = true;
        } else {
            if (t.cargoStable >= 14 && t.still >= 14 && sinceIssue >= 14) need = true;
        }
        if (!need || sinceIssue < 2) continue;
        if (issued >= maxIss || int(w.orders.size()) >= w.limit) break;
        if (!w.free(u)) continue;
        if (dispatchHarv(w, u, t, ctx)) ++issued;
    }
    if ((w.tick & 63) == 0) {
        for (auto it = harv.begin(); it != harv.end();) {
            if (it->second.lastSeen < w.tick - 240) it = harv.erase(it);
            else ++it;
        }
    }
}

inline bool Site::dispatchHarv(World& w, const Unit& u, HarvTrack& t, const Ctx& ctx) {
    const Action* best = nullptr;
    double bs = -1e18;
    int bkey = -1;
    for (const Action* a : w.forUnit(u)) {
        if (a->kind != "harvest" || !a->p.valid()) continue;
        Pos p = a->p;
        int k = p.key();
        const Cell& c = w.cell(p);
        bool gem = c.gems || resCell[k] == 2;
        double val = gem ? 55.0 : (c.ore > 0 ? double(clamp(c.ore, 20, 45)) : 25.0);
        if (gem) val *= 1.55;
        double d = dist(u.p, p);
        double s = val / (d + 4.0);
        if(w.mode==Battle && c.height>=0 && w.cell(u.p).height>=0 && abs(c.height-w.cell(u.p).height)>2) s*=.04;
        double sd = dist(p, ctx.base);
        if (sd > 22.0) s /= (1.0 + 0.012 * (sd - 22.0));
        auto bo = badOre.find(k);
        if (bo != badOre.end() && bo->second > w.tick) s *= 0.30;
        int shared = 0;
        for (const auto& kv : harv) {
            if (kv.first != u.uid && kv.second.targetKey == k) ++shared;
        }
        if (shared) s *= 0.55;
        double de = enemyMin(w, p);
        if (de < 5.0) s *= 0.15;
        else if (de < 10.0) s *= 0.45;
        if (s > bs) {
            bs = s;
            best = a;
            bkey = k;
        }
    }
    if (best) {
        if (!w.free(u)) return false;
        int prev = t.targetKey;
        Action chosen = *best;
        if (!w.issue(chosen)) return false;
        if (bkey == prev && t.stuckRounds > 0) badOre[bkey] = w.tick + 48;
        t.targetKey = bkey;
        t.lastIssue = w.tick;
        t.stuckRounds++;
        return true;
    }
    return fallbackMove(w, u, t, ctx);
}

inline bool Site::fallbackMove(World& w, const Unit& u, HarvTrack& t, const Ctx& ctx) {
    const int FULL = (u.type == "HARV") ? 40 : 20;
    bool full = u.cargo >= FULL;
    Pos target{-1, -1};
    if (full) {
        Pos rp{-1, -1};
        double bd = 1e18;
        for (const Unit* b : ctx.blds) {
            if (!isRefinery(b->type)) continue;
            double dd = double(d2(u.p, b->p));
            if (dd < bd) {
                bd = dd;
                rp = b->p;
            }
        }
        if (rp.valid()) target = findOpenNear(w, rp, 4);
    } else {
        double dO, dG;
        Pos nr;
        resNearest(w, u.p, dO, dG, nr);
        if (dO > 1e8 && dG > 1e8) return false;
        target = findOpenNear(w, nr, 5);
        if (!target.valid()) target = nr;
    }
    if (!target.valid() || !w.free(u)) return false;
    bool ok = false;
    if (u.cap("march")) ok = w.march(u, target);
    if (ok) {
        t.targetKey = target.key();
        t.lastIssue = w.tick;
        t.stuckRounds++;
    }
    return ok;
}

inline void Site::run(World& w) {
    ensure();
    learn(w);
    Ctx ctx = context(w);
    placePhase(w, ctx);
    harvestPhase(w, ctx);
    if ((w.tick & 63) == 0) {
        for (auto it = badOre.begin(); it != badOre.end();) {
            if (it->second < w.tick) it = badOre.erase(it);
            else ++it;
        }
        for (auto it = badPlace.begin(); it != badPlace.end();) {
            if (it->second < w.tick) it = badPlace.erase(it);
            else ++it;
        }
    }
}

}
