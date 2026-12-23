// core.hpp - world model, order book, static map analysis
#pragma once
#include "ra_arena_bot.hpp"
#include "maps.hpp"
#include <algorithm>
#include <array>
#include <climits>
#include <cmath>
#include <cstring>
#include <deque>
#include <map>
#include <set>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>
using ra_arena::Value;
using std::string;
using std::vector;

inline int cheb(int ax, int ay, int bx, int by) { return std::max(std::abs(ax - bx), std::abs(ay - by)); }
inline double eucl(double ax, double ay, double bx, double by) { return std::sqrt((ax - bx) * (ax - bx) + (ay - by) * (ay - by)); }
inline bool sw(const string& s, const char* p) { return s.rfind(p, 0) == 0; }

struct P { int x = -1, y = -1; bool ok() const { return x >= 0; } };
struct Unit {
    string id, type, cat, mission, target;
    int x = 0, y = 0, hp = 100, cargo = -1, occ = -1, cap = -1, ammo = -1;
    bool canMarch = false, moving = false, deployed = false, uc = false, inRange = false, canFire = false;
};
struct Enemy { string id, type, cat, owner; int x = 0, y = 0, hp = 100; bool bld = false; };
struct MemB { string type; int x, y, hp, last; string id; bool vis; };
struct MemU { string type; int x, y, last; };
struct Prod { string type, state; int progress = 0, total = 0; };
struct PlaceC { string id, type, cat; int x, y; };

inline bool isBuildingType(const string& t, const string& cat) {
    if (cat == "building" || cat == "defense") return true;
    if (t == "AMRADR" || t == "ATESLA" || t == "GTGCAN" || t == "TESLA") return true;
    return sw(t, "GA") || sw(t, "NA") || sw(t, "YA") || sw(t, "CA");
}
inline bool isConyard(const string& t) { return t == "NACNST" || t == "GACNST" || t == "YACNST"; }
inline bool isMcv(const string& t) { return t == "SMCV" || t == "AMCV" || t == "PCV"; }
inline bool isHarv(const string& t) { return t == "HARV" || t == "CMIN" || t == "SMIN"; }
inline bool isAirType(const string& t) { return t == "ZEP" || t == "BEAG" || t == "ORCA" || t == "SHAD" || t == "SCHP" || t == "DISK" || t == "JUMPJET" || t == "HORNET"; }
inline bool isNavalType(const string& t) { return t == "SUB" || t == "DRED" || t == "HYD" || t == "SQD" || t == "DEST" || t == "AEGIS" || t == "CARRIER" || t == "DLPH" || t == "BSUB"; }
inline bool isTransport(const string& t) { return t == "SAPC" || t == "LCRF" || t == "YHVR"; }
inline bool isAABld(const string& t) { return t == "NAFLAK" || t == "NASAM" || t == "YAGGUN"; }

