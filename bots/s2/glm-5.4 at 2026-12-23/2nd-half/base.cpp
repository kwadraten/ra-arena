// taegeuk bot - base management: deploy, placement, harvesters, engineers, rally, repairs
#include "bot.hpp"
#include "mapdata.h"

#include <cstdlib>
#include <cstring>

namespace bot {

namespace {

// ------------------------------------------------------------------ helpers
struct EngClaim {
    std::string eng;
    int tick = 0;
};

struct MinerWatch {
    int x = -1, y = -1, cargo = -1, tick = -100000, still = 0;
};

struct MoveRec {
    int x = -1, y = -1, tick = -100000;
};

std::unordered_map<std::string, MoveRec> g_moveRec;

// Issue a move without re-issuing it every tick while the unit is already on its way
// (march/move destinations can be intermediate path cells).
bool issue_move(World& w, Orders& o, const Unit& u, int x, int y, int tol) {
    if (!u.moving && dist(u.x, u.y, x, y) <= tol) return false;
    auto it = g_moveRec.find(u.id);
    if (it != g_moveRec.end() && std::abs(it->second.x - x) <= tol && std::abs(it->second.y - y) <= tol) {
        if (u.moving) return false;
        if (w.tick - it->second.tick < 20) return false;
    }
    if (!o.move(u, x, y)) return false;
    g_moveRec[u.id] = {x, y, w.tick};
    return true;
}

std::unordered_map<int, EngClaim> g_derrickClaim;      // derrick cell -> engineer
std::unordered_map<std::string, MinerWatch> g_minerWatch;
std::unordered_map<std::string, int> g_lastRally;      // factory id -> tick
std::unordered_map<std::string, int> g_stallSince;     // ready category -> tick when first seen without candidates

inline bool is_def_bld(const std::string& t) { return is_defense(t) || t == "GAPILL"; }

void bsize(const std::string& t, int& bw, int& bh) {
    if (is_conyard(t)) { bw = 4; bh = 4; }
    else if (is_refinery(t)) { bw = 3; bh = 3; }
    else if (is_shipyard(t)) { bw = 4; bh = 3; }
    else if (is_war_factory(t)) { bw = 4; bh = 3; }
    else if (t == "GAAIRC") { bw = 3; bh = 2; }
    else if (t == "GATECH") { bw = 3; bh = 2; }
    else if (t == "GADEPT") { bw = 3; bh = 3; }
    else if (is_barracks(t)) { bw = 2; bh = 2; }
    else if (is_power(t)) { bw = 2; bh = 2; }
    else if (t == "NASAM" || t == "GACSAM" || t == "NAFLAK" || t == "YAGGUN" || t == "ATESPK") { bw = 2; bh = 2; }
    else if (is_def_bld(t)) { bw = 1; bh = 1; }
    else if (t == "GAREFN") { bw = 3; bh = 3; }
    else { bw = 2; bh = 2; }
}

bool rect_has_ore(const World& w, int x, int y, int bw, int bh) {
    for (int yy = y; yy < y + bh; ++yy)
        for (int xx = x; xx < x + bw; ++xx)
            if (w.in(xx, yy) && w.oreAt(xx, yy) > 0) return true;
    return false;
}

int crowding(const World& w, int cx, int cy, int radius) {
    int s = 0;
    for (const Unit& b : w.buildings) {
        int d = dist(cx, cy, b.x + 1, b.y + 1);
        if (d <= radius) s += (radius + 1 - d);
    }
    return s;
}

bool near_conyard(const World& w, int x, int y, int bw, int bh) {
    for (const Unit& b : w.buildings) {
        if (!is_conyard(b.type)) continue;
        int cbw, cbh;
        bsize(b.type, cbw, cbh);
        if (x < b.x + cbw + 1 && x + bw + 1 > b.x && y < b.y + cbh + 1 && y + bh + 1 > b.y) return true;
    }
    return false;
}

int water_around(const World& w, int cx, int cy, int radius) {
    int n = 0;
    for (int yy = cy - radius; yy <= cy + radius; ++yy)
        for (int xx = cx - radius; xx <= cx + radius; ++xx)
            if (w.isWater(xx, yy)) ++n;
    return n;
}

bool nearest_water_cell(const World& w, int x, int y, int radius, int& wx, int& wy) {
    int best = 1000000;
    wx = wy = -1;
    for (int yy = std::max(0, y - radius); yy <= std::min(kCells - 1, y + radius); ++yy)
        for (int xx = std::max(0, x - radius); xx <= std::min(kCells - 1, x + radius); ++xx) {
            if (w.kindAt(xx, yy) != 2) continue;
            int d = std::abs(xx - x) + std::abs(yy - y);
            if (d < best) { best = d; wx = xx; wy = yy; }
        }
    return wx >= 0;
}

bool derrick_is_ours(const World& w, int dx, int dy) {
    for (const Unit& b : w.buildings)
        if (b.type == "CAOILD" && std::abs(b.x - dx) <= 1 && std::abs(b.y - dy) <= 1) return true;
    return false;
}

bool cell_free_land(const World& w, int x, int y, bool avoidOre, int margin = 1);

void derrick_approach_cell(const World& w, int dx, int dy, int ux, int uy, int& ax, int& ay) {
    long best = LONG_MAX;
    ax = dx; ay = dy;
    bool found = false;
    for (int yy = dy - 2; yy <= dy + 3; ++yy)
        for (int xx = dx - 2; xx <= dx + 3; ++xx) {
            // assume neutral tech building footprint ~2x2 anchored at (dx,dy)
            if (xx >= dx && xx <= dx + 1 && yy >= dy && yy <= dy + 1) continue;
            if (!cell_free_land(w, xx, yy, false, 1)) continue;
            int ex = xx < dx ? dx - xx : (xx > dx + 1 ? xx - (dx + 1) : 0);
            int ey = yy < dy ? dy - yy : (yy > dy + 1 ? yy - (dy + 1) : 0);
            int edge = std::max(ex, ey);
            long sc = (long)dist2(xx, yy, ux, uy) + (long)(edge - 1) * 150;
            if (sc < best) { best = sc; ax = xx; ay = yy; found = true; }
        }
    if (!found) { ax = dx; ay = dy; }
}

bool is_key_building(const std::string& t) {
    return is_conyard(t) || is_refinery(t) || is_war_factory(t) || is_barracks(t) || is_radar(t) || is_shipyard(t);
}

bool cell_free_land(const World& w, int x, int y, bool avoidOre, int margin) {
    if (!w.in(x, y)) return false;
    int k = w.kindAt(x, y);
    if (k == 2 || k < 0) return false;
    if (avoidOre && w.oreAt(x, y) > 0) return false;
    for (const Unit& b : w.buildings) {
        int bw, bh;
        bsize(b.type, bw, bh);
        if (x >= b.x - margin && x < b.x + bw + margin && y >= b.y - margin && y < b.y + bh + margin)
            return false;
    }
    return true;
}

bool find_free_near(const World& w, int cx, int cy, int radius, bool avoidOre, int& fx, int& fy) {
    long best = LONG_MAX;
    fx = fy = -1;
    for (int yy = cy - radius; yy <= cy + radius; ++yy)
        for (int xx = cx - radius; xx <= cx + radius; ++xx) {
            if (!cell_free_land(w, xx, yy, avoidOre, 1)) continue;
            long d = dist2(xx, yy, cx, cy);
            if (d < best) { best = d; fx = xx; fy = yy; }
        }
    return fx >= 0;
}

// pick an ore cell near (ux,uy) that is least contested; searches expanding radii
bool pick_ore_cell(const World& w, int ux, int uy, const std::unordered_set<int>& claimed, int& ox, int& oy) {
    const int radii[] = {50, 100, 180};
    for (int r : radii) {
        long best = LONG_MAX;
        ox = oy = -1;
        for (int yy = std::max(0, uy - r); yy <= std::min(kCells - 1, uy + r); ++yy)
            for (int xx = std::max(0, ux - r); xx <= std::min(kCells - 1, ux + r); ++xx) {
                int v = w.oreAt(xx, yy);
                if (v <= 0) continue;
                long d = (long)dist2(ux, uy, xx, yy);
                if (claimed.count(w.idx(xx, yy))) d += 150;
                // slight preference for richer cells
                d = d * 100 / (100 + std::min(v, 4000) / 200);
                if (d < best) { best = d; ox = xx; oy = yy; }
            }
        if (ox >= 0) return true;
    }
    return false;
}

const Action* pick_place(const World& w, const std::vector<const Action*>& cands, const std::string& type) {
    if (cands.empty()) return nullptr;
    const Action* best = nullptr;
    long bestScore = LONG_MAX;
    int bw = 2, bh = 2;
    bsize(type, bw, bh);
    const bool ref = is_refinery(type);
    const bool yard = is_shipyard(type);
    const bool def = is_def_bld(type);
    const bool aa = type == "NASAM" || type == "GACSAM" || type == "NAFLAK" || type == "YAGGUN";
    const bool naval = w.mode == "navalwar";

    int ex = w.enemyBX >= 0 ? w.enemyBX : w.enemyGX;
    int ey = w.enemyBY >= 0 ? w.enemyBY : w.enemyGY;

    for (const Action* a : cands) {
        int cx = a->x + bw / 2, cy = a->y + bh / 2;
        long score = 0;
        bool onOre = rect_has_ore(w, a->x, a->y, bw, bh);
        if (onOre) score += 10000000;

        if (ref) {
            int ox = -1, oy = -1;
            long od = 700;
            if (w.nearest_ore(cx, cy, 50, ox, oy))
                od = (long)std::sqrt((double)dist2(cx, cy, ox, oy));
            score += od * 1000;
            // second refinery should prefer a different ore cluster
            if (ox >= 0) {
                for (const Unit& b : w.buildings) {
                    if (!is_refinery(b.type)) continue;
                    int dr = dist(ox, oy, b.x + 1, b.y + 1);
                    if (dr < 10) score += (11 - dr) * 180;
                }
            }
            score += crowding(w, cx, cy, 3) * 60;
            if (near_conyard(w, a->x, a->y, bw, bh)) score += 800;
            if (cx < 0 || cy < 0) score += 1000;
        } else if (yard) {
            int wd = w.nearest_water_dist(cx, cy, 40);
            if (wd >= 100000) wd = 80;
            int wc = water_around(w, cx, cy, naval ? 9 : 6);
            score += wd * 250 - wc * (naval ? 45 : 12);
            score += dist(cx, cy, w.baseX, w.baseY) * 5;
        } else if (def) {
            const bool landMode = (w.mode == "battle" || w.mode == "meatgrind" || w.mode.empty());
            if (aa) {
                score += dist(cx, cy, w.baseX, w.baseY) * 100;
                score += crowding(w, cx, cy, 2) * 40;
            } else if (landMode) {
                // pillboxes between the base and the enemy approach, just outside the conyard
                int rx = w.baseX, ry = w.baseY;
                for (const Unit& b : w.buildings)
                    if (is_conyard(b.type)) { rx = b.x + 2; ry = b.y + 2; break; }
                int d = dist(cx, cy, rx, ry);
                if (d < 3) score += (3 - d) * 500;
                else if (d > 9) score += (d - 9) * 350;
                score += crowding(w, cx, cy, 2) * 60;
                if (ex >= 0 && ey >= 0) {
                    double ux = (double)(ex - rx), uy = (double)(ey - ry);
                    double len = std::sqrt(ux * ux + uy * uy);
                    if (len > 1.0) {
                        ux /= len; uy /= len;
                        double vx = cx - rx, vy = cy - ry;
                        double dot = vx * ux + vy * uy;
                        double perp = std::abs(vx * uy - vy * ux);
                        score += (long)(std::abs(dot - 5.5) * 260.0 + perp * 200.0);
                        if (dot < 2.0) score += 2500;
                    }
                }
            } else {
                // nearest own refinery as anchor, else base centre
                int rx = w.baseX, ry = w.baseY;
                long bestRef = LONG_MAX;
                for (const Unit& b : w.buildings) {
                    if (!is_refinery(b.type)) continue;
                    long d = dist2(cx, cy, b.x + 1, b.y + 1);
                    if (d < bestRef) { bestRef = d; rx = b.x + 1; ry = b.y + 1; }
                }
                int d = dist(cx, cy, rx, ry);
                if (d < 3) score += (3 - d) * 500;
                else if (d > 6) score += (d - 6) * 350;
                else score += std::abs(d - 4) * 50;
                score += crowding(w, cx, cy, 2) * 25;
                if (ex >= 0 && ey >= 0) {
                    double ux = (double)(ex - rx), uy = (double)(ey - ry);
                    double len = std::sqrt(ux * ux + uy * uy);
                    if (len > 1.0) {
                        ux /= len; uy /= len;
                        double vx = cx - rx, vy = cy - ry;
                        double dot = vx * ux + vy * uy;
                        double perp = std::abs(vx * uy - vy * ux);
                        score -= (long)(dot * 90);
                        score += (long)(perp * 110);
                        if (dot < 0) score += (long)(-dot * 150);
                    }
                }
            }
        } else {
            // power / barracks / war factory / airfield / tech: compact near conyard with spacing
            int db = dist(cx, cy, w.baseX, w.baseY);
            score += std::abs(db - 4) * 130;
            score += crowding(w, cx, cy, 3) * 70;
        }

        // in naval mode expand the base toward the shore so a shipyard becomes placeable
        if (naval && !yard && !def) {
            int wd = w.nearest_water_dist(cx, cy, 40);
            if (wd < 100000) score += wd * 320;
        }

        if (score < bestScore) { bestScore = score; best = a; }
    }
    return best;
}

void manage_harvesters(World& w, Orders& o) {
    std::unordered_set<int> claimedCells;
    // prune dead miner watch entries
    if (g_minerWatch.size() > 64) g_minerWatch.clear();

    for (const Unit& u : w.units) {
        if (!is_harvester(u.type) || o.unit_used(u.id)) continue;

        bool attacked = false;
        const bool landMode = (w.mode == "battle" || w.mode == "meatgrind" || w.mode.empty());
        const long fleeR2 = landMode ? 144 : 64;
        for (const Unit& e : w.enemies) {
            if (e.is_bld() && !is_def_bld(e.type)) continue;
            if (is_engineer(e.type) || is_mcv(e.type) || is_harvester(e.type)) continue;
            if (dist2(u.x, u.y, e.x, e.y) <= fleeR2) { attacked = true; break; }
        }
        if (attacked) {
            int dBase = dist(u.x, u.y, w.baseX, w.baseY);
            if (dBase > 5) {
                int fx = -1, fy = -1;
                int hx = w.baseX, hy = w.baseY;
                if (landMode) {
                    int exg = w.enemyBX >= 0 ? w.enemyBX : w.enemyGX;
                    int eyg = w.enemyBY >= 0 ? w.enemyBY : w.enemyGY;
                    if (exg >= 0 && eyg >= 0) {
                        double dx = (double)(w.baseX - exg), dy = (double)(w.baseY - eyg);
                        double len = std::sqrt(dx * dx + dy * dy);
                        if (len > 1.0) {
                            hx = w.baseX + (int)std::lround(dx / len * 4.0);
                            hy = w.baseY + (int)std::lround(dy / len * 4.0);
                        }
                    }
                }
                if (!find_free_near(w, hx, hy, 5, false, fx, fy)) {
                    if (!find_free_near(w, w.baseX, w.baseY, 6, false, fx, fy)) { fx = w.baseX; fy = w.baseY; }
                }
                issue_move(w, o, u, fx, fy, 3);
                continue;
            }
        }

        bool busy = u.mission == "Harvest" || u.mission == "Unload" || u.mission == "Return" ||
                    u.mission == "Enter" || u.mission == "Loading" || u.mission == "Gathering";
        if (u.moving) busy = true;

        // stuck detection: Harvest mission with no movement and no cargo change for a long time
        MinerWatch& mw = g_minerWatch[u.id];
        bool stuck = false;
        if (u.mission == "Harvest" && !u.moving) {
            if (mw.x == u.x && mw.y == u.y && mw.cargo == u.cargo && w.tick - mw.tick <= 3) ++mw.still;
            else mw.still = 0;
            mw.x = u.x; mw.y = u.y; mw.cargo = u.cargo; mw.tick = w.tick;
            if (mw.still > 60) { stuck = true; mw.still = 0; }
        } else {
            mw.x = u.x; mw.y = u.y; mw.cargo = u.cargo; mw.tick = w.tick; mw.still = 0;
        }

        if (busy && !stuck) continue;

        if (stuck) {
            // ore under the miner is likely depleted: retarget to nearby known ore
            int ox = -1, oy = -1;
            long best = LONG_MAX;
            for (int yy = std::max(0, u.y - 80); yy <= std::min(kCells - 1, u.y + 80); ++yy)
                for (int xx = std::max(0, u.x - 80); xx <= std::min(kCells - 1, u.x + 80); ++xx) {
                    if (w.oreAt(xx, yy) <= 0) continue;
                    long d = (long)dist2(u.x, u.y, xx, yy);
                    if (d < 9) d += 3000;  // do not pick the exact cell we are stuck on
                    if (claimedCells.count(w.idx(xx, yy))) d += 150;
                    if (d < best) { best = d; ox = xx; oy = yy; }
                }
            if (ox >= 0) {
                claimedCells.insert(w.idx(ox, oy));
                issue_move(w, o, u, ox, oy, 1);
            }
            continue;
        }

        // idle miner: choose a harvest candidate, spread across ore cells
        const Action* bestH = nullptr;
        long bestScore = LONG_MAX;
        for (const Action& a : w.actions) {
            if (a.kind != "harvest" || a.unit != u.id) continue;
            int key = w.idx(a.x, a.y);
            long d = (long)dist2(u.x, u.y, a.x, a.y);
            if (claimedCells.count(key)) d += 120;
            if (w.nearest_ore_dist(a.x, a.y) > 8) d += 400;
            // prefer richer cells a little
            int ov = w.oreAt(a.x, a.y);
            if (ov > 0) d -= std::min(ov, 2000) / 200;
            if (d < bestScore) { bestScore = d; bestH = &a; }
        }
        if (bestH) {
            claimedCells.insert(w.idx(bestH->x, bestH->y));
            o.add(*bestH);
            continue;
        }

        // no harvest candidate: move to nearest known ore cell
        int ox = -1, oy = -1;
        if (pick_ore_cell(w, u.x, u.y, claimedCells, ox, oy)) {
            claimedCells.insert(w.idx(ox, oy));
            issue_move(w, o, u, ox, oy, 1);
        } else if (u.cargo > 0) {
            // full but no ore known: head to nearest refinery to unload
            int rx = -1, ry = -1; long bestR = LONG_MAX;
            for (const Unit& b : w.buildings) {
                if (!is_refinery(b.type)) continue;
                long d = dist2(u.x, u.y, b.x + 1, b.y + 1);
                if (d < bestR) { bestR = d; rx = b.x + 1; ry = b.y + 1; }
            }
            if (rx >= 0) {
                int fx = -1, fy = -1;
                if (!find_free_near(w, rx, ry, 5, false, fx, fy)) { fx = rx; fy = ry; }
                issue_move(w, o, u, fx, fy, 2);
            }
        }
    }
}

void manage_engineers(World& w, Orders& o) {
    const bool derrickModes = w.mode == "megawealth" || w.mode == "navalwar" || !w.derricks.empty();

    // release claims whose engineer died or whose derrick became ours
    for (auto it = g_derrickClaim.begin(); it != g_derrickClaim.end();) {
        int key = it->first;
        int dx = key % kCells, dy = key / kCells;
        bool alive = false;
        for (const Unit& u : w.units)
            if (u.id == it->second.eng && is_engineer(u.type)) { alive = true; break; }
        if (!alive || derrick_is_ours(w, dx, dy)) it = g_derrickClaim.erase(it);
        else ++it;
    }

    int engIndex = 0;
    for (const Unit& u : w.units) {
        if (!is_engineer(u.type)) continue;
        int myIndex = engIndex++;
        if (o.unit_used(u.id)) continue;

        // 1. capture candidate currently offered
        const Action* cap = nullptr;
        long bestD = LONG_MAX;
        int bestKey = -1;
        for (const Action& a : w.actions) {
            if (a.kind != "capture" || a.unit != u.id) continue;
            const Unit* nb = nullptr;
            for (const Unit& n : w.neutrals)
                if (n.id == a.target) { nb = &n; break; }
            if (!nb || nb->type != "CAOILD") continue;
            if (derrick_is_ours(w, nb->x, nb->y)) continue;
            int key = w.idx(nb->x, nb->y);
            auto cl = g_derrickClaim.find(key);
            if (cl != g_derrickClaim.end() && cl->second.eng != u.id) continue;
            long d = dist2(u.x, u.y, nb->x, nb->y);
            if (d < bestD) { bestD = d; cap = &a; bestKey = key; }
        }
        if (cap) {
            g_derrickClaim[bestKey] = {u.id, w.tick};
            o.add(*cap);
            continue;
        }

        // 2. move to nearest unclaimed derrick (map table + visible neutrals)
        if (derrickModes) {
            int tx = -1, ty = -1;
            bestD = LONG_MAX;
            auto consider = [&](int dx, int dy) {
                if (derrick_is_ours(w, dx, dy)) return;
                int key = w.idx(dx, dy);
                auto cl = g_derrickClaim.find(key);
                if (cl != g_derrickClaim.end() && cl->second.eng != u.id) return;
                long d = dist2(u.x, u.y, dx, dy);
                if (d < bestD) { bestD = d; tx = dx; ty = dy; }
            };
            for (const auto& p : w.derricks) consider(p.first, p.second);
            for (const Unit& nb : w.neutrals)
                if (nb.type == "CAOILD") consider(nb.x, nb.y);
            if (tx >= 0) {
                g_derrickClaim[w.idx(tx, ty)] = {u.id, w.tick};
                int ax = tx, ay = ty;
                derrick_approach_cell(w, tx, ty, u.x, u.y, ax, ay);
                issue_move(w, o, u, ax, ay, 1);
                continue;
            }
        }

        // 3. repair a damaged key building if a candidate is offered
        const Action* rep = nullptr;
        int bestPri = 1000;
        for (const Action& a : w.actions) {
            if (a.kind != "engineer_repair" || a.unit != u.id) continue;
            const Unit* b = nullptr;
            for (const Unit& own : w.buildings)
                if (own.id == a.target) { b = &own; break; }
            if (!b || !is_key_building(b->type) || b->hp >= 65 || b->constructing) continue;
            int pri = is_conyard(b->type) ? 0 : (is_refinery(b->type) ? 1 : 2);
            if (pri < bestPri) { bestPri = pri; rep = &a; }
        }
        if (rep) { o.add(*rep); continue; }

        // 4. nothing to do: stay near base (spread a little around it)
        int fx = -1, fy = -1;
        static const int ox[8] = {3, 3, 0, -3, -3, -3, 0, 3};
        static const int oy[8] = {0, 3, 3, 3, 0, -3, -3, -3};
        int px = w.baseX + ox[myIndex % 8], py = w.baseY + oy[myIndex % 8];
        if (!find_free_near(w, px, py, 3, false, fx, fy)) {
            if (!find_free_near(w, w.baseX, w.baseY, 6, false, fx, fy)) { fx = w.baseX; fy = w.baseY; }
        }
        if (dist(u.x, u.y, fx, fy) > 4) issue_move(w, o, u, fx, fy, 2);
    }
}

void manage_rallies(World& w, Orders& o) {
    for (const Unit& b : w.buildings) {
        if (b.type != "GAWEAP" && b.type != "GAPILE" && b.type != "GAYARD" && b.type != "GAAIRC") continue;
        if (!b.has_cap("set_rally")) continue;
        if (o.unit_used(b.id)) continue;
        auto it = g_lastRally.find(b.id);
        if (it != g_lastRally.end() && w.tick - it->second < 60) continue;

        int bw, bh;
        bsize(b.type, bw, bh);
        int fcx = b.x + bw / 2, fcy = b.y + bh / 2;
        double dx = (double)(w.baseX - fcx), dy = (double)(w.baseY - fcy);
        double len = std::sqrt(dx * dx + dy * dy);
        if (len < 0.5) { dx = 0; dy = 1; len = 1; }
        dx /= len; dy /= len;
        int prefX = fcx + (int)std::lround(dx * 3.0);
        int prefY = fcy + (int)std::lround(dy * 3.0);

        long best = LONG_MAX;
        int tx = -1, ty = -1;
        for (int yy = prefY - 4; yy <= prefY + 4; ++yy)
            for (int xx = prefX - 4; xx <= prefX + 4; ++xx) {
                if (!w.in(xx, yy)) continue;
                int k = w.kindAt(xx, yy);
                if (k == 2 || k < 0) continue;
                bool occupied = false;
                for (const Unit& ob : w.buildings) {
                    int obw, obh;
                    bsize(ob.type, obw, obh);
                    if (xx >= ob.x - 1 && xx < ob.x + obw + 1 && yy >= ob.y - 1 && yy < ob.y + obh + 1) {
                        occupied = true; break;
                    }
                }
                if (occupied) continue;
                long sc = dist2(xx, yy, prefX, prefY) * 60;
                if (w.oreAt(xx, yy) > 0) sc += 6000;
                if (k == 0) sc += 0;
                else if (k == 1) sc += 60;
                else if (k == 3) sc += 30;
                else sc += 400;
                // keep near the factory (~3 cells) and free of blocking units
                int df = dist(xx, yy, fcx, fcy);
                sc += std::abs(df - 3) * 40;
                for (const Unit& u : w.units)
                    if (u.x == xx && u.y == yy) { sc += 150; break; }
                if (sc < best) { best = sc; tx = xx; ty = yy; }
            }
        if (tx >= 0 && best < 20000) {
            if (o.req(ra_arena::request::set_rally(w.tick, b.id, tx, ty), b.id))
                g_lastRally[b.id] = w.tick;
        }
    }
}

}  // namespace


// When the engine does not deliver matchInfo (no negotiated capability), recover
// the static map tables/mode from the known maps using our start cell.
void ensure_map_tables(World& w) {
    static bool loaded = false;
    auto set_mode = [&](const char* file) {
        if (!w.mode.empty()) return;
        if (std::strcmp(file, "XMP32S8.MAP") == 0) w.mode = "battle";
        else if (std::strcmp(file, "TOUROFEGYPT.MAP") == 0) w.mode = "meatgrind";
        else if (std::strcmp(file, "XTSUNAMI.MAP") == 0) w.mode = "navalwar";
        else if (std::strcmp(file, "XMP10S4.MAP") == 0) w.mode = "megawealth";
    };
    if (w.map) {
        set_mode(w.map->file);
        if (w.derricks.empty())
            for (int i = 0; i < w.map->nd; ++i) w.derricks.push_back({w.map->dx[i], w.map->dy[i]});
        return;
    }
    if (loaded || w.baseX < 0 || w.baseY < 0) return;
    int bestMap = -1, bestStart = -1;
    long bestD = LONG_MAX;
    for (int m = 0; m < (int)(sizeof(kMaps) / sizeof(kMaps[0])); ++m) {
        for (int i = 0; i < kMaps[m].n; ++i) {
            long d = dist2(w.baseX, w.baseY, kMaps[m].sx[i], kMaps[m].sy[i]);
            if (d < bestD) { bestD = d; bestMap = m; bestStart = i; }
        }
    }
    if (bestMap < 0 || bestD > 16) return;  // wait until MCV/conyard sits at a start
    w.map = &kMaps[bestMap];
    w.startIdx = bestStart;
    w.mapName.assign(w.map->file);
    if (w.enemyGX < 0 || (w.enemyGX == 100 && w.enemyGY == 100)) {
        int p = w.map->pair[bestStart];
        w.enemyGX = w.map->sx[p];
        w.enemyGY = w.map->sy[p];
    }
    for (int i = 0; i < w.map->nd; ++i) w.derricks.push_back({w.map->dx[i], w.map->dy[i]});
    set_mode(w.map->file);
    // load terrain kinds (0 clear, 1 beach, 2 water, 3 rough, 5 resource, ...) and ore cells
    std::string up;
    for (const char* c = w.map->file; *c; ++c) up.push_back(*c >= 'a' && *c <= 'z' ? (char)(*c - 32) : *c);
    for (const MapData& md : kMapData) {
        std::string up2;
        for (const char* c = md.file; *c; ++c) up2.push_back(*c >= 'a' && *c <= 'z' ? (char)(*c - 32) : *c);
        if (up2 != up) continue;
        const char* k = md.kinds;
        int i = 0;
        while (*k && i < md.w * md.h) {
            int run = (int)(std::strchr(kMapAlphabet, *k) - kMapAlphabet) + 1; ++k;
            int v = (int)(std::strchr(kMapAlphabet, *k) - kMapAlphabet); ++k;
            if (v == 12) v = -1;
            for (int r = 0; r < run && i < md.w * md.h; ++r, ++i) {
                int x = md.x0 + i % md.w, y = md.y0 + i / md.w;
                if (w.in(x, y)) w.kind[w.idx(x, y)] = (int8_t)v;
            }
        }
        const char* o = md.ore;
        while (*o) {
            int x = std::atoi(o);
            while (*o && *o != ',') ++o;
            if (*o) ++o;
            int y = std::atoi(o);
            while (*o && *o != ',') ++o;
            if (*o) ++o;
            int g = std::atoi(o);
            while (*o && *o != ';') ++o;
            if (*o) ++o;
            if (w.in(x, y) && w.oreAt(x, y) == 0) w.ore[w.idx(x, y)] = (int16_t)(g ? 2 : 1);
        }
        break;
    }
    loaded = true;
}

void base_manage(World& w, Orders& o) {
    ensure_map_tables(w);
    if (w.mode == "navalwar") naval_hook(w, o);

    // 1. deploy MCV
    for (const Unit& u : w.units) {
        if (!is_mcv(u.type)) continue;
        if (w.mode == "navalwar") continue;  // naval hook moves the MCV to the shore and deploys there
        const Action* a = w.find_for_unit("deploy", u.id);
        if (a) { o.add(*a); continue; }
        // cannot deploy here: nudge toward own start cell
        if (w.map && w.startIdx >= 0 && w.tick % 4 == 0) {
            int tx = w.map->sx[w.startIdx], ty = w.map->sy[w.startIdx];
            if (tx != u.x || ty != u.y) o.move_if_needed(u, tx, ty);
        }
    }

    // 2. place ready buildings (one per category) - always place when candidates exist
    std::unordered_map<std::string, std::vector<const Action*>> byCat;
    for (const Action& a : w.actions)
        if (a.kind == "place") byCat[a.category].push_back(&a);
    const char* catOrder[] = {"building", "defense", "infantry", "vehicle", "aircraft", "naval"};
    for (const char* cname : catOrder) {
        auto it = byCat.find(cname);
        if (it == byCat.end() || it->second.empty()) {
            if (w.cat_ready(cname)) {
                auto st = g_stallSince.find(cname);
                if (st == g_stallSince.end()) g_stallSince[cname] = w.tick;
            }
            continue;
        }
        g_stallSince.erase(cname);
        std::vector<const Action*>& v = it->second;
        const std::string type = v[0]->type;
        const Action* pick = pick_place(w, v, type);
        if (pick) o.add(*pick);
    }

    // 3. harvesters
    manage_harvesters(w, o);

    // 4. engineers: capture derricks / repair
    manage_engineers(w, o);

    // 5. factory rally points (~every 60 ticks)
    manage_rallies(w, o);

    // 6. repair damaged buildings (not during heavy attack with low credits)
    int nearEnemies = 0;
    for (const Unit& e : w.enemies) {
        if (e.is_bld() && !is_def_bld(e.type)) continue;
        if (dist(e.x, e.y, w.baseX, w.baseY) <= 20) ++nearEnemies;
    }
    bool heavyAttack = nearEnemies >= 4;
    const bool landMode = (w.mode == "battle" || w.mode == "meatgrind" || w.mode.empty());
    if (landMode) {
        // repair only when there is a real surplus: repairs must not starve unit production
        if (w.credits > 1200) {
            for (const Unit& b : w.buildings) {
                if (b.hp >= 60 || b.constructing || o.unit_used(b.id)) continue;
                if (!is_conyard(b.type) && !is_refinery(b.type) && !is_war_factory(b.type)) continue;
                const Action* a = w.find_for_unit("repair", b.id);
                if (a) o.add(*a);
            }
        }
    } else if (w.credits > 800 && !(heavyAttack && w.credits < 2500)) {
        for (const Unit& b : w.buildings) {
            if (b.hp >= 70 || b.constructing || o.unit_used(b.id)) continue;
            const Action* a = w.find_for_unit("repair", b.id);
            if (a) o.add(*a);
        }
    }
}

}  // namespace bot
