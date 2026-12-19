#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <numbers>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace {

using ra_arena::Value;

constexpr int kMapSide = 512;
constexpr double kPi = 3.14159265358979323846;

bool ends_with(std::string_view s, std::string_view suffix) {
    return s.size() >= suffix.size() && s.substr(s.size() - suffix.size()) == suffix;
}
bool starts_with(std::string_view s, std::string_view prefix) {
    return s.size() >= prefix.size() && s.substr(0, prefix.size()) == prefix;
}
int sq(int x) { return x * x; }
double distd(int ax, int ay, int bx, int by) {
    return std::sqrt(static_cast<double>(sq(ax - bx) + sq(ay - by)));
}
int disti(int ax, int ay, int bx, int by) {
    return static_cast<int>(std::lround(distd(ax, ay, bx, by)));
}
int clampi(int v, int lo, int hi) { return std::max(lo, std::min(hi, v)); }
std::uint32_t hashu(std::uint32_t x) {
    x ^= x >> 16; x *= 0x7feb352dU; x ^= x >> 15; x *= 0x846ca68bU; x ^= x >> 16;
    return x;
}
std::uint32_t hashstr(std::string_view s) {
    std::uint32_t h = 2166136261U;
    for (unsigned char c : s) { h ^= c; h *= 16777619U; }
    return h;
}

// ---------------------------------------------------------------------------
// Static rules knowledge used only as fallback.  Live legality always comes
// from the current action candidates and matchInfo type rules.
// ---------------------------------------------------------------------------

bool is_mcv(std::string_view t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
bool is_harvester(std::string_view t) { return t == "CMIN" || t == "HARV" || t == "SMIN"; }
bool is_slave(std::string_view t) { return t == "SLAV"; }
bool is_engineer(std::string_view t) { return t == "ENGINEER" || t == "YENGINEER" || t == "SENGINEER"; }
bool is_dog(std::string_view t) { return t == "ADOG" || t == "DOG"; }
bool is_power(std::string_view t) { return ends_with(t, "POWR") || t == "NANRCT"; }
bool is_refinery(std::string_view t) { return ends_with(t, "REFN"); }
bool is_barracks(std::string_view t) { return t == "GAPILE" || t == "NAHAND" || t == "YABRCK"; }
bool is_war_factory(std::string_view t) { return ends_with(t, "WEAP"); }
bool is_radar(std::string_view t) { return t == "GAAIRC" || t == "AMRADR" || t == "NARADR" || t == "NAPSIS"; }
bool is_lab(std::string_view t) { return t == "GATECH" || t == "NATECH" || t == "YATECH"; }
bool is_yard(std::string_view t) { return ends_with(t, "YARD"); }
bool is_construction(std::string_view t) { return ends_with(t, "CNST"); }
bool is_wall(std::string_view t) { return ends_with(t, "WALL") || t == "GAFWLL"; }
bool is_main_tank(std::string_view t) { return t == "MTNK" || t == "HTNK" || t == "LTNK"; }
bool is_aa_vehicle(std::string_view t) { return t == "FV" || t == "HTK" || t == "YTNK"; }
bool is_siege_vehicle(std::string_view t) { return t == "SREF" || t == "V3" || t == "HOWI" || t == "TELE"; }
bool is_basic_infantry(std::string_view t) { return t == "E1" || t == "E2" || t == "INIT"; }

// VERA exposes the twelve canonical YR land types:
// 0 clear, 1 road, 2 water, 3 rock, 4 wall, 5 resource, 6 beach,
// 7 rough, 8 ice, 9 railroad, 10 tunnel, 11 weeds.
bool land_passable_kind(int k) {
    return k < 0 || !(k == 2 || k == 3 || k == 4);
}
int exit_land_score(int k) {
    if (k == 0) return 130;
    if (k == 1) return 170;
    if (k == 5 || k == 9 || k == 10 || k == 11) return 35;
    if (k == 6 || k == 7 || k == 8) return -45;
    if (k == 2 || k == 3 || k == 4) return -2200;
    return 0;
}

// Foundation rectangles in cells, from the type rules art.  Observation coordinates are
// the foundation's north-west origin, so a building occupies [x, x+w) x [y, y+h).
std::pair<int, int> foundation_size(std::string_view t) {
    if (is_construction(t) || is_yard(t) || t == "NANRCT") return {4, 4};
    if (is_war_factory(t)) return {5, 3};
    if (t == "NAPOWR") return {3, 2};
    if (is_power(t)) return {2, 2};
    if (t == "GAREFN" || t == "NAREFN") return {4, 3};
    if (t == "YAREFN") return {2, 2};
    if (t == "GAPILE") return {3, 2};
    if (t == "NAHAND") return {2, 2};
    if (t == "YABRCK") return {2, 3};
    if (t == "GAAIRC") return {3, 2};
    if (is_radar(t)) return {2, 2};
    if (t == "NATECH" || t == "GADEPT" || t == "NAMISL" || t == "YAGNTC") return {3, 3};
    if (is_lab(t)) return {3, 2};
    if (t == "GTGCAN" || t == "NABNKR") return {2, 2};
    if (t == "NADEPT") return {4, 3};
    if (is_wall(t)) return {1, 1};
    if (t == "TESLA" || t == "ATESLA") return {1, 2};
    return {2, 2};
}

bool rect_overlap(int ax, int ay, int aw, int ah, int bx, int by, int bw, int bh) {
    return ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah;
}

int fallback_price(std::string_view t) {
    struct Entry { std::string_view code; int price; };
    static constexpr Entry entries[] = {
        {"E1",200},{"E2",100},{"INIT",200},{"ADOG",200},{"DOG",200},{"ENGINEER",500},
        {"GGI",400},{"FLAKT",300},{"SHK",500},{"BRUTE",500},{"VIRUS",700},{"YURI",800},
        {"DESO",600},{"SNIPE",600},{"TERROR",200},{"IVAN",600},{"JUMPJET",600},{"SPY",1000},
        {"MTNK",700},{"HTNK",900},{"LTNK",700},{"FV",600},{"HTK",500},{"YTNK",600},
        {"TNKD",900},{"TTNK",1200},{"HOWI",750},{"DRON",500},{"SREF",1200},{"V3",800},
        {"APOC",1750},{"MGTK",1000},{"TELE",1000},{"MIND",1750},{"BFRT",2000},{"CAOS",1000},
        {"DTRUCK",1500},{"CMIN",1400},{"HARV",1400},{"SMIN",1750},{"AMCV",3000},{"SMCV",3000},{"PCV",3000},
        {"ORCA",1200},{"ZEP",2000},{"DISK",1750},
        {"DEST",1000},{"SUB",1000},{"BSUB",2000},{"HYD",600},{"AEGIS",1200},{"DLPH",500},{"SQD",1000},
        {"CARRIER",2000},{"DRED",2000},
        {"GAPOWR",800},{"NAPOWR",600},{"YAPOWR",600},{"GAREFN",2000},{"NAREFN",2000},{"YAREFN",1750},
        {"GAPILE",500},{"NAHAND",500},{"YABRCK",500},{"GAWEAP",2000},{"NAWEAP",2000},{"YAWEAP",2000},
        {"GAAIRC",1000},{"AMRADR",1000},{"NARADR",1000},{"NAPSIS",1000},{"GATECH",2000},{"NATECH",2000},{"YATECH",2000},
        {"GAYARD",1000},{"NAYARD",1000},{"YAYARD",1000},{"GADEPT",800},{"NADEPT",800},
        {"GTGCAN",2000},{"ATESLA",1500},{"TESLA",1500},{"YAPSYT",1500},{"GAPILL",500},{"NALASR",500},
        {"NASAM",1000},{"NAFLAK",1000},{"YAGGUN",1000},{"NABNKR",500},
    };
    for (const auto& e : entries) if (e.code == t) return e.price;
    if (is_wall(t)) return 100;
    return 800;
}

int harvest_capacity(std::string_view t) {
    if (t == "CMIN") return 20;
    if (t == "HARV") return 40;
    if (t == "SMIN") return 20;
    if (t == "SLAV") return 4;
    return 20;
}

// ---------------------------------------------------------------------------
// Snapshot representations copied for the duration of one decision.
// ---------------------------------------------------------------------------

struct Obj {
    std::string id, type, category, owner, mode;
    int x = 0, y = 0, health = 100, cargo = -1, veterancy = 0;
    std::vector<std::string> caps;
    bool building = false;
    bool can(std::string_view what) const {
        for (const auto& c : caps) if (c == what) return true;
        return false;
    }
};

struct Act {
    std::string id, kind, unit, type, category, target;
    int x = -1, y = -1;
};

struct Prod {
    std::string category, type, state;
    int progress = 0, queued = 0;
};

struct SWAvail {
    std::string type, target;
};

struct Cell {
    std::int8_t kind = -1;
    std::uint8_t explored = 0;
    std::uint8_t visible = 0;
    std::uint8_t resource = 0;
    std::uint8_t gems = 0;
    std::uint8_t object = 0;
};

#ifdef AURORA_DEBUG
#include <cstdio>
static std::FILE* aurora_dbg() {
    static std::FILE* f = std::fopen("/tmp/aurora-dbg.log", "a");
    return f;
}
#define ADBG(...) do { if (std::FILE* f = aurora_dbg()) { std::fprintf(f, __VA_ARGS__); std::fputc('\n', f); std::fflush(f); } } while (0)
#else
#define ADBG(...) do {} while (0)
#endif

enum class Task : std::uint8_t { None, Scout, Rally, Attack, Defend, Capture, Harvest, Retreat, Recover };

struct UnitMem {
    std::string alias, type;
    int x = -1000, y = -1000;
    int lastTick = -1000;
    int firstTick = -10000;
    int stationary = 0;
    Task task = Task::None;
    int tx = -1, ty = -1;
    int orderTick = -10000;
    int escapeIndex = 0;
    double angle = 0.0;
    int lastCargo = -1;
    int prevCargo = -1;
    int movedTick = -10000;
    int pathTX = -1, pathTY = -1;
    int pathEndX = -1, pathEndY = -1;
    int pathReplans = 0;
    std::string attackTarget;
};

struct EnemyMark {
    std::string type, category, owner;
    int x = 0, y = 0, health = 100;
    int lastTick = 0;
    bool building = false;
};

struct NeutralMark {
    std::string type;
    int x = 0, y = 0;
    int lastTick = 0;
};

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> channels;
    int cap = 128;
    bool push_raw(std::string order, std::string channel) {
        if (static_cast<int>(orders.size()) >= cap || order.empty()) return false;
        if (!channel.empty() && !channels.insert(channel).second) return false;
        orders.push_back(std::move(order));
        return true;
    }
    bool push(const Act& a) {
        std::string ch;
        if (a.kind == "produce" || a.kind == "hold" || a.kind == "resume" || a.kind == "cancel" || a.kind == "place")
            ch = "lane:" + a.category;
        else if (!a.unit.empty())
            ch = "obj:" + a.unit;
        else if (a.kind == "detonate" && !a.target.empty())
            ch = "target:" + a.target;
        else if (a.kind == "sell_wall")
            ch = "wall:" + std::to_string(a.x) + "," + std::to_string(a.y);
        return push_raw(a.id, ch);
    }
    bool push_request(std::string order, const std::string& actor, bool superweapon = false) {
        return push_raw(std::move(order), superweapon ? std::string("seat") : "obj:" + actor);
    }
};

// ---------------------------------------------------------------------------
// Stateful bot.
// ---------------------------------------------------------------------------

class Aurora {
public:
    ra_arena::MatchCache cache;

    std::vector<std::string> decide(const Value& view) {
        tick = static_cast<int>(view["tick"].integer());
        frame = static_cast<int>(view["frame"].integer());
        parse(view);
        update_map(view);
        update_memory(view);
        update_situation(view);

        OrderBook book;
        book.cap = clampi(static_cast<int>(view["maxOrdersPerStep"].integer(128)), 1, 128);

        handle_deploys(book);
        handle_placements(book);
        handle_repairs(book);
        handle_superweapons(book);
        handle_rallypoints(book);
        handle_building_production(book);
        handle_defense_production(book);
        handle_unit_production(book);
        unstick_units(book);
        handle_harvesters(book);
        handle_engineers(book);
        handle_focus_fire(book);
        handle_scouts(book);
        handle_army(book);

        return std::move(book.orders);
    }

private:
    int tick = 0;
    int frame = 0;
    std::vector<Obj> units, buildings, enemies, allies, neutrals;
    std::vector<Act> actions;
    std::vector<Prod> production;
    std::vector<SWAvail> superweaponList;
    std::unordered_map<std::string, std::vector<int>> actsByUnit;
    std::unordered_map<std::string, std::vector<int>> actsByKind;
    std::array<Cell, kMapSide * kMapSide> cells{};
    std::unordered_map<std::string, UnitMem> mems;
    std::unordered_map<std::string, EnemyMark> enemyMarks;
    std::unordered_map<std::string, NeutralMark> neutralMarks;
    std::unordered_map<std::string, int> rallySetTick;
    std::unordered_map<std::string, int> repairTick;
    std::unordered_map<std::string, int> readyNoPlaceSince;
    std::unordered_map<std::string, int> buildingAtkTick;
    std::unordered_map<std::string, std::string> buildingAtkTarget;

    int credits = 0, powerOut = 0, powerDrain = 0;
    int baseX = 64, baseY = 64;
    int coreX = 64, coreY = 64;
    bool haveBase = false;
    bool enemyTargetValid = false;
    int enemyTX = -1, enemyTY = -1;
    int assaultX = -1, assaultY = -1;
    bool musterCharging = false;
    int musterChargeTick = -10000;
    int musterX = -1, musterY = -1;
    std::string targetOwner;
    int targetSetTick = -10000;
    bool attacking = false;
    bool threatActive = false;
    int defensePostureUntil = -10000;
    int defenseHoldX = -1, defenseHoldY = -1;
    int attackStartTick = -10000;
    int repelledTick = -10000;
    int lastThreatTick = -10000;
    int threatFocusX = -1, threatFocusY = -1, threatFocusTick = -10000;
    int engineersOrdered = 0;
    int resourceCells = 0;
    int resourceNearBase = 0;
    double oreCX = -1, oreCY = -1;
    bool oreKnownNear = false;
    int oreDeployX = -1, oreDeployY = -1;
    int minSeenX = 100000, maxSeenX = -1, minSeenY = 100000, maxSeenY = -1;
    int playerCount = 2;
    int mapW = 512, mapH = 512;
    std::string modeId;
    std::string ownCountry;

    // ---------- parsing ----------

    Obj parse_obj(const Value& v, bool building) {
        Obj o;
        o.id = std::string(v["id"].string());
        o.type = std::string(v["type"].string());
        o.category = std::string(v["category"].string());
        o.owner = std::string(v["owner"].string());
        o.mode = std::string(v["mode"].string());
        o.x = static_cast<int>(v["x"].integer());
        o.y = static_cast<int>(v["y"].integer());
        o.health = static_cast<int>(v["health"].integer(100));
        o.cargo = static_cast<int>(v["cargo"].integer(-1));
        o.veterancy = static_cast<int>(v["veterancy"].integer(0));
        for (const auto& c : v["capabilities"].array()) o.caps.emplace_back(c.string());
        o.building = building || o.category == "building";
        return o;
    }

    void parse(const Value& view) {
        units.clear(); buildings.clear(); enemies.clear(); allies.clear(); neutrals.clear();
        actions.clear(); production.clear(); superweaponList.clear(); actsByUnit.clear(); actsByKind.clear();
        for (const auto& v : view["units"].array()) units.push_back(parse_obj(v, false));
        for (const auto& v : view["buildings"].array()) buildings.push_back(parse_obj(v, true));
        for (const auto& v : view["enemies"].array()) enemies.push_back(parse_obj(v, false));
        for (const auto& v : view["allies"].array()) allies.push_back(parse_obj(v, false));
        for (const auto& v : view["neutralBuildings"].array()) neutrals.push_back(parse_obj(v, true));

        for (const auto& a : view["actions"].array()) {
            Act z;
            z.id = std::string(a["id"].string());
            z.kind = std::string(a["kind"].string());
            z.unit = std::string(a["unit"].string());
            z.type = std::string(a["type"].string());
            z.category = std::string(a["category"].string());
            z.target = std::string(a["target"].string());
            z.x = static_cast<int>(a["x"].integer(-1));
            z.y = static_cast<int>(a["y"].integer(-1));
            const int idx = static_cast<int>(actions.size());
            actions.push_back(std::move(z));
            if (!actions[idx].unit.empty()) actsByUnit[actions[idx].unit].push_back(idx);
            actsByKind[actions[idx].kind].push_back(idx);
        }
        for (const auto& p : view["production"].array()) {
            Prod q;
            q.category = std::string(p["category"].string());
            q.type = std::string(p["type"].string());
            q.state = std::string(p["state"].string());
            q.progress = static_cast<int>(p["progress"].integer());
            q.queued = static_cast<int>(p["queued"].integer());
            production.push_back(std::move(q));
        }
        for (const auto& sw : view["superweapons"].array()) {
            SWAvail z;
            z.type = std::string(sw["type"].string());
            z.target = std::string(sw["target"].string());
            superweaponList.push_back(std::move(z));
        }
        credits = static_cast<int>(view["economy"]["credits"].integer(0));
        powerOut = static_cast<int>(view["economy"]["powerOutput"].integer(0));
        powerDrain = static_cast<int>(view["economy"]["powerDrain"].integer(0));

        playerCount = 0;
        ownCountry.clear();
        for (const auto& p : view["players"].array()) {
            if (!p["defeated"].boolean()) ++playerCount;
            if (p["own"].boolean()) ownCountry = std::string(p["country"].string());
        }
        if (playerCount <= 0) playerCount = 2;
        modeId = std::string(cache.info()["mode"]["id"].string());
        mapW = clampi(static_cast<int>(cache.info()["map"]["width"].integer(512)), 1, 512);
        mapH = clampi(static_cast<int>(cache.info()["map"]["height"].integer(512)), 1, 512);
    }

    void update_map(const Value& view) {
        for (auto& c : cells) c.visible = 0;
        minSeenX = 100000; maxSeenX = -1; minSeenY = 100000; maxSeenY = -1;
        auto observe = [&](int x, int y) {
            minSeenX = std::min(minSeenX, x); maxSeenX = std::max(maxSeenX, x);
            minSeenY = std::min(minSeenY, y); maxSeenY = std::max(maxSeenY, y);
        };
        for (const auto& row : view["exploredTerrain"].array()) {
            const int y = static_cast<int>(row["y"].integer(-1));
            const int x0 = static_cast<int>(row["x"].integer(512));
            const auto str = row["cells"].string();
            if (y < 0 || y >= kMapSide) continue;
            for (std::size_t i = 0; i < str.size(); ++i) {
                const int x = x0 + static_cast<int>(i);
                if (x < 0 || x >= kMapSide) continue;
                const auto d = ra_arena::decode_explored_cell(str[i]);
                if (d.kind < 0) continue;
                Cell& c = cells[y * kMapSide + x];
                c.kind = static_cast<std::int8_t>(d.kind);
                c.explored = 1;
                c.visible = d.visible ? 1 : 0;
                if (d.kind == 5) c.resource = 1;
                observe(x, y);
            }
        }
        for (const auto& t : view["terrain"].array()) {
            const int x = static_cast<int>(t["x"].integer(-1));
            const int y = static_cast<int>(t["y"].integer(-1));
            if (x < 0 || x >= kMapSide || y < 0 || y >= kMapSide) continue;
            Cell& c = cells[y * kMapSide + x];
            const int kind = static_cast<int>(t["kind"].integer(-1));
            if (kind >= 0) c.kind = static_cast<std::int8_t>(kind);
            c.explored = 1;
            c.visible = 1;
            const bool hasObject = !std::string(t["object"].string()).empty() || !std::string(t["overlay"].string()).empty();
            c.object = hasObject ? 1 : 0;
            if (kind == 5) {
                c.resource = 1;
                c.gems = t["gems"].boolean() ? 1 : 0;
            } else if (c.resource) {
                // A visible non-resource sample means the field really was depleted.
                c.resource = 0;
                c.gems = 0;
            }
            observe(x, y);
        }
    }