// Rough combat strength measured in "conscript equivalents" (sqrt(hp*dps) versus flak armor).
inline double strengthOf(const string& t) {
    static const std::unordered_map<string, double> m = {
        {"E2", 1.0}, {"E1", 1.05}, {"GGI", 1.0}, {"INIT", 1.35}, {"DOG", 0.8}, {"ADOG", 0.8}, {"SHK", 1.4}, {"FLAKT", 1.3},
        {"BRUTE", 2.3}, {"DESO", 3.0}, {"SNIPE", 1.5}, {"VIRUS", 2.0}, {"YURI", 3.0}, {"YURIPR", 5.0}, {"TERROR", 1.5}, {"IVAN", 1.0},
        {"GHOST", 5.0}, {"TANY", 7.0}, {"BORIS", 5.0}, {"CLEG", 2.5}, {"JUMPJET", 2.0},
        {"HTNK", 2.8}, {"MTNK", 2.1}, {"LTNK", 2.1}, {"TTNK", 5.0}, {"HTK", 3.3}, {"FV", 2.3}, {"DRON", 1.5}, {"APOC", 6.0},
        {"V3", 2.5}, {"TNKD", 1.5}, {"YTNK", 4.5}, {"MGTK", 5.0}, {"SREF", 5.0}, {"BFRT", 6.0}, {"ROBO", 1.8}, {"MIND", 5.0},
        {"TELE", 1.0}, {"CAOS", 3.0}, {"DTRUCK", 3.0}, {"HARV", 2.0}, {"SMIN", 2.0}, {"CMIN", 0.0},
        {"NALASR", 4.0}, {"GAPILL", 4.0}, {"TESLA", 6.5}, {"ATESLA", 6.5}, {"YAGGUN", 7.0}, {"NATBNK", 4.0}, {"NABNKR", 6.0}, {"YAPSYT", 6.0}, {"GTGCAN", 6.0},
        {"SHAD", 2.0}, {"SCHP", 3.0}, {"BEAG", 2.0}, {"ORCA", 2.0}, {"ZEP", 6.0}, {"DISK", 5.0}};
    auto it = m.find(t);
    return it == m.end() ? 0.0 : it->second;
}
inline double navalStrength(const string& t) {
    if (t == "SUB") return 1.0;
    if (t == "BSUB") return 2.2;
    if (t == "DEST") return 0.9;
    if (t == "SQD") return 0.8;
    if (t == "DLPH") return 0.4;
    if (t == "HYD") return 0.3;
    if (t == "AEGIS") return 0.1;
    if (t == "DRED") return 0.4;
    if (t == "CARRIER") return 0.7;
    return 0;
}
inline int costOf(const string& t) {
    static const std::unordered_map<string, int> m = {
        {"NAPOWR", 600}, {"NAREFN", 2000}, {"NAHAND", 500}, {"NAWEAP", 2000}, {"NARADR", 1000}, {"NATECH", 2000}, {"NAYARD", 1000}, {"NADEPT", 800},
        {"NAFLAK", 1000}, {"NALASR", 500}, {"TESLA", 1500}, {"NANRCT", 1000}, {"NAINDP", 2500}, {"NAIRON", 2500}, {"NAMISL", 5000}, {"NACLON", 2500},
        {"E2", 100}, {"DOG", 200}, {"SENGINEER", 500}, {"FLAKT", 300}, {"SHK", 500}, {"HTNK", 900}, {"TTNK", 1200}, {"HTK", 500}, {"HARV", 1400},
        {"APOC", 1750}, {"V3", 800}, {"ZEP", 2000}, {"DRON", 500}, {"SUB", 1000}, {"HYD", 600}, {"DRED", 2000}, {"SAPC", 900}, {"SQD", 1000}, {"SMCV", 3000}};
    auto it = m.find(t);
    return it == m.end() ? 1000 : it->second;
}
inline int powerOf(const string& t) {
    static const std::unordered_map<string, int> m = {
        {"NAPOWR", 150}, {"NAREFN", -50}, {"NAHAND", -10}, {"NAWEAP", -25}, {"NARADR", -50}, {"NATECH", -100}, {"NAYARD", -20}, {"NADEPT", -20},
        {"NAFLAK", -50}, {"NALASR", 0}, {"TESLA", -75}, {"NANRCT", 2000}, {"NAINDP", -200}, {"NAIRON", -200}, {"NAMISL", -200}, {"NACLON", -200}};
    auto it = m.find(t);
    return it == m.end() ? 0 : it->second;
}
inline P foundation(const string& t) {
    static const std::unordered_map<string, P> m = {
        {"NACNST", {4, 4}}, {"GACNST", {4, 4}}, {"YACNST", {4, 4}}, {"NAPOWR", {3, 2}}, {"NAREFN", {4, 3}}, {"GAREFN", {4, 3}}, {"NAHAND", {2, 2}},
        {"NAWEAP", {5, 3}}, {"GAWEAP", {5, 3}}, {"NARADR", {2, 2}}, {"NATECH", {3, 3}}, {"NAYARD", {4, 4}}, {"NAFLAK", {1, 1}}, {"NALASR", {1, 1}},
        {"TESLA", {1, 1}}, {"NADEPT", {4, 3}}, {"NANRCT", {4, 4}}, {"NAINDP", {3, 3}}, {"NAMISL", {3, 3}}, {"NAIRON", {3, 3}}, {"NACLON", {2, 2}}, {"CAOILD", {2, 2}}};
    auto it = m.find(t);
    return it == m.end() ? P{3, 3} : it->second;
}

