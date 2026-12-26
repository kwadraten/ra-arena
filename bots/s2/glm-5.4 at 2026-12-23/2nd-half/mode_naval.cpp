// taegeuk bot - navalwar mode hook (runs before econ/combat; may pre-claim units via Orders)
#include "bot.hpp"

#include <algorithm>
#include <climits>
#include <cmath>
#include <deque>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace bot {

void ensure_map_tables(World& w);

namespace {

constexpr int INF = 1000000000;

inline bool ground_kind(int k) { return k == 0 || k == 1 || k == 3 || k == 7; }
static const int16_t kTsunamiTrees[][2] = {
{40,105},{41,92},{41,93},{41,94},{41,105},{41,107},{47,91},{47,93},{48,90},{48,91},
{48,110},{49,112},{50,85},{50,110},{50,111},{51,84},{51,85},{52,84},{53,83},{57,111},
{58,110},{59,77},{59,79},{59,85},{59,110},{59,111},{60,76},{60,78},{61,110},{65,80},
{67,73},{68,73},{68,75},{69,73},{70,75},{71,108},{71,111},{72,88},{72,89},{72,108},
{72,110},{73,88},{73,91},{73,95},{73,96},{74,89},{74,90},{74,96},{74,98},{75,94},
{75,95},{81,141},{82,143},{82,144},{82,145},{83,49},{83,50},{83,144},{84,61},{85,47},
{85,61},{85,63},{85,148},{86,63},{86,149},{86,151},{87,42},{87,44},{87,149},{88,35},
{88,42},{89,34},{89,42},{90,36},{93,130},{93,131},{93,136},{93,149},{93,151},{94,131},
{94,151},{95,72},{95,73},{95,132},{96,66},{96,75},{96,131},{97,34},{97,132},{98,34},
{99,47},{99,128},{99,129},{100,39},{100,130},{101,39},{102,68},{102,69},{102,76},{103,74},
{104,73},{104,74},{105,73},{105,74},{108,125},{108,126},{109,52},{109,123},{109,125},{110,150},
{111,53},{111,150},{112,60},{112,149},{113,58},{113,59},{113,64},{113,127},{113,128},{113,151},
{114,57},{114,63},{115,57},{115,59},{115,63},{115,64},{115,125},{115,126},{116,57},{116,59},
{116,125},{117,63},{118,93},{118,104},{118,134},{119,92},{119,93},{119,94},{120,104},{120,105},
{121,107},{122,106},{123,137},{124,135},{124,136},{124,139},{125,93},{125,138},{126,91},{127,90},
{127,92},{128,90},{128,109},{129,88},{129,89},{130,110},{131,109},{132,111},{132,112},{133,112},
{136,79},{137,79},{138,80},{139,76},{139,118},{139,120},{140,78},{140,80},{140,113},{140,120},
{140,122},{141,77},{141,79},{142,122},{144,86},{144,92},{145,92},{145,110},{145,111},{145,113},
{146,101},{146,109},{146,112},{146,115},{147,94},{147,98},{147,111},{150,97},{150,98},{150,100},
{150,108},{150,110},{150,111},{151,95},{151,97},{151,110},
};

inline bool is_tree_object(const World& w, int x, int y) {
    static int8_t grid[kCells * kCells];
    static bool built = false;
    if (w.map != &kMaps[2]) return false;
    if (!built) {
        built = true;
        for (const auto& t : kTsunamiTrees) grid[t[1] * kCells + t[0]] = 1;
    }
    if (x < 0 || y < 0 || x >= kCells || y >= kCells) return false;
    return grid[y * kCells + x] != 0;
}
inline bool clear_ground(const World& w, int x, int y) {
    int k = w.kindAt(x, y);
    return (k == 0 || k == 1 || k == 7) && !is_tree_object(w, x, y);
}
inline bool walk_ground(const World& w, int x, int y) {
    return ground_kind(w.kindAt(x, y)) && !is_tree_object(w, x, y);
}
inline bool own_transport(const std::string& t) { return t == "LCRF" || t == "LST"; }
inline bool warship_type(const std::string& t) {
    return t == "DEST" || t == "AEGIS" || t == "CARRIER" || t == "DLPH" || t == "SUB" || t == "TYPH" ||
           t == "DRED" || t == "SQD" || t == "BSUB" || t == "HYD";
}
inline bool enemy_transport_type(const std::string& t) { return t == "SAPC" || t == "LCRF" || t == "LST"; }
inline bool ship_type(const std::string& t) { return warship_type(t) || enemy_transport_type(t); }
inline bool own_ship_unit(const Unit& u) { return u.cat == "naval" || warship_type(u.type) || own_transport(u.type); }
inline bool enemy_ship_unit(const Unit& u) { return !u.is_bld() && (u.cat == "naval" || ship_type(u.type)); }
inline bool board_unit_type(const std::string& t) {
    return t == "FV" || t == "ROBO" || t == "GGI" || t == "E1";
}
inline bool is_veh_board(const std::string& t) { return t == "FV" || t == "ROBO"; }

struct FieldCache {
    long key = 0;
    std::vector<int> d;
};
std::vector<FieldCache> gFieldCache;

// Terrain distance field from (tx,ty): obstruction-aware BFS using the static map table.
// water=true restricts to water cells (kind 2); else passable ground (0/1/3).
const std::vector<int>& get_field(World& w, int tx, int ty, int mode) {
    long key = (long)mode * 500000000L + (long)ty * kCells + tx;
    for (const FieldCache& f : gFieldCache)
        if (f.key == key) return f.d;
    if (gFieldCache.size() > 24) gFieldCache.clear();
    FieldCache fc;
    fc.key = key;
    fc.d.assign(kCells * kCells, INF);
    static std::vector<uint8_t> blocked;
    static long blockedStamp = -1;
    long stamp = (long)w.tick * 1000 + key % 1000;
    if (blockedStamp != (long)w.tick) {
        blockedStamp = (long)w.tick;
        blocked.assign(kCells * kCells, 0);
        for (const Unit& b : w.buildings) {
            int bw = 2, bh = 2;
            if (is_conyard(b.type)) { bw = 4; bh = 4; }
            else if (is_refinery(b.type)) { bw = 3; bh = 3; }
            else if (is_shipyard(b.type)) { bw = 4; bh = 4; }
            else if (is_war_factory(b.type)) { bw = 4; bh = 3; }
            else if (is_barracks(b.type) || is_power(b.type) || is_defense(b.type)) { bw = 2; bh = 2; }
            else if (is_radar(b.type) || b.type == "GATECH") { bw = 3; bh = 2; }
            else bw = 0;
            if (b.type == "NASAM" || b.type == "GACSAM" || b.type == "NAFLAK" || b.type == "YAGGUN") { bw = 2; bh = 2; }
            if (bw == 0) continue;
            for (int yy = b.y; yy < b.y + bh; ++yy)
                for (int xx = b.x; xx < b.x + bw; ++xx)
                    if (w.in(xx, yy)) blocked[yy * kCells + xx] = 1;
        }
    }
    (void)stamp;
    auto pass = [&](int x, int y) {
        int k = w.kindAt(x, y);
        if (!w.in(x, y)) return false;
        if (blocked[y * kCells + x]) return false;
        if (mode == 1) return k == 2;
        if (is_tree_object(w, x, y)) return false;
        if (mode == 3) return ground_kind(k) || k == 2;
        return ground_kind(k);
    };
    int sx = tx, sy = ty;
    if (!w.in(sx, sy) || !pass(sx, sy)) {
        long bd = LONG_MAX;
        int bx = -1, by = -1;
        for (int yy = ty - 8; yy <= ty + 8; ++yy)
            for (int xx = tx - 8; xx <= tx + 8; ++xx) {
                if (!w.in(xx, yy) || !pass(xx, yy)) continue;
                long d = dist2(xx, yy, tx, ty);
                if (d < bd) { bd = d; bx = xx; by = yy; }
            }
        if (bx < 0) { gFieldCache.push_back(std::move(fc)); return gFieldCache.back().d; }
        sx = bx; sy = by;
    }
    std::deque<int> q;
    int si = sy * kCells + sx;
    fc.d[si] = 0;
    q.push_back(si);
    const int dx4[4] = {1, -1, 0, 0}, dy4[4] = {0, 0, 1, -1};
    while (!q.empty()) {
        int cur = q.front(); q.pop_front();
        int x = cur % kCells, y = cur / kCells;
        int cd = fc.d[cur];
        for (int k = 0; k < 4; ++k) {
            int nx = x + dx4[k], ny = y + dy4[k];
            if (nx < 0 || ny < 0 || nx >= kCells || ny >= kCells) continue;
            int ni = ny * kCells + nx;
            if (fc.d[ni] != INF) continue;
            if (!pass(nx, ny)) continue;
            fc.d[ni] = cd + 1;
            q.push_back(ni);
        }
    }
    gFieldCache.push_back(std::move(fc));
    return gFieldCache.back().d;
}

// Pick the engine-offered move / attack_move candidate action that best reduces
// distance to (tx,ty). Candidate destinations are engine-validated and within
// our explored region, so this works in shroud without rejected requests.
const Action* pick_step(const World& w, const Unit& u, int tx, int ty, int mode, bool attack) {
    const std::vector<int>& fld = get_field(const_cast<World&>(w), tx, ty, mode);
    const Action* best = nullptr;
    long bs = LONG_MAX;
    const char* kinds[2] = {attack ? "attack_move" : "move", attack ? "move" : nullptr};
    for (int pass = 0; pass < 2; ++pass) {
        if (!kinds[pass]) break;
        for (const Action& a : w.actions) {
            if (a.unit != u.id) continue;
            if (a.kind != kinds[pass]) continue;
            if (!w.in(a.x, a.y)) continue;
            int fv = fld[a.y * kCells + a.x];
            if (fv >= INF) continue;
            long sc = (long)fv * 100000L + (long)dist2(a.x, a.y, tx, ty);
            if (sc < bs) { bs = sc; best = &a; }
        }
        if (best) break;
    }
    return best;
}

int unit_range_cells(const World& w, const Unit& u) {
    const TypeRule* r = w.rule(u.type);
    int raw = 0;
    if (r) raw = std::max(r->pRange, r->sRange);
    if (raw > 0) return std::max(2, raw / 256 + 2);
    char t = 0;
    if (!u.type.empty()) t = u.type[0];
    if (u.type == "FV") return 8;
    if (u.type == "ROBO") return 7;
    if (u.type == "GGI") return 8;
    if (u.type == "E1") return 6;
    if (u.type == "DEST") return 9;
    (void)t;
    return 7;
}

// ------------------------------------------------------------ MCV site picking
struct McvState {
    bool computed = false;
    int gx = -1, gy = -1;
    int blockX = -1, blockY = -1;
    std::vector<std::pair<int, int>> rejected;
    int arrivedTick = -100000;
    int startedTick = -1;
    int bestDist = 100000;
    int bestTick = -100000;
};
std::vector<uint8_t> gSeen(kCells * kCells, 0);
inline void mark_seen(const World& w) {
    for (int i = 0; i < kCells * kCells; ++i)
        if (w.vis[i]) gSeen[i] = 1;
}
bool block_seen(int bx, int by) {
    if (bx < 0) return false;
    for (int y = by; y < by + 4; ++y)
        for (int x = bx; x < bx + 4; ++x)
            if (!gSeen[y * kCells + x]) return false;
    return true;
}
McvState gMcv;

int count_yard_blocks(const World& w, int tlX, int tlY) {
    int ng = 0;
    for (int gy = tlY - 8; gy <= tlY + 8; ++gy)
        for (int gx = tlX - 8; gx <= tlX + 8; ++gx) {
            bool water = true;
            int gap = 999;
            for (int x = gx; x < gx + 4 && water; ++x)
                for (int y = gy; y < gy + 4; ++y) {
                    if (w.kindAt(x, y) != 2) { water = false; break; }
                    int dx = std::max({tlX - x, 0, x - (tlX + 3)});
                    int dy = std::max({tlY - y, 0, y - (tlY + 3)});
                    int g = std::max(dx, dy);
                    if (g < gap) gap = g;
                }
            if (!water) continue;
            if (gap > 4) continue;
            ++ng;
        }
    return ng;
}

void compute_mcv_site(World& w, const Unit& mcv) {
    gMcv.computed = true;
    gMcv.gx = mcv.x;
    gMcv.gy = mcv.y;
    gMcv.arrivedTick = -100000;
    std::vector<int> d(kCells * kCells, INF);
    std::vector<int> cells;
    std::deque<int> q;
    if (!w.in(mcv.x, mcv.y)) return;
    int si = mcv.y * kCells + mcv.x;
    d[si] = 0;
    q.push_back(si);
    cells.push_back(si);
    const int dx4[4] = {1, -1, 0, 0}, dy4[4] = {0, 0, 1, -1};
    while (!q.empty()) {
        int cur = q.front(); q.pop_front();
        int x = cur % kCells, y = cur / kCells;
        for (int k = 0; k < 4; ++k) {
            int nx = x + dx4[k], ny = y + dy4[k];
            if (nx < 0 || ny < 0 || nx >= kCells || ny >= kCells) continue;
            int ni = ny * kCells + nx;
            if (d[ni] != INF) continue;
            if (!walk_ground(w, nx, ny)) continue;
            d[ni] = d[cur] + 1;
            q.push_back(ni);
            cells.push_back(ni);
        }
    }
    long best = LONG_MIN;
    int bx = -1, by = -1, bbX = -1, bbY = -1;
    for (int cur : cells) {
        int x = cur % kCells, y = cur / kCells;
        int dd = d[cur];
        if (dd > 45) continue;
        bool rej = false;
        for (const auto& rj : gMcv.rejected)
            if (rj.first == x && rj.second == y) { rej = true; break; }
        if (rej) continue;
        int tlX = x - 1, tlY = y - 1;
        bool fit = true;
        for (int xx = tlX; xx < tlX + 4 && fit; ++xx)
            for (int yy = tlY; yy < tlY + 4; ++yy)
                if (!clear_ground(w, xx, yy)) { fit = false; break; }
        if (!fit) continue;
        int ng = count_yard_blocks(w, tlX, tlY);
        if (ng < 1) continue;
        long score = (long)ng * 10 - (long)dd * 20;
        if (score > best) {
            best = score; bx = x; by = y;
            // remember the closest valid 4x4 water block as scout target
            int bestGap = 999, bestFar = 999999;
            for (int gy = tlY - 8; gy <= tlY + 8; ++gy)
                for (int gx = tlX - 8; gx <= tlX + 8; ++gx) {
                    bool water = true; int gap = 999;
                    for (int xx = gx; xx < gx + 4 && water; ++xx)
                        for (int yy = gy; yy < gy + 4; ++yy) {
                            if (w.kindAt(xx, yy) != 2) { water = false; break; }
                            int ddx = std::max({tlX - xx, 0, xx - (tlX + 3)});
                            int ddy = std::max({tlY - yy, 0, yy - (tlY + 3)});
                            int g = std::max(ddx, ddy);
                            if (g < gap) gap = g;
                        }
                    if (!water || gap > 4) continue;
                    int far = std::max(std::abs(gx + 1 - x), std::abs(gy + 1 - y));
                    if (gap < bestGap || (gap == bestGap && far < bestFar)) {
                        bestGap = gap; bestFar = far; bbX = gx; bbY = gy;
                    }
                }
        }
    }
    if (bx >= 0) { gMcv.gx = bx; gMcv.gy = by; gMcv.blockX = bbX; gMcv.blockY = bbY; }
    gMcv.bestDist = 100000;
    gMcv.bestTick = w.tick;
    gMcv.arrivedTick = -100000;
}

void manage_mcv(World& w, Orders& o) {
    const Unit* mcv = nullptr;
    for (const Unit& u : w.units)
        if (is_mcv(u.type)) { mcv = &u; break; }
    if (!mcv) return;
    if (gMcv.startedTick < 0) gMcv.startedTick = w.tick;
    if (!gMcv.computed) compute_mcv_site(w, *mcv);
    const Action* dep = w.find_for_unit("deploy", mcv->id);
    int dg = dist(mcv->x, mcv->y, gMcv.gx, gMcv.gy);
    bool exact = (mcv->x == gMcv.gx && mcv->y == gMcv.gy);
    if (dep && (exact || dg <= 1)) { o.add(*dep); return; }
    if (exact) {
        if (gMcv.arrivedTick < 0) gMcv.arrivedTick = w.tick;
        if (w.tick - gMcv.arrivedTick > 35) {
            gMcv.rejected.push_back({gMcv.gx, gMcv.gy});
            gMcv.computed = false;
            gMcv.gx = gMcv.gy = -1;
            gMcv.arrivedTick = -100000;
        }
        return;
    }
    gMcv.arrivedTick = -100000;
    if (dg < gMcv.bestDist) { gMcv.bestDist = dg; gMcv.bestTick = w.tick; }
    if (w.tick - gMcv.bestTick > 20) {
        // destination blocked by an uncatalogued tree/obstacle: blacklist and re-pick
        gMcv.rejected.push_back({gMcv.gx, gMcv.gy});
        gMcv.computed = false;
        gMcv.gx = gMcv.gy = -1;
        gMcv.bestDist = 100000;
        gMcv.bestTick = w.tick;
        return;
    }
    if (dg <= 1) {
        // one cell off the target: walk the last cell using the offered candidates
        const Action* stp = pick_step(w, *mcv, gMcv.gx, gMcv.gy, 0, false);
        if (stp && o.add(*stp)) return;
        if (dg == 0) return;
        if (gMcv.arrivedTick < 0) gMcv.arrivedTick = w.tick;
        return;
    }
    const Action* step = pick_step(w, *mcv, gMcv.gx, gMcv.gy, 0, false);
    if (step && o.add(*step)) return;
    if (!o.unit_used(mcv->id)) o.usedUnit.insert(mcv->id);
    // emergency fallback: if stuck for very long, deploy where we can
    if (w.tick - gMcv.startedTick > 2500 && dep) o.add(*dep);
}

void place_yard(World& w, Orders& o) {
    const Action* best = nullptr;
    long bs = LONG_MIN;
    int ex = w.enemy_target_x(), ey = w.enemy_target_y();
    for (const Action& a : w.actions) {
        if (a.kind != "place" || a.type != "GAYARD") continue;
        int cx = a.x + 2, cy = a.y + 1;
        int wc = 0;
        for (int yy = cy - 7; yy <= cy + 7; ++yy)
            for (int xx = cx - 7; xx <= cx + 7; ++xx)
                if (w.kindAt(xx, yy) == 2) ++wc;
        long sc = (long)wc * 10 - (long)dist(cx, cy, ex, ey) * 2;
        if (sc > bs) { bs = sc; best = &a; }
    }
    if (best) o.add(*best);
}

// ------------------------------------------------------------ dock & landing
int gDockX = -1, gDockY = -1, gDockBX = -999, gDockBY = -999;

void update_dock(World& w) {
    if (w.baseX < 0 || w.baseY < 0) return;
    if (gDockX >= 0 && gDockBX == w.baseX && gDockBY == w.baseY) return;
    gDockBX = w.baseX; gDockBY = w.baseY;
    long best = LONG_MAX;
    gDockX = gDockY = -1;
    for (int r = 1; r <= 14 && gDockX < 0; ++r) {
        for (int yy = w.baseY - r; yy <= w.baseY + r; ++yy)
            for (int xx = w.baseX - r; xx <= w.baseX + r; ++xx) {
                if (std::max(std::abs(xx - w.baseX), std::abs(yy - w.baseY)) != r) continue;
                if (w.kindAt(xx, yy) != 2) continue;
                bool shore = false;
                for (int k = 0; k < 4; ++k) {
                    int nx = xx + (k == 0 ? 1 : k == 1 ? -1 : 0);
                    int ny = yy + (k == 2 ? 1 : k == 3 ? -1 : 0);
                    if ((ground_kind(w.kindAt(nx, ny)) || w.kindAt(nx, ny) == 3) && !is_tree_object(w, nx, ny)) { shore = true; break; }
                }
                if (!shore) continue;
                long d = dist2(xx, yy, w.baseX, w.baseY);
                if (d < best) { best = d; gDockX = xx; gDockY = yy; }
                // stay at Chebyshev radius r: take first ring with candidates
            }
    }
    if (gDockX < 0) {
        int wx, wy;
        for (int yy = w.baseY - 15; yy <= w.baseY + 15 && gDockX < 0; ++yy)
            for (int xx = w.baseX - 15; xx <= w.baseX + 15; ++xx)
                if (w.kindAt(xx, yy) == 2) { gDockX = xx; gDockY = yy; break; }
    }
}

struct Landing {
    int wx = -1, wy = -1;  // water cell adjacent to landing beach
    int lx = -1, ly = -1;  // landing beach land cell (amphibious transports can reach it)
    int tx = -999, ty = -999;
    int dockX = -999, dockY = -999;
    int tick = -100000;
};
Landing gLand;
std::vector<int> gWaterDist;

void compute_water_dist(World& w, int sx, int sy) {
    gWaterDist.assign(kCells * kCells, INF);
    if (w.kindAt(sx, sy) != 2) return;
    std::deque<int> q;
    int si = sy * kCells + sx;
    gWaterDist[si] = 0;
    q.push_back(si);
    const int dx4[4] = {1, -1, 0, 0}, dy4[4] = {0, 0, 1, -1};
    while (!q.empty()) {
        int cur = q.front(); q.pop_front();
        int x = cur % kCells, y = cur / kCells;
        int cd = gWaterDist[cur];
        for (int k = 0; k < 4; ++k) {
            int nx = x + dx4[k], ny = y + dy4[k];
            if (nx < 0 || ny < 0 || nx >= kCells || ny >= kCells) continue;
            int ni = ny * kCells + nx;
            if (gWaterDist[ni] != INF) continue;
            if (w.kindAt(nx, ny) != 2) continue;
            gWaterDist[ni] = cd + 1;
            q.push_back(ni);
        }
    }
}

void compute_landing(World& w, int ex, int ey, bool force) {
    if (!force && gLand.wx >= 0 && gLand.lx >= 0 && std::abs(gLand.tx - ex) <= 2 && std::abs(gLand.ty - ey) <= 2 &&
        gLand.dockX == gDockX && gLand.dockY == gDockY)
        return;
    gLand.tx = ex; gLand.ty = ey;
    gLand.dockX = gDockX; gLand.dockY = gDockY;
    gLand.tick = w.tick;
    gLand.wx = gLand.wy = -1;
    if (gDockX < 0) return;
    compute_water_dist(w, gDockX, gDockY);
    // find a passable land cell nearest to (ex,ey) as enemy anchor
    int ax = -1, ay = -1; long ad = LONG_MAX;
    for (int yy = ey - 12; yy <= ey + 12; ++yy)
        for (int xx = ex - 12; xx <= ex + 12; ++xx) {
            if (!walk_ground(w, xx, yy)) continue;
            long d = dist2(xx, yy, ex, ey);
            if (d < ad) { ad = d; ax = xx; ay = yy; }
        }
    if (ax < 0) return;
    // BFS land from anchor
    std::vector<int> d(kCells * kCells, INF);
    std::vector<int> cells;
    std::deque<int> q;
    d[ay * kCells + ax] = 0;
    q.push_back(ay * kCells + ax);
    cells.push_back(ay * kCells + ax);
    const int dx4[4] = {1, -1, 0, 0}, dy4[4] = {0, 0, 1, -1};
    while (!q.empty()) {
        int cur = q.front(); q.pop_front();
        int x = cur % kCells, y = cur / kCells;
        if (d[cur] > 36) continue;
        for (int k = 0; k < 4; ++k) {
            int nx = x + dx4[k], ny = y + dy4[k];
            if (nx < 0 || ny < 0 || nx >= kCells || ny >= kCells) continue;
            int ni = ny * kCells + nx;
            if (d[ni] != INF) continue;
            if (!walk_ground(w, nx, ny)) continue;
            d[ni] = d[cur] + 1;
            q.push_back(ni);
            cells.push_back(ni);
        }
    }
    long best = LONG_MAX;
    gLand.wx = gLand.wy = gLand.lx = gLand.ly = -1;
    for (int cur : cells) {
        int x = cur % kCells, y = cur / kCells;
        int ld = d[cur];
        int bestWX = -1, bestWY = -1, bestWD = INF;
        for (int k = 0; k < 4; ++k) {
            int wx = x + dx4[k], wy = y + dy4[k];
            if (wx < 0 || wy < 0 || wx >= kCells || wy >= kCells) continue;
            if (w.kindAt(wx, wy) != 2) continue;
            int wd = gWaterDist[wy * kCells + wx];
            if (wd >= INF) continue;
            if (wd < bestWD) { bestWD = wd; bestWX = wx; bestWY = wy; }
        }
        if (bestWX < 0) continue;
        long sc = (long)ld * 10 + bestWD / 4;
        if (sc < best) {
            best = sc;
            gLand.wx = bestWX; gLand.wy = bestWY;
            gLand.lx = x; gLand.ly = y;
        }
    }
}

// ------------------------------------------------------------ transport / task force state
int gLoadX = -1, gLoadY = -1, gLoadBX = -999, gLoadBY = -999;
int gLoadTick = -100000;
bool cell_occupied_by_building(const World& w, int x, int y, int margin) {
    for (const Unit& b : w.buildings) {
        int bw = 2, bh = 2;
        if (is_conyard(b.type)) { bw = 4; bh = 4; }
        else if (is_refinery(b.type)) { bw = 3; bh = 3; }
        else if (is_shipyard(b.type)) { bw = 4; bh = 4; }
        else if (is_war_factory(b.type)) { bw = 4; bh = 3; }
        else if (is_radar(b.type) || b.type == "GATECH") { bw = 3; bh = 2; }
        else if (is_defense(b.type)) { bw = 1; bh = 1; }
        if (x >= b.x - margin && x < b.x + bw + margin && y >= b.y - margin && y < b.y + bh + margin) return true;
    }
    return false;
}
int load_cell(World& w) {
    if (gLoadX >= 0 && gLoadBX == w.baseX && gLoadBY == w.baseY && w.tick - gLoadTick < 120 &&
        clear_ground(w, gLoadX, gLoadY) && !cell_occupied_by_building(w, gLoadX, gLoadY, 1))
        return 0;
    gLoadBX = w.baseX; gLoadBY = w.baseY; gLoadTick = w.tick;
    gLoadX = gLoadY = -1;
    long bestSc = LONG_MIN;
    for (int yy = w.baseY - 11; yy <= w.baseY + 11; ++yy)
        for (int xx = w.baseX - 11; xx <= w.baseX + 11; ++xx) {
            if (!clear_ground(w, xx, yy)) continue;
            if (cell_occupied_by_building(w, xx, yy, 1)) continue;
            int db = dist(xx, yy, w.baseX, w.baseY);
            if (db < 4 || db > 11) continue;
            int open = 0;
            for (int dy = -2; dy <= 2; ++dy)
                for (int dx = -2; dx <= 2; ++dx) {
                    int cx = xx + dx, cy = yy + dy;
                    if (!walk_ground(w, cx, cy)) continue;
                    if (cell_occupied_by_building(w, cx, cy, 0)) continue;
                    ++open;
                }
            long sc = (long)open * 40 - (long)std::abs(db - 7) * 25 - (long)dist2(xx, yy, w.baseX, w.baseY);
            if (sc > bestSc) { bestSc = sc; gLoadX = xx; gLoadY = yy; }
        }
    return 0;
}

struct TState {
    int phase = 0;  // 0 load, 1 sail, 2 unload, 3 return
    int phaseTick = 0;
    int boardedVeh = 0, boardedInf = 0;
    int onboardVeh = 0, onboardInf = 0;
    int unloadTries = 0;
};
std::unordered_map<std::string, TState> gTS;
std::unordered_map<std::string, std::string> gAssign;  // unit -> transport
std::unordered_map<std::string, int> gAssignType;      // unit -> 0 veh 1 inf
std::unordered_map<std::string, int> gLastBoard;
std::unordered_map<std::string, int> gLastAtk;
std::unordered_map<std::string, std::string> gLastAtkTarget;
std::unordered_map<std::string, int> gLastBoardTick;
std::unordered_map<std::string, int> gLastDeployTick;
std::unordered_set<std::string> gTask;
std::unordered_map<std::string, std::string> gIdType;

const char* unit_type_of(const std::string& id, const World& w) {
    for (const Unit& u : w.units)
        if (u.id == id) return u.type.c_str();
    return nullptr;
}

bool can_attack_now(const World& w, const Unit& u, const Action* a) {
    if (!a || a->target.empty()) return false;
    return true;
}

const Action* pick_attack(const std::unordered_map<std::string, const Unit*>& vis, const World& w,
                          const Unit& u, int mode) {
    const Action* best = nullptr;
    long bs = LONG_MAX;
    for (const Action& a : w.actions) {
        if ((a.kind != "attack" && a.kind != "force_attack") || a.unit != u.id || a.target.empty()) continue;
        auto it = vis.find(a.target);
        if (it == vis.end()) continue;
        const Unit& e = *it->second;
        int pri = 3;
        if (mode == 0) {
            // ground task force: FVs like infantry, ROBO likes vehicles/buildings
            if (u.type == "FV") {
                if (!e.is_bld() && (e.cat == "infantry" || is_infantry_type(e.type))) pri = 0;
                else if (e.is_bld()) pri = 2;
                else pri = 1;
            } else if (u.type == "ROBO") {
                if (e.is_bld()) pri = is_defense(e.type) ? 1 : 0;
                else if (e.cat == "vehicle" || is_mcv(e.type)) pri = 1;
                else if (e.cat == "infantry" || is_infantry_type(e.type)) pri = 3;
                else pri = 2;
            } else {
                if (e.is_bld()) pri = 0;
                else if (e.cat == "vehicle" || is_mcv(e.type)) pri = 1;
                else if (e.cat == "infantry" || is_infantry_type(e.type)) pri = 2;
                else pri = 1;
            }
        } else if (mode == 1) {
            // ships: transports first, then warships, then aircraft/units, then buildings
            if (enemy_transport_type(e.type)) pri = 0;
            else if (warship_type(e.type) || e.cat == "naval") pri = 1;
            else if (e.cat == "aircraft" || is_aircraft(e.type)) pri = 1;
            else if (e.is_bld()) pri = is_defense(e.type) ? 3 : 2;
            else if (is_harvester(e.type)) pri = 2;
            else pri = 3;
        } else {
            // aircraft: buildings preferred, avoid AA
            const std::string& t = e.type;
            if (t == "NASAM" || t == "NAFLAK" || t == "SAM" || t == "FLAKT" || t == "HTK" || t == "TESLA" ||
                t == "NACLON" || t == "NALASR" || t == "ATESLA" || t == "GAPILL")
                continue;
            if (!e.is_bld() && (t == "GGI" || is_infantry_type(t))) continue;
            if (e.is_bld()) {
                if (t == "GAREFN" || t == "NAREFN" || t == "YAREFN" || is_war_factory(t) || is_shipyard(t) ||
                    is_conyard(t))
                    pri = 0;
                else if (is_defense(t)) pri = 4;
                else pri = 1;
            } else if (is_harvester(t)) pri = 1;
            else if (e.cat == "vehicle" || e.cat == "aircraft") pri = 2;
            else pri = 4;
        }
        long sc = (long)pri * 1000 + (long)dist(u.x, u.y, e.x, e.y) * 10 + (long)e.hp / 5;
        if (sc < bs) { bs = sc; best = &a; }
    }
    return best;
}

bool throttled_attack(World& w, Orders& o, const Unit& u, const Action* a) {
    int last = -100000;
    auto it = gLastAtk.find(u.id);
    if (it != gLastAtk.end()) last = it->second;
    auto itT = gLastAtkTarget.find(u.id);
    if (it != gLastAtk.end() && itT != gLastAtkTarget.end() && itT->second == a->target && w.tick - last < 25) {
        o.usedUnit.insert(u.id);
        return true;  // treat as handled
    }
    if (o.add(*a)) {
        gLastAtk[u.id] = w.tick;
        gLastAtkTarget[u.id] = a->target;
        return true;
    }
    return false;
}

void handle_landed_unit(World& w, Orders& o, const Unit& u,
                        const std::unordered_map<std::string, const Unit*>& vis, int ex, int ey) {
    bool used = false;
    // deploy / undeploy for infantry
    if (u.type == "GGI" || u.type == "E1") {
        int nearEnemy = 999;
        for (const Unit& e : w.enemies) {
            if (e.is_bld() && !is_defense(e.type)) {
                int d = dist(u.x, u.y, e.x + 1, e.y + 1);
                if (d < nearEnemy) nearEnemy = d;
            } else {
                int d = dist(u.x, u.y, e.x, e.y);
                if (d < nearEnemy) nearEnemy = d;
            }
        }
        if (u.deployed) {
            if (nearEnemy > 10) {
                auto it = w.find_for_unit("undeploy", u.id);
                if (it && o.add(*it)) return;
            }
        } else {
            if (nearEnemy <= 7) {
                auto it = w.find_for_unit("deploy", u.id);
                if (it && o.add(*it)) return;
            }
        }
    }
    const Action* a = pick_attack(vis, w, u, 0);
    if (a) {
        if (throttled_attack(w, o, u, a)) return;
    }
    if (u.deployed) {
        auto it = w.find_for_unit("undeploy", u.id);
        if (it && o.add(*it)) return;
    }
    // choose target point: nearest enemy building (visible, else memory) else enemy base center
    int tx = -1, ty = -1;
    long bd = LONG_MAX;
    for (const Unit& e : w.enemies) {
        if (!e.is_bld()) continue;
        long d = (long)dist(u.x, u.y, e.x + 1, e.y + 1);
        if (d < bd) { bd = d; tx = e.x + 1; ty = e.y + 1; }
    }
    if (tx < 0 || bd > 12) {
        for (const EnemyMem& m : w.enemyMem) {
            if (!m.building) continue;
            if (w.tick - m.lastSeen > 6000) continue;
            long d = (long)dist(u.x, u.y, m.x + 1, m.y + 1);
            if (d < bd) { bd = d; tx = m.x + 1; ty = m.y + 1; }
        }
    }
    if (tx < 0 || bd > 30) { tx = ex; ty = ey; }
    if (tx >= 0) {
        const Action* st = pick_step(w, u, tx, ty, 0, true);
        if (st && o.add(*st)) used = true;
    }
    (void)used;
    if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
}

void handle_transport(World& w, Orders& o, const Unit& u,
                      const std::unordered_map<std::string, const Unit*>& allMap, int ex, int ey) {
    TState& ts = gTS[u.id];
    if (ts.phaseTick == 0) ts.phaseTick = w.tick;
    // parse occupants / passengers from raw observation
    int occ = -1;
    int paxN = -1;
    std::vector<std::string> paxIds;
    if (u.raw) {
        occ = (int)(*u.raw)["occupants"].integer(-1);
        const auto& pa = (*u.raw)["passengers"].array();
        if (!pa.empty() || (*u.raw)["passengers"].array().size() > 0) paxN = (int)pa.size();
        for (const Value& pv : pa) {
            std::string s(pv.string());
            if (!s.empty()) paxIds.push_back(s);
        }
    }
    int onboardTotal = 0, onboardVeh = 0, onboardInf = 0;
    if (paxN >= 0) {
        onboardTotal = paxN;
        for (const std::string& pid : paxIds) {
            auto it = gIdType.find(pid);
            if (it != gIdType.end()) {
                if (is_veh_board(it->second)) ++onboardVeh; else ++onboardInf;
            }
        }
        if (onboardVeh + onboardInf < onboardTotal) onboardInf += onboardTotal - onboardVeh - onboardInf;
    } else {
        onboardTotal = ts.boardedVeh + ts.boardedInf;
        onboardVeh = ts.boardedVeh;
        onboardInf = ts.boardedInf;
    }
    ts.onboardVeh = onboardVeh;
    ts.onboardInf = onboardInf;

    if (ts.phase == 0) {
        // load: gather units around the transport; it also hovers toward them
        int pendV = 0, pendI = 0;
        for (const auto& kv : gAssign) {
            if (kv.second != u.id) continue;
            auto itT = gAssignType.find(kv.first);
            if (itT != gAssignType.end() && itT->second == 0) ++pendV; else ++pendI;
        }
        int capLeft = 10 - onboardTotal - pendV - pendI;
        if (capLeft < 0) capLeft = 0;
        int needV = std::max(0, 5 - onboardVeh - pendV);
        int needI = std::max(0, 4 - onboardInf - pendI);
        if (needV > capLeft) needV = capLeft;
        if (needI > capLeft - needV) needI = capLeft - needV;
        for (int wantVeh = 1; wantVeh >= 0 && (needV > 0 || needI > 0); --wantVeh) {
            while ((wantVeh ? needV : needI) > 0) {
                const Unit* pick = nullptr;
                long bd = LONG_MAX;
                for (const Unit& c : w.units) {
                    if (!board_unit_type(c.type)) continue;
                    if (is_veh_board(c.type) != (wantVeh == 1)) continue;
                    if (gAssign.count(c.id)) continue;
                    if (c.cat == "naval") continue;
                    if (dist(c.x, c.y, u.x, u.y) > 22 && dist(c.x, c.y, w.baseX, w.baseY) > 22) continue;
                    long d = (long)dist2(c.x, c.y, u.x, u.y);
                    if (d < bd) { bd = d; pick = &c; }
                }
                if (!pick) break;
                gAssign[pick->id] = u.id;
                gAssignType[pick->id] = wantVeh;
                gTask.insert(pick->id);
                gIdType[pick->id] = pick->type;
                if (wantVeh) --needV; else --needI;
            }
        }
        std::vector<std::string> toBoard;
        for (const auto& kv : gAssign)
            if (kv.second == u.id) toBoard.push_back(kv.first);
        int nearestD = 999, ndx = -1, ndy = -1;
        for (const std::string& uid : toBoard) {
            auto it = allMap.find(uid);
            if (it == allMap.end()) continue;  // already boarded this tick
            const Unit& cu = *it->second;
            if (!cu.has_cap("board")) continue;
            int mdist = std::abs(cu.x - u.x) + std::abs(cu.y - u.y);
            if (mdist == 1) {
                int last = -100000;
                auto itL = gLastBoard.find(uid);
                if (itL != gLastBoard.end()) last = itL->second;
                if (w.tick - last < 90) continue;
                if (o.req(ra_arena::request::board(w.tick, uid, u.id), uid)) gLastBoard[uid] = w.tick;
            } else {
                if (mdist < nearestD) { nearestD = mdist; ndx = cu.x; ndy = cu.y; }
                int mode = is_veh_board(cu.type) ? 0 : 2;
                const Action* st = pick_step(w, cu, u.x, u.y, mode, false);
                if (st) o.add(*st);
            }
        }
        if (ndx >= 0 && nearestD > 2 && !o.unit_used(u.id)) {
            const Action* st = pick_step(w, u, ndx, ndy, 3, false);
            if (st) o.add(*st);
        }
        int waited = w.tick - ts.phaseTick;
        bool go = false;
        if (onboardVeh >= 5 && onboardInf >= 2) go = true;
        else if (onboardVeh >= 4 && onboardInf >= 2) go = true;
        else if (onboardVeh >= 5 && onboardTotal >= 5) go = true;
        else if (onboardTotal >= 7 && onboardVeh >= 4) go = true;
        else if (onboardVeh >= 3 && onboardInf >= 2 && waited > 900) go = true;
        else if (onboardTotal >= 4 && waited > 1800) go = true;
        else if (onboardTotal >= 1 && waited > 3000) go = true;
        if (go) {
            for (auto it = gAssign.begin(); it != gAssign.end();) {
                if (it->second == u.id) it = gAssign.erase(it);
                else ++it;
            }
            ts.phase = 1;
            ts.phaseTick = w.tick;
        }
        if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
        return;
    }
    if (ts.phase == 1) {
        // sailing to landing water cell
        compute_landing(w, ex, ey, false);
        if (gLand.wx < 0) { if (!o.unit_used(u.id)) o.usedUnit.insert(u.id); return; }
        if (dist(u.x, u.y, gLand.lx, gLand.ly) <= 2) {
            // try unload
            const Action* un = nullptr;
            for (const Action& a : w.actions)
                if (a.kind == "unload" && (a.unit == u.id || a.unit.empty())) { un = &a; break; }
            if (un && o.add(*un)) {
                ts.phase = 2;
                ts.phaseTick = w.tick;
                ts.unloadTries = 0;
                return;
            }
            ts.unloadTries++;
            if (ts.unloadTries > 80 && onboardTotal == 0) { ts.phase = 3; ts.phaseTick = w.tick; }
            if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
            return;
        }
        int tax = gLand.lx >= 0 ? gLand.lx : gLand.wx;
        int tay = gLand.ly >= 0 ? gLand.ly : gLand.wy;
        const Action* st = pick_step(w, u, tax, tay, 3, false);
        if (st) o.add(*st);
        if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
        return;
    }
    if (ts.phase == 2) {
        const Action* un = nullptr;
        for (const Action& a : w.actions)
            if (a.kind == "unload" && (a.unit == u.id || a.unit.empty())) { un = &a; break; }
        if (un && (w.tick - ts.phaseTick) % 20 == 0) {
            if (o.add(*un)) { ts.unloadTries++; }
        }
        bool empty = (onboardTotal == 0) || (occ == 0);
        if (w.frame >= 0 && ts.unloadTries >= 1 && empty) {
            if (ts.unloadTries == 1) ts.unloadTries = 2;
        }
        if ((empty && w.tick - ts.phaseTick > 30) || (onboardTotal == 0 && w.tick - ts.phaseTick > 90)) {
            ts.phase = 3;
            ts.phaseTick = w.tick;
            ts.boardedVeh = ts.boardedInf = 0;
            ts.unloadTries = 0;
        }
        if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
        return;
    }
    if (ts.phase == 3) {
        load_cell(w);
        if (gLoadX >= 0 && dist(u.x, u.y, gLoadX, gLoadY) <= 1) {
            ts.phase = 0;
            ts.phaseTick = w.tick;
            ts.unloadTries = 0;
        } else if (gLoadX >= 0) {
            const Action* st = pick_step(w, u, gLoadX, gLoadY, 3, false);
            if (st) o.add(*st);
        }
        if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
        return;
    }
}

void handle_ships(World& w, Orders& o, std::vector<const Unit*>& ships,
                  const std::unordered_map<std::string, const Unit*>& vis, int ex, int ey) {
    if (ships.empty()) return;
    compute_landing(w, ex, ey, false);
    int fx = gLand.wx, fy = gLand.wy;
    if (fx < 0) { fx = ex; fy = ey; }
    // fleet centroid
    long sx = 0, sy = 0;
    for (const Unit* s : ships) { sx += s->x; sy += s->y; }
    int cx = (int)(sx / (long)ships.size()), cy = (int)(sy / (long)ships.size());
    // any visible enemy ship/transport?
    const Unit* nearShip = nullptr; long nsd = LONG_MAX;
    bool anyEnemyShip = false;
    for (const Unit& e : w.enemies) {
        if (!enemy_ship_unit(e)) continue;
        anyEnemyShip = true;
        long d = (long)dist(e.x, e.y, cx, cy);
        if (d < nsd) { nsd = d; nearShip = &e; }
    }
    bool enemyNearBase = false;
    for (const Unit& e : w.enemies) {
        if (e.is_bld()) continue;
        if (dist(e.x, e.y, w.baseX, w.baseY) <= 32) { enemyNearBase = true; break; }
    }
    bool advance = ships.size() >= 2 || anyEnemyShip || enemyNearBase || w.frame > 30000;
    // patrol point near own shore (away from dock a few cells) for a lone defender
    int px = gDockX, py = gDockY;
    if (px >= 0) {
        int ddx = fx - px, ddy = fy - py;
        int len = std::max(1, (int)std::lround(std::sqrt((double)ddx * ddx + (double)ddy * ddy)));
        px += ddx * 10 / len;
        py += ddy * 10 / len;
    }
    for (const Unit* spu : ships) {
        const Unit& u = *spu;
        const Action* a = pick_attack(vis, w, u, 1);
        if (a && throttled_attack(w, o, u, a)) continue;
        int tx = -1, ty = -1;
        if (nearShip && (advance || dist(nearShip->x, nearShip->y, w.baseX, w.baseY) <= 35)) {
            tx = nearShip->x; ty = nearShip->y;
        } else if (enemyNearBase) {
            // nearest enemy unit near our base
            long bd = LONG_MAX;
            for (const Unit& e : w.enemies) {
                if (e.is_bld()) continue;
                long d = dist(e.x, e.y, u.x, u.y);
                if (dist(e.x, e.y, w.baseX, w.baseY) <= 35 && d < bd) { bd = d; tx = e.x; ty = e.y; }
            }
        }
        if (tx < 0) {
            if (advance) { tx = fx; ty = fy; }
            else { tx = px; ty = py; }
        }
        // group cohesion: don't let one ship run far ahead of the fleet
        if (ships.size() >= 3 && !a && dist(u.x, u.y, cx, cy) > 10 &&
            dist(u.x, u.y, w.baseX, w.baseY) > 30 &&
            dist(u.x, u.y, tx, ty) + 4 < dist(cx, cy, tx, ty) && dist(cx, cy, tx, ty) > 12) {
            if (u.moving) o.stop(u);
            if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
            continue;
        }
        if (tx >= 0) {
            const Action* st = pick_step(w, u, tx, ty, 1, true);
            if (st) o.add(*st);
        }
        if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
    }
}

void handle_air(World& w, Orders& o, std::vector<const Unit*>& air,
                const std::unordered_map<std::string, const Unit*>& vis, int ex, int ey) {
    if (air.empty()) return;
    for (const Unit* apu : air) {
        const Unit& u = *apu;
        if (u.ammo == 0) { o.usedUnit.insert(u.id); continue; }
        const Action* a = pick_attack(vis, w, u, 2);
        if (a && throttled_attack(w, o, u, a)) continue;
        // target point: nearest enemy building / memory / base center
        int tx = ex, ty = ey; long bd = LONG_MAX;
        for (const Unit& e : w.enemies) {
            if (!e.is_bld()) continue;
            long d = dist(u.x, u.y, e.x + 1, e.y + 1);
            if (d < bd) { bd = d; tx = e.x + 1; ty = e.y + 1; }
        }
        if (tx == ex || bd > 25) {
            for (const EnemyMem& m : w.enemyMem) {
                if (!m.building) continue;
                if (w.tick - m.lastSeen > 8000) continue;
                long d = dist(u.x, u.y, m.x + 1, m.y + 1);
                if (d < bd) { bd = d; tx = m.x + 1; ty = m.y + 1; }
            }
        }
        const Action* st = pick_step(w, u, tx, ty, 0, true);
        if (st) o.add(*st);
        if (!o.unit_used(u.id)) o.usedUnit.insert(u.id);
    }
}

int gScoutTX = -1, gScoutTY = -1;
void maybe_scout_water(World& w, Orders& o) {
    if (gMcv.blockX < 0) return;
    if (block_seen(gMcv.blockX, gMcv.blockY)) return;
    if (w.count_bld("GAYARD") > 0) return;
    if (gScoutTX < 0) {
        // nearest walkable (incl rough) land cell to the target water block
        long bestD = LONG_MAX; int sx = -1, sy = -1;
        for (int yy = gMcv.blockY - 5; yy <= gMcv.blockY + 8; ++yy)
            for (int xx = gMcv.blockX - 5; xx <= gMcv.blockX + 8; ++xx) {
                int kd = w.kindAt(xx, yy);
                if (!((ground_kind(kd) || kd == 3) && !is_tree_object(w, xx, yy))) continue;
                // outside block
                if (xx >= gMcv.blockX && xx <= gMcv.blockX + 3 && yy >= gMcv.blockY && yy <= gMcv.blockY + 3)
                    continue;
                long d = dist2(xx, yy, gMcv.blockX + 1, gMcv.blockY + 1);
                if (d < bestD) { bestD = d; sx = xx; sy = yy; }
            }
        gScoutTX = sx; gScoutTY = sy;
    }
    if (gScoutTX < 0) return;
    // send nearest infantry scout
    const Unit* scout = nullptr; long bd = LONG_MAX;
    for (const Unit& u : w.units) {
        if (u.type != "E1" && u.type != "GGI") continue;
        long d = dist2(u.x, u.y, gScoutTX, gScoutTY);
        if (d < bd) { bd = d; scout = &u; }
    }
    if (!scout) return;
    if (dist(scout->x, scout->y, gScoutTX, gScoutTY) > 1) {
        const Action* st = pick_step(w, *scout, gScoutTX, gScoutTY, 2, false);
        if (st) o.add(*st);
    }
    if (!o.unit_used(scout->id)) o.usedUnit.insert(scout->id);
}

// ------------------------------------------------------------ main hook
void naval_logic(World& w, Orders& o) {
    mark_seen(w);
    // index own units and enemies once
    std::unordered_map<std::string, const Unit*> allMap, vis;
    for (const Unit& u : w.units) {
        allMap[u.id] = &u;
        gIdType[u.id] = u.type;
    }
    for (const Unit& e : w.enemies) vis[e.id] = &e;

    // cleanup assignments whose unit left the world (boarded or died)
    for (auto it = gAssign.begin(); it != gAssign.end();) {
        const std::string& uid = it->first;
        const std::string& tid = it->second;
        if (allMap.find(uid) == allMap.end()) {
            auto ts = gTS.find(tid);
            if (ts != gTS.end()) {
                auto itT = gAssignType.find(uid);
                if (itT != gAssignType.end()) {
                    if (itT->second == 0) ts->second.boardedVeh++; else ts->second.boardedInf++;
                }
            }
            gAssignType.erase(uid);
            it = gAssign.erase(it);
        } else ++it;
    }
    // prune task ids that vanished (dead or boarded transport lost)
    for (auto it = gTask.begin(); it != gTask.end();) {
        if (allMap.find(*it) == allMap.end() && gAssign.find(*it) == gAssign.end()) it = gTask.erase(it);
        else ++it;
    }

    bool hasYard = w.count_bld_if([](const std::string& t) { return is_conyard(t); }) > 0;
    if (!hasYard) {
        manage_mcv(w, o);
        for (const Unit& u : w.units)
            if (is_mcv(u.type) && !o.unit_used(u.id)) o.usedUnit.insert(u.id);
    } else {
        place_yard(w, o);
        update_dock(w);
        maybe_scout_water(w, o);
    }

    int ex = w.enemy_target_x(), ey = w.enemy_target_y();
    if (ex < 0 || ey < 0) { ex = 100; ey = 100; }
    compute_landing(w, ex, ey, false);

    std::vector<const Unit*> ships, transports, air;
    for (const Unit& u : w.units) {
        if (own_transport(u.type)) transports.push_back(&u);
        else if (warship_type(u.type) || u.cat == "naval") ships.push_back(&u);
        else if (u.type == "BEAG" || u.cat == "aircraft") air.push_back(&u);
    }

    // transports
    for (const Unit* tp : transports) handle_transport(w, o, *tp, allMap, ex, ey);

    // landed task-force units (not currently assigned to board)
    for (const Unit& u : w.units) {
        if (!gTask.count(u.id)) continue;
        if (gAssign.count(u.id)) continue;  // still heading to transport; board orders handle
        if (own_transport(u.type) || warship_type(u.type)) continue;
        if (!board_unit_type(u.type)) continue;
        handle_landed_unit(w, o, u, vis, ex, ey);
    }

    handle_ships(w, o, ships, vis, ex, ey);
    handle_air(w, o, air, vis, ex, ey);

    // any own mobile unit we did not order and that is not generic army: don't force-claim here,
    // generic combat/base manage still own the rest.
}

}  // namespace

void naval_hook(World& w, Orders& o) {
    static int lastTick = -100000;
    ensure_map_tables(w);
    if (w.mode != "navalwar") return;
    if (w.tick == lastTick) return;
    lastTick = w.tick;
    naval_logic(w, o);
}

}  // namespace bot
