// ironbear: RA Arena season-2 bot (Russians / side 8).
// Rule-based macro + army control with mode specific plans:
//   battle / meatgrind : rhino spam, wave attacks over land
//   navalwar / megawealth (island maps): oil engineers, amphibious SAPC assaults, dreadnoughts
#include "ra_arena_bot.hpp"
#include "mapdata.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <deque>
#include <map>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace {
using ra_arena::Value;

constexpr int GS = 512;
enum Mode { M_UNKNOWN, M_BATTLE, M_MEAT, M_NAVAL, M_MW };
enum Cap : uint32_t { C_MOVE = 1, C_AMOVE = 2, C_MARCH = 4, C_AMARCH = 8, C_BOARD = 16 };

struct Cell { int x = -1, y = -1; bool ok() const { return x >= 0; } };
inline int cheb(int ax, int ay, int bx, int by) { return std::max(std::abs(ax - bx), std::abs(ay - by)); }
inline double edist(double ax, double ay, double bx, double by) { return std::sqrt((ax - bx) * (ax - bx) + (ay - by) * (ay - by)); }

struct Unit {
    std::string id, type, cat, mission, owner;
    int x = 0, y = 0, hp = 100;
    bool moving = false, isB = false;
    int cargo = -1, occ = -1, capa = -1, npass = -1;
    uint32_t caps = 0;
};
struct PlaceC { std::string type, id, cat; int x, y; };
struct Prod { std::string type, state; int progress = 0, queued = 0; };
struct Mem { int lastTick = -100000; std::string lastKey, baseKey; bool released = false; int idle = 0, att = 0; };
struct Transport { int state = 0, job = 0, since = 0, noUnload = 0, tries = 0, dmin = 6; Cell dest, target; std::vector<std::string> cargo; };

// ----------------------------------------------------------------- type tables
bool isHarvT(std::string_view t) { return t == "HARV" || t == "CMIN" || t == "SMIN"; }
bool isMcvT(std::string_view t) { return t == "SMCV" || t == "AMCV" || t == "PCV"; }
bool isTransportT(std::string_view t) { return t == "SAPC" || t == "LCRF" || t == "YHVR"; }
bool isEngT(std::string_view t) { return t == "SENGINEER" || t == "ENGINEER" || t == "YENGINEER"; }
bool isNavalT(std::string_view t) {
    return t == "SUB" || t == "DRED" || t == "HYD" || t == "SQD" || t == "DEST" || t == "AEGIS" || t == "CARRIER" ||
           t == "DLPH" || t == "BSUB" || isTransportT(t);
}
bool isAirT(std::string_view t) {
    return t == "ORCA" || t == "BEAG" || t == "ZEP" || t == "DISK" || t == "SCHP" || t == "JUMPJET" || t == "SHAD" ||
           t == "HORNET" || t == "ASW" || t == "BPLN" || t == "CARRIER";
}
bool isDefenseB(std::string_view t) {
    return t == "NALASR" || t == "TESLA" || t == "NAFLAK" || t == "NABNKR" || t == "GAPILL" || t == "ATESLA" ||
           t == "GTGCAN" || t == "NASAM" || t == "YAGGUN" || t == "YAPSYT" || t == "YAGNTC";
}
int priceOf(std::string_view t) {
    static const std::unordered_map<std::string_view, int> p = {
        {"E2", 100},   {"E1", 200},   {"INIT", 200},  {"DOG", 200},   {"ADOG", 200},  {"GGI", 400},   {"SHK", 500},
        {"FLAKT", 300}, {"BRUTE", 500}, {"DESO", 600},  {"SNIPE", 600}, {"HTNK", 900},  {"MTNK", 700},  {"LTNK", 700},
        {"TTNK", 1200}, {"APOC", 1750}, {"HTK", 500},   {"FV", 600},    {"YTNK", 600},  {"TNKD", 900},  {"MGTK", 1000},
        {"SREF", 1200}, {"V3", 800},    {"DRON", 500},  {"BFRT", 2000}, {"SUB", 1000},  {"DRED", 2000}, {"HYD", 600},
        {"DEST", 1000}, {"AEGIS", 1200}, {"CARRIER", 2000}, {"DLPH", 500}, {"BSUB", 2000}, {"SQD", 1000}, {"ROBO", 600},
        {"SAPC", 900},  {"LCRF", 900},  {"YHVR", 900},  {"HARV", 300},  {"CMIN", 300},  {"SMIN", 300},  {"ZEP", 2000},
        {"ORCA", 1200}, {"BEAG", 1200}, {"DISK", 1750}, {"TANY", 1000}, {"BORIS", 1000}, {"YURI", 1200}};
    auto it = p.find(t);
    return it == p.end() ? 400 : it->second;
}
void foundation(std::string_view t, int& w, int& h) {
    static const std::unordered_map<std::string_view, std::pair<int, int>> f = {
        {"NACNST", {4, 4}}, {"NAPOWR", {3, 2}}, {"NAHAND", {2, 2}}, {"NAREFN", {4, 3}}, {"NAWEAP", {5, 3}},
        {"NARADR", {2, 2}}, {"NATECH", {3, 3}}, {"NAYARD", {4, 4}}, {"NADEPT", {4, 3}}, {"NANRCT", {4, 4}},
        {"NAIRON", {3, 3}}, {"NAMISL", {3, 3}}, {"NAINDP", {3, 3}}, {"NABNKR", {2, 2}}, {"CAOILD", {2, 2}}};
    auto it = f.find(t);
    if (it == f.end()) { w = 1; h = 1; } else { w = it->second.first; h = it->second.second; }
}
int drainOf(std::string_view t) {
    static const std::unordered_map<std::string_view, int> d = {
        {"NAHAND", 10}, {"NAREFN", 50}, {"NAWEAP", 25}, {"NARADR", 50}, {"NAYARD", 20}, {"NATECH", 100},
        {"NADEPT", 20}, {"TESLA", 75},  {"NAFLAK", 50}, {"NAIRON", 200}, {"NAMISL", 200}, {"NAINDP", 200}};
    auto it = d.find(t);
    return it == d.end() ? 0 : it->second;
}
bool ieq(std::string_view a, std::string_view b) {
    if (a.size() != b.size()) return false;
    for (size_t i = 0; i < a.size(); ++i)
        if (std::tolower(static_cast<unsigned char>(a[i])) != std::tolower(static_cast<unsigned char>(b[i]))) return false;
    return true;
}

// ----------------------------------------------------------------- order book
struct OrderBook {
    std::vector<std::string> out;
    std::unordered_set<std::string> usedUnit, usedLane;
    size_t cap = 120, bytes = 0;
    void reset(size_t c) { out.clear(); usedUnit.clear(); usedLane.clear(); cap = c; bytes = 0; }
    bool room(const std::string& o) const { return out.size() < cap && bytes + o.size() + 4 < 15000 && !o.empty(); }
    bool unit(const std::string& uid, const std::string& o) {
        if (!room(o) || usedUnit.count(uid)) return false;
        usedUnit.insert(uid); bytes += o.size() + 3; out.push_back(o); return true;
    }
    bool lane(const std::string& l, const std::string& o) {
        if (!room(o) || usedLane.count(l)) return false;
        usedLane.insert(l); bytes += o.size() + 3; out.push_back(o); return true;
    }
};

// ----------------------------------------------------------------- the bot
struct Bot {
    ra_arena::MatchCache cache;
    // static knowledge
    bool inited = false;
    Mode mode = M_UNKNOWN;
    const mapdata::Map* map = nullptr;
    std::vector<uint8_t> kind;
    std::vector<int16_t> lcomp, wcomp;
    std::vector<int> wsize;
    Cell start, base;
    int myIdx = -1, homeComp = -1;
    std::vector<Cell> cands; std::vector<char> checked;
    std::vector<Cell> oreNear;
    bool island = false;
    // per step
    int tick = 0, frame = 0, credits = 0, pOut = 0, pDrain = 0;
    std::vector<Unit> units, blds, enemies, neutrals;
    std::unordered_map<std::string, Prod> prods;
    std::unordered_map<std::string, std::string> produceId, produceCat, deployId, atk, capt, unloadId, repairId, cancelId, resumeId;
    std::vector<PlaceC> places;
    std::unordered_map<std::string, int> bcount, ucount;
    OrderBook ob;
    // memory
    std::unordered_map<std::string, Mem> mem;
    std::unordered_map<std::string, Transport> trans;
    std::unordered_set<std::string> seenIds, repairing, assigned;
    std::unordered_map<std::string, int> made;
    std::unordered_map<std::string, int> blacklist;
    int readyWait = 0;
    bool baseKnown = false; Cell enemyBase;
    bool airSeen = false, navalSeen = false;
    int state = 0, launchFrame = 0; double launchValue = 0;   // 0 gather, 1 attack
    Cell rally, dock;
    int lastThreatFrame = -100000;
    std::vector<char> explored; int exploredTick = -1;
    Cell exploreT; int exploreTick = -1000;
    Cell landing; Cell landingFor; Cell seaPt; Cell seaFor;
    bool engJobDone = false, engJobStarted = false; int firstEngTick = -1;
    Cell gatherCell, gatherFor;
    bool yardStone = false; int stones = 0, lastSpyTick = -100000;
    std::vector<Cell> yardSpots; const Value* curView = nullptr; int yardOkTick = -1000; bool yardOkCache = false; Cell yardScoutT;