constexpr int N = 200;  // all season maps fit into 0..199
inline bool inb(int x, int y) { return x >= 0 && y >= 0 && x < N && y < N; }

struct World {
    // static
    ra_arena::MatchCache cache;
    bool inited = false;
    string mode;  // battle / meatgrind / navalwar / megawealth
    const mapdata::MapDef* md = nullptr;
    char T[N][N];           // l land, w water, b beach, r rock, x outside
    short landc[N][N];      // land component id (0 = none)
    short waterc[N][N];
    short nearl[N][N];      // land component within 5 cells (coast mask)
    P start, enemyStart;
    vector<P> enemyCands;
    bool island = false;    // no land route to the enemy start
    // dynamic
    int tick = 0, frame = 0, credits = 0, pout = 0, pdrain = 0, cap = 128;
    vector<Unit> units, blds;
    vector<Enemy> enemies, neutrals;
    std::map<string, MemB> eb;               // enemy building memory
    std::unordered_map<string, MemU> eu;     // enemy mobile memory (by alias)
    std::map<string, Prod> prod;             // by category
    std::unordered_map<string, std::pair<string, string>> offer;  // type -> (action id, category)
    vector<PlaceC> places;
    std::unordered_map<string, std::unordered_map<string, string>> atk, capt;  // unit -> target -> action
    std::unordered_map<string, string> dep, unl, rep, sel;
    std::unordered_map<string, std::unordered_map<string, string>> boardc;
    std::set<string> supers;
    unsigned char ex[N][N];  // 0 unexplored 1 explored 2 visible
    std::map<string, std::pair<int, int>> refusedN;
    bool enemyDefeated = false;
    // orders
    vector<string> orders, logs;
    std::unordered_set<string> used, usedCat;
    struct Last { string k; int x, y, f; string tgt; int wx = -1, wy = -1, ux = -1, uy = -1, fail = 0; };
    std::unordered_map<string, Last> last;
    int bytes = 0;

    void log(const string& s) { if (logs.size() < 6) logs.push_back(s.substr(0, 180)); }

    int cnt(const string& t) const { int n = 0; for (auto& b : blds) if (b.type == t) ++n; return n; }
    int cntDone(const string& t) const { int n = 0; for (auto& b : blds) if (b.type == t && !b.uc) ++n; return n; }
    int cntU(const string& t) const { int n = 0; for (auto& b : units) if (b.type == t) ++n; return n; }
    int inQ(const string& t) const { for (auto& [c, p] : prod) if (p.type == t) return p.total; return 0; }
    const Unit* bld(const string& t) const { for (auto& b : blds) if (b.type == t) return &b; return nullptr; }
    P base() const {
        if (auto* b = bld("NACNST")) return {b->x + 1, b->y + 1};
        if (!blds.empty()) return {blds[0].x + 1, blds[0].y + 1};
        return start;
    }