    // Native MapClass::In_Bounds diamond: the scenario's allocated cells are exactly
    // those passing this test.  matchInfo width/height are the diamond parameters, NOT
    // the x/y extent — raw coordinates range far beyond them in the iso frame, and
    // cells outside the diamond do not exist at all.  Ordering a unit into one is an
    // engine-validation failure, which means an instant forfeit.
    bool in_map_diamond(int x, int y) const {
        const int sum = x + y;
        return sum > mapW && (x - y) < mapW && (y - x) < mapW && sum <= mapW + 2 * mapH;
    }

    bool explored(int x, int y) const {
        if (x < 0 || x >= kMapSide || y < 0 || y >= kMapSide) return false;
        return cells[y * kMapSide + x].explored != 0;
    }
    bool visible(int x, int y) const {
        if (x < 0 || x >= kMapSide || y < 0 || y >= kMapSide) return false;
        return cells[y * kMapSide + x].visible != 0;
    }

    // ---------- memory and situation ----------

    void update_memory(const Value&) {
        std::unordered_set<std::string> seen;
        for (const Obj& o : units) {
            seen.insert(o.id);
            auto it = mems.find(o.id);
            if (it == mems.end()) {
                // Own aliases are nominally step-local.  If the implementation renumbers one,
                // adopt the nearest unmatched previous record of the same type; the old alias
                // is never used in a command, only as a continuity hint.
                std::string bestKey;
                int bestD = 999;
                for (const auto& [key, m] : mems) {
                    if (seen.count(key) || m.type != o.type || tick - m.lastTick > 2) continue;
                    const int d = disti(o.x, o.y, m.x, m.y);
                    if (d < bestD && d <= 7) { bestD = d; bestKey = key; }
                }
                if (!bestKey.empty()) {
                    UnitMem m = mems[bestKey];
                    mems.erase(bestKey);
                    m.alias = o.id;
                    it = mems.emplace(o.id, std::move(m)).first;
                } else {
                    UnitMem m;
                    m.alias = o.id;
                    m.type = o.type;
                    m.firstTick = tick;
                    m.angle = static_cast<double>(hashstr(o.id) % 628) / 100.0;
                    it = mems.emplace(o.id, std::move(m)).first;
                }
            }
            UnitMem& m = it->second;
            if (!o.building) mark_verified(o.x, o.y);
            if (m.x == o.x && m.y == o.y && m.lastTick == tick - 1) ++m.stationary;
            else m.stationary = 0;
            if (m.x != o.x || m.y != o.y) m.movedTick = tick;
            // Empirical cliff detection.  A unit holding an active carrot order that has
            // not crossed even one cell for a long stretch is not "slow" — the ground
            // ahead is physically blocked in a way the terrain kind cannot show.  Stamp
            // a permanent penalty into the forward edge so every future A* query routes
            // around the trap.  The penalty lands ahead of the unit toward its carrot,
            // which is where the unseen obstruction actually is; repeated failures push
            // the cost past the hard-block threshold within a few dozen ticks.
            if ((m.stationary == 14 || m.stationary == 26 || m.stationary == 44 ||
                 (m.stationary > 44 && m.stationary % 30 == 0)) &&
                m.pathTX >= 0 && tick - m.orderTick < 60 &&
                (m.task == Task::Attack || m.task == Task::Defend || m.task == Task::Rally ||
                 m.task == Task::Scout || m.task == Task::Capture)) {
                const double ddx = m.pathEndX - o.x, ddy = m.pathEndY - o.y;
                const double dl = std::sqrt(ddx * ddx + ddy * ddy);
                if (dl > 0.5) {
                    const int ahX = o.x + static_cast<int>(std::lround(ddx / dl * 2.0));
                    const int ahY = o.y + static_cast<int>(std::lround(ddy / dl * 2.0));
                    // Crowd blindness guard: a unit boxed in by friends is jammed, not
                    // cliff-blocked.  Stamping the corridor mouth in that situation
                    // poisons perfectly passable ground and reroutes the whole army into
                    // worse terrain, so penalties only land when the forward edge is
                    // clear of every friendly body.
                    bool crowdedAhead = false;
                    for (const Obj& other : units) {
                        if (other.id == o.id) continue;
                        if (disti(other.x, other.y, ahX, ahY) <= 1) { crowdedAhead = true; break; }
                    }
                    if (!crowdedAhead) {
                        stamp_nav_penalty(ahX, ahY, 85, 1);
                        ADBG("t%d navpen %s at(%d,%d) fwd(%d,%d) stat%d", tick, o.id.c_str(), o.x, o.y, ahX, ahY, m.stationary);
                    }
                }
            }
            m.type = o.type;
            m.x = o.x; m.y = o.y;
            m.lastTick = tick;
            m.prevCargo = m.lastCargo;
            m.lastCargo = o.cargo;
        }
        for (auto it = mems.begin(); it != mems.end();) {
            if (!seen.count(it->first) && tick - it->second.lastTick > 3) it = mems.erase(it);
            else ++it;
        }

        // Enemy positions.  Buildings use exact positions; mobile objects are deliberately
        // coarse because their aliases may change when they leave sight.
        for (const Obj& e : enemies) {
            const bool eb = e.building || is_construction(e.type) || is_power(e.type) || is_refinery(e.type) ||
                            is_war_factory(e.type) || is_barracks(e.type) || is_radar(e.type) || is_lab(e.type);
            std::string key;
            if (eb) key = "b:" + e.type + ":" + std::to_string(e.x) + ":" + std::to_string(e.y);
            else key = "u:" + e.owner + ":" + e.type + ":" + std::to_string(e.x / 4) + ":" + std::to_string(e.y / 4);
            EnemyMark& m = enemyMarks[key];
            if (!eb) mark_verified(e.x, e.y);
            m.type = e.type; m.category = e.category; m.owner = e.owner;
            m.x = e.x; m.y = e.y; m.health = e.health; m.lastTick = tick; m.building = eb;
        }
        for (auto it = enemyMarks.begin(); it != enemyMarks.end();) {
            EnemyMark& m = it->second;
            bool erase = false;
            if (!m.building && tick - m.lastTick > 180) erase = true;
            if (m.building && tick - m.lastTick > 2 && visible(m.x, m.y)) erase = true;
            if (erase) it = enemyMarks.erase(it);
            else ++it;
        }

        for (const Obj& n : neutrals) {
            const std::string key = n.type + ":" + std::to_string(n.x) + ":" + std::to_string(n.y);
            NeutralMark& m = neutralMarks[key];
            m.type = n.type; m.x = n.x; m.y = n.y; m.lastTick = tick;
        }
        // Once the same building is ours it is no longer a capture target.
        for (auto it = neutralMarks.begin(); it != neutralMarks.end();) {
            bool owned = false;
            for (const Obj& b : buildings)
                if (b.type == it->second.type && disti(b.x, b.y, it->second.x, it->second.y) <= 3) owned = true;
            for (const Obj& e : enemies)
                if (e.building && disti(e.x, e.y, it->second.x, it->second.y) <= 3) owned = true;
            if (owned) it = neutralMarks.erase(it);
            else ++it;
        }
    }

    template <typename Pred>
    int count_buildings(Pred pred) const {
        int n = 0;
        for (const Obj& b : buildings) if (pred(b.type)) ++n;
        return n;
    }
    template <typename Pred>
    int count_units(Pred pred) const {
        int n = 0;
        for (const Obj& u : units) if (pred(u.type)) ++n;
        return n;
    }
    template <typename Pred>
    int count_production(Pred pred, std::string_view onlyCategory = {}) const {
        int n = 0;
        for (const Prod& p : production) {
            if (!onlyCategory.empty() && p.category != onlyCategory) continue;
            if (pred(p.type)) n += 1 + std::max(0, p.queued);
        }
        return n;
    }
    int lane_pipeline(std::string_view category) const {
        int n = 0;
        for (const Prod& p : production) if (p.category == category) n += 1 + std::max(0, p.queued);
        return n;
    }
    bool type_in_production(std::string_view type) const {
        for (const Prod& p : production) if (p.type == type) return true;
        return false;
    }
    int price(std::string_view type) const {
        if (const Value* v = cache.type(type)) {
            if ((*v)["price"].kind() == Value::Kind::Int)
                return static_cast<int>((*v)["price"].integer(fallback_price(type)));
        }
        return fallback_price(type);
    }

    void update_situation(const Value&) {
        // Base anchor: construction yards are best, then any building, then the MCV.
        long long sx = 0, sy = 0, sw = 0;
        for (const Obj& b : buildings) {
            int w = is_construction(b.type) ? 8 : (is_refinery(b.type) || is_war_factory(b.type) ? 3 : 1);
            sx += static_cast<long long>(b.x) * w; sy += static_cast<long long>(b.y) * w; sw += w;
        }
        if (sw == 0) {
            for (const Obj& u : units) if (is_mcv(u.type)) { sx = u.x; sy = u.y; sw = 1; break; }
        }
        if (sw) {
            baseX = static_cast<int>(sx / sw); baseY = static_cast<int>(sy / sw);
            haveBase = true;
        }
        coreX = baseX; coreY = baseY;
        for (const Obj& b : buildings) {
            if (is_construction(b.type)) { coreX = b.x; coreY = b.y; break; }
        }

        // Resource statistics.  Scanning the small persistent grid is far below the CPU budget.
        resourceCells = 0; resourceNearBase = 0;
        int nearestOreX = -1, nearestOreY = -1, nearestOreD = 9999;
        for (int y = 0; y < kMapSide; ++y) {
            for (int x = 0; x < kMapSide; ++x) {
                const Cell& c = cells[y * kMapSide + x];
                if (!c.resource) continue;
                ++resourceCells;
                const int d = disti(x, y, baseX, baseY);
                if (d < 28) ++resourceNearBase;
                if (d < nearestOreD) { nearestOreD = d; nearestOreX = x; nearestOreY = y; }
            }
        }
        // Use the local cluster around the nearest resource cell, not merely cells inside a
        // small base radius.  Slave miners in particular cannot tolerate a refinery placed
        // twenty cells on the wrong side of the construction yard.
        double ox = 0, oy = 0; int on = 0;
        if (nearestOreD < 38) {
            for (int y = 0; y < kMapSide; ++y) {
                for (int x = 0; x < kMapSide; ++x) {
                    const Cell& c = cells[y * kMapSide + x];
                    if (!c.resource) continue;
                    if (disti(x, y, nearestOreX, nearestOreY) <= 13) { ox += x; oy += y; ++on; }
                }
            }
        }
        if (on) {
            oreCX = ox / on; oreCY = oy / on; oreKnownNear = true;
            oreDeployX = static_cast<int>(oreCX); oreDeployY = static_cast<int>(oreCY);
            double bestDeploy = 1e9;
            const int ccx = static_cast<int>(oreCX), ccy = static_cast<int>(oreCY);
            for (int yy = ccy - 8; yy <= ccy + 8; ++yy) {
                for (int xx = ccx - 8; xx <= ccx + 8; ++xx) {
                    if (xx < 0 || yy < 0 || xx >= kMapSide || yy >= kMapSide) continue;
                    const Cell& c = cells[yy * kMapSide + xx];
                    if (!c.explored || c.resource || c.object) continue;
                    // Rough/beach are traversable deployment rim, but clear or road cells make
                    // the mobile miner's unpacking and slave spread substantially more reliable.
                    if (!land_passable_kind(c.kind)) continue;
                    const double ring = distd(xx, yy, oreCX, oreCY);
                    if (ring > 7.5) continue;
                    bool crowded = false;
                    for (const Obj& u : units)
                        if (disti(xx, yy, u.x, u.y) <= 1) { crowded = true; break; }
                    if (crowded) continue;
                    // Prefer the base-side rim of the field.  Deploying in the middle of the
                    // ore both invites occupation conflicts and leaves less room for slaves.
                    const double sc = std::abs(ring - 4.4) * 10.0 + disti(xx, yy, baseX, baseY) * 0.65 +
                                      (c.kind == 0 || c.kind == 1 ? 0.0 : 8.0);
                    if (sc < bestDeploy) { bestDeploy = sc; oreDeployX = xx; oreDeployY = yy; }
                }
            }
        } else oreKnownNear = false;

        // Choose an enemy owner/base.  In free-for-all prefer the nearest established base,
        // with a sticky target to avoid oscillation.
        struct OwnerStat {
            double x = 0, y = 0, value = 0;
            int buildings = 0, mobile = 0;
            int last = -10000;
        };
        std::unordered_map<std::string, OwnerStat> stats;
        for (const auto& [key, m] : enemyMarks) {
            (void)key;
            std::string owner = m.owner.empty() ? "unknown" : m.owner;
            OwnerStat& s = stats[owner];
            const int v = price(m.type);
            if (m.building) {
                s.x += m.x * (v + 500); s.y += m.y * (v + 500); s.value += v + 500;
                ++s.buildings;
            } else {
                s.x += m.x * v; s.y += m.y * v; s.value += v;
                ++s.mobile;
            }
            s.last = std::max(s.last, m.lastTick);
        }
        double bestScore = -1e100;
        std::string bestOwner;
        double bestX = 0, bestY = 0;
        for (const auto& [owner, s] : stats) {
            if (s.value <= 0 || s.buildings == 0) continue;
            const double cx = s.x / s.value, cy = s.y / s.value;
            const double d = distd(baseX, baseY, static_cast<int>(cx), static_cast<int>(cy));
            double score = 1200.0 - d * 8.0 + std::min(4000.0, s.value) * 0.03;
            if (owner == targetOwner) score += 500.0;
            if (score > bestScore) { bestScore = score; bestOwner = owner; bestX = cx; bestY = cy; }
        }
        if (!bestOwner.empty()) {
            if (targetOwner != bestOwner && tick - targetSetTick < 80 && enemyTargetValid) {
                // Keep the old target briefly unless it vanished entirely.
                if (!stats.count(targetOwner)) {
                    targetOwner = bestOwner;
                    enemyTX = static_cast<int>(bestX); enemyTY = static_cast<int>(bestY);
                    targetSetTick = tick;
                }
            } else if (targetOwner != bestOwner || tick - targetSetTick > 30) {
                targetOwner = bestOwner;
                enemyTX = static_cast<int>(bestX); enemyTY = static_cast<int>(bestY);
                targetSetTick = tick;
            }
            enemyTargetValid = true;
        } else {
            // Fall back to fresh mobile contact if no building is known.
            int bx = 0, by = 0, bn = 0;
            for (const Obj& e : enemies) {
                if (!e.building) { bx += e.x; by += e.y; ++bn; }
            }
            if (bn) {
                enemyTX = bx / bn; enemyTY = by / bn; enemyTargetValid = true;
                targetOwner.clear();
            } else if (!enemyTargetValid) {
                enemyTX = enemyTY = -1;
            }
        }

        if (enemyTargetValid) {
            // Choose the accessible edge of the selected base.  Construction yards are valuable,
            // but diving straight at them makes tanks run a gauntlet of every defense; attacking
            // the nearest worthwhile edge object lets the spearhead peel the base layer by layer.
            double bestV = -1e100;
            int bx = enemyTX, by = enemyTY;
            for (const auto& [key, m] : enemyMarks) {
                (void)key;
                if (!m.building) continue;
                if (!targetOwner.empty() && (m.owner.empty() ? "unknown" : m.owner) != targetOwner) continue;
                double v = price(m.type) + (is_construction(m.type) ? 1000 : 0) + (is_war_factory(m.type) ? 500 : 0);
                if (is_antiair_defense(m.type)) v -= 1100;
                else if (is_defense_structure(m.type)) v += 260;
                v -= disti(m.x, m.y, baseX, baseY) * 210.0;
                if (v > bestV) { bestV = v; bx = m.x; by = m.y; }
            }
            if (bestV > -1e99) { enemyTX = bx; enemyTY = by; }
        }

        if (enemyTargetValid) {
            double dx = enemyTX - baseX, dy = enemyTY - baseY;
            const double len = std::sqrt(dx * dx + dy * dy);
            if (len > 4.0) {
                dx /= len; dy /= len;
                const double pull = std::min(7.0, std::max(2.5, len * 0.28));
                assaultX = clampi(enemyTX - static_cast<int>(std::lround(dx * pull)), 0, kMapSide - 1);
                assaultY = clampi(enemyTY - static_cast<int>(std::lround(dy * pull)), 0, kMapSide - 1);
            } else {
                assaultX = enemyTX; assaultY = enemyTY;
            }
        } else {
            assaultX = assaultY = -1;
        }
    }

    bool small_map() const {
        return mapW > 0 && mapH > 0 && (std::max(mapW, mapH) <= 62 || mapW * mapH <= 3400);
    }

    bool close_quarters() const {
        return enemyTargetValid && disti(baseX, baseY, enemyTX, enemyTY) <= 38;
    }

    // ---------- order helpers ----------

    const Obj* find_own(const std::string& id) const {
        for (const Obj& u : units) if (u.id == id) return &u;
        return nullptr;
    }
    UnitMem* mem_for(const std::string& id) {
        auto it = mems.find(id);
        return it == mems.end() ? nullptr : &it->second;
    }

    bool same_target(const UnitMem& m, Task task, int x, int y) const {
        return m.task == task && disti(m.tx, m.ty, x, y) <= 2;
    }

    bool issue_move(OrderBook& book, const Obj& u, UnitMem& m, int x, int y,
                    bool attack, Task task, int tolerance = 2, int cooldown = 12) {
        x = clampi(x, 0, kMapSide - 1); y = clampi(y, 0, kMapSide - 1);
        if (disti(u.x, u.y, x, y) <= tolerance) {
            if (m.task == task) { m.tx = x; m.ty = y; }
            return false;
        }
        if (same_target(m, task, x, y) && tick - m.orderTick < cooldown && m.stationary < 7) return false;
        if (same_target(m, task, x, y) && m.stationary < 3 && tick - m.orderTick < cooldown * 2) return false;

        // Raw requests must survive engine validation or the game is a forfeit; walk the
        // objective back to the nearest verified-passable cell first.
        int vx = x, vy = y;
        if (!sanitize_march_target(u.x, u.y, vx, vy)) return false;
        std::string req;
        if (attack) {
            if (u.can("attack_march")) req = ra_arena::request::attack_march(tick, u.id, vx, vy);
            else if (u.can("attack_move")) req = ra_arena::request::attack_move(tick, u.id, vx, vy);
            else if (u.can("move")) req = ra_arena::request::move(tick, u.id, vx, vy);
            else if (u.can("march")) req = ra_arena::request::march(tick, u.id, vx, vy);
        } else {
            // Long non-combat relocation is a strategic march.  Plain move is reserved by
            // the engine for nearby validated cells and can be rejected merely because the
            // destination is outside the local move envelope.
            if (u.can("march")) req = ra_arena::request::march(tick, u.id, vx, vy);
            else if (u.can("move")) req = ra_arena::request::move(tick, u.id, vx, vy);
        }
        if (req.empty()) return false;
        if (!book.push_request(req, u.id)) return false;
        m.task = task; m.tx = x; m.ty = y; m.orderTick = tick;
        return true;
    }

