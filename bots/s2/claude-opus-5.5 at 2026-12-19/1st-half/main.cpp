// rusbot - RA Arena season 2 C++20 bot (Russians, side 8).
// Modes: battle / meatgrind (land tank push), navalwar / megawealth (islands: navy + dreadnoughts).
#include "common.h"
#include "econ.h"
#include "army.h"

namespace bot {

ra_arena::MatchCache g_cache;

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
    initOre();
    initCoast();
}

// ---------------------------------------------------------------------------
// Economy / production
// ---------------------------------------------------------------------------
std::string mwBuildNext(const Ctx& c) {
    int nPow = cnt(c, "NAPOWR"), nBar = cnt(c, "NAHAND"), nWf = cnt(c, "NAWEAP"), nRad = cnt(c, "NARADR");
    int nTech = cnt(c, "NATECH"), nYard = cnt(c, "NAYARD");
    int surplus = powerSurplus(c);
    auto need = [&](const std::string& t) -> std::string {
        if (surplus - buildingDrain(t) < 0 && canProduce(c, "NAPOWR")) return "NAPOWR";
        return t;
    };
    if (nPow == 0) return "NAPOWR";
    if (nBar == 0) return need("NAHAND");
    if (nYard == 0) return need("NAYARD");
    if (nWf == 0) return need("NAWEAP");
    if (nRad == 0) return need("NARADR");
    if (nTech == 0) return need("NATECH");
    if (surplus < 40) return "NAPOWR";
    return "";
}

void buildStructures(Ctx& c, OrderBook& ob) {
    if (ob.usedLane.count("building")) return;
    if (laneBusy(c, "building")) return;
    std::string next;
    if (W.mode == Mode::MW) next = mwBuildNext(c);
    else if (W.islandMap) next = navalBuildNext(c);
    else next = landBuildNext(c);
    if (next.empty()) return;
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
    if (W.mode == Mode::MW) return;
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

void produceUnits(Ctx& c, OrderBook& ob) {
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
        bool rich = c.credits > 2200;
        if (canProduce(c, "DRED") && dreds <= subs) want = "DRED";
        else if (W.enemyAir && hyd * 3 < subs + dreds && canProduce(c, "HYD")) want = "HYD";
        else if (canProduce(c, "SUB") && (c.credits > 1100 || W.mode != Mode::MW) && (W.mode != Mode::MW || subs < 2 || !canProduce(c, "DRED")))
            want = (W.mode == Mode::MW && cnt(c, "NATECH") == 0 && subs >= 1) ? "" : "SUB";
        if (W.mode == Mode::MW && cnt(c, "NATECH") == 0 && !inProd(c, "NATECH") && c.credits < 4000) want = "";
        if (!want.empty()) produce(c, ob, want);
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

void navy(Ctx& c, OrderBook& ob, const AttackIndex& ai) {
    std::vector<const Obj*> ships;
    int val = 0;
    for (const auto& u : c.units)
        if (isNavalCombat(u.type)) { ships.push_back(&u); val += unitValue(u.type); }
    if (ships.empty()) return;
    int wcomp = W.grid.ok ? W.grid.waterC(ships[0]->x, ships[0]->y) : -1;
    int dreds = 0;
    for (auto* s : ships)
        if (s->type == "DRED") ++dreds;
    static int navState = 0;
    static int navPeak = 0;
    if (navState == 0 && (dreds >= 2 || val >= 6000 || (W.mode == Mode::MW && dreds >= 1 && c.credits < 1000) || c.frame > 50000)) { navState = 1; navPeak = val; }
    if (navState == 1) {
        navPeak = std::max(navPeak, val);
        if (val < navPeak / 4 && dreds == 0) navState = 0;
    }
    // target: nearest known enemy building to water, else enemy start
    std::pair<int, int> tb = strategicTarget(ships[0]->x, ships[0]->y, -1);
    auto seaT = snapWater(tb.first, tb.second, wcomp, 40);
    int baseX = c.cyX >= 0 ? c.cyX : W.myX, baseY = c.cyY >= 0 ? c.cyY : W.myY;
    auto home = snapWater(baseX + (W.enemyStarts[0].first - baseX) / 6, baseY + (W.enemyStarts[0].second - baseY) / 6, wcomp, 30);
    GroupCfg cfg;
    cfg.landOnly = false;
    for (auto* sp : ships) {
        const Obj& s = *sp;
        if (!ob.objFree(s.id)) continue;
        if (s.type == "DRED") {
            // bombard buildings in range 25 using attack candidates; prefer high-priority structures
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
                if (d > 24 || d < 8) continue;
                double sc = (e->cat == "building" ? buildingPriority(e->type) * 3 : 8) + d * 0.1;
                if (e->cat == "naval") sc += 20;
                if (sc < bs) { bs = sc; best = &a; }
            }
            if (best) {
                auto& m = W.mem[s.id];
                if (!(m.lastKind == "attack" && m.lastTarget == best->target && c.tick - m.lastOrderTick < 10)) {
                    if (ob.pushAct(*best, false)) { m.lastKind = "attack"; m.lastTarget = best->target; m.lastOrderTick = c.tick; }
                } else ob.usedObj.insert(s.id);
                continue;
            }
            if (navState == 1) {
                // approach to ~16 cells from target building
                double d = dist(s.x, s.y, tb.first, tb.second);
                if (d > 18) issueMarch(c, ob, s, seaT.first, seaT.second, false, 20);
            } else {
                issueMarch(c, ob, s, home.first, home.second, false, 30);
            }
            continue;
        }
        // subs / hydras / squids escort: engage naval/air threats near, else follow
        GroupCfg sc = cfg;
        sc.engageRange = 10;
        if (navState == 1) commandUnit(c, ob, ai, s, seaT.first, seaT.second, sc, true);
        else {
            if (dist(s.x, s.y, home.first, home.second) > 6) commandUnit(c, ob, ai, s, home.first, home.second, sc, true);
            else commandUnit(c, ob, ai, s, -1, -1, sc, true);
        }
    }
}

// ---------------------------------------------------------------------------
// Superweapons
// ---------------------------------------------------------------------------
void superweapons(Ctx& c, OrderBook& ob) {
    for (size_t i = 0; i < c.superweapons.size(); ++i) {
        const auto& t = c.superweapons[i];
        if (c.swTargets[i] != "cell") continue;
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
    engineers(c, ob);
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
    landArmy(c, ob, ai);
    navy(c, ob, ai);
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
    // 7b. megawealth: liquidate non-essential buildings once the navy tech is up and money is short
    if (W.mode == Mode::MW && cnt(c, "NATECH") > 0 && cnt(c, "NAYARD") > 0 && c.credits < 1500 && c.tick % 8 == 0) {
        static const char* order[] = {"NAHAND", "NARADR", "NAWEAP"};
        for (const char* t : order) {
            bool done = false;
            for (const auto& b : c.blds) {
                if (b.type != t || ob.full()) continue;
                for (int idx : c.actsByUnit[b.id]) {
                    const auto& a = c.acts[idx];
                    if (a.kind == "sell") { done = ob.pushAct(a, false); break; }
                }
                if (done) break;
            }
            if (done) break;
        }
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