    // ---- grid helpers
    bool inb(int x, int y) const { return x >= 0 && y >= 0 && x < GS && y < GS; }
    int kindAt(int x, int y) const { return inb(x, y) && !kind.empty() ? kind[y * GS + x] : 255; }
    static bool landK(int k) { return k != 255 && k != 2 && k != 3 && k != 4 && k != 6; }
    bool landAt(int x, int y) const { return landK(kindAt(x, y)); }
    int lcompAt(int x, int y) const { return inb(x, y) && !lcomp.empty() ? lcomp[y * GS + x] : -1; }
    int wcompAt(int x, int y) const { return inb(x, y) && !wcomp.empty() ? wcomp[y * GS + x] : -1; }

    void loadMap() {
        kind.assign(GS * GS, 255);
        if (!map) return;
        for (int i = 0; i < map->nrows; ++i) {
            const auto& r = map->rows[i];
            for (int j = 0; r.cells[j]; ++j) {
                char ch = r.cells[j];
                if (ch == ' ') continue;
                int k = ch <= '9' ? ch - '0' : ch - 'a' + 10;
                if (inb(r.x + j, r.y)) kind[r.y * GS + r.x + j] = static_cast<uint8_t>(k);
            }
        }
        lcomp.assign(GS * GS, -1); wcomp.assign(GS * GS, -1); wsize.clear();
        int nl = 0, nw = 0;
        std::vector<int> q;
        for (int i = 0; i < GS * GS; ++i) {
            int k = kind[i];
            if (k == 255) continue;
            bool land = landK(k), water = (k == 2);
            if (!land && !water) continue;
            if ((land && lcomp[i] >= 0) || (water && wcomp[i] >= 0)) continue;
            int id = land ? nl++ : nw++;
            auto& comp = land ? lcomp : wcomp;
            q.clear(); q.push_back(i); comp[i] = static_cast<int16_t>(id);
            size_t qi = 0;
            while (qi < q.size()) {
                int c = q[qi++]; int cx = c % GS, cy = c / GS;
                for (int dy = -1; dy <= 1; ++dy) for (int dx = -1; dx <= 1; ++dx) {
                    int nx = cx + dx, ny = cy + dy;
                    if (!inb(nx, ny)) continue;
                    int ni = ny * GS + nx;
                    if (comp[ni] >= 0) continue;
                    int nk = kind[ni];
                    if (land ? !landK(nk) : nk != 2) continue;
                    comp[ni] = static_cast<int16_t>(id); q.push_back(ni);
                }
            }
            if (water) wsize.push_back(static_cast<int>(q.size()));
        }
    }
    std::vector<int16_t> bfsLand(int x0, int y0, int maxd) const {
        std::vector<int16_t> d(GS * GS, -1);
        if (kind.empty()) return d;
        if (!landAt(x0, y0)) {
            Cell c = nearestLand(x0, y0, -1, 6);
            if (!c.ok()) return d;
            x0 = c.x; y0 = c.y;
        }
        std::deque<int> q; d[y0 * GS + x0] = 0; q.push_back(y0 * GS + x0);
        while (!q.empty()) {
            int c = q.front(); q.pop_front();
            if (d[c] >= maxd) continue;
            int cx = c % GS, cy = c / GS;
            for (int dy = -1; dy <= 1; ++dy) for (int dx = -1; dx <= 1; ++dx) {
                int nx = cx + dx, ny = cy + dy;
                if (!inb(nx, ny)) continue;
                int ni = ny * GS + nx;
                if (d[ni] >= 0 || !landK(kind[ni])) continue;
                d[ni] = static_cast<int16_t>(d[c] + 1); q.push_back(ni);
            }
        }
        return d;
    }
    Cell nearestLand(int x, int y, int comp, int maxr) const {
        if (kind.empty()) return Cell{x, y};
        for (int r = 0; r <= maxr; ++r)
            for (int dy = -r; dy <= r; ++dy) for (int dx = -r; dx <= r; ++dx) {
                if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                int nx = x + dx, ny = y + dy;
                if (!landAt(nx, ny)) continue;
                if (comp >= 0 && lcompAt(nx, ny) != comp) continue;
                return Cell{nx, ny};
            }
        return Cell{};
    }

    int yardDist(int x, int y) const {
        int best = 1 << 20;
        for (auto& c : yardSpots) { int d = cheb(c.x, c.y, x, y); if (d < best) best = d; }
        return best;
    }
    bool spotNearBuilding(const Cell& c, int r) const {
        for (auto& b : blds) {
            int bw, bh; foundation(b.type, bw, bh);
            int gx = std::max({b.x - (c.x + 3), c.x - (b.x + bw - 1), 0});
            int gy = std::max({b.y - (c.y + 3), c.y - (b.y + bh - 1), 0});
            if (std::max(gx, gy) <= r) return true;
        }
        return false;
    }
    bool yardReach() const {   // some water spot close enough to our buildings (Adjacent=12, keep a margin)
        if (yardSpots.empty()) return true;
        for (auto& c : yardSpots) if (spotNearBuilding(c, 8)) return true;
        return false;
    }
    bool spotExplored(const Cell& c) const {
        for (int dy = 0; dy < 4; ++dy) for (int dx = 0; dx < 4; ++dx)
            if (inb(c.x + dx, c.y + dy) && !explored[(c.y + dy) * GS + c.x + dx]) return false;
        return true;
    }
    // true when a yard-sized water spot near our buildings is fully explored (place candidates need sight)
    bool yardOk() {
        if (yardSpots.empty() || !curView) return true;
        if (frame > 4600) return true;   // scouting had its chance: just try (a stuck yard is cancelled and retried later)
        if (tick - yardOkTick < 3) return yardOkCache;
        yardOkTick = tick; yardOkCache = false;
        buildExplored(*curView);
        Cell best; double bd = 1e18;
        for (auto& c : yardSpots) {
            if (!spotNearBuilding(c, 8)) continue;
            if (spotExplored(c)) { yardOkCache = true; return true; }
            double d = edist(c.x + 1.5, c.y + 1.5, base.x, base.y);
            if (d < bd) { bd = d; best = c; }
        }
        if (best.ok()) {
            Cell l = nearestLand(best.x + 1, best.y + 1, homeComp, 10);
            yardScoutT = l.ok() ? l : best;
        }
        return false;
    }
    // ---- per-step helpers
    int cntB(const char* t) const { auto it = bcount.find(t); return it == bcount.end() ? 0 : it->second; }
    int cntU(const char* t) const { auto it = ucount.find(t); return it == ucount.end() ? 0 : it->second; }
    int madeOf(const char* t) const { auto it = made.find(t); return it == made.end() ? 0 : it->second; }
    bool can(const std::string& t) const {
        if (!produceId.count(t)) return false;
        auto it = blacklist.find(t);
        return it == blacklist.end() || it->second < frame;
    }
    bool busy(const std::string& cat) const { return prods.count(cat) > 0; }
    bool produce(const std::string& t) {
        auto it = produceId.find(t);
        if (it == produceId.end()) return false;
        const std::string& cat = produceCat[t];
        if (busy(cat)) return false;
        return ob.lane(cat, it->second);
    }
    Cell enemyGuess() const {
        if (baseKnown) return enemyBase;
        for (size_t i = 0; i < cands.size(); ++i) if (!checked[i]) return cands[i];
        return cands.empty() ? base : cands[0];
    }
    std::string moveOrder(const Unit& u, int x, int y, bool aggressive) const {
        x = std::clamp(x, 0, 511); y = std::clamp(y, 0, 511);
        const char* k = nullptr;
        if (aggressive && (u.caps & C_AMARCH)) k = "attack_march";
        else if (aggressive && (u.caps & C_AMOVE)) k = "attack_move";
        else if (u.caps & C_MARCH) k = "march";
        else if (u.caps & C_MOVE) k = "move";
        if (!k) return {};
        return "r:" + std::to_string(tick) + ":" + k + ":" + u.id + ":" + std::to_string(x) + ":" + std::to_string(y);
    }
    bool cmd(const Unit& u, const std::string& key, const std::string& order, int reissue) {
        if (order.empty()) return false;
        Mem& m = mem[u.id];
        if (m.lastKey == key && tick - m.lastTick < reissue) return false;
        if (!ob.unit(u.id, order)) return false;
        m.lastKey = key; m.lastTick = tick;
        return true;
    }
    bool marchTo(const Unit& u, Cell c, const char* tag, bool aggressive = true) {
        if (!c.ok()) return false;
        Mem& m = mem[u.id];
        std::string key = std::string(tag) + std::to_string(c.x) + "," + std::to_string(c.y);
        bool same = (m.baseKey == key && m.lastKey == key);
        int d = cheb(u.x, u.y, c.x, c.y);
        if (same) {
            int since = tick - m.lastTick;
            if (u.moving || d <= 3) { if (since < 24) return false; }
            else { if (since < 5) return false; m.att++; }
        } else { m.baseKey = key; m.att = 0; }
        Cell t = c;
        if (m.att > 0 && !isNavalT(u.type)) {
            static const int jx[] = {0, -2, 2, 0, 0, -3, 3, 3, -3, -5, 5, 0, 0};
            static const int jy[] = {0, 0, 0, -2, 2, -3, 3, -3, 3, 0, 0, -5, 5};
            for (int k = 0; k < 13; ++k) {
                int idx = (m.att + k) % 13;
                Cell j{c.x + jx[idx], c.y + jy[idx]};
                if (kind.empty() || landAt(j.x, j.y)) { t = j; break; }
            }
        }
        std::string o = moveOrder(u, t.x, t.y, aggressive);
        if (o.empty() || !ob.unit(u.id, o)) return false;
        m.lastKey = key; m.lastTick = tick;
        return true;
    }
    // live terrain sample: cells known to be free of trees/rocks/buildings
    std::unordered_map<int, char> live; int liveTick = -1;
    void buildLive() {
        if (liveTick == tick || !curView) return;
        liveTick = tick; live.clear();
        for (const auto& t : (*curView)["terrain"].array()) {
            int x = static_cast<int>(t["x"].integer(-1)), y = static_cast<int>(t["y"].integer(-1));
            if (!inb(x, y)) continue;
            bool ok = !t["obstructed"].boolean(false) && t["object"].string().empty() && t["overlay"].string().empty();
            const auto& z = t["zones"];
            if (z.is_array() && z.size() > 0 && z[static_cast<std::size_t>(0)].integer(1) <= 0) ok = false;
            live[y * GS + x] = ok ? 1 : 0;
        }
    }
    int freeAt(int x, int y) const { auto it = live.find(y * GS + x); return it == live.end() ? -1 : it->second; }
    Cell nearestFree(int x, int y, int comp, int maxr) {
        buildLive();
        Cell fb;
        for (int r = 0; r <= maxr; ++r)
            for (int dy = -r; dy <= r; ++dy) for (int dx = -r; dx <= r; ++dx) {
                if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                int nx = x + dx, ny = y + dy;
                if (!kind.empty() && !landAt(nx, ny)) continue;
                if (comp >= 0 && lcompAt(nx, ny) != comp) continue;
                int f = freeAt(nx, ny);
                if (f == 1) return Cell{nx, ny};
                if (f == -1 && !fb.ok()) fb = Cell{nx, ny};
            }
        return fb;
    }
    bool engage(const Unit& u, int R) {
        const Unit* best = nullptr; double bs = 1e9; std::string* bid = nullptr;
        for (auto& e : enemies) {
            int d = cheb(u.x, u.y, e.x, e.y);
            if (d > R) continue;
            double s = d;
            if (e.isB) s += isDefenseB(e.type) ? 1.5 : 6.0;
            else if (isHarvT(e.type)) s += 4.0;
            s -= (100 - e.hp) * 0.02;
            if (s >= bs) continue;
            auto it = atk.find(u.id + ">" + e.id);
            if (it == atk.end()) continue;
            bs = s; best = &e; bid = &it->second;
        }
        if (!best) return false;
        cmd(u, "A" + best->id, *bid, 5);
        return true;
    }
    void buildExplored(const Value& view) {
        if (exploredTick == tick) return;
        exploredTick = tick;
        explored.assign(GS * GS, 0);
        for (const auto& row : view["exploredTerrain"].array()) {
            int y = static_cast<int>(row["y"].integer(-1)), x = static_cast<int>(row["x"].integer(-1));
            auto cells = row["cells"].string();
            if (y < 0 || y >= GS || x < 0) continue;
            for (size_t i = 0; i < cells.size() && x + static_cast<int>(i) < GS; ++i)
                if (cells[i] != 'f') explored[y * GS + x + static_cast<int>(i)] = 1;
        }
    }