    // Pick a standable cell next to an occupied objective.  Marching at the foundation
    // cell of a building can fail validation; the practical capture/enter order is given
    // only after the unit is genuinely adjacent.
    bool approach_cell(const Obj& u, int x, int y, int& outX, int& outY) const {
        int best = 100000;
        outX = x; outY = y;
        for (int yy = y - 4; yy <= y + 4; ++yy) {
            for (int xx = x - 4; xx <= x + 4; ++xx) {
                if (xx < 0 || yy < 0 || xx >= kMapSide || yy >= kMapSide) continue;
                const int ring = disti(xx, yy, x, y);
                if (ring < 1 || ring > 4) continue;
                bool occupied = false;
                for (const Obj& b : buildings)
                    if (disti(xx, yy, b.x, b.y) <= 2) { occupied = true; break; }
                for (const Obj& e : enemies)
                    if ((e.building || e.category == "building") && disti(xx, yy, e.x, e.y) <= 2) occupied = true;
                // Neutral building centers represent multi-cell foundations.  In particular
                // the cell one north of an oil derrick is still inside its footprint, so a
                // march there is admitted but can never produce a route.
                for (const Obj& n : neutrals)
                    if (disti(xx, yy, n.x, n.y) <= 2) occupied = true;
                for (const Obj& v : units)
                    if (v.id != u.id && disti(xx, yy, v.x, v.y) <= 1) occupied = true;
                if (occupied) continue;
                int terrainPenalty = 0;
                if (explored(xx, yy)) {
                    const Cell& c = cells[yy * kMapSide + xx];
                    if (c.resource || c.object || !land_passable_kind(c.kind)) continue;
                    if (c.kind == 6 || c.kind == 7) terrainPenalty = 8;
                }
                const int score = ring * 30 + disti(xx, yy, u.x, u.y) + terrainPenalty + (explored(xx, yy) ? 0 : 18);
                if (score < best) { best = score; outX = xx; outY = yy; }
            }
        }
        return best < 100000;
    }


    // ---------- waypoint navigation ----------
    // The engine's native long-range planner fails inside base clutter and narrow
    // corridors: units oscillate on the spot while their march is re-planned into a
    // wall.  march_path delegates waypoint following to the native plan mode, so the
    // bot supplies the route itself from the persistent exploration grid.
    std::vector<std::uint8_t> navBlock;
    int navBlockTick = -1;
    std::vector<int> navG, navGenArr, navParent;
    int navGeneration = 0;
    // Empirical passability memory.  The observation exposes terrain kinds but neither
    // elevation nor cliffs, so cells that read as open ground can be physically
    // unreachable — plot islands are ringed by exactly such traps.  The only ground
    // truth available is movement evidence: a unit that keeps failing to advance toward
    // its carrot reveals a blocked edge.  Penalties are permanent for the match because
    // the terrain truth they encode is static.
    std::vector<std::int16_t> navPenalty;
    // Positive passability evidence: cells any unit — ours or theirs — has actually been
    // observed standing on are proven walkable in the engine's true movement model,
    // cliffs and all.  Routing strongly prefers them, so the moment any unit blazes a
    // working corridor the whole army follows the proof instead of re-testing the cliff
    // face that merely *reads* as open ground.
    std::vector<std::uint8_t> navVerified;
    void mark_verified(int x, int y) {
        if (x < 0 || y < 0 || x >= kMapSide || y >= kMapSide) return;
        if (navVerified.size() != cells.size()) navVerified.assign(cells.size(), 0);
        navVerified[y * kMapSide + x] = 1;
    }
    bool cell_verified(int x, int y) const {
        if (x < 0 || y < 0 || x >= kMapSide || y >= kMapSide) return false;
        return !navVerified.empty() && navVerified[y * kMapSide + x];
    }
    void stamp_nav_penalty(int x, int y, int amount, int radius = 1) {
        if (navPenalty.size() != cells.size()) navPenalty.assign(cells.size(), 0);
        for (int yy = y - radius; yy <= y + radius; ++yy)
            for (int xx = x - radius; xx <= x + radius; ++xx) {
                if (xx < 0 || yy < 0 || xx >= kMapSide || yy >= kMapSide) continue;
                std::int16_t& v = navPenalty[yy * kMapSide + xx];
                v = static_cast<std::int16_t>(std::min(240, v + amount));
            }
    }

    void rebuild_navblock() {
        if (navBlockTick == tick) return;
        navBlockTick = tick;
        const std::size_t n = cells.size();
        if (navBlock.size() != n) navBlock.assign(n, 0);
        else std::fill(navBlock.begin(), navBlock.end(), 0);
        auto stamp = [&](int x, int y, int w, int h) {
            for (int yy = y; yy < y + h; ++yy)
                for (int xx = x; xx < x + w; ++xx)
                    if (xx >= 0 && yy >= 0 && xx < kMapSide && yy < kMapSide) navBlock[yy * kMapSide + xx] = 1;
        };
        for (const Obj& b : buildings) {
            const auto [w, h] = foundation_size(b.type);
            stamp(b.x, b.y, w, h);
        }
        for (const auto& [key, m] : enemyMarks) {
            if (!m.building) continue;
            const auto [w, h] = foundation_size(m.type);
            stamp(m.x, m.y, w, h);
        }
        for (const auto& [key, m] : neutralMarks) {
            const auto [w, h] = foundation_size(m.type);
            stamp(m.x - w / 2, m.y - h / 2, w, h);
        }
    }

    bool nav_passable_cell(int x, int y, bool naval) const {
        if (x < 0 || y < 0 || x >= kMapSide || y >= kMapSide) return false;
        if (!in_map_diamond(x, y)) return false;
        if (!navBlock.empty() && navBlock[y * kMapSide + x]) return false;
        if (!navPenalty.empty() && navPenalty[y * kMapSide + x] >= 200) return false;
        const Cell& c = cells[y * kMapSide + x];
        if (!c.explored) return true;  // optimistic; fog marching is legal
        if (naval) return c.kind == 2;
        if (c.object) return false;
        switch (c.kind) {
            case 0: case 1: case 5: case 6: case 7: case 8: case 9: case 11: return true;
            default: return false;
        }
    }

    int nav_cost_cell(int x, int y, bool naval) const {
        const Cell& c = cells[y * kMapSide + x];
        int base = 10;
        if (!c.explored) base = 26;  // prefer charted ground
        else if (!naval && c.kind == 5) base = 30;  // ore dust is nasty for everyone
        // Unproven ground is a suspect: explored cells nothing has ever walked on may be
        // cliff-locked paper terrain, whereas the proof of a boot print is absolute.
        if (c.explored && !cell_verified(x, y)) base += 45;
        if (!navPenalty.empty()) {
            const int pen = navPenalty[y * kMapSide + x];
            // Heavy empirical blockage is treated as hard as a wall: a route that only
            // exists on paper otherwise wins the cost comparison and marches the unit
            // back into the same cliff face forever.
            if (pen >= 160) return 100000;
            base += pen;
        }
        return base;
    }

    // A* over the persistent exploration grid, generation-stamped so repeated queries
    // cost no zeroing pass.  Never returns empty on reachable-ish maps: when the target
    // itself cannot be entered, the path ends at the closest explored approach instead.
    std::vector<std::pair<int, int>> find_nav_path(int sx, int sy, int tx, int ty, bool naval, int maxExp = 4200) {
        rebuild_navblock();
        std::vector<std::pair<int, int>> empty;
        if (sx < 0 || sy < 0 || sx >= kMapSide || sy >= kMapSide) return empty;
        tx = clampi(tx, 0, kMapSide - 1); ty = clampi(ty, 0, kMapSide - 1);
        // If the exact target is not enterable (a building foundation, water edge),
        // spiral outward for the nearest stand-in.
        if (!nav_passable_cell(tx, ty, naval)) {
            int bx = -1, by = -1, bestD = 1 << 29;
            for (int r = 1; r <= 4 && bx < 0; ++r)
                for (int dy = -r; dy <= r; ++dy)
                    for (int dx = -r; dx <= r; ++dx) {
                        if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                        const int cx = tx + dx, cy = ty + dy;
                        if (!nav_passable_cell(cx, cy, naval)) continue;
                        const int d = dx * dx + dy * dy;
                        if (d < bestD) { bestD = d; bx = cx; by = cy; }
                    }
            if (bx < 0) return empty;
            tx = bx; ty = by;
        }
        if (!nav_passable_cell(sx, sy, naval)) {
            // The unit itself may be hugging a foundation corner; treat its own cell
            // as open regardless or no route can ever start.
        }
        const std::size_t n = cells.size();
        if (navG.size() != n) {
            navG.assign(n, 0); navGenArr.assign(n, 0); navParent.assign(n, -1);
        }
        ++navGeneration;
        if (navGeneration <= 0) {  // overflow guard, practically unreachable
            std::fill(navGenArr.begin(), navGenArr.end(), 0);
            navGeneration = 1;
        }
        auto idxOf = [&](int x, int y) { return y * kMapSide + x; };
        auto hcost = [&](int x, int y) {
            const int dx = std::abs(x - tx), dy = std::abs(y - ty);
            return 10 * (dx + dy) - 6 * std::min(dx, dy);
        };
        std::vector<std::pair<int, int>> heap;  // (f, idx), binary heap
        heap.reserve(1024);
        auto push = [&](int f, int idx) {
            heap.emplace_back(f, idx);
            std::push_heap(heap.begin(), heap.end(), [](const std::pair<int, int>& a, const std::pair<int, int>& b) { return a.first > b.first; });
        };
        auto pop = [&]() {
            std::pop_heap(heap.begin(), heap.end(), [](const std::pair<int, int>& a, const std::pair<int, int>& b) { return a.first > b.first; });
            std::pair<int, int> out = heap.back();
            heap.pop_back();
            return out;
        };
        const int startIdx = idxOf(sx, sy);
        navG[startIdx] = 0; navGenArr[startIdx] = navGeneration; navParent[startIdx] = -1;
        push(hcost(sx, sy), startIdx);
        int bestIdx = startIdx, bestH = hcost(sx, sy);
        int expansions = 0;
        bool reached = false;
        static constexpr int dxs[8] = {1, -1, 0, 0, 1, 1, -1, -1};
        static constexpr int dys[8] = {0, 0, 1, -1, 1, -1, 1, -1};
        while (!heap.empty() && expansions < maxExp) {
            const auto [f, cur] = pop();
            const int cx = cur % kMapSide, cy = cur / kMapSide;
            if (navGenArr[cur] != navGeneration) continue;
            ++expansions;
            const int h = hcost(cx, cy);
            if (h < bestH) { bestH = h; bestIdx = cur; }
            if (cx == tx && cy == ty) { bestIdx = cur; reached = true; break; }
            for (int d = 0; d < 8; ++d) {
                const int nx = cx + dxs[d], ny = cy + dys[d];
                if (!nav_passable_cell(nx, ny, naval)) continue;
                if (d >= 4) {
                    // No corner cutting: both orthogonal parents of a diagonal step
                    // must be open, mirroring how wide vehicle hulls actually move.
                    if (!nav_passable_cell(cx + dxs[d], cy, naval) || !nav_passable_cell(cx, cy + dys[d], naval)) continue;
                }
                const int nidx = idxOf(nx, ny);
                const int step = (d >= 4 ? 14 : 10) + nav_cost_cell(nx, ny, naval) - 10;
                const int g = navG[cur] + step;
                if (navGenArr[nidx] == navGeneration && navG[nidx] <= g) continue;
                navGenArr[nidx] = navGeneration;
                navG[nidx] = g;
                navParent[nidx] = cur;
                push(g + hcost(nx, ny), nidx);
            }
        }
        // bestIdx is the destination: exact target when reached, otherwise the
        // closest approach the bounded search discovered.
        std::vector<std::pair<int, int>> rev;
        int cur = bestIdx;
        int guard = 0;
        while (cur >= 0 && cur != startIdx && guard < 4000) {
            rev.emplace_back(cur % kMapSide, cur / kMapSide);
            cur = navParent[cur];
            ++guard;
        }
        if (rev.empty()) return empty;
        std::reverse(rev.begin(), rev.end());
        // Line-of-sight simplification: drop every node visible from an earlier one.
        auto los = [&](int x0, int y0, int x1, int y1) {
            int dx = std::abs(x1 - x0), dy = std::abs(y1 - y0);
            int x = x0, y = y0;
            const int sxn = x0 < x1 ? 1 : -1, syn = y0 < y1 ? 1 : -1;
            if (dx >= dy) {
                int err = dx / 2;
                while (x != x1) {
                    if (!nav_passable_cell(x, y, naval)) return false;
                    err -= dy;
                    if (err < 0) { y += syn; err += dx; }
                    x += sxn;
                }
            } else {
                int err = dy / 2;
                while (y != y1) {
                    if (!nav_passable_cell(x, y, naval)) return false;
                    err -= dx;
                    if (err < 0) { x += sxn; err += dy; }
                    y += syn;
                }
            }
            return nav_passable_cell(x1, y1, naval);
        };
        std::vector<std::pair<int, int>> simp;
        std::size_t anchor = 0;
        simp.push_back(rev[0]);
        while (anchor + 1 < rev.size()) {
            std::size_t far = anchor + 1;
            for (std::size_t cand = rev.size() - 1; cand > anchor + 1; --cand) {
                const auto& a = rev[anchor];
                // Skip hopeless long shots quickly: even the best terrain cannot beat
                // the chord, and long probes cost most of the budget.
                if (std::abs(rev[cand].first - a.first) + std::abs(rev[cand].second - a.second) > 46) continue;
                if (los(a.first, a.second, rev[cand].first, rev[cand].second)) { far = cand; break; }
            }
            simp.push_back(rev[far]);
            anchor = far;
        }
        return simp;
    }

    // Compress a simplified path into at most six distinct waypoints accepted by the
    // protocol, spread far enough apart that the native follower has useful segments.
    // Every emitted cell must be explored-passable: parameterised orders into the black
    // are engine-validation forfeits in practice, no matter what the prose suggests.
    // The route therefore ends at the exploration frontier and extends as vision grows.
    bool waypoint_emittable(int x, int y) const {
        if (!cell_exists(x, y)) return false;
        const Cell& c = cells[y * kMapSide + x];
        return c.explored && land_passable_kind(c.kind) && !c.object;
    }

    // Dense carrot-window emission.  The native follower only ever has to reach a
    // waypoint a few cells ahead — a distance its planner handles reliably even inside
    // base clutter — instead of one far target it would gridlock against.  Points are
    // interpolated along the line-of-sight-simplified segments every couple of cells,
    // so the six-slot protocol window still covers 12-20 cells of route per order.
    // Every emitted cell must be explored-passable: parameterised orders into the black
    // are engine-validation forfeits in practice, no matter what the prose suggests.
    std::vector<std::pair<int, int>> compress_waypoints(const std::vector<std::pair<int, int>>& path, int ux, int uy) {
        std::vector<std::pair<int, int>> out;
        if (path.empty()) return out;
        auto emit = [&](int x, int y) {
            if (out.size() >= 6) return false;
            if (!waypoint_emittable(x, y)) return false;
            if (!out.empty() && out.back().first == x && out.back().second == y) return true;
            out.push_back({x, y});
            return true;
        };
        double cx = ux, cy = uy;
        for (std::size_t i = 0; i < path.size(); ++i) {
            const double nx = path[i].first, ny = path[i].second;
            double segLen = std::sqrt((nx - cx) * (nx - cx) + (ny - cy) * (ny - cy));
            // Step along the segment in ~3-cell strides; the first hop always lands
            // ahead of the unit so the follower is pulled forward, never backward.
            double covered = 0.0;
            while (segLen - covered > 1.2) {
                double step = std::min(3.0, segLen - covered);
                covered += step;
                const double f = covered / segLen;
                const int wx = static_cast<int>(std::lround(cx + (nx - cx) * f));
                const int wy = static_cast<int>(std::lround(cy + (ny - cy) * f));
                if (!waypoint_emittable(wx, wy)) {
                    // Frontier or obstruction: the window ends at the last good cell.
                    if (!out.empty()) return out;
                    break;
                }
                if (!emit(wx, wy)) {
                    if (!out.empty()) return out;
                    break;
                }
                if (out.size() >= 6) return out;
                if (step < 3.0) break;
            }
            cx = nx; cy = ny;
            if (out.size() >= 6) break;
        }
        return out;
    }

    // Long-range movement with self-computed waypoint routing.  The order is sticky:
    // while the unit is still progressing toward the same objective no replacement is
    // issued at all, which is what finally stops the replan oscillation.
    bool issue_nav(OrderBook& book, const Obj& u, UnitMem& m, int x, int y,
                   bool attack, Task task, int tolerance = 2, bool holdLong = true) {
        if (disti(u.x, u.y, x, y) <= tolerance) return false;
        const bool naval = u.category == "naval";
        if (m.pathTX >= 0 && disti(m.pathTX, m.pathTY, x, y) <= 4 && m.task == task) {
            // Carrot following: the dense waypoint window is re-anchored at the unit's
            // current position on a fixed cadence, so the route is always a fresh pull
            // forward rather than a stale order the native planner may have dropped.
            // Re-anchoring never moves the carrot backward because every reissue starts
            // a new window ahead of wherever the unit now stands.  The exception that
            // must not wait out the cadence is the exploration frontier: a unit that has
            // reached the end of the emitted window extends the route immediately.
            if (m.pathEndX >= 0 && disti(u.x, u.y, m.pathEndX, m.pathEndY) <= 2 &&
                disti(u.x, u.y, x, y) > tolerance + 2 && tick - m.orderTick >= 4) {
                // fall through to replan
            } else {
                const int hold = holdLong ? 9 : 6;
                if (tick - m.orderTick < hold) return false;
            }
        }
        auto path = find_nav_path(u.x, u.y, x, y, naval);
        if (path.empty()) return false;
        // Only route through waypoints for real distances; point-blank objectives are
        // served better by the validated micro-move candidates.
        if (disti(u.x, u.y, x, y) <= 6) return false;
        // Single-cell carrot marching.  march_path's batch rule — coincident nodes of
        // different units in one step must share byte-identical tails — is structurally
        // incompatible with per-unit dense windows and cost two forfeits, so the carrot
        // is one near cell instead: close enough that the native planner never gridlocks,
        // re-anchored on a fixed cadence so the route's intelligence comes from the bot's
        // own A*.  Single-cell marches carry no cross-unit consistency requirement.
        const auto carrot = carrot_cell(path, u.x, u.y);
        if (carrot.first < 0) return false;
        const int cx = carrot.first, cy = carrot.second;
        std::string req;
        if (attack && u.can("attack_march")) req = ra_arena::request::attack_march(tick, u.id, cx, cy);
        else if (!attack && u.can("march")) req = ra_arena::request::march(tick, u.id, cx, cy);
        else if (attack && u.can("attack_move")) req = ra_arena::request::attack_move(tick, u.id, cx, cy);
        if (req.empty()) return false;
        if (!book.push_request(req, u.id)) return false;
        m.task = task;
        m.tx = x; m.ty = y;
        m.orderTick = tick;
        m.pathTX = x; m.pathTY = y;
        m.pathEndX = cx; m.pathEndY = cy;
        ++m.pathReplans;
        return true;
    }