    // ---------------- static map ----------------
    void initStatic(const Value&) {
        std::memset(T, 'x', sizeof T);
        std::memset(landc, 0, sizeof landc);
        std::memset(waterc, 0, sizeof waterc);
        std::memset(ex, 0, sizeof ex);
        string nm(cache.info()["map"]["name"].string());
        mode = string(cache.info()["mode"]["id"].string());
        auto low = [](string s) { for (auto& c : s) c = (char)std::tolower((unsigned char)c); return s; };
        for (auto& d : mapdata::all) if (low(d.name) == low(nm)) md = &d;
        if (!md) for (auto& d : mapdata::all) if (mode == d.mode) md = &d;
        if (mode.empty() && md) mode = md->mode;
        if (mode.empty()) mode = "battle";
        if (md) {
            for (int i = 0; i < md->nrows; ++i) {
                int x = md->rows[i].x, y = md->rows[i].y;
                const char* s = md->rows[i].rle;
                while (*s) {
                    int n = 0;
                    while (*s >= '0' && *s <= '9') n = n * 10 + (*s++ - '0');
                    char c = *s ? *s++ : 'x';
                    while (n-- > 0) { if (inb(x, y)) T[y][x] = c; ++x; }
                }
            }
        } else {
            for (auto& r : T) for (auto& c : r) c = 'l';
        }
        label('l', landc);
        label('w', waterc);
        std::memset(nearl, 0, sizeof nearl);
        for (int y = 0; y < N; ++y) for (int x = 0; x < N; ++x) if (T[y][x] != 'x') nearl[y][x] = (short)landAt(x, y);
    }
    void label(char c, short (*lab)[N]) {
        short id = 0;
        for (int y = 0; y < N; ++y) for (int x = 0; x < N; ++x) {
            if (T[y][x] != c || lab[y][x]) continue;
            ++id;
            std::deque<P> q{{x, y}};
            lab[y][x] = id;
            while (!q.empty()) {
                P p = q.front(); q.pop_front();
                for (int dx = -1; dx <= 1; ++dx) for (int dy = -1; dy <= 1; ++dy) {
                    int a = p.x + dx, b = p.y + dy;
                    if (inb(a, b) && T[b][a] == c && !lab[b][a]) { lab[b][a] = id; q.push_back({a, b}); }
                }
            }
        }
    }
    int landAt(int x, int y) const {  // component near a cell
        for (int r = 0; r <= 4; ++r)
            for (int dx = -r; dx <= r; ++dx) for (int dy = -r; dy <= r; ++dy)
                if (std::max(std::abs(dx), std::abs(dy)) == r && inb(x + dx, y + dy) && landc[y + dy][x + dx]) return landc[y + dy][x + dx];
        return 0;
    }
    // snap to a passable cell; dom: 'l' land, 'w' ship, 'h' hover, 'a' air
    P snap(int x, int y, char dom, int comp = 0, int maxr = 14) const {
        if (dom == 'a') return {std::clamp(x, 0, N - 1), std::clamp(y, 0, N - 1)};
        for (int r = 0; r <= maxr; ++r) {
            P best; double bd = 1e9;
            for (int dx = -r; dx <= r; ++dx) for (int dy = -r; dy <= r; ++dy) {
                if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                int a = x + dx, b = y + dy;
                if (!inb(a, b)) continue;
                char c = T[b][a];
                bool ok = dom == 'l' ? (c == 'l' && (!comp || landc[b][a] == comp)) : dom == 'w' ? (c == 'w' && (!comp || waterc[b][a] == comp)) : (c == 'l' || c == 'w' || c == 'b');
                if (!ok || occupied(a, b)) continue;
                double d = dx * dx + dy * dy;
                if (d < bd) { bd = d; best = {a, b}; }
            }
            if (best.ok()) return best;
        }
        return {};
    }
    bool occupied(int x, int y) const {
        for (auto& b : blds) { P f = foundation(b.type); if (x >= b.x && y >= b.y && x < b.x + f.x && y < b.y + f.y) return true; }
        for (auto& [k, b] : eb) { P f = foundation(b.type); if (x >= b.x && y >= b.y && x < b.x + f.x && y < b.y + f.y) return true; }
        return false;
    }
    // BFS distance over terrain for a domain
    vector<int> bfs(const vector<P>& src, char dom) const {
        vector<int> d(N * N, INT_MAX);
        std::deque<P> q;
        auto ok = [&](int x, int y) { char c = T[y][x]; return dom == 'l' ? c == 'l' : dom == 'w' ? c == 'w' : dom == 'h' ? (c == 'l' || c == 'w' || c == 'b') : c != 'x'; };
        for (auto s : src) { if (inb(s.x, s.y)) { d[s.y * N + s.x] = 0; q.push_back(s); } }
        while (!q.empty()) {
            P p = q.front(); q.pop_front();
            int cd = d[p.y * N + p.x];
            for (int dx = -1; dx <= 1; ++dx) for (int dy = -1; dy <= 1; ++dy) {
                int a = p.x + dx, b = p.y + dy;
                if (!inb(a, b) || !ok(a, b) || d[b * N + a] != INT_MAX) continue;
                if (dom == 'h' && ((T[p.y][p.x] == 'w' && T[b][a] == 'l') || (T[p.y][p.x] == 'l' && T[b][a] == 'w'))) continue;
                d[b * N + a] = cd + 1; q.push_back({a, b});
            }
        }
        return d;
    }

