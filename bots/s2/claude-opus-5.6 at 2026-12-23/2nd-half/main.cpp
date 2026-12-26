// redtide - mass conscript pressure on land maps, amphibious conscript drops on island maps.
#include "core.hpp"
#include "params.hpp"
#include "loop.hpp"

namespace {
enum class TS { Load, Go, Unload, Back };
struct Ship { TS st = TS::Load; int since = 0; P land; bool oil = false; int lastOcc = 0; int px = -1, py = -1, pf = 0; };

struct Brain {
    std::unordered_map<string, Ship> ships;
    std::unordered_map<string, std::pair<string, int>> boarding;  // unit -> ship, frame
    std::unordered_set<string> attackers;
    std::unordered_map<string, int> engTarget;                    // engineer -> frame of capture order
    std::unordered_map<string, std::pair<int, int>> repairAt;     // building -> frame, hp
    std::unordered_map<string, P> sweep; std::unordered_set<int> skip;
    bool attacking = false;
    int need = 0, lastAttackStart = -99999, retreatAt = -99999, homeComp = 0, enemyComp = 0, waves = 0;
    int lastSwf = -9999, seenShips = 0, seenAir = 0, lastEnemyBld = 0;
    double enemyKnown = 0, threatHome = 0;
    P rally, pickup, threatPos, approach, yardSpot, yardRef, gather, stage;
    std::unordered_set<string> staging; int stageNeed = 0, stageSince = 0;
    vector<int> dEnemyL, dHomeH;
    Params pr;

    static bool combatLand(const Unit& u) {
        return u.canMarch && u.cat != "building" && !isHarv(u.type) && !isMcv(u.type) && !isTransport(u.type) && !isNavalType(u.type) && !isAirType(u.type) && u.type != "SENGINEER" && u.type != "ENGINEER" && u.type != "YENGINEER";
    }
    static bool infType(const string& t) {
        static const std::set<string> s = {"E1", "E2", "GGI", "INIT", "DOG", "ADOG", "SHK", "FLAKT", "BRUTE", "DESO", "SNIPE", "VIRUS", "YURI", "YURIPR", "TERROR", "IVAN", "GHOST", "TANY", "BORIS", "CLEG", "SENGINEER", "ENGINEER", "YENGINEER", "SPY"};
        return s.count(t) > 0;
    }
    double enemyInf = 0, enemyVeh = 0;
    static bool wall(const string& t) { return t == "NAWALL" || t == "GAWALL" || t == "GAFWLL"; }
    static bool isThreat(const Enemy& e) { return strengthOf(e.type) > 0 && !isHarv(e.type); }

    // ------------------------------------------------------------ setup
    int oilComp = 0, lastEng = -99999;
    static bool engType(const string& t) { return t == "SENGINEER" || t == "ENGINEER" || t == "YENGINEER"; }
    void refreshOil() {
        std::map<int, int> n;
        for (auto& o : oils) { int c = W.landAt(o.x, o.y); if (c && c != homeComp && c != enemyComp) n[c]++; }
        int b = 1; oilComp = 0;
        for (auto& [c, k] : n) if (k > b) { b = k; oilComp = c; }
    }
    P guardSite() {
        P best; double bd = 1e18;
        for (auto& o : oils) if (W.landAt(o.x, o.y) == oilComp) { double d = eucl(o.x, o.y, pickup.x, pickup.y); if (d < bd) { bd = d; best = o; } }
        return best.ok() ? W.snap(best.x + 1, best.y + 3, 'l', oilComp) : best;
    }
    // hold the oil island: hunt intruders, otherwise stand next to a derrick
    bool guardOil(const Unit& u) {
        const Enemy* t = nullptr; double bd = 16;
        for (auto& e : W.enemies) {
            if (isNavalType(e.type) || isAirType(e.type) || e.type == "CAOILD" || W.landAt(e.x, e.y) != oilComp) continue;
            double d = eucl(u.x, u.y, e.x, e.y) - (engType(e.type) ? 4 : 0);
            if (d < bd) { bd = d; t = &e; }
        }
        if (t) { if (bd < 6.5) W.hit(u, t->id, 200); else W.go(u, t->x, t->y, true, 3); return true; }
        for (auto& [k, m] : W.eb) if (m.type != "CAOILD" && !isNavalYard(m.type) && W.landAt(m.x + 1, m.y + 1) == oilComp) return false;
        vector<P> g;
        for (auto& o : oils) if (W.landAt(o.x, o.y) == oilComp) g.push_back(o);
        if (g.empty()) return false;
        auto& o = g[std::hash<string>{}(u.id) % g.size()];
        if (cheb(u.x, u.y, o.x, o.y) > 5) W.go(u, o.x + 1, o.y + 3, true, 3);
        return true;
    }
    void refresh() {
        homeComp = W.landAt(W.start.x, W.start.y);
        enemyComp = W.landAt(W.enemyStart.x, W.enemyStart.y);
        refreshOil();
        P b = W.base();
        double d = std::max(1.0, eucl(b.x, b.y, W.enemyStart.x, W.enemyStart.y));
        double fx = (W.enemyStart.x - b.x) / d, fy = (W.enemyStart.y - b.y) / d;
        rally = W.snap(b.x + (int)(fx * pr.rallyDist), b.y + (int)(fy * pr.rallyDist), 'l', homeComp);
        if (!rally.ok()) rally = W.snap(b.x + 5, b.y + 5, 'l', homeComp);
        approach = W.snap(W.enemyStart.x - (int)(fx * 5), W.enemyStart.y - (int)(fy * 5), 'l', enemyComp);
        if (!approach.ok()) approach = W.enemyStart;
        if (W.island) {
            // pickup: shore cell between base and the enemy; gather: inland, away from the ships
            if (!yardSpot.ok()) findYard();
            P yr = yardSpot;
            if (auto* y = W.bld("NAYARD")) yr = {y->x, y->y};
            if (!pickup.ok() || W.occupied(pickup.x, pickup.y) || yr.x != yardRef.x || yr.y != yardRef.y) {
                yardRef = yr;
                vector<int> hd;
                if (yr.ok()) hd = W.bfs({{yr.x + 1, yr.y + 1}}, 'h');
                double bs = 1e18; P best;
                for (int y = b.y - 16; y <= b.y + 16; ++y) for (int x = b.x - 16; x <= b.x + 16; ++x) {
                    if (!inb(x, y) || W.landc[y][x] != homeComp || W.occupied(x, y)) continue;
                    int wet = 0, dry = 0;
                    for (int dx = -2; dx <= 2; ++dx) for (int dy = -2; dy <= 2; ++dy) if (inb(x + dx, y + dy)) { char c = W.T[y + dy][x + dx]; wet += c == 'w' || c == 'b'; dry += c == 'l'; }
                    if (wet < 3 || dry < 8) continue;
                    double sc = eucl(x, y, b.x, b.y) + 0.25 * eucl(x, y, W.enemyStart.x, W.enemyStart.y) + (W.waterc[y][x] ? 0 : 0);
                    if (eucl(x, y, b.x, b.y) < 7) sc += 6;
                    if (!hd.empty()) { if (hd[y * N + x] == INT_MAX) continue; sc += 0.6 * hd[y * N + x]; }
                    if (sc < bs) { bs = sc; best = {x, y}; }
                }
                pickup = best.ok() ? best : W.snap(b.x + (int)(fx * 7), b.y + (int)(fy * 7), 'l', homeComp);
                dHomeH.clear();
                W.log("pickup " + std::to_string(pickup.x) + "," + std::to_string(pickup.y));
            }
            double pd = std::max(1.0, eucl(b.x, b.y, pickup.x, pickup.y));
            double k = pd > 11 ? (pd - 8) / pd : 0.0;
            gather = W.snap(b.x + (int)((pickup.x - b.x) * k) + (k == 0 ? (int)(-fx * 5) : 0), b.y + (int)((pickup.y - b.y) * k) + (k == 0 ? (int)(-fy * 5) : 0), 'l', homeComp);
            if (!gather.ok()) gather = pickup;
        } else {
            pickup = gather = rally;
            const auto& d = W.field(approach, 'l');
            (void)d;
            P c = rally; int guard = 0;
            while (guard++ < 12 && W.pathLen(c.x, c.y, approach, 'l') > pr.stageDist && W.pathLen(c.x, c.y, approach, 'l') != INT_MAX) { P n = W.via(c.x, c.y, approach, 'l', 8); if (n.x == c.x && n.y == c.y) break; c = n; }
            stage = c;
        }
    }