    // ------------------------------------------------------------- parse
    static Unit parseUnit(const Value& v, bool building) {
        Unit u;
        u.id = std::string(v["id"].string()); u.type = std::string(v["type"].string());
        u.cat = std::string(v["category"].string()); u.owner = std::string(v["owner"].string());
        u.x = static_cast<int>(v["x"].integer()); u.y = static_cast<int>(v["y"].integer());
        u.hp = static_cast<int>(v["health"].integer(100));
        u.mission = std::string(v["mission"].string()); u.moving = v["moving"].boolean();
        u.cargo = static_cast<int>(v["cargo"].integer(-1)); u.occ = static_cast<int>(v["occupants"].integer(-1));
        u.capa = static_cast<int>(v["capacity"].integer(-1));
        u.npass = v["passengers"].is_array() ? static_cast<int>(v["passengers"].size()) : -1;
        u.isB = building || u.cat == "building";
        for (const auto& c : v["capabilities"].array()) {
            auto s = c.string();
            if (s == "move") u.caps |= C_MOVE; else if (s == "attack_move") u.caps |= C_AMOVE;
            else if (s == "march") u.caps |= C_MARCH; else if (s == "attack_march") u.caps |= C_AMARCH;
            else if (s == "board") u.caps |= C_BOARD;
        }
        return u;
    }
    void parse(const Value& view) {
        tick = static_cast<int>(view["tick"].integer()); frame = static_cast<int>(view["frame"].integer());
        credits = static_cast<int>(view["economy"]["credits"].integer());
        pOut = static_cast<int>(view["economy"]["powerOutput"].integer());
        pDrain = static_cast<int>(view["economy"]["powerDrain"].integer());
        units.clear(); blds.clear(); enemies.clear(); neutrals.clear(); prods.clear();
        produceId.clear(); produceCat.clear(); deployId.clear(); atk.clear(); capt.clear(); unloadId.clear();
        repairId.clear(); cancelId.clear(); resumeId.clear(); places.clear(); bcount.clear(); ucount.clear();
        for (const auto& v : view["units"].array()) {
            units.push_back(parseUnit(v, false));
            const Unit& u = units.back();
            ucount[u.type]++;
            if (seenIds.insert(u.id).second) made[u.type]++;
        }
        for (const auto& v : view["buildings"].array()) { blds.push_back(parseUnit(v, true)); bcount[blds.back().type]++; }
        for (const auto& v : view["enemies"].array()) enemies.push_back(parseUnit(v, false));
        for (const auto& v : view["neutralBuildings"].array()) neutrals.push_back(parseUnit(v, true));
        for (const auto& v : view["production"].array()) {
            Prod p; p.type = std::string(v["type"].string()); p.state = std::string(v["state"].string());
            p.progress = static_cast<int>(v["progress"].integer()); p.queued = static_cast<int>(v["queued"].integer());
            std::string cat(v["category"].string());
            if (!prods.count(cat) || p.state == "ready") prods[cat] = p;
        }
        for (const auto& a : view["actions"].array()) {
            auto k = a["kind"].string();
            if (k == "attack") atk[std::string(a["unit"].string()) + ">" + std::string(a["target"].string())] = std::string(a["id"].string());
            else if (k == "produce") {
                std::string t(a["type"].string());
                produceId[t] = std::string(a["id"].string()); produceCat[t] = std::string(a["category"].string());
            } else if (k == "place")
                places.push_back(PlaceC{std::string(a["type"].string()), std::string(a["id"].string()),
                                        std::string(a["category"].string()), static_cast<int>(a["x"].integer()),
                                        static_cast<int>(a["y"].integer())});
            else if (k == "deploy") deployId[std::string(a["unit"].string())] = std::string(a["id"].string());
            else if (k == "capture") capt[std::string(a["unit"].string()) + ">" + std::string(a["target"].string())] = std::string(a["id"].string());
            else if (k == "unload") unloadId[std::string(a["unit"].string())] = std::string(a["id"].string());
            else if (k == "repair") repairId[std::string(a["unit"].string())] = std::string(a["id"].string());
            else if (k == "cancel") cancelId[std::string(a["category"].string())] = std::string(a["id"].string());
            else if (k == "resume") resumeId[std::string(a["category"].string())] = std::string(a["id"].string());
        }
    }

