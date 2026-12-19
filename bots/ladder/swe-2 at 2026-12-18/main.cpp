// pulsar — RA Arena C++20 bot for Yuri's Revenge / VERA20K.
//
// Strategy summary:
//   - Standard RTS loop powered by per-step candidates + parameterized requests.
//   - Economy: power margin, ore-economy detection (kind-5 cells, TIBTRE
//     objects, megawealth mode), refinery/harvester targets, oil capture.
//   - Production: prioritized building list, defense lane, unit composition
//     per faction (main battle tanks + AA + siege + specials), naval support.
//   - Combat: threat response near base, army build-up, push on enemy base
//     anchor with focus-fire target scoring, retreat of damaged units,
//     engineer capture of neutral buildings, frontier scouting via march.
//   - Mode awareness from matchInfo (navalwar, megawealth, meatgrind, duel)
//     and room options (superweapons, starting credits, unit count).

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

using ra_arena::MatchCache;
using ra_arena::Value;
namespace req = ra_arena::request;

namespace {

// ---------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------

inline bool ends_with(std::string_view s, std::string_view suf) {
    return s.size() >= suf.size() && s.substr(s.size() - suf.size()) == suf;
}
inline bool starts_with(std::string_view s, std::string_view pre) {
    return s.size() >= pre.size() && s.substr(0, pre.size()) == pre;
}
inline bool one_of(std::string_view t, std::initializer_list<std::string_view> l) {
    for (auto v : l) if (t == v) return true;
    return false;
}
inline long long sqdist(int x0, int y0, int x1, int y1) {
    const long long dx = x0 - x1, dy = y0 - y1;
    return dx * dx + dy * dy;
}
inline int cell_key(int x, int y) { return y * 512 + x; }
inline std::pair<int, int> key_cell(int k) { return {k % 512, k / 512}; }

// ---------------------------------------------------------------------------
// object type classification
// ---------------------------------------------------------------------------

bool is_mcv(std::string_view t) { return one_of(t, {"AMCV", "SMCV", "PCV"}); }
bool is_harvester(std::string_view t) {
    return one_of(t, {"CMIN", "HARV", "SMIN", "CMON", "SMON", "HORV"});
}
bool is_engineer(std::string_view t) {
    return one_of(t, {"ENGINEER", "SENGINEER", "YENGINEER"});
}
bool is_spy(std::string_view t) { return one_of(t, {"SPY"}); }
bool is_dog(std::string_view t) {
    return one_of(t, {"DOG", "ADOG", "YDOG", "YADOG"});
}
bool is_slave(std::string_view t) { return one_of(t, {"SLAV"}); }

bool is_civilian(std::string_view t) {
    return starts_with(t, "CIV") || one_of(t, {
        "PRES", "CTECH", "CLEG", "COW", "POLARB", "CAML", "JOSH", "ALL", "ARND",
        "STLN", "EINS", "MUMY", "RMNV", "CLNT", "WWLF", "PENTGEN", "SSRV",
        "CIVA", "CIVB", "CIVC", "CIVBBP", "CIVBFM", "CIVBF", "CIVBTM",
        "CIVSFM", "CIVSF", "CIVSTM", "CIVAN", "CAR", "BUS", "WINI", "PICK",
        "TRUCKA", "TRUCKB", "EUROC", "LIMO", "STANG", "SUVB", "SUVW", "TAXI",
        "PTRUCK", "CRUISE", "TUG", "PROPA", "CONA", "COP", "CDEST", "DDBX",
        "BCAB", "YCAB", "YDUM", "DOLY", "CAOS", "DNOA", "DNOB", "VLAD",
        "VLADIMIR", "WEEDGUY"});
}

bool is_transport(std::string_view t) {
    return one_of(t, {"SAPC", "LCRF", "YHVR"});
}

bool is_noncombat(std::string_view t) {
    return is_mcv(t) || is_harvester(t) || is_engineer(t) || is_spy(t) ||
           is_civilian(t) || is_slave(t) || is_transport(t);
}

bool is_naval_type(std::string_view t) {
    return one_of(t, {"DEST", "SUB", "AEGIS", "DRED", "DREDB", "CARRIER",
                      "CARRIERB", "BSUB", "SQD", "DLPH", "SAPC", "LCRF", "YHVR",
                      "HYD", "CDEST", "SEASHP"});
}
bool is_aircraft_type(std::string_view t) {
    return one_of(t, {"ORCA", "BEAG", "ZEP", "SHAD", "SCHP", "SCHD", "HIND",
                      "APACHE", "HORNET", "ASW", "SPYP", "PDPLANE", "BPLN",
                      "CARGOPLANE", "V3ROCKET", "DMISL"});
}
bool is_air_unit(std::string_view t, std::string_view cat) {
    return is_aircraft_type(t) || one_of(t, {"MIND", "DISK", "JUMPJET"}) ||
           cat == "aircraft";
}

// buildings
bool is_power(std::string_view t) { return ends_with(t, "POWR") || t == "NANRCT"; }
bool is_refinery(std::string_view t) { return ends_with(t, "REFN"); }
bool is_barracks(std::string_view t) {
    return one_of(t, {"GAPILE", "NAHAND", "YABRCK"});
}
bool is_warfac(std::string_view t) { return ends_with(t, "WEAP"); }
bool is_radar(std::string_view t) {
    return one_of(t, {"GAAIRC", "NARADR", "NAPSIS"});
}
bool is_tech(std::string_view t) { return ends_with(t, "TECH"); }
bool is_depot(std::string_view t) { return ends_with(t, "DEPT"); }
bool is_yard(std::string_view t) { return ends_with(t, "YARD"); }
bool is_grinder(std::string_view t) { return t == "YAGRND"; }
bool is_conyard(std::string_view t) { return ends_with(t, "CNST"); }
bool is_purifier(std::string_view t) { return one_of(t, {"GAOREP", "NAOREP"}); }
bool is_wall(std::string_view t) {
    return ends_with(t, "WALL") || one_of(t, {"GASAND", "GAFWLL"});
}
bool is_sw_building(std::string_view t) {
    return one_of(t, {"GACSPH", "NAIRON", "NAMISL", "GAWEAT", "YAPPET"});
}
bool is_spysat(std::string_view t) { return t == "GASPYSAT"; }
bool is_cloning(std::string_view t) { return t == "NACLON"; }
bool is_defense_bldg(std::string_view t) {
    return one_of(t, {"GAPILL", "NALASR", "YAGGUN", "ATESLA", "TESLA", "NAFLAK",
                      "NASAM", "GTGCAN", "YAPSYT", "NABNKR", "NAPSYB", "CABHUT"});
}
bool is_city_garrison(std::string_view t) {
    return starts_with(t, "CITY") || starts_with(t, "CACI") ||
           one_of(t, {"CAHSE07", "CABHUT", "CALAB"}) || starts_with(t, "CASY");
}
bool is_capturable_neutral(std::string_view t) { return starts_with(t, "CA"); }

int neutral_priority(std::string_view t) {
    if (t == "CAOILD") return 100;
    if (t == "CAMACH") return 80;
    if (t == "CATHOSP") return 75;
    if (t == "CAOUTP") return 70;
    if (t == "CAAIRP") return 65;
    if (t == "CAPOWR") return 50;
    if (is_city_garrison(t)) return 5;
    return 30;
}

// cost table for value estimation
int unit_cost(std::string_view t) {
    static const std::unordered_map<std::string_view, int> kCost = {
        {"E1", 200}, {"E2", 100}, {"INIT", 200}, {"GGI", 400}, {"SHK", 500},
        {"FLAKT", 300}, {"DESO", 600}, {"SNIPE", 600}, {"IVAN", 600},
        {"TANY", 1500}, {"BORIS", 1750}, {"GHOST", 1000}, {"VIRUS", 800},
        {"YURIPR", 1500}, {"BRUTE", 500}, {"JUMPJET", 600}, {"PTROOP", 1000},
        {"ENGINEER", 500}, {"SENGINEER", 500}, {"YENGINEER", 500},
        {"SPY", 1000}, {"DOG", 200}, {"ADOG", 200}, {"SLAV", 10},
        {"MTNK", 700}, {"HTNK", 900}, {"LTNK", 700}, {"UTNK", 1000},
        {"TNKD", 900}, {"TTNK", 1200}, {"FV", 600}, {"HTK", 500},
        {"YTNK", 600}, {"APOC", 1750}, {"MGTK", 1000}, {"SREF", 1200},
        {"V3", 800}, {"DTRUCK", 1500}, {"DRON", 500}, {"BFRT", 2000},
        {"TELE", 1000}, {"XCOMET", 2000}, {"HOWI", 750}, {"ROBO", 600},
        {"AMCV", 3000}, {"SMCV", 3000}, {"PCV", 3000},
        {"CMIN", 1400}, {"HARV", 1400}, {"SMIN", 1750}, {"CMON", 1400},
        {"SMON", 1400}, {"HORV", 1400},
        {"ORCA", 1200}, {"BEAG", 1200}, {"ZEP", 2000}, {"MIND", 1750},
        {"DISK", 1750}, {"SHAD", 1000}, {"SCHP", 1100}, {"HIND", 1000},
        {"SAPC", 900}, {"LCRF", 900}, {"YHVR", 900},
        {"DEST", 1000}, {"SUB", 1000}, {"AEGIS", 1200}, {"DRED", 2000},
        {"BSUB", 2000}, {"SQD", 1000}, {"DLPH", 1000}, {"HYD", 600},
        {"TERROR", 200},
    };
    auto it = kCost.find(t);
    return it == kCost.end() ? 500 : it->second;
}

// Building/defense construction costs (rulesmd Cost=).
int building_cost(std::string_view t) {
    static const std::unordered_map<std::string_view, int> kCost = {
        {"NAPOWR", 600}, {"GAPOWR", 800}, {"YAPOWR", 600}, {"NANRCT", 1000},
        {"NAREFN", 2000}, {"GAREFN", 2000}, {"YAREFN", 1750},
        {"NAHAND", 500}, {"GAPILE", 500}, {"YABRCK", 500},
        {"NAWEAP", 2000}, {"GAWEAP", 2000}, {"YAWEAP", 2000},
        {"NARADR", 1000}, {"GAAIRC", 1000}, {"NAPSIS", 1000},
        {"NATECH", 2000}, {"GATECH", 2000}, {"YATECH", 2000},
        {"NADEPT", 800}, {"GADEPT", 800},
        {"NAYARD", 1500}, {"GAYARD", 1500}, {"YAYARD", 1500},
        {"NABNKR", 500}, {"GAPILL", 500}, {"NALASR", 500}, {"YAGGUN", 1000},
        {"NAFLAK", 1000}, {"NASAM", 1000}, {"TESLA", 1500}, {"ATESLA", 1500},
        {"GTGCAN", 2000}, {"NAPSYB", 1000}, {"YAPSYT", 1500}, {"YAGRND", 600},
        {"GAGAP", 1000}, {"GAOREP", 2500}, {"GASPYSAT", 1500},
        {"NACLON", 2500}, {"GACSPH", 2500}, {"NAMISL", 5000}, {"NAIRON", 2500},
        {"GAWEAT", 3500}, {"YAPPET", 5000},
        {"NAWALL", 100}, {"GAWALL", 100}, {"GASAND", 25},
    };
    auto it = kCost.find(t);
    return it == kCost.end() ? 800 : it->second;
}

// ---------------------------------------------------------------------------
// parsed objects
// ---------------------------------------------------------------------------

struct Obj {
    std::string id;
    int x = 0, y = 0;
    int health = 100;
    int veterancy = 0;
    int cargo = -1;
    int occupants = -1, capacity = -1;
    std::string type, category, owner;
    std::unordered_set<std::string> caps;
    bool can(std::string_view c) const {
        return caps.find(std::string(c)) != caps.end();
    }
};

struct KnownEnemy {
    int x = 0, y = 0;
    int health = 100;
    int lastSeen = 0;
    std::string type, category, owner;
};

struct Prod {
    std::string category, type, state;
    int progress = 0, queued = 0;
};

// ---------------------------------------------------------------------------
// map geometry: observations live in an isometric 512-grid. A map of logical
// size W x H occupies obs cells with x = rx + ry, y = ry - rx + (W - 1) for
// integer rx in [0,W), ry in [0,H). Valid cells have correct parity.
// ---------------------------------------------------------------------------

struct MapGeom {
    int w = 0, h = 0;
    bool known() const { return w > 0 && h > 0; }
    bool in_map(int x, int y) const {
        if (!known()) return true;
        const int rx2 = x - y + (w - 1);
        const int ry2 = x + y - (w - 1);
        return rx2 >= 0 && ry2 >= 0 && !(rx2 & 1) && !(ry2 & 1) &&
               rx2 / 2 < w && ry2 / 2 < h;
    }
    // clamp a cell to the nearest in-map cell (walk inward)
    std::pair<int, int> clamp(int x, int y) const {
        if (!known()) return {std::clamp(x, 0, 511), std::clamp(y, 0, 511)};
        if (in_map(x, y)) return {x, y};
        for (int r = 1; r < 200; ++r) {
            for (int dy = -r; dy <= r; ++dy)
                for (int dx = -r; dx <= r; ++dx) {
                    if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                    const int nx = x + dx, ny = y + dy;
                    if (in_map(nx, ny)) return {nx, ny};
                }
        }
        return {x, y};
    }
};

// ---------------------------------------------------------------------------
// world state
// ---------------------------------------------------------------------------

struct World {
    MatchCache cache;
    int tick = 0, frame = 0;
    int maxOrders = 128;
    long long credits = 0, pout = 0, pdrain = 0;
    int rallyX = 0, rallyY = 0;