    void findYard() {
        P b = W.base(); double bs = 1e18;
        for (int y = b.y - 18; y <= b.y + 18; ++y) for (int x = b.x - 18; x <= b.x + 18; ++x) {
            bool ok = true;
            for (int i = 0; i < 4 && ok; ++i) for (int j = 0; j < 4 && ok; ++j) ok = inb(x + i, y + j) && W.waterc[y + j][x + i] == mainWater();
            if (!ok) continue;
            P l = W.snap(x + 1, y + 1, 'l', homeComp, 6);
            double s = eucl(x + 2, y + 2, b.x, b.y) + (l.ok() ? 0.5 * cheb(l.x, l.y, x + 1, y + 1) : 20);
            if (s < bs) { bs = s; yardSpot = {x, y}; }
        }
        W.log("yard spot " + std::to_string(yardSpot.x) + "," + std::to_string(yardSpot.y));
    }
    void scoutYard() {
        if (!W.island || W.cnt("NAYARD") > 0) return;
        if (!yardSpot.ok()) findYard();
        if (!yardSpot.ok()) return;
        const Unit* s = nullptr;
        for (auto& u : W.units) if (u.type == "DOG") s = &u;
        if (!s) for (auto& u : W.units) if (u.type == "E2") { s = &u; break; }
        if (!s) return;
        P l = W.snap(yardSpot.x + 1, yardSpot.y + 1, 'l', homeComp, 14);
        bool ready = W.prod.count("building") && W.prod["building"].type == "NAYARD" && W.prod["building"].state == "ready" && W.places.empty();
        if (ready && cheb(s->x, s->y, l.x, l.y) <= 3) { int k = W.frame / 480 % 8; static const int ox[] = {4, -4, 0, 0, 6, -6, 6, -6}, oy[] = {0, 0, 4, -4, 6, -6, -6, 6}; P q = W.snap(l.x + ox[k], l.y + oy[k], 'l', homeComp, 6); if (q.ok()) l = q; }
        if (l.ok()) W.go(*s, l.x, l.y, false, 1, 80);
        W.used.insert(s->id);
    }

    // ------------------------------------------------------------ buildings
    // next building to construct according to the mode plan; empty when nothing is wanted
    string nextBuilding() {
        auto have = [&](const string& t) { return W.cnt(t); };
        string want;
        for (auto& s : pr.plan) {
            // each plan entry: type, count, min frame, min credits
            if (have(s.type) >= s.count || W.frame < s.minFrame || W.credits < s.minCredits) continue;
            if (!W.can(s.type)) continue;
            want = s.type; break;
        }
        if (W.pout < W.pdrain && have("NACNST")) return "NAPOWR";
        if (want.empty()) return want;
        if (want != "NAPOWR" && have("NAPOWR") > 0 && W.pout - W.pdrain + powerOf(want) < 0) want = "NAPOWR";
        if (W.pout < W.pdrain) want = "NAPOWR";
        return want;
    }
    double placeScore(const string& t, int x, int y) {
        P f = foundation(t), b = W.base();
        double cx = x + f.x / 2.0, cy = y + f.y / 2.0;
        double d = std::max(1.0, eucl(b.x, b.y, W.enemyStart.x, W.enemyStart.y));
        double fx = (W.enemyStart.x - b.x) / d, fy = (W.enemyStart.y - b.y) / d;
        double fwd = (cx - b.x) * fx + (cy - b.y) * fy;
        double dist = eucl(cx, cy, b.x, b.y);
        double s = 0;
        // keep lanes open: penalise touching other buildings
        int touch = 0;
        for (auto& o : W.blds) {
            P g = foundation(o.type);
            int gx = std::max({o.x - (x + f.x), x - (o.x + g.x), 0}), gy = std::max({o.y - (y + f.y), y - (o.y + g.y), 0});
            if (std::max(gx, gy) == 0) ++touch;
        }
        s += touch * 3.0;
        if (t == "NAREFN") {
            double best = 60;
            if (W.md) for (int i = 0; i < W.md->nore; ++i) {
                auto& o = W.md->ore[i];
                if (o.n < 20 || W.landAt(o.x, o.y) != homeComp) continue;
                best = std::min(best, eucl(cx, cy, o.x, o.y) - (o.gems ? 3 : 0));
            }
            return s + best * 2;
        }
        if (t == "NAYARD") return dist + (W.waterc[y + 1][x + 1] == mainWater() ? 0 : 200);
        if (t == "NAPOWR" || t == "NATECH" || t == "NARADR") return s + fwd * 0.8 + dist * 0.3;
        if (t == "NAHAND" || t == "NAWEAP") return s - fwd * 0.6 + dist * 0.4;
        if (t == "NALASR" || t == "TESLA") {
            // On island maps: place NALASR near shore to cover water approaches
            if (W.island) {
                // Find nearest water within 8 cells - lower score = better placement near water
                double nearWater = 999;
                for (int dx = -8; dx <= 8; ++dx) for (int dy = -8; dy <= 8; ++dy) {
                    int wx = (int)cx + dx, wy = (int)cy + dy;
                    if (inb(wx, wy) && W.T[wy][wx] == 'w') nearWater = std::min(nearWater, eucl(cx, cy, wx, wy));
                }
                return -fwd * 0.5 + nearWater * 1.5; // prefer positions near shore
            }
            return -fwd * 1.0;
        }
        if (t == "NAFLAK") return dist;
        return s + dist * 0.5;
    }
    short mw = 0;
    short mainWater() {
        if (mw) return mw;
        std::map<short, int> c;
        for (auto& r : W.waterc) for (short v : r) if (v) c[v]++;
        int b = 0;
        for (auto& [k, n] : c) if (n > b) { b = n; mw = k; }
        return mw;
    }
    void buildings() {
        for (const char* cat : {"building", "defense"}) {
            auto it = W.prod.find(cat);
            if (it != W.prod.end() && it->second.state == "ready") {
                const PlaceC* best = nullptr; double bs = 1e18;
                for (auto& p : W.places) if (p.cat == cat) { double s = placeScore(p.type, p.x, p.y); if (s < bs) { bs = s; best = &p; } }
                if (best && !W.usedCat.count(cat)) { W.usedCat.insert(cat); W.orders.push_back(best->id); }
            }
        }
        if (W.qn("building") == 0) {
            string w = nextBuilding();
            if (!w.empty()) W.make(w, 1);
        }
        if (W.qn("defense") == 0) {
            string w;
            int flakWant = seenAir > 0 ? (seenAir >= 3 ? 3 : 2) : 0;
            // Shore defense: detect amphibious threats (GHOST/TANY/ROBO seen near our shore)
            bool amphThreat = false;
            for (auto& [k, m] : W.eu) if (m.type == "GHOST" || m.type == "TANY" || m.type == "ROBO" || m.type == "LCRF") amphThreat = true;
            int lasrWant = pr.lasr + (threatHome > 6 ? 2 : 0) + (amphThreat ? pr.shoreNalasr : 0);
            if (W.cnt("NAFLAK") < flakWant) w = "NAFLAK";
            else if (W.frame >= pr.lasrFrame && W.cnt("NALASR") < lasrWant && W.credits > 700) w = "NALASR";
            // Always build shore NALASR on island maps earlier for amphibious defense
            else if (W.island && pr.shoreNalasr > 0 && W.cnt("NALASR") < pr.shoreNalasr && W.frame >= 1500 && W.credits > 600) w = "NALASR";
            if (w == "NAFLAK" && W.pout - W.pdrain < 50) w = "";
            if (!w.empty()) W.make(w, 1);
        }
        // repairs
        for (auto& b : W.blds) {
            if (b.hp > 65 || W.credits < 400 || !W.rep.count(b.id)) continue;
            auto& r = repairAt[b.id];
            if (r.first && W.frame - r.first < 480) continue;
            if (r.first && b.hp > r.second + 5) { r = {W.frame, b.hp}; continue; }
            if (W.push(b.id, W.rep[b.id])) r = {W.frame, b.hp};
        }
    }