    // ------------------------------------------------------------- init
    void init() {
        Cell s;
        for (auto& u : units) if (isMcvT(u.type)) { s = Cell{u.x, u.y}; break; }
        if (!s.ok()) for (auto& b : blds) if (b.type == "NACNST") { s = Cell{b.x + 1, b.y + 1}; break; }
        if (!s.ok()) {
            if (!units.empty()) s = Cell{units[0].x, units[0].y};
            else if (!blds.empty()) s = Cell{blds[0].x, blds[0].y};
            else return;
        }
        inited = true; start = s; base = s;
        std::string mname(cache.info()["map"]["name"].string());
        std::string mid(cache.info()["mode"]["id"].string());
        for (const auto* m : mapdata::all_maps) if (ieq(m->name, mname)) map = m;
        if (!map) {   // fall back: identify by start cell
            for (const auto* m : mapdata::all_maps)
                for (int i = 0; i < m->nstarts; ++i)
                    if (cheb(m->starts[i].x, m->starts[i].y, s.x, s.y) <= 1) map = m;
        }
        if (mid == "battle") mode = M_BATTLE; else if (mid == "meatgrind") mode = M_MEAT;
        else if (mid == "navalwar") mode = M_NAVAL; else if (mid == "megawealth") mode = M_MW;
        else if (map == &mapdata::map_meatgrind) mode = M_MEAT; else if (map == &mapdata::map_navalwar) mode = M_NAVAL;
        else if (map == &mapdata::map_megawealth) mode = M_MW; else mode = M_BATTLE;
        loadMap();
        island = false;
        if (map) {
            double cx = 0, cy = 0; int best = 1 << 30;
            for (int i = 0; i < map->nstarts; ++i) {
                cx += map->starts[i].x; cy += map->starts[i].y;
                int d = cheb(map->starts[i].x, map->starts[i].y, s.x, s.y);
                if (d < best) { best = d; myIdx = i; }
            }
            cx /= map->nstarts; cy /= map->nstarts;
            int partner = -1;
            if (map == &mapdata::map_battle) { if (myIdx == 0) partner = 6; else if (myIdx == 6) partner = 0; }
            double mx = 2 * cx - s.x, my = 2 * cy - s.y;
            std::vector<std::pair<double, int>> order;
            for (int i = 0; i < map->nstarts; ++i) {
                if (i == myIdx) continue;
                double d = edist(map->starts[i].x, map->starts[i].y, mx, my);
                if (i == partner) d = -1;
                order.push_back({d, i});
            }
            std::sort(order.begin(), order.end());
            for (auto& o : order) cands.push_back(Cell{map->starts[o.second].x, map->starts[o.second].y});
            homeComp = lcompAt(s.x, s.y);
            if (homeComp < 0) { Cell c = nearestLand(s.x, s.y, -1, 5); if (c.ok()) homeComp = lcompAt(c.x, c.y); }
            if (!cands.empty()) {
                Cell c = nearestLand(cands[0].x, cands[0].y, -1, 5);
                island = c.ok() && lcompAt(c.x, c.y) != homeComp;
            }
            for (int y = s.y - 28; y <= s.y + 28; ++y) for (int x = s.x - 28; x <= s.x + 28; ++x)
                if (kindAt(x, y) == 5) oreNear.push_back(Cell{x, y});
        } else {
            int W = static_cast<int>(cache.info()["map"]["width"].integer(0)), H = static_cast<int>(cache.info()["map"]["height"].integer(0));
            int c = (W > 0 && H > 0) ? (W + H) / 2 : 100;
            cands.push_back(Cell{std::clamp(2 * c - s.x, 5, 500), std::clamp(2 * c - s.y, 5, 500)});
        }
        if (mode == M_NAVAL || mode == M_MW) { if (map) { /* island flag from map */ } }
        checked.assign(cands.size(), 0);
        if (island && !kind.empty()) {
            for (int y = s.y - 45; y <= s.y + 45; ++y) for (int x = s.x - 45; x <= s.x + 45; ++x) {
                bool ok = true;
                for (int dy = 0; dy < 4 && ok; ++dy) for (int dx = 0; dx < 4; ++dx) if (kindAt(x + dx, y + dy) != 2) { ok = false; break; }
                if (!ok) continue;
                int wc = wcompAt(x, y);
                if (wc < 0 || wc >= static_cast<int>(wsize.size()) || wsize[wc] < 400) continue;
                yardSpots.push_back(Cell{x, y});
            }
        }
        computeRally();
    }
    void computeRally() {
        Cell g = enemyGuess();
        double dx = g.x - base.x, dy = g.y - base.y, n = std::sqrt(dx * dx + dy * dy);
        if (n < 1) n = 1;
        int rx = base.x + static_cast<int>(std::lround(dx / n * 9)), ry = base.y + static_cast<int>(std::lround(dy / n * 9));
        Cell c = nearestFree(rx, ry, homeComp, 8);
        if (!c.ok()) c = nearestLand(rx, ry, homeComp, 8);
        rally = c.ok() ? c : base;
    }

