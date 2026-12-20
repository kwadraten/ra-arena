// army.h - intel memory, targeting and land army control.
#pragma once
#include "common.h"

namespace bot {

// visible-cell grid for this tick (from exploredTerrain); -1 unknown, 0 not visible, 1 visible
inline std::vector<int8_t> g_vis;
inline bool g_visValid = false;

inline void buildVis(const Ctx& c) {
    g_visValid = false;
    if (!W.grid.ok) return;
    const auto& rows = (*c.view)["exploredTerrain"];
    if (!rows.is_array()) return;
    g_vis.assign(W.grid.W * W.grid.H, -1);
    for (const auto& row : rows.array()) {
        int y = (int)row["y"].integer(-1), x0 = (int)row["x"].integer(-1);
        if (y < 0 || y >= W.grid.H || x0 < 0) continue;
        auto cells = row["cells"].string();
        for (size_t i = 0; i < cells.size(); ++i) {
            int x = x0 + (int)i;
            if (x >= W.grid.W) break;
            char ch = cells[i];
            int8_t v = -1;
            if (ch >= 'g' && ch <= 'r') v = 1;
            else if ((ch >= '0' && ch <= '9') || ch == 'a' || ch == 'b') v = 0;
            g_vis[y * W.grid.W + x] = v;
        }
    }
    g_visValid = true;
}
inline bool cellVisible(int x, int y) {
    if (!g_visValid || !W.grid.in(x, y)) return false;
    return g_vis[y * W.grid.W + x] == 1;
}

inline void updateIntel(const Ctx& c) {
    for (const auto& e : c.enemies) {
        if (e.cat == "building") {
            W.enemyBlds[{e.x, e.y}] = KnownBld{e.type, e.x, e.y, c.tick};
        }
        if (e.cat == "aircraft") W.enemyAir = true;
        if (e.cat == "naval") W.enemyNavalSeen = c.tick;
    }
    // forget buildings whose cell is visible but not present now
    std::set<std::pair<int, int>> present;
    for (const auto& e : c.enemies)
        if (e.cat == "building") present.insert({e.x, e.y});
    for (auto it = W.enemyBlds.begin(); it != W.enemyBlds.end();) {
        if (!present.count(it->first) && cellVisible(it->first.first, it->first.second) && it->second.lastSeen != c.tick)
            it = W.enemyBlds.erase(it);
        else if (c.tick - it->second.lastSeen > 150)
            it = W.enemyBlds.erase(it);
        else
            ++it;
    }
    // enemy start reached & nothing there -> next candidate
    if (!W.enemyStarts.empty() && W.enemyIdx < (int)W.enemyStarts.size()) {
        auto [sx, sy] = W.enemyStarts[W.enemyIdx];
        bool anyBld = false;
        for (auto& kv : W.enemyBlds)
            if (dist2(kv.first.first, kv.first.second, sx, sy) < 20 * 20) anyBld = true;
        if (!anyBld && cellVisible(sx, sy)) {
            bool myUnitNear = false;
            for (const auto& u : c.units)
                if (dist2(u.x, u.y, sx, sy) < 6 * 6) myUnitNear = true;
            if (myUnitNear && W.enemyIdx + 1 < (int)W.enemyStarts.size()) W.enemyIdx++;
        }
    }
}

// --- target selection --------------------------------------------------------
inline int buildingPriority(const std::string& t) {
    // lower = more important
    if (t == "NAWEAP" || t == "GAWEAP" || t == "YAWEAP") return 1;
    if (t == "NACNST" || t == "GACNST" || t == "YACNST") return 2;
    if (t == "NAREFN" || t == "GAREFN" || t == "YAREFN") return 3;
    if (t == "NAHAND" || t == "GAPILE" || t == "YABRCK") return 4;
    if (t == "TESLA" || t == "NALASR" || t == "GAPILL" || t == "ATESLA" || t == "GAPRIS" || t == "YAGGUN") return 2;
    if (t == "NAPOWR" || t == "GAPOWR" || t == "YAPOWR" || t == "NANRCT") return 5;
    if (t == "CAOILD") return 6;
    return 5;
}

// pick a strategic target cell for the army (known enemy building nearest to (x,y), else enemy start)
inline std::pair<int, int> strategicTarget(int x, int y, int landComp) {
    double best = 1e18;
    std::pair<int, int> r{-1, -1};
    for (auto& kv : W.enemyBlds) {
        int bx = kv.first.first, by = kv.first.second;
        if (landComp >= 0 && W.grid.ok) {
            // must be reachable (some land cell within 3 in our component)
            auto n = W.grid.nearest(bx, by, 3, [&](int px, int py) { return W.grid.landC(px, py) == landComp; });
            if (!n) continue;
        }
        double d = dist(x, y, bx, by) + buildingPriority(kv.second.type) * 4;
        if (d < best) { best = d; r = {bx, by}; }
    }
    if (r.first >= 0) return r;
    if (!W.enemyStarts.empty()) return W.enemyStarts[std::min<int>(W.enemyIdx, (int)W.enemyStarts.size() - 1)];
    return {W.myX, W.myY};
}

// land-reachable nearby cell for marching (snaps target onto my land component)
inline std::pair<int, int> snapLand(int x, int y, int comp) {
    if (!W.grid.ok) return {x, y};
    auto n = W.grid.nearest(x, y, 8, [&](int px, int py) {
        return (comp < 0 ? W.grid.isLand(px, py) : W.grid.landC(px, py) == comp) && W.grid.interior(px, py) &&
               W.grid.k(px, py) != 5;
    });
    if (n) return *n;
    return {x, y};
}

struct AttackIndex {
    // (unit id) -> list of (target id, act index)
    std::unordered_map<std::string, std::vector<std::pair<std::string, int>>> m;
    void build(const Ctx& c) {
        for (int i = 0; i < (int)c.acts.size(); ++i) {
            const auto& a = c.acts[i];
            if (a.kind == "attack" && !a.target.empty()) m[a.unit].push_back({a.target, i});
        }
    }
    int find(const std::string& u, const std::string& t) const {
        auto it = m.find(u);
        if (it == m.end()) return -1;
        for (auto& p : it->second)
            if (p.first == t) return p.second;
        return -1;
    }
};

inline bool canHitAir(const std::string& t) { return t == "FLAKT" || t == "HTK" || t == "APOC" || t == "HYD" || t == "E2"; }
inline bool canHitGround(const std::string& t) { return t != "HTK_AAONLY"; }

// score an enemy as a target for unit u; lower is better; <0 means skip
inline double targetScore(const Obj& u, const Obj& e) {
    bool air = e.cat == "aircraft";
    if (air && !canHitAir(u.type)) return -1;
    if (e.cat == "naval" && !(u.type == "SUB" || u.type == "DRED" || u.type == "HYD" || u.type == "SQD" || u.type == "TTNK" || u.type == "HTNK" || u.type == "APOC")) return -1;
    if (u.type == "SUB" && e.cat != "naval") return -1;  // torpedoes only hit naval targets
    double d = dist(u.x, u.y, e.x, e.y);
    double s = d;
    int thr = enemyThreat(e);
    if (e.cat == "building") s += (thr > 0 ? 2 : 10);
    else s -= thr / 300.0;
    s -= (100 - e.hp) / 25.0;  // finish wounded
    // type preferences
    if ((u.type == "HTNK" || u.type == "APOC") && e.cat == "infantry") s += 3;
    if ((u.type == "FLAKT" || u.type == "E2") && e.cat == "vehicle") s += 2;
    if ((u.type == "FLAKT" || u.type == "HTK") && air) s -= 4;
    return s;
}

// --- generic group controller ------------------------------------------------
struct GroupCfg {
    int engageRange = 9;     // react to enemies within this distance of a unit
    bool landOnly = true;
    int comp = -1;           // land component restriction
};

// Command one unit: fight if enemies near, else march to (tx,ty).
inline void commandUnit(Ctx& c, OrderBook& ob, const AttackIndex& ai, const Obj& u, int tx, int ty, const GroupCfg& cfg,
                        bool attackMove = true) {
    if (!ob.objFree(u.id) || ob.full()) return;
    const Obj* best = nullptr;
    double bs = 1e18;
    for (const auto& e : c.enemies) {
        if (dist2(u.x, u.y, e.x, e.y) > cfg.engageRange * cfg.engageRange) continue;
        double s = targetScore(u, e);
        if (s < 0) continue;
        if (s < bs) { bs = s; best = &e; }
    }
    auto& m = W.mem[u.id];
    if (best) {
        int idx = ai.find(u.id, best->id);
        if (idx >= 0) {
            if (m.lastKind == "attack" && m.lastTarget == best->type + "@" + std::to_string(best->x) + "," + std::to_string(best->y) &&
                c.tick - m.lastOrderTick < 6)
                return;
            if (ob.pushAct(c.acts[idx], false)) {
                m.lastKind = "attack";
                m.lastTarget = best->type + "@" + std::to_string(best->x) + "," + std::to_string(best->y);
                m.lastOrderTick = c.tick;
                m.tx = best->x;
                m.ty = best->y;
            }
            return;
        }
        // no candidate: attack-march onto its position
        issueMarch(c, ob, u, best->x, best->y, true, 6);
        return;
    }
    if (tx >= 0) issueMarch(c, ob, u, tx, ty, attackMove, 15);
}

}  // namespace bot