    // ------------------------------------------------------------ production
    void production() {
        int e2 = W.cntU("E2"), eng = W.cntU("SENGINEER");
        for (auto& [id, s] : ships) (void)s;
        // infantry
        int engWant = pr.engineers;
        int freeOil = 0;
        for (auto& o : oils) if (!oilTaken(o)) ++freeOil;
        engWant = std::min(engWant, freeOil);
        int loaded = 0;
        for (auto& u : W.units) if (u.type == "SAPC" && ships.count(u.id) && ships[u.id].oil && u.occ > 0) loaded += u.occ;
        int e2res = pr.e2Reserve;
        // On land: once NAWEAP is built, reduce E2 to let HTNK get credits
        bool haveWeap = W.cntDone("NAWEAP") > 0;
        int htnkCount = W.cntU("HTNK");
        if (!W.island && haveWeap) {
            // E2 cap: once we have NAWEAP, only build E2 up to e2AttackMax
            int e2Cap = pr.e2AttackMax > 0 ? pr.e2AttackMax : pr.e2Max;
            if (e2 >= e2Cap) e2res = 9999; // stop E2 completely
            else e2res = std::max(e2res, 1050); // need >= HTNK cost so vehicles get priority
        }
        if (W.island && e2 >= 10) { e2res += 900 * std::max(0, pr.sapc - W.cntU("SAPC") - W.inQ("SAPC")); if (!W.cnt("NAYARD") && !W.inQ("NAYARD")) e2res += 1000; }
        if (W.island && !W.cnt("NAYARD") && !W.cntU("DOG") && W.can("DOG")) { if (!W.inQ("DOG")) W.make("DOG", 1); }
        int dredN = W.cntU("DRED");
        if (W.island && W.can("DRED") && dredN < 2 && e2 >= 24) e2res = std::max(e2res, 1300);
        bool engNow = eng + loaded < engWant && e2 >= pr.e2BeforeEng && (engMade < pr.engMax || (W.frame - lastEng > 1200 && e2 >= 10));
        if (engNow && (W.island || W.credits > 500)) { if (W.make("SENGINEER", 1)) { ++engMade; lastEng = W.frame; } }
        else if (W.credits > e2res && e2 < pr.e2Max) W.make("E2", 2);
        // vehicles - HTNK is primary combat unit on land maps
        int harv = W.cntU("HARV");
        int refs = W.cntDone("NAREFN");
        // On land: once NAWEAP is built, prioritize HTNK over HARV/HTK until we have at least 3 tanks
        bool wantHtnkFirst = !W.island && haveWeap && htnkCount < 3 && W.can("HTNK");
        if (!wantHtnkFirst && W.can("HARV") && refs > 0 && harv < std::min(pr.harvMax, refs * pr.harvPerRef) && W.credits > 300) W.make("HARV", 1);
        else if (!wantHtnkFirst && seenAir > 0 && W.cntU("HTK") < 3 && W.credits > 600) W.make("HTK", 1);
        else if (W.credits > pr.tankReserve) {
            if (W.can("ZEP") && W.cntU("ZEP") < pr.zepMax && W.credits > 1200) W.make("ZEP", 1);
            else if (W.can("APOC") && W.credits > 2500) W.make("APOC", 1);
            // V3 for outranging DESO/NALASR (range 18 vs DESO range 6, NALASR range 5.5)
            else if (pr.useV3 && W.can("V3") && W.cntU("V3") < std::min(4, htnkCount / 2 + 1) && W.credits > 900) W.make("V3", 1);
            // Always build HTNK before HTK in this branch
            else if (W.can("HTNK") && htnkCount < pr.htnkMax) W.make("HTNK", 1);
            else if (W.can("HTK") && (enemyInf >= enemyVeh ? W.cntU("HTK") <= 2 * htnkCount + 2 : W.cntU("HTK") < 1)) W.make("HTK", 1);
            else if (W.can("TTNK") && W.credits > 1500) W.make("TTNK", 1);
            // Fill second vehicle slot with HARV if tanks are building
            else if (W.can("HARV") && refs > 0 && harv < std::min(pr.harvMax, refs * pr.harvPerRef) && W.credits > 300) W.make("HARV", 1);
        }
        // navy
        int sapc = W.cntU("SAPC"), sub = W.cntU("SUB"), dred = W.cntU("DRED"), hyd = W.cntU("HYD");
        int sapcWant = pr.sapc ? std::min(pr.maxShips, pr.sapc + waves / 2) : 0;
        // Proactive subs: build early even before seeing enemy ships (defend against amphibious attackers)
        int subWant = std::max(pr.subMin, (seenShips > 0 || yardKnown) ? std::min(pr.subMax, 1 + std::max(1, seenShips)) : pr.subMin);
        if (sapc < sapcWant && W.credits > 200) W.make("SAPC", 1);
        // Build DRED when available, before filling sub quota (to avoid eternal sub loop blocking DRED)
        else if (W.can("DRED") && dred < pr.dredMax && W.credits > 700 && (sub >= std::min(2, pr.subMin) || dred < 1)) { if (dred >= 2 && hyd < 1) W.make("HYD", 1); else W.make("DRED", 1); }
        else if (sub < subWant && W.credits > 500) W.make("SUB", 1);
        else if (W.island && W.eb.empty() && W.frame > 13000 && sub < 2 && W.credits > 1000) W.make("SUB", 1);
        else if (W.can("DRED") && dred < pr.dredMax && W.credits > 700) { if (dred >= 2 && hyd < 1) W.make("HYD", 1); else W.make("DRED", 1); }
    }
    int engMade = 0; int lastBigThreat = -99999, lastDrop = 0, shipsAt = 0; bool yardKnown = false;
    vector<P> oils; string scoutShip;
    bool oilTaken(const P& o) {
        for (auto& b : W.blds) if (b.type == "CAOILD" && cheb(b.x, b.y, o.x, o.y) <= 1) return true;
        return false;
    }