    // ------------------------------------------------------------- macro
    void doDeploy() {
        if (cntB("NACNST") > 0) return;
        for (auto& u : units) {
            if (!isMcvT(u.type)) continue;
            auto it = deployId.find(u.id);
            if (it != deployId.end()) cmd(u, "deploy", it->second, 4);
        }
    }
    bool choosePlace(const std::string& type, const std::string& cat) {
        const PlaceC* best = nullptr; double bs = 1e18;
        int w, h; foundation(type, w, h);
        Cell g = enemyGuess();
        double dx = g.x - base.x, dy = g.y - base.y, n = std::sqrt(dx * dx + dy * dy);
        if (n < 1) n = 1;
        dx /= n; dy /= n;
        bool defense = (cat == "defense");
        bool walk = island && cntB("NAYARD") == 0 && ((!yardReach() && (type == "NAPOWR" || type == "NAHAND")) || (yardStone && type == "NAPOWR"));
        for (auto& p : places) {
            if (p.type != type) continue;
            double cx = p.x + (w - 1) / 2.0, cy = p.y + (h - 1) / 2.0;
            double s = 0;
            if (type == "NAREFN") {
                double md = 1e9;
                for (auto& o : oreNear) md = std::min(md, edist(cx, cy, o.x, o.y));
                if (md > 1e8) md = edist(cx, cy, base.x, base.y);
                s = md * 2 + edist(cx, cy, base.x, base.y) * 0.3;
            } else if (type == "NAYARD") {
                int wc = wcompAt(p.x + 1, p.y + 1);
                s = edist(cx, cy, base.x, base.y) - edist(cx, cy, base.x + dx * 10, base.y + dy * 10) * 0.0;
                if (wc >= 0 && wc < static_cast<int>(wsize.size()) && wsize[wc] < 400) s += 1000;
            } else if (defense) {
                s = edist(cx, cy, base.x + dx * 7, base.y + dy * 7);
            } else if (walk) {
                s = yardDist(p.x, p.y) * 20.0 + edist(cx, cy, base.x, base.y) * 0.1;
            } else {
                s = edist(cx, cy, base.x + dx * 2, base.y + dy * 2);
                for (auto& o : oreNear) if (cheb(static_cast<int>(cx), static_cast<int>(cy), o.x, o.y) <= 3) { s += 6; break; }
            }
            if (!defense)
                for (auto& b : blds) {
                    int bw, bh; foundation(b.type, bw, bh);
                    if (p.x - 1 < b.x + bw && b.x < p.x + w + 1 && p.y - 1 < b.y + bh && b.y < p.y + h + 1) s += 2.5;
                }
            if (s < bs) { bs = s; best = &p; }
        }
        if (!best) return false;
        if (!ob.lane(cat, best->id)) return false;
        if (walk && yardStone && type == "NAPOWR") { yardStone = false; stones++; }
        return true;
    }
    void doQueue(const std::string& cat, bool isMain) {
        auto it = prods.find(cat);
        if (it != prods.end()) {
            const Prod& p = it->second;
            if (p.state == "ready") {
                if (choosePlace(p.type, cat)) { if (isMain) readyWait = 0; }
                else if (isMain && p.type == "NAYARD" && stones < 3 && ++readyWait > 10) {
                    auto c = cancelId.find(cat);
                    if (c != cancelId.end()) { ob.lane(cat, c->second); yardStone = true; readyWait = 0; }
                }
                else if (isMain && ++readyWait > 60) {
                    auto c = cancelId.find(cat);
                    if (c != cancelId.end()) { ob.lane(cat, c->second); blacklist[p.type] = frame + (p.type == "NAYARD" ? 1500 : 4000); readyWait = 0; }
                }
            } else if (p.state != "building") {
                auto r = resumeId.find(cat);
                if (r != resumeId.end()) ob.lane(cat, r->second);
            }
            return;
        }
        std::string t = isMain ? nextBuilding() : nextDefense();
        if (!t.empty()) produce(t);
    }
    int oilOwned() const { return cntB("CAOILD"); }
    std::string nextBuilding() {
        if (cntB("NACNST") == 0) return {};
        int np = cntB("NAPOWR"), nh = cntB("NAHAND"), nr = cntB("NAREFN"), nw = cntB("NAWEAP"), nrad = cntB("NARADR"),
            ny = cntB("NAYARD"), nt = cntB("NATECH");
        std::string want;
        if (np == 0) want = "NAPOWR";
        else if (nh == 0) want = "NAHAND";
        else if (yardStone && ny == 0 && can("NAPOWR")) return "NAPOWR";
        else if (mode == M_MW) {
            if (ny == 0 && (cntU("SAPC") < 2 || credits > 3000)) want = "NAYARD";
            else if (nw == 0 && (engJobStarted || credits > 6000 || ny == 0)) want = "NAWEAP";
            else if (oilOwned() >= 3 && credits > 4000 && nrad == 0 && nw > 0) want = "NARADR";
            else if (oilOwned() >= 3 && credits > 4000 && nrad > 0 && nt == 0) want = "NATECH";
            else if (nw == 1 && oilOwned() >= 3 && credits > 3000) want = "NAWEAP";
        } else if (mode == M_NAVAL) {
            if (nr == 0) want = "NAREFN";
            else if (nw == 0) want = "NAWEAP";
            else if (nrad == 0) want = "NARADR";
            else if (ny == 0) want = "NAYARD";
            else if (nr < 2) want = "NAREFN";
            else if (nt == 0 && credits > 2500 && frame > 6000) want = "NATECH";
            else if (nr < 3 && frame > 16000) want = "NAREFN";
        } else {
             if (nr == 0) want = "NAREFN";
            else if (nw == 0) want = "NAWEAP";
            // Build 2nd barracks EARLY to match E2 flood strategy
            else if (nh < 2 && nw > 0 && frame < 7000 && credits > 1500) want = "NAHAND";
            // Rush NARADR for Tesla coils to counter E2 flood (battle mode only - meatgrind bans TESLA)
            else if (mode == M_BATTLE && nrad == 0 && nr >= 1 && credits > 1500) want = "NARADR";
            else if (nr < 2) want = "NAREFN";
            else if (nr < 3 && frame > 5200) want = "NAREFN";
            else if (nrad == 0) want = "NARADR";
            else if (nw < 2 && credits > 2500) want = "NAWEAP";
            else if (nr < 4 && frame > 14000) want = "NAREFN";
            else if (mode == M_BATTLE && nt == 0 && credits > 3500 && frame > 12000) want = "NATECH";
            else if (nw < 3 && credits > 6000) want = "NAWEAP";
        }
        if (want == "NAYARD") {
            if (!yardReach()) want = "NAPOWR";   // stepping stone towards the water
            else if (!yardOk()) {                // water not scouted yet: continue with the next item meanwhile
                want.clear();
                if (mode == M_NAVAL && nw == 0 && can("NAWEAP")) want = "NAWEAP";
                else if (mode == M_NAVAL && nr < 2) want = "NAREFN";
            }
        }
        if (!want.empty() && !can(want)) want.clear();
        int need = want.empty() ? 0 : drainOf(want);
        if (np > 0 && (pOut - pDrain - need < 0 || pOut - pDrain < 20)) {
            if (can("NANRCT")) return "NANRCT";
            if (can("NAPOWR")) return "NAPOWR";
        }
        return want;
    }
    std::string nextDefense() {
        if (cntB("NAHAND") == 0) return {};
        bool threatened = frame - lastThreatFrame < 1500;
        if (airSeen && cntB("NAFLAK") < 2 && credits > 1200 && can("NAFLAK")) return "NAFLAK";
        // Build Tesla coils in battle mode as main E2-counter (requires NARADR, 75 power each)
        if (!island && mode == M_BATTLE && cntB("NARADR") > 0 && cntB("TESLA") < 2 && pOut - pDrain >= 75 && credits > 1500 && can("TESLA")) return "TESLA";
        // Build 1 early sentry gun in land modes once we have some credits, but don't starve the economy
        if (!island && cntB("NALASR") < 1 && credits > 1500 && can("NALASR")) return "NALASR";
        if (!island && threatened && credits > 1500) {
            if (can("TESLA") && cntB("TESLA") < 2 && pOut - pDrain >= 75) return "TESLA";
            if (can("NALASR") && cntB("NALASR") < 4) return "NALASR";
        }
        // Add second sentry gun once economy is established
        if (!island && cntB("NALASR") < 2 && cntB("NAREFN") > 0 && credits > 1000 && can("NALASR")) return "NALASR";
        // Island mode: sentry guns for home defense against enemy landings
        if (island && cntB("NALASR") < 2 && frame < 8000 && credits > 600 && can("NALASR")) return "NALASR";
        return {};
    }
    int tanksAlive() const { return cntU("HTNK") + cntU("TTNK") + cntU("APOC") + cntU("HTK"); }
    void doInfantry() {
        if (cntB("NAHAND") == 0 || busy("infantry")) return;
        // engineers for oil
        int wantEng = 0;
        if (map && mode == M_NAVAL) {
            for (int i = 0; i < map->nder; ++i) {
                Cell c = nearestLand(map->derricks[i].x, map->derricks[i].y, -1, 3);
                if (c.ok() && lcompAt(c.x, c.y) == homeComp) wantEng++;
            }
        } else if (map && mode == M_MW) wantEng = cntB("NAYARD") > 0 ? 6 : 0;
        if (madeOf("DOG") < 1 && can("DOG")) { produce("DOG"); return; }
        if (madeOf("SENGINEER") < wantEng && can("SENGINEER")) { produce("SENGINEER"); return; }
        int nE2 = cntU("E2"), nT = tanksAlive();
        int cap;
        if (mode == M_MW) cap = 2;
        else if (mode == M_NAVAL) cap = 6;
        else cap = cntB("NAWEAP") == 0 ? 10 : std::min(40, 8 + 2 * nT);
        if (!island && credits > 5000 && cntB("NAWEAP") > 0 && frame > 6000) cap = 50;
        if (nE2 < cap && credits >= (cntB("NAWEAP") ? 500 : 150) && can("E2")) produce("E2");
    }
    void doVehicles() {
        if (cntB("NAWEAP") == 0 || busy("vehicle")) return;
        int nr = cntB("NAREFN"), harv = cntU("HARV");
        int targetH = nr >= 3 ? 6 : nr == 2 ? 4 : nr == 1 ? 2 : 0;
        if (mode == M_MW) targetH = 0;
        if (harv < targetH && can("HARV") && (tanksAlive() >= 2 || harv < nr)) { produce("HARV"); return; }
        if (credits < 250) return;
        if (mode == M_MW && !engJobStarted) {   // oil first: keep money for the yard, the transport and the engineers
            int reserve = std::max(0, 6 - madeOf("SENGINEER")) * 500 + (madeOf("SAPC") == 0 ? 900 : 0) + (cntB("NAYARD") == 0 ? 1000 : 0);
            if (credits - 900 < reserve) return;
        }
        if (airSeen && cntU("HTK") < 2 + (cntU("HTNK") + cntU("TTNK") + cntU("APOC")) / 5 && can("HTK")) { produce("HTK"); return; }
        if (mode == M_NAVAL) {
            if (can("TTNK")) produce("TTNK");
            return;
        }
        if (can("APOC") && credits > 2200) { produce("APOC"); return; }
        if (can("HTNK")) { produce("HTNK"); return; }
        if (can("TTNK")) { produce("TTNK"); return; }
    }
    void doNaval() {
        if (cntB("NAYARD") == 0 || !island) return;
        int sapc = cntU("SAPC");
        // Always keep enough transports so there is idle loading capacity while others are in transit
        int wantSapc = 3;
        if (mode == M_MW) wantSapc = oilOwned() >= 3 ? 3 : 2;
        if (tanksAlive() >= 10) wantSapc = 4;
        if (tanksAlive() >= 18) wantSapc = 5;
        if (sapc < wantSapc && can("SAPC")) { produce("SAPC"); return; }
        // Build subs proactively in naval/MW for sea control, and DREDs for bombardment
        if (can("SUB") && cntU("SUB") < 2 + cntU("DRED") && credits > 1200) { produce("SUB"); return; }
        if (can("DRED") && cntB("NATECH") > 0 && credits > 2000) { produce("DRED"); return; }
        if (navalSeen && cntU("HYD") < 2 && credits > 800 && can("HYD")) { produce("HYD"); return; }
    }
    void doRepair() {
        for (auto& b : blds) {
            if (b.hp >= 95) { repairing.erase(b.id); continue; }
            if (b.hp < 65 && credits > 600 && !repairing.count(b.id)) {
                auto it = repairId.find(b.id);
                if (it != repairId.end() && ob.unit(b.id, it->second)) repairing.insert(b.id);
            }
        }
    }

    // ------------------------------------------------------------- intel
    void updateIntel() {
        for (auto& b : blds) if (b.type == "NACNST") { base = Cell{b.x + 1, b.y + 1}; break; }
        const Unit* cn = nullptr; const Unit* anyB = nullptr;
        for (auto& e : enemies) {
            if (e.isB) {
                if (!anyB) anyB = &e;
                if (e.type.size() >= 4 && e.type.substr(e.type.size() - 4) == "CNST") cn = &e;
            } else {
                if (isAirT(e.type)) airSeen = true;
                if (isNavalT(e.type)) navalSeen = true;
            }
        }
        if (cn) { baseKnown = true; enemyBase = Cell{cn->x + 1, cn->y + 1}; }
        else if (anyB) {
            if (!baseKnown || tick % 20 == 0) { baseKnown = true; enemyBase = Cell{anyB->x, anyB->y}; }
        } else if (baseKnown) {
            // base lost from sight: if one of ours stands there and nothing is left, forget it
            for (auto& u : units) if (cheb(u.x, u.y, enemyBase.x, enemyBase.y) <= 5) { baseKnown = false; break; }
        }
        for (size_t i = 0; i < cands.size(); ++i) {
            if (checked[i]) continue;
            bool near = false;
            for (auto& u : units) if (cheb(u.x, u.y, cands[i].x, cands[i].y) <= 6) { near = true; break; }
            if (!near) continue;
            bool found = false;
            for (auto& e : enemies) if (e.isB && cheb(e.x, e.y, cands[i].x, cands[i].y) <= 16) { found = true; break; }
            if (!found) checked[i] = 1;
        }
        if (tick % 16 == 0) computeRally();
    }
    Cell exploreTarget(const Value& view, int cx, int cy, int comp) {
        if (exploreT.ok() && tick - exploreTick < 40) return exploreT;
        buildExplored(view);
        Cell best; double bd = 1e18;
        if (!kind.empty()) {
            for (int y = 2; y < GS; y += 4) for (int x = 2; x < GS; x += 4) {
                if (!landAt(x, y) || explored[y * GS + x]) continue;
                if (comp >= 0 && lcompAt(x, y) != comp) continue;
                double d = edist(x, y, cx, cy);
                if (d < bd) { bd = d; best = Cell{x, y}; }
            }
        }
        if (!best.ok()) {   // everything explored: re-check candidate starts
            std::fill(checked.begin(), checked.end(), 0);
            best = cands.empty() ? base : cands[static_cast<size_t>(tick / 60) % cands.size()];
        }
        exploreT = best; exploreTick = tick;
        return best;
    }