    // Pick the pull-forward cell a few strides ahead of the unit along the simplified
    // path.  The stride is long enough that one carrot covers several seconds of walking
    // yet short enough that the engine's local planner always reaches it, even inside
    // the production clutter that defeated every far target.
    std::pair<int, int> carrot_cell(const std::vector<std::pair<int, int>>& path, int ux, int uy) const {
        if (path.empty()) return {-1, -1};
        constexpr double kStride = 4.0;
        double cx = ux, cy = uy;
        double walked = 0.0;
        for (std::size_t i = 0; i < path.size(); ++i) {
            const double nx = path[i].first, ny = path[i].second;
            const double segLen = std::sqrt((nx - cx) * (nx - cx) + (ny - cy) * (ny - cy));
            if (walked + segLen >= kStride) {
                const double f = (kStride - walked) / segLen;
                int wx = static_cast<int>(std::lround(cx + (nx - cx) * f));
                int wy = static_cast<int>(std::lround(cy + (ny - cy) * f));
                // The carrot must be emittable; back off along the segment until it is.
                for (double g = f; g > 0.05; g -= 0.15) {
                    wx = static_cast<int>(std::lround(cx + (nx - cx) * g));
                    wy = static_cast<int>(std::lround(cy + (ny - cy) * g));
                    if ((wx != ux || wy != uy) && waypoint_emittable(wx, wy)) return {wx, wy};
                }
            }
            walked += segLen;
            cx = nx; cy = ny;
        }
        // Path shorter than one stride: the carrot is the path end itself, but only when
        // it is genuinely close — emitting a far target reintroduces exactly the native
        // gridlock the carrot exists to avoid.
        const auto [ex, ey] = path.back();
        if (disti(ux, uy, ex, ey) <= 7 && (ex != ux || ey != uy) && waypoint_emittable(ex, ey)) return {ex, ey};
        // Fall back to the nearest emittable node within carrot range of the unit.
        std::pair<int, int> best = {-1, -1};
        int bestD = 1 << 29;
        for (const auto& [px, py] : path) {
            const int d = disti(ux, uy, px, py);
            if (d < 2 || d > 7) continue;
            if (!waypoint_emittable(px, py)) continue;
            if (d < bestD) { bestD = d; best = {px, py}; }
        }
        return best;
    }

    // Use the protocol's long-range march when available.  Unlike a manually parameterized
    // long "move", march is an intended engine-pathfined order; local greedy candidates are
    // only the fallback for escaping a crowded base or when the unit lacks the capability.
    // Raw march/attack_march requests bypass candidate validation: if the target cell
    // fails engine validation the reply is illegal and the game is an automatic forfeit.
    // Only cells confirmed passable through our own exploration are safe targets.  Walk the
    // ray back toward the unit until a verified cell is found; unexplored ground is never
    // worth a forfeit, no matter how valuable the intelligence.
    // Engine-validation survival is binary: the target cell must exist, which in the
    // iso frame means the In_Bounds diamond — not any rectangle.  Everything else is a
    // quality preference.  A rejected parameterized order forfeits the match on the
    // spot, so every raw request passes through here.
    bool cell_exists(int cx, int cy) const {
        return cx >= 0 && cy >= 0 && cx < kMapSide && cy < kMapSide && in_map_diamond(cx, cy);
    }

    bool sanitize_march_target(int ux, int uy, int& x, int& y) const {
        auto acceptable = [&](int cx, int cy) {
            if (!cell_exists(cx, cy)) return false;
            const Cell& c = cells[cy * kMapSide + cx];
            return c.explored && land_passable_kind(c.kind) && !c.resource && !c.object;
        };
        if (acceptable(x, y)) return true;
        const double dx = x - ux, dy = y - uy;
        const double len = std::sqrt(dx * dx + dy * dy);
        if (len < 1.5) return cell_exists(x, y);
        // Sample the ray from the desired target back toward the unit; the first verified
        // cell becomes the substitute objective.
        for (double f = 0.06; f < 1.0; f += 0.06) {
            const int cx = static_cast<int>(x - dx * f);
            const int cy = static_cast<int>(y - dy * f);
            if (acceptable(cx, cy)) { x = cx; y = cy; return true; }
        }
        // Empirically only explored-passable cells survive engine validation; the docs
        // read as if black-shroud marching were legal, but every forfeit trace ends with
        // a march into the unknown, so nothing unverified is ever emitted.
        return false;
    }

    bool issue_long_move(OrderBook& book, const Obj& u, UnitMem& m, int x, int y,
                         Task task, int tolerance = 2, int cooldown = 14, bool standAdjacent = false) {
        if (disti(u.x, u.y, x, y) <= tolerance) return false;
        if (same_target(m, task, x, y) && tick - m.orderTick < cooldown) return false;
        int mx = x, my = y;
        if (standAdjacent) approach_cell(u, x, y, mx, my);
        // Engine marches first at every useful range: validated short hops are only the
        // fallback for the final cells or for units that lack the march capability.
        // Self-routed waypoint navigation is the primary movement mode at range; the
        // validated micro moves cover only the last few cells.
        if (disti(u.x, u.y, mx, my) > 6 && issue_nav(book, u, m, mx, my, false, task, tolerance)) return true;
        return issue_toward(book, u, m, mx, my, false, task, tolerance, 6);
    }

    // Move toward a distant objective using only the current validated move/attack_move
    // candidates.  This is intentionally conservative: parameterized long-range marches can
    // be engine-invalid on unknown shores/cliffs, and invalid requests are fatal.  Reissuing
    // a short validated leg every few decisions still gives continuous movement.
    bool issue_toward(OrderBook& book, const Obj& u, UnitMem& m, int x, int y,
                      bool attack, Task task, int tolerance = 2, int cooldown = 3) {
        x = clampi(x, 0, kMapSide - 1); y = clampi(y, 0, kMapSide - 1);
        if (disti(u.x, u.y, x, y) <= tolerance) return false;
        if (same_target(m, task, x, y) && tick - m.orderTick < cooldown) return false;
        // A unit that has not crossed even one quantized cell for many decisions is not
        // "making slow progress"; it is stuck.  Stop refreshing the same direct leg so the
        // recovery handler can age out the order and try lateral exits.
        if (same_target(m, task, x, y) && m.stationary >= 8) return false;

        const double dx = x - u.x, dy = y - u.y;
        const double len = std::sqrt(dx * dx + dy * dy) + 0.001;
        const double ux = dx / len, uy = dy / len;
        const std::string preferred = attack ? "attack_move" : "move";
        const std::string fallback = attack ? "move" : "attack_move";
        int bestIdx = -1;
        double bestScore = -1e100;
        auto it = actsByUnit.find(u.id);
        if (it != actsByUnit.end()) {
            for (int idx : it->second) {
                const Act& a = actions[idx];
                if (a.x < 0 || a.y < 0) continue;
                bool usable = a.kind == preferred;
                double bonus = 0;
                if (!usable && a.kind == fallback) { usable = true; bonus = -12; }
                if (!usable) continue;
                const double stepx = a.x - u.x, stepy = a.y - u.y;
                const double stepLen = std::sqrt(stepx * stepx + stepy * stepy);
                if (stepLen < 0.1) continue;
                const double align = (stepx * ux + stepy * uy) / stepLen;
                const double remainingBefore = len;
                const double remainingAfter = distd(a.x, a.y, x, y);
                const double progress = remainingBefore - remainingAfter;
                if (progress <= 0.15) continue;
                // Friendly-body awareness: hopping onto an occupied cell silently fails and
                // is the primary mechanism of base gridlock on cramped plots.
                double occupancyPenalty = 0;
                for (const Obj& f : units) {
                    if (f.id == u.id || f.building) continue;
                    if (f.x == a.x && f.y == a.y) { occupancyPenalty = 34.0; break; }
                }
                const double score = progress * 55.0 + align * 28.0 - std::abs(stepLen - 2.6) * 7.0 + bonus - occupancyPenalty;
                if (score > bestScore) { bestScore = score; bestIdx = idx; }
            }
        }
        if (bestIdx < 0) return false;
        if (!book.push(actions[bestIdx])) return false;
        m.task = task;
        m.tx = x; m.ty = y;
        m.orderTick = tick;
        return true;
    }

    double unit_power(const Obj& u) const {
        double p = price(u.type) * (0.35 + 0.65 * std::max(0, u.health) / 100.0);
        p *= 1.0 + 0.20 * std::max(0, u.veterancy);
        return p;
    }

    bool combat_unit(const Obj& u) const {
        if (u.building) return false;
        if (is_mcv(u.type) || is_harvester(u.type) || is_slave(u.type) || is_engineer(u.type) || u.type == "SPY" ||
            u.type == "V3ROCKET" || u.type == "PDPLANE") return false;
        if (u.category == "infantry" || u.category == "vehicle" || u.category == "aircraft" || u.category == "naval") return true;
        // Some map-specific units lack a familiar category string; treat mobile visible objects as combat.
        return !u.type.empty() && !is_mcv(u.type) && !is_harvester(u.type);
    }

    // ---------- early high-priority handlers ----------

    void handle_deploys(OrderBook& book) {
        for (int idx : actsByKind["deploy"]) {
            const Act& a = actions[idx];
            if (is_mcv(a.type)) {
                book.push(a);
                continue;
            }
            if (a.type == "SMIN") {
                // Unfold mobile slave miners immediately.  Trying to micro-position them with
                // repeated move orders continually cancels the long deployment animation;
                // even a factory-adjacent miner is far better than one that never unfolds.
                book.push(a);
                continue;
            }
            // Do not toggle infantry deployment.  The public observation does not expose a
            // reliable deployed/undeployed mode bit, and repeated deploy orders can cancel the
            // animation every decision tick.  Mobile infantry is still useful without it.
        }
    }


    int exit_reach(int sx, int sy, int fx, int fy, int fw, int fh) const {
        // Bounded flood fill from a factory door cell over passable cells, treating every
        // building footprint (including the candidate's) as blocked and mobile objects as
        // transparent.  Measures whether production can physically leave the base corner.
        if (sx < 0 || sy < 0 || sx >= kMapSide || sy >= kMapSide) return 0;
        auto blocked = [&](int x, int y) {
            if (x < 0 || y < 0 || x >= kMapSide || y >= kMapSide) return true;
            const Cell& c = cells[y * kMapSide + x];
            if (!c.explored || !land_passable_kind(c.kind)) return true;
            if (x >= fx && x < fx + fw && y >= fy && y < fy + fh) return true;
            for (const Obj& b : buildings) {
                const auto [bw, bh] = foundation_size(b.type);
                if (x >= b.x && x < b.x + bw && y >= b.y && y < b.y + bh) return true;
            }
            return false;
        };
        if (blocked(sx, sy)) return 0;
        std::unordered_set<long long> seen;
        std::vector<std::pair<int, int>> stack;
        seen.insert(static_cast<long long>(sy) * kMapSide + sx);
        stack.emplace_back(sx, sy);
        int reach = 0;
        while (!stack.empty() && reach < 26) {
            const auto [x, y] = stack.back();
            stack.pop_back();
            ++reach;
            const std::pair<int, int> nb[4] = {{x + 1, y}, {x - 1, y}, {x, y + 1}, {x, y - 1}};
            for (const auto& [nx, ny] : nb) {
                const long long key = static_cast<long long>(ny) * kMapSide + nx;
                if (seen.count(key) || blocked(nx, ny)) continue;
                seen.insert(key);
                stack.emplace_back(nx, ny);
            }
        }
        return reach;
    }

    int placement_score(const Act& a) const {
        const int baseD = disti(a.x, a.y, baseX, baseY);
        double s = 120.0 - baseD * 3.0;
        const Cell& c = cells[clampi(a.y, 0, kMapSide - 1) * kMapSide + clampi(a.x, 0, kMapSide - 1)];
        if (c.resource) s -= 10000;

        double ux = 0.0, uy = 0.0;
        if (enemyTargetValid) {
            ux = enemyTX - baseX; uy = enemyTY - baseY;
            const double len = std::sqrt(ux * ux + uy * uy);
            if (len > 0.1) { ux /= len; uy /= len; }
        }
        const double proj = (a.x - baseX) * ux + (a.y - baseY) * uy;
        const auto [sx, sy] = staging_point();

        if (is_refinery(a.type)) {
            // Refinery position is the single most important economic placement decision.
            // Put the collector end on the ore-side rim while staying inside the build radius.
            if (oreKnownNear) s += 900.0 - distd(a.x, a.y, oreCX, oreCY) * 34.0;
            else s += 250.0;
        } else if (a.category == "defense" || defense_score_type(a.type) > 0) {
            // Static guns belong on the threatened approach, slightly outside the production core.
            s += 220.0 + proj * 10.0 - disti(a.x, a.y, sx, sy) * 5.0;
            if (oreKnownNear) {
                const double od = distd(a.x, a.y, oreCX, oreCY);
                s += 180.0 - od * 16.0;
                if (od > 6.5) s -= (od - 6.5) * 80.0;
            }
            double nearestRef = 999.0;
            for (const Obj& b : buildings)
                if (is_refinery(b.type)) nearestRef = std::min(nearestRef, distd(a.x, a.y, b.x, b.y));
            if (nearestRef < 900.0) s += 140.0 - nearestRef * 20.0;
        } else if (is_war_factory(a.type) || is_barracks(a.type) || is_yard(a.type)) {
            // Production buildings need an unobstructed exit lane more than a forward
            // postcode.  A small rearward bias keeps vulnerable factories out of the first
            // rifle exchange without recreating the isolated rear-pocket trap.
            s -= proj * 2.0;
        } else if (is_power(a.type) || is_radar(a.type) || is_lab(a.type)) {
            // Fragile infrastructure goes toward the quieter rear of the compact base.
            s -= proj * 5.0;
        }

        // Production exit geometry is exact rules knowledge rather than a heuristic.
        // Vehicles unlimbo inside the war factory and drive out through its east door,
        // clearing the foundation at column x+width; a factory whose east lane is boxed in
        // delivers every tank into a sealed pocket, and any later building placed in the
        // lane walls the door shut.  Infantry exits are forgiving single cells.
        const bool productionCandidate = is_war_factory(a.type) || is_barracks(a.type) || is_yard(a.type);
        const auto [afw, afh] = foundation_size(a.type);
        for (const Obj& b : buildings) {
            const auto [bfw, bfh] = foundation_size(b.type);
            if (is_war_factory(a.type)) {
                for (int col = 0; col < 2; ++col) {
                    const int lx = a.x + afw + col;
                    const int pen = col == 0 ? 6000 : 1600;
                    if (rect_overlap(lx, a.y - 1, 1, afh + 2, b.x, b.y, bfw, bfh)) s -= pen;
                }
            } else if (productionCandidate) {
                const int ed = disti(a.x + afw / 2, a.y + afh, b.x + bfw / 2, b.y + bfh / 2);
                if (ed <= 3) s -= 900;
            } else if (is_war_factory(b.type)) {
                for (int col = 0; col < 2; ++col) {
                    const int lx = b.x + bfw + col;
                    const int pen = col == 0 ? 5200 : 1100;
                    if (rect_overlap(a.x, a.y, afw, afh, lx, b.y - 1, 1, bfh + 2)) s -= pen;
                }
            } else if ((is_barracks(b.type) || is_yard(b.type)) && disti(a.x, a.y, b.x, b.y) <= 2) {
                s -= 260;
            }
            const int d = disti(a.x, a.y, b.x, b.y);
            if (d < 3) s -= 220;
            else if (d < 5) s -= 55;
        }
        if (is_war_factory(a.type)) {
            const int ex = a.x + afw, ey = a.y + 1;
            int laneBad = 0, laneMarginal = 0;
            for (int ly = a.y - 1; ly <= a.y + afh; ++ly) {
                for (int lx = ex; lx <= ex + 1; ++lx) {
                    const bool primary = lx == ex;
                    if (lx < 0 || ly < 0 || lx >= kMapSide || ly >= kMapSide) { laneBad += primary ? 700 : 200; continue; }
                    const Cell& cc = cells[ly * kMapSide + lx];
                    if (!cc.explored) { laneMarginal += 40; continue; }
                    if (!land_passable_kind(cc.kind)) laneBad += primary ? 4000 : 900;
                    else if (cc.kind == 6 || cc.kind == 7 || cc.kind == 8) laneMarginal += primary ? 110 : 40;
                    if (cc.resource) laneMarginal += 130;
                }
            }
            s -= laneBad + laneMarginal;
            const int reach = exit_reach(ex, ey, a.x, a.y, afw, afh);
            if (reach >= 18) s += 430;
            else if (reach >= 10) s += 150;
            else if (reach >= 5) s -= 650;
            else s -= 3200;
        } else if (productionCandidate) {
            int open = 0, known = 0;
            for (int yy = a.y + afh; yy <= a.y + afh + 2; ++yy)
                for (int xx = a.x - 1; xx <= a.x + afw; ++xx) {
                    if (xx < 0 || yy < 0 || xx >= kMapSide || yy >= kMapSide) continue;
                    const Cell& cc = cells[yy * kMapSide + xx];
                    if (!cc.explored) continue;
                    ++known;
                    if (land_passable_kind(cc.kind) && !cc.resource && !cc.object) ++open;
                }
            if (known >= 4) s += open * 18 - (known - open) * 30;
        }

        if (!(a.category == "defense" || defense_score_type(a.type) > 0)) {
            for (const Obj& e : enemies) {
                if (e.building) continue;
                const int ed = disti(a.x, a.y, e.x, e.y);
                if (ed < 10) s -= (10 - ed) * 170;
            }
        }

        // Do not spend the limited construction radius on far-outlying non-defensive buildings.
        if (!(a.category == "defense" || defense_score_type(a.type) > 0) && baseD > 18) s -= (baseD - 18) * 30.0;
        return static_cast<int>(s);
    }

    void handle_placements(OrderBook& book) {
        std::unordered_map<std::string, int> best;
        std::unordered_map<std::string, int> bestScore;
        for (int idx : actsByKind["place"]) {
            const Act& a = actions[idx];
            const std::string key = a.category + ":" + a.type;
            const int s = placement_score(a);
            if (!best.count(key) || s > bestScore[key]) {
                best[key] = idx;
                bestScore[key] = s;
            }
        }
        // Placement order: refineries and defenses first because positioning matters most.
        std::vector<std::pair<int, int>> chosen;
        for (auto [key, idx] : best) {
            int priority = 0;
            if (is_refinery(actions[idx].type)) priority = 3;
            else if (actions[idx].category == "defense") priority = 2;
            else priority = 1;
            chosen.emplace_back(-priority, idx);
        }
        std::sort(chosen.begin(), chosen.end());
        for (auto [negp, idx] : chosen) {
            (void)negp;
            book.push(actions[idx]);
        }
    }

    void handle_repairs(OrderBook& book) {
        for (int idx : actsByKind["repair"]) {
            const Act& a = actions[idx];
            const Obj* b = nullptr;
            for (const Obj& z : buildings) if (z.id == a.unit) { b = &z; break; }
            if (!b) continue;
            const bool critical = is_construction(b->type) || is_refinery(b->type) || is_war_factory(b->type) || is_power(b->type);
            if (b->health >= (critical ? 88 : 72)) continue;
            if (!critical && credits < 300) continue;
            const std::string key = b->type + ":" + std::to_string(b->x) + ":" + std::to_string(b->y);
            if (repairTick[key] + 15 > tick) continue;
            if (book.push(a)) repairTick[key] = tick;
        }
    }

    void handle_superweapons(OrderBook& book) {
        if (superweaponList.empty()) return;
        // SUPERWEAPONS ARE A FORFEIT TRAP.  The request accepts any cell-shaped target, but
        // the engine validates the target against the weapon's rules — a Force Shield or
        // Iron Curtain clicked onto enemy ground is an invalid action, and invalid actions
        // are forfeits (hail-sw died exactly this way at frame 15968).  The only safe policy
        // is a hard whitelist of the offensive strategic weapons, fired at visible enemy
        // buildings; every defensive/utility weapon is simply never clicked.  An unused
        // force shield costs nothing; a misclicked one loses the game.
        auto offensive = [](std::string_view t) {
            return t == "NukeSpecial" || t == "LightningStormSpecial" ||
                   t == "PsychicDominatorSpecial" || t == "GeneticMutatorSpecial";
        };
        const Obj* best = nullptr;
        double bestScore = -1e100;
        for (const Obj& e : enemies) {
            if (!e.building && !is_construction(e.type) && !is_power(e.type) && !is_refinery(e.type) &&
                !is_war_factory(e.type) && !is_radar(e.type) && !is_lab(e.type)) continue;
            double s = price(e.type) + (is_construction(e.type) ? 1200 : 0) +
                       (is_war_factory(e.type) ? 600 : 0) + (is_power(e.type) ? 250 : 0);
            if (s > bestScore) { bestScore = s; best = &e; }
        }
        for (const SWAvail& sw : superweaponList) {
            if (sw.target == "none" && offensive(sw.type)) {
                book.push_request(ra_arena::request::superweapon(tick, sw.type), "", true);
                break;
            }
            if (sw.target == "cell" && best && offensive(sw.type)) {
                book.push_request(ra_arena::request::superweapon(tick, sw.type, best->x, best->y), "", true);
                break;
            }
        }
    }