    // ------------------------------------------------------------ fighting
    const MemB* pickBuilding(const Unit& u, int comp, bool anyComp) {
        const MemB* best = nullptr; double bs = 1e18;
        bool real = false;
        for (auto& [k, m] : W.eb) if (m.type != "CAOILD") real = true;
        for (auto& [k, m] : W.eb) {
            if (wall(m.type)) continue;
            if (m.type == "CAOILD" && (real || W.frame < 20000)) continue;
            P f = foundation(m.type);
            // Land units must not target buildings standing in water (they cannot reach them)
            bool wet = inb(m.x + f.x / 2, m.y + f.y / 2) && W.T[m.y + f.y / 2][m.x + f.x / 2] == 'w';
            if (!anyComp && (wet || W.landAt(m.x + f.x / 2, m.y + f.y / 2) != comp)) continue;
            double s = eucl(u.x, u.y, m.x + f.x / 2.0, m.y + f.y / 2.0);
            if (isConyard(m.type)) s -= 5;
            else if (m.type == "NAWEAP" || m.type == "GAWEAP" || m.type == "YAWEAP" || m.type == "NAHAND" || m.type == "GAPILE" || m.type == "YABRCK") s -= 4;
            else if (isNavalYard(m.type)) s += 12;
            else if (strengthOf(m.type) > 0) s -= 2;
            if (s < bs) { bs = s; best = &m; }
        }
        return best;
    }
    static bool isNavalYard(const string& t) { return t == "NAYARD" || t == "GAYARD" || t == "YAYARD"; }

    void sweepUnit(const Unit& u, int comp) {
        // explore unexplored land in this component, spread out by id hash
        auto& s = sweep[u.id];
        if (s.ok() && W.ex[s.y][s.x] == 0 && (u.moving || cheb(u.x, u.y, s.x, s.y) > 2) && W.frame % 960 != 0) { if (W.go(u, s.x, s.y, true, 0, 320) || u.moving) return; if (cheb(u.x, u.y, s.x, s.y) > 5) return; }
        if (s.ok() && !u.moving) skip.insert(s.y * N + s.x);
        size_t h = std::hash<string>{}(u.id);
        double bd = 1e9; P b;
        for (int y = (int)(h % 3); y < N; y += 3) for (int x = (int)((h / 3) % 3); x < N; x += 3) {
            if (W.ex[y][x] || W.nearl[y][x] != comp || skip.count(y * N + x)) continue;
            double d = eucl(u.x, u.y, x, y) + 0.5 * eucl(x, y, W.enemyStart.x, W.enemyStart.y) * (comp == enemyComp ? 1 : 0) + (double)((h ^ (x * 7919 + y * 104729)) % 24);
            if (d < bd) { bd = d; b = {x, y}; }
        }
        if (b.ok()) { s = b; W.go(u, b.x, b.y, true, 0); return; }
        // everything explored: patrol start positions
        if (W.md) { auto& p = W.md->starts[(h + W.frame / 2700) % W.md->nstarts]; W.go(u, p.x, p.y, true, 3); }
    }

    void fight(const Unit& u, int comp) {
        const Enemy* th = nullptr; double bd = 1e9;
        bool canAir = u.type == "HTK" || u.type == "FLAKT" || u.type == "APOC";
        for (auto& e : W.enemies) {
            if (!isThreat(e) && !engType(e.type)) continue;
            if (isAirType(e.type) && !canAir) continue;
            double d = eucl(u.x, u.y, e.x, e.y);
            if (e.bld) d += 1.5;
            if (d < bd) { bd = d; th = &e; }
        }
        if (th && bd < 9) {
            if (bd < 6.5) W.hit(u, th->id, 200); else W.go(u, th->x, th->y, true, 3);
            return;
        }
        if (auto* m = pickBuilding(u, comp, false)) {
            P f = foundation(m->type);
            double d = eucl(u.x, u.y, m->x + f.x / 2.0, m->y + f.y / 2.0);
            if (m->vis && d < 12) W.hit(u, m->id, 200);
            else W.go(u, m->x + f.x / 2, m->y + f.y / 2, true, 3);
            return;
        }
        int seen = 0, tot = 0;
        for (int dx = -4; dx <= 4; dx += 2) for (int dy = -4; dy <= 4; dy += 2) if (inb(W.enemyStart.x + dx, W.enemyStart.y + dy)) { ++tot; seen += W.ex[W.enemyStart.y + dy][W.enemyStart.x + dx] > 0; }
        if (comp == enemyComp && seen < tot * 0.7) W.go(u, approach.x, approach.y, true, 3);
        else sweepUnit(u, comp);
    }