    // ------------------------------------------------------------- engineers / transports (island maps)
    bool derrickMine(Cell d) const {
        for (auto& b : blds) if (b.type == "CAOILD" && cheb(b.x, b.y, d.x, d.y) <= 1) return true;
        return false;
    }
    void doEngineers() {
        if (!map) return;
        std::unordered_set<int> claimed;
        for (auto& u : units) {
            if (!isEngT(u.type) || assigned.count(u.id)) continue;
            int comp = lcompAt(u.x, u.y);
            int bi = -1; double bd = 1e18;
            for (int i = 0; i < map->nder; ++i) {
                Cell d{map->derricks[i].x, map->derricks[i].y};
                if (claimed.count(i) || derrickMine(d)) continue;
                Cell l = nearestLand(d.x, d.y, -1, 3);
                if (!l.ok() || lcompAt(l.x, l.y) != comp) continue;
                double dd = edist(u.x, u.y, d.x, d.y);
                if (dd < bd) { bd = dd; bi = i; }
            }
            if (bi < 0) {
                if (comp == homeComp && dock.ok() && cheb(u.x, u.y, dock.x, dock.y) > 3) marchTo(u, dock, "E", false);
                continue;
            }
            claimed.insert(bi);
            Cell d{map->derricks[bi].x, map->derricks[bi].y};
            bool done = false;
            for (auto& nb : neutrals) {
                if (cheb(nb.x, nb.y, d.x, d.y) > 1) continue;
                auto it = capt.find(u.id + ">" + nb.id);
                if (it != capt.end()) { cmd(u, "C" + nb.id, it->second, 8); done = true; }
                break;
            }
            if (!done) {
                for (auto& e : enemies) {
                    if (!e.isB || cheb(e.x, e.y, d.x, d.y) > 1) continue;
                    auto it = capt.find(u.id + ">" + e.id);
                    if (it != capt.end()) { cmd(u, "C" + e.id, it->second, 8); done = true; }
                    break;
                }
            }
            if (!done) {
                Cell adj = d;
                const int ox[4] = {-1, 2, 0, 1}, oy[4] = {0, 1, -1, 2};
                for (int k = 0; k < 4; ++k) if (landAt(d.x + ox[k], d.y + oy[k])) { adj = Cell{d.x + ox[k], d.y + oy[k]}; break; }
                marchTo(u, adj, "E", false);
            }
        }
    }
    void computeDock() {
        const Unit* yard = nullptr;
        for (auto& b : blds) if (b.type == "NAYARD") { yard = &b; break; }
        if (dock.ok() || !yard) return;
        // land cell of the home island closest to the yard, not inside a building
        Cell best; double bd = 1e18;
        buildLive();
        for (int y = yard->y - 9; y <= yard->y + 12; ++y) for (int x = yard->x - 9; x <= yard->x + 12; ++x) {
            if (!landAt(x, y) || lcompAt(x, y) != homeComp) continue;
            if (freeAt(x, y) != 1) continue;
            bool blocked = false;
            for (auto& b : blds) {
                int bw, bh; foundation(b.type, bw, bh);
                if (x >= b.x - 2 && x <= b.x + bw + 1 && y >= b.y - 2 && y <= b.y + bh + 1) { blocked = true; break; }
            }
            if (blocked) continue;
            // require some open land around for boarding units
            int open = 0;
            for (int dy = -2; dy <= 2; ++dy) for (int dx = -2; dx <= 2; ++dx) if (landAt(x + dx, y + dy) && freeAt(x + dx, y + dy) == 1) open++;
            if (open < 15) continue;
            double d = edist(x, y, yard->x + 1.5, yard->y + 1.5);
            if (d < bd) { bd = d; best = Cell{x, y}; }
        }
        dock = best.ok() ? best : rally;
    }
    std::vector<Cell> landList; Cell landListFor; int landListMin = -1;
    const std::vector<Cell>& landings(Cell target, int dmin) {
        if (landListFor.x == target.x && landListFor.y == target.y && landListMin == dmin && !landList.empty()) return landList;
        landListFor = target; landListMin = dmin; landList.clear();
        auto d = bfsLand(target.x, target.y, 60);
        std::vector<std::pair<double, int>> sc;
        for (int pass = 0; pass < 2 && sc.empty(); ++pass)
            for (int y = std::max(1, target.y - 62); y <= std::min(GS - 2, target.y + 62); ++y)
                for (int x = std::max(1, target.x - 62); x <= std::min(GS - 2, target.x + 62); ++x) {
                    int v = d[y * GS + x];
                    if (v < dmin) continue;
                    int rr = pass == 0 ? 2 : 4;
                    bool water = false;
                    for (int dy = -rr; dy <= rr && !water; ++dy) for (int dx = -rr; dx <= rr; ++dx) {
                        int k = kindAt(x + dx, y + dy);
                        if (k == 2 || k == 6) { water = true; break; }
                    }
                    if (!water) continue;
                    int open = 0;
                    for (int dy = -1; dy <= 1; ++dy) for (int dx = -1; dx <= 1; ++dx) if (landAt(x + dx, y + dy)) open++;
                    if (open < 7) continue;
                    sc.push_back({v * 1.0 + edist(x, y, base.x, base.y) * 0.35, y * GS + x});
                }
        std::sort(sc.begin(), sc.end());
        for (auto& pr : sc) {
            Cell c{pr.second % GS, pr.second / GS};
            bool farEnough = true;
            for (auto& o : landList) if (cheb(o.x, o.y, c.x, c.y) < 5) { farEnough = false; break; }
            if (!farEnough) continue;
            landList.push_back(c);
            if (landList.size() >= 10) break;
        }
        if (landList.empty()) landList.push_back(target);
        return landList;
    }
    Cell pickLanding(Cell target, int dmin, int) { return landings(target, dmin)[0]; }
    Cell derrickLanding() {
        // nearest not-owned derrick that is not on the home island
        int bi = -1; double bd = 1e18;
        std::map<int, int> perComp;
        for (int i = 0; i < map->nder; ++i) {
            Cell d{map->derricks[i].x, map->derricks[i].y};
            if (derrickMine(d)) continue;
            Cell l = nearestLand(d.x, d.y, -1, 3);
            if (!l.ok() || lcompAt(l.x, l.y) == homeComp) continue;
            perComp[lcompAt(l.x, l.y)]++;
        }
        int bestComp = -1, bestCnt = 0;
        for (auto& kv : perComp) if (kv.second > bestCnt) { bestCnt = kv.second; bestComp = kv.first; }
        for (int i = 0; i < map->nder; ++i) {
            Cell d{map->derricks[i].x, map->derricks[i].y};
            if (derrickMine(d)) continue;
            Cell l = nearestLand(d.x, d.y, -1, 3);
            if (!l.ok() || lcompAt(l.x, l.y) != bestComp) continue;
            double dd = edist(base.x, base.y, d.x, d.y);
            if (dd < bd) { bd = dd; bi = i; }
        }
        if (bi < 0) return Cell{};
        return Cell{map->derricks[bi].x, map->derricks[bi].y};
    }
    bool isTank(const Unit& u) const { return u.type == "HTNK" || u.type == "TTNK" || u.type == "APOC"; }
    void doTransports() {
        if (!island || !map) return;
        computeDock();
        if (!dock.ok()) return;
        // drop dead transports / stale assignments
        std::unordered_set<std::string> alive;
        for (auto& u : units) alive.insert(u.id);
        assigned.clear();
        for (auto it = trans.begin(); it != trans.end();) {
            if (!alive.count(it->first)) { it = trans.erase(it); continue; }
            // State 1 (loading): cargo is managed by the loading loop, needs to be in assigned so other transports don't double-pick
            // States 2/3/4 (in transit / abroad): mark cargo as assigned so army doesn't override
            if (it->second.state == 1 || it->second.state >= 2) for (auto& c : it->second.cargo) assigned.insert(c);
            ++it;
        }
        std::vector<const Unit*> idle;
        for (auto& u : units) {
            if (u.type != "SAPC") continue;
            Transport& t = trans[u.id];
            int occ = std::max(u.occ, u.npass);
            if (t.state == 0) {
                if (occ > 0) { t.state = 2; t.job = 2; t.target = enemyGuess(); t.dmin = 6; t.dest = pickLanding(t.target, 6, 0); t.since = tick; continue; }
                int dd = cheb(u.x, u.y, dock.x, dock.y);
                Mem& m0 = mem[u.id];
                if (!u.moving) m0.idle++; else m0.idle = 0;
                if (dd <= 3 || (dd <= 7 && m0.idle >= 3)) idle.push_back(&u);
                else marchTo(u, dock, "T", false);
            } else if (t.state == 1) {
                int waiting = 0;
                for (auto& c : t.cargo) {
                    if (!alive.count(c)) continue;
                    waiting++;
                    for (auto& cu : units) if (cu.id == c) {
                        int distToDock = cheb(cu.x, cu.y, dock.x, dock.y);  // near dock = near SAPC
                        if (distToDock <= 4) {
                            // close enough to board
                            std::string boardReq = "r:" + std::to_string(tick) + ":board:" + cu.id + ":" + u.id;
                            Mem& m = mem[cu.id];
                            std::string key = "B" + u.id;
                            if (m.lastKey != key || tick - m.lastTick >= 8) {
                                if (ob.room(boardReq)) { ob.out.push_back(boardReq); ob.usedUnit.insert(cu.id); ob.bytes += boardReq.size() + 3; m.lastKey = key; m.lastTick = tick; }
                            } else { ob.usedUnit.insert(cu.id); }  // block army from overriding
                        } else {
                            // too far from SAPC - march the tank toward the DOCK (land cell) where SAPC will board
                            std::string key = "ToDock" + std::to_string(dock.x) + "," + std::to_string(dock.y);
                            std::string ord = moveOrder(cu, dock.x, dock.y, false);  // march to dock (guaranteed land)
                            Mem& m = mem[cu.id];
                            bool needMove = !cu.moving || cheb(cu.x, cu.y, dock.x, dock.y) > 3;
                            if (needMove && (m.lastKey != key || tick - m.lastTick >= 8) && !ord.empty() && ob.room(ord)) {
                                ob.out.push_back(ord); ob.usedUnit.insert(cu.id); ob.bytes += ord.size() + 3;
                                m.lastKey = key; m.lastTick = tick;
                            } else {
                                ob.usedUnit.insert(cu.id);  // block army from overriding
                            }
                        }
                        break;
                    }
                }
                if (cheb(u.x, u.y, dock.x, dock.y) > 2) marchTo(u, dock, "T", false);   // must sit on the dock cell (land) to board
                bool timeout = tick - t.since > 150;
                if ((waiting == 0 && occ > 0) || (timeout && occ > 0)) { t.state = 2; t.since = tick; t.cargo.clear(); }
                else if (timeout || (waiting == 0 && occ <= 0 && tick - t.since > 12)) { t.state = 0; t.cargo.clear(); }
            } else if (t.state == 2) {
                marchTo(u, t.dest, "S", false);
                Mem& m = mem[u.id];
                if (!u.moving) m.idle++; else m.idle = 0;
                int d = cheb(u.x, u.y, t.dest.x, t.dest.y);
                int uc = lcompAt(u.x, u.y);
                if (d <= 1 || (d <= 5 && m.idle >= 4) || (m.idle >= 8 && uc >= 0 && uc != homeComp)) {
                    t.state = 3; t.since = tick; t.noUnload = 0;
                } else if (m.idle >= 10 && t.target.ok()) {   // cannot path there: try the next landing spot
                    const auto& ll = landings(t.target, t.dmin);
                    t.tries++; t.dest = ll[static_cast<size_t>(t.tries) % ll.size()]; m.idle = 0; m.lastKey.clear();
                }
                if (occ == 0) { t.state = 4; t.since = tick; }
            } else if (t.state == 3) {
                if (occ <= 0) { t.state = 4; t.since = tick; if (t.job == 1) engJobDone = true; continue; }
                auto it = unloadId.find(u.id);
                if (it != unloadId.end()) {
                    // unload is available here - keep trying until units leave
                    cmd(u, "U", it->second, 6); t.noUnload = 0;
                } else if (++t.noUnload > 20) {
                    // engine won't let us unload here (e.g. wrong terrain) - try next landing spot
                    t.noUnload = 0; t.tries++;
                    if (t.target.ok()) {
                        const auto& ll = landings(t.target, t.dmin);
                        t.dest = ll[static_cast<size_t>(t.tries) % ll.size()]; t.state = 2; mem[u.id].idle = 0; mem[u.id].lastKey.clear();
                    } else {
                        Cell c = nearestLand(u.x + (t.tries % 3) - 1, u.y + ((t.tries / 3) % 3) - 1, -1, 4);
                        if (c.ok()) { t.dest = c; t.state = 2; mem[u.id].idle = 0; }
                    }
                }
            } else if (t.state == 4) {
                marchTo(u, dock, "T", false);
                Mem& m4 = mem[u.id];
                if (!u.moving) m4.idle++; else m4.idle = 0;
                int dd = cheb(u.x, u.y, dock.x, dock.y);
                if (dd <= 3 || (dd <= 7 && m4.idle >= 3)) { t.state = 0; t.job = 0; }
            }
        }
        if (idle.empty()) return;
        // job 1: megawealth oil engineers
        std::vector<const Unit*> engs, tanks, inf;
        for (auto& u : units) {
            if (assigned.count(u.id) || lcompAt(u.x, u.y) != homeComp) continue;
            if (isEngT(u.type)) engs.push_back(&u);
            else if (isTank(u)) tanks.push_back(&u);
            else if (u.type == "E2" || u.type == "SHK") inf.push_back(&u);
        }
        size_t ii = 0;
        if (mode == M_MW && !engs.empty()) {
            Cell dl = derrickLanding();
            int pending = busy("infantry") && prods["infantry"].type == "SENGINEER" ? 1 : 0;
            bool allMade = madeOf("SENGINEER") >= 6 && !pending;
            if (firstEngTick < 0) firstEngTick = tick;
            bool stalled = tick - firstEngTick > 260 || (credits < 450 && tick - firstEngTick > 60);
            if (dl.ok() && (allMade || static_cast<int>(engs.size()) >= 6 || stalled)) {
                engJobStarted = true; firstEngTick = -1;
                Transport& t = trans[idle[ii]->id];
                t.state = 1; t.job = 1; t.since = tick; t.target = dl; t.dmin = 2; t.tries = 0; t.dest = pickLanding(dl, 2, 0); t.cargo.clear();
                for (auto* e : engs) { if (t.cargo.size() >= 12) break; t.cargo.push_back(e->id); assigned.insert(e->id); }
                ii++;
            } else if (dl.ok()) return;   // wait for the engineers before using the transport for anything else
        }
        // job 2: assault waves (4 tanks per transport)
        size_t freeT = idle.size() - ii;
        size_t loads = std::min(freeT, (tanks.size() + 2) / 3);
        size_t needLoads = 1;  // launch as soon as 1 transport is loaded (don't wait for 2)
        if (loads < needLoads) return;
        Cell tgt = enemyGuess();
        Cell land = pickLanding(tgt, 6, 0);
        std::sort(tanks.begin(), tanks.end(), [&](const Unit* a, const Unit* b) {
            return cheb(a->x, a->y, dock.x, dock.y) < cheb(b->x, b->y, dock.x, dock.y); });
        size_t ti = 0;
        for (size_t k = 0; k < loads; ++k, ++ii) {
            Transport& t = trans[idle[ii]->id];
            t.state = 1; t.job = 2; t.since = tick; t.target = tgt; t.dmin = 6; t.tries = 0; t.dest = land; t.cargo.clear();
            for (int j = 0; j < 4 && ti < tanks.size(); ++j, ++ti) { t.cargo.push_back(tanks[ti]->id); assigned.insert(tanks[ti]->id); }
        }
        launchFrame = frame;
    }