    void handle_rallypoints(OrderBook& book) {
        // Native rally is the cleanest possible exit-lane hygiene: fresh production walks
        // itself out of the base clutter without a single bot order, so there is nothing to
        // interrupt the tether and nothing to gridlock the door cells.
        const auto [sx, sy] = staging_point();
        for (const Obj& b : buildings) {
            if (!b.can("set_rally")) continue;
            if (!is_barracks(b.type) && !is_war_factory(b.type) && !is_yard(b.type)) continue;
            const std::string key = b.type + ":" + std::to_string(b.x) + ":" + std::to_string(b.y);
            auto it = rallySetTick.find(key);
            if (it != rallySetTick.end() && it->second + 120 > tick) continue;
            int rx = sx, ry = sy;
            if (!sanitize_march_target(b.x, b.y, rx, ry)) continue;
            const std::string req = ra_arena::request::set_rally(tick, b.id, rx, ry);
            if (book.push_request(req, b.id)) rallySetTick[key] = tick;
        }
    }

    // ---------- macro production ----------

    bool yuri_faction() const {
        return ownCountry == "YuriCountry" || count_buildings([](std::string_view t) { return starts_with(t, "YA") || t == "NAPSIS"; }) > 0;
    }

    int desired_refineries() const {
        if (yuri_faction()) return 1;  // further Yuri economy should be mobile SMINs at the ore
        if (modeId == "megawealth") return 0;
        // No-ore plots: a refinery is 2000 credits of finite starting money converted into
        // a building that can never pay out.  Ore is normally visible near the spawn within
        // the first seconds; if nothing has shown up by the opening's end there is none.
        if (resourceCells == 0 && !oreKnownNear && tick > 100) return 0;
        int desired = 1;
        if (resourceNearBase > 20 || resourceCells > 40) desired = 2;
        // The third refinery can never wait for a fat treasury: the treasury is fat only
        // once the third refinery exists.  Mid-game income — not armor, not tactics — is
        // what capped every long russian draw at a fifteen-tank standing army.  But it is
        // still gated on the mining fleet actually saturating the two existing docks:
        // on a lean start a third 2000-credit hole in the treasury is an artillery shell
        // the army never gets, and the ice-5000 autopsies showed exactly that cadence.
        const int minerFleet = count_units([](std::string_view x) {
            return x == "CMIN" || x == "HARV";
        }) + count_production([](std::string_view x) { return x == "CMIN" || x == "HARV"; }, "vehicle");
        if (resourceCells > 25 && tick > 780 && minerFleet >= 4) desired = 3;
        if (modeId == "navalwar") desired = std::min(desired, 2);
        {
            // The old armor-floor gate deadlocked the economy: with too few tanks the
            // second refinery never started, and without it the income never supported
            // tanks at all.  What actually has to precede the economic tail is a minimal
            // defense — a barracks with bodies and a wall of pillboxes, not armor.
            const int boots = count_units([&](std::string_view x) {
                return is_basic_infantry(x) || x == "GGI" || x == "FLAKT";
            });
            if (count_buildings(is_barracks) == 0 || (boots < 4 && credits < 1600 && tick < 400))
                desired = std::min(desired, 1);
        }
        return desired;
    }

    int building_score(const Act& a) const {
        const std::string_view t = a.type;
        const int cost = price(t);
        const int refs = count_buildings(is_refinery) + count_production(is_refinery, "building");
        const int wars = count_buildings(is_war_factory) + count_production(is_war_factory, "building");
        const bool lowPower = powerOut < powerDrain + 55 || powerOut <= powerDrain;
        int s = -1000;

        if (is_power(t)) {
            // Capacity discipline: a plant is 200 output, and the observation's output
            // reading flickers to zero when the grid browns out or plants take damage.
            // Panic-spamming reactors into that reading is how a base ends up as nine
            // power plants and no army — cap by what the drain could ever justify.
            const int plantCap = 2 + powerDrain / 180;
            const int plants = count_buildings(is_power) + count_production(is_power, "building");
            if (count_buildings(is_power) == 0 && count_production(is_power, "building") == 0) s = 10000;
            else if (plants >= plantCap) s = 200;
            else if (lowPower) s = 9000;
            else if (powerOut < powerDrain + 110 && credits > 2500) s = 5200;
            else s = 300;
        } else if (is_refinery(t)) {
            if (refs < desired_refineries()) s = refs == 0 ? 8800 : 7200 - refs * 350;
            else s = 500;
            // Knife-fight openings: on cramped maps the rush arrives before the economy
            // can possibly pay out, so the barracks and a wall of bodies come first.
            if (small_map() && count_buildings(is_barracks) == 0 && count_production(is_barracks, "building") == 0)
                s = 5600;
            // A slave refinery dropped blind is a permanent economic death sentence: slaves
            // scan only a few cells, so the building must land beside the field.  Wait for
            // the scouts; brutes and initiates hold the line meanwhile.
            if (yuri_faction() && refs == 0 && !oreKnownNear && tick < 420) s = 300;
        } else if (is_barracks(t)) {
            s = count_buildings(is_barracks) == 0 ? 8200 : 600;
            if (small_map() && count_buildings(is_barracks) == 0) s = 9300;
        } else if (is_war_factory(t)) {
            if (wars == 0) s = 7900;
            // Production throughput is the massing race: the decisive lesson of the tikal
            // wins is that fifty cheap tanks beat any tactical finesse, and factories are
            // what convert income into that mass fast enough to matter.  The second and
            // third line are investments, not luxuries.
            else if (wars == 1 && credits > 3600 && count_buildings(is_refinery) >= 1) s = 5400;
            else if (wars == 2 && credits > 6500 && count_buildings(is_refinery) >= 2) s = 4100;
            else s = 300;
            // A war factory on a knife-fight map is 2000 credits of dead time while the
            // rush is already walking; it waits until the infantry wall exists.
            if (small_map() && wars == 0) {
                const int boots = count_units([&](std::string_view x) {
                    return is_basic_infantry(x) || x == "GGI" || x == "FLAKT" || x == "E2" || x == "INIT" || x == "SHK";
                });
                if (boots < 7 && tick < 500) s = 450;
            }
        } else if (is_yard(t)) {
            if (modeId == "navalwar") s = count_buildings(is_yard) == 0 ? 8600 : 3000;
            else if (credits > 6000 && count_buildings(is_yard) == 0) s = 2500;
        } else if (is_radar(t)) {
            if (count_buildings(is_radar) == 0) {
                const int tankish = count_units([&](std::string_view x) {
                    return is_main_tank(x) || x == "TNKD" || x == "TTNK";
                });
                s = 5900;
                // Radar is a means to siege/AA, not an automatic next building.  Buying it
                // with zero or one tank is how the opening gets caught with no army.
                if (tankish < 4 && credits < 3000) s = 250;
                if (ownCountry == "French" || ownCountry == "Arabs") s += 300;
            }
        } else if (is_lab(t)) {
            if (count_buildings(is_lab) == 0 && count_buildings(is_refinery) >= 2) {
                const int tankish = count_units([&](std::string_view x) {
                    return is_main_tank(x) || x == "TNKD" || x == "TTNK" || x == "APOC" || x == "MGTK" || x == "MIND";
                });
                if ((credits > 7000 || tankish >= 6) && (credits > 1500 || tankish >= 8)) s = 4300;
                else if (credits > 5000 && tankish >= 4) s = 2800;
                else s = 120;
                // A battle lab bought into an active flood is 2000 credits and a build slot
                // of dead time at the exact moment the mass has to be tanks.  The dune loss
                // queued GATECH on a credit spike while the infantry wave was already walking.
                int nearFoes = 0;
                for (const Obj& e : enemies)
                    if (e.category != "building" && disti(e.x, e.y, baseX, baseY) < 34) ++nearFoes;
                if (nearFoes >= 6) s = 60;
                if (modeId == "meatgrind") s = 0;
            }
        } else if (t == "GADEPT" || t == "NADEPT") {
            const int depots = count_buildings([&](std::string_view x) { return x == "GADEPT" || x == "NADEPT"; });
            s = depots == 0 && credits > 7000 && count_buildings(is_war_factory) > 0 ? 2200 : 80;
        } else if (t == "GAOREP" || t == "NAINDP" || t == "NACLON") {
            s = credits > 9000 && count_buildings(is_lab) > 0 ? 3500 : 100;
        } else {
            s = 700;
        }

        // Do not start expensive optional infrastructure while broke.  Core power and the
        // first refinery remain exempt because otherwise the economy deadlocks.
        const bool core = (is_power(t) && count_buildings(is_power) == 0) || (is_refinery(t) && refs == 0);
        if (!core && credits < std::min(900, cost / 3)) s -= 2600;
        if (lowPower && !is_power(t) && !core) s -= 1300;
        return s;
    }

    void produce_one_from_category(OrderBook& book, std::string_view category, const std::vector<int>& preferred) {
        for (int idx : preferred) {
            if (idx < 0) continue;
            const Act& a = actions[idx];
            if (a.kind == "produce" && a.category == category) {
                book.push(a);
                return;
            }
        }
    }

    void handle_building_production(OrderBook& book) {
        // A finished building that can never be placed bricks the entire construction lane
        // — the classic case is a naval yard on a landlocked spawn, which sat at "ready"
        // for a thousand ticks while the base produced nothing at all.  If no placement
        // candidate for the pending type has existed for a long stretch, cancel it and let
        // the queue move on; a stuck item in progress is left alone since it may still finish.
        for (const Prod& pr : production) {
            if (pr.category != "building" || pr.state != "ready") continue;
            bool offered = false;
            for (int idx : actsByKind["place"])
                if (actions[idx].type == pr.type) { offered = true; break; }
            if (!offered) {
                int& since = readyNoPlaceSince[pr.type];
                if (since == 0) since = tick;
                if (tick - since > 140) {
                    for (int idx : actsByKind["cancel"]) {
                        const Act& a = actions[idx];
                        if (a.category == "building" && a.type == pr.type) { book.push(a); since = -1; break; }
                    }
                }
            } else readyNoPlaceSince[pr.type] = 0;
        }
        if (lane_pipeline("building") > 0) return;
        int best = -100000, bestIdx = -1;
        for (int idx : actsByKind["produce"]) {
            const Act& a = actions[idx];
            if (a.category != "building") continue;
            const int s = building_score(a);
            if (s > best) { best = s; bestIdx = idx; }
        }
        if (bestIdx >= 0 && best > 1200) book.push(actions[bestIdx]);
    }

    int defense_score(const Act& a) const {
        const std::string_view t = a.type;
        if (is_wall(t)) return 0;
        int s = 10;
        const int airThreat = enemy_air_count();
        if (t == "GTGCAN") s = 120;
        else if (t == "ATESLA" || t == "TESLA" || t == "YAPSYT") s = 95;
        else if (t == "NASAM" || t == "NAFLAK" || t == "YAGGUN") {
            // Pure anti-air structures are dead cash against the much more common opening
            // ground probe.  Build them in response to observed air, not by default.
            s = airThreat > 0 ? 105 : 8;
        }
        else if (t == "GAPILL" || t == "NALASR" || t == "NABNKR") s = 72;
        return s;
    }

    void handle_defense_production(OrderBook& book) {
        if (lane_pipeline("defense") > 0) return;
        const int existing = count_buildings([&](std::string_view t) {
            return t == "GTGCAN" || t == "ATESLA" || t == "TESLA" || t == "YAPSYT" || t == "GAPILL" || t == "NALASR" || t == "NABNKR";
        });
        const bool coreReady = count_buildings(is_barracks) > 0;
        if (!coreReady) return;
        const bool threatened = tick - lastThreatTick < 120;
        int wanted = 0;
        const bool closeEnemy = close_quarters();
        if (closeEnemy) wanted = 2;
        if (threatened || modeId == "meatgrind") wanted = std::max(wanted, 3);
        else if (ownCountry == "French" && count_buildings(is_radar) > 0 && credits > 4200 && tick > 560) wanted = std::max(wanted, 2);
        if (credits > 6500 && tick > 420) wanted = std::max(wanted, 2);
        if (credits > 10000 && tick > 650) wanted += 1;
        // Cost-effective depth is what lets the army mass in peace: every gun emplacement
        // that kills a raider is a tank that survives to join the wave.  As the game matures
        // the perimeter thickens, especially while contacts are live.
        if (tick > 1500) wanted += 1;
        if (threatened && tick > 1200) wanted += 1;
        if (existing + count_production([&](std::string_view t) { return defense_score_type(t) > 0; }, "defense") >= wanted) return;
        int best = 0, bestIdx = -1;
        for (int idx : actsByKind["produce"]) {
            const Act& a = actions[idx];
            if (a.category != "defense") continue;
            int s = defense_score(a);
            if (credits < 1000 && price(a.type) > 800) s -= 50;
            if (s > best) { best = s; bestIdx = idx; }
        }
        if (bestIdx >= 0 && best > 30) {
            const bool valuable = actions[bestIdx].type == "GTGCAN" || threatened || credits > 1800;
            if (valuable) book.push(actions[bestIdx]);
        }
    }

    static int defense_score_type(std::string_view t) {
        if (is_wall(t)) return 0;
        if (t == "GTGCAN") return 120;
        if (t == "ATESLA" || t == "TESLA" || t == "YAPSYT") return 95;
        if (t == "NASAM" || t == "NAFLAK" || t == "YAGGUN") return 72;
        if (t == "GAPILL" || t == "NALASR" || t == "NABNKR") return 58;
        return 0;
    }

    int type_count_owned_or_prod(std::string_view type) const {
        int n = 0;
        for (const Obj& u : units) if (u.type == type) ++n;
        for (const Prod& p : production) if (p.type == type) n += 1 + std::max(0, p.queued);
        return n;
    }

    int enemy_air_count() const {
        int n = 0;
        for (const auto& [k, m] : enemyMarks) {
            (void)k;
            if (!m.building && (m.category == "aircraft" || m.type == "ORCA" || m.type == "ZEP" || m.type == "DISK" || m.type == "JUMPJET")) ++n;
        }
        return n;
    }

    int vehicle_score(const Act& a) const {
        const std::string_view t = a.type;
        const int owned = type_count_owned_or_prod(t);
        const int refs = std::max(1, count_buildings(is_refinery));
        int harvestTarget = 0;
        if (t == "CMIN") harvestTarget = refs * 2;
        else if (t == "HARV") harvestTarget = refs * 2;
        else if (t == "SMIN") harvestTarget = 0;
        if (is_harvester(t)) {
            if (resourceCells == 0 && !oreKnownNear && tick > 100) return 0;
            if (t == "SMIN") {
                if (!oreKnownNear || resourceCells < 8) return 0;
                const int minerBodies = count_buildings(is_refinery) + count_production(is_refinery, "building") +
                                        count_units([](std::string_view x) { return x == "SMIN"; }) +
                                        count_production([](std::string_view x) { return x == "SMIN"; }, "vehicle");
                // Yuri income scales with mobile miners, not refineries; two miners was
                // barely a salary.  Slaves regrow slowly and die to everything that looks
                // at them, so the count must carry slack.
                if (minerBodies < 3) return 232;
                if (minerBodies < 4 && resourceCells > 30) return 150;
                if (minerBodies < 5 && resourceCells > 50 && credits > 3600) return 92;
                return 0;
            }
            if (owned < harvestTarget) return 236;
            if (owned < harvestTarget + 1 && credits > 2400) return 168;
            if (t == "HARV" && owned < refs + 1 && credits > 3600 && tick > 420) return 118;
            return 0;
        }
        if (is_mcv(t)) return (credits > 9000 && tick > 650 && owned == 0) ? 45 : 0;
        int s = 0;
        if (is_main_tank(t) || t == "TTNK") s = 115;
        else if (t == "TNKD") s = 86;
        else if (is_aa_vehicle(t)) {
            const int mainCount = count_units([&](std::string_view x) { return is_main_tank(x) || x == "TNKD" || x == "TTNK"; }) +
                                  count_production([&](std::string_view x) { return is_main_tank(x) || x == "TNKD" || x == "TTNK"; }, "vehicle");
            const int aaCount = count_units(is_aa_vehicle) + count_production(is_aa_vehicle, "vehicle");
            int wantAA = std::min(3, enemy_air_count() + (enemy_air_count() > 0 ? 1 : 0));
            if (mainCount >= 5) wantAA = std::max(wantAA, 1 + mainCount / 7);
            s = aaCount < wantAA ? 146 : 12;
        }
        else if (t == "DRON") s = owned < 3 ? 105 : 15;
        else if (is_siege_vehicle(t)) {
            const int siege = count_units(is_siege_vehicle) + count_production(is_siege_vehicle, "vehicle");
            const int mainCount = count_units([&](std::string_view x) { return is_main_tank(x) || x == "TNKD" || x == "TTNK"; }) +
                                  count_production([&](std::string_view x) { return is_main_tank(x) || x == "TNKD" || x == "TTNK"; }, "vehicle");
            const int siegeWanted = (count_buildings(is_lab) > 0 || count_buildings(is_radar) > 0) ? std::min(3, 1 + mainCount / 6) : 0;
            s = siege < siegeWanted ? 148 : 18;
        }
        else if (t == "MGTK") s = count_buildings(is_lab) ? 94 : 20;
        else if (t == "APOC") s = count_buildings(is_lab) ? 98 : 20;
        else if (t == "MIND") s = count_buildings(is_lab) ? 96 : 20;
        else if (t == "DTRUCK") s = owned < 2 ? 65 : 0;
        else if (t == "CAOS") s = owned < 2 ? 60 : 0;
        else if (t == "BFRT") s = count_buildings(is_lab) ? 82 : 10;
        else s = 25;
        // Exotic tech is a victory lap, not a plan.  Magnetrons, masterminds and their kin
        // each cost two lashers the mass never got; the yuri collapse traces show exactly
        // that starvation.  They wait for a genuinely fat treasury.
        if (!is_main_tank(t) && t != "TTNK" && t != "TNKD" && !is_aa_vehicle(t) &&
            !is_siege_vehicle(t) && !is_harvester(t) && !is_mcv(t) && t != "DRON") {
            if (credits < price(t) + 2600) s = std::min(s, 8);
        }
        if (modeId == "navalwar") s -= 60;
        if (credits < price(t) / 2 && lane_pipeline("vehicle") > 0) s -= 50;
        return s;
    }