    void army() {
        // home threats
        threatHome = 0; double tb = 1e9; threatPos = {};
        for (auto& e : W.enemies) {
            if (isNavalType(e.type)) continue;
            // Amphibious threats in water near our buildings count as home threats too
            bool amphNear = (e.type == "GHOST" || e.type == "TANY" || e.type == "ROBO");
            int d = 999;
            for (auto& b : W.blds) if (b.type != "CAOILD") d = std::min(d, cheb(e.x, e.y, b.x + 1, b.y + 1));
            if (amphNear) d = std::min(d, 8); // treat as near always if amphibious attacker visible
            if (d > 13 || (!amphNear && W.landAt(e.x, e.y) != homeComp)) continue;
            threatHome += std::max(0.5, strengthOf(e.type));
            if (d < tb) { tb = d; threatPos = {e.x, e.y}; }
        }
        enemyKnown = 0;
        for (auto& [k, m] : W.eu) if (!isNavalType(m.type) && !isAirType(m.type)) enemyKnown += strengthOf(m.type);
        enemyInf = enemyVeh = 0;
        for (auto& [k, m] : W.eu) { double q = strengthOf(m.type); if (q <= 0 || isHarv(m.type) || isNavalType(m.type) || isAirType(m.type)) continue; if (infType(m.type)) enemyInf += q; else enemyVeh += q; }
        for (auto& [k, m] : W.eb) enemyKnown += 0.6 * strengthOf(m.type);
        vector<const Unit*> home, front, away;
        double homeS = 0, frontS = 0; double fx = 0, fy = 0;
        std::unordered_set<string> alive;
        for (auto& u : W.units) {
            alive.insert(u.id);
            if (!combatLand(u)) continue;
            int c = W.landAt(u.x, u.y);
            if (c != homeComp) { away.push_back(&u); continue; }
            double s = strengthOf(u.type) * (0.4 + 0.6 * u.hp / 100.0);
            if (attackers.count(u.id)) { front.push_back(&u); frontS += s; fx += u.x; fy += u.y; }
            else { home.push_back(&u); homeS += s; }
        }
        for (auto it = attackers.begin(); it != attackers.end();) if (!alive.count(*it)) it = attackers.erase(it); else ++it;
        for (auto* u : away) { int c = W.landAt(u->x, u->y); if (oilComp && c == oilComp && guardOil(*u)) continue; fight(*u, c); }

        if (!W.island) {
            // ---- land war state machine
            if (threatHome > 12) lastBigThreat = W.frame;
            double lo = pr.minNeed * (1 + 0.2 * std::min(waves, 3));
            if (threatHome == 0 && W.frame - lastBigThreat < 1200) lo = std::min(lo, (double)pr.counterNeed);
            lo = std::min(lo, (double)pr.maxNeed);
            double nd = std::clamp(enemyKnown * pr.ratio, lo, (double)pr.maxNeed);
            if (!attacking && homeS >= nd && W.frame - retreatAt > 450 && threatHome < homeS * 0.5) {
                attacking = true; ++waves; lastAttackStart = W.frame;
                staging.clear(); stageNeed = (int)(home.size() * 0.75); stageSince = W.frame;
                for (auto* u : home) { attackers.insert(u->id); staging.insert(u->id); }
                W.log("attack wave " + std::to_string(waves) + " strength " + std::to_string((int)homeS) + " known " + std::to_string((int)enemyKnown));
            } else if (attacking) {
                if (!front.empty()) {
                    fx /= front.size(); fy /= front.size();
                    double es = 0, ls = 0;
                    for (auto& e : W.enemies) if (isThreat(e) && eucl(e.x, e.y, fx, fy) < 15) es += strengthOf(e.type);
                    for (auto* u : front) if (eucl(u->x, u->y, fx, fy) < 15) ls += strengthOf(u->type) * (0.4 + 0.6 * u->hp / 100.0);
                    if (es > 8 && ls < es * pr.retreat) { attacking = false; retreatAt = W.frame; attackers.clear(); W.log("retreat " + std::to_string((int)ls) + " vs " + std::to_string((int)es)); }
                } else { attacking = false; retreatAt = W.frame; }
                int near = 0;
                for (auto* u : home) if (cheb(u->x, u->y, rally.x, rally.y) < 9) ++near;
                if (attacking && near >= pr.batch && threatHome < 3) {
                    if (staging.empty()) { stageNeed = (int)(near * 0.75); stageSince = W.frame; }
                    for (auto* u : home) if (cheb(u->x, u->y, rally.x, rally.y) < 9) { attackers.insert(u->id); if (enemyKnown > 6) staging.insert(u->id); }
                }
                int at = 0, tot = 0;
                for (auto* u : front) if (staging.count(u->id)) { ++tot; if (cheb(u->x, u->y, stage.x, stage.y) <= 8) ++at; }
                if (tot && (at >= std::min(stageNeed, (int)(tot * 0.8)) || W.frame - stageSince > 4200)) {
                    W.log("assault " + std::to_string(at) + "/" + std::to_string(tot) + " known " + std::to_string((int)enemyKnown));
                    for (auto it = staging.begin(); it != staging.end();) { const Unit* q = nullptr; for (auto* u : front) if (u->id == *it) q = u; if (!q || cheb(q->x, q->y, stage.x, stage.y) <= 12 || W.frame - stageSince > 4200) it = staging.erase(it); else ++it; }
                    stageNeed = pr.batch; stageSince = W.frame;
                } else if (!tot) staging.clear();
            }
            if (!attacking) staging.clear();
            for (auto* u : front) {
                if (threatHome > 8 && threatHome > homeS && eucl(u->x, u->y, threatPos.x, threatPos.y) < 25) { W.go(*u, threatPos.x, threatPos.y, true, 4); continue; }
                if (staging.count(u->id)) {
                    const Enemy* th = nullptr; double bd = 8;
                    for (auto& e : W.enemies) if (isThreat(e) && !isAirType(e.type)) { double d = eucl(u->x, u->y, e.x, e.y); if (d < bd) { bd = d; th = &e; } }
                    if (th) { if (bd < 6.5) W.hit(*u, th->id, 200); else W.go(*u, th->x, th->y, true, 3); }
                    else if (cheb(u->x, u->y, stage.x, stage.y) > 4) W.go(*u, stage.x, stage.y, true, 2);
                    continue;
                }
                fight(*u, homeComp);
            }
        }
        for (auto* u : home) {
            if (W.used.count(u->id)) continue;
            if (threatHome > 0) {
                // engage nearest intruder - prioritize amphibious threats (GHOST/TANY/ROBO in water near shore)
                const Enemy* t = nullptr; double bd = 26;
                for (auto& e : W.enemies) {
                    bool amphInWater = (e.type == "GHOST" || e.type == "TANY" || e.type == "ROBO" || e.type == "LCRF") && inb(e.x, e.y) && W.T[e.y][e.x] == 'w';
                    if (!amphInWater && (isNavalType(e.type) || isAirType(e.type) || W.landAt(e.x, e.y) != homeComp)) continue;
                    double d = eucl(u->x, u->y, e.x, e.y) - (amphInWater ? 8 : 0); // prioritize swimming threats
                    if (d < bd) { bd = d; t = &e; }
                }
                if (t) { if (bd < 6.5) W.hit(*u, t->id, 200); else W.go(*u, t->x, t->y, true, 3); continue; }
            }
            if (boarding.count(u->id)) continue;
            P r = W.island ? gather : rally;
            if (cheb(u->x, u->y, r.x, r.y) > 5) W.go(*u, r.x, r.y, false, 2, 300);
        }
    }

    // ------------------------------------------------------------ engineers
    void engineers() {
        for (auto& u : W.units) {
            if (u.type != "SENGINEER") continue;
            int c = W.landAt(u.x, u.y);
            const P* best = nullptr; double bd = 1e9;
            for (auto& o : oils) {
                if (oilTaken(o) || W.landAt(o.x, o.y) != c) continue;
                bool claimed = false;
                for (auto& [k, v] : claims) if (k != u.id && v.x == o.x && v.y == o.y) claimed = true;
                double d = eucl(u.x, u.y, o.x, o.y) + (claimed ? 40 : 0);
                if (d < bd) { bd = d; best = &o; }
            }
            if (!best) { claims.erase(u.id); continue; }
            claims[u.id] = *best;
            string tgt;
            for (auto* v : {&W.neutrals, &W.enemies}) for (auto& n : *v) if (n.type == "CAOILD" && cheb(n.x, n.y, best->x, best->y) <= 1) tgt = n.id;
            auto a = W.capt.find(u.id);
            if (!tgt.empty() && a != W.capt.end() && a->second.count(tgt)) {
                int& f = engTarget[u.id];
                if (f == 0 || W.frame - f > 400 || (!u.moving && W.frame - f > 120)) if (W.push(u.id, a->second[tgt])) f = W.frame;
            } else W.go(u, best->x + 1, best->y + 2, false, 2);
        }
        for (auto it = claims.begin(); it != claims.end();) { bool ok = false; for (auto& u : W.units) if (u.id == it->first) ok = true; if (!ok) it = claims.erase(it); else ++it; }
    }
    std::unordered_map<string, P> claims;

