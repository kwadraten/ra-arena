// taegeuk bot - army management: defence, rally, attack, scouting
#include "bot.hpp"

namespace bot {

namespace {

struct ArmyState {
    bool attacking = false;
    int sinceTick = 0;
    int retreatUntil = -1;
    int defendUntil = -1;
    std::unordered_map<std::string, int> lastDeploy;
    std::unordered_map<std::string, int> lastUndeploy;
    std::unordered_map<std::string, std::pair<std::string, int>> lastAttack;
    std::unordered_map<std::string, int> waitUntil;
    std::unordered_map<std::string, int> lastRallyTick;
    std::unordered_set<int> visitedStarts;
    bool visitedInit = false;
    std::string scoutId;
    int scoutAttempts = 0;
    int lastSawEnemyBldTick = -100000;
    int shoreTargetX = -1, shoreTargetY = -1;
    int shoreX = -1, shoreY = -1, patrolX = -1, patrolY = -1;
    int ownShoreX = -1, ownShoreY = -1;
    int lastShoreCalcTick = -100000;
};
ArmyState g_army;

using AtkMap = std::unordered_map<std::string, std::vector<const Action*>>;
using UnitMap = std::unordered_map<std::string, const Unit*>;

inline bool is_combat(const Unit& u) {
    const std::string& t = u.type;
    if (is_mcv(t) || is_harvester(t) || is_engineer(t)) return false;
    if (t == "SPY") return false;
    return u.cat == "infantry" || u.cat == "vehicle" || u.cat == "aircraft" || u.cat == "naval";
}
inline bool is_ship_type(const std::string& t) {
    return t == "DEST" || t == "AEGIS" || t == "CARRIER" || t == "DLPH" || t == "LST" || t == "SUB" ||
           t == "TYPH" || t == "DRED" || t == "SQD" || t == "BSUB";
}
inline bool is_ship(const Unit& u) { return u.cat == "naval" || is_ship_type(u.type); }
inline bool is_air(const Unit& u) { return u.cat == "aircraft" || is_aircraft(u.type); }

inline int unit_value(const World& w, const std::string& t) {
    int fb = 400;
    if (t == "E1" || t == "E2" || t == "INIT") fb = 200;
    else if (t == "GGI") fb = 400;
    else if (t == "MTNK" || t == "LTNK") fb = 700;
    else if (t == "HTNK") fb = 900;
    else if (t == "FV") fb = 600;
    else if (t == "BEAG" || t == "DEST") fb = 1200;
    return w.price(t, fb);
}

bool safe_cell_near(const World& w, int x, int y, int radius, int& ox, int& oy) {
    ox = x; oy = y;
    long best = LONG_MAX;
    for (int yy = std::max(0, y - radius); yy <= std::min(kCells - 1, y + radius); ++yy) {
        for (int xx = std::max(0, x - radius); xx <= std::min(kCells - 1, x + radius); ++xx) {
            int k = w.kindAt(xx, yy);
            if (k == 2 || k == 6 || k == 7) continue;
            if (k < 0) continue;
            long score = (long)dist2(xx, yy, x, y) * 10;
            if (k != 0) score += 25;
            if (w.oreAt(xx, yy) > 0) score += 120;
            bool nearB = false;
            for (const Unit& b : w.buildings)
                if (dist2(xx, yy, b.x + 1, b.y + 1) <= 5) { nearB = true; break; }
            if (nearB) score += 90;
            if (score < best) { best = score; ox = xx; oy = yy; }
        }
    }
    return best != LONG_MAX;
}

bool building_blocks(const World& w, int x, int y) {
    for (const Unit& b : w.buildings) {
        int bw = 2, bh = 2;
        const std::string& t = b.type;
        if (is_conyard(t)) { bw = 4; bh = 4; }
        else if (is_refinery(t)) { bw = 3; bh = 3; }
        else if (is_war_factory(t)) { bw = 4; bh = 3; }
        else if (t == "GAAIRC" || t == "GATECH") { bw = 3; bh = 2; }
        else if (is_shipyard(t)) { bw = 4; bh = 3; }
        else if (is_defense(t)) { bw = 1; bh = 1; }
        if (x >= b.x && x < b.x + bw && y >= b.y && y < b.y + bh) return true;
    }
    return false;
}

bool cell_passable(const World& w, int x, int y) {
    int k = w.kindAt(x, y);
    if (k < 0 || k == 2 || k == 6 || k == 7) return false;
    if (building_blocks(w, x, y)) return false;
    return true;
}

// home rally for land modes: right next to the conyard, on the enemy-facing side
bool pick_home_rally(const World& w, int bx, int by, int ex, int ey, int& ox, int& oy) {
    int cx = bx, cy = by;
    for (const Unit& b : w.buildings)
        if (is_conyard(b.type)) { cx = b.x + 2; cy = b.y + 2; break; }
    double ux = (double)(ex - cx), uy = (double)(ey - cy);
    double len = std::sqrt(ux * ux + uy * uy);
    if (len < 1.0) { ux = 0; uy = -1; len = 1; }
    ux /= len; uy /= len;
    double ix = cx + ux * 3.5, iy = cy + uy * 3.5;
    long best = LONG_MAX; ox = bx; oy = by;
    for (int yy = cy - 8; yy <= cy + 8; ++yy) {
        for (int xx = cx - 8; xx <= cx + 8; ++xx) {
            if (!w.in(xx, yy)) continue;
            int k = w.kindAt(xx, yy);
            if (k < 0 || k == 2 || k == 6 || k == 7) continue;
            if (building_blocks(w, xx, yy)) continue;
            if (w.oreAt(xx, yy) > 0) continue;
            long sc = (long)dist2(xx, yy, (int)std::lround(ix), (int)std::lround(iy)) * 30;
            sc += (long)dist2(xx, yy, cx, cy) * 4;
            if (k != 0 && k != 1 && k != 3) sc += 200;
            if (sc < best) { best = sc; ox = xx; oy = yy; }
        }
    }
    return best != LONG_MAX;
}

// choose a rally cell reachable from cells around our base, close to the ideal spot
bool pick_rally_cell(const World& w, int bx, int by, int idealx, int idealy, int& ox, int& oy) {
    const int R = 12;
    const int N = 2 * R + 1;
    std::vector<int> d(N * N, -1);
    auto at = [&](int x, int y) -> int& { return d[(y - (by - R)) * N + (x - (bx - R))]; };
    std::vector<std::pair<int, int>> q;
    q.reserve(N * N);
    for (int yy = std::max(0, by - R); yy <= std::min(kCells - 1, by + R); ++yy) {
        for (int xx = std::max(0, bx - R); xx <= std::min(kCells - 1, bx + R); ++xx) {
            if (std::abs(xx - bx) > 3 || std::abs(yy - by) > 3) continue;
            if (!cell_passable(w, xx, yy)) continue;
            at(xx, yy) = 0;
            q.push_back({xx, yy});
        }
    }
    size_t head = 0;
    while (head < q.size()) {
        int x = q[head].first, y = q[head].second; ++head;
        int cd = at(x, y);
        for (int k = 0; k < 4; ++k) {
            int nx = x + (k == 0 ? 1 : k == 1 ? -1 : 0);
            int ny = y + (k == 2 ? 1 : k == 3 ? -1 : 0);
            if (std::abs(nx - bx) > R || std::abs(ny - by) > R) continue;
            if (nx < 0 || ny < 0 || nx >= kCells || ny >= kCells) continue;
            if (at(nx, ny) >= 0 || !cell_passable(w, nx, ny)) continue;
            at(nx, ny) = cd + 1;
            q.push_back({nx, ny});
        }
    }
    long best = LONG_MAX; ox = idealx; oy = idealy;
    for (int yy = std::max(0, by - R); yy <= std::min(kCells - 1, by + R); ++yy) {
        for (int xx = std::max(0, bx - R); xx <= std::min(kCells - 1, bx + R); ++xx) {
            int pd = at(xx, yy);
            if (pd < 0) continue;
            int db = dist(xx, yy, bx, by);
            if (db < 4 || db > 6) continue;
            long sc = (long)pd * 6 + (long)dist2(xx, yy, idealx, idealy) * 3;
            if (w.oreAt(xx, yy) > 0) sc += 100;
            if (sc < best) { best = sc; ox = xx; oy = yy; }
        }
    }
    return best != LONG_MAX;
}

bool nearest_water_cell(const World& w, int x, int y, int radius, int& ox, int& oy) {
    long best = LONG_MAX; ox = -1; oy = -1;
    for (int yy = std::max(0, y - radius); yy <= std::min(kCells - 1, y + radius); ++yy) {
        for (int xx = std::max(0, x - radius); xx <= std::min(kCells - 1, x + radius); ++xx) {
            if (w.kindAt(xx, yy) != 2) continue;
            long d = dist2(xx, yy, x, y);
            if (d < best) { best = d; ox = xx; oy = yy; }
        }
    }
    return ox >= 0;
}

bool nearest_patrol_cell(const World& w, int sx, int sy, int& ox, int& oy) {
    long best = LONG_MAX; ox = sx; oy = sy;
    for (int yy = std::max(0, sy - 18); yy <= std::min(kCells - 1, sy + 18); ++yy) {
        for (int xx = std::max(0, sx - 18); xx <= std::min(kCells - 1, sx + 18); ++xx) {
            if (w.kindAt(xx, yy) != 2) continue;
            int d = dist(xx, yy, sx, sy);
            if (d < 8) continue;
            long score = std::abs(d - 12) * 10 + dist2(xx, yy, sx, sy) / 10;
            if (score < best) { best = score; ox = xx; oy = yy; }
        }
    }
    return best != LONG_MAX;
}

int nearest_start_index(const World& w, int x, int y) {
    if (!w.map) return -1;
    int best = -1; long bd = LONG_MAX;
    for (int i = 0; i < w.map->n; ++i) {
        long d = dist2(w.map->sx[i], w.map->sy[i], x, y);
        if (d < bd) { bd = d; best = i; }
    }
    return best;
}

bool near_own(const World& w, const std::vector<const Unit*>& harvesters, int x, int y, int radius) {
    long r2 = (long)radius * radius;
    for (const Unit& b : w.buildings)
        if (dist2(x, y, b.x + 1, b.y + 1) <= r2) return true;
    for (const Unit* h : harvesters)
        if (dist2(x, y, h->x, h->y) <= r2) return true;
    return false;
}

int weapon_range_cells(const World& w, const Unit& u) {
    const TypeRule* r = w.rule(u.type);
    int raw = 0;
    if (r) raw = std::max(r->pRange, r->sRange);
    if (raw > 0) return std::max(2, raw / 256 + 2);
    return 7;
}

int enemy_priority(const Unit& e, bool landMode = false) {
    const std::string& t = e.type;
    if (is_harvester(t)) return 0;
    if (e.is_bld()) {
        if (landMode) {
            if (t == "NAWEAP" || t == "GAWEAP" || t == "YAWEAP" || t == "NAREFN" || t == "GAREFN" ||
                t == "YAREFN" || t == "GACNST" || t == "NACNST" || t == "YACNST" || t == "NAHAND" ||
                t == "GAPILE" || t == "YABRCK") return 1;
            if (is_defense(t)) return 3;
            return 5;
        }
        if (is_defense(t)) return 5;
        if (t == "NAWEAP" || t == "GAWEAP" || t == "YAWEAP" || t == "NAREFN" || t == "GAREFN" ||
            t == "YAREFN" || t == "GACNST" || t == "NACNST" || t == "YACNST") return 2;
        return 4;
    }
    if (is_ship_type(t) || is_mcv(t)) return 1;
    if (e.cat == "vehicle" || t == "MTNK" || t == "HTNK" || t == "LTNK" || t == "FV" || t == "MGTK" ||
        t == "SREF" || t == "ROBO" || t == "APOC" || t == "V3")
        return 1;
    if (e.cat == "infantry" || is_infantry_type(t) || is_aircraft(t) || e.cat == "aircraft") return 3;
    return 3;
}

long land_score(const Unit& u, const Unit& e, bool landMode = false) {
    long s = (long)enemy_priority(e, landMode) * 700;
    s += (long)e.hp * 6;
    s += (long)std::min(dist(u.x, u.y, e.x, e.y), 80) * 3;
    return s;
}

bool air_avoid_type(const std::string& t) {
    return t == "NASAM" || t == "NAFLAK" || t == "SAM" || t == "FLAKT" || t == "HTK" || t == "GGI";
}

long air_score(const Unit& u, const Unit& e) {
    const std::string& t = e.type;
    if (air_avoid_type(t)) return LONG_MAX;
    int p = 5;
    if (is_harvester(t)) p = 0;
    else if (is_ship_type(t)) p = 1;
    else if (!e.is_bld() && e.cat == "vehicle") p = 1;
    else if (!e.is_bld() && (e.cat == "infantry" || is_infantry_type(t))) p = 2;
    else if (e.is_bld()) {
        if (t == "NAWEAP" || t == "GAWEAP" || t == "NAREFN" || t == "GAREFN" ||
            t == "GACNST" || t == "NACNST") p = 2;
        else if (is_defense(t)) p = 4;
        else p = 3;
    } else if (is_aircraft(t) || e.cat == "aircraft") p = 3;
    return (long)p * 100 + (long)e.hp * 3 + (long)dist(u.x, u.y, e.x, e.y) * 2;
}

long ship_score(const Unit& u, const Unit& e) {
    const std::string& t = e.type;
    int p = 4;
    if (e.cat == "naval" || is_ship_type(t)) p = 0;
    else if (is_harvester(t)) p = 1;
    else if (e.is_bld()) p = is_defense(t) ? 3 : 2;
    else if (e.cat == "vehicle" || is_mcv(t)) p = 2;
    else if (e.cat == "infantry" || is_infantry_type(t)) p = 3;
    return (long)p * 1000 + (long)e.hp * 4 + (long)dist(u.x, u.y, e.x, e.y) * 2;
}

template <class ScoreFn>
const Action* best_attack_candidate(const AtkMap& atk, const UnitMap& vis,
                                    const std::string& unitId, ScoreFn scoreFn, long& bestScore) {
    bestScore = LONG_MAX;
    const Action* best = nullptr;
    auto it = atk.find(unitId);
    if (it == atk.end()) return nullptr;
    for (const Action* a : it->second) {
        if (a->target.empty()) continue;
        auto vt = vis.find(a->target);
        if (vt == vis.end()) continue;
        long s = scoreFn(*vt->second);
        if (s < bestScore) { bestScore = s; best = a; }
    }
    return best;
}

}  // namespace

void combat_manage(World& w, Orders& o) {
    std::vector<const Unit*> army, ships, air, harvesters;
    for (const Unit& u : w.units) {
        if (is_harvester(u.type)) { harvesters.push_back(&u); continue; }
        if (!is_combat(u)) continue;
        if (is_ship(u)) ships.push_back(&u);
        else if (is_air(u)) air.push_back(&u);
        else army.push_back(&u);
    }
    const int bx = w.baseX, by = w.baseY;
    if (bx < 0) return;
    const bool landMode = (w.mode == "battle" || w.mode == "meatgrind" || w.mode.empty());
    ArmyState& st = g_army;

    int ex = w.enemyGX, ey = w.enemyGY;
    {
        long bsx = 0, bsy = 0; int bn = 0;
        for (const EnemyMem& m : w.enemyMem) {
            if (!m.building) continue;
            if (w.tick - m.lastSeen > 900) continue;
            if (dist(m.x, m.y, bx, by) <= 25) continue;  // ignore enemy-captured buildings at our own base
            bsx += m.x; bsy += m.y; ++bn;
        }
        if (bn > 0) { ex = (int)(bsx / bn); ey = (int)(bsy / bn); }
    }
    if (ex < 0 || ey < 0) { ex = bx + 20; ey = by; }
    const int frame = w.frame;

    // ---- index actions by unit (single pass over actions)
    AtkMap atk;
    std::unordered_map<std::string, const Action*> dep, undep;
    UnitMap vis;
    vis.reserve(w.enemies.size() * 2 + 4);
    bool sawEnemyBld = false;
    for (const Unit& e : w.enemies) {
        vis[e.id] = &e;
        if (e.is_bld()) sawEnemyBld = true;
    }
    if (sawEnemyBld) st.lastSawEnemyBldTick = w.tick;
    for (const Action& a : w.actions) {
        if (a.unit.empty()) continue;
        if (a.kind == "attack" && !a.target.empty()) {
            atk[a.unit].push_back(&a);
        } else if (a.kind == "deploy") {
            dep[a.unit] = &a;
        } else if (a.kind == "undeploy") {
            undep[a.unit] = &a;
        }
    }

    // ---- rally point ~5 cells from base toward enemy
    int dxe = ex - bx, dye = ey - by;
    int elen = std::max(1, (int)std::lround(std::sqrt((double)dxe * dxe + (double)dye * dye)));
    int idealx = bx + dxe * 5 / elen, idealy = by + dye * 5 / elen;
    idealx = std::max(0, std::min(kCells - 1, idealx));
    idealy = std::max(0, std::min(kCells - 1, idealy));
    int rx = idealx, ry = idealy;
    if (landMode) {
        // battle/meatgrind: all infantry defend at the base, never forward
        if (!pick_home_rally(w, bx, by, ex, ey, rx, ry)) { rx = idealx; ry = idealy; }
    } else if (!pick_rally_cell(w, bx, by, idealx, idealy, rx, ry)) {
        if (!safe_cell_near(w, idealx, idealy, 5, rx, ry)) { rx = idealx; ry = idealy; }
    }
    int hx = bx - dxe * 3 / elen, hy = by - dye * 3 / elen;
    hx = std::max(0, std::min(kCells - 1, hx));
    hy = std::max(0, std::min(kCells - 1, hy));
    safe_cell_near(w, hx, hy, 4, hx, hy);

    // ---- factory rally points (every ~60 ticks per building)
    for (const Unit& b : w.buildings) {
        const std::string& t = b.type;
        if (t != "GAWEAP" && t != "GAPILE" && t != "GAYARD" && t != "GAAIRC") continue;
        if (!b.has_cap("set_rally")) continue;
        auto it = st.lastRallyTick.find(b.id);
        int last = it == st.lastRallyTick.end() ? -100000 : it->second;
        if (w.tick - last < 60) continue;
        int tx = rx, ty = ry;
        if (t == "GAYARD") {
            int wx, wy;
            if (nearest_water_cell(w, b.x + 1, b.y + 1, 15, wx, wy)) { tx = wx; ty = wy; }
        }
        if (o.req(ra_arena::request::set_rally(w.tick, b.id, tx, ty), b.id))
            st.lastRallyTick[b.id] = w.tick;
    }

    // ---- threat assessment near our buildings/harvesters
    std::vector<const Unit*> threats;
    std::unordered_set<std::string> threatIds;
    long threatVal = 0;
    for (const Unit& e : w.enemies) {
        if (e.is_bld()) continue;
        if (landMode) {
            // land mode: only fight inside the base perimeter, never chase into the ore field
            if (dist(e.x, e.y, bx, by) > 12) continue;
        } else if (!near_own(w, harvesters, e.x, e.y, 20)) continue;
        threats.push_back(&e);
        threatIds.insert(e.id);
        if (!is_harvester(e.type)) threatVal += unit_value(w, e.type);
    }

    // ---- army/ship values and centroids
    long armyVal = 0, shipVal = 0;
    int cnt = 0, cx = bx, cy = by;
    long sumx = 0, sumy = 0;
    int fcnt = 0, fx = bx, fy = by;
    long fsumx = 0, fsumy = 0;
    for (const Unit* u : army) {
        armyVal += unit_value(w, u->type);
        sumx += u->x; sumy += u->y; ++cnt;
        if (!u->deployed && dist(u->x, u->y, bx, by) > 8) {
            fsumx += u->x; fsumy += u->y; ++fcnt;
        }
    }
    for (const Unit* u : air) armyVal += unit_value(w, u->type);
    for (const Unit* u : ships) shipVal += unit_value(w, u->type);
    if (cnt > 0) { cx = (int)(sumx / cnt); cy = (int)(sumy / cnt); }
    if (fcnt > 0) { fx = (int)(fsumx / fcnt); fy = (int)(fsumy / fcnt); }
    else { fx = cx; fy = cy; }

    long homeDefVal = 0;
    for (const Unit* u : army)
        if (dist(u->x, u->y, bx, by) <= 32) homeDefVal += unit_value(w, u->type);
    bool baseThreat = !threats.empty() && threatVal >= 2500 &&
                      threatVal > homeDefVal + 1500 &&
                      fcnt > 0 && dist(fx, fy, bx, by) > 25;
    if (baseThreat) st.defendUntil = w.tick + 80;

    // ---- attack / retreat state
    int threshold = 6000;
    if (w.mode == "meatgrind" || w.mode == "megawealth") threshold = 5000;
    if (landMode && frame < 16000) threshold = 9000;
    if (frame > 40000) threshold = std::min(threshold, 3500);
    if (frame > 70000) threshold = std::min(threshold, 2000);
    if (frame > 90000) threshold = std::min(threshold, 800);
    bool retreating = w.tick < st.retreatUntil;
    if (retreating) st.attacking = false;
    else {
        if (baseThreat && st.attacking) {
            st.attacking = false;
            st.waitUntil.clear();
        }
        if (!st.attacking && !army.empty() && armyVal >= threshold && !baseThreat && w.tick >= st.defendUntil) {
            st.attacking = true;
            st.sinceTick = w.tick;
        }
        if (st.attacking && armyVal < threshold * 35 / 100 && threats.empty()) st.attacking = false;
        if (st.attacking && fcnt > 0 && dist(fx, fy, bx, by) > 20) {
            long ourNear = 0, enemyNear = 0;
            for (const Unit* u : army)
                if (dist2(u->x, u->y, fx, fy) <= 25 * 25) ourNear += unit_value(w, u->type);
            for (const Unit& e : w.enemies) {
                if (e.is_bld() || is_harvester(e.type)) continue;
                if (dist2(e.x, e.y, fx, fy) <= 25 * 25) enemyNear += unit_value(w, e.type);
            }
            if (enemyNear > 0 && ourNear * 2 < enemyNear) {
                st.attacking = false;
                st.retreatUntil = w.tick + 50;
                retreating = true;
                st.waitUntil.clear();
            }
        }
    }

    // ---- enemy base start tracking / advancing to next candidate
    if (!retreating && st.attacking && fcnt > 0 && dist(fx, fy, ex, ey) <= 12) {
        long r2 = 20L * 20L;
        bool bldNear = false;
        for (const Unit& e : w.enemies)
            if (e.is_bld() && dist2(e.x, e.y, ex, ey) <= r2) { bldNear = true; break; }
        if (!bldNear) {
            for (const EnemyMem& m : w.enemyMem) {
                if (!m.building) continue;
                if (w.tick - m.lastSeen > 60) continue;
                if (dist2(m.x, m.y, ex, ey) <= r2) { bldNear = true; break; }
            }
        }
        if (!bldNear) {
            if (w.map && w.startIdx >= 0 && w.map->n > 1) {
                int cur = nearest_start_index(w, ex, ey);
                if (cur >= 0) st.visitedStarts.insert(cur);
                for (EnemyMem& m : w.enemyMem)
                    if (m.building && dist2(m.x, m.y, ex, ey) <= 30 * 30) m.lastSeen = -100000;
                int bestI = -1; long bestD = -1;
                for (int i = 0; i < w.map->n; ++i) {
                    if (i == w.startIdx || st.visitedStarts.count(i)) continue;
                    long d = dist2(w.map->sx[i], w.map->sy[i], bx, by);
                    if (d > bestD) { bestD = d; bestI = i; }
                }
                if (bestI < 0) {
                    st.visitedStarts.clear();
                    if (cur >= 0) st.visitedStarts.insert(cur);
                    for (int i = 0; i < w.map->n; ++i) {
                        if (i == w.startIdx || i == cur) continue;
                        long d = dist2(w.map->sx[i], w.map->sy[i], bx, by);
                        if (d > bestD) { bestD = d; bestI = i; }
                    }
                }
                if (bestI >= 0) {
                    w.enemyGX = w.map->sx[bestI];
                    w.enemyGY = w.map->sy[bestI];
                    w.enemyBX = -1; w.enemyBY = -1; w.enemyBaseSeenTick = -100000;
                    ex = w.enemyGX; ey = w.enemyGY;
                    st.waitUntil.clear();
                }
            }
        }
    }

    // ---- harvesters flee toward base when enemies are close
    for (const Unit* hp : harvesters) {
        const Unit& h = *hp;
        if (o.unit_used(h.id)) continue;
        bool danger = false;
        const long dangerR2 = landMode ? 144 : 64;
        for (const Unit& e : w.enemies) {
            if (e.is_bld()) continue;
            if (dist2(e.x, e.y, h.x, h.y) <= dangerR2) { danger = true; break; }
        }
        if (danger && dist(h.x, h.y, bx, by) > 3) {
            if (landMode) o.move_if_needed(h, hx, hy, 2);
            else o.move_if_needed(h, bx, by, 2);
        }
    }

    // ---- early scout: one cheap infantry toward the enemy guess
    std::string scoutId;
    if (!st.scoutId.empty()) {
        const Unit* su = nullptr;
        for (const Unit* u : army) if (u->id == st.scoutId) { su = u; break; }
        if (!su || w.enemyBX >= 0 || st.attacking || frame > 22000 || dist(su->x, su->y, ex, ey) <= 5) {
            st.scoutId.clear();
        } else {
            scoutId = st.scoutId;
            if (!o.unit_used(su->id)) {
                if (!su->deployed) o.move_if_needed(*su, ex, ey, 3);
            }
        }
    }
    if (!landMode && st.scoutId.empty() && !st.attacking && w.enemyBX < 0 && frame < 22000 &&
        st.scoutAttempts < 2 && army.size() >= 2) {
        const Unit* pick = nullptr;
        for (const Unit* u : army) {
            if (u->deployed) continue;
            if (u->type == "E1") { pick = u; break; }
            if (!pick && u->type == "GGI") pick = u;
        }
        if (pick && !o.unit_used(pick->id)) {
            st.scoutId = pick->id;
            ++st.scoutAttempts;
            scoutId = pick->id;
            o.move_if_needed(*pick, ex, ey, 3);
        }
    }

    const Unit* homeEB = nullptr;
    {
        int hd = 100000;
        for (const Unit& e : w.enemies) {
            if (!e.is_bld()) continue;
            int d = dist(e.x + 1, e.y + 1, bx, by);
            if (d <= 16 && d < hd) { hd = d; homeEB = &e; }
        }
    }

    auto march_to = [&](const Unit& u, int tx, int ty, int tol) -> bool {
        if (!u.moving && dist(u.x, u.y, tx, ty) <= tol) return false;
        return o.attack_move_if_needed(u, tx, ty, tol);
    };

    // GGI/E1 deploy toggles: the same deploy action undeploys a deployed unit
    auto try_undeploy = [&](const Unit& u) -> bool {
        if (!u.deployed || o.unit_used(u.id)) return false;
        auto it = dep.find(u.id);
        if (it == dep.end()) return false;
        auto lt = st.lastUndeploy.find(u.id);
        int last = lt == st.lastUndeploy.end() ? -100000 : lt->second;
        if (w.tick - last < 10) return false;
        if (o.add(*it->second)) { st.lastUndeploy[u.id] = w.tick; return true; }
        return false;
    };

    auto in_range = [&](const Unit& u, const Unit& e) -> bool {
        int r = weapon_range_cells(w, u);
        int exx = e.x, eyy = e.y;
        if (e.is_bld()) { exx += 1; eyy += 1; r += 2; }
        return dist(u.x, u.y, exx, eyy) <= r;
    };

    auto try_attack = [&](const Unit& u, const Action* a) -> bool {
        if (!a) return false;
        auto it = st.lastAttack.find(u.id);
        if (it != st.lastAttack.end() && it->second.first == a->target &&
            w.tick - it->second.second < 40 && u.mission == "Attack") return true;
        if (o.add(*a)) { st.lastAttack[u.id] = {a->target, w.tick}; return true; }
        return false;
    };

    // ---- land army
    int guardGGI = 0, guardE1 = 0;
    for (const Unit* pu : army) {
        const Unit& u = *pu;
        if (o.unit_used(u.id)) continue;
        if (o.full()) break;
        if (u.id == scoutId) continue;

        if (retreating && dist(u.x, u.y, bx, by) > 5) {
            if (u.deployed) {
                if (try_undeploy(u)) continue;
                continue;
            }
            o.move_if_needed(u, hx, hy, 3);
            continue;
        }

        // defence: engage threats near our base / harvesters
        if (!threats.empty()) {
            int nd = 100000; const Unit* nearT = nullptr;
            for (const Unit* t : threats) {
                int d = dist(u.x, u.y, t->x, t->y);
                if (d < nd) { nd = d; nearT = t; }
            }
            bool farAttack = st.attacking && dist(u.x, u.y, bx, by) > 40;
            int engageR = farAttack ? 25 : (landMode ? 16 : 35);
            if (nearT && nd <= engageR) {
                long bs = LONG_MAX;
                const Action* a = best_attack_candidate(atk, vis, u.id, [&](const Unit& e) -> long {
                    if (!threatIds.count(e.id)) return LONG_MAX;
                    if (!in_range(u, e)) return LONG_MAX;
                    if (is_engineer(e.type)) return -2000 + (long)e.hp * 6;
                    return land_score(u, e, landMode);
                }, bs);
                if (a && try_attack(u, a)) continue;
                if (o.full()) break;
                const Unit* bt = nullptr; long bts = LONG_MAX;
                for (const Unit* t : threats) {
                    long s = is_engineer(t->type) ? -2000 + (long)t->hp * 6 : land_score(u, *t, landMode);
                    if (s < bts) { bts = s; bt = t; }
                }
                if (bt) {
                    if (u.deployed) {
                        // land mode: dug-in defenders hold their position, never toggle
                        if (landMode) continue;
                        if (try_undeploy(u)) continue;
                        continue;
                    }
                    o.attack_move_if_needed(u, bt->x, bt->y, 1);
                    continue;
                }
            }
        }

        if (homeEB && dist(u.x, u.y, homeEB->x + 1, homeEB->y + 1) <= 35) {
            const std::string hid = homeEB->id;
            long bs = LONG_MAX;
            const Action* a = best_attack_candidate(atk, vis, u.id, [&](const Unit& e) -> long {
                if (e.id != hid) return LONG_MAX;
                if (!in_range(u, e)) return LONG_MAX;
                return land_score(u, e, landMode);
            }, bs);
            if (a && try_attack(u, a)) continue;
            if (o.full()) break;
            if (u.deployed) {
                if (landMode) continue;
                if (try_undeploy(u)) continue;
                continue;
            }
            int htx = homeEB->x + 1, hty = homeEB->y + 1;
            if (!u.moving && dist(u.x, u.y, htx, hty) <= 2) continue;
            o.attack_move_if_needed(u, htx, hty, 2);
            continue;
        }

        bool guardMode = false;
        if (st.attacking && dist(u.x, u.y, bx, by) <= 14) {
            int gCap = landMode ? 4 : 5, eCap = landMode ? 3 : 2;
            if (u.type == "GGI" && guardGGI < gCap) { guardMode = true; ++guardGGI; }
            else if (u.type == "E1" && guardE1 < eCap) { guardMode = true; ++guardE1; }
        }
        if (!st.attacking || guardMode) {
            // gather at our rally (also re-tasks units sent to the map rally)
            if (u.deployed && dist(u.x, u.y, rx, ry) > 3) {
                if (try_undeploy(u)) continue;
                continue;
            }
            if ((u.type == "GGI" || u.type == "E1") && !u.deployed && dist(u.x, u.y, rx, ry) <= 3) {
                auto it = dep.find(u.id);
                if (it != dep.end()) {
                    auto lt = st.lastDeploy.find(u.id);
                    int last = lt == st.lastDeploy.end() ? -100000 : lt->second;
                    if (w.tick - last >= 80) {
                        if (o.add(*it->second)) { st.lastDeploy[u.id] = w.tick; continue; }
                        if (o.full()) break;
                    }
                }
            }
            if (dist(u.x, u.y, rx, ry) > 3) o.move_if_needed(u, rx, ry, 2);
            continue;
        }

        // attacking: focus fire visible enemies via attack candidates
        if (!w.enemies.empty()) {
            long bs = LONG_MAX;
            const Action* a = best_attack_candidate(atk, vis, u.id, [&](const Unit& e) -> long {
                if (!in_range(u, e)) return LONG_MAX;
                return land_score(u, e, landMode);
            }, bs);
            if (a) {
                if (try_attack(u, a)) continue;
                if (o.full()) break;
            }
            const Unit* bt = nullptr; long bts = LONG_MAX;
            for (const Unit& e : w.enemies) {
                int tx = e.x + (e.is_bld() ? 1 : 0), ty = e.y + (e.is_bld() ? 1 : 0);
                if (dist2(u.x, u.y, tx, ty) > 35 * 35) continue;
                long s = land_score(u, e, landMode);
                if (s < bts) { bts = s; bt = &e; }
            }
            if (bt) {
                if (u.deployed) {
                    if (try_undeploy(u)) continue;
                    continue;
                }
                if (!u.moving && dist(u.x, u.y, bt->x, bt->y) <= 1) continue;
                o.attack_move_if_needed(u, bt->x, bt->y, 1);
                if (o.unit_used(u.id)) continue;
            }
        }

        if (u.deployed) {
            if (try_undeploy(u)) continue;
            continue;
        }

        // cohesion: units far ahead of the group wait for the rest
        if (fcnt >= 3 && dist(u.x, u.y, fx, fy) > 12 &&
            dist(u.x, u.y, ex, ey) + 4 < dist(fx, fy, ex, ey) &&
            dist(fx, fy, ex, ey) > 15) {
            int& wu = st.waitUntil[u.id];
            if (w.tick >= wu) {
                if (u.moving) o.stop(u);
                wu = w.tick + 25;
            }
            continue;
        }
        st.waitUntil.erase(u.id);
        march_to(u, ex, ey, 2);
    }

    // ---- aircraft
    for (const Unit* pu : air) {
        const Unit& u = *pu;
        if (o.unit_used(u.id)) continue;
        if (o.full()) break;
        if (u.ammo == 0) continue;  // reloading
        long bs = LONG_MAX;
        const Action* a = best_attack_candidate(atk, vis, u.id, [&](const Unit& e) -> long {
            long sc = air_score(u, e);
            if (sc == LONG_MAX) return LONG_MAX;
            if (dist(u.x, u.y, e.x, e.y) > 50 && !in_range(u, e)) return LONG_MAX;
            return sc;
        }, bs);
        if (a && bs < LONG_MAX) {
            if (try_attack(u, a)) continue;
            if (o.full()) break;
        }
        if (st.attacking) {
            int tx = ex, ty = ey;
            if (fcnt > 0 && dist(fx, fy, bx, by) > 15) { tx = fx; ty = fy; }
            if (!u.moving && dist(u.x, u.y, tx, ty) <= 4) continue;
            o.attack_move_if_needed(u, tx, ty, 4);
        } else if (!threats.empty()) {
            const Unit* bt = nullptr; long bd = LONG_MAX;
            for (const Unit* t : threats) {
                long d = dist2(u.x, u.y, t->x, t->y);
                if (d < bd) { bd = d; bt = t; }
            }
            if (bt) {
                if (!u.moving && dist(u.x, u.y, bt->x, bt->y) <= 2) continue;
                o.attack_move_if_needed(u, bt->x, bt->y, 2);
            }
        } else if (!army.empty() && dist(u.x, u.y, rx, ry) > 12) {
            if (!u.moving && dist(u.x, u.y, rx, ry) <= 4) continue;
            o.attack_move_if_needed(u, rx, ry, 4);
        }
    }

    // ---- ships
    if (!ships.empty()) {
        // shore target near enemy base / patrol point cache
        if (st.ownShoreX < 0) {
            int wx, wy;
            if (nearest_water_cell(w, bx, by, 45, wx, wy)) { st.ownShoreX = wx; st.ownShoreY = wy; }
        }
        if (st.shoreX < 0 || std::abs(ex - st.shoreTargetX) > 4 || std::abs(ey - st.shoreTargetY) > 4 ||
            w.tick - st.lastShoreCalcTick > 60) {
            int wx, wy;
            st.lastShoreCalcTick = w.tick;
            if (nearest_water_cell(w, ex, ey, 50, wx, wy)) {
                st.shoreX = wx; st.shoreY = wy;
                st.shoreTargetX = ex; st.shoreTargetY = ey;
                int px, py;
                if (nearest_patrol_cell(w, wx, wy, px, py)) { st.patrolX = px; st.patrolY = py; }
                else { st.patrolX = -1; st.patrolY = -1; }
            } else {
                st.shoreX = st.ownShoreX; st.shoreY = st.ownShoreY;
                st.shoreTargetX = ex; st.shoreTargetY = ey;
                st.patrolX = -1; st.patrolY = -1;
            }
        }
        bool enemyShipVisible = false;
        for (const Unit& e : w.enemies)
            if (!e.is_bld() && (e.cat == "naval" || is_ship_type(e.type) || is_harvester(e.type))) { enemyShipVisible = true; break; }
        bool advance = enemyShipVisible || shipVal >= 2500 || frame > 24000;
        if (frame > 45000 && shipVal >= 1000) advance = true;
        long ssx = 0, ssy = 0; int scnt = 0;
        for (const Unit* s : ships) { ssx += s->x; ssy += s->y; ++scnt; }
        int scx = scnt ? (int)(ssx / scnt) : bx;
        int scy = scnt ? (int)(ssy / scnt) : by;

        for (const Unit* pu : ships) {
            const Unit& u = *pu;
            if (o.unit_used(u.id)) continue;
            if (o.full()) break;
            long bs = LONG_MAX;
            const Action* a = best_attack_candidate(atk, vis, u.id, [&](const Unit& e) -> long {
                if (!in_range(u, e)) return LONG_MAX;
                return ship_score(u, e);
            }, bs);
            if (a && bs < LONG_MAX) {
                if (try_attack(u, a)) continue;
                if (o.full()) break;
            }
            if (advance && st.shoreX >= 0) {
                int tx = st.shoreX, ty = st.shoreY;
                if (dist(u.x, u.y, st.shoreX, st.shoreY) <= 8 && st.patrolX >= 0) {
                    bool odd = ((w.tick / 100) % 2) != 0;
                    tx = odd ? st.patrolX : st.shoreX;
                    ty = odd ? st.patrolY : st.shoreY;
                }
                if (scnt >= 3 && dist(u.x, u.y, scx, scy) > 12 &&
                    dist(u.x, u.y, tx, ty) + 4 < dist(scx, scy, tx, ty) &&
                    dist(scx, scy, tx, ty) > 15) {
                    int& wu = st.waitUntil[u.id];
                    if (w.tick >= wu) {
                        if (u.moving) o.stop(u);
                        wu = w.tick + 25;
                    }
                    continue;
                }
                st.waitUntil.erase(u.id);
                if (!u.moving && dist(u.x, u.y, tx, ty) <= 4) continue;
                o.attack_move_if_needed(u, tx, ty, 4);
            } else if (st.ownShoreX >= 0) {
                if (dist(u.x, u.y, st.ownShoreX, st.ownShoreY) > 8)
                    o.move_if_needed(u, st.ownShoreX, st.ownShoreY, 4);
            } else if (dist(u.x, u.y, rx, ry) > 12) {
                o.move_if_needed(u, rx, ry, 4);
            }
        }
    }
}

}  // namespace bot