    int infantry_score(const Act& a) const {
        const std::string_view t = a.type;
        const int owned = type_count_owned_or_prod(t);
        const bool needScout = !enemyTargetValid || tick < 260;
        int scouts = 0;
        for (const auto& [id, m] : mems) if (m.task == Task::Scout) ++scouts;
        const int infantryTotal = count_units([&](std::string_view x) {
            return x == "E1" || x == "E2" || x == "INIT" || x == "GGI" || x == "SHK" || x == "BRUTE" || is_dog(x);
        });
        const bool vehicleLineLive = count_buildings(is_war_factory) > 0;
        // Knife-fight maps are won or lost by the size of the opening infantry wall;
        // the cap that suits a tank-transition game strangles the defense there.
        const int infantryCap = modeId == "meatgrind" ? 14 : (small_map() ? 13 : (vehicleLineLive ? 6 : 6));
        int s = 0;
        if (is_dog(t)) {
            int enemyInf = 0;
            for (const auto& [mk, em] : enemyMarks)
                if (!em.building && em.category == "infantry") ++enemyInf;
            const int wantDogs = std::min(3, enemyInf / 3 + (enemyInf >= 4 ? 1 : 0));
            s = (needScout && scouts + owned < 2) ? 130 : (owned < wantDogs ? 118 : 15);
        }
        else if (is_engineer(t)) {
            const int engineerCap = resourceCells < 20 ? 8 : 5;
            int engineerWant = 0;
            if (!neutralMarks.empty() && engineersOrdered < engineerCap) {
                // Oil capture refunds its engineer quickly; with working long/short movement the
                // larger risk is leaving the derrick idle, not spending the first 500 credits.
                engineerWant = 1;
                if (resourceCells >= 20 && credits < 650 && tick < 180) engineerWant = 0;
            }
            s = owned < engineerWant ? 150 : 0;
        }
        else if (t == "DESO") s = owned < 5 ? 145 : 20;
        else if (t == "YURI") s = (owned < 2 && (credits > 2400 || tick > 700)) ? 96 : 8;
        else if (t == "SNIPE" || t == "VIRUS") s = owned < 2 ? 112 : 20;
        else if (t == "SHK") s = owned < 4 ? 104 : 20;
        else if (t == "GGI") s = owned < 3 ? 96 : 18;
        else if (t == "BRUTE") s = owned < 3 ? 74 : 8;
        else if (t == "TERROR" || t == "IVAN") s = 0;
        else if (is_basic_infantry(t)) {
            if (needScout && scouts < 2 && !is_dog(t)) s = 82;
            else if (infantryTotal < infantryCap) s = 76;
            else s = 8;
        }
        else if (t == "JUMPJET") s = (owned < 2 && credits > 7000) ? 45 : 0;
        else if (t == "GHOST" || t == "SPY" || t == "YURIX") s = 0;
        else s = 15;
        if (s > 0 && is_basic_infantry(t) && infantryTotal >= infantryCap && !needScout) s = 0;
        // Specialist infantry are seasonings, not the meal: a Virus or a Yuri clone costs
        // several riflemen the wall never had, and on the faction traces they are exactly
        // what the treasury died buying.  They wait for real money.
        if (!is_basic_infantry(t) && !is_dog(t) && !is_engineer(t) && t != "GGI" && t != "FLAKT" &&
            t != "E2" && t != "INIT" && t != "SHK" && t != "BRUTE") {
            if (credits < price(t) + 1800) s = std::min(s, 8);
        }
        return s;
    }

    int aircraft_score(const Act& a) const {
        const std::string_view t = a.type;
        const int owned = type_count_owned_or_prod(t);
        const int tankish = count_units([&](std::string_view x) {
            return is_main_tank(x) || x == "TNKD" || x == "TTNK" || x == "APOC" || x == "MGTK" || x == "MIND";
        });
        const bool readyForAir = tankish >= 7 && credits > 8500;
        if (!readyForAir) return 0;
        if (t == "ORCA") return owned < 3 ? 68 : 5;
        if (t == "DISK") return owned < 3 ? 78 : 5;
        if (t == "ZEP") return owned < 2 && credits > 5000 ? 62 : 3;
        return 30;
    }

    int naval_score(const Act& a) const {
        const std::string_view t = a.type;
        const int owned = type_count_owned_or_prod(t);
        if (t == "DEST" || t == "SUB") return 118;
        if (t == "BSUB") return 122;
        if (t == "HYD" || t == "AEGIS") return owned < 2 + enemy_air_count() / 2 ? 95 : 25;
        if (t == "DLPH" || t == "SQD") return owned < 2 ? 72 : 8;
        if (t == "CARRIER" || t == "DRED") return owned < 2 && credits > 4000 ? 92 : 12;
        return 35;
    }

    void handle_unit_production(OrderBook& book) {
        struct Lane {
            std::string_view category;
            int (Aurora::*score)(const Act&) const;
            int pipeline;
        };
        const Lane lanes[] = {
            {"vehicle", &Aurora::vehicle_score, 2},
            {"infantry", &Aurora::infantry_score, 2},
            {"aircraft", &Aurora::aircraft_score, 1},
            {"naval", &Aurora::naval_score, 2},
        };
        for (const Lane& lane : lanes) {
            if (lane_pipeline(lane.category) >= lane.pipeline) continue;
            // The vehicle line is the backbone.  Do not let luxury lanes split a trickle of
            // income while the opening army is still being established.
            if (lane.category == "aircraft" && credits < 4200 && tick < 1000) continue;
            if (lane.category == "infantry" && count_buildings(is_war_factory) > 0 && credits < 650 && tick - lastThreatTick > 80) {
                // Scouts and one capture engineer are still useful, but the global austerity
                // check below is stricter than letting every infantry type trickle money.
                if (credits < 350) continue;
            }
            // The first war factory is the whole game.  Rifle production competes for the
            // same trickle of credits even though it uses a different queue, so while the
            // factory is unbuilt and unfunded the barracks must mostly wait.
            if (lane.category == "infantry" && count_buildings(is_war_factory) == 0 &&
                count_production(is_war_factory, "building") == 0 && credits < 2400 && tick > 120 &&
                tick - lastThreatTick > 60) {
                continue;
            }
            if (lane.category == "infantry" && count_production(is_war_factory, "building") > 0 && credits < 1500 &&
                tick - lastThreatTick > 60) {
                continue;
            }
            if (lane.category == "vehicle" && lane_pipeline("vehicle") == 1 && credits < 1200 && tick < 700) continue;
            int best = 0, bestIdx = -1;
            for (int idx : actsByKind["produce"]) {
                const Act& a = actions[idx];
                if (a.category != lane.category) continue;
                int s = (this->*lane.score)(a);
                if (type_in_production(a.type) && s < 100) s -= 30;
                if (s > best) { best = s; bestIdx = idx; }
            }
            // Keep a small cash reserve during the opening.  Once a lane is already active
            // the game charges it anyway; this only governs adding more queue.
            int threshold = 45;
            if (tick < 220 && credits < 900) threshold = 95;
            if (credits < 350) threshold = 125;
            if (bestIdx >= 0 && best >= threshold) {
                if (book.push(actions[bestIdx]) && is_engineer(actions[bestIdx].type)) ++engineersOrdered;
            }
        }
    }

    // Newly produced units can be trapped inside the footprint/exit lane of a cramped
    // factory.  Target-aligned greedy movement then has no legal southward step, while a
    // long engine march cannot begin until the vehicle physically leaves the structure.
    // After a short grace period, deliberately try lateral validated moves in rotating
    // order; one sideways step is usually enough to clear the door and normal pathing resumes.
    bool exit_grace(const Obj& u, const UnitMem& m) const {
        // Freshly produced units are owned by the native exit sequence: the factory door
        // opens, the unit drives out on a forced track, then the tether clears.  Any order
        // during that window is either dropped by the factory exit arm or cancels the track
        // and strands the unit inside the footprint forever.  Hands off while the unit is
        // young and still inside or hugging a production foundation.
        // No time cap: if the exit lane is clogged the native sequence cannot finish, and
        // the first late order still strands the unit in a zombie state with the tether
        // half-cleared.  Only release the unit once it is physically clear of the halo.
        if (u.building) return false;
        // Escape hatch: no legitimate exit sequence takes anywhere near this long.  If the
        // unit has been immobile for ages the track is already dead, so a rescue order can
        // only improve things.
        if (m.stationary > 150) return false;
        for (const Obj& b : buildings) {
            if (!is_war_factory(b.type) && !is_barracks(b.type) && !is_yard(b.type) && !is_refinery(b.type)) continue;
            const auto [bw, bh] = foundation_size(b.type);
            // War factory tracks end at the interior east edge and the door column itself is
            // already post-clearance: units parked there are free, so only the interior and
            // the other three margins count.
            const int eastBound = b.x + bw - (is_war_factory(b.type) ? 1 : 0);
            if (u.x >= b.x - 1 && u.x <= eastBound && u.y >= b.y - 1 && u.y <= b.y + bh) return true;
        }
        return false;
    }

    void unstick_units(OrderBook& book) {
        for (const Obj& u : units) {
            if (u.building || is_harvester(u.type) || is_mcv(u.type) || is_slave(u.type)) continue;
            UnitMem* mp = mem_for(u.id);
            // OrderTick freshness must not suppress recovery: a frozen unit that is being
            // uselessly re-ordered every few ticks is exactly the one that needs rescue.
            if (!mp || exit_grace(u, *mp) || mp->stationary < 8) continue;
            if (mp->stationary < 25 && tick - mp->orderTick < 9) continue;
            // Never cancel an in-progress waypoint march: a random lateral escape order
            // here used to wipe the route every few ticks, which — alternating with the
            // army handler re-issuing the march — is precisely the ping-pong that froze
            // entire armies mid-map.  Marched units recover through re-anchoring instead.
            if (mp->pathTX >= 0 && tick - mp->orderTick < 30) continue;
            // Committed attackers never get lateral escapes at all: when the whole wave
            // marches one way through a narrow corridor, even occasional reverse hops jam
            // the stream head-on and freeze everyone.  The wave only ever flows forward.
            if (attacking && offense_unit(u)) continue;
            bool nearProduction = disti(u.x, u.y, baseX, baseY) < 22;
            for (const Obj& b : buildings)
                if ((is_war_factory(b.type) || is_barracks(b.type) || is_yard(b.type)) && disti(u.x, u.y, b.x, b.y) <= 7)
                    nearProduction = true;
            if (!nearProduction) continue;
            auto it = actsByUnit.find(u.id);
            if (it == actsByUnit.end()) continue;
            std::vector<int> opts;
            for (int idx : it->second) {
                const Act& a = actions[idx];
                if ((a.kind == "move" || a.kind == "attack_move") && disti(u.x, u.y, a.x, a.y) >= 2) opts.push_back(idx);
            }
            if (opts.empty()) continue;
            const auto [sx, sy] = staging_point();
            // Escapes must work with the unit's objective, not against it: a stuck unit
            // halfway to its target needs lateral options around the obstruction, never a
            // reverse hop back toward staging that jams the units following behind it.
            int goalX = sx, goalY = sy;
            if (mp->tx >= 0 && disti(u.x, u.y, mp->tx, mp->ty) > 4) { goalX = mp->tx; goalY = mp->ty; }
            auto scoreOption = [&](int idx) {
                const Act& a = actions[idx];
                const double before = distd(u.x, u.y, goalX, goalY);
                const double after = distd(a.x, a.y, goalX, goalY);
                return disti(u.x, u.y, a.x, a.y) * 8.0 + (before - after) * 12.0 +
                       static_cast<double>(hashstr(a.id) % 17) * 0.1;
            };
            std::sort(opts.begin(), opts.end(), [&](int a, int b) { return scoreOption(a) > scoreOption(b); });
            // Only forward-ish exits are worth anything: pure reverses re-jam the stream.
            std::vector<int> good;
            for (int idx : opts) {
                const Act& a = actions[idx];
                if (distd(a.x, a.y, goalX, goalY) <= distd(u.x, u.y, goalX, goalY) + 1.0) good.push_back(idx);
            }
            if (good.empty()) continue;
            const int pick = static_cast<int>((hashstr(u.id) + mp->escapeIndex) % good.size());
            opts = good;
            if (book.push(actions[opts[pick]])) {
                mp->orderTick = tick;
                ++mp->escapeIndex;
                mp->task = Task::Recover;
                mp->tx = actions[opts[pick]].x; mp->ty = actions[opts[pick]].y;
            }
        }
    }

    // ---------- economy and capture ----------

    void handle_harvesters(OrderBook& book) {
        // Autonomous seek/return covers ordinary operation, but it has a fatal blind spot:
        // a miner that finishes its local scan radius far from the remaining fields simply
        // parks forever with an empty hold, silently zeroing the whole economy.  When a
        // miner has made zero progress for a long stretch, march it back to known ore.
        for (const Obj& u : units) {
            if (!is_harvester(u.type)) continue;
            UnitMem* mp = mem_for(u.id);
            if (!mp) continue;

            if (u.type == "SMIN") {
                // A mobile slave miner that is neither deployed nor mining must be walked
                // onto the field rim: the native hunt for a player house only engages once
                // ore is already within its short scan.  Deployed miners are buildings and
                // never appear here.
                if (!oreKnownNear) continue;
                if (disti(u.x, u.y, oreDeployX, oreDeployY) <= 3) continue;
                if (mp->stationary < 10 && tick - mp->orderTick < 24) continue;
                if (exit_grace(u, *mp)) continue;
                if (issue_long_move(book, u, *mp, oreDeployX, oreDeployY, Task::Harvest, 3, 26, true)) continue;
                continue;
            }
            if (mp->stationary < 20) continue;
            if (tick - mp->orderTick < 30) continue;
            if (exit_grace(u, *mp)) continue;
            if (u.cargo >= 12) {
                // A loaded miner parked for a long stretch has lost its return path or its
                // docking sequence stalled.  Walk it back next to the nearest refinery; the
                // native unload behavior takes over once the structure is in reach.
                const Obj* bestRef = nullptr;
                int bestD = 100000;
                for (const Obj& b : buildings) {
                    if (!is_refinery(b.type)) continue;
                    const int d = disti(u.x, u.y, b.x, b.y);
                    if (d < bestD) { bestD = d; bestRef = &b; }
                }
                if (bestRef && bestD > 5) {
                    if (issue_long_move(book, u, *mp, bestRef->x + 1, bestRef->y + 2, Task::Harvest, 3, 26, true)) continue;
                }
                continue;
            }
            // A miner scraping a dead patch oscillates at one or two cargo forever — never
            // empty enough for the empty-miner rescue, never full enough to haul home.
            // Productive digging physically requires wandering the field, so any miner this
            // stationary is by definition not producing, regardless of what it carries.
            // Find the nearest known ore cell, preferring cells away from the enemy.
            int bestX = -1, bestY = -1;
            double bestScore = 1e100;
            for (int pass = 0; pass < 2 && bestX < 0; ++pass) {
                for (int y = 0; y < kMapSide; ++y) {
                    for (int x = 0; x < kMapSide; ++x) {
                        const Cell& c = cells[y * kMapSide + x];
                        if (!c.resource) continue;
                        if (pass == 0) {
                            bool contested = false;
                            for (const Obj& e : enemies)
                                if (disti(x, y, e.x, e.y) <= 9) { contested = true; break; }
                            if (contested) continue;
                        }
                        const double sc = distd(u.x, u.y, x, y) + distd(x, y, baseX, baseY) * 0.25;
                        if (sc < bestScore) { bestScore = sc; bestX = x; bestY = y; }
                    }
                }
            }
            if (bestX < 0) continue;
            if (issue_long_move(book, u, *mp, bestX, bestY, Task::Harvest, 3, 26, true)) {
                continue;
            }
        }
    }

    void handle_engineers(OrderBook& book) {
        // Immediate captures: oil derricks and real enemy production assets.  Civilian
        // garrison shells are deliberately ignored; capture commands are rate-limited so
        // the engineer is not continually reset while entering.
        for (int idx : actsByKind["capture"]) {
            const Act& a = actions[idx];
            bool useful = false;
            for (const Obj& n : neutrals) {
                if (n.id == a.target && n.type == "CAOILD") useful = true;
            }
            for (const Obj& e : enemies) {
                if (e.id == a.target && (is_construction(e.type) || is_refinery(e.type) || is_war_factory(e.type) || is_power(e.type))) useful = true;
            }
            if (!useful) continue;
            const Obj* eu = find_own(a.unit);
            if (eu) if (const UnitMem* gm = mem_for(eu->id); gm && exit_grace(*eu, *gm)) continue;
            // Capture candidates enumerate every visible building, including ones far outside
            // the actual entry radius.  A long-range capture order is accepted but leaves the
            // engineer stationary; worse, remembering it as a mission suppresses the movement
            // order that would have walked him there.  Only click when genuinely adjacent.
            if (!eu || disti(eu->x, eu->y, a.x, a.y) > 5) continue;
            UnitMem* mp = mem_for(a.unit);
            if (mp && mp->task == Task::Capture && tick - mp->orderTick < 30) continue;
            if (book.push(a) && mp) {
                mp->orderTick = tick;
                mp->task = Task::Capture;
                mp->tx = a.x; mp->ty = a.y;
            }
        }
        for (int idx : actsByKind["engineer_repair"]) {
            const Act& a = actions[idx];
            UnitMem* mp = mem_for(a.unit);
            if (mp && tick - mp->orderTick < 18) continue;
            // A repair click on a distant structure is accepted but never executed; the
            // engineer freezes wherever the click found him and, on corridor maps, corks
            // the army's only passage for thousands of ticks.  Never click beyond the
            // immediate work radius.
            const Obj* eu = find_own(a.unit);
            if (!eu || disti(eu->x, eu->y, a.x, a.y) > 5) continue;
            if (book.push(a) && mp) mp->orderTick = tick;
        }
        // Cork rescue: an engineer frozen solid on a mission that plainly cannot complete
        // abandons it and falls back toward the production core.  Left alone it plugs the
        // one traversal lane out of the base pocket for the rest of the match.
        for (const Obj& u : units) {
            if (!is_engineer(u.type)) continue;
            UnitMem* mp = mem_for(u.id);
            if (!mp) continue;
            if (mp->stationary < 45) continue;
            if ((mp->task == Task::Capture || mp->task == Task::Recover || mp->stationary >= 90) && mp->tx >= -1) {
                mp->task = Task::Rally;
                mp->tx = -1; mp->ty = -1;
                mp->stationary = 0;
                // Actively back the cork out of the lane: standing still where it froze is
                // only marginally better than the impossible mission that put it there.
                issue_long_move(book, u, *mp, baseX, baseY - 2, Task::Rally, 2, 20, false);
                continue;
            }
        }

        // Walk engineers toward nearby remembered oil derrick.  Claims are target-unique;
        // contested derricks are deprioritized rather than turning the finite engineer budget
        // into a conveyor belt of casualties.
        int assigned = 0;
        std::unordered_set<std::string> claimed;
        for (const Obj& u : units) {
            if (!is_engineer(u.type)) continue;
            if (const UnitMem* mp = mem_for(u.id); mp && mp->task == Task::Capture && mp->tx >= 0)
                claimed.insert("CAOILD:" + std::to_string(mp->tx) + ":" + std::to_string(mp->ty));
        }
        for (const Obj& u : units) {
            if (!is_engineer(u.type) || assigned >= 2) continue;
            UnitMem* mp = mem_for(u.id);
            if (mp && exit_grace(u, *mp)) continue;
            if (!mp) continue;
            if (mp->task == Task::Capture && tick - mp->orderTick < 25) { ++assigned; continue; }
            if (mp->tx >= 0) claimed.erase("CAOILD:" + std::to_string(mp->tx) + ":" + std::to_string(mp->ty));
            int bestScore = -100000, tx = -1, ty = -1;
            std::string bestKey;
            for (const auto& [key, n] : neutralMarks) {
                if (n.type != "CAOILD" || claimed.count(key)) continue;
                int danger = 0;
                for (const auto& [ek, em] : enemyMarks) {
                    (void)ek;
                    if (disti(em.x, em.y, n.x, n.y) < 13) danger += em.building ? 2 : 1;
                }
                const int d = disti(u.x, u.y, n.x, n.y);
                const int score = -d * 10 - danger * 45;
                if (score > bestScore) { bestScore = score; tx = n.x; ty = n.y; bestKey = key; }
            }
            if (tx >= 0 && disti(u.x, u.y, tx, ty) < 60 && bestScore > -900) {
                if (issue_long_move(book, u, *mp, tx, ty, Task::Capture, 2, 18, true)) {
                    ++assigned;
                    claimed.insert(bestKey);
                } else if (same_target(*mp, Task::Capture, tx, ty)) {
                    ++assigned;
                    claimed.insert(bestKey);
                }
            }
        }
    }

    // ---------- combat ----------

