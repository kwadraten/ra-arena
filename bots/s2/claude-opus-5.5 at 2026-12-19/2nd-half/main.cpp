// rusbot - RA Arena season 2 C++20 bot (Russians, side 8).
// Modes: battle / meatgrind (land tank push), navalwar / megawealth (islands: navy + dreadnoughts).
#include "common.h"
#include "econ.h"
#include "army.h"

namespace bot {

ra_arena::MatchCache g_cache;
std::set<std::string> g_party;

void initWorld(const Ctx& c) {
    if (W.inited) return;
    W.inited = true;
    const auto& info = g_cache.info();
    std::string mode(info["mode"]["id"].string());
    W.mapName = std::string(info["map"]["name"].string());
    if (mode == "battle") W.mode = Mode::Battle;
    else if (mode == "meatgrind") W.mode = Mode::Meat;
    else if (mode == "navalwar") W.mode = Mode::Naval;
    else if (mode == "megawealth") W.mode = Mode::MW;
    else W.mode = Mode::Unknown;
    W.map = mapdata::find(W.mapName);
    if (W.map) W.grid.initFrom(*W.map);
    // my start = MCV position
    for (const auto& u : c.units)
        if (u.type == "SMCV" || u.type == "AMCV" || u.type == "PCV") { W.myX = u.x; W.myY = u.y; }
    if (W.myX < 0 && !c.blds.empty()) { W.myX = c.blds[0].x; W.myY = c.blds[0].y; }
    if (W.map) {
        std::vector<std::pair<double, std::pair<int, int>>> cand;
        for (int i = 0; i < W.map->nspawns; ++i) {
            int x = W.map->spawns[i][0], y = W.map->spawns[i][1];
            double d = dist(x, y, W.myX, W.myY);
            if (d < 8) continue;
            double pri = (i <= 1) ? 0 : 1000;  // 1v1 uses waypoints 0/1
            cand.push_back({pri + d, {x, y}});
        }
        std::sort(cand.begin(), cand.end());
        for (auto& p : cand) W.enemyStarts.push_back(p.second);
    }
    if (W.enemyStarts.empty()) W.enemyStarts.push_back({W.myX, W.myY});
    if (W.grid.ok) {
        W.myComp = W.grid.landC(W.myX, W.myY);
        auto [ex, ey] = W.enemyStarts[0];
        W.enemyComp = W.grid.landC(ex, ey);
        W.islandMap = W.myComp < 0 || W.enemyComp < 0 || W.myComp != W.enemyComp;
    }
    if (W.mode == Mode::Naval || W.mode == Mode::MW) W.islandMap = W.islandMap || true;
    if (W.mode == Mode::MW) {
        W.oilSpots.clear();
        if (W.map && W.map->nbs)
            for (int i = 0; i < W.map->nnb; ++i)
                if (std::string(W.map->nbs[i].type) == "CAOILD")
                    W.oilSpots.push_back({W.map->nbs[i].x, W.map->nbs[i].y});
        for (const auto& n : c.neutrals)
            if (n.type == "CAOILD") {
                std::pair<int, int> p{n.x, n.y};
                if (std::find(W.oilSpots.begin(), W.oilSpots.end(), p) == W.oilSpots.end())
                    W.oilSpots.push_back(p);
            }
    }
    initOre();
    initCoast();
}

// ---------------------------------------------------------------------------
// Economy / production
// ---------------------------------------------------------------------------
std::string mwBuildNext(const Ctx& c) {
    int nPow = cnt(c, "NAPOWR"), nBar = cnt(c, "NAHAND"), nYard = cnt(c, "NAYARD");
    int nWf = cnt(c, "NAWEAP"), nRad = cnt(c, "NARADR"), nTech = cnt(c, "NATECH");
    int surplus = powerSurplus(c);
    auto need = [&](const std::string& t) -> std::string {
        if (surplus - buildingDrain(t) < 0 && canProduce(c, "NAPOWR")) return "NAPOWR";
        return t;
    };
    if (nPow == 0) return "NAPOWR";
    if (surplus < 0 && nPow < 3 && canProduce(c, "NAPOWR")) return "NAPOWR";
    if (nBar == 0) return need("NAHAND");
    if (nYard == 0) return need("NAYARD");
    if (nWf == 0) return need("NAWEAP");
    if (nRad == 0) return need("NARADR");
    if (nTech == 0) return need("NATECH");
    return "";
}

int costOf(const std::string& t) {
    static const std::unordered_map<std::string, int> m = {
        {"NAPOWR", 600}, {"NAHAND", 500}, {"NAYARD", 1000}, {"NAWEAP", 2000},
        {"NARADR", 1000}, {"NATECH", 2000}, {"NAFLAK", 1000}, {"SAPC", 900},
        {"SENGINEER", 500}, {"E2", 100}, {"FLAKT", 300}, {"ZEP", 2000},
        {"SUB", 1000}, {"DRED", 2000}, {"HYD", 600}};
    auto it = m.find(t);
    return it == m.end() ? 0 : it->second;
}

std::string produceCatOf(const Ctx& c, const std::string& t) {
    for (const auto& a : c.acts)
        if (a.kind == "produce" && a.type == t) return a.cat;
    return "";
}

// ---- megawealth helpers -----------------------------------------------------
std::pair<int, int> mwStaging(const Ctx& c) {
    int cx = c.cyX >= 0 ? c.cyX : W.myX, cy = c.cyY >= 0 ? c.cyY : W.myY;
    auto okCell = [&](int x, int y, bool needCoast) {
        if (!W.grid.in(x, y) || !W.grid.interior(x, y)) return false;
        if (!W.grid.isLand(x, y)) return false;
        int k = W.grid.k(x, y);
        if (k == 3 || k == 4 || k == 5) return false;
        if (W.myComp >= 0 && W.grid.landC(x, y) != W.myComp) return false;
        for (const auto& b : c.blds)
            if (dist2(x, y, b.x, b.y) <= 4) return false;
        if (needCoast) {
            bool coast = false;
            for (int dy = -2; dy <= 2 && !coast; ++dy)
                for (int dx = -2; dx <= 2; ++dx)
                    if (W.grid.isWater(x + dx, y + dy)) { coast = true; break; }
            if (!coast) return false;
        }
        return true;
    };
    // prefer a coastal land cell near base so the transport can sail out
    double bd = 1e18; int bx = -1, by = -1;
    for (int y = cy - 20; y <= cy + 20; ++y)
        for (int x = cx - 20; x <= cx + 20; ++x) {
            if (!okCell(x, y, true)) continue;
            double d = std::hypot(x - cx, y - cy);
            if (d < bd) { bd = d; bx = x; by = y; }
        }
    if (bx >= 0) return {bx, by};
    for (int r = 3; r <= 10; ++r) {
        int best = -1;
        for (int oy = -r; oy <= r; ++oy)
            for (int ox = -r; ox <= r; ++ox) {
                if (std::max(std::abs(ox), std::abs(oy)) != r) continue;
                int x = cx + ox, y = cy + oy;
                if (!okCell(x, y, false)) continue;
                int d2 = ox * ox + oy * oy;
                if (best < 0 || d2 < best) { best = d2; bx = x; by = y; }
            }
        if (best >= 0) break;
    }
    if (bx < 0) bx = cx, by = cy;
    return {bx, by};
}

std::pair<int, int> mwStandCell(int dx, int dy, int comp) {
    for (int r = 2; r <= 5; ++r) {
        int best = -1, bx = dx, by = dy;
        for (int oy = -r; oy <= r; ++oy)
            for (int ox = -r; ox <= r; ++ox) {
                if (std::max(std::abs(ox), std::abs(oy)) != r) continue;
                int x = dx + ox, y = dy + oy;
                if (!W.grid.in(x, y) || !W.grid.interior(x, y)) continue;
                if (!W.grid.isLand(x, y)) continue;
                int k = W.grid.k(x, y);
                if (k == 3 || k == 4 || k == 5) continue;
                if (comp >= 0 && W.grid.landC(x, y) != comp) continue;
                int d2 = ox * ox + oy * oy;
                if (best < 0 || d2 < best) { best = d2; bx = x; by = y; }
            }
        if (best >= 0) return {bx, by};
    }
    return {dx, dy};
}

int mwPathDist(int sx, int sy, int tx, int ty) {
    if (!W.grid.ok) return std::abs(sx - tx) + std::abs(sy - ty);
    static int ltx = -1, lty = -1;
    static std::vector<int> dist;
    int Wd = W.grid.W, Ht = W.grid.H;
    if (ltx != tx || lty != ty) {
        ltx = tx; lty = ty;
        dist.assign(Wd * Ht, -1);
        if (!W.grid.in(tx, ty)) return 1000000;
        std::vector<int> q;
        q.push_back(ty * Wd + tx);
        dist[ty * Wd + tx] = 0;
        static const int dxs[8] = {1, -1, 0, 0, 1, 1, -1, -1};
        static const int dys[8] = {0, 0, 1, -1, 1, -1, 1, -1};
        for (size_t h = 0; h < q.size(); ++h) {
            int cur = q[h];
            int cx = cur % Wd, cy = cur / Wd;
            for (int i = 0; i < 8; ++i) {
                int nx = cx + dxs[i], ny = cy + dys[i];
                if (nx < 0 || ny < 0 || nx >= Wd || ny >= Ht) continue;
                int ni = ny * Wd + nx;
                if (dist[ni] >= 0) continue;
                int k = W.grid.k(nx, ny);
                if (k == 3 || k == 4) continue;
                dist[ni] = dist[cur] + 1;
                q.push_back(ni);
            }
        }
    }
    if (!W.grid.in(sx, sy)) return 1000000;
    int d = dist[sy * Wd + sx];
    return d < 0 ? 1000000 : d;
}

bool mwMoveTo(Ctx& c, OrderBook& ob, const Obj& u, int x, int y, bool attack, int interval = 15) {
    if (!ob.objFree(u.id) || ob.full()) return false;
    if (!W.grid.ok || !W.grid.in(x, y)) return false;
    if (u.type == "SAPC") {
        int curD = mwPathDist(u.x, u.y, x, y);
        const Act* best = nullptr;
        int bd = curD;
        double be = dist(u.x, u.y, x, y);
        for (int idx : c.actsByUnit[u.id]) {
            const auto& a = c.acts[idx];
            if (a.kind != "move") continue;
            int d = mwPathDist(a.x, a.y, x, y);
            double e = dist(a.x, a.y, x, y);
            if (d < curD && (d < bd || (d == bd && e < be))) { bd = d; be = e; best = &a; }
        }
        if (!best) return false;
        auto& m = W.mem[u.id];
        std::string key = std::to_string(best->x) + "," + std::to_string(best->y);
        if (m.lastKind == "move" && m.lastTarget == key && c.tick - m.lastOrderTick < 2) return false;
        if (ob.pushAct(*best, false)) {
            m.lastKind = "move"; m.lastTarget = key; m.lastOrderTick = c.tick;
            return true;
        }
        return false;
    }
    if (!W.grid.interior(x, y)) {
        auto n = W.grid.nearest(x, y, 5, [&](int px, int py) { return W.grid.interior(px, py); });
        if (!n) return false;
        x = n->first; y = n->second;
    }
    const char* kind = nullptr;
    if (attack) {
        if (u.can("attack_march")) kind = "attack_march";
        else if (u.can("attack_move")) kind = "attack_move";
        else if (u.can("march")) kind = "march";
        else if (u.can("move")) kind = "move";
    } else {
        if (u.can("march")) kind = "march";
        else if (u.can("move")) kind = "move";
        else if (u.can("attack_march")) kind = "attack_march";
        else if (u.can("attack_move")) kind = "attack_move";
    }
    if (!kind) return false;
    auto& m = W.mem[u.id];
    bool same = m.lastKind == kind && std::abs(m.tx - x) <= 2 && std::abs(m.ty - y) <= 2;
    if (same && c.tick - m.lastOrderTick < interval) return false;
    if (same && dist2(u.x, u.y, x, y) <= 4) return false;
    std::string req = std::string("r:") + std::to_string(c.tick) + ":" + kind + ":" + u.id + ":" +
                      std::to_string(x) + ":" + std::to_string(y);
    if (!ob.pushReq(u.id, req)) return false;
    m.lastKind = kind;
    m.lastOrderTick = c.tick;
    m.tx = x; m.ty = y;
    return true;
}

void buildStructures(Ctx& c, OrderBook& ob) {
    if (ob.usedLane.count("building")) return;
    if (laneBusy(c, "building")) return;
    std::string next;
    if (W.mode == Mode::MW) next = mwBuildNext(c);
    else if (W.islandMap) next = navalBuildNext(c);
    else next = landBuildNext(c);
    if (next.empty()) return;
    if (W.mode == Mode::MW && costOf(next) > 0 && c.credits < costOf(next)) return;
    if (blocked(c, next)) {
        if (powerSurplus(c) < 150 && canProduce(c, "NAPOWR") && c.credits > 1500) next = "NAPOWR";
        else return;
    }
    if (!canProduce(c, next)) {
        // fallback: if prerequisites missing, try power
        if (next != "NAPOWR" && powerSurplus(c) < 100 && canProduce(c, "NAPOWR")) next = "NAPOWR";
        else return;
    }
    produce(c, ob, next);
}

void buildDefense(Ctx& c, OrderBook& ob) {
    if (ob.usedLane.count("defense") || laneBusy(c, "defense")) return;
    if (W.mode == Mode::MW) {
        int nf = cnt(c, "NAFLAK");
        bool trigger = (nf == 0) ? (cnt(c, "NATECH") > 0 || c.frame > 5000 || W.enemyAir)
                                 : (cnt(c, "NATECH") > 0 || W.enemyAir);
        if (nf < 2 && trigger && canProduce(c, "NAFLAK") && c.credits >= 1000 && !inProd(c, "NAFLAK"))
            produce(c, ob, "NAFLAK");
        return;
    }
    int nWf = cnt(c, "NAWEAP");
    if (nWf == 0 && !W.islandMap) return;
    // one sentry gun per refinery early when attacked recently; AA when enemy air seen
    bool attacked = c.tick - W.lastEnemySeenNearBase < 60;
    if (W.enemyAir && cnt(c, "NAFLAK") < 2 && c.credits > 1500 && canProduce(c, "NAFLAK")) { produce(c, ob, "NAFLAK"); return; }
    if (W.islandMap && cnt(c, "TESLA") < 2 && c.credits > 2500 && canProduce(c, "TESLA") && c.frame > 9000) { produce(c, ob, "TESLA"); return; }
    if (attacked && cnt(c, "NALASR") < 2 && c.credits > 800 && canProduce(c, "NALASR")) { produce(c, ob, "NALASR"); return; }
    if (c.credits > 6000 && cnt(c, "TESLA") < 3 && canProduce(c, "TESLA")) { produce(c, ob, "TESLA"); return; }
}

int countHarv(const Ctx& c) { return cnt(c, "HARV"); }

void mwProduce(Ctx& c, OrderBook& ob);

void produceUnits(Ctx& c, OrderBook& ob) {
    if (W.mode == Mode::MW) { mwProduce(c, ob); return; }
    int nRef = cnt(c, "NAREFN");
    int harv = countHarv(c);
    // ---- vehicles ----
    if (!ob.usedLane.count("vehicle") && !laneBusy(c, "vehicle") && cnt(c, "NAWEAP") > 0) {
        std::string want;
        int targetHarv = std::min(nRef * 2, W.islandMap ? 4 : 7);
        if (W.mode != Mode::MW && nRef > 0 && harv < targetHarv && canProduce(c, "HARV") &&
            (harv < nRef + 1 || c.credits > 1400 || cnt(c, "HTNK") + cnt(c, "TTNK") >= 2))
            want = "HARV";
        else if (W.islandMap) {
            // home defense: a few land units
            int land = cnt(c, "TTNK") + cnt(c, "HTNK") + cnt(c, "HTK");
            int cap = W.mode == Mode::MW ? 0 : 4;
            if (land < cap && c.credits > 1500) {
                if (W.enemyAir && cnt(c, "HTK") < 2 && canProduce(c, "HTK")) want = "HTK";
                else if (canProduce(c, "TTNK")) want = "TTNK";
                else if (canProduce(c, "HTK")) want = "HTK";
            }
        } else {
            int ht = cnt(c, "HTNK"), tt = cnt(c, "TTNK"), hk = cnt(c, "HTK");
            if (W.enemyAir && hk < 3 && canProduce(c, "HTK")) want = "HTK";
            else if (canProduce(c, "APOC") && c.credits > 3500 && cnt(c, "APOC") < ht / 3 + 1) want = "APOC";
            else if (canProduce(c, "TTNK") && tt * 3 < ht) want = "TTNK";
            else if (canProduce(c, "HTNK")) want = "HTNK";
            else if (canProduce(c, "TTNK")) want = "TTNK";
            else if (canProduce(c, "HTK")) want = "HTK";
        }
        if (!want.empty()) produce(c, ob, want);
    }
    // ---- infantry ----
    if (!ob.usedLane.count("infantry") && !laneBusy(c, "infantry") && cnt(c, "NAHAND") > 0) {
        std::string want;
        int inf = cnt(c, "E2") + cnt(c, "FLAKT") + cnt(c, "SHK");
        int tanks = cnt(c, "HTNK") + cnt(c, "TTNK") + cnt(c, "APOC");
        // engineers for reachable oil derricks
        int eng = cnt(c, "SENGINEER");
        int freeDerricks = 0;
        for (const auto& n : c.neutrals) {
            if (n.type != "CAOILD") continue;
            if (W.grid.ok && W.myComp >= 0) {
                auto p = W.grid.nearest(n.x, n.y, 2, [&](int x, int y) { return W.grid.landC(x, y) == W.myComp; });
                if (!p) continue;
            }
            if (dist(n.x, n.y, W.myX, W.myY) > 45) continue;
            ++freeDerricks;
        }
        if (W.islandMap && cnt(c, "NAYARD") == 0 && cnt(c, "E2") < 2 && canProduce(c, "E2")) want = "E2";
        else if (freeDerricks > eng && eng < 3 && canProduce(c, "SENGINEER") && c.credits > 600) want = "SENGINEER";
        else if (W.mode == Mode::MW) {
            // no infantry spending in MW beyond engineers
        } else if (W.islandMap) {
            if (W.enemyAir && cnt(c, "FLAKT") < 4 && canProduce(c, "FLAKT") && c.credits > 600) want = "FLAKT";
            else if (inf < 4 && canProduce(c, "E2") && c.credits > 400) want = "E2";
        } else {
            bool early = c.frame < 4000;
            int infCap = std::max(4, tanks + 2);
            if (early && inf < 3 && canProduce(c, "E2")) want = "E2";
            else if (inf < infCap && c.credits > 700) {
                if ((W.enemyAir || inf % 3 == 2) && canProduce(c, "FLAKT")) want = "FLAKT";
                else if (canProduce(c, "E2")) want = "E2";
            }
        }
        if (!want.empty()) produce(c, ob, want);
    }
    // ---- naval ----
    if (!ob.usedLane.count("naval") && !laneBusy(c, "naval") && cnt(c, "NAYARD") > 0) {
        std::string want;
        int subs = cnt(c, "SUB"), dreds = cnt(c, "DRED"), hyd = cnt(c, "HYD");
        int landTanks = cnt(c, "TTNK") + cnt(c, "HTNK");
        bool needSapc = W.mode != Mode::MW && cnt(c, "SAPC") == 0 && !inProd(c, "SAPC") && landTanks >= 2 && c.frame > 6000;
        if (needSapc && canProduce(c, "SAPC")) want = "SAPC";
        else if (canProduce(c, "DRED") && dreds < 2) want = "DRED";
        else if (W.mode != Mode::MW && canProduce(c, "HYD") && hyd < 2) want = "HYD";
        else if (canProduce(c, "DRED") && (dreds <= subs + 2 || subs >= 6)) want = "DRED";
        else if (W.mode == Mode::MW && W.enemyAir && hyd * 3 < subs + dreds && canProduce(c, "HYD")) want = "HYD";
        else if (W.mode != Mode::MW && canProduce(c, "HYD") && hyd < 4 && dreds >= 2) want = "HYD";
        else if (canProduce(c, "SUB") && subs < 6 && (c.credits > 1100 || W.mode != Mode::MW)) want = "SUB";
        else if (canProduce(c, "DRED")) want = "DRED";
        if (W.mode == Mode::MW && cnt(c, "NATECH") == 0 && !inProd(c, "NATECH") && c.credits < 4000) want = "";
        if (!want.empty()) produce(c, ob, want);
    }
}

// ---------------------------------------------------------------------------
// Megawealth: production, oil derrick capture, Kirov air force
// ---------------------------------------------------------------------------
void mwProduce(Ctx& c, OrderBook& ob) {
    // infantry lane: scouts, engineers for oil, flak troopers for home AA
    if (!ob.usedLane.count("infantry") && !laneBusy(c, "infantry")) {
        std::string want;
        if (cnt(c, "NAYARD") == 0 && cnt(c, "E2") < 2 && c.frame < 9000 && canProduce(c, "E2") && c.credits >= 100)
            want = "E2";
        else if (W.mwEngQueued < 6 && canProduce(c, "SENGINEER") && c.credits >= 500)
            want = "SENGINEER";
        else if (cnt(c, "NARADR") > 0 && cnt(c, "FLAKT") + inProdCount(c, "FLAKT") < 4 &&
                 canProduce(c, "FLAKT") && c.credits >= 300 && !inProd(c, "FLAKT"))
            want = "FLAKT";
        if (!want.empty() && produce(c, ob, want)) {
            if (want == "SENGINEER") ++W.mwEngQueued;
        }
    }
    // naval lane: one amphibious transport for the engineers
    std::string scat = produceCatOf(c, "SAPC");
    if (!scat.empty() && !ob.usedLane.count(scat) && !laneBusy(c, scat)) {
        int sapc = cnt(c, "SAPC") + inProdCount(c, "SAPC");
        if (sapc < 1 && canProduce(c, "SAPC") && c.credits >= 900) produce(c, ob, "SAPC");
    }
    // war factory / air lane: Kirov airships once battle lab is up
    std::string zcat = produceCatOf(c, "ZEP");
    if (!zcat.empty() && !ob.usedLane.count(zcat) && !laneBusy(c, zcat)) {
        int zeps = cnt(c, "ZEP") + inProdCount(c, "ZEP");
        if (zeps < 2 && canProduce(c, "ZEP") && c.credits >= 2000) produce(c, ob, "ZEP");
        else if (zeps < 5 && cnt(c, "NAFLAK") >= 2 && cnt(c, "FLAKT") >= 4 &&
                 canProduce(c, "ZEP") && c.credits >= 3000) produce(c, ob, "ZEP");
    }
}

std::vector<std::pair<int, int>> mwOilTargets(const Ctx& c) {
    std::set<std::pair<int, int>> mine;
    for (const auto& b : c.blds)
        if (b.type == "CAOILD") mine.insert({b.x, b.y});
    std::vector<std::pair<int, int>> out;
    for (const auto& p : W.oilSpots)
        if (!mine.count(p)) out.push_back(p);
    return out;
}

void mwCapture(Ctx& c, OrderBook& ob) {
    for (const auto& n : c.neutrals)
        if (n.type == "CAOILD") {
            std::pair<int, int> p{n.x, n.y};
            if (std::find(W.oilSpots.begin(), W.oilSpots.end(), p) == W.oilSpots.end())
                W.oilSpots.push_back(p);
        }
    auto oilTargets = mwOilTargets(c);
    const Obj* sapc = nullptr;
    for (const auto& u : c.units)
        if (u.type == "SAPC") { sapc = &u; break; }
    int sapcPhase = -1;
    if (sapc) sapcPhase = W.mem[sapc->id].mwPhase;

    std::set<std::string> taken;
    // engineers: board while loading, else capture, else move
    for (const auto& u : c.units) {
        if (u.type != "SENGINEER" || !ob.objFree(u.id)) continue;
        auto& m = W.mem[u.id];
        const Act* board = nullptr;
        for (int idx : c.actsByUnit[u.id]) {
            const auto& a = c.acts[idx];
            if (a.kind != "board" || a.target.empty()) continue;
            if (sapcPhase == 0 || sapcPhase == 3) { board = &a; break; }
        }
        if (board) {
            if (!(m.lastKind == "board" && m.lastTarget == board->target && c.tick - m.lastOrderTick < 6)) {
                if (ob.pushAct(*board, false)) {
                    m.lastKind = "board"; m.lastTarget = board->target; m.lastOrderTick = c.tick;
                }
            }
            ob.usedObj.insert(u.id);
            continue;
        }
        const Act* best = nullptr;
        double bd = 1e18;
        for (int idx : c.actsByUnit[u.id]) {
            const auto& a = c.acts[idx];
            if (a.kind != "capture") continue;
            if (taken.count(a.target)) continue;
            double d = dist(u.x, u.y, a.x, a.y);
            if (d < bd) { bd = d; best = &a; }
        }
        if (best) {
            if (!(m.lastKind == "capture" && m.lastTarget == best->target && c.tick - m.lastOrderTick < 20)) {
                if (ob.pushAct(*best, false)) {
                    m.lastKind = "capture"; m.lastTarget = best->target; m.lastOrderTick = c.tick;
                }
            }
            taken.insert(best->target);
            ob.usedObj.insert(u.id);
            continue;
        }
    }
    // engineer movement (no action candidate this tick)
    for (const auto& u : c.units) {
        if (u.type != "SENGINEER" || !ob.objFree(u.id)) continue;
        int comp = W.grid.ok ? W.grid.landC(u.x, u.y) : -1;
        bool homeComp = W.myComp < 0 || comp == W.myComp;
        bool loading = (sapc && (sapcPhase == 0 || sapcPhase == 3));
        if (sapc && loading && homeComp) {
            int tx = sapc->x, ty = sapc->y;
            if (!W.grid.isLand(tx, ty) || !W.grid.interior(tx, ty)) {
                auto st = mwStaging(c); tx = st.first; ty = st.second;
            }
            if (dist(u.x, u.y, tx, ty) > 1.2) mwMoveTo(c, ob, u, tx, ty, false, 20);
            continue;
        }
        int best = -1;
        double bd = 1e18;
        for (size_t i = 0; i < oilTargets.size(); ++i) {
            auto p = oilTargets[i];
            if (taken.count(std::to_string(p.first) + "," + std::to_string(p.second))) continue;
            if (W.grid.ok && comp >= 0 && W.grid.landC(p.first, p.second) != comp) continue;
            double d = dist(u.x, u.y, p.first, p.second);
            if (d < bd) { bd = d; best = (int)i; }
        }
        if (best >= 0) {
            auto p = oilTargets[best];
            taken.insert(std::to_string(p.first) + "," + std::to_string(p.second));
            auto stand = mwStandCell(p.first, p.second, comp);
            if (dist(u.x, u.y, stand.first, stand.second) > 1.2)
                mwMoveTo(c, ob, u, stand.first, stand.second, false, 20);
        }
    }
    // transport
    if (!sapc || !ob.objFree(sapc->id)) return;
    const Obj& u = *sapc;
    auto& m = W.mem[u.id];
    bool hasUnload = false;
    const Act* unAct = nullptr;
    for (int idx : c.actsByUnit[u.id]) {
        const auto& a = c.acts[idx];
        if (a.kind == "unload") { hasUnload = true; unAct = &a; break; }
    }
    auto stage = mwStaging(c);
    int aliveEng = cnt(c, "SENGINEER");

    if (m.mwPhase == 0) {
        if (hasUnload && m.mwTimer == 0) m.mwTimer = c.tick;
        bool moreComing = aliveEng > 0 || inProd(c, "SENGINEER");
        if (W.mwEngQueued < 6) moreComing = true;
        bool depart = hasUnload && (!moreComing || (m.mwTimer > 0 && c.tick - m.mwTimer > 80));
        if (depart) {
            m.mwPhase = 1;
            m.mwPhaseTick = c.tick;
            m.mwTimer = 0;
        } else {
            bool hasBoard = false;
            for (const auto& a : c.acts)
                if (a.kind == "board" && a.target == u.id) { hasBoard = true; break; }
            if (!hasBoard && dist(u.x, u.y, stage.first, stage.second) > 2.0)
                mwMoveTo(c, ob, u, stage.first, stage.second, false, 20);
            return;
        }
    }
    if (m.mwPhase == 1) {
        std::map<int, int> cc;
        for (auto& p : oilTargets) cc[W.grid.landC(p.first, p.second)]++;
        int bestComp = -999, bc = 0;
        for (auto& kv : cc)
            if (kv.second > bc) { bc = kv.second; bestComp = kv.first; }
        if (bc == 0) { m.mwPhase = 4; return; }
        std::pair<int, int> tgt{-1, -1};
        double bd = 1e18;
        for (auto& p : oilTargets) {
            if (W.grid.landC(p.first, p.second) != bestComp) continue;
            double d = dist(u.x, u.y, p.first, p.second);
            if (d < bd) { bd = d; tgt = p; }
        }
        if (tgt.first < 0) { m.mwPhase = 4; return; }
        auto land = mwStandCell(tgt.first, tgt.second, bestComp);
        if (dist(u.x, u.y, land.first, land.second) <= 1.5) {
            m.mwPhase = 2;
            m.mwPhaseTick = c.tick;
            m.mwTimer = 0;
            m.tx = land.first; m.ty = land.second;
        } else {
            mwMoveTo(c, ob, u, land.first, land.second, false, 25);
            return;
        }
    }
    if (m.mwPhase == 2) {
        if (hasUnload) {
            m.mwTimer = 1;
            if (!(m.lastKind == "unload" && c.tick - m.lastOrderTick < 4)) {
                if (ob.pushAct(*unAct, false)) { m.lastKind = "unload"; m.lastOrderTick = c.tick; }
            }
            return;
        }
        if (m.mwTimer == 1 || c.tick - m.mwPhaseTick > 60) {
            int aliveHome = 0;
            for (const auto& x : c.units)
                if (x.type == "SENGINEER" && (W.myComp < 0 || W.grid.landC(x.x, x.y) == W.myComp)) ++aliveHome;
            m.mwPhase = (aliveHome > 0 || inProd(c, "SENGINEER")) ? 3 : 4;
            return;
        }
        if (m.tx >= 0 && dist(u.x, u.y, m.tx, m.ty) > 1.5)
            mwMoveTo(c, ob, u, m.tx, m.ty, false, 10);
        return;
    }
    if (m.mwPhase == 3) {
        if (dist(u.x, u.y, stage.first, stage.second) <= 2.0) { m.mwPhase = 0; m.mwTimer = 0; return; }
        mwMoveTo(c, ob, u, stage.first, stage.second, false, 25);
    }
}

int mwBldPrio(const std::string& t) {
    if (t == "NAWEAP" || t == "GAWEAP" || t == "YAWEAP" || t == "NAYARD" || t == "GAYARD" || t == "YAYARD") return 1;
    if (t == "NACNST" || t == "GACNST" || t == "YACNST") return 2;
    if (t == "GAAIRC" || t == "NARADR" || t == "AMRADR" || t == "NATECH" || t == "GATECH" || t == "YATECH") return 3;
    if (t == "NAFLAK" || t == "GAPILL" || t == "NASAM" || t == "NABNKR" || t == "NALASR" || t == "ATESLA" || t == "TESLA" || t == "GAPRIS") return 4;
    if (t == "NAPOWR" || t == "GAPOWR" || t == "YAPOWR") return 5;
    if (t == "GAPILE" || t == "NAHAND" || t == "YABRCK") return 6;
    return 7;
}

void mwAir(Ctx& c, OrderBook& ob) {
    std::vector<const Obj*> zeps;
    for (const auto& u : c.units)
        if (u.type == "ZEP") zeps.push_back(&u);
    if (zeps.empty()) return;
    if (W.armyState == 0) {
        if ((int)zeps.size() >= 2 || c.frame > 16000) W.armyState = 1;
        else return;
    }
    int fx = 0, fy = 0;
    for (auto* z : zeps) { fx += z->x; fy += z->y; }
    fx /= (int)zeps.size(); fy /= (int)zeps.size();
    const Obj* bestVis = nullptr;
    double bs = 1e18;
    for (const auto& e : c.enemies) {
        if (e.cat != "building") continue;
        double s = mwBldPrio(e.type) * 20 + dist(fx, fy, e.x, e.y) * 0.3;
        if (s < bs) { bs = s; bestVis = &e; }
    }
    std::pair<int, int> dest{-1, -1};
    int rp = 99; double rd = 1e18;
    for (const auto& kv : W.enemyBlds) {
        int p = mwBldPrio(kv.second.type);
        double d = dist(fx, fy, kv.first.first, kv.first.second);
        if (p < rp || (p == rp && d < rd)) { rp = p; rd = d; dest = kv.first; }
    }
    if (bestVis) dest = {bestVis->x, bestVis->y};
    if (dest.first < 0) dest = W.enemyStarts.empty() ? std::make_pair(W.myX, W.myY) : W.enemyStarts[0];
    for (auto* zp : zeps) {
        const Obj& u = *zp;
        if (!ob.objFree(u.id)) continue;
        const Act* best = nullptr;
        double bsc = 1e18;
        for (int idx : c.actsByUnit[u.id]) {
            const auto& a = c.acts[idx];
            if (a.kind != "attack" && a.kind != "force_attack") continue;
            const Obj* e = nullptr;
            for (const auto& en : c.enemies) if (en.id == a.target) { e = &en; break; }
            if (!e) continue;
            double s = (e->cat == "building" ? mwBldPrio(e->type) * 20.0 : 500.0) + dist(u.x, u.y, e->x, e->y) * 0.5;
            if (s < bsc) { bsc = s; best = &a; }
        }
        auto& m = W.mem[u.id];
        if (best) {
            if (!(m.lastKind == "attack" && m.lastTarget == best->target && c.tick - m.lastOrderTick < 6)) {
                if (ob.pushAct(*best, false)) {
                    m.lastKind = "attack"; m.lastTarget = best->target; m.lastOrderTick = c.tick;
                }
            } else ob.usedObj.insert(u.id);
            continue;
        }
        mwMoveTo(c, ob, u, dest.first, dest.second, true, 20);
    }
}

// ---------------------------------------------------------------------------
// Engineers -> capture derricks
// ---------------------------------------------------------------------------
void engineers(Ctx& c, OrderBook& ob) {
    std::set<std::string> taken;
    for (const auto& u : c.units) {
        if (u.type != "SENGINEER" || !ob.objFree(u.id)) continue;
        // capture candidate actions
        const Act* best = nullptr;
        double bd = 1e18;
        for (int idx : c.actsByUnit[u.id]) {
            const auto& a = c.acts[idx];
            if (a.kind != "capture") continue;
            if (taken.count(a.target)) continue;
            double d = dist(u.x, u.y, a.x, a.y);
            if (d < bd) { bd = d; best = &a; }
        }
        if (best) {
            auto& m = W.mem[u.id];
            if (m.lastKind == "capture" && m.lastTarget == best->target && c.tick - m.lastOrderTick < 30) { taken.insert(best->target); continue; }
            if (ob.pushAct(*best, false)) {
                taken.insert(best->target);
                m.lastKind = "capture";
                m.lastTarget = best->target;
                m.lastOrderTick = c.tick;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Rally / gather point
// ---------------------------------------------------------------------------
std::pair<int, int> gatherPoint(const Ctx& c) {
    int cx = c.cyX >= 0 ? c.cyX : W.myX, cy = c.cyY >= 0 ? c.cyY : W.myY;
    auto [ex, ey] = W.enemyStarts[0];
    double dx = ex - cx, dy = ey - cy, l = std::sqrt(dx * dx + dy * dy);
    if (l < 1) l = 1;
    int gx = cx + (int)(dx / l * 9), gy = cy + (int)(dy / l * 9);
    return snapLand(gx, gy, W.myComp);
}

// ---------------------------------------------------------------------------
// Land army
// ---------------------------------------------------------------------------
void landArmy(Ctx& c, OrderBook& ob, const AttackIndex& ai) {
    std::vector<const Obj*> army;
    int value = 0;
    for (const auto& u : c.units) {
        if (!isArmyType(u.type)) continue;
        if (g_party.count(u.id)) continue;
        if (W.grid.ok && W.myComp >= 0 && W.grid.landC(u.x, u.y) != W.myComp && W.grid.landC(u.x, u.y) >= 0) continue;
        army.push_back(&u);
        value += unitValue(u.type);
    }
    int baseX = c.cyX >= 0 ? c.cyX : W.myX, baseY = c.cyY >= 0 ? c.cyY : W.myY;
    // base threat
    const Obj* threat = nullptr;
    double td = 1e18;
    for (const auto& e : c.enemies) {
        if (e.cat == "building" && e.type != "NALASR" && e.type != "TESLA") continue;
        double d = 1e18;
        for (const auto& b : c.blds) d = std::min(d, dist(b.x, b.y, e.x, e.y));
        if (d < 12 && d < td) { td = d; threat = &e; }
    }
    if (threat) W.lastEnemySeenNearBase = c.tick;

    // attack state machine
    int tanks = 0;
    for (auto* u : army)
        if (!isInfantryType(u->type)) ++tanks;
    int threshold;
    if (W.mode == Mode::Meat) threshold = W.attackWaves == 0 ? 7 : 6;
    else threshold = W.attackWaves == 0 ? 8 : 7;
    if (c.frame > 40000) threshold = 5;
    if (W.armyState == 0 && (tanks >= threshold || value >= 9000)) {
        W.armyState = 1;
        W.attackWaves++;
        W.peakArmy = value;
    }
    if (W.armyState == 1) {
        W.peakArmy = std::max(W.peakArmy, value);
        if (tanks <= 2 && value < W.peakArmy / 4) W.armyState = 0;
    }
    auto gp = gatherPoint(c);
    GroupCfg cfg;
    cfg.comp = W.myComp;
    // front position = army centroid for cohesion
    double sx = 0, sy = 0;
    int n = 0;
    for (auto* u : army) {
        if (isInfantryType(u->type)) continue;
        sx += u->x; sy += u->y; ++n;
    }
    int fx = n ? (int)(sx / n) : gp.first, fy = n ? (int)(sy / n) : gp.second;
    auto tgt = strategicTarget(fx, fy, W.myComp);
    auto tgtSnap = snapLand(tgt.first, tgt.second, W.myComp);

    for (auto* up : army) {
        const Obj& u = *up;
        if (threat && dist(u.x, u.y, baseX, baseY) < 30 && (W.armyState == 0 || dist(u.x, u.y, threat->x, threat->y) < 15)) {
            GroupCfg dc = cfg;
            dc.engageRange = 14;
            commandUnit(c, ob, ai, u, threat->x, threat->y, dc, true);
            continue;
        }
        if (W.armyState == 1) {
            // cohesion: stragglers far behind centroid catch up; leaders far ahead wait
            int mx = tgtSnap.first, my = tgtSnap.second;
            double dlead = dist(u.x, u.y, fx, fy);
            if (!isInfantryType(u.type) && dlead > 14 && n >= 3) { mx = fx; my = fy; }
            commandUnit(c, ob, ai, u, mx, my, cfg, true);
        } else {
            GroupCfg gc = cfg;
            gc.engageRange = 8;
            if (dist(u.x, u.y, gp.first, gp.second) > 5) commandUnit(c, ob, ai, u, gp.first, gp.second, gc, true);
            else commandUnit(c, ob, ai, u, -1, -1, gc, true);
        }
    }
}

// ---------------------------------------------------------------------------
// Navy (naval war / megawealth)
// ---------------------------------------------------------------------------
std::pair<int, int> snapWater(int x, int y, int comp, int maxr = 30) {
    if (!W.grid.ok) return {x, y};
    auto n = W.grid.nearest(x, y, maxr, [&](int px, int py) {
        if (!W.grid.isWater(px, py) || !W.grid.interior(px, py)) return false;
        if (comp >= 0 && W.grid.waterC(px, py) != comp) return false;
        // require some open water around
        int w = 0;
        for (int dy = -1; dy <= 1; ++dy)
            for (int dx = -1; dx <= 1; ++dx) w += W.grid.isWater(px + dx, py + dy);
        return w >= 8;
    });
    if (n) return *n;
    return {x, y};
}

bool ringCell(int bx, int by, int wcomp, int rmin, int rmax, int nx, int ny, int& ox, int& oy) {
    if (!W.grid.ok) return false;
    double best = 1e18;
    bool found = false;
    int x0 = std::max(2, bx - rmax), x1 = std::min(W.grid.W - 3, bx + rmax);
    int y0 = std::max(2, by - rmax), y1 = std::min(W.grid.H - 3, by + rmax);
    for (int y = y0; y <= y1; ++y)
        for (int x = x0; x <= x1; ++x) {
            int d2b = dist2(x, y, bx, by);
            if (d2b < rmin * rmin || d2b > rmax * rmax) continue;
            if (W.grid.k(x, y) != 2 || !W.grid.interior(x, y)) continue;
            if (wcomp >= 0 && W.grid.waterC(x, y) != wcomp) continue;
            int w = 0;
            for (int dy = -1; dy <= 1; ++dy)
                for (int dx = -1; dx <= 1; ++dx) w += W.grid.isWater(x + dx, y + dy);
            if (w < 8) continue;
            double d = dist2(x, y, nx, ny);
            if (d < best) { best = d; ox = x; oy = y; found = true; }
        }
    return found;
}

std::pair<int, int> dredStand(int bx, int by, int wcomp, int nx, int ny) {
    int ox = 0, oy = 0;
    if (ringCell(bx, by, wcomp, 11, 17, nx, ny, ox, oy)) return {ox, oy};
    if (ringCell(bx, by, wcomp, 9, 23, nx, ny, ox, oy)) return {ox, oy};
    if (ringCell(bx, by, wcomp, 9, 40, nx, ny, ox, oy)) return {ox, oy};
    return snapWater(bx, by, wcomp, 40);
}

std::vector<std::pair<int, int>> spotCells(int bx, int by, int wcomp) {
    std::vector<std::pair<int, int>> out;
    if (!W.grid.ok) return out;
    int bestD[4] = {1 << 30, 1 << 30, 1 << 30, 1 << 30};
    int px[4] = {-1, -1, -1, -1}, py[4] = {-1, -1, -1, -1};
    for (int dy = -15; dy <= 15; ++dy)
        for (int dx = -15; dx <= 15; ++dx) {
            int d2 = dx * dx + dy * dy;
            if (d2 < 9 || d2 > 225) continue;
            int x = bx + dx, y = by + dy;
            if (!W.grid.in(x, y)) continue;
            if (W.grid.k(x, y) != 2 || !W.grid.interior(x, y)) continue;
            if (wcomp >= 0 && W.grid.waterC(x, y) != wcomp) continue;
            int w = 0;
            for (int yy = -1; yy <= 1; ++yy)
                for (int xx = -1; xx <= 1; ++xx) w += W.grid.isWater(x + xx, y + yy);
            if (w < 8) continue;
            int q = (dx >= 0 ? 1 : 0) + (dy >= 0 ? 2 : 0);
            if (d2 < bestD[q]) { bestD[q] = d2; px[q] = x; py[q] = y; }
        }
    for (int q = 0; q < 4; ++q)
        if (px[q] >= 0) out.push_back({px[q], py[q]});
    if (out.empty()) {
        int ox = 0, oy = 0;
        if (ringCell(bx, by, wcomp, 3, 20, bx, by, ox, oy)) out.push_back({ox, oy});
    }
    return out;
}

std::pair<int, int> focusBuilding() {
    if (W.enemyBlds.empty()) {
        if (!W.enemyStarts.empty()) return W.enemyStarts[std::min<int>(W.enemyIdx, (int)W.enemyStarts.size() - 1)];
        return {W.myX, W.myY};
    }
    auto es = W.enemyStarts.empty() ? std::make_pair(W.myX, W.myY)
                                    : W.enemyStarts[std::min<int>(W.enemyIdx, (int)W.enemyStarts.size() - 1)];
    double bestS = -1e18;
    std::pair<int, int> best = W.enemyBlds.begin()->first;
    for (auto& kv : W.enemyBlds) {
        int nn = 0;
        for (auto& kv2 : W.enemyBlds)
            if (dist2(kv.first.first, kv.first.second, kv2.first.first, kv2.first.second) <= 144) ++nn;
        double s = nn * 10.0 - buildingPriority(kv.second.type) * 1.0 -
                   dist(kv.first.first, kv.first.second, es.first, es.second) * 0.6;
        if (s > bestS) { bestS = s; best = kv.first; }
    }
    return best;
}

std::pair<int, int> landingCell(int enemyComp, int fx, int fy) {
    if (!W.grid.ok) return {fx, fy};
    double best = 1e18;
    int bx = -1, by = -1;
    int x0 = std::max(2, fx - 30), x1 = std::min(W.grid.W - 3, fx + 30);
    int y0 = std::max(2, fy - 30), y1 = std::min(W.grid.H - 3, fy + 30);
    for (int y = y0; y <= y1; ++y)
        for (int x = x0; x <= x1; ++x) {
            if (enemyComp >= 0 && W.grid.landC(x, y) != enemyComp) continue;
            if (!W.grid.isLand(x, y) || !W.grid.interior(x, y)) continue;
            int k = W.grid.k(x, y);
            if (k == 3 || k == 4 || k == 5) continue;
            bool shore = false;
            for (int dy = -2; dy <= 2 && !shore; ++dy)
                for (int dx = -2; dx <= 2; ++dx)
                    if (W.grid.isWater(x + dx, y + dy)) { shore = true; break; }
            if (!shore) continue;
            double d = dist(x, y, fx, fy);
            if (d < best) { best = d; bx = x; by = y; }
        }
    if (bx >= 0) return {bx, by};
    return snapLand(fx, fy, enemyComp);
}

void invasion(Ctx& c, OrderBook& ob, const AttackIndex& ai) {
    // landed units fight on the enemy island
    if (W.islandMap && W.grid.ok && W.enemyComp >= 0 && W.enemyComp != W.myComp) {
        for (const auto& u : c.units) {
            if (!isArmyType(u.type)) continue;
            if (W.grid.landC(u.x, u.y) != W.enemyComp) continue;
            g_party.erase(u.id);
            if (!ob.objFree(u.id)) continue;
            auto tgt = strategicTarget(u.x, u.y, W.enemyComp);
            auto ts = snapLand(tgt.first, tgt.second, W.enemyComp);
            GroupCfg gc;
            gc.comp = W.enemyComp;
            gc.engageRange = 12;
            commandUnit(c, ob, ai, u, ts.first, ts.second, gc, true);
        }
    }
    if (W.mode == Mode::MW) return;
    const Obj* sapc = nullptr;
    for (const auto& u : c.units)
        if (u.type == "SAPC") { sapc = &u; break; }
    static int phase = 0;
    static int loadTick = 0, sailTick = 0, lastFrame = -1;
    static std::string sapcId;
    if (c.frame < lastFrame) { phase = 0; g_party.clear(); loadTick = sailTick = 0; sapcId.clear(); }
    lastFrame = c.frame;
    {
        std::set<std::string> alive;
        for (const auto& u : c.units) alive.insert(u.id);
        for (auto it = g_party.begin(); it != g_party.end();)
            if (!alive.count(*it)) it = g_party.erase(it); else ++it;
    }
    if (!sapc) {
        g_party.clear();
        phase = 0;
        sapcId.clear();
        return;
    }
    if (sapcId != sapc->id) { sapcId = sapc->id; phase = 0; loadTick = sailTick = 0; g_party.clear(); }
    if (phase == 0 && g_party.empty()) {
        int n = 0;
        for (const auto& u : c.units) {
            if (u.type != "TTNK" && u.type != "HTNK" && u.type != "HTK") continue;
            if (W.grid.ok && W.myComp >= 0 && W.grid.landC(u.x, u.y) != W.myComp) continue;
            g_party.insert(u.id);
            if (++n >= 4) break;
        }
    }
    auto pickup = g_coast;
    auto pw = g_coastWater;
    if (pickup.first < 0 || pw.first < 0) return;
    if (W.grid.ok && W.grid.k(pw.first, pw.second) != 2) {
        auto n = W.grid.nearest(pickup.first, pickup.second, 6, [&](int x, int y) {
            return W.grid.k(x, y) == 2 && W.grid.interior(x, y);
        });
        if (n) pw = *n;
    }
    int occ = sapc->occupants;
    if (phase == 0) {
        if (occ > 0) {
            if (!loadTick) loadTick = c.tick;
            bool partyHere = false;
            for (const auto& u : c.units)
                if (g_party.count(u.id) && dist(u.x, u.y, pickup.first, pickup.second) <= 6) partyHere = true;
            if (occ >= 4 || !partyHere || c.tick - loadTick > 120) { phase = 1; sailTick = c.tick; }
        } else
            loadTick = 0;
    }
    if (phase == 0) {
        for (int idx = 0; idx < (int)c.acts.size() && !ob.full(); ++idx) {
            const auto& a = c.acts[idx];
            if (a.kind != "board") continue;
            bool near = false;
            std::string uu, tt;
            if (a.unit == sapc->id) { uu = a.target; tt = sapc->id; }
            else { uu = a.unit; tt = a.target; }
            if (tt != sapc->id) continue;
            if (!uu.empty() && !g_party.count(uu)) continue;
            for (const auto& x : c.units)
                if (x.id == uu) near = dist(x.x, x.y, sapc->x, sapc->y) <= 4.0;
            if (!near) continue;
            auto& m = W.mem[uu];
            if (m.lastKind == "board" && m.lastTarget == sapc->id && c.tick - m.lastOrderTick < 20) {
                ob.usedObj.insert(uu);
                continue;
            }
            if (!a.unit.empty() && !ob.objFree(a.unit)) continue;
            if (ob.pushAct(a, false)) { m.lastKind = "board"; m.lastTarget = sapc->id; m.lastOrderTick = c.tick; }
        }
        if (ob.objFree(sapc->id) && (dist(sapc->x, sapc->y, pw.first, pw.second) > 0.8 || W.grid.k(sapc->x, sapc->y) != 2))
            issueMarch(c, ob, *sapc, pw.first, pw.second, false, 15);
        for (const auto& u : c.units) {
            if (!g_party.count(u.id) || !ob.objFree(u.id)) continue;
            if (dist(u.x, u.y, sapc->x, sapc->y) <= 2.5) continue;
            if (dist(u.x, u.y, pickup.first, pickup.second) > 2.0)
                issueMarch(c, ob, u, pickup.first, pickup.second, false, 20);
            else
                issueMarch(c, ob, u, sapc->x, sapc->y, false, 20);
        }
    } else if (phase == 1) {
        auto fb = focusBuilding();
        auto land = landingCell(W.enemyComp, fb.first, fb.second);
        if (occ <= 0 && c.tick - sailTick > 4) {
            phase = 0;
            g_party.clear();
            loadTick = 0;
        } else if (dist(sapc->x, sapc->y, land.first, land.second) <= 4.0 || c.tick - sailTick > 500) {
            bool done = false;
            for (int idx : c.actsByUnit[sapc->id]) {
                const auto& a = c.acts[idx];
                if (a.kind == "unload") { if (ob.pushAct(a, false)) done = true; break; }
            }
            if (!done && ob.objFree(sapc->id) && dist(sapc->x, sapc->y, land.first, land.second) > 1.0)
                issueMarch(c, ob, *sapc, land.first, land.second, false, 15);
        } else if (ob.objFree(sapc->id)) {
            issueMarch(c, ob, *sapc, land.first, land.second, false, 15);
        }
    }
}

void navy(Ctx& c, OrderBook& ob, const AttackIndex& ai) {
    std::vector<const Obj*> ships;
    int val = 0;
    for (const auto& u : c.units)
        if (isNavalCombat(u.type)) { ships.push_back(&u); val += unitValue(u.type); }
    if (ships.empty()) return;
    int wcomp = W.grid.ok ? W.grid.waterC(ships[0]->x, ships[0]->y) : -1;
    int dreds = 0, subs = 0, hyds = 0;
    double cx = 0, cy = 0;
    for (auto* s : ships) {
        if (s->type == "DRED") ++dreds;
        else if (s->type == "SUB") ++subs;
        else if (s->type == "HYD") ++hyds;
        cx += s->x; cy += s->y;
    }
    cx /= ships.size(); cy /= ships.size();
    static int navState = 0, navPeak = 0, lastFrame = -1;
    if (c.frame < lastFrame) { navState = 0; navPeak = 0; }
    lastFrame = c.frame;
    if (navState == 0 && (dreds >= 2 || (dreds >= 1 && subs >= 1) || (W.mode == Mode::MW && dreds >= 1 && c.credits < 1000) || c.frame > 50000)) {
        navState = 1;
        navPeak = val;
    }
    if (navState == 1) {
        navPeak = std::max(navPeak, val);
        if (val < navPeak / 4 && dreds == 0) navState = 0;
    }
    int baseX = c.cyX >= 0 ? c.cyX : W.myX, baseY = c.cyY >= 0 ? c.cyY : W.myY;
    auto home = snapWater(baseX + (W.enemyStarts[0].first - baseX) / 6, baseY + (W.enemyStarts[0].second - baseY) / 6, wcomp, 30);
    auto focus = focusBuilding();
    int ftx = 0, fty = 0;
    std::pair<int, int> seaT = focus;
    if (ringCell(focus.first, focus.second, wcomp, 8, 20, (int)cx, (int)cy, ftx, fty)) seaT = {ftx, fty};
    else seaT = snapWater(focus.first, focus.second, wcomp, 40);
    std::vector<std::pair<int, int>> spots;
    if (W.grid.ok) spots = spotCells(focus.first, focus.second, wcomp);
    GroupCfg cfg;
    cfg.landOnly = false;
    int hydIdx = 0;
    for (auto* sp : ships) {
        const Obj& s = *sp;
        if (s.type == "DRED") {
            if (!ob.objFree(s.id)) continue;
            const Act* best = nullptr;
            double bs = 1e18;
            for (int idx : c.actsByUnit[s.id]) {
                const auto& a = c.acts[idx];
                if (a.kind != "attack") continue;
                const Obj* e = nullptr;
                for (const auto& en : c.enemies)
                    if (en.id == a.target) { e = &en; break; }
                if (!e) continue;
                double d = dist(s.x, s.y, e->x, e->y);
                if (d > 24.5 || d < 8.0) continue;
                double sc = (e->cat == "building" ? buildingPriority(e->type) * 3 : 8) + d * 0.1;
                if (e->cat == "naval") sc += 20;
                if (e->cat == "building" && e->hp < 100) sc -= 2;
                if (sc < bs) { bs = sc; best = &a; }
            }
            if (best) {
                auto& m = W.mem[s.id];
                if (!(m.lastKind == "attack" && m.lastTarget == best->target && c.tick - m.lastOrderTick < 10)) {
                    if (ob.pushAct(*best, false)) { m.lastKind = "attack"; m.lastTarget = best->target; m.lastOrderTick = c.tick; }
                } else
                    ob.usedObj.insert(s.id);
                continue;
            }
            if (navState == 0) {
                if (dist(s.x, s.y, home.first, home.second) > 6) issueMarch(c, ob, s, home.first, home.second, false, 30);
                continue;
            }
            bool inRing = false;
            for (auto& kv : W.enemyBlds) {
                double d = dist(s.x, s.y, kv.first.first, kv.first.second);
                if (d >= 8.0 && d <= 24.0) { inRing = true; break; }
            }
            if (inRing) continue;
            std::pair<int, int> b = focus;
            if (!W.enemyBlds.empty()) {
                double bestD = 1e18;
                for (auto& kv : W.enemyBlds) {
                    double d = dist(s.x, s.y, kv.first.first, kv.first.second) + buildingPriority(kv.second.type) * 1.5;
                    if (d < bestD) { bestD = d; b = kv.first; }
                }
            }
            std::pair<int, int> stand;
            int rx = 0, ry = 0;
            if (W.enemyBlds.empty() && ringCell(b.first, b.second, wcomp, 9, 13, s.x, s.y, rx, ry))
                stand = {rx, ry};
            else
                stand = dredStand(b.first, b.second, wcomp, s.x, s.y);
            if (dist(s.x, s.y, stand.first, stand.second) > 2.5)
                issueMarch(c, ob, s, stand.first, stand.second, false, 20);
            continue;
        }
        if (s.type == "HYD") {
            if (!ob.objFree(s.id)) continue;
            if (navState == 0 && c.frame < 3000) {
                if (dist(s.x, s.y, home.first, home.second) > 6) issueMarch(c, ob, s, home.first, home.second, true, 30);
                continue;
            }
            if (!spots.empty()) {
                auto st = spots[hydIdx % spots.size()];
                if (dist(s.x, s.y, st.first, st.second) > 2.5)
                    issueMarch(c, ob, s, st.first, st.second, true, 15);
                else {
                    GroupCfg hc = cfg;
                    hc.engageRange = 8;
                    commandUnit(c, ob, ai, s, -1, -1, hc, false);
                }
            } else if (navState == 1) {
                GroupCfg hc = cfg;
                hc.engageRange = 10;
                commandUnit(c, ob, ai, s, seaT.first, seaT.second, hc, true);
            } else if (dist(s.x, s.y, home.first, home.second) > 6) {
                issueMarch(c, ob, s, home.first, home.second, true, 30);
            }
            ++hydIdx;
            continue;
        }
        if (!ob.objFree(s.id)) continue;
        GroupCfg sc = cfg;
        sc.engageRange = 10;
        if (navState == 1)
            commandUnit(c, ob, ai, s, seaT.first, seaT.second, sc, true);
        else if (dist(s.x, s.y, home.first, home.second) > 6)
            commandUnit(c, ob, ai, s, home.first, home.second, sc, true);
        else
            commandUnit(c, ob, ai, s, -1, -1, sc, true);
    }
}

// ---------------------------------------------------------------------------
// Superweapons
// ---------------------------------------------------------------------------
// Spy plane: reveal (permanently, fog is off) the most unexplored area around the enemy base.
std::pair<int, int> spyPlaneTarget() {
    auto es = W.enemyStarts[std::min<int>(W.enemyIdx, (int)W.enemyStarts.size() - 1)];
    std::vector<std::pair<int, int>> cand;
    for (int dy = -18; dy <= 18; dy += 6)
        for (int dx = -18; dx <= 18; dx += 6) cand.push_back({es.first + dx, es.second + dy});
    for (auto& kv : W.enemyBlds) cand.push_back(kv.first);
    std::pair<int, int> best = es;
    double bs = -1e18;
    for (auto [x, y] : cand) {
        if (!W.grid.ok || !W.grid.in(x, y) || W.grid.k(x, y) < 0) continue;
        int unk = 0, land = 0;
        for (int sy = -7; sy <= 7; sy += 2)
            for (int sx = -7; sx <= 7; sx += 2) {
                int px = x + sx, py = y + sy;
                if (!W.grid.in(px, py) || W.grid.k(px, py) < 0) continue;
                if (sx * sx + sy * sy > 49) continue;
                bool known = g_visValid && g_vis[py * W.grid.W + px] >= 0;
                if (!known) ++unk;
                if (W.grid.isLand(px, py)) ++land;
            }
        double s = unk * 2 + land * 0.5 - dist(x, y, es.first, es.second) * 0.6;
        if (s > bs) { bs = s; best = {x, y}; }
    }
    return best;
}

void superweapons(Ctx& c, OrderBook& ob) {
    for (size_t i = 0; i < c.superweapons.size(); ++i) {
        const auto& t = c.superweapons[i];
        if (c.swTargets[i] != "cell") continue;
        if (t == "SpyPlaneSpecial") {
            if (ob.usedLane.count("superweapon") || ob.full()) continue;
            auto p = spyPlaneTarget();
            ob.orders.push_back(ra_arena::request::superweapon(c.tick, t, p.first, p.second));
            ob.usedLane.insert("superweapon");
            continue;
        }
        if (t == "NukeSpecial" || t == "LightningStormSpecial" || t == "GeneticConverterSpecial" || t == "ParaDropSpecial") {
            // target: enemy building cluster (most buildings within 4 cells), prefer factories
            std::pair<int, int> best{-1, -1};
            int bs = -1;
            for (auto& kv : W.enemyBlds) {
                int s = 0;
                for (auto& kv2 : W.enemyBlds)
                    if (dist2(kv.first.first, kv.first.second, kv2.first.first, kv2.first.second) <= 16) s += 6 - buildingPriority(kv2.second.type);
                if (s > bs) { bs = s; best = kv.first; }
            }
            if (best.first < 0) best = W.enemyStarts[std::min<int>(W.enemyIdx, (int)W.enemyStarts.size() - 1)];
            if (t == "ParaDropSpecial" && W.islandMap) continue;
            if (ob.usedLane.count("superweapon")) continue;
            if (ob.full()) continue;
            ob.orders.push_back(ra_arena::request::superweapon(c.tick, t, best.first, best.second));
            ob.usedLane.insert("superweapon");
        }
    }
}

// ---------------------------------------------------------------------------
std::vector<std::string> decide(const Value& view) {
    Ctx c;
    parse(view, c);
    W.tick = c.tick;
    W.frame = c.frame;
    initWorld(c);
    OrderBook ob;
    ob.cap = (int)std::clamp<std::int64_t>(view["maxOrdersPerStep"].integer(1), 1, 128);
    buildVis(c);
    updateIntel(c);

    // 1. deploy MCV (only if no construction yard)
    if (c.cyX < 0) {
        for (const auto& a : c.acts)
            if (a.kind == "deploy" && (a.type == "SMCV" || a.type == "AMCV")) { ob.pushAct(a, false); break; }
    }
    // 2. place buildings
    placeReady(c, ob);
    // 3. structures
    buildStructures(c, ob);
    buildDefense(c, ob);
    // 4. units
    produceUnits(c, ob);
    // 5. engineers
    if (W.mode == Mode::MW) mwCapture(c, ob);
    else engineers(c, ob);
    // 6. army
    AttackIndex ai;
    ai.build(c);
    if (W.islandMap && g_coast.first >= 0) {
        int sent = 0;
        for (const auto& u : c.units) {
            if (u.type != "E2") continue;
            if (cnt(c, "NAYARD") == 0 && sent < 4) {
                int si = sent++;
                auto tgt = g_spots.empty() ? g_coast : g_spots[std::min<size_t>(si, g_spots.size() - 1)];
                issueMarch(c, ob, u, tgt.first, tgt.second, false, 30);
            }
            ob.usedObj.insert(u.id);  // keep island E2 scouts out of land army (avoids water attack_march)
        }
    }
    if (W.mode == Mode::MW) mwAir(c, ob);
    else {
        invasion(c, ob, ai);
        landArmy(c, ob, ai);
        navy(c, ob, ai);
    }
    // 7. harvesters idle -> harvest nearest offered
    for (const auto& u : c.units) {
        if (u.type != "HARV" || !ob.objFree(u.id)) continue;
        auto& m = W.mem[u.id];
        if (c.tick - m.lastOrderTick < 40) continue;
        // only nudge if harvester has been at the same spot (idle) - track position
        if (m.tx == u.x && m.ty == u.y) {
            const Act* best = nullptr;
            double bd = 1e18;
            for (int idx : c.actsByUnit[u.id]) {
                const auto& a = c.acts[idx];
                if (a.kind != "harvest") continue;
                double d = dist(a.x, a.y, u.x, u.y);
                if (d < bd) { bd = d; best = &a; }
            }
            if (best && u.cargo >= 0 && u.cargo < 40 && ob.pushAct(*best, false)) m.lastOrderTick = c.tick;
        }
        m.tx = u.x;
        m.ty = u.y;
    }
    // 8. superweapons
    superweapons(c, ob);
    // 9. repair damaged buildings when rich
    if (c.credits > 1500) {
        for (const auto& b : c.blds) {
            if (b.hp >= 60 || ob.full()) continue;
            for (int idx : c.actsByUnit[b.id]) {
                const auto& a = c.acts[idx];
                if (a.kind == "repair") { ob.pushAct(a, false); break; }
            }
        }
    }
    return ob.orders;
}

}  // namespace bot

int main() {
    ra_arena::Options o;
    o.name = "rusbot";
    o.version = "1.0.0";
    o.cache = &bot::g_cache;
    return ra_arena::run([](const ra_arena::Value& v) { return bot::decide(v); }, o);
}