    // ------------------------------------------------------------ transports
    P landingSite() {
        // land cell close to (but not inside) the nearest known enemy building, away from defences
        P e = W.enemyStart; int comp = enemyComp; double fb = 1e18;
        for (auto& [k, m] : W.eb) {
            if (m.type == "CAOILD" || isNavalYard(m.type)) continue;
            int c = W.landAt(m.x + 1, m.y + 1);
            if (!c || c == homeComp) continue;
            double d = eucl(m.x, m.y, pickup.x, pickup.y) + (c == enemyComp ? 0 : 60);
            if (d < fb) { fb = d; e = {m.x + 1, m.y + 1}; comp = c; }
        }
        double bs = 1e18; P best;
        for (int dx = -16; dx <= 16; ++dx) for (int dy = -16; dy <= 16; ++dy) {
            int x = e.x + dx, y = e.y + dy;
            if (!inb(x, y) || W.landc[y][x] != comp || comp == 0 || W.occupied(x, y)) continue;
            double d = eucl(x, y, e.x, e.y);
            if (d < pr.dropMin || d > 16) continue;
            double s = d * 1.0;
            if (!dHomeH.empty() && dHomeH[y * N + x] != INT_MAX) s += dHomeH[y * N + x] * 0.35; else continue;
            for (auto& [k, m] : W.eb) if (strengthOf(m.type) > 0) { double q = eucl(x, y, m.x, m.y); if (q < 9) s += (9 - q) * 3; }
            if (s < bs) { bs = s; best = {x, y}; }
        }
        return best.ok() ? best : W.snap(e.x + 6, e.y + 6, 'l', comp);
    }
    P oilSite(int& engs) {
        // densest group of free oil derricks off the home island
        P best; int bn = 0; double bd = 1e9;
        for (auto& o : oils) {
            int c = W.landAt(o.x, o.y);
            if (oilTaken(o) || c == homeComp || c == enemyComp) continue;
            int n = 0; for (auto& q : oils) if (!oilTaken(q) && W.landAt(q.x, q.y) == c) ++n;
            double d = eucl(o.x, o.y, W.start.x, W.start.y);
            if (n > bn || (n == bn && d < bd)) { bn = n; bd = d; best = o; }
        }
        engs = bn;
        if (best.ok()) best = W.snap(best.x + 1, best.y + 3, 'l', W.landAt(best.x, best.y));
        return best;
    }
    void transports() {
        vector<Unit*> sh;
        std::unordered_set<string> alive;
        for (auto& u : W.units) if (u.type == "SAPC") { sh.push_back(&u); alive.insert(u.id); if (!ships.count(u.id)) { Ship ns; ns.since = W.frame; ships[u.id] = ns; } }
        for (auto it = ships.begin(); it != ships.end();) if (!alive.count(it->first)) it = ships.erase(it); else ++it;
        std::unordered_set<string> ualive; for (auto& u : W.units) ualive.insert(u.id);
        for (auto it = boarding.begin(); it != boarding.end();) if (!ualive.count(it->first) || !alive.count(it->second.first) || ships[it->second.first].st != TS::Load || W.frame - it->second.second > 500 || idleBoarder(it->first, it->second.second)) it = boarding.erase(it); else ++it;
        if (!scoutShip.empty() && !alive.count(scoutShip)) scoutShip.clear();
        if (sh.empty()) return;
        if (dHomeH.empty()) dHomeH = W.bfs({pickup}, 'h');
        // oil run: one ship is dedicated while engineers are waiting at home
        int homeEng = 0;
        for (auto& u : W.units) if (u.type == "SENGINEER" && W.landAt(u.x, u.y) == homeComp && !homeOilFree()) ++homeEng;
        bool oilShip = false;
        for (auto& [k, s] : ships) if (s.oil) oilShip = true;
        int en = 0; P os = oilSite(en);
        if (!oilShip && homeEng > 0 && os.ok()) for (auto* u : sh) if (ships[u->id].st == TS::Load && u->occ <= 0) { ships[u->id].oil = true; ships[u->id].since = W.frame; break; }
        if (pr.oilGuard > 0 && oilComp) {
            int g = 0;
            for (auto& u : W.units) if (combatLand(u) && W.landAt(u.x, u.y) == oilComp) ++g;
            for (auto* u : sh) { auto& s = ships[u->id]; if ((s.st == TS::Go || s.st == TS::Unload) && s.land.ok() && W.landAt(s.land.x, s.land.y) == oilComp) g += std::max(0, u->occ - (s.oil ? pr.engLoad : 0)); }
            P gs = guardSite();
            for (auto* u : sh) {
                auto& s = ships[u->id];
                if (g >= pr.oilGuard || !gs.ok()) break;
                if (s.st != TS::Load || s.oil || u->occ < pr.minLoad) continue;
                s.land = gs; s.st = TS::Go; s.since = W.frame; g += u->occ;
                W.log("oil guard " + std::to_string(u->occ));
            }
        }
        int waiting = 0, ready = 0; 
        for (auto* u : sh) {
            auto& s = ships[u->id];
            if (s.st != TS::Load || s.oil) continue;
            ++waiting;
            if (u->occ >= pr.minLoad) ++ready;
        }
        int e2home = 0;
        for (auto& u : W.units) if (combatLand(u) && W.landAt(u.x, u.y) == homeComp) ++e2home;
        int total = 0;
        for (auto* u : sh) if (!ships[u->id].oil && u->id != scoutShip) ++total;
        int target = waves == 0 ? pr.firstShips : std::min(2 + waves, pr.maxShips);
        int needShips = waves == 0 ? pr.firstShips : std::max(pr.minGroup, std::min(target, total));
        bool late = waves == 0 ? W.frame > pr.firstDeadline : W.frame - lastDrop > pr.dropWait;
        bool mopUp = waves > 0 && !W.eb.empty() && W.eb.size() <= 4 && enemyKnown < 6;
        bool launch = ready >= needShips || (late && ready >= 2) || (mopUp && ready >= 1) || (W.frame - lastDrop > 9000 && ready >= 1);
        if (waves > 0 && W.eb.empty() && startSeen() && W.frame - lastDrop < 6000) launch = false;
        if (threatHome > 6 && threatHome > e2home) launch = false;
        if (launch) { ++waves; lastDrop = W.frame; W.log("drop wave " + std::to_string(waves) + " ships " + std::to_string(ready) + " known " + std::to_string((int)enemyKnown)); }
        for (auto* u : sh) {
            auto& s = ships[u->id];
            auto set = [&](TS t) { s.st = t; s.since = W.frame; };
            if (u->x != s.px || u->y != s.py) { s.px = u->x; s.py = u->y; s.pf = W.frame; }
            if ((s.st == TS::Go || s.st == TS::Back) && W.frame - s.pf > 96 && W.frame % 64 == 0) {
                for (auto& o : W.units) if (o.id != u->id && !o.moving && cheb(o.x, o.y, u->x, u->y) <= 2 && !isTransport(o.type)) W.scatter(o);
            }
            switch (s.st) {
            case TS::Load: {
                if (scoutShip != u->id && cheb(u->x, u->y, pickup.x, pickup.y) > 4) { W.go(*u, pickup.x, pickup.y, false, 2, 200); break; }
                if (s.oil) {
                    bool more = false;
                    for (auto& e : W.units) if (e.type == "SENGINEER" && W.landAt(e.x, e.y) == homeComp) more = true;
                    bool full = u->occ >= std::min(en, pr.engLoad) || (u->occ > 0 && !more && W.frame - s.since > 900);
                    if (u->occ > 0 && full && W.frame > 3600 && u->occ < 10 && e2home > 0 && W.frame - s.since < 1500) { fill(*u, false); break; }
                    if (u->occ > 0 && full) { s.land = os; if (os.ok()) set(TS::Go); else s.oil = false; break; }
                    if (u->occ <= 0 && !more && W.frame - s.since > 600) s.oil = false;
                    fill(*u, true);
                    break;
                }
                if (launch && u->occ >= pr.minLoad) { P ls = landingSite(); if (ls.ok()) { s.land = ls; set(TS::Go); } break; }
                if (W.eb.empty() && waves > 0 && W.frame > 9000 && u->occ <= 0 && scoutShip.empty()) scoutShip = u->id;
                if (scoutShip == u->id && !W.eb.empty()) scoutShip.clear();
                if (scoutShip == u->id && u->occ <= 0) {
                    double bd = 1e9; P g;
                    for (int y = 1; y < N; y += 3) for (int x = 1; x < N; x += 3) if (!W.ex[y][x] && (W.T[y][x] == 'w' || W.T[y][x] == 'b')) { double d = eucl(x, y, u->x, u->y) + eucl(x, y, W.enemyStart.x, W.enemyStart.y); if (d < bd) { bd = d; g = {x, y}; } }
                    if (g.ok()) { W.go(*u, g.x, g.y, false, 3, 100); break; }
                }
                if (u->occ < u->cap) fill(*u, false);
                break;
            }
            case TS::Go: {
                if (u->occ == 0 || !s.land.ok()) { set(TS::Back); break; }
                bool near = cheb(u->x, u->y, s.land.x, s.land.y) <= 2;
                bool onLand = inb(u->x, u->y) && W.landc[u->y][u->x] == W.landAt(s.land.x, s.land.y);
                bool hurt = u->hp < 55 && onLand;
                if (near || hurt || (onLand && !u->moving && W.frame - s.since > 600)) { set(TS::Unload); if (W.unl.count(u->id)) W.push(u->id, W.unl[u->id]); break; }
                W.go(*u, s.land.x, s.land.y, false, 1, 100);
                break;
            }
            case TS::Unload: {
                if (u->occ == 0) { s.oil = false; set(TS::Back); break; }
                if ((W.frame - s.since) % 96 == 0 && W.unl.count(u->id)) W.push(u->id, W.unl[u->id]);
                if (W.frame - s.since > 500) { // cannot unload here: shift the landing cell
                    P p = W.snap(s.land.x + (int)(W.frame / 16 % 7) - 3, s.land.y + (int)(W.frame / 48 % 7) - 3, 'l', W.landAt(s.land.x, s.land.y));
                    if (p.ok()) s.land = p;
                    set(TS::Go); W.last.erase(u->id);
                }
                break;
            }
            case TS::Back: {
                if (cheb(u->x, u->y, pickup.x, pickup.y) <= 4) { set(TS::Load); break; }
                W.go(*u, pickup.x, pickup.y, false, 2, 100);
                break;
            }
            }
        }
    }
    bool startSeen() {
        int seen = 0, tot = 0;
        for (int dx = -4; dx <= 4; dx += 2) for (int dy = -4; dy <= 4; dy += 2) if (inb(W.enemyStart.x + dx, W.enemyStart.y + dy)) { ++tot; seen += W.ex[W.enemyStart.y + dy][W.enemyStart.x + dx] > 0; }
        return seen >= tot * 0.7;
    }
    bool homeOilFree() { for (auto& o : oils) if (!oilTaken(o) && W.landAt(o.x, o.y) == homeComp) return true; return false; }
    bool idleBoarder(const string& id, int since) {
        if (W.frame - since < 80) return false;
        for (auto& u : W.units) if (u.id == id) return !u.moving && u.mission != "Enter";
        return true;
    }
    void fill(const Unit& ship, bool eng) {
        if (ship.moving) return;
        int pend = 0;
        for (auto& [k, b] : boarding) if (b.first == ship.id) ++pend;
        int room = ship.cap - ship.occ - pend;
        if (room <= 0) return;
        vector<std::pair<int, const Unit*>> c;
        for (auto& u : W.units) {
            if (boarding.count(u.id) || W.used.count(u.id) || W.landAt(u.x, u.y) != homeComp) continue;
            bool ok = eng ? u.type == "SENGINEER" : (u.cat == "infantry" && combatLand(u) && threatHome < 3);
            if (!ok) continue;
            int d = cheb(u.x, u.y, ship.x, ship.y);
            if (d < 22) c.push_back({d, &u});
        }
        std::sort(c.begin(), c.end(), [](auto& a, auto& b) { return a.first < b.first; });
        for (auto& [d, u] : c) {
            if (room-- <= 0) break;
            if (W.push(u->id, W.rq("board", u->id) + ":" + ship.id)) boarding[u->id] = {ship.id, W.frame};
        }
    }

