// econ.h - build orders, building placement, unit production (battle / meatgrind / naval).
// MW-specific build list lives in mw.h (mwBuildNext / mwProduce).
#pragma once
#include "common.h"

namespace bot {

// ---- placement --------------------------------------------------------------
inline std::vector<std::pair<int, int>> g_oreNearBase;  // ore cells near my start (from embedded map)

inline void initOre() {
    g_oreNearBase.clear();
    if (!W.grid.ok) return;
    for (int y = std::max(0, W.myY - 30); y < std::min(W.grid.H, W.myY + 31); ++y)
        for (int x = std::max(0, W.myX - 30); x < std::min(W.grid.W, W.myX + 31); ++x)
            if (W.grid.k(x, y) == 5) g_oreNearBase.push_back({x, y});
}

inline int oreDensity(int x, int y, int r) {
    int n = 0;
    for (auto& p : g_oreNearBase)
        if (dist2(p.first, p.second, x, y) <= r * r) ++n;
    return n;
}

inline std::pair<int, int> g_coast{-1, -1};      // reachable land spot 1 near a 4x4 water block (scout / creep target)
inline std::pair<int, int> g_coast2{-1, -1};     // reachable land spot 2
inline std::vector<std::pair<int, int>> g_spots; // up to 4 scout spots that jointly reveal a 4x4 water block
inline std::pair<int, int> g_coastWater{-1, -1}; // water cell of that block
inline void initCoast() {
    g_coast = {-1, -1};
    g_coast2 = {-1, -1};
    g_spots.clear();
    g_coastWater = {-1, -1};
    if (!W.grid.ok) return;
    int Wd = W.grid.W, Ht = W.grid.H;
    auto pass = [&](int x, int y) {
        int k = W.grid.k(x, y);
        return k >= 0 && k != 2 && k != 3 && k != 4 && k != 6;
    };
    int sx = W.myX, sy = W.myY;
    if (!pass(sx, sy)) {
        double bd = 1e18; int bx = -1, by = -1;
        for (int y = std::max(0, sy - 12); y < std::min(Ht, sy + 13); ++y)
            for (int x = std::max(0, sx - 12); x < std::min(Wd, sx + 13); ++x)
                if (pass(x, y)) {
                    double d = dist2(x, y, sx, sy);
                    if (d < bd) { bd = d; bx = x; by = y; }
                }
        if (bx < 0) return;
        sx = bx; sy = by;
    }
    // 4-connected reachable walkable land (beach/cliff/water excluded)
    std::vector<int8_t> reach(Wd * Ht, 0);
    std::deque<std::pair<int, int>> q;
    reach[sy * Wd + sx] = 1;
    q.push_back({sx, sy});
    static const int dxs[4] = {1, -1, 0, 0}, dys[4] = {0, 0, 1, -1};
    while (!q.empty()) {
        auto [x, y] = q.front(); q.pop_front();
        for (int i = 0; i < 4; ++i) {
            int nx = x + dxs[i], ny = y + dys[i];
            if (nx < 1 || ny < 1 || nx >= Wd - 1 || ny >= Ht - 1) continue;
            if (reach[ny * Wd + nx] || !pass(nx, ny)) continue;
            reach[ny * Wd + nx] = 1;
            q.push_back({nx, ny});
        }
    }
    auto losClear = [&](int x0, int y0, int x1, int y1) {
        int dx = x1 - x0, dy = y1 - y0;
        int n = std::max(std::abs(dx), std::abs(dy)) * 4;
        for (int i = 1; i < n; ++i) {
            double t = (double)i / n;
            int ix = (int)std::lround(x0 + dx * t), iy = (int)std::lround(y0 + dy * t);
            int k = W.grid.k(ix, iy);
            if (k == 3 || k == 4) return false;
        }
        return true;
    };
    // find a 4x4 all-water block near base plus TWO reachable land scout spots whose sight (radius ~5, no cliff LOS)
    // jointly covers all 16 cells of the block
    double bestScore = 1e18;
    int bbx = -1, bby = -1, bsx = -1, bsy = -1, btx = -1, bty = -1;
    for (int y = 1; y < Ht - 4; ++y)
        for (int x = 1; x < Wd - 4; ++x) {
            bool allW = true;
            for (int dy = 0; dy < 4 && allW; ++dy)
                for (int dx = 0; dx < 4; ++dx)
                    if (W.grid.k(x + dx, y + dy) != 2) { allW = false; break; }
            if (!allW) continue;
            double bd = std::hypot(x + 1.5 - W.myX, y + 1.5 - W.myY);
            if (bd > 36) continue;
            struct Spot { int px, py, mask; };
            std::vector<Spot> cs;
            for (int py = std::max(1, y - 6); py <= std::min(Ht - 2, y + 9); ++py)
                for (int px = std::max(1, x - 6); px <= std::min(Wd - 2, x + 9); ++px) {
                    if (!reach[py * Wd + px]) continue;
                    int mask = 0, bit = 0;
                    for (int dy = 0; dy < 4; ++dy)
                        for (int dx = 0; dx < 4; ++dx, ++bit) {
                            int cx = x + dx, cy = y + dy;
                            double d2 = (double)(cx - px) * (cx - px) + (double)(cy - py) * (cy - py);
                            if (d2 <= 26.2 && losClear(px, py, cx, cy)) mask |= (1 << bit);
                        }
                    if (mask) cs.push_back({px, py, mask});
                }
            for (size_t i = 0; i < cs.size(); ++i)
                for (size_t j = i; j < cs.size(); ++j) {
                    if ((cs[i].mask | cs[j].mask) != 0xFFFF) continue;
                    double d1 = std::hypot(cs[i].px - W.myX, cs[i].py - W.myY);
                    double d2 = std::hypot(cs[j].px - W.myX, cs[j].py - W.myY);
                    double sep = std::hypot(cs[i].px - cs[j].px, cs[i].py - cs[j].py);
                    double sc = bd + 0.10 * (d1 + d2) + 0.20 * sep;
                    if (sc < bestScore) {
                        bestScore = sc; bbx = x; bby = y;
                        bsx = cs[i].px; bsy = cs[i].py;
                        btx = cs[j].px; bty = cs[j].py;
                    }
                }
        }
    if (bsx >= 0 && std::hypot(bbx + 1.5 - W.myX, bby + 1.5 - W.myY) > 1e9) {
        // too far to creep reliably: use nearest reachable shoreline land cell instead
        double bd = 1e18; int fx = -1, fy = -1;
        for (int y = 1; y < Ht - 1; ++y)
            for (int x = 1; x < Wd - 1; ++x) {
                if (!reach[y * Wd + x]) continue;
                bool shore = false;
                for (int dy = -2; dy <= 2 && !shore; ++dy)
                    for (int dx = -2; dx <= 2; ++dx)
                        if (W.grid.k(x + dx, y + dy) == 2) { shore = true; break; }
                if (!shore) continue;
                double d = std::hypot(x - W.myX, y - W.myY);
                if (d < bd) { bd = d; fx = x; fy = y; }
            }
        if (fx >= 0) {
            g_coast = {fx, fy};
            double s2 = 1e18; int sx2 = fx, sy2 = fy;
            for (int y = 1; y < Ht - 1; ++y)
                for (int x = 1; x < Wd - 1; ++x) {
                    if (!reach[y * Wd + x]) continue;
                    double sep = std::hypot(x - fx, y - fy);
                    if (sep < 3.0 || sep > 7.0) continue;
                    bool shore = false;
                    for (int dy = -2; dy <= 2 && !shore; ++dy)
                        for (int dx = -2; dx <= 2; ++dx)
                            if (W.grid.k(x + dx, y + dy) == 2) { shore = true; break; }
                    if (!shore) continue;
                    double d = std::hypot(x - W.myX, y - W.myY) + std::abs(sep - 4.0);
                    if (d < s2) { s2 = d; sx2 = x; sy2 = y; }
                }
            g_coast2 = {sx2, sy2};
            g_spots = {g_coast, g_coast2};
            for (int dy = -1; dy <= 1; ++dy)
                for (int dx = -1; dx <= 1; ++dx)
                    if (W.grid.k(fx + dx, fy + dy) == 2) g_coastWater = {fx + dx, fy + dy};
            return;
        }
    }
    if (bsx >= 0) {
        g_coast = {bsx, bsy};
        g_coast2 = {btx, bty};
        g_spots = {g_coast, g_coast2};
        int wd = 1 << 30;
        for (int dy = 0; dy < 4; ++dy)
            for (int dx = 0; dx < 4; ++dx) {
                int d = dist2(bsx, bsy, bbx + dx, bby + dy);
                if (d < wd) { wd = d; g_coastWater = {bbx + dx, bby + dy}; }
            }
        return;
    }
    // fallback: nearest own-land cell adjacent to a large water component
    double best = 1e18;
    for (int y = 1; y < Ht - 1; ++y)
        for (int x = 1; x < Wd - 1; ++x) {
            if (W.grid.landC(x, y) != W.myComp) continue;
            double d = dist(x, y, W.myX, W.myY);
            if (d >= best) continue;
            for (int dy = -1; dy <= 1; ++dy)
                for (int dx = -1; dx <= 1; ++dx) {
                    int wc = W.grid.waterC(x + dx, y + dy);
                    if (wc >= 0 && W.grid.waterSize[wc] > 400) {
                        best = d;
                        g_coast = {x, y};
                        g_coast2 = {x, y};
                        g_coastWater = {x + dx, y + dy};
                    }
                }
        }
}

inline bool haveCoastalBld(const Ctx& c) {
    if (g_coast.first < 0) return true;
    for (const auto& b : c.blds)
        if (dist(b.x, b.y, g_coast.first, g_coast.second) <= 15.0) return true;
    return false;
}

inline std::pair<int, int> enemyDir() {
    if (W.enemyStarts.empty()) return {W.myX, W.myY};
    return W.enemyStarts[std::min<int>(W.enemyIdx, (int)W.enemyStarts.size() - 1)];
}

// choose best place candidate for the ready building type
inline const Act* choosePlacement(const Ctx& c, const std::string& type) {
    const Act* best = nullptr;
    double bestS = 1e18;
    int cx = c.cyX >= 0 ? c.cyX : W.myX, cy = c.cyY >= 0 ? c.cyY : W.myY;
    auto [ex, ey] = enemyDir();
    double edx = ex - cx, edy = ey - cy;
    double el = std::sqrt(edx * edx + edy * edy);
    if (el < 1) el = 1;
    edx /= el;
    edy /= el;
    bool isRef = type == "NAREFN";
    bool isDef = type == "TESLA" || type == "NALASR" || type == "NAFLAK" || type == "NABNKR";
    bool isYard = type == "NAYARD";
    for (const auto& a : c.acts) {
        if (a.kind != "place" || a.type != type) continue;
        double s = 0;
        double d = dist(a.x, a.y, cx, cy);
        bool onOre = W.grid.ok && W.grid.k(a.x, a.y) == 5;
        if (isRef) {
            // close to dense ore, not on it
            double bestOre = 99;
            int dens = 0;
            for (auto& p : g_oreNearBase) {
                double od = dist(p.first, p.second, a.x, a.y);
                if (od < bestOre) bestOre = od;
                if (od < 6) ++dens;
            }
            s = bestOre * 3 - std::min(dens, 30) * 0.5 + d * 0.3;
            if (onOre) s += 6;
        } else if (isDef) {
            double px = cx + edx * 7, py = cy + edy * 7;
            s = dist(a.x, a.y, (int)px, (int)py);
        } else if (isYard) {
            s = d;
            if (g_coast.first >= 0) s = d * 0.5 + dist(a.x, a.y, g_coast.first, g_coast.second) * 0.5;
        } else if (W.islandMap && g_coast.first >= 0 && cnt(c, "NAYARD") == 0 && !inProd(c, "NAYARD") && type != "NAREFN") {
            // build creep toward the coast so the shipyard can be placed
            s = dist(a.x, a.y, g_coast.first, g_coast.second);
            if (onOre) s += 4;
        } else {
            // compact but keep some spacing; prefer behind CY (away from enemy) for power
            double along = (a.x - cx) * edx + (a.y - cy) * edy;
            s = std::abs(d - 5.0);
            if (type == "NAPOWR" || type == "NATECH" || type == "NANRCT") s += along * 0.4;
            else s -= along * 0.2;
            if (onOre) s += 8;
            // avoid ore fields in general
            s += oreDensity(a.x, a.y, 2) * 1.5;
        }
        // deterministic jitter
        s += ((a.x * 31 + a.y * 17) % 7) * 0.01;
        if (s < bestS) { bestS = s; best = &a; }
    }
    return best;
}

inline std::unordered_map<std::string, int> g_readySince;   // type -> tick first seen ready w/o placement
inline std::unordered_map<std::string, int> g_blockedUntil;  // type -> frame until which we do not queue it
inline bool blocked(const Ctx& c, const std::string& t) {
    auto it = g_blockedUntil.find(t);
    return it != g_blockedUntil.end() && c.frame < it->second;
}
inline void placeReady(Ctx& c, OrderBook& ob) {
    for (const auto& p : c.prod) {
        if (p.state != "ready") continue;
        if (p.cat != "building" && p.cat != "defense") continue;
        if (ob.usedLane.count(p.cat)) continue;
        const Act* a = choosePlacement(c, p.type);
        if (a) {
            ob.pushAct(*a, true);
            g_readySince.erase(p.type);
            continue;
        }
        auto it = g_readySince.find(p.type);
        if (it == g_readySince.end()) { g_readySince[p.type] = c.tick; continue; }
        int waitT = (p.type == "NAYARD") ? 120 : 20;
        if (c.tick - it->second > waitT) {
            for (const auto& ac : c.acts)
                if (ac.kind == "cancel" && ac.type == p.type && ac.cat == p.cat) {
                    if (ob.pushAct(ac, true)) {
                        g_blockedUntil[p.type] = c.frame + (p.type == "NAYARD" ? 400 : 2000);
                        g_readySince.erase(p.type);
                    }
                    break;
                }
        }
    }
}

// ---- power ------------------------------------------------------------------
inline int powerSurplus(const Ctx& c) { return c.powerOut - c.powerDrain; }

inline int buildingDrain(const std::string& t) {
    static const std::unordered_map<std::string, int> m = {
        {"NAREFN", 50}, {"NAHAND", 10}, {"NAWEAP", 25}, {"NARADR", 50}, {"NATECH", 100}, {"NAYARD", 20},
        {"NADEPT", 20}, {"TESLA", 75}, {"NAFLAK", 50}, {"NAMISL", 200}, {"NAIRON", 200}, {"NAINDP", 200}};
    auto it = m.find(t);
    return it == m.end() ? 0 : it->second;
}

// ---- building lists per mode ------------------------------------------------
// Returns next building type to queue (empty = none).
inline std::string landBuildNext(const Ctx& c) {
    int nPow = cnt(c, "NAPOWR"), nRef = cnt(c, "NAREFN"), nBar = cnt(c, "NAHAND"), nWf = cnt(c, "NAWEAP");
    int nRad = cnt(c, "NARADR"), nTech = cnt(c, "NATECH"), nDep = cnt(c, "NADEPT");
    int surplus = powerSurplus(c);
    auto need = [&](const std::string& t) -> std::string {
        if (surplus - buildingDrain(t) < 0 && canProduce(c, "NAPOWR")) return "NAPOWR";
        return t;
    };
    if (nPow == 0) return "NAPOWR";
    if (nRef == 0) return need("NAREFN");
    if (nBar == 0) return need("NAHAND");
    if (nWf == 0) return need("NAWEAP");
    if (nRef < 2) return need("NAREFN");
    if (surplus < 60) return "NAPOWR";
    if (nRad == 0) return need("NARADR");
    if (nWf < 2 && c.credits > 1200) return need("NAWEAP");
    if (W.mode == Mode::Meat && nDep == 0 && c.credits > 1500) return need("NADEPT");
    if (nRef < 3 && c.frame > 12000 && c.credits < 3000) return need("NAREFN");
    if (W.mode == Mode::Battle && nTech == 0 && c.credits > 2500 && c.frame > 15000) return need("NATECH");
    if (surplus < 120 && c.frame > 9000) return "NAPOWR";
    if (nWf < 3 && c.credits > 4000 && c.frame > 20000) return need("NAWEAP");
    if (W.mode == Mode::Battle && nTech > 0 && cnt(c, "NAMISL") == 0 && c.credits > 6000) return need("NAMISL");
    if (nRef < 4 && c.frame > 30000 && c.credits < 2500) return need("NAREFN");
    if (nBar < 2 && c.credits > 5000) return need("NAHAND");
    return "";
}

inline std::string navalBuildNext(const Ctx& c) {
    int nPow = cnt(c, "NAPOWR"), nRef = cnt(c, "NAREFN"), nBar = cnt(c, "NAHAND"), nWf = cnt(c, "NAWEAP");
    int nRad = cnt(c, "NARADR"), nTech = cnt(c, "NATECH"), nYard = cnt(c, "NAYARD");
    int surplus = powerSurplus(c);
    auto need = [&](const std::string& t) -> std::string {
        if (surplus - buildingDrain(t) < 0 && canProduce(c, "NAPOWR")) return "NAPOWR";
        return t;
    };
    if (nPow == 0) return "NAPOWR";
    if (nRef == 0) return need("NAREFN");
    if (nBar == 0) return need("NAHAND");
    if (nYard == 0) {
        if (!haveCoastalBld(c) && cnt(c, "NAPOWR") < 6 && canProduce(c, "NAPOWR")) return "NAPOWR";
        return need("NAYARD");
    }
    if (nWf == 0) return need("NAWEAP");
    if (nRad == 0) return need("NARADR");
    if (surplus < 60) return "NAPOWR";
    if (nRef < 2) return need("NAREFN");
    if (nTech == 0) return need("NATECH");
    if (surplus < 120) return "NAPOWR";
    if (nYard < 2 && c.credits > 1500) return need("NAYARD");
    if (nRef < 3 && c.frame > 15000 && c.credits < 3000) return need("NAREFN");
    if (nYard < 3 && c.credits > 4000) return need("NAYARD");
    return "";
}

}  // namespace bot