    // cached distance fields used to split long marches into short legs
    struct Field { P g; char dom; int used; vector<int> d; };
    vector<Field> fields;
    const vector<int>& field(P g, char dom) {
        for (auto& f : fields) if (f.g.x == g.x && f.g.y == g.y && f.dom == dom) { f.used = frame; return f.d; }
        if (fields.size() >= 40) { size_t o = 0; for (size_t i = 1; i < fields.size(); ++i) if (fields[i].used < fields[o].used) o = i; fields.erase(fields.begin() + (long)o); }
        fields.push_back({g, dom, frame, bfs({g}, dom)});
        return fields.back().d;
    }
    P via(int ux, int uy, P g, char dom, int leg = 15) {
        if (dom == 'a' || !g.ok()) return g;
        const auto& d = field(g, dom);
        P c{ux, uy}; int cd = inb(ux, uy) ? d[uy * N + ux] : INT_MAX;
        if (cd == INT_MAX) for (int r = 1; r <= 3 && cd == INT_MAX; ++r) for (int dx = -r; dx <= r; ++dx) for (int dy = -r; dy <= r; ++dy) {
            int a = ux + dx, b = uy + dy;
            if (inb(a, b) && d[b * N + a] < cd) { cd = d[b * N + a]; c = {a, b}; }
        }
        if (cd == INT_MAX || cd <= leg + 4) return g;
        for (int i = 0; i < leg && cd > 0; ++i) {
            P n = c; int nd = cd; double be = 1e18;
            for (int dx = -1; dx <= 1; ++dx) for (int dy = -1; dy <= 1; ++dy) {
                int a = c.x + dx, b = c.y + dy;
                if (!inb(a, b) || d[b * N + a] >= cd) continue;
                double e = d[b * N + a] * 100.0 + eucl(a, b, g.x, g.y);
                if (e < be) { be = e; n = {a, b}; nd = d[b * N + a]; }
            }
            if (nd >= cd) break;
            c = n; cd = nd;
        }
        return c;
    }
    int pathLen(int ux, int uy, P g, char dom) {
        const auto& d = field(g, dom);
        int best = INT_MAX;
        for (int dx = -2; dx <= 2; ++dx) for (int dy = -2; dy <= 2; ++dy) if (inb(ux + dx, uy + dy)) best = std::min(best, d[(uy + dy) * N + ux + dx]);
        return best;
    }