    // ------------------------------------------------------------- army
    bool isArmy(const Unit& u) const {
        if (u.cat != "infantry" && u.cat != "vehicle") return false;
        if (isHarvT(u.type) || isMcvT(u.type) || isEngT(u.type) || isTransportT(u.type) || isNavalT(u.type)) return false;
        if (u.type == "DOG") return false;
        return true;
    }
    void doScout() {
        if (island) {
            if (cntB("NAYARD") > 0 || yardOk() || !yardScoutT.ok()) return;
            const Unit* sc = nullptr;
            for (auto& u : units) if (u.type == "DOG") { sc = &u; break; }
            if (!sc) for (auto& u : units) if (u.type == "E2") { sc = &u; break; }
            if (sc) { assigned.insert(sc->id); marchTo(*sc, yardScoutT, "Y", false); }
            return;
        }
        for (auto& u : units) {
            if (u.type != "DOG") continue;
            if (baseKnown) { if (cheb(u.x, u.y, base.x, base.y) > 8) marchTo(u, base, "H", false); continue; }
            Cell t;
            for (size_t i = 0; i < cands.size(); ++i) if (!checked[i]) { t = cands[i]; break; }
            if (t.ok()) marchTo(u, t, "X", false);
        }
    }
    void doArmy(const Value& view) {
        std::vector<const Unit*> army;
        for (auto& u : units) if (isArmy(u) && !assigned.count(u.id)) army.push_back(&u);
        // threats near own buildings
        Cell threat; double threatVal = 0; int td = 1 << 30;
        for (auto& e : enemies) {
            if (e.isB) continue;
            int md = 1 << 30;
            for (auto& b : blds) md = std::min(md, cheb(e.x, e.y, b.x + 1, b.y + 1));
            if (md > 13) continue;
            threatVal += priceOf(e.type);
            int d = cheb(e.x, e.y, base.x, base.y);
            if (d < td) { td = d; threat = Cell{e.x, e.y}; }
        }
        if (threat.ok()) lastThreatFrame = frame;
        double total = 0, homeVal = 0, fieldVal = 0; int waiting = 0; double waitingVal = 0;
        double fx = 0, fy = 0; int fn = 0;
        auto abroad = [&](const Unit& u) {
            if (island) { int c = lcompAt(u.x, u.y); return c >= 0 && c != homeComp; }
            return mem[u.id].released;
        };
        for (auto* u : army) {
            double v = priceOf(u->type);
            total += v;
            if (abroad(*u)) { fieldVal += v; fx += u->x; fy += u->y; fn++; }
            else {
                homeVal += v;
                if (cheb(u->x, u->y, rally.x, rally.y) <= 9) { waiting++; waitingVal += v; }
            }
        }
        Cell fc = fn ? Cell{static_cast<int>(fx / fn), static_cast<int>(fy / fn)} : rally;
        // objective for the field army
        Cell objective;
        {
            double bd = 1e18;
            for (auto& e : enemies) {
                if (!e.isB) continue;
                if (island) {   // only buildings reachable on the island we stand on
                    Cell l = nearestLand(e.x, e.y, -1, 3);
                    if (fn && l.ok() && lcompAt(l.x, l.y) != lcompAt(fc.x, fc.y) && lcompAt(fc.x, fc.y) >= 0) continue;
                }
                double d = edist(e.x, e.y, fc.x, fc.y);
                if (d < bd) { bd = d; objective = Cell{e.x, e.y}; }
            }
            if (!objective.ok()) {
                bool anyUnchecked = false;
                for (char c : checked) if (!c) anyUnchecked = true;
                if (baseKnown || anyUnchecked) objective = enemyGuess();
                else objective = exploreTarget(view, fc.x, fc.y, island ? lcompAt(fc.x, fc.y) : -1);
            }
        }
        // land wave state machine
        if (!island) {
            // escalate wave size after retreats so we eventually mass enough to break through
            double need = 7000 + 2000.0 * std::min(6, state == 0 ? 0 : static_cast<int>(launchValue / 8000));
            if (state == 0) {
                // Also launch immediately if enemies are approaching our base (react before they hit us)
                bool enemyApproach = false;
                for (auto& e : enemies) if (cheb(e.x, e.y, base.x, base.y) < 40 && !e.isB) { enemyApproach = true; break; }
                if ((waitingVal >= need) || (frame > 20000 && waitingVal >= 3000) || (waitingVal >= 3000 && launchFrame > 0 && fieldVal >= 2500) || (enemyApproach && waitingVal >= 1500)) {
                    state = 1; launchFrame = frame; launchValue = total;
                    for (auto* u : army) mem[u->id].released = true;
                }
            } else {
                if (fieldVal < 1200 && frame - launchFrame > 600) {
                    state = 0;
                    for (auto* u : army) mem[u->id].released = false;
                } else if (waiting >= 4 || waitingVal >= 3000) {
                    for (auto* u : army) if (cheb(u->x, u->y, rally.x, rally.y) <= 9) mem[u->id].released = true;
                }
            }
        }
        Cell gather = rally;
        if (island && dock.ok()) {
            // For island mode, the army gathers near the dock (so tanks can board without long march)
            // Just use the dock itself or 2 cells toward base to keep the dock clear
            if (!gatherCell.ok() || gatherFor.x != dock.x || gatherFor.y != dock.y) {
                double gx = base.x - dock.x, gy = base.y - dock.y, gn = std::sqrt(gx * gx + gy * gy);
                if (gn < 1) gn = 1;
                // Use 2 cells toward base (smaller offset to stay near dock)
                Cell c = nearestFree(dock.x + static_cast<int>(std::lround(gx / gn * 2)), dock.y + static_cast<int>(std::lround(gy / gn * 2)), homeComp, 5);
                if (!c.ok()) c = nearestFree(dock.x, dock.y, homeComp, 4);  // fallback: right at dock
                gatherCell = c.ok() ? c : dock; gatherFor = dock;
            }
            gather = gatherCell;
        }
        for (auto* u : army) {
            bool ab = abroad(*u);
            bool home = island ? !ab : (cheb(u->x, u->y, base.x, base.y) <= 34 || !ab);
            if (threat.ok() && home) {
                if (!engage(*u, 11) && landAt(threat.x, threat.y)) marchTo(*u, threat, "D");
                else if (!landAt(threat.x, threat.y) && cheb(u->x, u->y, gather.x, gather.y) > 5 && !ab) marchTo(*u, gather, "G");
                continue;
            }
            if (ab) {
                if (!engage(*u, island ? 10 : 9)) marchTo(*u, objective, "O");
            } else {
                if (cheb(u->x, u->y, gather.x, gather.y) > 5) marchTo(*u, gather, "G");
                else engage(*u, 7);
            }
        }
    }
    // ------------------------------------------------------------- navy
    Cell seaPoint(Cell target) {
        if (seaPt.ok() && seaFor.x == target.x && seaFor.y == target.y) return seaPt;
        seaFor = target;
        Cell best; double bd = 1e18;
        // Find a water position near the enemy start, within DRED range (25 cells) and accessible
        for (int y = target.y - 22; y <= target.y + 22; ++y) for (int x = target.x - 22; x <= target.x + 22; ++x) {
            if (!inb(x, y) || kindAt(x, y) != 2) continue;
            int dt = cheb(x, y, target.x, target.y);
            if (dt < 8 || dt > 20) continue;  // need to be in DRED range (25 cells) but not too close
            // prefer positions on the side closest to our base
            double d = edist(x, y, base.x, base.y) * 0.5 + std::abs(dt - 14) * 3.0;
            if (d < bd) { bd = d; best = Cell{x, y}; }
        }
        seaPt = best.ok() ? best : target;
        return seaPt;
    }
    void doNavy() {
        for (auto& u : units) {
            if (u.type == "DRED") {
                const Unit* best = nullptr; double bd = 1e18; const std::string* bid = nullptr;
                Cell bestBldCell;
                for (auto& e : enemies) {
                    if (!e.isB) continue;
                    auto it = atk.find(u.id + ">" + e.id);
                    double d = edist(u.x, u.y, e.x, e.y) + (isDefenseB(e.type) ? -4 : 0);
                    if (it != atk.end() && d < bd) { bd = d; best = &e; bid = &it->second; }
                    // Track the closest building even without attack candidate (for march target)
                    if (d < bd + 2.0) bestBldCell = Cell{e.x, e.y};
                }
                if (best) { cmd(u, "A" + best->id, *bid, 12); continue; }
                // No attack candidate: march to the sea position near enemy and hope to get in range
                Cell dest = seaPoint(enemyGuess());
                // If we know where buildings are, try to get closer than seaPt
                if (bestBldCell.ok()) {
                    // Pick a water cell within ~15 cells of the nearest building
                    int bx = bestBldCell.x, by = bestBldCell.y;
                    Cell close;
                    for (int r = 10; r <= 20 && !close.ok(); ++r)
                        for (int dy = -r; dy <= r && !close.ok(); ++dy) for (int dx = -r; dx <= r; ++dx) {
                            if (std::max(abs(dx), abs(dy)) != r) continue;
                            if (kindAt(bx + dx, by + dy) == 2) { close = Cell{bx + dx, by + dy}; break; }
                        }
                    if (close.ok()) dest = close;
                }
                marchTo(u, dest, "N", false);
            } else if (u.type == "SUB" || u.type == "HYD" || u.type == "SQD") {
                if (!engage(u, 12)) {
                    const Unit* tgt = nullptr; int bd = 1 << 30;
                    for (auto& e : enemies) {
                        if (e.isB || !isNavalT(e.type)) continue;
                        int d = cheb(e.x, e.y, base.x, base.y);
                        if (d < bd && d < 45) { bd = d; tgt = &e; }
                    }
                    if (tgt) marchTo(u, Cell{tgt->x, tgt->y}, "N", true);
                }
            }
        }
    }