    // ------------------------------------------------------------ navy and air
    void navy() {
        vector<const Unit*> subs, dreds, zeps;
        for (auto& u : W.units) { if (u.type == "SUB" || u.type == "HYD" || u.type == "SQD") subs.push_back(&u); else if (u.type == "DRED") dreds.push_back(&u); else if (u.type == "ZEP") zeps.push_back(&u); }
        P yard = W.base();
        if (auto* y = W.bld("NAYARD")) yard = {y->x + 1, y->y + 1};
        for (auto* u : subs) {
            const Enemy* t = nullptr; double bd = 1e9;
            for (auto& e : W.enemies) if (isNavalType(e.type) || isTransport(e.type) || isNavalYard(e.type)) {
                if (isTransport(e.type) && T(e) != 'w') continue;
                double d = eucl(u->x, u->y, e.x, e.y) + (isNavalYard(e.type) ? 25 : 0); if (d < bd) { bd = d; t = &e; } }
            if (t && bd < 40) { W.hit(*u, t->id, 200); continue; }
            const MemB* y = nullptr; double yd = 1e9;
            // SUBs also target any water-reachable enemy building (not just yards)
            for (auto& [k, m] : W.eb) if (m.type != "CAOILD" && (isNavalYard(m.type) || waterNear(m.x, m.y))) { double d = eucl(u->x, u->y, m.x, m.y); if (d < yd) { yd = d; y = &m; } }
            if (y && (seenShips <= (int)subs.size() || W.frame > 30000)) { if (y->vis) W.hit(*u, y->id, 200); else W.go(*u, y->x + 1, y->y + 1, true, 5); continue; }
            if (!y && W.eb.empty() && W.frame > 13000) {
                double bs = 1e9; P g; size_t h = std::hash<string>{}(u->id);
                for (int q = (int)(h % 3); q < N; q += 3) for (int x = (int)(h / 3 % 3); x < N; x += 3) if (!W.ex[q][x] && W.waterc[q][x] == mainWater()) { double d = eucl(x, q, u->x, u->y) + 1.5 * eucl(x, q, W.enemyStart.x, W.enemyStart.y); if (d < bs) { bs = d; g = {x, q}; } }
                if (g.ok()) { W.go(*u, g.x, g.y, true, 3); continue; }
            }
            if (!dreds.empty()) { W.go(*u, dreds[0]->x, dreds[0]->y, true, 5); continue; }
            P m = W.snap((yard.x * 2 + W.enemyStart.x) / 3, (yard.y * 2 + W.enemyStart.y) / 3, 'w', mainWater(), 25);
            if (m.ok()) W.go(*u, m.x, m.y, true, 4);
        }
        for (auto* u : dreds) {
            const MemB* m = nullptr; double bd = 1e9;
            for (auto& [k, b] : W.eb) if (b.type != "CAOILD" && waterNear(b.x, b.y)) { double d = eucl(u->x, u->y, b.x, b.y) - (isConyard(b.type) ? 4 : 0) - (strengthOf(b.type) > 0 ? 3 : 0); if (d < bd) { bd = d; m = &b; } }
            if (!m && !W.eb.empty()) {
                // DRED can't see target directly; move toward enemy start to get in range
                P p = W.snap(W.enemyStart.x, W.enemyStart.y, 'w', mainWater(), 30);
                if (p.ok()) W.go(*u, p.x, p.y, true, 5); continue;
            }
            if (!m && startSeen()) { P p = W.snap(W.enemyStart.x, W.enemyStart.y, 'w', mainWater(), 30); if (p.ok()) W.go(*u, p.x, p.y, true, 5); continue; }
            if (dreds.size() < (size_t)pr.dredGroup && W.frame < 16000) { P p = W.snap(yard.x, yard.y, 'w', mainWater(), 12); if (p.ok()) W.go(*u, p.x, p.y, false, 4); continue; }
            if (m && m->vis && eucl(u->x, u->y, m->x, m->y) < 25) { W.hit(*u, m->id, 300); continue; }
            // If target not visible, move to nearest water cell ~18 cells from target
            if (m && !m->vis) {
                // Find water cell nearer to us that is within DRED range of target
                double bs = 1e9; P best;
                for (int dx = -15; dx <= 15; ++dx) for (int dy = -15; dy <= 15; ++dy) {
                    int x = m->x + dx, y = m->y + dy; double d = std::sqrt(dx * dx + dy * dy);
                    if (d > 15 || d < 10 || !inb(x, y) || W.waterc[y][x] != mainWater()) continue;
                    double s = eucl(u->x, u->y, x, y); if (s < bs) { bs = s; best = {x, y}; }
                }
                if (!best.ok()) best = W.snap(m->x, m->y, 'w', mainWater(), 20);
                if (best.ok()) { W.go(*u, best.x, best.y, true, 5); continue; }
            }
            P goal = m ? P{m->x, m->y} : W.enemyStart;
            // firing position: water cell about 19 cells from the goal nearest to the ship
            double bs = 1e9; P best;
            for (int dx = -21; dx <= 21; ++dx) for (int dy = -21; dy <= 21; ++dy) {
                int x = goal.x + dx, y = goal.y + dy; double d = std::sqrt(dx * dx + dy * dy);
                if (d > 21 || d < 14 || !inb(x, y) || W.waterc[y][x] != mainWater()) continue;
                double s = eucl(u->x, u->y, x, y); if (s < bs) { bs = s; best = {x, y}; }
            }
            if (!best.ok() && m) best = W.snap(m->x, m->y, 'w', mainWater(), 20);
            if (best.ok()) W.go(*u, best.x, best.y, m ? !m->vis : false, 5);
        }
        for (auto* u : zeps) {
            const MemB* m = nullptr; double bd = 1e9;
            for (auto& [k, b] : W.eb) if (!wall(b.type)) { double d = eucl(u->x, u->y, b.x, b.y) - (isConyard(b.type) ? 6 : 0) + (isAABld(b.type) ? 6 : 0); if (d < bd) { bd = d; m = &b; } }
            if (m && m->vis) W.hit(*u, m->id, 300);
            else W.go(*u, m ? m->x : W.enemyStart.x, m ? m->y : W.enemyStart.y, false, 3);
        }
    }
    bool waterNear(int x, int y) {
        for (int dx = -20; dx <= 20; dx += 2) for (int dy = -20; dy <= 20; dy += 2) if (dx * dx + dy * dy <= 420 && dx * dx + dy * dy >= 196 && inb(x + dx, y + dy) && W.waterc[y + dy][x + dx] == mainWater()) return true;
        return false;
    }
    static char T(const Enemy& e) { return inb(e.x, e.y) ? W.T[e.y][e.x] : 'x'; }