    // ---------------- per-tick parse ----------------
    static Unit rd(const Value& u) {
        Unit r;
        r.id = u["id"].string(); r.type = u["type"].string(); r.cat = u["category"].string(); r.mission = u["mission"].string(); r.target = u["target"].string();
        r.x = (int)u["x"].integer(); r.y = (int)u["y"].integer(); r.hp = (int)u["health"].integer(100);
        r.cargo = (int)u["cargo"].integer(-1); r.occ = (int)u["occupants"].integer(-1); r.cap = (int)u["capacity"].integer(-1); r.ammo = (int)u["ammo"].integer(-1);
        for (auto& c : u["capabilities"].array()) if (c.string() == "attack_march" || c.string() == "attack_move") { r.canMarch = true; break; }
        r.moving = u["moving"].boolean(); r.deployed = u["deployed"].boolean(); r.uc = u["underConstruction"].boolean(); r.inRange = u["targetInRange"].boolean(); r.canFire = u["canFireAtTarget"].boolean();
        return r;
    }
    void parse(const Value& v) {
        tick = (int)v["tick"].integer(); frame = (int)v["frame"].integer(); cap = (int)v["maxOrdersPerStep"].integer(1);
        orders.clear(); logs.clear(); used.clear(); usedCat.clear(); bytes = 64;
        if (!inited) { initStatic(v); }
        const auto& e = v["economy"];
        credits = (int)e["credits"].integer(); pout = (int)e["powerOutput"].integer(); pdrain = (int)e["powerDrain"].integer();
        units.clear(); blds.clear(); enemies.clear(); neutrals.clear(); prod.clear(); offer.clear(); places.clear(); atk.clear(); capt.clear(); dep.clear(); unl.clear(); rep.clear(); sel.clear(); boardc.clear(); supers.clear();
        for (auto& u : v["units"].array()) units.push_back(rd(u));
        for (auto& u : v["buildings"].array()) blds.push_back(rd(u));
        auto rde = [](const Value& u) { Enemy r; r.id = u["id"].string(); r.type = u["type"].string(); r.cat = u["category"].string(); r.owner = u["owner"].string(); r.x = (int)u["x"].integer(); r.y = (int)u["y"].integer(); r.hp = (int)u["health"].integer(100); r.bld = isBuildingType(r.type, r.cat); return r; };
        for (auto& u : v["enemies"].array()) enemies.push_back(rde(u));
        for (auto& u : v["neutralBuildings"].array()) neutrals.push_back(rde(u));
        for (auto& p : v["production"].array()) {
            string c(p["category"].string());
            auto& q = prod[c];
            int n = 1 + (int)p["queued"].integer(0);
            if (q.total == 0 || p["state"].string() == "ready") { q.type = p["type"].string(); q.state = p["state"].string(); q.progress = (int)p["progress"].integer(); }
            q.total += n;
        }
        for (auto& a : v["actions"].array()) {
            auto k = a["kind"].string();
            string id(a["id"].string());
            if (k == "produce") offer[string(a["type"].string())] = {id, string(a["category"].string())};
            else if (k == "place") places.push_back({id, string(a["type"].string()), string(a["category"].string()), (int)a["x"].integer(), (int)a["y"].integer()});
            else if (k == "attack") atk[string(a["unit"].string())][string(a["target"].string())] = id;
            else if (k == "capture") capt[string(a["unit"].string())][string(a["target"].string())] = id;
            else if (k == "deploy") dep[string(a["unit"].string())] = id;
            else if (k == "unload") unl[string(a["unit"].string())] = id;
            else if (k == "repair") rep[string(a["unit"].string())] = id;
            else if (k == "sell") sel[string(a["unit"].string())] = id;
            else if (k == "board") boardc[string(a["unit"].string())][string(a["target"].string())] = id;
        }
        for (auto& s : v["superweapons"].array()) supers.insert(string(s["type"].string()));
        if (v["exploredTerrain"].is_array() && v["exploredTerrain"].size() > 0) std::memset(ex, 0, sizeof ex);  // gap generators can hide explored cells again
        for (auto& row : v["exploredTerrain"].array()) {
            int x = (int)row["x"].integer(), y = (int)row["y"].integer();
            for (char c : row["cells"].string()) {
                if (inb(x, y)) ex[y][x] = c == 'f' ? 0 : (c >= 'g' && c <= 'r') ? 2 : 1;
                ++x;
            }
        }
        if (!inited) {
            inited = true;
            if (!units.empty()) start = {units[0].x, units[0].y}; else if (!blds.empty()) start = {blds[0].x + 1, blds[0].y + 1}; else start = {60, 60};
            initStarts();
        }
        updateMemory();
        if (tick % 200 == 0) {
            std::unordered_set<string> live;
            for (auto& u : units) live.insert(u.id);
            for (auto it = last.begin(); it != last.end();) if (!live.count(it->first)) it = last.erase(it); else ++it;
        }
        for (auto& r : v["orderResults"].array()) if (r["status"].string() == "refused") { auto& q = refusedN[string(r["reason"].string())]; q.first++; if (q.first <= 3) log("refused " + string(r["reason"].string())); }
    }
    void initStarts() {
        if (!md) { enemyStart = {N - start.x, N - start.y}; return; }
        int sx = 0, sy = 0; // centre from terrain bbox
        int x0 = N, x1 = 0, y0 = N, y1 = 0;
        for (int y = 0; y < N; ++y) for (int x = 0; x < N; ++x) if (T[y][x] != 'x') { x0 = std::min(x0, x); x1 = std::max(x1, x); y0 = std::min(y0, y); y1 = std::max(y1, y); }
        sx = x0 + x1; sy = y0 + y1;
        int me = 0;
        for (int i = 0; i < md->nstarts; ++i) if (cheb(md->starts[i].x, md->starts[i].y, start.x, start.y) < cheb(md->starts[me].x, md->starts[me].y, start.x, start.y)) me = i;
        static const std::map<string, std::array<int, 2>> pairs = {{"battle", {0, 6}}, {"meatgrind", {1, 4}}, {"navalwar", {0, 2}}, {"megawealth", {0, 2}}};
        int pref = -1;
        auto it = pairs.find(md->mode);
        if (it != pairs.end()) { if (it->second[0] == me) pref = it->second[1]; else if (it->second[1] == me) pref = it->second[0]; }
        vector<std::pair<double, int>> o;
        for (int i = 0; i < md->nstarts; ++i) if (i != me) o.push_back({(i == pref ? -1e6 : 0) + eucl(md->starts[i].x, md->starts[i].y, sx - start.x, sy - start.y), i});
        std::sort(o.begin(), o.end());
        for (auto& p : o) enemyCands.push_back({md->starts[p.second].x, md->starts[p.second].y});
        if (!enemyCands.empty()) enemyStart = enemyCands[0];
        island = landAt(start.x, start.y) != landAt(enemyStart.x, enemyStart.y);
        log("mode " + mode + " start " + std::to_string(start.x) + "," + std::to_string(start.y) + " enemy " + std::to_string(enemyStart.x) + "," + std::to_string(enemyStart.y) + (island ? " island" : " land"));
    }
    void updateMemory() {
        for (auto& [k, m] : eb) m.vis = false;
        for (auto& e : enemies) {
            if (e.type == "NAWALL" || e.type == "GAWALL" || e.type == "GAFWLL") continue;
            if (e.bld) {
                string k = e.type + "@" + std::to_string(e.x) + "," + std::to_string(e.y);
                eb[k] = {e.type, e.x, e.y, e.hp, frame, e.id, true};
            } else eu[e.id] = {e.type, e.x, e.y, frame};
        }
        for (auto it = eb.begin(); it != eb.end();) {
            auto& m = it->second;
            if (!m.vis && inb(m.x, m.y) && ex[m.y][m.x] == 2 && frame - m.last > 32) it = eb.erase(it); else ++it;
        }
        for (auto it = eu.begin(); it != eu.end();) {
            auto& m = it->second;
            bool gone = m.last != frame && ((inb(m.x, m.y) && ex[m.y][m.x] == 2) || frame - m.last > 2700);
            if (gone) it = eu.erase(it); else ++it;
        }
        // lock the enemy start once a real building is seen near a candidate, else skip explored-empty candidates
        if (!locked) {
            for (auto& [k, m] : eb) {
                if (m.type == "CAOILD") continue;
                double bd = 32;
                for (auto& c : enemyCands) { double d = eucl(m.x, m.y, c.x, c.y); if (d < bd) { bd = d; enemyStart = c; locked = true; } }
                if (enemyCands.empty()) { enemyStart = {m.x + 1, m.y + 1}; locked = true; }
            }
            if (!locked) for (auto& c : enemyCands) {
                int seen = 0, tot = 0;
                for (int dx = -5; dx <= 5; ++dx) for (int dy = -5; dy <= 5; ++dy) if (inb(c.x + dx, c.y + dy) && T[c.y + dy][c.x + dx] == 'l') { ++tot; if (ex[c.y + dy][c.x + dx]) ++seen; }
                if (tot == 0 || seen < tot * 0.7) { enemyStart = c; break; }
            }
        }
    }
    bool locked = false;