    void doSuper(const Value& view) {
        if (tick - lastSpyTick < 40) return;
        for (const auto& sw : view["superweapons"].array()) {
            if (sw["type"].string() != "SpyPlaneSpecial" || sw["target"].string() != "cell") continue;
            Cell t = enemyGuess();
            if (island && cntB("NAYARD") == 0 && !yardSpots.empty()) {
                double bd = 1e18;
                for (auto& c : yardSpots) {
                    if (!spotNearBuilding(c, 8)) continue;
                    double d = edist(c.x + 1.5, c.y + 1.5, base.x, base.y);
                    if (d < bd) { bd = d; t = Cell{c.x + 1, c.y + 1}; }
                }
            }
            if (!t.ok()) return;
            if (ob.lane("superweapon", "r:" + std::to_string(tick) + ":superweapon:SpyPlaneSpecial:" + std::to_string(t.x) + ":" + std::to_string(t.y)))
                lastSpyTick = tick;
            return;
        }
    }
    // ------------------------------------------------------------- main
    std::vector<std::string> decide(const Value& view) {
        parse(view);
        curView = &view;
        ob.reset(static_cast<size_t>(std::clamp<long long>(view["maxOrdersPerStep"].integer(1), 1, 120)));
        if (!inited) init();
        if (!inited) return {};
        doDeploy();
        updateIntel();
        doQueue("building", true);
        doQueue("defense", false);
        doInfantry();
        doVehicles();
        doNaval();
        doTransports();
        doEngineers();
        doScout();
        doArmy(view);
        doNavy();
        doRepair();
        doSuper(view);
        return ob.out;
    }
};

}  // namespace

int main() {
    static Bot bot;
    return ra_arena::run(
        [](const Value& view) -> std::vector<std::string> {
            try {
                return bot.decide(view);
            } catch (...) {
                return {};
            }
        },
        {.name = "ironbear", .version = "1.0.0", .cache = &bot.cache});
}
