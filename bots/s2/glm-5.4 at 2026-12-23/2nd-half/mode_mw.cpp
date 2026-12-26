// taegeuk bot - megawealth mode hook (runs before econ/combat; may pre-claim units via Orders)
#include "bot.hpp"

#include <algorithm>
#include <cstdlib>
#include <deque>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace bot {

namespace {

constexpr int kBig = 1000000000;

bool mw_ground(int k) { return k == 0 || k == 1 || k == 5 || k == 7; }
bool mw_hover(int k) { return k == 2 || k == 6; }

int mw_price(const World& w, const std::string& t) {
    int p = w.price(t, 0);
    if (p > 0) return p;
    if (t == "GAPOWR") return 800;
    if (t == "GAPILE") return 500;
    if (t == "GAWEAP") return 2000;
    if (t == "GAAIRC") return 1000;
    if (t == "GATECH") return 2000;
    if (t == "GAYARD") return 1000;
    if (t == "GAPILL") return 500;
    if (t == "NASAM") return 1000;
    if (t == "ENGINEER") return 500;
    if (t == "GGI") return 400;
    if (t == "E1") return 200;
    if (t == "MTNK") return 700;
    if (t == "FV") return 600;
    if (t == "LST" || t == "LCRF") return 900;
    if (t == "DEST") return 1000;
    if (t == "AEGIS") return 1200;
    if (t == "BEAG") return 1200;
    return 0;
}

void mw_bsize(const std::string& t, int& bw, int& bh) {
    if (is_conyard(t)) { bw = 4; bh = 4; }
    else if (is_refinery(t)) { bw = 3; bh = 3; }
    else if (is_shipyard(t)) { bw = 4; bh = 4; }
    else if (is_war_factory(t)) { bw = 4; bh = 3; }
    else if (t == "GAAIRC" || t == "GATECH") { bw = 3; bh = 2; }
    else if (t == "GADEPT") { bw = 3; bh = 3; }
    else if (is_barracks(t)) { bw = 3; bh = 2; }
    else if (is_power(t) || t == "NASAM" || t == "GACSAM" || t == "NAFLAK" || t == "YAGGUN") { bw = 2; bh = 2; }
    else if (is_defense(t)) { bw = 1; bh = 1; }
    else { bw = 2; bh = 2; }
}

bool mw_blocked_by_building(const World& w, int x, int y, int margin = 0) {
    for (const Unit& b : w.buildings) {
        int bw, bh;
        if (b.type == "CAOILD") { bw = 2; bh = 2; }
        else mw_bsize(b.type, bw, bh);
        if (x >= b.x - margin && x < b.x + bw + margin && y >= b.y - margin && y < b.y + bh + margin) return true;
    }
    return false;
}

const std::vector<int>& land_field(const World& w, int sx, int sy) {
    static std::unordered_map<long long, std::vector<int>> cache;
    long long key = ((long long)sy << 10) | sx;
    auto it = cache.find(key);
    if (it != cache.end()) return it->second;
    std::vector<int> d(kCells * kCells, kBig);
    if (w.in(sx, sy) && mw_ground(w.kindAt(sx, sy))) {
        std::deque<int> q;
        d[sy * kCells + sx] = 0;
        q.push_back(sy * kCells + sx);
        const int dx[4] = {1, -1, 0, 0}, dy[4] = {0, 0, 1, -1};
        while (!q.empty()) {
            int cur = q.front();
            q.pop_front();
            int x = cur % kCells, y = cur / kCells;
            int nd = d[cur] + 1;
            for (int k = 0; k < 4; ++k) {
                int nx = x + dx[k], ny = y + dy[k];
                if (!w.in(nx, ny)) continue;
                if (!mw_ground(w.kindAt(nx, ny))) continue;
                int ni = ny * kCells + nx;
                if (d[ni] > nd) { d[ni] = nd; q.push_back(ni); }
            }
        }
    }
    return cache.emplace(key, std::move(d)).first->second;
}

bool derrick_approach(const World& w, int dx, int dy, int& ax, int& ay) {
    long best = LONG_MAX;
    ax = dx;
    ay = dy;
    bool found = false;
    for (int yy = dy - 2; yy <= dy + 3; ++yy)
        for (int xx = dx - 2; xx <= dx + 3; ++xx) {
            if (xx >= dx && xx <= dx + 1 && yy >= dy && yy <= dy + 1) continue;
            if (!w.in(xx, yy) || !mw_ground(w.kindAt(xx, yy))) continue;
            if (mw_blocked_by_building(w, xx, yy)) continue;
            int ex = xx < dx ? dx - xx : (xx > dx + 1 ? xx - (dx + 1) : 0);
            int ey = yy < dy ? dy - yy : (yy > dy + 1 ? yy - (dy + 1) : 0);
            int edge = std::max(ex, ey);
            long sc = (long)edge * 1000 + std::abs(xx - dx) + std::abs(yy - dy);
            if (sc < best) { best = sc; ax = xx; ay = yy; found = true; }
        }
    return found;
}

bool derrick_owned(const World& w, int dx, int dy) {
    for (const Unit& b : w.buildings)
        if (b.type == "CAOILD" && std::abs(b.x - dx) <= 1 && std::abs(b.y - dy) <= 1) return true;
    return false;
}

int free_ground_nbrs(const World& w, int x, int y) {
    const int dx[4] = {1, -1, 0, 0}, dy[4] = {0, 0, 1, -1};
    int n = 0;
    for (int k = 0; k < 4; ++k) {
        int nx = x + dx[k], ny = y + dy[k];
        if (!w.in(nx, ny) || !mw_ground(w.kindAt(nx, ny))) continue;
        if (mw_blocked_by_building(w, nx, ny, 0)) continue;
        ++n;
    }
    return n;
}

bool landing_from_field(const World& w, const std::vector<int>& d, int& lx, int& ly, int minD, int maxD, int minNbrs) {
    long best = LONG_MAX;
    lx = ly = -1;
    for (int y = 1; y < kCells - 1; ++y)
        for (int x = 1; x < kCells - 1; ++x) {
            if (!mw_ground(w.kindAt(x, y))) continue;
            int dd = d[y * kCells + x];
            if (dd < minD || dd > maxD || dd >= kBig) continue;
            if (mw_blocked_by_building(w, x, y, 0)) continue;
            int nb = free_ground_nbrs(w, x, y);
            if (nb < minNbrs) continue;
            long sc = (long)dd * 10 - (long)nb * 2;
            if (sc < best) { best = sc; lx = x; ly = y; }
        }
    return lx >= 0;
}

int water_dist(const World& w, int sx, int sy, int tx, int ty) {
    if (!w.in(sx, sy) || !mw_hover(w.kindAt(sx, sy))) return kBig;
    if (sx == tx && sy == ty) return 0;
    std::vector<int> d(kCells * kCells, -1);
    std::deque<int> q;
    d[sy * kCells + sx] = 0;
    q.push_back(sy * kCells + sx);
    const int dx[4] = {1, -1, 0, 0}, dy[4] = {0, 0, 1, -1};
    while (!q.empty()) {
        int cur = q.front();
        q.pop_front();
        int x = cur % kCells, y = cur / kCells;
        if (x == tx && y == ty) return d[cur];
        for (int k = 0; k < 4; ++k) {
            int nx = x + dx[k], ny = y + dy[k];
            if (!w.in(nx, ny) || d[ny * kCells + nx] >= 0) continue;
            if (!mw_hover(w.kindAt(nx, ny))) continue;
            d[ny * kCells + nx] = d[cur] + 1;
            q.push_back(ny * kCells + nx);
        }
    }
    return kBig;
}

int mw_occupants(const Unit& u) { return u.raw ? (int)(*u.raw)["occupants"].integer(-1) : -1; }
int mw_capacity(const Unit& u) { return u.raw ? (int)(*u.raw)["capacity"].integer(-1) : -1; }
int mw_pass_used(const Unit& u) { return u.raw ? (int)(*u.raw)["passengerSizeUsed"].integer(-1) : -1; }

struct MwState {
    std::string lstId;
    int lstMode = 0;  // 0 wait/load eng, 1 to derrick, 2 unload eng, 3 return, 4 load army, 5 to enemy, 6 unload army, 7 return2
    int modeSince = 0;
    int waveWX = -1, waveWY = -1, waveLX = -1, waveLY = -1;
    int enemyWX = -1, enemyWY = -1, enemyLX = -1, enemyLY = -1;
    int enemyCalcTick = -100000;
    int homeLX = -1, homeLY = -1, homeWX = -1, homeWY = -1;
    int homeCalcTick = -100000;
    int lastBoardTick = -100000;
    int trips = 0;
    std::unordered_map<std::string, std::string> role;  // home/boarding/aboard/field/army/boarding_army/aboard_army/invader
    std::unordered_map<std::string, int> engTarget;
    std::unordered_map<int, std::string> engClaim;  // derrick key -> eng id
    int engProduced = 0;
    int lastEngOrder = -100000;
    std::unordered_set<std::string> boardedSet;
    std::unordered_set<std::string> engIds;
    std::unordered_set<std::string> tankIds;
    bool waveDone = false;
    int enemyShipWX = -1, enemyShipWY = -1;
};
MwState g_mw;

bool is_mw_transport(const std::string& t) { return t == "LCRF" || t == "LST"; }

bool is_ground_combat(const std::string& t) {
    if (is_engineer(t) || is_harvester(t) || is_mcv(t)) return false;
    return t == "MTNK" || t == "FV" || t == "GGI" || t == "E1" || t == "MGTK" || t == "SREF" || t == "ROBO";
}

bool is_transport_army(const std::string& t) {
    return t == "MTNK" || t == "FV" || t == "MGTK" || t == "SREF" || t == "ROBO";
}

bool try_produce(World& w, Orders& o, const std::string& t, const char* cat) {
    if (w.cat_in_prod(cat) || o.cat_used(cat)) return false;
    int p = mw_price(w, t);
    if (w.credits < p) return false;
    const Action* a = w.find("produce", t, cat);
    if (!a) return false;
    return o.add(*a);
}

int home_stand_cell(const World& w, int& sx, int& sy) {
    sx = g_mw.homeLX; sy = g_mw.homeLY;
    if (g_mw.homeLX < 0) return 0;
    long best = LONG_MAX;
    const int dx[4] = {1, -1, 0, 0}, dy[4] = {0, 0, 1, -1};
    for (int k = 0; k < 4; ++k) {
        int nx = g_mw.homeLX + dx[k], ny = g_mw.homeLY + dy[k];
        if (!w.in(nx, ny) || !mw_ground(w.kindAt(nx, ny))) continue;
        if (mw_blocked_by_building(w, nx, ny, 0)) continue;
        long sc = dist2(nx, ny, w.baseX, w.baseY);
        if (sc < best) { best = sc; sx = nx; sy = ny; }
    }
    return sx != g_mw.homeLX || sy != g_mw.homeLY;
}

void update_home_shore(const World& w, const Unit& lst) {
    bool ok = g_mw.homeLX >= 0 && mw_ground(w.kindAt(g_mw.homeLX, g_mw.homeLY)) &&
              !mw_blocked_by_building(w, g_mw.homeLX, g_mw.homeLY, 0) &&
              w.tick - g_mw.homeCalcTick < 2000;
    if (ok) {
        int sx, sy;
        if (home_stand_cell(w, sx, sy)) return;
    }
    g_mw.homeCalcTick = w.tick;
    int best = kBig;
    int lx = -1, ly = -1;
    int bx = w.baseX, by = w.baseY;
    if (bx < 0 || by < 0) return;
    for (int y = std::max(0, by - 16); y <= std::min(kCells - 1, by + 16); ++y)
        for (int x = std::max(0, bx - 16); x <= std::min(kCells - 1, bx + 16); ++x) {
            if (!mw_ground(w.kindAt(x, y))) continue;
            if (mw_blocked_by_building(w, x, y, 0)) continue;
            if (free_ground_nbrs(w, x, y) < 2) continue;
            if (x == lst.x && y == lst.y) continue;
            int sc = dist2(x, y, bx, by) + w.nearest_water_dist(x, y, 30) * 12;
            if (sc < best) { best = sc; lx = x; ly = y; }
        }
    if (lx >= 0) {
        g_mw.homeLX = lx; g_mw.homeLY = ly;
        g_mw.homeWX = lx; g_mw.homeWY = ly;
    }
}

void compute_enemy_shore(World& w) {
    if (g_mw.enemyWX >= 0 && w.tick - g_mw.enemyCalcTick < 35) return;
    g_mw.enemyCalcTick = w.tick;
    int ex = w.enemyGX, ey = w.enemyGY;
    if (ex < 0 || ey < 0) { ex = w.enemy_target_x(); ey = w.enemy_target_y(); }
    if (ex < 0 || ey < 0) return;
    {
        int best = kBig, wx = -1, wy = -1;
        for (int r = 0; r <= 30 && wx < 0; ++r) {
            for (int yy = ey - r; yy <= ey + r; ++yy)
                for (int xx = ex - r; xx <= ex + r; ++xx) {
                    if (std::abs(xx - ex) != r && std::abs(yy - ey) != r) continue;
                    int k = w.kindAt(xx, yy);
                    if (k != 2) continue;
                    int d = std::abs(xx - ex) + std::abs(yy - ey);
                    if (d < best) { best = d; wx = xx; wy = yy; }
                }
        }
        if (wx >= 0) { g_mw.enemyShipWX = wx; g_mw.enemyShipWY = wy; }
    }
    int sx = -1, sy = -1;
    long bd = LONG_MAX;
    for (int r = 0; r <= 8 && sx < 0; ++r)
        for (int yy = ey - r; yy <= ey + r && sx < 0; ++yy)
            for (int xx = ex - r; xx <= ex + r; ++xx) {
                if (!mw_ground(w.kindAt(xx, yy))) continue;
                long d = dist2(xx, yy, ex, ey);
                if (d < bd) { bd = d; sx = xx; sy = yy; }
            }
    if (sx < 0) return;
    const std::vector<int>& f = land_field(w, sx, sy);
    long bestSc = LONG_MAX;
    int lx = -1, ly = -1;
    for (int y = 1; y < kCells - 1; ++y)
        for (int x = 1; x < kCells - 1; ++x) {
            if (!mw_ground(w.kindAt(x, y))) continue;
            int dd = f[y * kCells + x];
            if (dd < 7 || dd > 17 || dd >= kBig) continue;
            if (mw_blocked_by_building(w, x, y, 0)) continue;
            int nb = free_ground_nbrs(w, x, y);
            if (nb < 2) continue;
            int pen = 0;
            for (const Unit& e : w.enemies) {
                if (e.is_bld()) {
                    int ebw, ebh;
                    mw_bsize(e.type, ebw, ebh);
                    if (x >= e.x - 4 && x < e.x + ebw + 4 && y >= e.y - 4 && y < e.y + ebh + 4) { pen += 1000; break; }
                } else {
                    if (dist2(x, y, e.x, e.y) <= 36) { pen += 500; break; }
                }
            }
            long sc = (long)std::abs(dd - 12) * 25 - (long)nb * 8 + pen;
            if (sc < bestSc) { bestSc = sc; lx = x; ly = y; }
        }
    if (lx >= 0) {
        g_mw.enemyLX = lx; g_mw.enemyLY = ly;
        g_mw.enemyWX = lx; g_mw.enemyWY = ly;
    }
}

struct WaveTarget {
    int di = -1;
    int wx = -1, wy = -1, lx = -1, ly = -1;
    long score = LONG_MAX;
};

WaveTarget pick_derrick_wave(World& w, const Unit& lst) {
    WaveTarget best;
    std::vector<char> owned(w.derricks.size(), 0);
    for (size_t i = 0; i < w.derricks.size(); ++i)
        owned[i] = derrick_owned(w, w.derricks[i].first, w.derricks[i].second) ? 1 : 0;
    int nD = (int)w.derricks.size();
    // pick component with most unowned derricks
    std::vector<int> compBest(nD, 0);
    for (int i = 0; i < nD; ++i) {
        if (owned[i]) continue;
        int ax, ay;
        if (!derrick_approach(w, w.derricks[i].first, w.derricks[i].second, ax, ay)) continue;
        const std::vector<int>& f = land_field(w, ax, ay);
        int cnt = 0;
        for (int j = 0; j < nD; ++j) {
            if (owned[j]) continue;
            int bx, by;
            if (!derrick_approach(w, w.derricks[j].first, w.derricks[j].second, bx, by)) continue;
            if (f[by * kCells + bx] < kBig) ++cnt;
        }
        compBest[i] = cnt;
    }
    int maxComp = 0;
    for (int i = 0; i < nD; ++i) if (compBest[i] > maxComp) maxComp = compBest[i];
    if (maxComp <= 0) {
        // any unowned derrick (isolated) - pick nearest
        for (int i = 0; i < nD; ++i) {
            if (owned[i]) continue;
            long sc = dist2(w.baseX, w.baseY, w.derricks[i].first, w.derricks[i].second);
            if (sc < best.score) {
                int ax, ay, lx, ly;
                if (!derrick_approach(w, w.derricks[i].first, w.derricks[i].second, ax, ay)) continue;
                const std::vector<int>& f = land_field(w, ax, ay);
                if (!landing_from_field(w, f, lx, ly, 0, 8, 2)) continue;
                best = {i, lx, ly, lx, ly, sc};
            }
        }
        return best;
    }
    int startWX = g_mw.homeWX >= 0 ? g_mw.homeWX : lst.x;
    int startWY = g_mw.homeWY >= 0 ? g_mw.homeWY : lst.y;
    for (int i = 0; i < nD; ++i) {
        if (owned[i] || compBest[i] != maxComp) continue;
        int ax, ay, lx, ly;
        if (!derrick_approach(w, w.derricks[i].first, w.derricks[i].second, ax, ay)) continue;
        const std::vector<int>& f = land_field(w, ax, ay);
        if (!landing_from_field(w, f, lx, ly, 0, 8, 2)) continue;
        int wd = water_dist(w, startWX, startWY, lx, ly);
        int ld = f[ly * kCells + lx];
        long sc = (long)wd * 10 + (long)ld * 20 + dist2(w.baseX, w.baseY, w.derricks[i].first, w.derricks[i].second) / 50;
        if (sc < best.score) best = {i, lx, ly, lx, ly, sc};
    }
    return best;
}

bool has_capture_for(const World& w, const std::string& id, const Action*& out) {
    out = nullptr;
    for (const Action& a : w.actions)
        if (a.kind == "capture" && a.unit == id) { out = &a; return true; }
    return false;
}

const Action* find_unload(const World& w, const std::string& id) {
    for (const Action& a : w.actions)
        if (a.kind == "unload" && a.unit == id) return &a;
    return nullptr;
}

int weapon_range_cells_mw(const World& w, const Unit& u) {
    const TypeRule* r = w.rule(u.type);
    int raw = 0;
    if (r) raw = std::max(r->pRange, r->sRange);
    if (raw > 0) return std::max(2, raw / 256 + 2);
    return 7;
}

bool is_ship_type_mw(const std::string& t) {
    return t == "DEST" || t == "AEGIS" || t == "CARRIER" || t == "DLPH" || t == "LST" || t == "LCRF" || t == "SUB" ||
           t == "TYPH" || t == "DRED" || t == "SQD" || t == "BSUB";
}

int enemy_prio_mw(const Unit& e) {
    const std::string& t = e.type;
    if (e.is_bld()) {
        if (is_defense(t) || t == "TESLA" || t == "NALASR" || t == "NAFLAK" || t == "GTGCAN") return 5;
        if (t == "NACNST" || t == "GACNST" || t == "YACNST" || t == "NAWEAP" || t == "GAWEAP" || t == "YAWEAP" ||
            t == "NAYARD" || t == "GAYARD" || t == "YAYARD" || t == "NAHAND" || t == "GAPILE" || t == "YABRCK" ||
            t == "NAPOWR" || t == "GAPOWR" || t == "YAPOWR" || t == "NARADR" || t == "GAAIRC" ||
            t == "NATECH" || t == "GATECH" || t == "NAREFN" || t == "GAREFN" || t == "YAREFN") return 2;
        return 4;
    }
    if (is_engineer(t) || is_mcv(t) || is_harvester(t)) return 1;
    if (is_aircraft(t) || t == "BEAG" || t == "ZEP" || t == "ORCA" || is_ship_type_mw(t)) return 1;
    return 3;
}

bool enemy_blocked_cell(const World& w, int x, int y) {
    for (const Unit& e : w.enemies) {
        if (!e.is_bld()) continue;
        int bw, bh;
        mw_bsize(e.type, bw, bh);
        if (x >= e.x && x < e.x + bw && y >= e.y && y < e.y + bh) return true;
    }
    return false;
}

bool approach_cell(const World& w, int ux, int uy, int ax, int ay, int bw, int bh, int& ox, int& oy) {
    long best = LONG_MAX;
    ox = -1; oy = -1;
    for (int y = ay - 2; y <= ay + bh + 2; ++y)
        for (int x = ax - 2; x <= ax + bw + 2; ++x) {
            if (x >= ax && x < ax + bw && y >= ay && y < ay + bh) continue;
            if (!w.in(x, y) || !mw_ground(w.kindAt(x, y))) continue;
            if (mw_blocked_by_building(w, x, y, 0) || enemy_blocked_cell(w, x, y)) continue;
            long sc = dist2(x, y, ux, uy) + dist2(x, y, ax, ay) * 2;
            if (sc < best) { best = sc; ox = x; oy = y; }
        }
    return ox >= 0;
}

void engage_ground(World& w, Orders& o, const Unit& u, int fallbackX, int fallbackY, bool invader) {
    if (o.unit_used(u.id)) return;
    int rng = weapon_range_cells_mw(w, u);
    const Action* bestAtk = nullptr;
    long bestScore = LONG_MAX;
    const Unit* bestTgt = nullptr;
    long bestTgtScore = LONG_MAX;
    for (const Action& a : w.actions) {
        if (a.kind != "attack" || a.unit != u.id || a.target.empty()) continue;
        const Unit* e = nullptr;
        for (const Unit& en : w.enemies) if (en.id == a.target) { e = &en; break; }
        if (!e) continue;
        if (e->type == "SPYP" || e->type == "CAOILD") continue;
        if (!e->is_bld() && !mw_ground(w.kindAt(e->x, e->y))) continue;
        int tx = e->x + (e->is_bld() ? 1 : 0), ty = e->y + (e->is_bld() ? 1 : 0);
        int d = dist(u.x, u.y, tx, ty);
        if (d > rng + 1) continue;
        long prio = 0;
        if (e->is_bld()) prio = is_defense(e->type) ? 140 : 280;
        else if (e->type == "DOG") prio = -120;
        else if (is_engineer(e->type)) prio = -80;
        long sc = prio + (long)d * 12 - (long)e->hp / 4;
        if (sc < bestScore) { bestScore = sc; bestAtk = &a; }
    }
    for (const Unit& e : w.enemies) {
        if (e.type == "SPYP" || e.type == "CAOILD") continue;
        if (!e.is_bld() && !mw_ground(w.kindAt(e.x, e.y))) continue;
        int tx = e.x, ty = e.y;
        int d = dist(u.x, u.y, tx, ty);
        if (d > 28) continue;
        long prio = 0;
        if (e.is_bld()) prio = is_defense(e.type) ? 150 : 300;
        long sc = prio + (long)d * 12 - (long)e.hp / 4;
        if (sc < bestTgtScore) { bestTgtScore = sc; bestTgt = &e; }
    }
    if (bestAtk) { o.add(*bestAtk); return; }
    if (bestTgt) {
        int tx = bestTgt->x, ty = bestTgt->y;
        int ox = tx, oy = ty;
        if (bestTgt->is_bld()) {
            int bw, bh;
            mw_bsize(bestTgt->type, bw, bh);
            if (!approach_cell(w, u.x, u.y, tx, ty, bw, bh, ox, oy)) { ox = tx; oy = ty; }
        } else if (!mw_ground(w.kindAt(tx, ty))) {
            int ax, ay;
            if (approach_cell(w, u.x, u.y, tx, ty, 1, 1, ax, ay)) { ox = ax; oy = ay; }
        }
        if (!u.moving || u.destX < 0 || std::abs(u.destX - ox) > 1 || std::abs(u.destY - oy) > 1)
            o.attack_move(u, ox, oy);
        return;
    }
    if (invader) {
        int tx = fallbackX, ty = fallbackY;
        int bw = 4, bh = 4;
        if (w.enemyMem.size() > 0) {
            long bd = LONG_MAX;
            for (const EnemyMem& m : w.enemyMem) {
                if (!m.building) continue;
                long d = dist2(u.x, u.y, m.x, m.y);
                if (d < bd) { bd = d; tx = m.x; ty = m.y; bw = 3; bh = 3; }
            }
        }
        if (tx >= 0 && ty >= 0) {
            int ox = tx, oy = ty;
            if (!approach_cell(w, u.x, u.y, tx, ty, bw, bh, ox, oy)) { ox = tx; oy = ty; }
            if (!u.moving || u.destX < 0 || std::abs(u.destX - ox) > 1 || std::abs(u.destY - oy) > 1)
                o.attack_move(u, ox, oy);
        }
    }
}

void mw_production(World& w, Orders& o) {
    int pp = w.count_bld("GAPOWR");
    int barracks = w.count_bld("GAPILE");
    int yards = w.count_bld("GAYARD");
    int weaps = w.count_bld("GAWEAP");
    int radars = w.count_bld("GAAIRC");
    int pills = w.count_bld("GAPILL");
    int labs = w.count_bld("GATECH");
    int margin = w.powerOut - w.powerDrain;
    int cr = w.credits;
    int frame = w.frame;

    int engAlive = 0, engProd = 0, engAboard = 0;
    for (const Unit& u : w.units) if (is_engineer(u.type)) { ++engAlive; g_mw.engIds.insert(u.id); }
    if (w.in_prod("ENGINEER")) engProd = 1;
    for (auto& kv : g_mw.role) if (kv.second == "aboard") ++engAboard;
    int lstHave = 0;
    for (const Unit& u : w.units) if (is_mw_transport(u.type)) ++lstHave;
    int lstCnt = lstHave + ((w.in_prod("LCRF") || w.in_prod("LST")) ? 1 : 0);
    int destHave = 0;
    for (const Unit& u : w.units) if (u.type == "DEST") ++destHave;
    int destProd = w.in_prod("DEST") ? 1 : 0;
    int tanks = 0;
    for (const Unit& u : w.units) if (u.type == "MTNK" || u.type == "FV") { ++tanks; g_mw.tankIds.insert(u.id); }
    int tanksProd = (w.in_prod("MTNK") || w.in_prod("FV")) ? 1 : 0;
    int tanksTotal = (int)g_mw.tankIds.size() + tanksProd;
    int beag = 0;
    for (const Unit& u : w.units) if (u.type == "BEAG") ++beag;
    int beagProd = w.in_prod("BEAG") ? 1 : 0;

    // building queue
    if (!w.cat_in_prod("building")) {
        std::string want;
        if (pp < 1) want = "GAPOWR";
        else if (barracks < 1) want = "GAPILE";
        else if (yards < 1) want = "GAYARD";
        else if (weaps < 1) {
            if ((lstHave > 0 || w.in_prod("LCRF") || w.in_prod("LST")) && engAlive + engProd + engAboard >= 2) want = "GAWEAP";
            else if (cr >= 4200) want = "GAWEAP";
        }
        else if (pp < 2 && margin < 110) want = "GAPOWR";
        else if (labs < 1 && radars >= 1 && cr >= 5000 && (destHave + destProd >= 2) && tanksTotal >= 6) want = "GATECH";
        else if (radars < 1 && cr >= 2500 && tanksTotal >= 6 && (destHave + destProd >= 2)) want = "GAAIRC";
        else if (pp < 3 && margin < 80) want = "GAPOWR";
        if (!want.empty()) try_produce(w, o, want, "building");
    }

    // defense queue
    if (!w.cat_in_prod("defense")) {
        if (pills < 1 && barracks >= 1 && cr >= 500) try_produce(w, o, "GAPILL", "defense");
        else if (pills < 2 && barracks >= 1 && cr >= 700 && (lstHave > 0 || w.in_prod("LCRF") || w.in_prod("LST"))) try_produce(w, o, "GAPILL", "defense");
        else if (pills < 4 && frame > 20000 && cr >= 2500) try_produce(w, o, "GAPILL", "defense");
    }

    // infantry queue: engineers first, then a few GGI
    if (!w.cat_in_prod("infantry")) {
        int engTotal = (int)g_mw.engIds.size() + engProd;
        int unclaimed = 0;
        for (const auto& dd : w.derricks) if (!derrick_owned(w, dd.first, dd.second)) ++unclaimed;
        int engCap = 6;
        bool needEng = unclaimed > 0 && engTotal < engCap && frame < 36000 && (engTotal < 3 || g_mw.waveDone);
        if (needEng && barracks >= 1 && cr >= 500) try_produce(w, o, "ENGINEER", "infantry");
        else if (barracks >= 1 && cr >= 800) {
            int ggi = 0, e1 = 0;
            for (const Unit& u : w.units) { if (u.type == "GGI") ++ggi; else if (u.type == "E1") ++e1; }
            int cap = 4;
            if (ggi + e1 < cap) {
                if (cr >= 400 && ggi <= e1) try_produce(w, o, "GGI", "infantry");
                else if (cr >= 200) try_produce(w, o, "E1", "infantry");
            }
        }
    }

    // vehicle queue: MTNK tanks
    if (!w.cat_in_prod("vehicle")) {
        bool holdForNaval = yards >= 1 && tanksTotal >= 3 && (destHave + destProd) < 3 && cr < 1400;
        if (weaps >= 1 && tanks + tanksProd < 10 && cr >= 700 && !holdForNaval) {
            if (!try_produce(w, o, "MTNK", "vehicle")) try_produce(w, o, "FV", "vehicle");
        }
    }

    // aircraft
    if (!w.cat_in_prod("aircraft")) {
        if (radars >= 1 && beag + beagProd < 4 && cr >= 1200) try_produce(w, o, "BEAG", "aircraft");
    }

    // naval: first landing craft, then destroyer escort
    if (!w.cat_in_prod("naval")) {
        if (yards < 1) {
        } else if (lstCnt < 1) {
            if (!try_produce(w, o, "LCRF", "naval")) try_produce(w, o, "LST", "naval");
        } else if (destHave + destProd < 3 && cr >= 1000 && (frame > 3500 || tanksTotal >= 4)) {
            if (!try_produce(w, o, "DEST", "naval")) try_produce(w, o, "AEGIS", "naval");
        } else if (destHave + destProd < 4 && cr >= 1600 && tanksTotal >= 6) {
            try_produce(w, o, "DEST", "naval");
        }
    }
    (void)cr;
}

void mw_placement(World& w, Orders& o) {
    for (const char* cat : {"building", "defense", "infantry", "vehicle", "aircraft", "naval"}) {
        if (o.cat_used(cat)) continue;
        std::vector<const Action*> cands;
        for (const Action& a : w.actions)
            if (a.kind == "place" && a.category == cat) cands.push_back(&a);
        if (cands.empty()) continue;
        std::string type = cands[0]->type;
        const Action* best = nullptr;
        long bestScore = LONG_MAX;
        int bw, bh;
        mw_bsize(type, bw, bh);
        bool yard = is_shipyard(type);
        bool def = is_defense(type);
        int yards = w.count_bld("GAYARD");
        for (const Action* a : cands) {
            int cx = a->x + bw / 2, cy = a->y + bh / 2;
            long score = 0;
            bool onOre = false;
            for (int yy = a->y; yy < a->y + bh; ++yy)
                for (int xx = a->x; xx < a->x + bw; ++xx)
                    if (w.oreAt(xx, yy) > 0) onOre = true;
            if (onOre) score += 10000000;
            int crowd = 0;
            for (const Unit& b : w.buildings) {
                int obw, obh;
                mw_bsize(b.type, obw, obh);
                if (a->x < b.x + obw + 1 && a->x + bw + 1 > b.x && a->y < b.y + obh + 1 && a->y + bh + 1 > b.y) crowd += 10;
            }
            if (yard) {
                int wd = w.nearest_water_dist(cx, cy, 40);
                score += dist(cx, cy, w.baseX, w.baseY) * 100 + wd * 10 + crowd * 50;
            } else if (def) {
                int wd = w.nearest_water_dist(cx, cy, 40);
                if (wd > 1000) wd = 60;
                int d = dist(cx, cy, w.baseX, w.baseY);
                if (yards == 0) score += (long)wd * 260 + (long)d * 20 + crowd * 30;
                else score += std::abs(d - 5) * 120 + crowd * 60;
            } else {
                int wd = w.nearest_water_dist(cx, cy, 40);
                if (wd > 1000) wd = 60;
                int d = dist(cx, cy, w.baseX, w.baseY);
                if (yards == 0) score += (long)wd * 260 + (long)d * 35 + crowd * 40;
                else score += (long)std::abs(d - 4) * 140 + crowd * 70 + (long)wd * 5;
            }
            if (score < bestScore) { bestScore = score; best = a; }
        }
        if (best) o.add(*best);
    }
}

void mw_engineers(World& w, Orders& o) {
    const Unit* lst = nullptr;
    for (const Unit& u : w.units)
        if (is_mw_transport(u.type) && u.id == g_mw.lstId) { lst = &u; break; }
    if (!lst) {
        bool had = !g_mw.lstId.empty();
        for (const Unit& u : w.units)
            if (is_mw_transport(u.type)) { lst = &u; g_mw.lstId = u.id; g_mw.lstMode = g_mw.waveDone ? 4 : 0; g_mw.modeSince = w.tick; g_mw.boardedSet.clear(); break; }
        if (had && !lst) {
            for (auto it = g_mw.role.begin(); it != g_mw.role.end();) {
                if (it->second == "aboard" || it->second == "aboard_army" || it->second == "boarding" || it->second == "boarding_army" || it->second == "escort_board" || it->second == "aboard_escort") it = g_mw.role.erase(it);
                else ++it;
            }
            g_mw.lstId.clear();
        }
    }
    std::unordered_set<std::string> present;
    for (const Unit& u : w.units) present.insert(u.id);

    // transition vanished boarding units and unexpected exits
    for (auto& kv : g_mw.role) {
        if (present.count(kv.first)) {
            if (kv.second == "aboard") kv.second = "field";
            else if (kv.second == "aboard_army") kv.second = "invader";
            else if (kv.second == "aboard_escort") kv.second = "fieldguard";
            continue;
        }
        if (kv.second == "boarding") kv.second = "aboard";
        else if (kv.second == "boarding_army") kv.second = "aboard_army";
        else if (kv.second == "escort_board") kv.second = "aboard_escort";
    }

    if (!lst) return;
    update_home_shore(w, *lst);
    int standX = g_mw.homeLX, standY = g_mw.homeLY;
    home_stand_cell(w, standX, standY);
    std::string activeHome;
    {
        int best = kBig;
        for (const Unit& u : w.units) {
            if (!is_engineer(u.type)) continue;
            const std::string& r = g_mw.role[u.id];
            if (r == "boarding" && u.mission == "Enter") { activeHome = u.id; best = -1; break; }
            if (!r.empty() && r != "home" && r != "boarding") continue;
            if (best < 0) continue;
            if (mw_blocked_by_building(w, u.x, u.y, 0)) continue;
            int d = dist(u.x, u.y, standX, standY);
            if (d < best) { best = d; activeHome = u.id; }
        }
    }

    // release claims of engineers no longer present
    {
        std::unordered_set<std::string> engPresent;
        for (const Unit& u : w.units) if (is_engineer(u.type)) engPresent.insert(u.id);
        for (auto it = g_mw.engClaim.begin(); it != g_mw.engClaim.end();) {
            if (!engPresent.count(it->second)) it = g_mw.engClaim.erase(it);
            else ++it;
        }
    }
    auto try_capture = [&](const Unit& u) -> bool {
        const Action* bestCap = nullptr;
        long bd = LONG_MAX;
        int bestKey = -1;
        for (const Action& a : w.actions) {
            if (a.kind != "capture" || a.unit != u.id || a.target.empty()) continue;
            int tx = -1, ty = -1;
            for (const Unit& nb : w.neutrals) if (nb.id == a.target) { tx = nb.x; ty = nb.y; break; }
            if (tx < 0) for (const Unit& en : w.enemies) if (en.id == a.target) { tx = en.x; ty = en.y; break; }
            if (tx < 0) continue;
            int key = -1;
            for (const auto& d : w.derricks)
                if (std::abs(d.first - tx) <= 2 && std::abs(d.second - ty) <= 2) {
                    key = d.second * kCells + d.first;
                    break;
                }
            if (key < 0) continue;
            auto cl = g_mw.engClaim.find(key);
            if (cl != g_mw.engClaim.end() && cl->second != u.id) continue;
            long dd = dist2(u.x, u.y, tx, ty);
            if (dd < bd) { bd = dd; bestCap = &a; bestKey = key; }
        }
        if (!bestCap) return false;
        g_mw.engClaim[bestKey] = u.id;
        g_mw.engTarget[u.id] = bestKey;
        o.add(*bestCap);
        return true;
    };

    // engineers
    for (const Unit& u : w.units) {
        if (!is_engineer(u.type)) continue;
        std::string& role = g_mw.role[u.id];
        if (role.empty()) role = "home";
        if (role == "field") {
            if (try_capture(u)) continue;
        }
        if (role == "home" || role == "boarding") {
            if (g_mw.homeLX < 0) continue;
            if (role == "boarding" && u.mission == "Enter") continue;
            if (u.id != activeHome || g_mw.lstMode != 0) continue;
            const Unit& L = *lst;
            int dLst = std::abs(u.x - L.x) + std::abs(u.y - L.y);
            if (dLst <= 1 && dist(L.x, L.y, g_mw.homeWX, g_mw.homeWY) <= 1) {
                int occ = mw_occupants(L);
                int capc = mw_capacity(L);
                if (occ < 0 || capc < 0 || occ < capc) {
                    if (o.unit_used(u.id)) continue;
                    if (o.req(ra_arena::request::board(w.tick, u.id, L.id), u.id))
                        g_mw.boardedSet.insert(u.id);
                    role = "boarding";
                    g_mw.lastBoardTick = w.tick;
                    continue;
                }
            }
            if (u.x != standX || u.y != standY) {
                if (!u.moving || u.destX != standX || u.destY != standY)
                    o.move_if_needed(u, standX, standY, 0);
            }
            continue;
        }
        if (role == "field") {
            int curKey = -2;
            auto it = g_mw.engTarget.find(u.id);
            if (it != g_mw.engTarget.end()) curKey = it->second;
            auto validTarget = [&](int key) -> bool {
                int dx = key % kCells, dy = key / kCells;
                if (derrick_owned(w, dx, dy)) return false;
                auto cl = g_mw.engClaim.find(key);
                if (cl != g_mw.engClaim.end() && cl->second != u.id) return false;
                int ax, ay;
                if (!derrick_approach(w, dx, dy, ax, ay)) return false;
                const std::vector<int>& f = land_field(w, ax, ay);
                if (u.x < 0 || u.y < 0 || f[u.y * kCells + u.x] >= kBig) return false;
                return true;
            };
            if (curKey < 0 || !validTarget(curKey)) {
                if (curKey >= 0) {
                    auto cl = g_mw.engClaim.find(curKey);
                    if (cl != g_mw.engClaim.end() && cl->second == u.id) g_mw.engClaim.erase(cl);
                }
                long best = LONG_MAX; int bestKey = -1;
                for (const auto& d : w.derricks) {
                    int key = d.second * kCells + d.first;
                    if (!validTarget(key)) continue;
                    int ax, ay;
                    derrick_approach(w, d.first, d.second, ax, ay);
                    const std::vector<int>& f = land_field(w, ax, ay);
                    long dd = f[u.y * kCells + u.x];
                    if (dd < best) { best = dd; bestKey = key; }
                }
                if (bestKey >= 0) {
                    g_mw.engTarget[u.id] = bestKey;
                    g_mw.engClaim[bestKey] = u.id;
                    curKey = bestKey;
                } else {
                    // no reachable unclaimed derrick: idle
                    continue;
                }
            }
            int dx = curKey % kCells, dy = curKey / kCells;
            int ax, ay;
            if (!derrick_approach(w, dx, dy, ax, ay)) continue;
            int d = std::max(std::abs(u.x - ax), std::abs(u.y - ay));
            if (d > 1) {
                if (!u.moving || u.destX != ax || u.destY != ay) o.move_if_needed(u, ax, ay, 1);
            } else {
                // adjacent to derrick footprint: try capture candidates already handled; if none, try other adjacent cells
                // try moving one step toward derrick center-ish
                if (!u.moving && !o.unit_used(u.id)) {
                    static const int ox[8] = {1, 1, 0, -1, -1, -1, 0, 1};
                    static const int oy[8] = {0, 1, 1, 1, 0, -1, -1, -1};
                    for (int k = 0; k < 8; ++k) {
                        int nx = dx + (ox[k] > 0 ? 2 : (ox[k] < 0 ? -1 : (ox[k] == 1 ? 1 : 0)));
                        int ny = dy + (oy[k] > 0 ? 2 : (oy[k] < 0 ? -1 : 0));
                        if (!w.in(nx, ny) || !mw_ground(w.kindAt(nx, ny))) continue;
                        if (dist(nx, ny, u.x, u.y) != 1) continue;
                        if (nx >= dx && nx <= dx + 1 && ny >= dy && ny <= dy + 1) continue;
                        o.move(u, nx, ny);
                        break;
                    }
                }
            }
        }
    }
}

void mw_lst(World& w, Orders& o) {
    const Unit* lst = nullptr;
    for (const Unit& u : w.units)
        if (is_mw_transport(u.type) && u.id == g_mw.lstId) { lst = &u; break; }
    if (!lst) return;
    const Unit& L = *lst;
    if (o.unit_used(L.id)) return;
    update_home_shore(w, L);
    int occ = mw_occupants(L);
    if (occ < 0) occ = 0;

    auto setMode = [&](int m) {
        if (g_mw.lstMode != m) { g_mw.lstMode = m; g_mw.modeSince = w.tick; }
    };

    auto moveTo = [&](int x, int y, int tol) {
        if (x < 0 || y < 0) return;
        if (dist(L.x, L.y, x, y) <= tol) return;
        if (!L.moving || L.destX != x || L.destY != y) o.move_if_needed(L, x, y, tol);
    };

    if (g_mw.lstMode == 0) {
        // gather engineers
        moveTo(g_mw.homeWX, g_mw.homeWY, 0);
        bool atHome = dist(L.x, L.y, g_mw.homeWX, g_mw.homeWY) <= 1;
        int homeEng = 0, homeBoarding = 0;
        for (const Unit& u : w.units) if (is_engineer(u.type)) {
            const std::string& r = g_mw.role[u.id];
            if (r.empty() || r == "home" || r == "boarding") ++homeEng;
        }
        int wantEng = 3;
        int psu = mw_pass_used(L);
        if (psu < 0) psu = occ;
        bool tankAboard = occ >= 4 && psu >= 6;
        bool tankAtHomeOrProd = w.in_prod("MTNK") || w.in_prod("FV");
        for (const Unit& tu : w.units)
            if (is_transport_army(tu.type)) {
                const std::string& tr = g_mw.role[tu.id];
                if (tr.empty() || tr == "army" || tr == "boarding_army" || tr == "escort_board") tankAtHomeOrProd = true;
            }
        bool wantTank = !g_mw.waveDone && w.frame < 6500;
        if (atHome && g_mw.waveDone && occ == 0 && !tankAtHomeOrProd) { setMode(4); return; }
        bool departEng = occ >= wantEng;
        if (wantTank && !tankAboard) {
            if (!tankAtHomeOrProd && w.frame > 3500) { }
            else if (w.frame <= 5200) departEng = false;
        }
        if (wantTank && tankAboard) departEng = true;
        if (occ <= 0 && w.tick - g_mw.modeSince > 300) departEng = true;
        if (atHome && departEng && (occ > 0)) {
            WaveTarget wt = pick_derrick_wave(w, L);
            if (wt.di >= 0) {
                g_mw.waveWX = wt.wx; g_mw.waveWY = wt.wy;
                g_mw.waveLX = wt.lx; g_mw.waveLY = wt.ly;
                setMode(1);
            }
        }
        return;
    }
    if (g_mw.lstMode == 1) {
        if (occ <= 0) { setMode(3); return; }
        moveTo(g_mw.waveWX, g_mw.waveWY, 0);
        int d = dist(L.x, L.y, g_mw.waveWX, g_mw.waveWY);
        if (d <= 0 || (d <= 1 && w.tick - g_mw.modeSince > 120)) setMode(2);
        return;
    }
    if (g_mw.lstMode == 2) {
        const Action* un = find_unload(w, L.id);
        if (un) { o.add(*un); return; }
        if (L.moving && w.tick - g_mw.modeSince > 30) { o.stop(L); return; }
        if (occ <= 0) {
            for (auto& kv : g_mw.role) if (kv.second == "aboard") kv.second = "field";
            g_mw.boardedSet.clear();
            g_mw.waveDone = true;
            setMode(3);
            return;
        }
        // maybe still moving; try move closer
        if (dist(L.x, L.y, g_mw.waveWX, g_mw.waveWY) > 1) moveTo(g_mw.waveWX, g_mw.waveWY, 0);
        else if (w.tick - g_mw.modeSince > 200) { setMode(3); }
        return;
    }
    if (g_mw.lstMode == 3) {
        moveTo(g_mw.homeWX, g_mw.homeWY, 0);
        if (dist(L.x, L.y, g_mw.homeWX, g_mw.homeWY) <= 1) {
            int homeEng = 0;
            for (const Unit& eu : w.units) if (is_engineer(eu.type)) {
                const std::string& r = g_mw.role[eu.id];
                if (r.empty() || r == "home" || r == "boarding") ++homeEng;
            }
            setMode(homeEng > 0 ? 0 : 4);
        }
        return;
    }
    if (g_mw.lstMode == 4) {
        moveTo(g_mw.homeWX, g_mw.homeWY, 0);
        int capc = mw_capacity(L);
        int used = mw_pass_used(L);
        int waitT = w.tick - g_mw.modeSince;
        bool full = (capc > 0 && used >= capc) || (capc > 0 && occ >= capc);
        int availGround = 0;
        bool tankProd = w.in_prod("MTNK") || w.in_prod("FV");
        for (const Unit& u : w.units)
            if (is_transport_army(u.type)) {
                const std::string& r = g_mw.role[u.id];
                if (r.empty() || r == "army" || r == "boarding_army") ++availGround;
            }
        int destCnt = 0;
        for (const Unit& ou : w.units) if (ou.type == "DEST") ++destCnt;
        bool escortsReady = destCnt >= 3 || w.count_bld("GAYARD") == 0 || w.frame > 12500 || waitT > 2200;
        bool depart = false;
        if ((occ >= 4 || full) && escortsReady) depart = true;
        else if (occ >= 3 && escortsReady && availGround == 0 && !tankProd && waitT > 400) depart = true;
        else if (occ >= 3 && escortsReady && waitT > 1200) depart = true;
        else if (occ >= 2 && escortsReady && availGround == 0 && !tankProd && waitT > 900) depart = true;
        else if (waitT > 3000 && occ > 0) depart = true;
        if (depart) {
            compute_enemy_shore(w);
            if (g_mw.enemyWX >= 0) { setMode(5); }
        }
        return;
    }
    if (g_mw.lstMode == 5) {
        if (occ <= 0) { setMode(7); return; }
        moveTo(g_mw.enemyWX, g_mw.enemyWY, 0);
        int d = dist(L.x, L.y, g_mw.enemyWX, g_mw.enemyWY);
        if (d <= 0 || (d <= 1 && w.tick - g_mw.modeSince > 120)) setMode(6);
        return;
    }
    if (g_mw.lstMode == 6) {
        const Action* un = find_unload(w, L.id);
        if (un) { o.add(*un); return; }
        if (L.moving && w.tick - g_mw.modeSince > 30) { o.stop(L); return; }
        if (occ <= 0) {
            for (auto& kv : g_mw.role) if (kv.second == "aboard_army") kv.second = "invader";
            g_mw.boardedSet.clear();
            g_mw.trips++;
            setMode(7);
            return;
        }
        if (dist(L.x, L.y, g_mw.enemyWX, g_mw.enemyWY) > 1) moveTo(g_mw.enemyWX, g_mw.enemyWY, 0);
        else if (w.tick - g_mw.modeSince > 200) setMode(7);
        return;
    }
    if (g_mw.lstMode == 7) {
        moveTo(g_mw.homeWX, g_mw.homeWY, 0);
        if (dist(L.x, L.y, g_mw.homeWX, g_mw.homeWY) <= 1) {
            int homeEng = 0;
            for (const Unit& eu : w.units) if (is_engineer(eu.type)) {
                const std::string& r = g_mw.role[eu.id];
                if (r.empty() || r == "home" || r == "boarding") ++homeEng;
            }
            setMode(homeEng > 0 ? 0 : 4);
        }
        return;
    }
}

void mw_army(World& w, Orders& o) {
    const Unit* lst = nullptr;
    for (const Unit& u : w.units)
        if (is_mw_transport(u.type) && u.id == g_mw.lstId) { lst = &u; break; }
    int ex = w.enemy_target_x(), ey = w.enemy_target_y();
    if (ex < 0 || ey < 0) { ex = w.enemyGX; ey = w.enemyGY; }

    bool anyThreat = false;
    for (const Unit& e : w.enemies) {
        if (e.is_bld() || e.type == "SPYP") continue;
        if (is_ship_type_mw(e.type)) continue;
        if (!mw_ground(w.kindAt(e.x, e.y))) continue;
        int d = dist(e.x, e.y, w.baseX, w.baseY);
        int dl = g_mw.homeLX >= 0 ? dist(e.x, e.y, g_mw.homeLX, g_mw.homeLY) : 999;
        if (d <= 14 || dl <= 12) { anyThreat = true; break; }
    }
    int aStandX = g_mw.homeLX, aStandY = g_mw.homeLY;
    home_stand_cell(w, aStandX, aStandY);
    std::string activeArmy;
    bool escortLoad = lst && g_mw.lstMode == 0 && mw_occupants(*lst) >= 3 && !anyThreat;
    if (lst && (g_mw.lstMode == 4 || escortLoad) && g_mw.homeLX >= 0 && !anyThreat) {
        int best = kBig;
        for (const Unit& u : w.units) {
            bool okType = is_transport_army(u.type);
            if (!okType) continue;
            const std::string& r = g_mw.role[u.id];
            if ((r == "boarding_army" || r == "escort_board") && u.mission == "Enter") { activeArmy = u.id; best = -1; break; }
            if (!r.empty() && r != "army" && r != "boarding_army" && r != "escort_board") continue;
            if (best < 0) continue;
            if (mw_blocked_by_building(w, u.x, u.y, 0)) continue;
            int d = dist(u.x, u.y, aStandX, aStandY);
            if (d < best) { best = d; activeArmy = u.id; }
        }
    }

    for (const Unit& u : w.units) {
        if (is_engineer(u.type)) continue;
        if (!is_ground_combat(u.type)) continue;
        std::string& role = g_mw.role[u.id];
        if (role.empty()) role = "army";
        if (role == "invader") {
            engage_ground(w, o, u, ex, ey, true);
            continue;
        }
        if (role == "fieldguard") {
            bool en = false;
            for (const Unit& e : w.enemies) {
                if (e.is_bld() || e.type == "SPYP") continue;
                if (!mw_ground(w.kindAt(e.x, e.y))) continue;
                if (dist(u.x, u.y, e.x, e.y) <= 25) { en = true; break; }
            }
            if (en) engage_ground(w, o, u, u.x, u.y, false);
            continue;
        }
        if (role == "aboard_army" || role == "aboard_escort") continue;
        if (role == "boarding_army" || role == "escort_board") {
            bool esc = role == "escort_board";
            if (u.mission == "Enter" && ((!esc && g_mw.lstMode == 4) || (esc && g_mw.lstMode == 0))) continue;
            if ((!esc && g_mw.lstMode != 4) || (esc && g_mw.lstMode != 0)) { role = "army"; }
            else {
                const Unit& L = *lst;
                int dLst = std::abs(u.x - L.x) + std::abs(u.y - L.y);
                if (dLst <= 1 && dist(L.x, L.y, g_mw.homeWX, g_mw.homeWY) <= 1) {
                    if (!o.unit_used(u.id) && o.req(ra_arena::request::board(w.tick, u.id, L.id), u.id))
                        g_mw.boardedSet.insert(u.id);
                    continue;
                }
                if (u.x != aStandX || u.y != aStandY) {
                    if (!u.moving || u.destX != aStandX || u.destY != aStandY)
                        o.move_if_needed(u, aStandX, aStandY, 0);
                    continue;
                }
            }
        }
        if (role == "army") {
            if (anyThreat) { engage_ground(w, o, u, u.x, u.y, false); continue; }
            bool canLoad = lst && g_mw.homeLX >= 0 && u.id == activeArmy &&
                           (g_mw.lstMode == 4 || (g_mw.lstMode == 0 && mw_occupants(*lst) >= 3 && is_transport_army(u.type)));
            if (canLoad) {
                const Unit& L = *lst;
                int dLst = std::abs(u.x - L.x) + std::abs(u.y - L.y);
                if (dLst <= 1 && dist(L.x, L.y, g_mw.homeWX, g_mw.homeWY) <= 1) {
                    int occ = mw_occupants(L);
                    int capc = mw_capacity(L);
                    if (occ < 0 || capc < 0 || occ < capc) {
                        if (!o.unit_used(u.id) && o.req(ra_arena::request::board(w.tick, u.id, L.id), u.id)) {
                            g_mw.boardedSet.insert(u.id);
                            role = g_mw.lstMode == 0 ? "escort_board" : "boarding_army";
                        }
                        continue;
                    }
                }
                if (u.x != aStandX || u.y != aStandY) {
                    if (!u.moving || u.destX != aStandX || u.destY != aStandY)
                        o.move_if_needed(u, aStandX, aStandY, 0);
                }
                continue;
            }
        }
    }
}

void mw_air_navy(World& w, Orders& o) {
    int ex = w.enemy_target_x(), ey = w.enemy_target_y();
    if (ex < 0 || ey < 0) { ex = w.enemyGX; ey = w.enemyGY; }
    compute_enemy_shore(w);
    for (const Unit& u : w.units) {
        if (is_mw_transport(u.type)) continue;
        if (u.type == "DEST" || u.type == "AEGIS") {
            if (o.unit_used(u.id)) continue;
            int rng = weapon_range_cells_mw(w, u);
            const Action* bestAtk = nullptr;
            long bestScore = LONG_MAX;
            const Unit* bestTgt = nullptr;
            long bestTgtScore = LONG_MAX;
            for (const Action& a : w.actions) {
                if (a.kind != "attack" || a.unit != u.id || a.target.empty()) continue;
                const Unit* e = nullptr;
                for (const Unit& en : w.enemies) if (en.id == a.target) { e = &en; break; }
                if (!e) continue;
                int tx = e->x + (e->is_bld() ? 1 : 0), ty = e->y + (e->is_bld() ? 1 : 0);
                if (dist(u.x, u.y, tx, ty) > rng + 1) continue;
                long sc = (long)enemy_prio_mw(*e) * 1000 - (long)e->hp * 2 + dist(u.x, u.y, tx, ty);
                if (sc < bestScore) { bestScore = sc; bestAtk = &a; }
            }
            for (const Unit& e : w.enemies) {
                int tx = e.x + (e.is_bld() ? 1 : 0), ty = e.y + (e.is_bld() ? 1 : 0);
                int d = dist(u.x, u.y, tx, ty);
                if (d > 45) continue;
                long sc = (long)(e.is_bld() ? 50 : 0) + (long)d * 3;
                if (is_ship_type_mw(e.type)) sc -= 3000;
                if (sc < bestTgtScore) { bestTgtScore = sc; bestTgt = &e; }
            }
            if (bestAtk) { o.add(*bestAtk); continue; }
            int tx = g_mw.enemyShipWX, ty = g_mw.enemyShipWY;
            int destCnt = 0;
            std::string firstDest;
            for (const Unit& o2 : w.units) if (o2.type == "DEST") { ++destCnt; if (firstDest.empty() || o2.id < firstDest) firstDest = o2.id; }
            bool homeGuard = (destCnt < 3) || (u.id == firstDest);
            const Unit* lcrf = nullptr;
            for (const Unit& o2 : w.units) if (is_mw_transport(o2.type)) { lcrf = &o2; break; }
            bool escort = false;
            int escortX = -1, escortY = -1;
            if (lcrf && !homeGuard && dist(lcrf->x, lcrf->y, w.baseX, w.baseY) > 10) {
                long bd2 = LONG_MAX;
                for (int rr = 0; rr <= 16; ++rr) {
                    for (int yy = lcrf->y - rr; yy <= lcrf->y + rr; ++yy)
                        for (int xx = lcrf->x - rr; xx <= lcrf->x + rr; ++xx) {
                            if (std::abs(xx - lcrf->x) != rr && std::abs(yy - lcrf->y) != rr) continue;
                            if (w.kindAt(xx, yy) != 2) continue;
                            long d = dist2(xx, yy, lcrf->x, lcrf->y);
                            if (d < bd2) { bd2 = d; escortX = xx; escortY = yy; }
                        }
                    if (escortX >= 0) break;
                }
                if (escortX >= 0) { escort = true; tx = escortX; ty = escortY; }
            }
            if (homeGuard && g_mw.enemyShipWX >= 0) {
                int gx = w.baseX, gy = w.baseY;
                for (const Unit& b : w.buildings)
                    if (b.type == "GAYARD") { gx = b.x + 1; gy = b.y + 1; break; }
                int hwd = kBig, hx = -1, hy = -1;
                for (int r = 0; r <= 22 && hx < 0; ++r)
                    for (int yy = gy - r; yy <= gy + r; ++yy)
                        for (int xx = gx - r; xx <= gx + r; ++xx) {
                            if (std::abs(xx - gx) != r && std::abs(yy - gy) != r) continue;
                            int kk = w.kindAt(xx, yy);
                            if (kk != 2) continue;
                            int d = std::abs(xx - gx) + std::abs(yy - gy);
                            if (d >= 3 && d < hwd) { hwd = d; hx = xx; hy = yy; }
                        }
                if (hx >= 0) { tx = hx; ty = hy; }
            }
            if (bestTgt) {
                int bx = bestTgt->x + (bestTgt->is_bld() ? 1 : 0);
                int by = bestTgt->y + (bestTgt->is_bld() ? 1 : 0);
                if (escort && lcrf && dist(bx, by, lcrf->x, lcrf->y) > 16) { }
                else if (mw_hover(w.kindAt(bx, by))) { tx = bx; ty = by; }
                else if (is_ship_type_mw(bestTgt->type) && dist(u.x, u.y, bx, by) <= 30) { tx = bx; ty = by; }
                else if (homeGuard && dist(u.x, u.y, bx, by) <= 25) { tx = bx; ty = by; }
                else if (!homeGuard && !escort) {
                    int cw = -1, cx2 = -1, cy2 = -1;
                    for (int rr = 2; rr <= 18; ++rr) {
                        for (int yy = by - rr; yy <= by + rr; ++yy)
                            for (int xx = bx - rr; xx <= bx + rr; ++xx) {
                                if (std::abs(xx - bx) != rr && std::abs(yy - by) != rr) continue;
                                if (w.kindAt(xx, yy) != 2) continue;
                                int d = std::abs(xx - bx) + std::abs(yy - by);
                                if (cw < 0 || d < cw) { cw = d; cx2 = xx; cy2 = yy; }
                            }
                        if (cw >= 0) break;
                    }
                    if (cx2 >= 0) { tx = cx2; ty = cy2; }
                }
            }
            if (tx >= 0 && ty >= 0) {
                if (!u.moving || u.destX < 0 || std::abs(u.destX - tx) > 2 || std::abs(u.destY - ty) > 2) {
                    if (bestTgt) o.attack_move_if_needed(u, tx, ty, 3);
                    else o.move_if_needed(u, tx, ty, 3);
                }
            }
            continue;
        }
        if (u.type == "BEAG" || is_aircraft(u.type)) {
            if (o.unit_used(u.id)) continue;
            if (u.ammo == 0) continue;
            const Action* bestAtk = nullptr;
            long bestScore = LONG_MAX;
            for (const Action& a : w.actions) {
                if (a.kind != "attack" || a.unit != u.id || a.target.empty()) continue;
                const Unit* e = nullptr;
                for (const Unit& en : w.enemies) if (en.id == a.target) { e = &en; break; }
                if (!e) continue;
                if (is_defense(e->type) && (e->type == "NASAM" || e->type == "NAFLAK" || e->type == "GACSAM")) continue;
                long sc = (long)enemy_prio_mw(*e) * 1000 + dist(u.x, u.y, e->x, e->y);
                if (sc < bestScore) { bestScore = sc; bestAtk = &a; }
            }
            if (bestAtk) { o.add(*bestAtk); continue; }
            int tx = ex, ty = ey;
            if (w.enemyBX >= 0 && w.enemyBY >= 0) { tx = w.enemyBX + 1; ty = w.enemyBY + 1; }
            if (tx >= 0 && ty >= 0) {
                if (!u.moving || u.destX < 0 || std::abs(u.destX - tx) > 3 || std::abs(u.destY - ty) > 3)
                    o.attack_move_if_needed(u, tx, ty, 3);
            }
        }
    }
}

}  // namespace

void mw_hook(World& w, Orders& o) {
    if (w.buildings.empty() && w.units.empty()) return;
    mw_production(w, o);
    mw_placement(w, o);
    mw_engineers(w, o);
    mw_lst(w, o);
    mw_army(w, o);
    mw_air_navy(w, o);
}

}  // namespace bot