    static bool is_defense_structure(std::string_view t) {
        return t == "GAPILL" || t == "NALASR" || t == "NABNKR" || t == "ATESLA" || t == "TESLA" ||
               t == "YAPSYT" || t == "GTGCAN" || t == "NASAM" || t == "NAFLAK" || t == "YAGGUN";
    }
    static bool is_antiair_defense(std::string_view t) {
        return t == "NASAM" || t == "NAFLAK" || t == "YAGGUN" || t == "AEGIS";
    }

    // Approximate RA2 weapon ranges in logical cells.  Candidates deliberately include every
    // visible enemy, not merely in-range targets, so these estimates are needed to avoid
    // turning "focus fire" into a suicidal deep-chase order.
    static double weapon_range_guess(std::string_view t) {
        if (t == "SREF") return 10.0;
        if (t == "V3" || t == "DRED" || t == "CARRIER") return 14.0;
        if (t == "HOWI" || t == "TELE") return 8.0;
        if (t == "GTGCAN") return 10.0;
        if (t == "MGTK" || t == "TTNK" || t == "MIND" || t == "APOC") return 6.0;
        if (is_main_tank(t) || t == "TNKD" || t == "FV" || t == "HTK" || t == "YTNK" || t == "DRON") return 5.0;
        if (t == "GGI" || t == "SHK" || t == "DESO" || t == "FLAKT") return 4.0;
        if (is_basic_infantry(t) || is_dog(t) || t == "BRUTE") return 3.0;
        if (t == "ORCA" || t == "ZEP" || t == "DISK" || t == "JUMPJET") return 5.0;
        if (t == "DEST" || t == "SUB" || t == "BSUB" || t == "HYD" || t == "AEGIS" || t == "DLPH" || t == "SQD") return 7.0;
        return 4.0;
    }

    double enemy_target_value(const Obj& e, const Obj& shooter) const {
        const double d = distd(shooter.x, shooter.y, e.x, e.y);
        double v = price(e.type) * 0.8 + (100 - e.health) * 4.0;
        // Dangerous active units and base defenses must be peeled away first.  Economic or
        // construction targets are attractive, but not worth running past a firing line.
        if (!e.building && e.category != "building") {
            if (e.category == "vehicle" || e.category == "aircraft" || e.category == "naval") v += 850;
            else if (e.type == "GGI" || e.type == "SHK" || e.type == "DESO" || e.type == "FLAKT") v += 420;
            else v += 130;
        }
        if (is_defense_structure(e.type)) v += 760;
        if (is_harvester(e.type)) v += 300;
        if (is_mcv(e.type)) v += 500;
        if (is_construction(e.type)) v += 300;
        if (is_war_factory(e.type) || is_refinery(e.type)) v += 230;
        if (is_siege_vehicle(e.type) || e.type == "V3" || e.type == "SREF" || e.type == "DRED" || e.type == "CARRIER") v += 450;
        // Main battle tanks are nearly immune to rifle fire and far too slow to chase
        // infantry around a base.  They must shoot structures and vehicles; anti-armor
        // infantry stays high priority because it genuinely threatens the spearhead.
        const bool tankShooter = is_main_tank(shooter.type) || shooter.type == "TNKD" || shooter.type == "MTNK" ||
                                 shooter.type == "HTNK" || shooter.type == "LTNK" || shooter.type == "FV";
        if (tankShooter && e.category == "infantry") {
            if (e.type == "GGI" || e.type == "SHK" || e.type == "DESO") v += 100;
            else v -= 650;
        }
        if (is_siege_vehicle(shooter.type)) {
            // Artillery exists to dismantle the firing line.  Do not let the group-wide focus
            // target turn prism/V3 volleys into low-rate potshots at infantry.
            if (e.building || e.category == "building") v += is_defense_structure(e.type) ? 1700 : 800;
            else if (e.category == "infantry") v -= 850;
            else v -= 250;
        }
        // Range shaping: inside weapon range distance is a minor tiebreak; outside it the
        // penalty grows steeply so tanks do not abandon a shelling position to chase a
        // rifleman on the far side of the enemy base.
        const double range = weapon_range_guess(shooter.type);
        if (d <= range + 1.0) v -= d * 18.0;
        else v -= range * 18.0 + (d - range - 1.0) * 240.0;
        return v;
    }

    void handle_focus_fire(OrderBook& book) {
        // Choose one coherent engagement target for the armored group.  Attack candidates
        // intentionally include every visible enemy regardless of weapon range; without a
        // group decision each tank picks a different deep objective and the spearhead splits.
        double cx = 0, cy = 0, cw = 0;
        for (const Obj& u : units) {
            if (!combat_unit(u)) continue;
            const double w = offense_unit(u) ? 3.0 : 1.0;
            cx += u.x * w; cy += u.y * w; cw += w;
        }
        if (cw <= 0) return;
        cx /= cw; cy /= cw;

        const Obj* groupTarget = nullptr;
        double groupScore = -1e100;
        for (const Obj& e : enemies) {
            double nearest = 9999;
            bool anyOffense = false;
            for (const Obj& u : units) {
                if (!combat_unit(u)) continue;
                const double d = distd(u.x, u.y, e.x, e.y);
                nearest = std::min(nearest, d);
                if (offense_unit(u)) anyOffense = true;
            }
            if (!anyOffense) continue;
            // Do not pull the formation toward far-away contacts; long-range marching handles
            // those until the formation actually arrives.
            if (nearest > 12.5) continue;
            double v = price(e.type) * 0.7 + (100 - e.health) * 4.0;
            if (!e.building && e.category != "building") {
                if (e.type == "GGI" || e.type == "SHK" || e.type == "DESO" || e.type == "FLAKT") v += 1750;
                else if (e.category == "vehicle" || e.category == "aircraft" || e.category == "naval") v += 1450;
                else if (is_harvester(e.type)) v += 800;
                else v += 160;
            } else if (is_defense_structure(e.type)) {
                // Anti-armor guns are the one thing that actually kills tanks in bulk;
                // leaving a prism tower live while shooting riflemen is how massed armor
                // evaporates on the approach.  They outrank everything but siege bait.
                if (e.type == "ATESLA" || e.type == "TESLA" || e.type == "YAPSYT" || e.type == "GTGCAN") v += 2400;
                else v += is_antiair_defense(e.type) ? 260 : 1050;
            } else if (is_war_factory(e.type) || is_refinery(e.type) || is_power(e.type)) {
                v += 430;
            } else if (is_construction(e.type) || is_mcv(e.type)) {
                v += 520;
            }
            v -= nearest * 135.0;
            v -= distd(static_cast<int>(cx), static_cast<int>(cy), e.x, e.y) * 18.0;
            if (v > groupScore) { groupScore = v; groupTarget = &e; }
        }

        const int friendlySiege = count_units(is_siege_vehicle);
        for (const Obj& u : units) {
            if (!combat_unit(u)) continue;
            if (const UnitMem* rm = mem_for(u.id); rm && ((rm->task == Task::Recover && tick - rm->orderTick < 9) || exit_grace(u, *rm))) continue;
            auto it = actsByUnit.find(u.id);
            if (it == actsByUnit.end()) continue;
            // Target hysteresis: a unit that was recently ordered onto a target keeps it as
            // long as the target is still visible and close enough to engage.  Re-picking the
            // focus victim every decision tick was restarting aim and movement constantly.
            if (UnitMem* rm2 = mem_for(u.id); rm2 && !rm2->attackTarget.empty() && tick - rm2->orderTick < 10) {
                const Obj* cur = nullptr;
                for (const Obj& e : enemies) if (e.id == rm2->attackTarget) { cur = &e; break; }
                if (cur) {
                    const double td = distd(u.x, u.y, cur->x, cur->y);
                    const double holdRange = weapon_range_guess(u.type) + 8.0;
                    bool stillOffered = false;
                    for (int idx : it->second) {
                        const Act& a = actions[idx];
                        if (a.kind == "attack" && a.target == cur->id) { stillOffered = true; break; }
                    }
                    if (td <= holdRange && stillOffered) continue;
                }
                rm2->attackTarget.clear();
            }
            int bestIdx = -1;
            double bestScore = -1e100;
            std::string wantedTarget;
            if (groupTarget) {
                const double gd = distd(u.x, u.y, groupTarget->x, groupTarget->y);
                const double engage = weapon_range_guess(u.type) + (attacking ? 4.0 : 5.5);
                if (gd <= engage) wantedTarget = groupTarget->id;
            }
            for (int idx : it->second) {
                const Act& a = actions[idx];
                if (a.kind != "attack") continue;
                const Obj* target = nullptr;
                for (const Obj& e : enemies) if (e.id == a.target) { target = &e; break; }
                if (!target) continue;
                if (!attacking && disti(target->x, target->y, coreX, coreY) > 17) continue;
                const double td = distd(u.x, u.y, target->x, target->y);
                const double engage = weapon_range_guess(u.type) + (attacking ? 3.2 : 5.0);
                if (td > engage) continue;
                // Escorting tanks prefer mobile victims while siege flattens the guns, but a
                // hard refusal to fire back is suicide: prism towers kept massacring armor that
                // stood in range obeying this skip while the rockets were still crawling up.
                double s = enemy_target_value(*target, u);
                // Static structures merely lose priority; they never become immune.
                if (friendlySiege > 0 && attacking && is_defense_structure(target->type) &&
                    !is_siege_vehicle(u.type) && u.category == "vehicle" && target->health > 25)
                    s -= 2600;
                if (!wantedTarget.empty() && target->id == wantedTarget) {
                    if (is_siege_vehicle(u.type) && !target->building && target->category != "building") s -= 1800;
                    else s += 5000;
                }
                if (s > bestScore) { bestScore = s; bestIdx = idx; }
            }
            if (bestIdx < 0) continue;
            UnitMem* mp = mem_for(u.id);
            const std::string targetKey = actions[bestIdx].target;
            // Attack orders are sticky by nature — the victim stays targeted until it dies or
            // the unit is told otherwise — so re-issuing even the identical order only restarts
            // the aim.  The window here is generous precisely because there is no upside at all
            // to a redundant re-order.
            if (mp && mp->attackTarget == targetKey && tick - mp->orderTick < 15) continue;
            if (book.push(actions[bestIdx]) && mp) {
                mp->attackTarget = targetKey;
                mp->orderTick = tick;
                mp->task = Task::Attack;
            }
        }
        // Base defenses with manual attack offers focus high-value targets too.  Buildings
        // cannot chase, so visible candidates are already effectively range-limited.
        for (const Obj& b : buildings) {
            auto it = actsByUnit.find(b.id);
            if (it == actsByUnit.end()) continue;
            // Emplacements suffer the same order-thrash penalty as mobile units: an attack
            // re-order every decision tick continuously resets their aim and they never fire.
            int& lastTk = buildingAtkTick[b.id];
            std::string& lastTg = buildingAtkTarget[b.id];
            if (!lastTg.empty() && tick - lastTk < 11) {
                bool valid = false;
                for (const Obj& e : enemies) if (e.id == lastTg) { valid = true; break; }
                if (valid) continue;
            }
            int bestIdx = -1;
            double bestScore = -1e100;
            for (int idx : it->second) {
                const Act& a = actions[idx];
                if (a.kind != "attack") continue;
                const Obj* target = nullptr;
                for (const Obj& e : enemies) if (e.id == a.target) { target = &e; break; }
                if (!target) continue;
                double s = enemy_target_value(*target, b);
                // Stickiness for the structure's current victim as well.
                if (!lastTg.empty() && target->id == lastTg) s += 1500;
                if (s > bestScore) { bestScore = s; bestIdx = idx; }
            }
            if (bestIdx >= 0) {
                const std::string tk = actions[bestIdx].target;
                if (tk == lastTg && tick - lastTk < 11) continue;
                if (book.push(actions[bestIdx])) {
                    lastTk = tick;
                    lastTg = tk;
                }
            }
        }
    }

    std::pair<int, int> staging_point() const {
        double dx = 1.0, dy = 0.4;
        if (enemyTargetValid) {
            dx = enemyTX - baseX; dy = enemyTY - baseY;
            const double len = std::sqrt(dx * dx + dy * dy);
            if (len > 0.1) { dx /= len; dy /= len; }
        } else {
            // Use a deterministic direction away from the densest building cluster.  This is
            // intentionally generic: no fixed spawn or map-name assumptions.
            const double a = 0.7 + static_cast<double>(hashu(static_cast<std::uint32_t>(baseX * 131 + baseY * 17)) % 80) / 100.0;
            dx = std::cos(a); dy = std::sin(a);
        }
        // Staging toward the enemy must not put the standing army inside the opposing
        // defense envelope: a rally cell within pillbox range converts every idle tank into
        // a free casualty long before the attack order.  Shrink the offset until the point
        // is clear of every remembered enemy building, but never inside the production core.
        double reach = 9.0;
        for (; reach > 3.5; reach -= 1.0) {
            const int px = clampi(baseX + static_cast<int>(std::lround(dx * reach)), 0, kMapSide - 1);
            const int py = clampi(baseY + static_cast<int>(std::lround(dy * reach)), 0, kMapSide - 1);
            int nearest = 9999;
            for (const auto& [mk, em] : enemyMarks) {
                if (!em.building) continue;
                nearest = std::min(nearest, disti(px, py, em.x, em.y));
            }
            if (nearest >= 13) break;
        }
        int sx = clampi(baseX + static_cast<int>(std::lround(dx * reach)), 0, kMapSide - 1);
        int sy = clampi(baseY + static_cast<int>(std::lround(dy * reach)), 0, kMapSide - 1);
        return {sx, sy};
    }

    void handle_scouts(OrderBook& book) {
        // Dogs first, then cheap infantry.  Scouts move only through validated move candidates;
        // each short leg is chosen to maximize progress along a persistent golden-angle ray.
        const int desired = enemyTargetValid ? 1 : 2;
        int active = 0;
        std::vector<const Obj*> candidates;
        for (const Obj& u : units) {
            if (is_dog(u.type) || (is_basic_infantry(u.type) && !enemyTargetValid)) candidates.push_back(&u);
        }
        std::sort(candidates.begin(), candidates.end(), [](const Obj* a, const Obj* b) {
            const bool da = is_dog(a->type), db = is_dog(b->type);
            if (da != db) return da > db;
            return a->id < b->id;
        });
        std::unordered_set<std::string> assigned;
        for (const Obj* up : candidates) {
            UnitMem* mp = mem_for(up->id);
            if (mp && mp->task == Task::Scout && active < desired) {
                ++active; assigned.insert(up->id);
            }
        }
        for (const Obj* up : candidates) {
            if (active >= desired) break;
            if (assigned.count(up->id)) continue;
            UnitMem* mp = mem_for(up->id);
            if (!mp || mp->task == Task::Capture) continue;
            mp->task = Task::Scout;
            mp->angle += 2.399963229728653;
            ++active; assigned.insert(up->id);
        }

        int scoutIndex = 0;
        for (const Obj* up : candidates) {
            const Obj& u = *up;
            if (!assigned.count(u.id)) continue;
            UnitMem* mp = mem_for(u.id);
            if (!mp) continue;
            if (exit_grace(u, *mp)) { ++scoutIndex; continue; }
            UnitMem& m = *mp;
            if (m.angle == 0.0) m.angle = 0.4 + scoutIndex * 2.399963229728653;
            // March exploration is strictly better than validated short hops: a scout leg can
            // point at unexplored fog directly and the engine navigator does not gridlock in
            // base clutter.  Re-pick the ray only when the march completes or clearly dies.
            if (same_target(m, Task::Scout, m.tx, m.ty) && tick - m.orderTick < 24 && m.stationary < 10) { ++scoutIndex; continue; }
            if (m.stationary >= 6 || (disti(u.x, u.y, m.tx, m.ty) <= 4 && tick - m.orderTick > 8)) m.angle += 1.0471975512;

            const double dirx = std::cos(m.angle), diry = std::sin(m.angle);
            // Pick a far exploration cell along the ray, preferring cells whose neighborhood
            // is still black.  Falls back inward when the map edge or known water dominates.
            int bestX = -1, bestY = -1;
            double bestScore = -1e100;
            for (int reach = 34; reach >= 12; reach -= 5) {
                const int gx = clampi(u.x + static_cast<int>(dirx * reach), 1, kMapSide - 2);
                const int gy = clampi(u.y + static_cast<int>(diry * reach), 1, kMapSide - 2);
                int unknown = 0, water = 0;
                for (int yy = gy - 4; yy <= gy + 4; ++yy) {
                    for (int xx = gx - 4; xx <= gx + 4; ++xx) {
                        if (xx < 0 || xx >= kMapSide || yy < 0 || yy >= kMapSide) continue;
                        const Cell& c = cells[yy * kMapSide + xx];
                        if (!c.explored) ++unknown;
                        else if (!land_passable_kind(c.kind)) ++water;
                    }
                }
                const double sc = unknown * 3.2 - water * 2.0 + reach * 0.8;
                if (sc > bestScore) { bestScore = sc; bestX = gx; bestY = gy; }
                if (unknown > 12) break;
            }
            bool ordered = false;
            if (bestX >= 0 && u.can("march")) {
                int sx2 = bestX, sy2 = bestY;
                // The sanitize walk reverses along the exploration ray, which conveniently
                // lands the scout on the verified frontier cell nearest the unknown space.
                if (sanitize_march_target(u.x, u.y, sx2, sy2) && disti(u.x, u.y, sx2, sy2) > 3) {
                    const std::string req = ra_arena::request::march(tick, u.id, sx2, sy2);
                    if (book.push_request(req, u.id)) {
                        m.task = Task::Scout;
                        m.tx = bestX; m.ty = bestY;
                        m.orderTick = tick;
                        ordered = true;
                    }
                }
            }
            if (!ordered) {
                // Units without march keep the old hop behavior through the long-move helper.
                if (!issue_long_move(book, u, m, bestX >= 0 ? bestX : u.x + static_cast<int>(dirx * 12),
                                     bestY >= 0 ? bestY : u.y + static_cast<int>(diry * 12), Task::Scout, 3, 18, false)) {
                    m.angle += 0.7853981634;
                    m.orderTick = tick - 1;
                }
            }
            ++scoutIndex;
        }
    }

    bool offense_unit(const Obj& u) const {
        if (!combat_unit(u)) return false;
        const bool close = close_quarters();
        // Infantry is the whole army when the map has no ore to convert into vehicles.
        const bool deadEconomy = resourceCells == 0 && tick > 120;
        if (is_basic_infantry(u.type) || u.type == "GGI" || u.type == "FLAKT") return close || deadEconomy;
        if (is_dog(u.type)) {
            if (close) return true;
            int enemyInf = 0;
            for (const auto& [mk, em] : enemyMarks)
                if (!em.building && em.category == "infantry") ++enemyInf;
            return enemyInf >= 4;
        }
        if (u.category == "vehicle" || u.category == "naval" || u.category == "aircraft") return true;
        // Strong special infantry can join after the vehicle spearhead.
        return u.type == "DESO" || u.type == "SHK" || u.type == "BRUTE" || u.type == "YURI" || u.type == "SNIPE" || u.type == "VIRUS";
    }

    bool issue_long_attack(OrderBook& book, const Obj& u, UnitMem& m, int x, int y, Task task = Task::Attack) {
        if (disti(u.x, u.y, x, y) <= 3) return false;
        // The carrot needs re-anchoring on its own short cadence; a long upstream gate
        // here used to stretch the reissue interval to 30 ticks and leave stalled units
        // without a fresh pull for most of every minute.
        if (same_target(m, task, x, y) && tick - m.orderTick < 8) return false;
        // Self-routed waypoint assault at range; micro attack-moves cover the last cells.
        if (disti(u.x, u.y, x, y) > 6 && issue_nav(book, u, m, x, y, true, task, 3)) return true;
        return issue_toward(book, u, m, x, y, true, task, 3, 6);
    }