    void misc(const Value& v) {
        for (auto& u : W.units) if (isMcv(u.type) && W.dep.count(u.id)) W.push(u.id, W.dep[u.id]);
        for (auto& u : W.units) if (isMcv(u.type) && !W.dep.count(u.id) && !W.bld("NACNST")) { P p = W.snap(u.x + (W.frame / 160 % 5) - 2, u.y + (W.frame / 320 % 5) - 2, 'l', homeComp); if (p.ok()) W.go(u, p.x, p.y, false, 0, 96); }
        // idle harvesters
        for (auto& u : W.units) {
            if (!isHarv(u.type) || u.moving || u.mission == "Harvest" || u.mission == "Unload" || u.mission == "Enter") continue;
            auto& l = W.last[u.id];
            if (l.k == "harv" && W.frame - l.f < 300) continue;
            for (auto& a : v["actions"].array()) if (a["kind"].string() == "harvest" && a["unit"].string() == u.id) { if (W.push(u.id, string(a["id"].string()))) l = {"harv", 0, 0, W.frame, ""}; break; }
        }
        if (W.supers.count("SpyPlaneSpecial") && W.frame - lastSwf > 160) {
            P t = W.enemyStart;
            if (!W.eb.empty()) { t.x += (W.frame / 16 * 7) % 25 - 12; t.y += (W.frame / 16 * 11) % 25 - 12; }
            if (W.eb.empty() && waves > 0) { double bd = 1e9; P g; for (int y = 2; y < N; y += 5) for (int x = 2; x < N; x += 5) if (!W.ex[y][x] && W.T[y][x] != 'x') { double d = eucl(x, y, W.enemyStart.x, W.enemyStart.y); if (d < bd) { bd = d; g = {x, y}; } } if (g.ok()) t = g; }
            t.x = std::clamp(t.x, 5, N - 5); t.y = std::clamp(t.y, 5, N - 5);
            if (inb(t.x, t.y) && W.T[t.y][t.x] != 'x') { W.orders.push_back(ra_arena::request::superweapon(W.tick, "SpyPlaneSpecial", t.x, t.y)); lastSwf = W.frame; }
        }
        std::set<string> ns, na;
        for (auto& [k, m] : W.eu) { if (isNavalType(m.type)) ns.insert(k); if (isAirType(m.type)) na.insert(k); }
        for (auto& [k, m] : W.eb) if (m.type == "GAAIRC" || m.type == "AMRADR") na.insert(k);
        yardKnown = false; for (auto& [k, m] : W.eb) if (isNavalYard(m.type)) yardKnown = true;
        if (W.frame - shipsAt > 1600) { shipsAt = W.frame; seenShips = (int)ns.size(); } else seenShips = std::max((int)ns.size(), seenShips); seenAir = std::max(seenAir, (int)na.size());
    }

    vector<string> step(const Value& v) {
        W.parse(v);
        if (oils.empty() && W.md && W.md->noil) { for (int i = 0; i < W.md->noil; ++i) oils.push_back({W.md->oil[i].x, W.md->oil[i].y}); }
        if (pr.plan.empty()) pr = paramsFor(W.mode);
        if (W.tick % 8 == 0 || !rally.ok()) refresh();
        misc(v);
        buildings();
        scoutYard();
        transports();
        engineers();
        army();
        navy();
        production();
        if (W.tick % 60 == 0) {
            string b; for (auto& x : W.blds) b += x.type.substr(2, 3) + " ";
            W.log("f" + std::to_string(W.frame) + " $" + std::to_string(W.credits) + " E2 " + std::to_string(W.cntU("E2")) + " HTNK " + std::to_string(W.cntU("HTNK")) + " SAPC " + std::to_string(W.cntU("SAPC")) + " eb " + std::to_string(W.eb.size()) + " known " + std::to_string((int)enemyKnown) + " th " + std::to_string((int)threatHome) + " | " + b);
        }
        return W.orders;
    }
};
Brain B;
}  // namespace

int main() {
    ra_arena::Options o{"redtide", "1.0.0"};
    o.cache = &W.cache;
    return loop::run([](const Value& v) -> vector<string> {
        try { return B.step(v); } catch (...) { return W.orders; }
    }, []() -> const vector<string>& { return W.logs; }, o);
}