    int mapW = 0, mapH = 0;
    MapGeom geom;
    std::string mapName, modeId, modeClass, role;
    bool optSW = false, optShort = true, optFog = false, optRedeploy = false;
    int optUnits = 0, optCredits = 0, optTech = 10, seats = 0;
    bool hasExplored = false;

    std::array<signed char, 512 * 512> exk;
    std::array<unsigned char, 512 * 512> exv;

    std::vector<Obj> units, buildings, allies;
    std::vector<Obj> enemies, neutrals;
    std::vector<Prod> prod;
    const std::vector<Value>* actions = nullptr;

    std::map<int, KnownEnemy> enemyB;
    std::vector<KnownEnemy> enemyU;
    std::map<int, int> ore;
    std::map<int, Obj> neutralSeen;
    std::map<int, int> tibtre;
    int enemySeenTick = -10000;
    int enemyAttackTick = -10000;   // last time enemy near base

    std::string fac;
    int baseX = -1, baseY = -1;
    int spawnX = -1, spawnY = -1;

    struct Cmd {
        int kind = 0;
        int x = 0, y = 0;
        std::string target;
        int tick = -100;
        int px = -1, py = -1;
    };
    std::unordered_map<std::string, Cmd> cmdMem;
    // id -> last observed position + how long it's been there (steps)
    std::unordered_map<std::string, std::pair<int, int>> lastPos;
    std::unordered_map<std::string, int> stillFor;
    struct CargoTrack { int cargo = -1; int frozen = 0; };
    std::unordered_map<std::string, CargoTrack> harvFrozen;

    int phase = 0;                  // 0=build 1=push
    int pushX = -1, pushY = -1;
    int lastCombatTick = -10000;
    std::unordered_map<std::string, int> engineerGoal;
    std::unordered_map<std::string, int> scoutGoal;
    std::unordered_map<std::string, int> cancelTick;
    std::string lastVehType;
    std::set<std::string> cancelledLane;   // lanes with a cancel emitted this step
    std::unordered_map<std::string, std::pair<int, int>> stuckMark;

    World() { exk.fill(-1); exv.fill(0); }
};

// ---------------------------------------------------------------------------
// order book
// ---------------------------------------------------------------------------

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used;
    std::unordered_set<std::string> usedLane;
    int cap = 128;

    bool room() const { return static_cast<int>(orders.size()) < cap; }
    bool push_id(const Value& act) {
        if (!room()) return false;
        std::string id{act["id"].string()};
        if (id.empty()) return false;
        std::string unit{act["unit"].string()};
        if (!unit.empty() && used.count(unit)) return false;
        orders.push_back(std::move(id));
        if (!unit.empty()) used.insert(unit);
        return true;
    }
    bool push_id(const Value& act, const char* laneField) {
        if (!room()) return false;
        std::string id{act["id"].string()};
        if (id.empty()) return false;
        std::string lane{act[laneField].string()};
        if (!lane.empty() && usedLane.count(lane)) return false;
        orders.push_back(std::move(id));
        if (!lane.empty()) usedLane.insert(lane);
        return true;
    }
    bool push_req(const Obj& u, std::string order) {
        if (!room() || used.count(u.id)) return false;
        orders.push_back(std::move(order));
        used.insert(u.id);
        return true;
    }
};

// ---------------------------------------------------------------------------
// perception
// ---------------------------------------------------------------------------

Obj parse_obj(const Value& v) {
    Obj o;
    o.id = std::string(v["id"].string());
    o.x = static_cast<int>(v["x"].integer());
    o.y = static_cast<int>(v["y"].integer());
    o.health = static_cast<int>(v["health"].integer(100));
    o.veterancy = static_cast<int>(v["veterancy"].integer(0));
    o.cargo = static_cast<int>(v["cargo"].integer(-1));
    o.type = std::string(v["type"].string());
    o.category = std::string(v["category"].string());
    o.owner = std::string(v["owner"].string());
    o.occupants = static_cast<int>(v["occupants"].integer(-1));
    o.capacity = static_cast<int>(v["capacity"].integer(-1));
    for (const auto& c : v["capabilities"].array())
        o.caps.insert(std::string(c.string()));
    return o;
}

int decode_kind(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'b') return c - 'a' + 10;
    if (c >= 'g' && c <= 'r') return c - 'g';
    return -1;
}
bool decode_vis(char c) { return c >= 'g' && c <= 'r'; }

void update_match_info(World& w) {
    if (w.cache.revision() <= 0) return;
    const Value& info = w.cache.info();
    w.mapName = std::string(info["map"]["name"].string());
    w.mapW = static_cast<int>(info["map"]["width"].integer(0));
    w.mapH = static_cast<int>(info["map"]["height"].integer(0));
    w.geom.w = w.mapW;
    w.geom.h = w.mapH;
    w.modeId = std::string(info["mode"]["id"].string());
    w.modeClass = std::string(info["mode"]["modeClass"].string());
    w.role = std::string(info["role"].string());
    w.seats = static_cast<int>(info["competitorSeats"].integer(0));
    const Value& o = info["currentOptions"];
    w.optSW = o["superWeapons"].boolean();
    w.optShort = o["shortGame"].boolean(true);
    w.optFog = o["fogOfWar"].boolean();
    w.optRedeploy = o["mcvRedeploy"].boolean();
    w.optUnits = static_cast<int>(o["unitCount"].integer(0));
    w.optCredits = static_cast<int>(o["startingCredits"].integer(0));
    w.optTech = static_cast<int>(o["techLevel"].integer(10));
}