    void handle_army(OrderBook& book) {
        // Assess current threats around any important building.
        double tx = 0, ty = 0, threatPower = 0;
        int threatCount = 0;
        for (const Obj& e : enemies) {
            if (e.building) continue;
            // Aircraft count only lightly in the ground alarm: a tank army that
            // "intercepts" jumpjets chases shadows it can never hit, yet ignoring strafing
            // runs entirely leaves production burning.  A lone scout flyer must never pull
            // the army; a genuine air wing still does, and intercept positions stay over
            // the production core either way.
            double aw = 1.0;
            if (e.category == "aircraft") aw = 0.22;
            // Only the production core matters for a general alarm.  Chasing every raider
            // near a distant captured oil derrick pulls the entire army across the map and
            // feeds it into prepared defenses one unit at a time.
            const int nearest = disti(e.x, e.y, coreX, coreY);
            // Garrisons on cramped plots sit perpetually inside generous radii and used to
            // hold the army in a permanent suicidal feed.  Only enemies genuinely at the
            // walls count as an assault.
            const int alarmRadius = close_quarters() ? 10 : 13;
            if (!buildings.empty() && nearest < alarmRadius) {
                const double p = price(e.type) * (e.health / 100.0 + 0.3) * aw;
                threatPower += p;
                tx += e.x * p; ty += e.y * p;
                ++threatCount;
            }
        }
        // Threat evaluation needs hysteresis: raw threat power hovers around the trigger
        // value as infantry wiggle in and out of the alarm radius, and every toggle used to
        // fling the whole defense between two objectives so nothing ever completed a move.
        bool threat = threatActive;
        if (!threatActive && threatCount > 0 && threatPower > 140) threat = true;
        else if (threatActive && (threatCount == 0 || threatPower < 55)) threat = false;
        threatActive = threat;
        if (threat) {
            lastThreatTick = tick;
            // Once the alarm sounds the whole home guard stays in the defend posture well
            // past the last contact; anything less invites the staging handler to yank
            // half-approached units back the instant the invader steps behind a building.
            defensePostureUntil = tick + 45;
        }
        else if (tick - lastThreatTick == 1) repelledTick = tick;

        double armyPower = 0;
        double offensePower = 0;
        int armyCount = 0;
        for (const Obj& u : units) if (combat_unit(u)) {
            double w = 1.0;
            if (is_dog(u.type) || is_basic_infantry(u.type)) w = 0.35;
            const double p = unit_power(u) * w;
            armyPower += p;
            if (offense_unit(u)) {
                double ow = 1.0;
                if (is_dog(u.type)) ow = 0.15;
                else if (u.category == "infantry") {
                    if (is_basic_infantry(u.type) || u.type == "GGI" || u.type == "FLAKT") ow = 0.28;
                    else ow = 0.55;
                }
                // Siege pieces inflate paper strength while contributing almost nothing to the
            // armored melee that decides the attack; counting them fully used to trigger the
            // wave with five fewer real tanks than the arithmetic assumed.
            if (is_siege_vehicle(u.type)) ow = std::min(ow, 0.30);
            offensePower += unit_power(u) * ow;
            }
            ++armyCount;
        }

        // Attack timing.  The decisive lesson of the massacre traces: eighteen tanks attack
        // a prepared line and die in place, thirty-four roll straight over it.  Static guns
        // are brutally cost-effective against a merely adequate force, so the wave waits for
        // overwhelming mass instead of the first numerically plausible one.
        double threshold = 17500;
        if (modeId == "meatgrind") threshold = std::min(threshold, 9000.0);
        if (cache.options()["unitCount"].integer(0) >= 10) threshold = std::min(threshold, 7000.0);
        if (modeId == "navalwar") threshold = std::min(threshold, 8000.0);
        if (close_quarters()) threshold = std::min(threshold, 4200.0);
        else if (small_map() || resourceCells < 25) threshold = std::min(threshold, 6500.0);
        if (!enemyTargetValid) threshold += 1700;
        // Dead-resource maps never grow a bigger stick: waiting for a vehicle spearhead that
        // can never exist converts every such game into a 108k-frame staring contest.  Once
        // the starting cash has been converted into bodies, the whole infantry mass must move.
        const bool deadEconomy = resourceCells == 0 && tick > 120 && credits < 400;
        if (deadEconomy) threshold = std::min(threshold, 320.0);
        (void)armyPower;
        // Threat must not block the decision to attack: on cramped plots the enemy garrison
        // is perpetually inside the alarm radius, and requiring a clear sky meant the wave
        // never formed at all.  Massed offense is the best defense there.
        if (!attacking && enemyTargetValid && offensePower >= threshold) {
            attacking = true;
            attackStartTick = tick;
        }
        // After repelling a wave, counterattack with a slightly smaller surviving force.
        // The enemy just fed its army into the perimeter; their production is dead or
        // rearming, so a fraction of the normal mass is enough — speed matters more.
        if (!attacking && enemyTargetValid && tick - repelledTick < 150 && offensePower >= threshold * 0.8) {
            attacking = true;
            attackStartTick = tick;
        }
        if (attacking && offensePower < threshold * 0.42 && tick - attackStartTick > 60 && !deadEconomy) attacking = false;
        // Commitment: once the wave is moving it must not dissolve back into staging because
        // a borderline power reading dipped for a few ticks.  Only a genuinely broken force
        // or a long stall reverts.
        if (attacking && offensePower < threshold * 0.18 && tick - attackStartTick > 40 && !deadEconomy) attacking = false;
        if (tick % 25 == 0) {
            ADBG("t%d army: attacking=%d threat=%d threatPower=%.0f offense=%.0f thr=%.0f deadEco=%d resCells=%d enemyValid=%d enemyT=%d,%d credits=%d",
                 tick, (int)attacking, (int)threat, threatPower, offensePower, threshold, (int)deadEconomy,
                 resourceCells, (int)enemyTargetValid, enemyTX, enemyTY, credits);
        }

        const auto [sx, sy] = staging_point();
        int cx = enemyTX, cy = enemyTY;
        if (threatCount && threatPower > 0) {
            const int rcx = static_cast<int>(tx / threatPower);
            const int rcy = static_cast<int>(ty / threatPower);
            // Threat centroids jitter by a cell or two as infantry wiggle.  Keep a
            // stable defense objective unless the threat genuinely shifted; constantly
            // replacing nearly identical long orders resets pathfinding and makes
            // immobilized units impossible to diagnose or recover.
            if (threatFocusX < 0 || tick - threatFocusTick > 130 || disti(rcx, rcy, threatFocusX, threatFocusY) > 5) {
                threatFocusX = rcx; threatFocusY = rcy;
            }
            threatFocusTick = tick;
            // Intercept, don't invade: the defense point is pulled back toward the production
            // core so the army fights attackers at the wall instead of feeding itself into
            // the enemy's prepared garrison a few bodies at a time.
            {
                double px = threatFocusX - coreX, py = threatFocusY - coreY;
                const double pl = std::sqrt(px * px + py * py);
                if (pl > 7.5) {
                    const double pull = (pl - 5.0) / pl;
                    cx = coreX + static_cast<int>(px * pull);
                    cy = coreY + static_cast<int>(py * pull);
                } else {
                    cx = threatFocusX; cy = threatFocusY;
                }
                defenseHoldX = cx; defenseHoldY = cy;
            }
        }

        // Median projection along the assault axis.  Fast tanks are not allowed to race
        // more than a few cells ahead of the prism/siege half of the formation.
        std::vector<double> assaultProj;
        double adx = 1.0, ady = 0.0;
        if (enemyTargetValid) {
            adx = enemyTX - baseX; ady = enemyTY - baseY;
            const double len = std::sqrt(adx * adx + ady * ady);
            if (len > 0.1) { adx /= len; ady /= len; }
        }
        if (attacking) {
            for (const Obj& u : units) {
                if (!offense_unit(u)) continue;
                assaultProj.push_back((u.x - baseX) * adx + (u.y - baseY) * ady);
            }
        }
        double medianProj = 0.0;
        if (!assaultProj.empty()) {
            std::sort(assaultProj.begin(), assaultProj.end());
            medianProj = assaultProj[assaultProj.size() / 2];
        }

        // Mass-muster coordination.  Infantry trickling through long corridors arrive one
        // at a time and die to prepared defenses no matter how good the pathing is; the
        // only way through a pillbox line is several bodies in range simultaneously.
        // The wave therefore masses at a standoff point just outside the defense envelope
        // and only charges when enough power has actually gathered.  Applies where the
        // geometry forces single-file approaches; open-field armor rolls are unaffected.
        // Massing applies on open ground too: the tikal armor wave that rolled in as it
        // happened to finish — three tanks at a time — was massacred by a prepared line
        // despite numeric superiority.  Only the scale changes with the theater.
        const bool musterActive = attacking && enemyTargetValid;
        double musterPower = 0.0;
        if (musterActive) {
            // Standoff along the axis toward home, outside the longest static-defense reach.
            double mdx = enemyTX - baseX, mdy = enemyTY - baseY;
            const double mlen = std::sqrt(mdx * mdx + mdy * mdy);
            if (mlen > 0.1) {
                mdx /= mlen; mdy /= mlen;
                musterX = clampi(enemyTX - static_cast<int>(std::lround(mdx * 10.0)), 0, kMapSide - 1);
                musterY = clampi(enemyTY - static_cast<int>(std::lround(mdy * 10.0)), 0, kMapSide - 1);
            } else { musterX = enemyTX; musterY = enemyTY; }
            const double musterRadius = 6.0 + std::min(4.0, offensePower / 6000.0);
            for (const Obj& u : units) {
                if (!offense_unit(u)) continue;
                if (distd(u.x, u.y, musterX, musterY) <= musterRadius) musterPower += unit_power(u);
            }
            // The charge is the whole army or it is nothing: a flat 1500-power trigger used
            // to fire the moment two tanks arrived, sending them in to die while thirty more
            // trailed across the map.  Scale with the army and never cap it away.
            const double need = std::max(1400.0, offensePower * 0.55);
            if (!musterCharging && musterPower >= need) {
                musterCharging = true;
                musterChargeTick = tick;
                ADBG("t%d muster CHARGE power=%.0f need=%.0f", tick, musterPower, need);
            }
            // A charge that has plainly been massacred reverts to mustering for the next wave.
            if (musterCharging && musterPower < need * 0.25 && tick - musterChargeTick > 60 &&
                offensePower < need * 0.5) {
                musterCharging = false;
                ADBG("t%d muster broken, regrouping", tick);
            }
        } else {
            musterCharging = false;
        }
        double siegeCX = 0, siegeCY = 0;
        int siegeCount = 0;
        for (const Obj& u : units) {
            if (!is_siege_vehicle(u.type)) continue;
            siegeCX += u.x; siegeCY += u.y; ++siegeCount;
        }
        if (siegeCount) { siegeCX /= siegeCount; siegeCY /= siegeCount; }

        for (const Obj& u : units) {
            if (!combat_unit(u)) continue;
            UnitMem* mp = mem_for(u.id);
            if (!mp) continue;
            UnitMem& m = *mp;
            if ((m.task == Task::Recover && tick - m.orderTick < 9) || exit_grace(u, m)) continue;
            if (m.task == Task::Scout || m.task == Task::Capture) continue;
            // Frozen units must keep receiving their carrot: skipping them here used to
            // hand ownership to the unstick handler, whose contradictory escape hops are
            // exactly what jammed the corridor bidirectionally.  The carrot cadence is
            // already rate-limited, so there is no spam cost to re-anchoring a stalled unit.
            // If the unit already has a valid focus-fire order this step, the object channel is used.
            if (book.channels.count("obj:" + u.id)) continue;

            // Posture windows: the defend decision is sticky for dozens of ticks so a
            // momentary dip in the headcount never flings the unit back onto staging orders
            // mid-approach.  Oscillation between postures — not any single bad objective —
            // is what used to freeze the entire home guard.
            const bool defensePosture = threat || tick < defensePostureUntil;
            if (threat) {
                // Everything available defends the base; distant attackers are recalled only for
                // a substantial threat, otherwise they keep pressure on the enemy.
                // Committed attackers ignore mild contacts: on cramped plots the enemy garrison
                // is perpetually "in range", and recalling the wave for it is how every assault
                // used to dissolve into a Ping-Pong of contradictory orders.
                // Once the wave is massed there is no recall for border skirmishes: the
                // attack IS the defense.  Focus-fire already makes the column fight its
                // way through contacts, and pulling it home for every probe is what used
                // to dissolve every assault into a ping-pong of contradictory orders.
                const bool committed = attacking && offense_unit(u) && threatPower < 2600;
                // Hysteresis on the recall radius too: a defender marching outward must not
                // fall out of the defense branch halfway and bounce back onto staging orders.
                const int homeRadius = (m.task == Task::Defend) ? 42 : 34;
                const bool nearHome = disti(u.x, u.y, baseX, baseY) < homeRadius;
                if (!committed && (nearHome || threatPower > 1600)) {
                    // Defense orders must breathe: an attack-move re-issued every couple of
                    // ticks restarts pathing before the unit covers even a single cell, which
                    // is how an entire home guard used to freeze within sight of the invaders.
                    if (same_target(m, Task::Defend, cx, cy) && tick - m.orderTick < 16) continue;
                    if (disti(u.x, u.y, cx, cy) > 6) {
                        // Engine-pathfined assault even over modest distances: greedy short
                        // hops gridlock in base clutter, whereas march orders navigate around
                        // the production wall on their own.
                        issue_long_attack(book, u, m, cx, cy, Task::Defend);
                    } else issue_toward(book, u, m, cx, cy, true, Task::Defend, 4, 9);
                    continue;
                }
            } else if (defensePosture && m.task == Task::Defend && !attacking && defenseHoldX >= 0) {
                // Holding the posture: the contact dipped behind a wall or below the trigger
                // for a few ticks.  Units already converging keep their order; units without
                // one re-approach the intercept.  Nobody bounces back to staging.
                if (disti(u.x, u.y, defenseHoldX, defenseHoldY) > 5 && tick - m.orderTick >= 16) {
                    issue_long_attack(book, u, m, defenseHoldX, defenseHoldY, Task::Defend);
                }
                continue;
            }

            if (attacking && enemyTargetValid) {
                // Engagement ownership: once a unit has a victim inside its weapon envelope,
                // focus-fire owns it completely.  The armor trace showed the alternative —
                // attack one step, attack-march the next, attack again the third — every
                // new order restarting the aim cycle, so forty massed tanks died around the
                // pillbox line without ever completing a shot.  Marching is for units still
                // traveling to contact; fighting units are not to be touched.
                if (combat_unit(u) && !is_siege_vehicle(u.type)) {
                    bool engaged = false;
                    const double reach = weapon_range_guess(u.type) + 2.5;
                    const bool canAA = is_aa_vehicle(u.type) || u.type == "GGI" || u.type == "FLAKT" || u.type == "SHK";
                    for (const Obj& e : enemies) {
                        // Shadows you cannot shoot are not engagement: a tank parked under a
                        // jumpjet it can never hit is a tank taken out of the battle.
                        if (!canAA && (e.category == "aircraft" || e.type == "JUMPJET")) continue;
                        if (distd(u.x, u.y, e.x, e.y) <= reach) { engaged = true; break; }
                    }
                    if (engaged) continue;
                }
                if (!offense_unit(u)) {
                    // Basic infantry forms the home screen rather than trailing kilometers
                    // behind the tank spearhead.
                    const std::uint32_t h = hashstr(u.id);
                    const int ox = static_cast<int>(h % 5) - 2;
                    const int oy = static_cast<int>((h / 5) % 5) - 2;
                    if (disti(u.x, u.y, sx + ox, sy + oy) > 3)
                        issue_toward(book, u, m, sx + ox, sy + oy, false, Task::Rally, 2, 6);
                    continue;
                }
                // Siege and escorts use the same engine-pathfined assault axis.  Range and
                // focus-fire logic separate their roles once contact is made; short greedy
                // formation moves here previously trapped the entire armored group in base clutter.
                (void)siegeCX; (void)siegeCY;
                const double proj = (u.x - baseX) * adx + (u.y - baseY) * ady;
                const bool farFromObjective = disti(u.x, u.y, enemyTX, enemyTY) > 11;
                if (!assaultProj.empty() && proj > medianProj + 8.5 && farFromObjective && tick - m.orderTick < 14) {
                    // Point units simply keep their existing assault order instead of being
                    // stopped and re-marched every step; the cooldown alone slows their
                    // effective replacement rate and lets the formation breathe.
                    continue;
                }
                // The target coordinate is a confirmed enemy-occupied map cell.  Let the engine
                // perform real long-range pathing instead of greedy short-hop movement, which
                // stalls in concave terrain.
                int ox = enemyTX, oy = enemyTY;
                if (assaultX >= 0 && disti(u.x, u.y, enemyTX, enemyTY) > 13) { ox = assaultX; oy = assaultY; }
                // Artillery never closes with the armor: rockets outrange every gun on the
                // field by a wide margin, so a siege piece inside the envelope is simply a
                // dead one.  Hold the standoff ring and let focus-fire hand it buildings;
                // the tanks only charge once the guns have been softened or are busy.
                if (is_siege_vehicle(u.type) && enemyTargetValid) {
                    const int sd = disti(u.x, u.y, enemyTX, enemyTY);
                    if (sd <= 15) {
                        if (sd < 11) {
                            // Bounced too deep somehow: step back out to the ring instead of
                            // trading with the perimeter guns on their terms.
                            const int rx = u.x + (u.x - enemyTX) * 4 / std::max(1, sd);
                            const int ry = u.y + (u.y - enemyTY) * 4 / std::max(1, sd);
                            if (tick - m.orderTick >= 12) issue_long_move(book, u, m, rx, ry, Task::Attack, 3, 16, false);
                        } else if (tick - m.orderTick >= 24 && !book.channels.count("obj:" + u.id)) {
                            // Hold the ring on a guard order: the piece keeps whatever target
                            // focus-fire assigned, but any stale forward march is cancelled
                            // instead of carrying it into the guns.
                            if (u.can("guard") || true) {
                                if (book.push_request(ra_arena::request::guard(tick, u.id), u.id)) {
                                    m.task = Task::Attack; m.orderTick = tick;
                                }
                            }
                        }
                        continue;
                    }
                }
                if (musterActive && !musterCharging && disti(u.x, u.y, enemyTX, enemyTY) > 11) {
                    // Head for the standoff massing point and hold there.  Units already
                    // inside the enemy envelope keep their attack order — pulling them out
                    // under fire is how columns get shot in the back.
                    ox = musterX; oy = musterY;
                    if (disti(u.x, u.y, ox, oy) > 3) issue_long_attack(book, u, m, ox, oy);
                } else {
                    issue_long_attack(book, u, m, ox, oy);
                }
            } else {
                // Stage outside the construction clutter.  This is also what keeps newly produced
                // units from sealing the refinery entrance.
                const std::uint32_t h = hashstr(u.id);
                const int ox = static_cast<int>(h % 5) - 2;
                const int oy = static_cast<int>((h / 5) % 5) - 2;
                if (disti(u.x, u.y, sx + ox, sy + oy) > 3) {
                    if (disti(u.x, u.y, sx + ox, sy + oy) > 7) issue_long_move(book, u, m, sx + ox, sy + oy, Task::Rally, 2, 20, false);
                    else issue_toward(book, u, m, sx + ox, sy + oy, false, Task::Rally, 2, 6);
                }
            }
        }
    }
};

}  // namespace

int main() {
    Aurora bot;
    ra_arena::Options options;
    options.name = "aurora";
    options.version = "0.1.0";
    options.cache = &bot.cache;
    options.binary_view = true;
    options.binary_veterancy = true;
    options.binary_map_knowledge = true;
    options.binary_superweapon_timers = true;
    options.binary_visuals = true;
    return ra_arena::run([&](const Value& view) { return bot.decide(view); }, options);
}