    // ---------------- orders ----------------
    bool push(const string& actor, const string& req) {
        if ((int)orders.size() >= std::min(cap, 118) || used.count(actor) || req.empty()) return false;
        if (bytes + (int)req.size() + 4 > 15000) return false;
        bytes += (int)req.size() + 4;
        used.insert(actor); orders.push_back(req);
        return true;
    }
    string rq(const char* k, const string& u) { return "r:" + std::to_string(tick) + ":" + k + ":" + u; }
    char domOf(const Unit& u) const { return isAirType(u.type) ? 'a' : isNavalType(u.type) ? 'w' : isTransport(u.type) || u.type == "ROBO" ? 'h' : 'l'; }
    // march / attack_march with de-duplication. Returns true if an order was sent.
    bool go(const Unit& u, int x, int y, bool attack, int tol = 2, int resend = 160) {
        char dom = domOf(u);
        P p = snap(x, y, dom, dom == 'l' ? landAt(u.x, u.y) : 0);
        if (!p.ok()) return false;
        string k = attack ? "attack_march" : "march";
        auto it = last.find(u.id);
        if (it != last.end() && it->second.k == k && cheb(it->second.x, it->second.y, p.x, p.y) <= tol) {
            auto& l = it->second;
            int age = frame - l.f;
            if (age < 48) return false;
            bool legDone = (l.wx != l.x || l.wy != l.y) && cheb(u.x, u.y, l.wx, l.wy) <= 4;
            if (!legDone) {
                if (u.moving || u.mission == "Attack") { if (age < 900) return false; }
                else if (cheb(u.x, u.y, p.x, p.y) <= 2 || age < (cheb(u.x, u.y, p.x, p.y) > 6 ? 80 : resend)) return false;
            }
        }
        // a leg that produced no movement is retried with another length and a small offset
        int fail = 0;
        if (it != last.end() && it->second.k == k && !u.moving && u.mission != "Attack" && it->second.ux >= 0 && cheb(u.x, u.y, it->second.ux, it->second.uy) <= 1 && cheb(it->second.x, it->second.y, p.x, p.y) <= tol) fail = it->second.fail + 1;
        static const int legs[] = {7, 26, 4, 11, 40, 5};
        P w = via(u.x, u.y, p, dom, fail ? legs[(fail - 1) % 6] : dom == 'l' ? 15 : 18);
        if (fail >= 2) { static const int jx[] = {2, -2, 0, 0, 3, -3, 3}, jy[] = {0, 0, 2, -2, 3, -3, -3}; P j = snap(w.x + jx[fail % 7], w.y + jy[fail % 7], dom, dom == 'l' ? landAt(u.x, u.y) : 0, 4); if (j.ok()) w = j; }
        if (!(w.x == p.x && w.y == p.y)) { P w2 = snap(w.x, w.y, dom, dom == 'l' ? landAt(u.x, u.y) : 0, 4); if (w2.ok()) w = w2; }
        if (!push(u.id, rq(k.c_str(), u.id) + ":" + std::to_string(w.x) + ":" + std::to_string(w.y))) return false;
        last[u.id] = {k, p.x, p.y, frame, "", w.x, w.y, u.x, u.y, fail};
        return true;
    }
    // attack a specific visible enemy object
    bool hit(const Unit& u, const string& target, int resend = 240) {
        auto it = last.find(u.id);
        if (it != last.end() && it->second.k == "hit" && it->second.tgt == target) {
            int age = frame - it->second.f;
            if (age < 48 || ((u.moving || u.mission == "Attack") && age < 1500) || age < resend) return false;
        }
        string req;
        auto a = atk.find(u.id);
        if (a != atk.end()) { auto b = a->second.find(target); if (b != a->second.end()) req = b->second; }
        if (req.empty()) req = rq("attack_move_target", u.id) + ":" + target;
        if (!push(u.id, req)) return false;
        last[u.id] = {"hit", u.x, u.y, frame, target};
        return true;
    }
    bool scatter(const Unit& u) {
        if (!push(u.id, rq("scatter", u.id))) return false;
        last[u.id] = {"scatter", u.x, u.y, frame, ""};
        return true;
    }
    bool stop(const Unit& u) {
        auto it = last.find(u.id);
        if (it != last.end() && it->second.k == "stop" && frame - it->second.f < 400) return false;
        if (!push(u.id, rq("stop", u.id))) return false;
        last[u.id] = {"stop", u.x, u.y, frame, ""};
        return true;
    }
    int qn(const string& cat) const { auto it = prod.find(cat); return it == prod.end() ? 0 : it->second.total; }
    bool can(const string& t) const { return offer.count(t) > 0; }
    // queue a product, keeping at most depth items in its category
    bool make(const string& t, int depth = 1) {
        auto it = offer.find(t);
        if (it == offer.end()) return false;
        const string& cat = it->second.second;
        if (usedCat.count(cat) || qn(cat) >= depth) return false;
        if ((int)orders.size() >= std::min(cap, 127)) return false;
        usedCat.insert(cat); orders.push_back(it->second.first); bytes += 16;
        return true;
    }
};
inline World W;