void update_view(World& w, const Value& view) {
    w.tick = static_cast<int>(view["tick"].integer());
    w.frame = static_cast<int>(view["frame"].integer());
    w.maxOrders = static_cast<int>(view["maxOrdersPerStep"].integer(128));
    w.rallyX = static_cast<int>(view["rally"][0].integer());
    w.rallyY = static_cast<int>(view["rally"][1].integer());
    w.credits = view["economy"]["credits"].integer(0);
    w.pout = view["economy"]["powerOutput"].integer(0);
    w.pdrain = view["economy"]["powerDrain"].integer(0);
    w.actions = &view["actions"].array();

    w.units.clear(); w.buildings.clear(); w.allies.clear();
    w.enemies.clear(); w.neutrals.clear(); w.prod.clear();
    w.cancelledLane.clear();
    for (const auto& u : view["units"].array()) w.units.push_back(parse_obj(u));
    for (const auto& u : view["buildings"].array()) w.buildings.push_back(parse_obj(u));
    for (const auto& u : view["allies"].array()) w.allies.push_back(parse_obj(u));
    for (const auto& u : view["enemies"].array()) w.enemies.push_back(parse_obj(u));
    for (const auto& u : view["neutralBuildings"].array()) w.neutrals.push_back(parse_obj(u));
    for (const auto& p : view["production"].array()) {
        Prod pr;
        pr.category = std::string(p["category"].string());
        pr.type = std::string(p["type"].string());
        pr.state = std::string(p["state"].string());
        pr.progress = static_cast<int>(p["progress"].integer());
        pr.queued = static_cast<int>(p["queued"].integer());
        w.prod.push_back(std::move(pr));
    }

    const auto& rows = view["exploredTerrain"].array();
    w.hasExplored = !rows.empty();
    for (const auto& row : rows) {
        const int y = static_cast<int>(row["y"].integer());
        const int x0 = static_cast<int>(row["x"].integer());
        const auto cells = row["cells"].string();
        for (size_t i = 0; i < cells.size(); ++i) {
            const int x = x0 + static_cast<int>(i);
            if (x < 0 || y < 0 || x >= 512 || y >= 512) continue;
            const int k = decode_kind(cells[i]);
            if (k >= 0) w.exk[cell_key(x, y)] = static_cast<signed char>(k);
            w.exv[cell_key(x, y)] = decode_vis(cells[i]) ? 1 : 0;
        }
    }

    for (const auto& t : view["terrain"].array()) {
        const int x = static_cast<int>(t["x"].integer());
        const int y = static_cast<int>(t["y"].integer());
        const int kind = static_cast<int>(t["kind"].integer(-1));
        if (kind == 5) w.ore[cell_key(x, y)] = t["gems"].boolean() ? 2 : 1;
        const auto obj = t["object"].string();
        if (starts_with(obj, "TIBTRE")) w.tibtre[cell_key(x, y)] = w.tick;
    }
    // prune ore that has visibly depleted
    {
        static thread_local std::vector<int> drop;
        drop.clear();
        for (const auto& kv : w.ore)
            if (w.exv[kv.first] && w.exk[kv.first] != 7)
                drop.push_back(kv.first);
        for (int k : drop) w.ore.erase(k);
    }

    // motion tracking (for stuck/idle detection)
    for (const auto& u : w.units) {
        auto it = w.lastPos.find(u.id);
        if (it == w.lastPos.end() ||
            sqdist(it->second.first, it->second.second, u.x, u.y) > 4) {
            w.lastPos[u.id] = {u.x, u.y};
            w.stillFor[u.id] = 0;
        } else {
            ++w.stillFor[u.id];
        }
        // cargo-frozen tracking: a working harvester's cargo changes every
        // cycle; a frozen cargo count means its state machine is dead
        auto& fc = w.harvFrozen[u.id];
        if (fc.cargo != u.cargo) { fc.cargo = u.cargo; fc.frozen = 0; }
        else ++fc.frozen;
    }
    // forget trackers for units that no longer exist
    for (auto it = w.harvFrozen.begin(); it != w.harvFrozen.end();) {
        bool alive = false;
        for (const auto& u : w.units)
            if (u.id == it->first) { alive = true; break; }
        it = alive ? ++it : w.harvFrozen.erase(it);
    }

    if (w.baseX < 0)
        for (const auto& b : w.buildings)
            if (is_conyard(b.type)) { w.baseX = b.x; w.baseY = b.y; break; }
    if (w.fac.empty()) {
        for (const auto& p : view["players"].array()) {
            if (!p["own"].boolean()) continue;
            const auto c = p["country"].string();
            if (one_of(c, {"Americans", "Alliance", "French", "Germans", "British"}))
                w.fac = "GA";
            else if (one_of(c, {"Russians", "Confederation", "Africans", "Arabs"}))
                w.fac = "NA";
            else if (c == "YuriCountry") w.fac = "YA";
        }
    }
    if (w.fac.empty())
        for (const auto& b : w.buildings) {
            if (starts_with(b.type, "GA")) { w.fac = "GA"; break; }
            if (starts_with(b.type, "NA")) { w.fac = "NA"; break; }
            if (starts_with(b.type, "YA")) { w.fac = "YA"; break; }
        }
    if (w.fac.empty())
        for (const auto& u : w.units) {
            if (u.type == "AMCV" || u.type == "E1" || u.type == "ENGINEER" ||
                u.type == "ADOG" || u.type == "MTNK") { w.fac = "GA"; break; }
            if (u.type == "SMCV" || u.type == "E2" || u.type == "SENGINEER" ||
                u.type == "DOG" || u.type == "HTNK") { w.fac = "NA"; break; }
            if (u.type == "PCV" || u.type == "INIT" || u.type == "YENGINEER" ||
                u.type == "LTNK" || u.type == "SMIN") { w.fac = "YA"; break; }
        }
    if (w.spawnX < 0 && !w.units.empty()) {
        w.spawnX = w.units[0].x;
        w.spawnY = w.units[0].y;
    }

    for (const auto& e : w.enemies) {
        w.enemySeenTick = w.tick;
        if (e.category == "building" || ends_with(e.type, "CNST") ||
            e.type == "CAOILD" || e.type == "CAMACH") {
            auto& ke = w.enemyB[cell_key(e.x, e.y)];
            ke.x = e.x; ke.y = e.y; ke.type = e.type; ke.category = e.category;
            ke.owner = e.owner; ke.health = e.health; ke.lastSeen = w.tick;
        } else {
            bool merged = false;
            for (auto& ke : w.enemyU) {
                if (ke.type == e.type && sqdist(ke.x, ke.y, e.x, e.y) <= 64) {
                    ke.x = e.x; ke.y = e.y; ke.health = e.health;
                    ke.lastSeen = w.tick; merged = true; break;
                }
            }
            if (!merged) {
                KnownEnemy ke;
                ke.x = e.x; ke.y = e.y; ke.type = e.type;
                ke.category = e.category; ke.owner = e.owner;
                ke.health = e.health; ke.lastSeen = w.tick;
                w.enemyU.push_back(ke);
            }
        }
    }
    for (size_t i = 0; i < w.enemyU.size();) {
        if (w.enemyU[i].lastSeen < w.tick - 600)
            w.enemyU.erase(w.enemyU.begin() + i);
        else ++i;
    }
    for (auto it = w.enemyB.begin(); it != w.enemyB.end();) {
        const KnownEnemy& ke = it->second;
        bool visible = w.hasExplored && w.exv[cell_key(ke.x, ke.y)];
        bool seenNow = false;
        if (visible) {
            for (const auto& e : w.enemies)
                if (e.x == ke.x && e.y == ke.y) { seenNow = true; break; }
            if (!seenNow)
                for (const auto& e : w.allies)
                    if (e.x == ke.x && e.y == ke.y) { seenNow = true; break; }
        }
        if (visible && !seenNow) it = w.enemyB.erase(it);
        else ++it;
    }
    for (const auto& n : w.neutrals) w.neutralSeen[cell_key(n.x, n.y)] = n;
    // a captured neutral leaves the neutral list; purge our map unconditionally
    // or engineers march to derricks we already own and park forever
    for (const auto& b : w.buildings) w.neutralSeen.erase(cell_key(b.x, b.y));
    for (const auto& kv : w.enemyB) w.neutralSeen.erase(kv.first);
    for (auto it = w.neutralSeen.begin(); it != w.neutralSeen.end();) {
        const Obj& n = it->second;
        bool visible = w.hasExplored && w.exv[cell_key(n.x, n.y)];
        bool seenNow = false;
        if (visible)
            for (const auto& e : w.neutrals)
                if (e.x == n.x && e.y == n.y) { seenNow = true; break; }
        if (visible && !seenNow) it = w.neutralSeen.erase(it);
        else ++it;
    }

    // track enemy proximity to base
    const int cx = w.baseX >= 0 ? w.baseX : w.spawnX;
    const int cy = w.baseY >= 0 ? w.baseY : w.spawnY;
    if (cx >= 0)
        for (const auto& e : w.enemies) {
            if (is_civilian(e.type) || is_slave(e.type)) continue;
            long long d = sqdist(e.x, e.y, cx, cy);
            for (const auto& b : w.buildings)
                d = std::min(d, sqdist(e.x, e.y, b.x, b.y));
            if (d <= 16 * 16) w.enemyAttackTick = w.tick;
        }
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

int count_kind(const std::vector<Obj>& v, bool (*pred)(std::string_view)) {
    int n = 0;
    for (const auto& o : v) if (pred(o.type)) ++n;
    return n;
}
int queued_kind(const std::vector<Prod>& prod, bool (*pred)(std::string_view)) {
    int n = 0;
    for (const auto& p : prod) if (pred(p.type)) ++n;
    return n;
}
bool prod_busy(const std::vector<Prod>& prod, std::string_view category) {
    for (const auto& p : prod)
        if (p.category == category && p.state != "ready") return true;
    return false;
}
bool prod_paused(const std::vector<Prod>& prod, std::string_view category) {
    for (const auto& p : prod)
        if (p.category == category && p.state == "paused") return true;
    return false;
}
int queued_count(const std::vector<Prod>& prod, std::string_view category) {
    int n = 0;
    for (const auto& p : prod)
        if (p.category == category) n += (p.state == "ready" ? 0 : 1) + p.queued;
    return n;
}

bool map_mostly_explored(const World& w) {
    if (w.mapW <= 0 || w.mapH <= 0) return false;
    long long explored = 0;
    for (int y = 0; y < 512; ++y)
        for (int x = 0; x < 512; ++x)
            if (w.exk[cell_key(x, y)] >= 0) ++explored;
    return explored * 4 >= static_cast<long long>(w.mapW) * w.mapH * 3;
}

bool ore_economy(const World& w) {
    if (w.modeId == "megawealth") return false;
    if (!w.ore.empty() || !w.tibtre.empty()) return true;
    // oil derricks are income too — a derrick-owning base isn't a dead economy
    for (const auto& b : w.buildings)
        if (b.type == "CAOILD" || b.type == "CAMACH") return true;
    if (map_mostly_explored(w)) return false;
    return true;
}

const Value* find_produce(const World& w, std::string_view category,
                          bool (*pred)(std::string_view)) {
    for (const auto& a : *w.actions)
        if (a["kind"].string() == "produce" && a["category"].string() == category &&
            pred(a["type"].string()))
            return &a;
    return nullptr;
}
const Value* find_produce_type(const World& w, std::string_view type) {
    for (const auto& a : *w.actions)
        if (a["kind"].string() == "produce" && a["type"].string() == type)
            return &a;
    return nullptr;
}

// ---------------------------------------------------------------------------
// deploy / place / repair / sell
// ---------------------------------------------------------------------------

void do_deploy(World& w, OrderBook& book) {
    // only the opening MCV unpacks on the spot — expansion MCVs are driven
    // to an ore field by do_harvesters and deployed there
    if (count_kind(w.buildings, is_conyard) > 0) return;
    for (const auto& a : *w.actions) {
        if (a["kind"].string() != "deploy") continue;
        book.push_id(a);
        break;
    }
}

void do_place(World& w, OrderBook& book) {
    for (const auto& p : w.prod) {
        if (p.state != "ready") continue;
        const bool isRef = is_refinery(p.type);
        const bool isYard = is_yard(p.type);
        const Value* best = nullptr;
        long long bestScore = std::numeric_limits<long long>::min();
        for (const auto& a : *w.actions) {
            if (a["kind"].string() != "place" || a["type"].string() != p.type)
                continue;
            const int x = static_cast<int>(a["x"].integer());
            const int y = static_cast<int>(a["y"].integer());
            long long score = 0;
            const int bx = w.baseX >= 0 ? w.baseX : w.spawnX;
            const int by = w.baseY >= 0 ? w.baseY : w.spawnY;
            if (isRef && !w.ore.empty()) {
                long long d = 1LL << 50;
                for (const auto& kv : w.ore)
                    d = std::min(d, sqdist(x, y, kv.first % 512, kv.first / 512));
                score = -d;
            } else if (isYard) {
                long long d = 1LL << 50;
                const int r = 24;
                for (int yy = std::max(0, y - r); yy < std::min(512, y + r); ++yy)
                    for (int xx = std::max(0, x - r); xx < std::min(512, x + r); ++xx)
                        if (w.exk[cell_key(xx, yy)] == 2)
                            d = std::min(d, sqdist(x, y, xx, yy));
                score = -d;
            } else {
                // defenses belong on the threat edge; production buildings
                // (warfac/tech/depot) belong tucked in the back corner — a
                // forward warfac is the first thing their waves raze
                const bool fragile = !is_defense_bldg(p.type);
                long long toward = 0;
                if (!w.enemyB.empty()) {
                    long long d = 1LL << 50;
                    for (const auto& kv : w.enemyB)
                        d = std::min(d, sqdist(x, y, kv.second.x, kv.second.y));
                    toward = static_cast<long long>(std::sqrt(d) + 0.5);
                    if (!fragile) toward = -toward;
                } else {
                    toward = -static_cast<long long>(
                        std::sqrt(sqdist(x, y, w.rallyX, w.rallyY)) + 0.5);
                }
                const int bd = static_cast<int>(
                    std::sqrt(sqdist(x, y, bx, by)) + 0.5);
                score = toward * 3 + std::min(bd, fragile ? 6 : 10);
            }
            if (score > bestScore) { bestScore = score; best = &a; }
        }
        if (best) book.push_id(*best, "category");
    }
}

void do_repair_sell(World& w, OrderBook& book) {
    std::unordered_set<std::string> underThreat;
    for (const auto& b : w.buildings) {
        if (b.health > 70) continue;
        bool threat = false;
        for (const auto& e : w.enemies)
            if (!is_civilian(e.type) && sqdist(e.x, e.y, b.x, b.y) <= 169) {
                threat = true; break;
            }
        if (threat) underThreat.insert(b.id);
    }
    for (const auto& a : *w.actions) {
        const std::string_view kind = a["kind"].string();
        const std::string uid{a["unit"].string()};
        if (kind == "sell") {
            if (!underThreat.count(uid)) continue;
            for (const auto& b : w.buildings)
                if (b.id == uid && b.health <= 25 && !is_conyard(b.type)) {
                    book.push_id(a);
                    break;
                }
        } else if (kind == "repair") {
            // repairing WHILE under attack is the point — the wrench restores
            // health faster than rifle fire removes it, so a defended building
            // outlasts conscript waves; skip only when truly flat broke
            if (w.credits < 100) continue;
            book.push_id(a);
        }
    }

    // firesale: the map is mined out and we're broke — liquidate dead weight
    // (refinery/towers/power are useless now) to fund one finishing unit;
    // only worthwhile while a war factory exists to spend it on
    if (!ore_economy(w) && w.credits < 900 &&
        count_kind(w.buildings, is_warfac) >= 1) {
        const Value* sell = nullptr;
        int bestPri = -1;
        for (const auto& a : *w.actions) {
            if (a["kind"].string() != "sell") continue;
            const std::string uid{a["unit"].string()};
            const Obj* b = nullptr;
            for (const auto& bb : w.buildings)
                if (bb.id == uid) b = &bb;
            if (!b || is_conyard(b->type) || is_warfac(b->type)) continue;
            // liquidate least-useful first: refinery > defense > power > rest
            int pri = is_refinery(b->type) ? 4 : is_defense_bldg(b->type) ? 3
                      : is_power(b->type) ? 2 : 1;
            if (pri > bestPri) { bestPri = pri; sell = &a; }
        }
        if (sell) book.push_id(*sell);
    }
}

// ---------------------------------------------------------------------------
// production
// ---------------------------------------------------------------------------

// How urgently to keep a paused/queued item when broke (>= keep_threshold).
// Buildings are expensive and slow — never churn them; unit lanes recover on
// their own once income resumes.
int keep_priority(const World& w, const Prod& p) {
    const auto& t = p.type;
    const long long pm = w.pout - w.pdrain;
    if (p.category == "building") return 100;
    if (is_power(t)) return pm < 10 ? 100 : 55;
    if (is_harvester(t)) return 95;
    if (is_engineer(t)) return 40;
    if (is_mcv(t) || is_conyard(t)) return 5;
    if (is_defense_bldg(t)) return w.enemyAttackTick > w.tick - 400 ? 60 : 15;
    if (is_dog(t)) return 10;
    return w.enemyAttackTick > w.tick - 400 ? 58 : 45;   // combat units
}

// When broke, cancel the least-critical paused lane items so income can
// resume the queue instead of every lane sitting dead.
void do_queue_maintenance(World& w, OrderBook& book) {
    if (w.credits >= 450) return;
    for (const auto& p : w.prod) {
        // queued items hold no progress capital — cancelling one only lets
        // the produce logic re-add it next step (produce/cancel thrash)
        if (p.state == "queued") continue;
        if (p.state != "paused" && p.queued == 0) continue;
        if (keep_priority(w, p) >= 50) continue;
        // cancelling a partly-built item forfeits its progress — only trim
        // fresh/queued items that haven't eaten resources yet
        if (p.progress > 15) continue;
        // one shot per type per stretch — without this the produce logic
        // re-queues the same item and the cancel becomes a free refund loop
        const auto it = w.cancelTick.find(p.type);
        if (it != w.cancelTick.end() && it->second > w.tick - 120) continue;
        for (const auto& a : *w.actions) {
            if (a["kind"].string() != "cancel" ||
                a["type"].string() != p.type ||
                a["category"].string() != p.category) continue;
            if (book.push_id(a)) {  // cancels must not consume the lane's produce slot
                w.cancelTick[p.type] = w.tick;
                w.cancelledLane.insert(p.category);
            }
            break;
        }
    }
}

void do_produce_building(World& w, OrderBook& book) {
    if (w.cancelledLane.count("building")) return;
    if (prod_busy(w.prod, "building")) return;
    const bool ore = ore_economy(w);
    const bool navalMode = w.modeId == "navalwar";
    const bool megawealth = w.modeId == "megawealth";
    const long long pm = w.pout - w.pdrain;

    const int nRef = count_kind(w.buildings, is_refinery);
    const int nWarfac = count_kind(w.buildings, is_warfac);
    const int nBarracks = count_kind(w.buildings, is_barracks);
    const int nRadar = count_kind(w.buildings, is_radar);
    const int nTech = count_kind(w.buildings, is_tech);
    const int nYard = count_kind(w.buildings, is_yard);
    const int nDepot = count_kind(w.buildings, is_depot);
    const int nSpysat = count_kind(w.buildings, is_spysat);
    const int nClon = count_kind(w.buildings, is_cloning);
    const int nPur = count_kind(w.buildings, is_purifier);
    const int nSW = count_kind(w.buildings, is_sw_building);
    const int nConyard = count_kind(w.buildings, is_conyard);

    int refCap = 1;   // at least one for war-factory prerequisites
    if (ore) refCap = w.frame > 40000 ? 4 : (w.frame > 15000 ? 3 : 2);
    if (nConyard >= 2) refCap = std::max(refCap, nRef + 1);  // feed expansion
    if (megawealth) refCap = 0;
    if (w.credits > 14000 && ore) ++refCap;
    // production queues are serial per category in this engine — extra
    // factories add resilience, not throughput; spend on units instead
    int warCap = 1;
    if (w.credits > 9000 && w.frame > 25000) warCap = 2;
    const bool wantRadar = nRadar < 1 && nRef >= 1 &&
                           (w.credits > 1400 || w.frame > 8000);
    const bool wantTech = nTech < 1 && nWarfac >= 1 &&
                          (w.credits > 3000 || w.frame > 14000);
    const bool wantDepot = nDepot < 1 && nWarfac >= 1 &&
                           (w.credits > 2000 || w.frame > 20000);
    const bool wantSpysat = nSpysat < 1 && nTech >= 1 && w.credits > 3200;
    const bool wantClon = nClon < 1 && nTech >= 1 && w.credits > 4200;
    const bool wantPur = nPur < 1 && nTech >= 1 && ore && w.credits > 4500;
    const bool wantSW = w.optSW && nSW < 1 && nTech >= 1 && w.credits > 5000;
    const bool wantGrinder = w.fac == "YA" && nWarfac >= 1 && w.credits > 3200 &&
                             count_kind(w.buildings, is_grinder) == 0;
    const bool wantYard = nYard < (navalMode ? 2 : 0) &&
                          (navalMode || w.credits > 3000);

    using P = bool (*)(std::string_view);
    std::vector<std::pair<int, P>> wants;
    auto add = [&](int pr, P p, bool c) { if (c) wants.emplace_back(pr, p); };
    add(0, is_power, pm < 5);
    add(15, is_barracks, nBarracks < 1);
    add(10, is_refinery, nRef < 1 && !megawealth);
    add(20, is_power, pm < 60);
    add(30, is_refinery, ore && nRef < refCap && nWarfac >= 1);
    add(25, is_warfac, nWarfac < 1);
    add(35, is_warfac, nWarfac < warCap);
    add(28, is_yard, wantYard);
    add(40, is_radar, wantRadar);
    add(50, is_tech, wantTech);
    add(55, is_depot, wantDepot);
    add(60, is_spysat, wantSpysat);
    add(62, is_cloning, wantClon);
    add(64, is_purifier, wantPur);
    add(66, is_sw_building, wantSW);
    add(70, is_grinder, wantGrinder);
    add(80, is_barracks, nBarracks < 2 && w.credits > 9000);
    std::sort(wants.begin(), wants.end(),
              [](const auto& a, const auto& b) { return a.first < b.first; });
    for (const auto& [pr, pred] : wants) {
        bool queuedAlready = false;
        for (const auto& p : w.prod)
            if (p.category == "building" && pred(p.type)) queuedAlready = true;
        if (queuedAlready) continue;
        const Value* cand = find_produce(w, "building", pred);
        if (!cand) continue;
        // start wanted construction even when broke — it pauses mid-build and
        // resumes on income; deferring it just postpones the whole tree
        const int cost = building_cost((*cand)["type"].string());
        if (w.credits < cost * 10 / 100) continue;
        if (book.push_id(*cand, "category")) return;
    }
    (void)nConyard;
}

void do_produce_defense(World& w, OrderBook& book) {
    if (w.cancelledLane.count("defense")) return;
    if (prod_busy(w.prod, "defense")) return;
    if (w.credits < 350) return;
    const int nDef = count_kind(w.buildings, is_defense_bldg) +
                     queued_kind(w.prod, is_defense_bldg);
    const bool smallMap = w.mapW > 0 && w.mapH > 0 && w.mapW * w.mapH < 3200;
    // towers answer threats we can see, not the mere fact a base exists —
    // otherwise scouting their base buys us six guns we can't afford
    const bool closeFight = w.enemySeenTick > w.tick - 400;
    int target = 0;
    if (smallMap || closeFight) target = 6;
    else if (w.frame > 15000) target = 4;
    else if (w.frame > 6000 || !w.enemyB.empty()) target = 2;
    if (w.enemyAttackTick > w.tick - 500) target = std::max(target, 7);
    if (nDef >= target) return;
    bool enemyAir = false, enemyVeh = false, enemyInf = false;
    for (const auto& e : w.enemies) {
        if (is_air_unit(e.type, e.category)) enemyAir = true;
        else if (e.category == "vehicle") enemyVeh = true;
        else enemyInf = true;
    }
    for (const auto& ke : w.enemyU) {
        if (is_air_unit(ke.type, ke.category)) enemyAir = true;
        else if (ke.category == "vehicle") enemyVeh = true;
    }
    const Value* cand = nullptr;
    if (enemyAir)
        for (std::string_view t : {"NAFLAK", "NASAM", "YAGGUN", "YAPSYT"})
            if ((cand = find_produce_type(w, t))) break;
    // heavy towers first once radar unlocks them — tesla coils shred armor;
    // mix in cheap sentry guns for the infantry part of every wave
    if (!cand && enemyVeh) {
        for (std::string_view t : {"TESLA", "ATESLA", "GTGCAN", "NALASR",
                                   "NABNKR", "GAPILL"})
            if ((cand = find_produce_type(w, t))) break;
    }
    // against infantry waves the garrisoned battle bunker out-trades sentries —
    // the occupants fire from steel cover while the building soaks damage
    if (!cand && enemyInf) {
        int nBnk = 0;
        for (const auto& b : w.buildings)
            if (one_of(b.type, {"NABNKR", "GAPILE", "YABNKR"})) ++nBnk;
        if (nBnk < 4)
            for (std::string_view t : {"NABNKR", "GAPILE", "YABNKR"})
                if ((cand = find_produce_type(w, t))) break;
    }
    if (!cand)
        for (std::string_view t : {"NALASR", "NABNKR", "GAPILL", "YAGGUN",
                                   "TESLA", "ATESLA", "NASAM", "NAFLAK",
                                   "GTGCAN", "YAPSYT"})
            if ((cand = find_produce_type(w, t))) break;
    if (!cand) cand = find_produce(w, "defense", is_defense_bldg);
    if (cand) book.push_id(*cand, "category");
}

const Value* harv_candidate(const World& w) {
    for (std::string_view t : {"CMIN", "HARV", "SMIN", "CMON", "SMON", "HORV"})
        if (auto* a = find_produce_type(w, t)) return a;
    return nullptr;
}

int harv_target(const World& w) {
    if (!ore_economy(w)) return 0;
    const int refs = count_kind(w.buildings, is_refinery);
    if (refs == 0) return 0;
    return std::min(8, 2 + refs * 3);
}

long long vehicle_score(const World& w, std::string_view t, bool enemyAir,
                        bool enemyInf) {
    if (is_noncombat(t) || is_naval_type(t)) return -1;
    long long s;
    if (one_of(t, {"HTK", "FV", "YTNK", "HYD"})) s = enemyAir ? 130 : 50;
    else if (t == "APOC") s = 110;
    else if (one_of(t, {"HTNK", "MTNK", "LTNK", "UTNK"})) s = 100;
    else if (one_of(t, {"TNKD", "TTNK"})) s = 80;   // pricey — rhinos first
    else if (one_of(t, {"MGTK", "TELE", "BFRT", "XCOMET", "MIND", "DISK"})) s = 82;
    else if (one_of(t, {"V3", "SREF"})) s = 70;
    else if (t == "DRON") s = enemyInf ? 30 : 66;
    else if (t == "HOWI") s = 60;
    else if (t == "ROBO") s = 62;
    else if (t == "ZEP") s = 70;
    else if (t == "DTRUCK") s = 40;
    else s = 45;
    if (enemyInf && one_of(t, {"BFRT", "HTK", "FV", "DRON", "HOWI", "YTNK"}))
        s += 18;
    return s;
}

void do_produce_units(World& w, OrderBook& book) {
    int harvN = 0, engiN = 0, dogN = 0, mcvN = 0, combatInf = 0, combatVeh = 0;
    auto bump = [&](std::string_view t, std::string_view cat, int n) {
        if (is_harvester(t)) harvN += n;
        else if (is_engineer(t)) engiN += n;
        else if (is_dog(t)) dogN += n;
        else if (is_mcv(t)) mcvN += n;
        else if (!is_noncombat(t)) {
            if (cat == "infantry") combatInf += n;
            else combatVeh += n;
        }
    };
    for (const auto& u : w.units) bump(u.type, u.category, 1);
    for (const auto& p : w.prod)   // count in-flight production toward caps
        bump(p.type, p.category, (p.state == "ready" ? 0 : 1) + p.queued);
    // an engineer boxed in by our own buildings can never path out — treat
    // him as dead for quota purposes so a reachable replacement gets built
    int trappedEngis = 0;
    for (const auto& u : w.units)
        if (is_engineer(u.type) && w.stillFor.count(u.id) &&
            w.stillFor[u.id] > 400)
            ++trappedEngis;

    int aaVeh = 0, aaInf = 0, artVeh = 0;
    for (const auto& u : w.units) {
        if (one_of(u.type, {"HTK", "FV", "YTNK", "HYD"})) ++aaVeh;
        else if (one_of(u.type, {"FLAKT", "GGI"})) ++aaInf;
        else if (one_of(u.type, {"V3", "SREF", "DRED", "DREDB"})) ++artVeh;
    }
    for (const auto& p : w.prod) {
        const int n = (p.state == "ready" ? 0 : 1) + p.queued;
        if (one_of(p.type, {"HTK", "FV", "YTNK", "HYD"})) aaVeh += n;
        else if (one_of(p.type, {"FLAKT", "GGI"})) aaInf += n;
        else if (one_of(p.type, {"V3", "SREF", "DRED", "DREDB"})) artVeh += n;
    }

    bool enemyAir = false, enemyInf = false;
    for (const auto& e : w.enemies) {
        if (is_air_unit(e.type, e.category)) enemyAir = true;
        else if (e.category == "infantry") enemyInf = true;
    }
    for (const auto& ke : w.enemyU)
        if (is_air_unit(ke.type, ke.category)) enemyAir = true;

    const bool attacked = w.enemyAttackTick > w.tick - 350;

    // engineers pay off twice: grabbing close oil derricks is free income, and
    // raiding a scouted enemy base trades a $500 body for a $2000 building
    const int engiTarget = [&] {
        if (w.neutralSeen.empty() && w.enemyB.empty()) return 0;
        const int cx = w.baseX >= 0 ? w.baseX : w.spawnX;
        const int cy = w.baseY >= 0 ? w.baseY : w.spawnY;
        bool closeNeutral = false;
        for (const auto& kv : w.neutralSeen)
            if (is_capturable_neutral(kv.second.type) &&
                neutral_priority(kv.second.type) >= 50 &&
                sqdist(kv.second.x, kv.second.y, cx, cy) < 55 * 55)
                closeNeutral = true;
        if (closeNeutral) {
            // one engineer per free capturable, capped — derricks are pure
            // income and a trapped engineer shouldn't block replacements
            int freeN = 0;
            for (const auto& kv : w.neutralSeen)
                if (is_capturable_neutral(kv.second.type) &&
                    neutral_priority(kv.second.type) >= 50)
                    ++freeN;
            return std::min(4, std::max(1, freeN));
        }
        if (!w.enemyB.empty() && w.frame >= 4500) return 2;
        if (w.frame < 6000 || combatVeh < 3) return 0;
        return w.enemyB.empty() ? (w.neutralSeen.size() > 4 ? 2 : 1) : 1;
    }();
    const int dogTarget = map_mostly_explored(w) ? 0 : (w.frame < 30000 ? 3 : 1);
    // on maps with no ore at all, capturable derricks are the ONLY economy —
    // reserve every credit for engineers until they are captured; armor and
    // infantry mass can wait until the income engine exists
    int freeDerricks = 0;
    if (w.ore.empty())
        for (const auto& kv : w.neutralSeen)
            if (one_of(kv.second.type, {"CAOILD", "CAMACH"})) ++freeDerricks;
    const bool reserveForEngis =
        freeDerricks > 0 &&
        engiN - trappedEngis < std::min(4, freeDerricks);

    const int harvT = harv_target(w);
    const int conyards = count_kind(w.buildings, is_conyard);
    const int warfac = count_kind(w.buildings, is_warfac);
    const int nTech = count_kind(w.buildings, is_tech);
    int desoN = 0;
    for (const auto& u : w.units) if (u.type == "DESO") ++desoN;
    for (const auto& p : w.prod)
        if (p.type == "DESO") desoN += (p.state == "ready" ? 0 : 1) + p.queued;

    // infantry lane — keep it queued even while the head pauses for income
    if (!w.cancelledLane.count("infantry") &&
        queued_count(w.prod, "infantry") < 2) {
        const Value* cand = nullptr;
        if (engiN - trappedEngis < engiTarget &&
            (w.credits >= 450 || (reserveForEngis && w.credits >= 250)))
            for (std::string_view t : {"SENGINEER", "ENGINEER", "YENGINEER"})
                if ((cand = find_produce_type(w, t))) break;
        if (!cand && !reserveForEngis && dogN < dogTarget && w.credits >= 260)
            for (std::string_view t : {"DOG", "ADOG"})
                if ((cand = find_produce_type(w, t))) break;
        // desolators are the hard counter to the AI's infantry spam — the
        // radiation beam melts conscript waves in seconds
        if (!cand && !reserveForEngis && nTech >= 1 && desoN < 4 &&
            w.credits >= 200)
            cand = find_produce_type(w, "DESO");
        if (!cand && !reserveForEngis) {
            const bool early = warfac == 0;
            int target = early ? 6 : (w.credits > 4000 ? 16 : 12);
            if (attacked) target = std::max(target, 16);
            if (combatInf < target) {
                static const std::unordered_map<std::string_view,
                                                std::vector<std::string_view>>
                    pref = {
                        {"GA", {"GGI", "E1", "DESO", "SNIPE", "TANY", "GHOST", "JUMPJET"}},
                        {"NA", {"DESO", "SHK", "E2", "FLAKT", "BORIS", "IVAN"}},
                        {"YA", {"INIT", "BRUTE", "VIRUS", "YURIPR"}},
                        {"", {"E1", "E2", "INIT", "GGI", "SHK"}},
                    };
                const auto& list = pref.count(w.fac) ? pref.at(w.fac) : pref.at("");
                // AA infantry first when the sky is hostile and we lack it —
                // jumpjets/orcas are what usually kill us
                if (enemyAir && aaInf < 5) {
                    for (std::string_view t : {"FLAKT", "GGI"})
                        if ((cand = find_produce_type(w, t))) break;
                }
                // anti-armor infantry when enemy tanks are on the field
                int enemyVehI = 0;
                for (const auto& e : w.enemies)
                    if (e.category == "vehicle" && !is_civilian(e.type))
                        ++enemyVehI;
                if (!cand && enemyVehI > 0)
                    for (std::string_view t : {"DESO", "TESLA", "GGI", "YURI"})
                        if ((cand = find_produce_type(w, t))) break;
                if (!cand)
                    for (auto t : list)
                        if ((cand = find_produce_type(w, t))) break;
                if (!cand)
                    cand = find_produce(w, "infantry", [](std::string_view t) {
                        return !is_noncombat(t) && !is_dog(t);
                    });
                // if the pick is unaffordable fall back to cheap mass rather
                // than idling the lane — but only under attack; in the build
                // phase we would rather wait a step for a real SHK
                if (cand &&
                    w.credits < unit_cost((*cand)["type"].string()) *
                                    (attacked ? 40 : 60) / 100) {
                    cand = nullptr;
                    if (attacked)
                        for (std::string_view t : {"E2", "E1", "INIT"})
                            if ((cand = find_produce_type(w, t))) break;
                }
            }
        }
        if (cand) book.push_id(*cand, "category");
    }

    // vehicle lane — keep it queued even while the head pauses for income
    if (!w.cancelledLane.count("vehicle") && !reserveForEngis &&
        queued_count(w.prod, "vehicle") < 2) {
        const Value* cand = nullptr;
        int enemyVehN = 0;
        for (const auto& ke : w.enemyU)
            if (ke.category == "vehicle") ++enemyVehN;
        for (const auto& e : w.enemies)
            if (e.category == "vehicle" && !is_civilian(e.type)) ++enemyVehN;
        int dronN = 0;
        for (const auto& u : w.units)
            if (u.type == "DRON") ++dronN;
        for (const auto& p : w.prod)
            if (p.type == "DRON")
                dronN += (p.state == "ready" ? 0 : 1) + p.queued;
        const int supportN = dronN + aaVeh + artVeh;
        const int tankN = combatVeh - supportN;
        const int droneT =
            enemyVehN > 0 ? std::min(4, 2 + enemyVehN / 2) : 2;
        auto tank_pick = [&]() -> const Value* {
            for (std::string_view t :
                 {"APOC", "HTNK", "MTNK", "BFRT", "TTNK", "TNKD", "TELE",
                  "MGTK", "GTGCAN", "LTNK", "UTNK"})
                if (auto* a = find_produce_type(w, t)) return a;
            return nullptr;
        };
        // strong economy first — miners fund everything else; the AI kills
        // ours in waves so keep the count pinned at target (dbg5 draw formula:
        // economy before armor — sentries hold while miners ramp). Never let
        // miner replacement starve us of any armor while under attack
        if (harvN < harvT && w.credits >= 400 &&
            !(attacked && combatVeh == 0 && harvN >= 4))
            cand = harv_candidate(w);
        // expansion MCV once the economy can fund it — a forward refinery
        // near fresh ore shortens round trips drastically
        if (!cand && mcvN == 0 && conyards >= 1 && ore_economy(w) &&
            combatVeh >= 3 && harvN >= 4 && w.credits > 500)
            cand = find_produce(w, "vehicle", is_mcv);
        // keep a tank lead before adding support units
        if (!cand && tankN <= supportN + 3) cand = tank_pick();
        // terror drones are the cheap counter to heavy enemy armor — but only
        // behind a tank core; they are single-use and replace-hungry
        if (!cand && dronN < droneT && tankN >= 3)
            cand = find_produce_type(w, "DRON");
        if (!cand && enemyAir && aaVeh < 5) {
            for (std::string_view t : {"HTK", "FV", "YTNK", "HYD"})
                if ((cand = find_produce_type(w, t))) break;
        }
        // artillery only after the tank line is real — sieging needs escorts;
        // V3s outrange pillboxes and tesla coils, so mass them for turtles
        const int artT = combatVeh >= 4 && !w.enemyB.empty()
                             ? (w.frame > 30000 ? 6 : 4)
                             : 0;
        if (!cand && artVeh < artT) {
            for (std::string_view t : {"V3", "SREF", "DRED", "DREDB"})
                if ((cand = find_produce_type(w, t))) break;
        }
        if (!cand) {
            const Value* best = nullptr;
            long long bestS = -1;
            for (const auto& a : *w.actions) {
                if (a["kind"].string() != "produce" ||
                    a["category"].string() != "vehicle")
                    continue;
                // already flak-heavy — don't let the air bonus spam HTKs
                if (aaVeh >= 4 &&
                    one_of(a["type"].string(), {"HTK", "FV", "YTNK", "HYD"}))
                    continue;
                const long long s =
                    vehicle_score(w, a["type"].string(), enemyAir, enemyInf);
                if (s > bestS) { bestS = s; best = &a; }
            }
            // only start what we can mostly afford — a fresh order that
            // insta-pauses thrashes the lane when cancel refunds kick in.
            // always keep the lane loaded — a paused unit still builds as
            // income arrives; waiting for affordability just idles it
            if (best && w.credits >= unit_cost((*best)["type"].string()) / 10)
                cand = best;
        }
        if (cand && book.push_id(*cand, "category"))
            w.lastVehType = std::string((*cand)["type"].string());
    }

    // aircraft lane
    if (!w.cancelledLane.count("aircraft") &&
        w.credits > 2500 && count_kind(w.buildings, is_radar) >= 1 &&
        !prod_paused(w.prod, "aircraft") && !prod_busy(w.prod, "aircraft")) {
        const Value* cand = nullptr;
        for (std::string_view t : {"ORCA", "BEAG", "SHAD", "SCHP"})
            if ((cand = find_produce_type(w, t))) break;
        if (cand && !enemyAir) book.push_id(*cand, "category");
    }

    // naval lane
    const bool navalMode = w.modeId == "navalwar";
    if (!w.cancelledLane.count("naval") &&
        (navalMode && w.credits >= 800 ||
         (!navalMode && count_kind(w.buildings, is_yard) >= 1 &&
          w.credits > 2000)) &&
        !prod_paused(w.prod, "naval") && !prod_busy(w.prod, "naval")) {
        const Value* best = nullptr;
        long long bestS = -1;
        for (const auto& a : *w.actions) {
            if (a["kind"].string() != "produce" || a["category"].string() != "naval")
                continue;
            const auto t = a["type"].string();
            long long s = 40;
            if (one_of(t, {"DRED", "DREDB", "CARRIER", "CARRIERB", "BSUB"})) s = 80;
            else if (one_of(t, {"SUB", "DEST", "SQD", "DLPH", "AEGIS"})) s = 100;
            else if (t == "HYD") s = 60;
            else if (is_transport(t)) s = 10;
            if (s > bestS) { bestS = s; best = &a; }
        }
        if (best) book.push_id(*best, "category");
    }
}

// ---------------------------------------------------------------------------
// movement helpers
// ---------------------------------------------------------------------------

// Pick this unit's best move/attack_move candidate whose cell is closest to
// (tx,ty). Offered candidates are engine-validated; some lead into the
// unexplored frontier (that's how scouting advances).
const Value* move_candidate(const World& w, const Obj& u, int tx, int ty,
                            const char* kind, bool frontier_first = false) {
    const Value* best = nullptr;
    long long bestS = 1LL << 60;
    for (const auto& a : *w.actions) {
        if (a["kind"].string() != kind || a["unit"].string() != u.id) continue;
        const int x = static_cast<int>(a["x"].integer());
        const int y = static_cast<int>(a["y"].integer());
        long long d = sqdist(x, y, tx, ty);
        if (frontier_first && w.exk[cell_key(x, y)] >= 0) d += 1LL << 40;
        if (d < bestS) { bestS = d; best = &a; }
    }
    return best;
}

// Order unit u toward (tx,ty): long-range march/attack_march when the target
// is explored, else a step candidate (move/attack_move) that advances it.
void order_toward(World& w, OrderBook& book, const Obj& u, int tx, int ty,
                  bool aggressive, int lastKind) {
    auto clamped = w.geom.clamp(tx, ty);
    tx = clamped.first; ty = clamped.second;
    const bool expl = w.hasExplored && w.exk[cell_key(tx, ty)] >= 0;
    const char* lk = aggressive ? "attack_march" : "march";
    if (expl && u.can(lk)) {
        if (book.push_req(u, aggressive ? req::attack_march(w.tick, u.id, tx, ty)
                                        : req::march(w.tick, u.id, tx, ty)))
            w.cmdMem[u.id] = {lastKind, tx, ty, {}, w.tick, u.x, u.y};
        return;
    }
    if (expl && u.can("march")) {
        if (book.push_req(u, req::march(w.tick, u.id, tx, ty)))
            w.cmdMem[u.id] = {lastKind, tx, ty, {}, w.tick, u.x, u.y};
        return;
    }
    // target unexplored: step through offered move candidates toward it
    const Value* c = move_candidate(w, u, tx, ty,
                                    aggressive ? "attack_move" : "move");
    if (!c) c = move_candidate(w, u, tx, ty,
                               aggressive ? "move" : "attack_move");
    if (c && book.push_id(*c))
        w.cmdMem[u.id] = {lastKind, tx, ty, {}, w.tick, u.x, u.y};
}

// ---------------------------------------------------------------------------
// engineers & neutrals
// ---------------------------------------------------------------------------

void do_engineers(World& w, OrderBook& book) {
    std::vector<const Obj*> engis;
    for (const auto& u : w.units) if (is_engineer(u.type)) engis.push_back(&u);
    if (engis.empty()) return;

    std::unordered_set<int> claimed;
    for (const Obj* e : engis) {
        if (book.used.count(e->id)) continue;
        // boxed in by our own buildings — ordering him every step just burns
        // the order budget while pathing fails
        if (w.stillFor.count(e->id) && w.stillFor[e->id] > 400) continue;
        // clear stale goal
        if (w.engineerGoal.count(e->id)) {
            const int g = w.engineerGoal[e->id];
            if (!w.neutralSeen.count(g)) w.engineerGoal.erase(e->id);
        }
        // capture candidates are offered long-range for EVERY capturable on
        // the map — the engine paths the whole way, so the pick must weigh
        // distance and danger, not just target value; blindly taking the
        // first max sends engineers straight through the enemy base to die
        const Value* bestCap = nullptr;
        long long bestP = -1;
        for (const auto& a : *w.actions) {
            const auto k = a["kind"].string();
            if (a["unit"].string() != e->id) continue;
            if (k == "capture") {
                const auto tgt = a["target"].string();
                const int ax = static_cast<int>(a["x"].integer());
                const int ay = static_cast<int>(a["y"].integer());
                long long p = 400;
                for (const auto& n : w.neutrals)
                    if (n.id == tgt) p = neutral_priority(n.type) * 1000;
                for (const auto& en : w.enemies)
                    if (en.id == tgt && en.category == "building")
                        p = is_conyard(en.type) ? 95000 : is_refinery(en.type) ? 92000
                            : is_warfac(en.type) ? 90000 : is_defense_bldg(en.type) ? 30000
                            : 60000;
                // long marches invite interception; routes through their
                // base are near-certain death for a lone engineer — but an
                // engineer already adjacent should still take the capture
                const long long hop = sqdist(e->x, e->y, ax, ay);
                p -= static_cast<long long>(std::sqrt(hop) * 50);
                if (hop > 8 * 8) {
                    long long enD = 1LL << 50;
                    for (const auto& ekv : w.enemyB)
                        enD = std::min(
                            enD, sqdist(ax, ay, ekv.second.x, ekv.second.y));
                    if (enD < 30LL * 30) p -= 200000;
                }
                if (p > bestP) { bestP = p; bestCap = &a; }
            } else if (k == "engineer_repair" && w.credits < 1200) {
                // free repair for damaged critical buildings
                if (bestP < 55000) { bestP = 55000; bestCap = &a; }
            }
        }
        if (bestCap) { book.push_id(*bestCap); continue; }

        // otherwise march toward best neutral (prefer existing goal)
        const Obj* bestN = nullptr;
        int bestScore = -1;
        const int goal = w.engineerGoal.count(e->id) ? w.engineerGoal[e->id] : -1;
        for (const auto& kv : w.neutralSeen) {
            const Obj& n = kv.second;
            if (!is_capturable_neutral(n.type)) continue;
            const int p = neutral_priority(n.type);
            if (p < 30) continue;
            if (claimed.count(kv.first)) continue;
            const long long d = sqdist(e->x, e->y, n.x, n.y);
            int score = p * 1000 - static_cast<int>(std::sqrt(d) * 10);
            // a lone engineer can't survive crossing their base — a derrick
            // sitting inside the enemy camp is a death march, not income
            long long enD = 1LL << 50;
            for (const auto& ekv : w.enemyB)
                enD = std::min(enD,
                               sqdist(n.x, n.y, ekv.second.x, ekv.second.y));
            if (enD < 30LL * 30) score -= 200000;
            if (kv.first == goal) score += 50000;   // stickiness
            if (score > bestScore) { bestScore = score; bestN = &n; }
        }
        if (bestN) {
            claimed.insert(cell_key(bestN->x, bestN->y));
            w.engineerGoal[e->id] = cell_key(bestN->x, bestN->y);
            order_toward(w, book, *e, bestN->x, bestN->y, false, 6);
            continue;
        }
        // no neutral target — infiltrate the scouted enemy base: once adjacent
        // to a building the engine offers `capture` again and we take it. A
        // $500 body for a $2000 building is a trade worth making even thin.
        if (!w.enemyB.empty()) {
            int combatVeh = 0;
            for (const auto& u : w.units)
                if (u.category == "vehicle" && !is_noncombat(u.type)) ++combatVeh;
            if (combatVeh >= 2 || w.phase == 1) {
                // aim at the CLOSEST reachable enemy building — capture range
                // is contact, and deep targets get engineers killed on the
                // approach. a captured pillbox becomes OUR turret inside their
                // base, so perimeter defenses are prime targets too.
                int bx = -1, by = -1;
                long long bestD = std::numeric_limits<long long>::max();
                double cx2 = 0, cy2 = 0;
                for (const auto& kv : w.enemyB) {
                    cx2 += kv.second.x; cy2 += kv.second.y;
                    const long long d = sqdist(e->x, e->y, kv.second.x, kv.second.y);
                    if (d < bestD) { bestD = d; bx = kv.second.x; by = kv.second.y; }
                }
                if (bx >= 0) {
                    const double nb = w.enemyB.size();
                    // flank: approach the cluster from the northwest first —
                    // defenses cluster on the south/east roads toward us
                    const int fx = static_cast<int>(cx2 / nb) - 12;
                    const int fy = static_cast<int>(cy2 / nb) - 10;
                    if (sqdist(e->x, e->y, bx, by) > 22 * 22 &&
                        sqdist(e->x, e->y, fx, fy) > 8 * 8)
                        order_toward(w, book, *e, fx, fy, false, 6);
                    else
                        order_toward(w, book, *e, bx, by, false, 6);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// harvesters
// ---------------------------------------------------------------------------

void do_harvesters(World& w, OrderBook& book) {
    // no ore economy left — harvesters are combat units now (see do_combat
    // desperation); leave them free for the final push
    if (!ore_economy(w)) return;
    static FILE* dbg = [] {
        const char* p = getenv("PULSAR_DEBUG");
        return p ? fopen(p, "a") : nullptr;
    }();
    for (const auto& u : w.units) {
        if (!is_harvester(u.type)) continue;
        if (dbg && w.tick % 160 == 0) {
            const int still = w.stillFor.count(u.id) ? w.stillFor[u.id] : 0;
            fprintf(dbg, "t%d %s@%d,%d cargo=%d still=%d used=%d ore=%zu\n",
                    w.tick, u.id.c_str(), u.x, u.y, u.cargo, still,
                    (int)book.used.count(u.id), w.ore.size());
            fflush(dbg);
        }
        if (book.used.count(u.id)) continue;
        // already home? sitting beside a refinery is safe enough — retreating
        // again just pins it under any enemy camping the base edge
        bool nearRef = false;
        for (const auto& b : w.buildings)
            if (is_refinery(b.type) && sqdist(u.x, u.y, b.x, b.y) <= 49) {
                nearRef = true; break;
            }
        bool danger = false;
        if (!nearRef)
            for (const auto& e : w.enemies)
                if (!is_civilian(e.type) && !is_harvester(e.type) &&
                    sqdist(e.x, e.y, u.x, u.y) <= 16) { danger = true; break; }
        if (danger && w.baseX >= 0) {
            order_toward(w, book, u, w.baseX, w.baseY, false, 7);
            continue;
        }
        // Micromanage only a dead-cycle harvester. Positions jitter in the
        // dock queue, so "still" alone misses parked-full miners; frozen
        // cargo is the reliable tell that the dig/return cycle is dead.
        const int still = w.stillFor.count(u.id) ? w.stillFor[u.id] : 0;
        const int frozen =
            w.harvFrozen.count(u.id) ? w.harvFrozen[u.id].frozen : 0;
        if (still < 10 && frozen < 60) continue;
        const auto& c = w.cmdMem[u.id];
        if (c.kind == 5 && c.tick > w.tick - 120) continue;  // ordered recently

        // loaded or empty — send it toward ore: reaching a field makes real
        // `harvest` candidates appear, and a dig -> full -> auto-return cycle
        // re-bootstraps even for a miner holding a partial load.
        if (w.ore.empty()) continue;
        // a real harvest candidate points it into the dig/return cycle
        const Value* bestA = nullptr;
        long long bestD = 1LL << 50;
        for (const auto& a : *w.actions) {
            if (a["kind"].string() != "harvest" || a["unit"].string() != u.id)
                continue;
            const long long d = sqdist(u.x, u.y,
                static_cast<int>(a["x"].integer()),
                static_cast<int>(a["y"].integer()));
            if (d < bestD) { bestD = d; bestA = &a; }
        }
        if (bestA) {
            if (book.push_id(*bestA))
                w.cmdMem[u.id] = {5, 0, 0, {}, w.tick, u.x, u.y};
            continue;
        }
        // no harvest candidates here yet: march toward nearest known ore
        int ox = -1, oy = -1;
        bestD = 1LL << 50;
        for (const auto& kv : w.ore) {
            const long long d =
                sqdist(u.x, u.y, kv.first % 512, kv.first / 512);
            if (d < bestD) { bestD = d; ox = kv.first % 512; oy = kv.first / 512; }
        }
        if (ox >= 0) order_toward(w, book, u, ox, oy, false, 5);
    }

    // expansion: drive any spare MCV toward the ore cluster farthest from
    // the base, then unpack — a forward conyard anchors a refinery there
    for (const auto& u : w.units) {
        if (!is_mcv(u.type) || book.used.count(u.id)) continue;
        if (w.ore.empty() || w.baseX < 0) continue;
        // centroid of ore cells far from the base
        double sx = 0, sy = 0;
        int n = 0;
        for (const auto& kv : w.ore) {
            const int x = kv.first % 512, y = kv.first / 512;
            if (sqdist(x, y, w.baseX, w.baseY) < 30 * 30) continue;
            sx += x; sy += y; ++n;
        }
        if (n < 8) continue;
        const int tx = static_cast<int>(sx / n), ty = static_cast<int>(sy / n);
        if (sqdist(u.x, u.y, tx, ty) <= 8 * 8) {
            for (const auto& a : *w.actions)
                if (a["kind"].string() == "deploy" &&
                    a["unit"].string() == u.id) {
                    book.push_id(a); break;
                }
            continue;
        }
        order_toward(w, book, u, tx, ty, false, 8);
    }
}

int threat_class(std::string_view t, std::string_view cat) {
    if (cat == "building" || ends_with(t, "CNST") || t == "CAOILD") {
        if (is_conyard(t)) return 14;
        if (is_warfac(t)) return 13;
        if (is_barracks(t)) return 12;
        if (is_refinery(t)) return 12;
        if (is_tech(t)) return 11;
        if (is_sw_building(t)) return 11;
        if (is_radar(t)) return 10;
        if (is_defense_bldg(t)) return 9;
        if (is_power(t)) return 8;
        return 7;
    }
    if (is_harvester(t)) return 13;
    if (is_mcv(t)) return 15;
    if (is_civilian(t) || is_slave(t)) return 0;
    if (is_engineer(t)) return 3;
    return 6;
}

long long army_value(const std::vector<const Obj*>& v) {
    long long s = 0;
    for (const Obj* o : v) s += unit_cost(o->type);
    return s;
}

std::pair<int, int> enemy_anchor(const World& w, int nearX, int nearY) {
    if (w.enemyB.empty()) return {-1, -1};
    // prefer the nearest refinery/warfac — hitting their production and ore
    // line starves the base more effectively than charging the conyard
    {
        double bestD = 1e30;
        int bx = -1, by = -1;
        for (const auto& kv : w.enemyB) {
            if (!is_refinery(kv.second.type) && !is_warfac(kv.second.type))
                continue;
            const double d = sqdist(kv.second.x, kv.second.y, nearX, nearY);
            if (d < bestD) { bestD = d; bx = kv.second.x; by = kv.second.y; }
        }
        if (bx >= 0) return {bx, by};
    }
    // choose the enemy-building cluster nearest to (nearX,nearY): centroid of
    // buildings belonging to the owner whose buildings are closest
    double bestD = 1e30, bx = 0, by = 0;
    // cluster by owner
    std::map<std::string, std::pair<double, double>> sum;
    std::map<std::string, double> wsum;
    for (const auto& kv : w.enemyB) {
        double wt = is_conyard(kv.second.type) ? 3.0 : 1.0;
        sum[kv.second.owner].first += kv.second.x * wt;
        sum[kv.second.owner].second += kv.second.y * wt;
        wsum[kv.second.owner] += wt;
    }
    for (const auto& kv : sum) {
        const double cx = kv.second.first / wsum[kv.first];
        const double cy = kv.second.second / wsum[kv.first];
        const double d = sqdist(static_cast<int>(cx), static_cast<int>(cy),
                                nearX, nearY);
        if (d < bestD) { bestD = d; bx = cx; by = cy; }
    }
    return {static_cast<int>(bx), static_cast<int>(by)};
}

// fill battle bunkers with nearby infantry — 5 garrisoned conscripts inside a
// $500 NABNKR fire from steel cover and out-trade conscript waves several
// times over; it is the single best defense per credit we can field
void do_garrison(World& w, OrderBook& book) {
    std::vector<const Obj*> bunkers;
    for (const auto& b : w.buildings)
        // garrison into a nearly-dead bunker is engine-invalid and, because
        // batches validate atomically, drags the whole step's orders down
        if (b.capacity > 0 && b.occupants < b.capacity && b.health > 40)
            bunkers.push_back(&b);
    if (bunkers.empty()) return;
    for (const Obj* b : bunkers) {
        // in-flight occupants are already inside and no longer in w.units, so
        // re-issuing to walkers each step is idempotent and self-correcting
        int room = b->capacity - std::max(0, b->occupants);
        std::vector<const Obj*> cand;
        for (const auto& u : w.units) {
            // engineers carry the garrison capability too — never feed our
            // $500 capture units to a bunker; E2 mass is what it's for
            if (u.category != "infantry" || !u.can("garrison") ||
                is_engineer(u.type) || is_dog(u.type) ||
                book.used.count(u.id))
                continue;
            if (sqdist(u.x, u.y, b->x, b->y) > 16 * 16) continue;
            cand.push_back(&u);
        }
        std::sort(cand.begin(), cand.end(),
                  [&](const Obj* a, const Obj* b2) {
                      // cheapest occupants first — keep expensive units mobile
                      return unit_cost(a->type) < unit_cost(b2->type);
                  });
        for (const Obj* u : cand) {
            if (room <= 0 || !book.room()) break;
            if (book.push_req(*u, req::garrison(w.tick, u->id, b->id))) --room;
        }
    }
}

void do_combat(World& w, OrderBook& book) {
    // desperation: ore is gone and so is our income — the last surviving army
    // wins. Only all-in when we can plausibly crack their position (a real
    // combat unit, or a base with no defenses left); a lone harvester charging
    // pillboxes just trades the draw for a loss, so instead we turtle
    int realCombat = 0;
    for (const auto& u : w.units)
        if (!is_noncombat(u.type) && !is_dog(u.type)) ++realCombat;
    bool enemyDefended = false;
    for (const auto& kv : w.enemyB)
        if (is_defense_bldg(kv.second.type)) enemyDefended = true;
    const bool desperation = !ore_economy(w) &&
                             (!w.enemyB.empty() || !w.enemyU.empty()) &&
                             (realCombat >= 1 || !enemyDefended);
    std::vector<const Obj*> combat;
    for (const auto& u : w.units)
        if (!is_dog(u.type) &&
            (!is_noncombat(u.type) || (desperation && is_harvester(u.type))))
            combat.push_back(&u);
    if (combat.empty()) return;
    if (desperation) w.phase = 1;

    const int cx = w.baseX >= 0 ? w.baseX : w.spawnX;
    const int cy = w.baseY >= 0 ? w.baseY : w.spawnY;

    // intruders near ANY building — enemies razing a power plant or warfac at
    // the base edge still count as an attack, not background noise
    int intrX = -1, intrY = -1;
    long long intrBest = 1LL << 50;
    int intruders = 0;
    for (const auto& e : w.enemies) {
        if (is_civilian(e.type) || is_slave(e.type)) continue;
        long long d = sqdist(e.x, e.y, cx, cy) - 4 * 4;  // base bias
        for (const auto& b : w.buildings)
            d = std::min(d, sqdist(e.x, e.y, b.x, b.y));
        if (d <= 14 * 14) {
            ++intruders;
            if (d < intrBest) { intrBest = d; intrX = e.x; intrY = e.y; }
        }
    }
    const bool underAttack = intruders > 0;

    const long long armyVal = army_value(combat);
    const bool haveEnemyBase = !w.enemyB.empty();
    const bool tiny = w.mapW > 0 && w.mapH > 0 && w.mapW * w.mapH < 3200;
    long long pushThresh = tiny ? 2200 : (w.frame < 15000 ? 1800 : 11000);
    if (w.optUnits >= 10) pushThresh = std::min(pushThresh, 3000LL);
    if (w.phase == 0 && armyVal >= pushThresh && (haveEnemyBase || !w.enemyU.empty()))
        w.phase = 1;
    else if (w.phase == 1 && armyVal < pushThresh * 35 / 100 && !underAttack)
        w.phase = 0;

    // push target selection
    if (w.phase == 1) {
        auto anchor = enemy_anchor(w, cx, cy);
        if (anchor.first >= 0) { w.pushX = anchor.first; w.pushY = anchor.second; }
        else {
            // no enemy buildings: hunt the freshest sighting, else sweep the
            // unexplored frontier nearest our base
            if (!w.enemyU.empty()) {
                int best = -1;
                for (size_t i = 0; i < w.enemyU.size(); ++i)
                    if (best < 0 || w.enemyU[i].lastSeen > w.enemyU[best].lastSeen)
                        best = static_cast<int>(i);
                w.pushX = w.enemyU[best].x;
                w.pushY = w.enemyU[best].y;
            } else if (w.hasExplored) {
                // enemy hides far away — sweep the unexplored cell farthest
                // from our own base, not the nearest
                long long bestD = -1;
                int bx = -1, by = -1;
                for (int y = 0; y < 512; y += 3)
                    for (int x = 0; x < 512; x += 3)
                        if (w.exk[cell_key(x, y)] < 0 && w.geom.in_map(x, y)) {
                            const long long d = sqdist(x, y, cx, cy);
                            if (d > bestD) { bestD = d; bx = x; by = y; }
                        }
                if (bx >= 0) { w.pushX = bx; w.pushY = by; }
            }
            if (w.pushX < 0) { w.pushX = w.rallyX; w.pushY = w.rallyY; }
        }
    }

    // bucket attack/capture/c4 candidates by unit
    std::unordered_map<std::string, const Value*> atk;
    std::unordered_map<std::string, int> atkScore;
    for (const auto& a : *w.actions) {
        const auto k = a["kind"].string();
        if (k != "attack" && k != "plant_c4" && k != "detonate") continue;
        const std::string uid{a["unit"].string()};
        const std::string tgt{a["target"].string()};
        int s = 5, ehp = 100;
        for (const auto& e : w.enemies)
            if (e.id == tgt) { s = threat_class(e.type, e.category); ehp = e.health; break; }
        if (k == "plant_c4" || k == "detonate") s += 20;
        s = s * 4 + (100 - ehp) / 25;
        if (s > atkScore[uid]) { atkScore[uid] = s; atk[uid] = &a; }
    }

    const size_t defendCount = [&]() -> size_t {
        // during a committed push with a real army, a quarter of the force
        // keeps raiding while the rest defend — otherwise every attack stalls
        // the 100-cell march home and pushes never arrive. In desperation
        // everyone pushes — defense is pointless with no economy to protect
        if (desperation) return 0;
        if (underAttack)
            return (w.phase == 1 && combat.size() > 8) ? combat.size() * 3 / 4
                                                     : combat.size();
        if (w.phase == 1) return combat.size() / 4;
        return combat.size() / 3;
    }();

    size_t idx = 0;
    for (const Obj* u : combat) {
        ++idx;
        if (book.used.count(u->id)) continue;
        auto& last = w.cmdMem[u->id];

        // badly damaged units fall back toward base unless last stand
        if (u->health <= 30 && !underAttack && !desperation && cx >= 0 &&
            !w.enemies.empty()) {
            if (last.tick < w.tick - 6 || last.kind != 3) {
                order_toward(w, book, *u, cx, cy, false, 3);
            }
            continue;
        }

        // desolator drops its radiation field right on the breach — the blob
        // fighting through it melts; our own units keep clear anyway since
        // they're issued orders elsewhere
        if (u->type == "DESO" && underAttack && intrX >= 0 &&
            sqdist(u->x, u->y, intrX, intrY) <= 9 * 9) {
            for (const auto& a : *w.actions)
                if (a["kind"].string() == "deploy" &&
                    a["unit"].string() == u->id) {
                    book.push_id(a); break;
                }
            continue;
        }

        // engage intruders — intercept ~7 cells short on the base-ward side
        // so the tower umbrella overlaps our position; overrunning straight
        // into their blob is how defenders trade 1:2. Raiders (high idx) skip
        // this and keep pushing
        if (underAttack && intrX >= 0 && idx <= defendCount) {
            if (atk.count(u->id)) { book.push_id(*atk[u->id]); continue; }
            const double dx = intrX - cx, dy = intrY - cy;
            const double dist = std::sqrt(dx * dx + dy * dy);
            int hx = intrX, hy = intrY;
            if (dist > 14) {
                hx = static_cast<int>(intrX - dx * 7 / dist);
                hy = static_cast<int>(intrY - dy * 7 / dist);
            }
            const auto& c = last;
            const bool same = c.kind == 4 && std::abs(c.x - hx) <= 4 &&
                              std::abs(c.y - hy) <= 4 && c.tick > w.tick - 12;
            if (!same) {
                order_toward(w, book, *u, hx, hy, true, 4);
                continue;
            }
        }

        // focus fire when enemy in range
        if (atk.count(u->id)) { book.push_id(*atk[u->id]); continue; }

        // push — raiders keep going even when the base is under attack; turning
        // the whole army home every wave means a 100-cell push never lands.
        // Defenders (low idx) handle intruders, raiders (high idx) press on
        if (w.phase == 1 && w.pushX >= 0 && idx > defendCount &&
            (!underAttack || combat.size() > 8)) {
            int px = w.pushX, py = w.pushY;
            // hunt mode: no enemy base known — every other unit sweeps its own
            // far unexplored sector instead of chasing stale sightings home
            if (w.enemyB.empty() && w.hasExplored &&
                (idx % 2 == 0 || w.enemyU.empty())) {
                long long bs = std::numeric_limits<long long>::min();
                int hx2 = -1, hy2 = -1;
                const int sx = u->x + (static_cast<int>(idx % 9) - 4) * 20;
                const int sy = u->y + (static_cast<int>((idx * 5) % 9) - 4) * 20;
                for (int y = 0; y < 512; y += 3)
                    for (int x = 0; x < 512; x += 3)
                        if (w.exk[cell_key(x, y)] < 0 && w.geom.in_map(x, y)) {
                            const long long s =
                                sqdist(x, y, cx, cy) - sqdist(x, y, sx, sy) / 2;
                            if (s > bs) { bs = s; hx2 = x; hy2 = y; }
                        }
                if (hx2 >= 0) { px = hx2; py = hy2; }
            }
            const int hx = static_cast<int>(std::hash<std::string>{}(u->id) % 7) - 3;
            const int hy = static_cast<int>(idx % 7) - 3;
            int tx = px + hx, ty = py + hy;
            // siege units stop ~12 cells short of the objective — towers can't
            // reach them there but their shells still land
            if (one_of(u->type, {"V3", "SREF", "DRED", "DREDB"})) {
                const double dx = tx - u->x, dy = ty - u->y;
                const double dist = std::sqrt(dx * dx + dy * dy);
                if (dist > 14) {
                    const double t = (dist - 12) / dist;
                    tx = static_cast<int>(u->x + dx * t);
                    ty = static_cast<int>(u->y + dy * t);
                }
            }
            auto [cx2, cy2] = w.geom.clamp(tx, ty);
            tx = cx2; ty = cy2;
            const auto& c = last;
            // re-issue if stale, blocked or finished
            bool same = c.kind == 4 && std::abs(c.x - tx) <= 4 &&
                        std::abs(c.y - ty) <= 4 && c.tick > w.tick - 30;
            // detect stuck: same cmd but hasn't moved in a while
            if (same && c.px >= 0 && sqdist(u->x, u->y, c.px, c.py) <= 4 &&
                c.tick < w.tick - 40)
                same = false;
            if (!same) {
                order_toward(w, book, *u, tx, ty, true, 4);
                continue;
            }
            continue;
        }

        // bring strays back toward base staging
        if (cx >= 0 && sqdist(u->x, u->y, cx, cy) > 26 * 26 && !underAttack) {
            const auto& c = last;
            if (c.tick < w.tick - 20 || c.kind != 3) {
                const int ox = static_cast<int>(idx % 5) - 2;
                const int oy = static_cast<int>((idx * 3) % 5) - 2;
                order_toward(w, book, *u, cx + ox, cy + oy, false, 3);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// scouting
// ---------------------------------------------------------------------------

void do_scout(World& w, OrderBook& book) {
    if (!w.hasExplored) return;
    std::vector<const Obj*> scouts;
    for (const auto& u : w.units)
        if (is_dog(u.type)) scouts.push_back(&u);
    // no dogs left — fast vehicles pathfind (drones/flak tracks are quick)
    if (scouts.empty())
        for (const auto& u : w.units)
            if (one_of(u.type, {"DRON", "HTK", "FV", "LTNK"}) &&
                scouts.size() < 2)
                scouts.push_back(&u);
    if (scouts.empty())
        for (const auto& u : w.units)
            if (!is_noncombat(u.type) && u.category == "infantry" &&
                w.phase == 0 && scouts.size() < 1)
                scouts.push_back(&u);

    const int cx = w.baseX >= 0 ? w.baseX : w.spawnX;
    const int cy = w.baseY >= 0 ? w.baseY : w.spawnY;
    if (cx < 0) return;

    auto pick_target = [&](int salt) -> std::pair<int, int> {
        long long bestScore = std::numeric_limits<long long>::min();
        int bx = -1, by = -1;
        for (int y = 0; y < 512; y += 4) {
            // in_map needs x+y ≡ w-1 (mod 2); a pure even grid is never valid
            const int x0 = (w.geom.w - 1 - y) & 1;
            for (int x = x0; x < 512; x += 4) {
                if (w.exk[cell_key(x, y)] >= 0 || !w.geom.in_map(x, y)) continue;
                const long long d = sqdist(x, y, cx, cy);
                if (d > 160 * 160) continue;
                long long score = d / 6 + ((salt * 37 + x * 3 + y * 5) % 97);
                if (score > bestScore) { bestScore = score; bx = x; by = y; }
            }
        }
        return {bx, by};
    };

    int salt = 0;
    for (const Obj* s : scouts) {
        ++salt;
        if (book.used.count(s->id)) continue;
        int tx = -1, ty = -1;
        const int goal = w.scoutGoal.count(s->id) ? w.scoutGoal[s->id] : -1;
        if (goal >= 0 && w.exk[goal] < 0) { tx = goal % 512; ty = goal / 512; }
        if (tx < 0) {
            auto [x, y] = pick_target(salt * 17);
            tx = x; ty = y;
            if (tx >= 0) w.scoutGoal[s->id] = cell_key(tx, ty);
        }
        if (tx < 0) continue;
        // re-issue only when the goal moved or the scout finished/stalled
        const auto& c = w.cmdMem[s->id];
        const int still = w.stillFor.count(s->id) ? w.stillFor[s->id] : 0;
        const bool same = c.kind == 3 && std::abs(c.x - tx) <= 6 &&
                          std::abs(c.y - ty) <= 6 && c.tick > w.tick - 12 &&
                          still < 10;
        if (same) continue;
        const Value* m = move_candidate(w, *s, tx, ty, "move", true);
        if (!m) m = move_candidate(w, *s, tx, ty, "move");
        if (!m) m = move_candidate(w, *s, tx, ty, "attack_move");
        if (m && book.push_id(*m))
            w.cmdMem[s->id] = {3, tx, ty, {}, w.tick, s->x, s->y};
    }
}

// ---------------------------------------------------------------------------
// main decision
// ---------------------------------------------------------------------------

std::vector<std::string> decide(World& w, const Value& view) {
    update_match_info(w);
    update_view(w, view);

    OrderBook book;
    book.cap = w.maxOrders;
    if (book.cap < 1) book.cap = 1;

    do_deploy(w, book);
    do_place(w, book);
    do_repair_sell(w, book);
    do_queue_maintenance(w, book);
    do_produce_building(w, book);
    do_produce_defense(w, book);
    do_produce_units(w, book);
    do_engineers(w, book);
    do_garrison(w, book);
    do_harvesters(w, book);
    do_scout(w, book);
    do_combat(w, book);

    // superweapons (at most one per step)
    for (const auto& s : view["superweapons"].array()) {
        if (!book.room()) break;
        const auto type = s["type"].string();
        const auto tgt = s["target"].string();
        if (tgt == "none") {
            book.orders.push_back(req::superweapon(w.tick, type));
            break;
        }
        int tx = -1, ty = -1;
        auto anchor = enemy_anchor(w, w.baseX >= 0 ? w.baseX : w.spawnX,
                                   w.baseY >= 0 ? w.baseY : w.spawnY);
        if (anchor.first >= 0) { tx = anchor.first; ty = anchor.second; }
        else if (!w.enemyU.empty()) { tx = w.enemyU.front().x; ty = w.enemyU.front().y; }
        else if (w.baseX >= 0) { tx = w.baseX; ty = w.baseY; }
        else { tx = w.spawnX; ty = w.spawnY; }
        if (tx < 0) break;
        if (w.geom.known()) {
            auto c = w.geom.clamp(tx, ty);
            tx = c.first; ty = c.second;
            if (!w.geom.in_map(tx, ty)) break;
        }
        book.orders.push_back(req::superweapon(w.tick, type, tx, ty));
        break;
    }

    static FILE* orderLog = [] {
        const char* p = getenv("PULSAR_ORDERS");
        return p ? fopen(p, "a") : nullptr;
    }();
    if (orderLog) {
        fprintf(orderLog, "t%d:", w.tick);
        for (const auto& o : book.orders) fprintf(orderLog, " %s", o.c_str());
        fprintf(orderLog, "\n");
        fflush(orderLog);
    }

    return book.orders;
}

}  // namespace

int main() {
    World w;
    return ra_arena::run([&](const Value& view) { return decide(w, view); },
                         {.name = "pulsar", .version = "0.2.0",
                          .cache = &w.cache});
}
