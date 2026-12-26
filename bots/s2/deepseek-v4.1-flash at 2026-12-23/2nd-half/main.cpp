#include "ra_arena_bot.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace {

using ra_arena::Value;

struct Pos {
    int x = 0;
    int y = 0;
};

bool operator==(const Pos& a, const Pos& b) { return a.x == b.x && a.y == b.y; }
bool operator!=(const Pos& a, const Pos& b) { return !(a == b); }

double dist(const Pos& a, const Pos& b) {
    double dx = static_cast<double>(a.x - b.x);
    double dy = static_cast<double>(a.y - b.y);
    return std::sqrt(dx * dx + dy * dy);
}
double dist2(const Pos& a, const Pos& b) {
    double dx = static_cast<double>(a.x - b.x);
    double dy = static_cast<double>(a.y - b.y);
    return dx * dx + dy * dy;
}
long long cellKey(int x, int y) { return (static_cast<long long>(x) << 16) | (y & 0xffff); }
long long cellKey(const Pos& p) { return cellKey(p.x, p.y); }

std::string lower(std::string_view s) {
    std::string out;
    out.reserve(s.size());
    for (char c : s) out.push_back(static_cast<char>(std::tolower(static_cast<unsigned char>(c))));
    return out;
}

enum class Mode { Unknown, Battle, Meatgrind, Navalwar, Megawealth };

struct MapDef {
    std::string name;
    std::vector<Pos> starts;
    std::vector<std::pair<int, int>> diagonals;
    std::vector<Pos> wells;
};

const std::vector<MapDef>& mapDefs() {
    static const std::vector<MapDef> defs = {
        {"xmp32s8.map",
         {{39, 82}, {88, 34}, {151, 119}, {87, 157}, {50, 121}, {119, 152}, {146, 76}, {120, 83}},
         {{0, 6}, {1, 3}, {3, 5}, {4, 7}},
         {}},
        {"tourofegypt.map",
         {{22, 72}, {41, 91}, {62, 111}, {72, 22}, {91, 41}, {111, 61}},
         {{0, 3}, {1, 4}, {2, 5}},
         {}},
        {"xtsunami.map",
         {{56, 99}, {100, 58}, {134, 98}, {106, 141}},
         {{0, 2}, {1, 3}},
         {{100, 149}, {50, 106}, {86, 49}, {143, 93}, {84, 52}, {51, 109}, {83, 136}, {145, 96}}},
        {"xmp10s4.map",
         {{125, 81}, {84, 40}, {44, 87}, {80, 124}},
         {{0, 2}, {1, 3}},
         {{72, 73}, {78, 72}, {112, 51}, {96, 95}, {56, 116}, {71, 79}, {90, 96}, {97, 90}}},
    };
    return defs;
}

const MapDef* findMapDef(const std::string& name) {
    std::string low = lower(name);
    for (const auto& d : mapDefs())
        if (d.name == low) return &d;
    return nullptr;
}

int powerOf(std::string_view t) {
    if (t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR") return 200;
    if (t == "GAREFN" || t == "NAREFN" || t == "YAREFN") return -50;
    if (t == "GAPILE" || t == "NAHAND" || t == "YABRCK") return -10;
    if (t == "GAWEAP" || t == "NAWEAP" || t == "YAWEAP") return -25;
    if (t == "GAAIRC" || t == "NARADR" || t == "NAPSIS") return -50;
    if (t == "GATECH" || t == "NATECH" || t == "YATECH") return -100;
    if (t == "GAYARD" || t == "NAYARD" || t == "YAYARD") return -25;
    if (t == "GADEPT" || t == "NADEPT") return -25;
    if (t == "GAOREP" || t == "GAWEAT" || t == "GACSPH") return -200;
    if (t == "GASPYSAT") return -100;
    if (t == "NASAM" || t == "NAFLAK" || t == "YAGGUN") return -50;
    if (t == "ATESLA" || t == "TESLA") return -75;
    return 0;
}

int costOf(std::string_view t) {
    if (t == "MTNK" || t == "HTNK") return 700;
    if (t == "TNKD") return 900;
    if (t == "TTNK" || t == "BEAG" || t == "ORCA" || t == "AEGIS") return 1200;
    if (t == "APOC") return 1750;
    if (t == "GGI") return 400;
    if (t == "E1" || t == "E2") return 200;
    if (t == "ENGINEER") return 500;
    if (t == "FV" || t == "FLAKT" || t == "DESO" || t == "HYD") return 600;
    if (t == "DEST" || t == "SUB" || t == "DLPH" || t == "SQD") return 1000;
    if (t == "CARRIER" || t == "DRED" || t == "BSUB") return 2000;
    if (t == "MGTK" || t == "SNIPE" || t == "SREF" || t == "BFRT" || t == "GRIZ") return 1000;
    if (t == "TERROR") return 200;
    if (t == "DTRUCK") return 1500;
    if (t == "GAPILL" || t == "NALASR") return 500;
    if (t == "NASAM" || t == "NAFLAK") return 1000;
    return 700;
}

bool isAA(std::string_view t) {
    return t == "NASAM" || t == "NAFLAK" || t == "AEGIS" || t == "HYD" ||
           t == "FLAKT" || t == "FV" || t == "GGI" || t == "YAGGUN" ||
           t == "ATESLA" || t == "TESLA" || t == "AEGIS";
}

bool isHarvester(std::string_view t) {
    return t == "CMIN" || t == "HARV" || t == "SMIN";
}
bool isMCV(std::string_view t) {
    return t == "AMCV" || t == "SMCV" || t == "PCV";
}
bool isEngineerType(std::string_view t) {
    return t == "ENGINEER" || t == "SENGINEER" || t == "YENGINEER";
}
bool isAircraftType(std::string_view t) {
    return t == "BEAG" || t == "ORCA" || t == "SHAD" || t == "ZEP" ||
           t == "JUMPJET" || t == "SCHP" || t == "DISK" || t == "HORNET";
}

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> actors;
    std::unordered_set<std::string> lanes;
    long long cap = 128;

    bool add(std::string id, std::string_view actor, std::string_view lane) {
        if (static_cast<long long>(orders.size()) >= cap) return false;
        if (id.empty()) return false;
        std::string a(actor);
        if (!a.empty() && actors.count(a)) return false;
        std::string l(lane);
        if (!l.empty() && lanes.count(l)) return false;
        orders.push_back(std::move(id));
        if (!a.empty()) actors.insert(std::move(a));
        if (!l.empty()) lanes.insert(std::move(l));
        return true;
    }

    bool addCandidate(const Value& a, bool use_unit, bool use_lane) {
        std::string_view actor = use_unit ? a["unit"].string() : std::string_view();
        std::string_view lane = use_lane ? a["category"].string() : std::string_view();
        return add(std::string(a["id"].string()), actor, lane);
    }
};

struct UnitInfo {
    std::string id;
    std::string type;
    std::string category;
    Pos p;
    int health = 100;
    int ammo = -1;
    int maxAmmo = -1;
    int occupants = -1;
    int capacity = -1;
    int passengerSizeUsed = -1;
    std::vector<std::string> passengers;
    bool reloading = false;
    bool aircraft = false;
    bool engineer = false;
    bool harvester = false;
    bool mcv = false;
    bool combat = false;
    bool moving = false;
    bool hasDest = false;
    Pos dest;
    std::string mission;
    std::string target;
    std::vector<std::string> caps;
    bool hasCap(std::string_view c) const {
        for (const auto& s : caps) if (s == c) return true;
        return false;
    }
};

struct EnemyInfo {
    std::string id;
    std::string type;
    std::string category;
    Pos p;
    int health = 100;
    bool building = false;
};

struct State {
    bool mapParsed = false;
    Mode mode = Mode::Unknown;
    const MapDef* mapDef = nullptr;
    std::string mapName;

    bool baseKnown = false;
    Pos base{0, 0};
    Pos baseForEnemy{0, 0};
    Pos myStart{0, 0};
    Pos enemyStart{0, 0};
    bool enemyStartKnown = false;

    std::unordered_map<long long, bool> ore;
    std::vector<Pos> knownWells;
    std::unordered_set<long long> knownWellSet;
    std::unordered_set<long long> ownWells;
    std::unordered_set<long long> blockedWells;

    std::unordered_map<long long, EnemyInfo> enemyMem;  // recent enemy buildings
    std::unordered_map<long long, int> enemyMemTick;

    bool launched = false;
    bool waveActive = false;
    bool coastalYardBuilt = false;
    Pos coastalWaterTarget{0, 0};
    bool coastalWaterFound = false;
    std::string coastalScoutId;
    int coastalScoutIdx = 0;
    int coastalScoutTick = -1000;
    int waveLaunchTick = 0;
    std::unordered_set<std::string> waveIds;
    std::unordered_set<std::string> homeIds;
    int launchTick = 0;
    int lastSearchTick = 0;
    Pos searchObjective{0, 0};

    std::unordered_map<std::string, int> lastOrderTick;
    std::unordered_map<std::string, Pos> lastOrderDest;
    std::unordered_map<std::string, Pos> engLastPos;
    std::unordered_map<std::string, int> engStuckTicks;
    std::unordered_map<std::string, Pos> engTarget;
    std::unordered_map<std::string, int> engTryIdx;

    std::unordered_map<std::string, std::string> aliasType;
    bool megaDropDone = false;
    bool megaDelivering = false;
    Pos megaDropPoint{0, 0};
    bool megaDropPointSet = false;
    int megaLoadTick = -1000;
    std::unordered_set<long long> megaDropWells;
    Pos megaDropWell{0, 0};
    bool megaDropWellSet = false;
    int megaDropOff = 0;
    int megaDropTick = 0;
    int lastCoastalScanFrame = -1000;

    bool navalRelocating = false;
    bool navalRelocateDone = false;
    bool navalSawMcu = false;
    bool navalFallback = false;
    bool navalSkipYard = false;
    int navalRelocStartTick = 0;
    int navalYardReadyTick = -1;
    int navalStage = 0;
    int navalStartIdx = -1;
    int navalTryIdx = 0;
    int navalTryTick = -1000;
    Pos navalShoreTarget{0, 0};
    Pos navalBasePos{0, 0};
    std::vector<Pos> navalAnchorList;
    bool navalShoreTargetSet = false;
    int damageFrame = -100000;

    int tick = 0;
    int frame = 0;
    int lastEnemySeenFrame = -100000;
    int lastBaseThreatFrame = -100000;
};

struct Bot {
    ra_arena::MatchCache cache;
    State st;
    bool curEarlyDone = false;
    bool curBaseThreat = false;
    bool curEnemyAir = false;

    // ------------------------------------------------------------------
    // observation helpers
    // ------------------------------------------------------------------
    static std::vector<UnitInfo> parseUnits(const Value& arr) {
        std::vector<UnitInfo> out;
        for (const auto& u : arr.array()) {
            UnitInfo i;
            i.id = std::string(u["id"].string());
            i.type = std::string(u["type"].string());
            i.category = std::string(u["category"].string());
            i.p = {static_cast<int>(u["x"].integer()), static_cast<int>(u["y"].integer())};
            i.health = static_cast<int>(u["health"].integer(100));
            i.ammo = static_cast<int>(u["ammo"].integer(-1));
            i.maxAmmo = static_cast<int>(u["maxAmmo"].integer(-1));
            i.occupants = static_cast<int>(u["occupants"].integer(-1));
            i.capacity = static_cast<int>(u["capacity"].integer(-1));
            i.passengerSizeUsed = static_cast<int>(u["passengerSizeUsed"].integer(-1));
            for (const auto& ps : u["passengers"].array()) i.passengers.emplace_back(ps.string());
            if (i.occupants < 0 && u["passengers"].kind() == Value::Kind::Array)
                i.occupants = static_cast<int>(u["passengers"].array().size());
            i.reloading = u["reloading"].boolean(false);
            i.moving = u["moving"].boolean(false);
            if (u["destinationX"].kind() == Value::Kind::Int && u["destinationY"].kind() == Value::Kind::Int) {
                i.hasDest = true;
                i.dest = {static_cast<int>(u["destinationX"].integer()),
                          static_cast<int>(u["destinationY"].integer())};
            }
            i.mission = std::string(u["mission"].string());
            i.target = std::string(u["target"].string());
            for (const auto& c : u["capabilities"].array()) i.caps.emplace_back(c.string());
            i.mcv = isMCV(i.type);
            i.engineer = isEngineerType(i.type);
            i.harvester = isHarvester(i.type);
            i.aircraft = i.category == "aircraft" || isAircraftType(i.type);
            i.combat = !i.mcv && !i.engineer && !i.harvester &&
                       (i.category == "infantry" || i.category == "vehicle" ||
                        i.category == "aircraft" || i.category == "naval");
            out.push_back(std::move(i));
        }
        return out;
    }

    static std::vector<EnemyInfo> parseEnemies(const Value& arr) {
        std::vector<EnemyInfo> out;
        for (const auto& u : arr.array()) {
            EnemyInfo i;
            i.id = std::string(u["id"].string());
            i.type = std::string(u["type"].string());
            i.category = std::string(u["category"].string());
            i.p = {static_cast<int>(u["x"].integer()), static_cast<int>(u["y"].integer())};
            i.health = static_cast<int>(u["health"].integer(100));
            i.building = i.category == "building" || i.category == "defense" ||
                         i.type == "GACNST" || i.type == "NACNST" || i.type == "YACNST";
            out.push_back(std::move(i));
        }
        return out;
    }

    // ------------------------------------------------------------------
    // map / memory update
    // ------------------------------------------------------------------
    void parseMatchInfo() {
        if (st.mapParsed || cache.revision() == 0) return;
        const Value& info = cache.info();
        if (info.is_null()) return;
        st.mapName = std::string(info["map"]["name"].string());
        std::string modeId = lower(info["mode"]["id"].string());
        if (modeId == "battle") st.mode = Mode::Battle;
        else if (modeId == "meatgrind") st.mode = Mode::Meatgrind;
        else if (modeId == "navalwar") st.mode = Mode::Navalwar;
        else if (modeId == "megawealth") st.mode = Mode::Megawealth;
        else st.mode = Mode::Unknown;
        st.mapDef = findMapDef(st.mapName);
        if (st.mapDef) {
            for (const auto& w : st.mapDef->wells) addWell(w);
        }
        st.mapParsed = true;
    }

    void addWell(const Pos& p) {
        if (st.knownWellSet.count(cellKey(p))) return;
        st.knownWellSet.insert(cellKey(p));
        st.knownWells.push_back(p);
    }

    void recomputeEnemyStart() {
        if (!st.baseKnown) return;
        if (!st.mapDef || st.mapDef->starts.empty()) return;
        int best = 0;
        double bd = 1e18;
        for (int i = 0; i < static_cast<int>(st.mapDef->starts.size()); ++i) {
            double d = dist2(st.base, st.mapDef->starts[i]);
            if (d < bd) { bd = d; best = i; }
        }
        st.myStart = st.mapDef->starts[best];
        int opp = -1;
        for (auto [a, b] : st.mapDef->diagonals) {
            if (a == best) opp = b;
            else if (b == best) opp = a;
        }
        if (opp < 0) {
            double fd = -1;
            for (int i = 0; i < static_cast<int>(st.mapDef->starts.size()); ++i) {
                if (i == best) continue;
                double d = dist2(st.mapDef->starts[best], st.mapDef->starts[i]);
                if (d > fd) { fd = d; opp = i; }
            }
        }
        if (opp >= 0) {
            st.enemyStart = st.mapDef->starts[opp];
            st.enemyStartKnown = true;
        }
    }

    void updateMemory(const Value& view, const std::vector<UnitInfo>& units,
                      const std::vector<EnemyInfo>& enemies, const std::vector<Value>& buildings) {
        // base position
        Pos nb{0, 0};
        bool found = false;
        for (const auto& b : buildings) {
            if (b["type"].string() == "GACNST" || b["type"].string() == "NACNST" ||
                b["type"].string() == "YACNST") {
                nb = {static_cast<int>(b["x"].integer()), static_cast<int>(b["y"].integer())};
                found = true;
                break;
            }
        }
        if (!found) {
            for (const auto& u : units) {
                if (u.mcv) { nb = u.p; found = true; break; }
            }
        }
        if (found) {
            if (!st.baseKnown || dist2(nb, st.base) > 25.0 || !st.enemyStartKnown) {
                st.base = nb;
                st.baseKnown = true;
                st.baseForEnemy = nb;
                recomputeEnemyStart();
            }
        }

        for (const auto& u : units) st.aliasType[u.id] = u.type;

        // ore memory from explored terrain (kind 5) and visible terrain samples
        for (const auto& row : view["exploredTerrain"].array()) {
            int ry = static_cast<int>(row["y"].integer(-1));
            int rx = static_cast<int>(row["x"].integer(512));
            if (ry < 0 || rx < 0) continue;
            std::string_view cells = row["cells"].string();
            for (size_t i = 0; i < cells.size(); ++i) {
                auto ec = ra_arena::decode_explored_cell(cells[i]);
                if (ec.kind == 5) st.ore.emplace(cellKey(rx + static_cast<int>(i), ry), true);
            }
        }
        for (const auto& tile : view["terrain"].array()) {
            int kind = static_cast<int>(tile["kind"].integer(-1));
            int x = static_cast<int>(tile["x"].integer(-1));
            int y = static_cast<int>(tile["y"].integer(-1));
            if (kind == 5 && x >= 0 && y >= 0) {
                long long o = tile["ore"].integer(-1);
                if (o != 0 || tile["gems"].boolean(false)) st.ore.emplace(cellKey(x, y), true);
            }
        }

        // neutral oil wells seen
        for (const auto& n : view["neutralBuildings"].array()) {
            if (n["type"].string() == "CAOILD") {
                addWell({static_cast<int>(n["x"].integer()), static_cast<int>(n["y"].integer())});
            }
        }
        // own wells
        st.ownWells.clear();
        for (const auto& b : buildings) {
            if (b["type"].string() == "GAYARD" || b["type"].string() == "NAYARD" || b["type"].string() == "YAYARD")
                st.coastalYardBuilt = true;
            if (b["type"].string() == "CAOILD") {
                long long k = cellKey(static_cast<int>(b["x"].integer()), static_cast<int>(b["y"].integer()));
                st.ownWells.insert(k);
                addWell({static_cast<int>(b["x"].integer()), static_cast<int>(b["y"].integer())});
            }
        }

        // enemy memory: remember enemy buildings and positions
        for (const auto& e : enemies) {
            if (e.building) {
                long long k = cellKey(e.p);
                st.enemyMem[k] = e;
                st.enemyMemTick[k] = st.frame;
            }
        }
        if (!enemies.empty()) st.lastEnemySeenFrame = st.frame;
        // prune remembered buildings not revived for a long while
        if (st.enemyMem.size() > 64) {
            for (auto it = st.enemyMem.begin(); it != st.enemyMem.end();) {
                if (st.frame - st.enemyMemTick[it->first] > 5000) {
                    st.enemyMemTick.erase(it->first);
                    it = st.enemyMem.erase(it);
                } else ++it;
            }
        }
    }

    static int buildingCount(const std::vector<Value>& buildings, const std::vector<Value>& prod,
                             std::string_view type) {
        int n = 0;
        for (const auto& b : buildings)
            if (b["type"].string() == type) ++n;
        for (const auto& p : prod)
            if (p["type"].string() == type) ++n;
        return n;
    }

    struct PlanInput {
        const Value* view = nullptr;
        std::vector<Value> dummy;
    };

    // ------------------------------------------------------------------
    // placement
    // ------------------------------------------------------------------
    struct NavalChain { Pos p0, a1, b2, a2; };
    NavalChain navalChain() const {
        static const NavalChain chains[4] = {
            {{49, 103}, {48, 101}, {42, 107}, {40, 108}},
            {{104, 55}, {102, 57}, {108, 56}, {110, 54}},
            {{127, 96}, {127, 98}, {121, 104}, {119, 106}},
            {{103, 142}, {102, 140}, {96, 134}, {94, 132}}};
        int idx = st.navalStartIdx;
        if (idx < 0 || idx > 3) idx = 0;
        return chains[idx];
    }
    int navalStartIndex() const {
        if (st.navalStartIdx >= 0) return st.navalStartIdx;
        if (!st.mapDef) return 0;
        int best = 0; double bd = 1e18;
        for (int i = 0; i < static_cast<int>(st.mapDef->starts.size()); ++i) {
            double d = dist2(st.base, st.mapDef->starts[i]);
            if (d < bd) { bd = d; best = i; }
        }
        return best;
    }
    void navalWaterDir(double& wx, double& wy) const {
        static const double dirs[4][2] = {
            {0.27, 0.96}, {0.67, -0.74}, {-0.77, -0.64}, {0.0, 1.0}};
        wx = 0.0; wy = 1.0;
        int best = navalStartIndex();
        if (best >= 0 && best < 4) { wx = dirs[best][0]; wy = dirs[best][1]; }
    }

    Pos waterTargetForIndex(int idx) const {
        std::string mn = lower(st.mapName);
        if (mn.find("tsunami") != std::string::npos) {
            static const Pos w[4] = {{39, 85}, {110, 47}, {119, 85}, {117, 151}};
            return w[((idx % 4) + 4) % 4];
        }
        if (mn.find("xmp10s4") != std::string::npos) {
            static const Pos w[4] = {{132, 86}, {95, 45}, {43, 73}, {89, 130}};
            return w[((idx % 4) + 4) % 4];
        }
        return {0, 0};
    }
    Pos waterTarget() const {
        if (st.coastalWaterFound) return st.coastalWaterTarget;
        return waterTargetForIndex(navalStartIndex());
    }
    int startIndexForPos(const Pos& p) const {
        if (!st.mapDef) return 0;
        int best = 0; double bd = 1e18;
        for (int i = 0; i < static_cast<int>(st.mapDef->starts.size()); ++i) {
            double d = dist2(p, st.mapDef->starts[i]);
            if (d < bd) { bd = d; best = i; }
        }
        return best;
    }
    int minCoastalCheb(const std::vector<Value>& buildings) const {
        Pos W = waterTarget();
        if (W.x == 0 && W.y == 0) return 0;
        int best = 999;
        for (const auto& b : buildings) {
            Pos bp{static_cast<int>(b["x"].integer()), static_cast<int>(b["y"].integer())};
            int d = std::max(std::abs(bp.x - W.x), std::abs(bp.y - W.y));
            best = std::min(best, d);
        }
        return best;
    }

    void updateCoastalWater(const Value& view) {
        if (st.mode != Mode::Navalwar && st.mode != Mode::Megawealth) return;
        if (st.coastalYardBuilt && st.frame - st.lastCoastalScanFrame < 90) return;
        st.lastCoastalScanFrame = st.frame;
        std::unordered_set<long long> water;
        for (const auto& row : view["exploredTerrain"].array()) {
            int ry = static_cast<int>(row["y"].integer(-1));
            int rx = static_cast<int>(row["x"].integer(512));
            if (ry < 0 || rx < 0) continue;
            std::string_view cells = row["cells"].string();
            for (size_t i = 0; i < cells.size(); ++i) {
                auto ec = ra_arena::decode_explored_cell(cells[i]);
                if (ec.kind == 2) water.insert(cellKey(rx + static_cast<int>(i), ry));
            }
        }
        Pos hard = waterTargetForIndex(navalStartIndex());
        Pos best{0, 0};
        double bd = 1e18;
        bool found = false;
        for (long long k : water) {
            int x = static_cast<int>(static_cast<uint32_t>(k >> 16));
            int y = static_cast<int>(static_cast<uint32_t>(k & 0xffff));
            bool ok = true;
            for (int dx = 0; dx < 4 && ok; ++dx)
                for (int dy = 0; dy < 4; ++dy)
                    if (!water.count(cellKey(x + dx, y + dy))) { ok = false; break; }
            if (!ok) continue;
            Pos ref = (hard.x != 0 || hard.y != 0) ? hard : st.base;
            double d = dist2(Pos{x + 1, y + 1}, Pos{ref.x + 1, ref.y + 1});
            if (d < bd) { bd = d; best = Pos{x, y}; found = true; }
        }
        if (found) {
            st.coastalWaterFound = true;
            st.coastalWaterTarget = best;
        } else {
            st.coastalWaterFound = false;
        }
    }

    double placeScore(std::string_view type, const Pos& p, const Value& view) const {
        if (!st.baseKnown) return 0.0;
        Pos base = st.base;
        double dx = 0.0, dy = 0.0;
        if (st.enemyStartKnown) {
            double d = dist(base, st.enemyStart);
            if (d > 0.5) { dx = (st.enemyStart.x - base.x) / d; dy = (st.enemyStart.y - base.y) / d; }
        }
        if (st.mode == Mode::Navalwar || st.mode == Mode::Megawealth) {
            Pos W = waterTarget();
            bool haveW = (W.x != 0 || W.y != 0);
            if (haveW && (type == "GAYARD" || type == "NAYARD" || type == "YAYARD"))
                return dist(p, W) + 0.12 * dist(p, base);
            if (haveW && !st.coastalYardBuilt &&
                (type == "GAPOWR" || type == "GAREFN" || type == "GAPILE"))
                return dist(p, W) + 0.05 * dist(p, base);
            if (st.mode == Mode::Navalwar && haveW && type == "GAPILL" && !st.coastalYardBuilt)
                return dist(p, W) + 0.05 * dist(p, base);
            if (st.mode == Mode::Navalwar && haveW && type == "NASAM") {
                Pos target{static_cast<int>(std::lround(base.x + dx * 5)),
                           static_cast<int>(std::lround(base.y + dy * 5))};
                return dist(p, target);
            }
            if (st.mode == Mode::Navalwar &&
                (type == "GAAIRC" || type == "GATECH" || type == "GADEPT")) {
                Pos target{static_cast<int>(std::lround(base.x - dx * 3.0)),
                           static_cast<int>(std::lround(base.y - dy * 3.0))};
                return dist(p, target) + 0.05 * dist(p, base);
            }
            return dist(p, base);
        }
        if (type == "GAREFN" || type == "NAREFN" || type == "YAREFN") {
            Pos bestOre{0, 0};
            double bd = 1e18;
            bool found = false;
            for (const auto& kv : st.ore) {
                Pos q{static_cast<int>(kv.first >> 16), static_cast<int>(kv.first & 0xffff)};
                double dBase = dist(q, base);
                if (dBase > 26.0) continue;
                double d = dist(p, q) + 0.35 * dBase;
                if (d < bd) { bd = d; bestOre = q; found = true; }
            }
            double score = found ? dist(p, bestOre) + 0.25 * dist(p, base) : dist(p, base);
            // avoid building directly on top of base axis? engine already prevents overlap
            return score;
        }
        if (type == "GAYARD" || type == "NAYARD" || type == "YAYARD") {
            if (st.mode == Mode::Navalwar) {
                double wx, wy;
                navalWaterDir(wx, wy);
                Pos target{static_cast<int>(std::lround(base.x + wx * 8.0)),
                           static_cast<int>(std::lround(base.y + wy * 8.0))};
                return 0.8 * dist(p, target) + 0.3 * dist(p, base);
            }
            Pos target{static_cast<int>(base.x + dx * 5), static_cast<int>(base.y + dy * 5)};
            return 0.7 * dist(p, target) + 0.5 * dist(p, base);
        }
        if (type == "GAPILL" || type == "NALASR") {
            double score = dist(p, base);
            for (const auto& b : view["buildings"].array()) {
                std::string_view bt = b["type"].string();
                if (bt == type || bt == "NASAM") {
                    Pos bp{static_cast<int>(b["x"].integer()), static_cast<int>(b["y"].integer())};
                    double d = dist(p, bp);
                    if (d < 5.0) score += (5.0 - d) * 3.0;
                }
            }
            return score;
        }
        if (type == "NASAM" || type == "NAFLAK") {
            Pos target{static_cast<int>(base.x + dx * 5), static_cast<int>(base.y + dy * 5)};
            double score = dist(p, target);
            for (const auto& b : view["buildings"].array()) {
                std::string_view bt = b["type"].string();
                if (bt == type) {
                    Pos bp{static_cast<int>(b["x"].integer()), static_cast<int>(b["y"].integer())};
                    double d = dist(p, bp);
                    if (d < 5.0) score += (5.0 - d) * 2.0;
                }
            }
            return score;
        }
        if (type == "GAAIRC" || type == "GATECH" || type == "GADEPT") {
            Pos target{static_cast<int>(std::lround(base.x - dx * 3.0)),
                       static_cast<int>(std::lround(base.y - dy * 3.0))};
            return dist(p, target) + 0.05 * dist(p, base);
        }
        // default: pack near base
        return dist(p, base);
    }

    // ------------------------------------------------------------------
    // build planning
    // ------------------------------------------------------------------
    std::string desiredBuilding(const Value& view, const std::vector<Value>& buildings,
                                const std::vector<Value>& prod) const {
        if (buildingCount(buildings, prod, "GACNST") < 1) return {};
        auto h = [&](std::string_view t) { return buildingCount(buildings, prod, t); };

        const Value& eco = view["economy"];
        int out = static_cast<int>(eco["powerOutput"].integer(0));
        int drain = static_cast<int>(eco["powerDrain"].integer(0));
        long long credits = eco["credits"].integer(0);
        std::string want;

        auto needPower = [&](const std::string& candidate) -> std::string {
            int pd = powerOf(candidate);
            if (pd > 0) return candidate;
            if (out < drain + (-pd)) return "GAPOWR";
            return candidate;
        };

        Mode m = st.mode;
        if (m == Mode::Meatgrind || m == Mode::Unknown) {
            if (h("GAPOWR") < 1) want = "GAPOWR";
            else if (h("GAREFN") < 1) want = "GAREFN";
            else if (h("GAPILE") < 1) want = "GAPILE";
            else if (h("GAWEAP") < 1) want = "GAWEAP";
            else if (h("GAAIRC") < 1) want = "GAAIRC";
            else if (h("GAREFN") < 2) want = "GAREFN";
            else if (h("GAPOWR") < 2) want = "GAPOWR";
            else if (h("GAREFN") < 3) want = "GAREFN";
            else {
                if (out < drain) want = "GAPOWR";
                else if (st.frame > 45 * 240 && h("GADEPT") < 1 && credits >= 900) want = "GADEPT";
                else if (st.frame > 45 * 260 && h("GAREFN") < 4 && credits >= 2200) want = "GAREFN";
                else if (st.frame > 45 * 260 && h("GAPOWR") < 3 && h("GAREFN") >= 4 && credits >= 2200) want = "GAPOWR";
                else want.clear();
            }
            if (!want.empty() && want != "GAPOWR") want = needPower(want);
        } else if (m == Mode::Battle) {
            if (h("GAPOWR") < 1) want = "GAPOWR";
            else if (h("GAREFN") < 1) want = "GAREFN";
            else if (h("GAREFN") < 2) want = "GAREFN";
            else if (h("GAAIRC") < 1) want = "GAAIRC";
            else if (h("GAPILE") < 1) want = "GAPILE";
            else if (h("GAWEAP") < 1) want = "GAWEAP";
            else if (h("GAPOWR") < 2) want = "GAPOWR";
            else if (h("GATECH") < 1) want = "GATECH";
            else if (out < drain) want = "GAPOWR";
            else if (h("GADEPT") < 1 && credits >= 1500) want = "GADEPT";
            else if (h("GAREFN") < 4 && credits >= 2000) want = "GAREFN";
            else if (h("GAPOWR") < 3 && credits >= 1500) want = "GAPOWR";
            else if (h("GAREFN") < 5 && credits >= 2000) want = "GAREFN";
            else if (h("GAPOWR") < 4 && credits >= 1500) want = "GAPOWR";
            else want.clear();
            if (!want.empty() && want != "GAPOWR") want = needPower(want);
        } else if (m == Mode::Navalwar) {
            if (h("GAPOWR") < 1) want = "GAPOWR";
            else if (h("GAREFN") < 1) want = "GAREFN";
            else if (!st.coastalYardBuilt) {
                int md = minCoastalCheb(buildings);
                if (h("GAPILE") < 1) want = "GAPILE";
                else if (st.coastalWaterFound && md <= 11) want = "GAYARD";
                else if (h("GAPOWR") < 2) want = "GAPOWR";
                else if (st.coastalWaterFound) want = "GAYARD";
                else want.clear();
            } else {
                if (h("GAYARD") < 1 && st.coastalWaterFound) want = "GAYARD";
                else if (h("GAPILE") < 1) want = "GAPILE";
                else if (h("GAAIRC") < 1) want = "GAAIRC";
                else if (h("GAREFN") < 2) want = "GAREFN";
                else if (h("GAPOWR") < 2) want = "GAPOWR";
                else if (h("GAWEAP") < 1) want = "GAWEAP";
                else if (h("GAREFN") < 3 && st.frame > 45 * 190 && credits >= 2400) want = "GAREFN";
                else if (h("GAPOWR") < 3 && h("GAREFN") >= 3 && credits >= 1800) want = "GAPOWR";
                else if (h("GAREFN") < 4 && st.frame > 45 * 280 && credits >= 2400) want = "GAREFN";
                else want.clear();
            }
            if (!want.empty() && want != "GAPOWR") want = needPower(want);
        } else if (m == Mode::Megawealth) {
            if (h("GAPOWR") < 1) want = "GAPOWR";
            else if (h("GAPILE") < 1) want = "GAPILE";
            else if (!st.coastalYardBuilt) {
                int md = minCoastalCheb(buildings);
                if (st.coastalWaterFound && md <= 11) want = "GAYARD";
                else if (h("GAPOWR") < 2) want = "GAPOWR";
                else if (st.coastalWaterFound) want = "GAYARD";
                else want.clear();
            } else if (h("GAYARD") < 1 && st.coastalWaterFound) {
                want = "GAYARD";
            } else if (!st.megaDropDone) {
                want.clear();
            } else if (h("GAWEAP") < 1) want = "GAWEAP";
            else if (h("GAAIRC") < 1) want = "GAAIRC";
            else {
                if (out < drain) want = "GAPOWR";
                else if (st.frame > 45 * 170 && h("GADEPT") < 1 && credits >= 1200) want = "GADEPT";
                else if (st.frame > 45 * 180 && h("GATECH") < 1 && credits >= 2500) want = "GATECH";
                else if (h("GAPOWR") < 2 && credits >= 1200 && st.frame > 45 * 150) want = "GAPOWR";
                else want.clear();
            }
            if (!want.empty() && want != "GAPOWR") want = needPower(want);
        }
        return want;
    }

    std::string desiredDefense(const Value& view, const std::vector<Value>& buildings,
                               const std::vector<Value>& prod) const {
        auto h = [&](std::string_view t) { return buildingCount(buildings, prod, t); };
        long long credits = view["economy"]["credits"].integer(0);
        if (h("GAPILE") < 1) return {};
        if (st.mode == Mode::Megawealth) {
            if (h("GAPILL") < 1 && credits >= 450 && st.frame > 45 * 35) return "GAPILL";
            if (h("NASAM") < 2 && (curEnemyAir || st.frame > 45 * 210) && credits >= 900) return "NASAM";
            return {};
        }
        if (st.mode == Mode::Navalwar) {
            if (h("GAPILL") < 1 && credits >= 450 && st.frame > 45 * 50) return "GAPILL";
            if (h("NASAM") < 2 && (curEnemyAir || st.frame > 45 * 190) && credits >= 1100) return "NASAM";
            return {};
        }
        if (!curEarlyDone) {
            if (h("GAPILL") < 1 && credits >= 450 && st.frame > 45 * 40) return "GAPILL";
            return {};
        }
        if (h("GAPILL") < 1 && credits >= 450) return "GAPILL";
        if (st.frame > 45 * 110 && h("GAPILL") < 2 && credits >= 600) return "GAPILL";
        if (h("NASAM") < 1 && (curEnemyAir || (st.frame > 45 * 240 && credits >= 1300))) return "NASAM";
        return {};
    }

    // ------------------------------------------------------------------
    // unit production planning
    // ------------------------------------------------------------------
    std::string desiredInfantry(const Value& view, const std::vector<UnitInfo>& units,
                                const std::vector<Value>& prod) const {
        int engineers = 0;
        int totalCombat = 0;
        int ggi = 0, mtnk = 0;
        for (const auto& u : units) {
            if (isEngineerType(u.type)) ++engineers;
            else if (u.combat) ++totalCombat;
            if (u.type == "GGI") ++ggi;
            else if (u.type == "MTNK") ++mtnk;
        }
        for (const auto& p : prod) {
            std::string_view pt = p["type"].string();
            if (pt == "ENGINEER") ++engineers;
            else if (p["category"].string() == "infantry" || p["category"].string() == "vehicle" ||
                     p["category"].string() == "aircraft" || p["category"].string() == "naval")
                ++totalCombat;
            if (pt == "GGI") ++ggi;
            else if (pt == "MTNK") ++mtnk;
        }
        int unownedWells = 0;
        for (const auto& w : st.knownWells) {
            long long k = cellKey(w);
            if (!st.ownWells.count(k) && !st.blockedWells.count(k)) ++unownedWells;
        }
        if (st.mode == Mode::Megawealth) {
            int onboard = 0;
            for (const auto& u : units) if (u.type == "LCRF" || u.type == "SAPC")
                onboard += (u.occupants >= 0 ? u.occupants : static_cast<int>(u.passengers.size()));
            int prodEng = 0;
            for (const auto& p : prod) if (p["type"].string() == "ENGINEER") ++prodEng;
            if (!st.coastalYardBuilt) {
                if (ggi == 0) return "GGI";
                return {};
            }
            if (!curEarlyDone) return {};
            if (!st.megaDropDone && unownedWells > 0 && engineers + onboard + prodEng < 5)
                return "ENGINEER";
            if (!curEarlyDone && !curBaseThreat && (ggi + mtnk) >= 4) return {};
            if (mtnk > 0 && ggi >= 2 * mtnk + 2) return {};
            if (mtnk == 0 && ggi >= 12) return {};
            return "GGI";
        }
        if (st.mode == Mode::Navalwar) {
            int nearWells = 0;
            for (const auto& w : st.knownWells) {
                long long k = cellKey(w);
                if (st.ownWells.count(k) || st.blockedWells.count(k) || st.megaDropWells.count(k)) continue;
                if (st.baseKnown && dist(w, st.base) <= 28.0) ++nearWells;
            }
            if (!st.coastalYardBuilt && ggi == 0) return "GGI";  // coastal scout
            if (engineers < 2 && nearWells > 0 && st.frame < 45 * 200) return "ENGINEER";
            if (!curEarlyDone) {
                if (ggi < (curBaseThreat ? 8 : 2)) return "GGI";
                return {};
            }
            if (!curBaseThreat && ggi >= 24) return {};
            return "GGI";
        }
        if (st.mode == Mode::Meatgrind || st.mode == Mode::Unknown) {
            if (!curEarlyDone && !curBaseThreat && totalCombat >= 4) return {};
            return "GGI";
        }
        if (!curEarlyDone) {
            int cap = curBaseThreat ? 8 : 3;
            if (ggi < cap) return "GGI";
            return {};
        }
        int fv = 0;
        for (const auto& u : units) if (u.type == "FV") ++fv;
        for (const auto& p : prod) if (p["type"].string() == "FV") ++fv;
        if ((mtnk + fv) > 0 && ggi >= 2 * (mtnk + fv) + 2) return {};
        return "GGI";
    }

    std::string desiredVehicle(const Value& view, const std::vector<UnitInfo>& units,
                               const std::vector<Value>& prod) const {
        if (st.mode == Mode::Navalwar) {
            if (!curEarlyDone) return {};
            int fv = 0;
            for (const auto& u : units) if (u.type == "FV") ++fv;
            for (const auto& p : prod) if (p["type"].string() == "FV") ++fv;
            if (fv < 6) return "FV";
            return {};
        }
        if (st.mode == Mode::Megawealth) {
            return "MTNK";
        }
        if (st.mode == Mode::Meatgrind || st.mode == Mode::Unknown) {
            int mtnk = 0;
            for (const auto& u : units) if (u.type == "MTNK") ++mtnk;
            for (const auto& p : prod) if (p["type"].string() == "MTNK") ++mtnk;
            if (!curEarlyDone && !curBaseThreat && mtnk >= 1) return {};
            return "MTNK";
        }
        int refs = 0;
        for (const auto& b : view["buildings"].array())
            if (b["type"].string() == "GAREFN") ++refs;
        for (const auto& p : prod)
            if (p["type"].string() == "GAREFN") ++refs;
        int cmins = 0, mtnk = 0, fv = 0, sref = 0;
        for (const auto& u : units) {
            if (u.type == "CMIN") ++cmins;
            else if (u.type == "MTNK") ++mtnk;
            else if (u.type == "FV") ++fv;
            else if (u.type == "SREF") ++sref;
        }
        for (const auto& p : prod) {
            std::string_view pt = p["type"].string();
            if (pt == "CMIN") ++cmins;
            else if (pt == "MTNK") ++mtnk;
            else if (pt == "FV") ++fv;
            else if (pt == "SREF") ++sref;
        }
        if (!curEarlyDone) {
            if (fv == 0 && mtnk == 0) return "FV";
            return {};
        }
        bool haveTech = false;
        for (const auto& b : view["buildings"].array())
            if (b["type"].string() == "GATECH") { haveTech = true; break; }
        if (haveTech && sref < 2) return "SREF";
        if (haveTech && fv + mtnk < 4) {
            if (fv <= mtnk) return "FV";
            return "MTNK";
        }
        int target = std::min(5, refs + 2);
        if (cmins < target) return "CMIN";
        if (haveTech && sref < 4 && mtnk >= 2 && sref * 2 < mtnk) return "SREF";
        if (fv * 2 < mtnk + 1) return "FV";
        return "MTNK";
    }

    std::string desiredAircraft(const Value& view, const std::vector<UnitInfo>& units,
                                const std::vector<Value>& prod) const {
        int beags = 0, shads = 0;
        for (const auto& u : units) {
            if (u.type == "BEAG") ++beags;
            else if (u.type == "SHAD") ++shads;
        }
        for (const auto& p : prod) {
            if (p["type"].string() == "BEAG") ++beags;
            else if (p["type"].string() == "SHAD") ++shads;
        }
        if (st.mode == Mode::Megawealth) {
            if (!st.coastalYardBuilt) return {};
            if (beags < 1 && (st.frame > 45 * 110 &&
                              (!st.ownWells.empty() || view["economy"]["credits"].integer(0) >= 1200)))
                return "BEAG";
            if (beags < 2 && st.frame > 45 * 200) return "BEAG";
            return {};
        }
        if (!curEarlyDone && !curBaseThreat) return {};
        if (st.mode == Mode::Navalwar) {
            if (!curEarlyDone && !curBaseThreat) return {};
            int lcrf = 0;
            for (const auto& u : units) if (u.type == "LCRF") ++lcrf;
            for (const auto& p : prod) if (p["type"].string() == "LCRF") ++lcrf;
            if (lcrf < 1) return {};
            if (beags < 2) return "BEAG";
            return {};
        }
        if (st.mode == Mode::Battle) {
            if (buildingCount(view["buildings"].array(), prod, "GATECH") < 1) return {};
            int srefs = 0;
            for (const auto& u : units) if (u.type == "SREF") ++srefs;
            for (const auto& p : prod) if (p["type"].string() == "SREF") ++srefs;
            if (srefs < 2) return {};
            if (st.frame < 45 * 90 && !curBaseThreat) return {};
        } else {
            if (st.frame < 45 * 215 && !curBaseThreat) return {};
        }
        if (beags < 2) return "BEAG";
        return {};
    }

    std::string desiredNaval(const Value& view, const std::vector<UnitInfo>& units,
                             const std::vector<Value>& prod) const {
        if (st.mode == Mode::Megawealth) {
            if (!st.coastalYardBuilt) return {};
            int lcrf = 0;
            for (const auto& u : units) if (u.type == "LCRF") ++lcrf;
            for (const auto& p : prod) if (p["type"].string() == "LCRF") ++lcrf;
            if (lcrf < 1) return "LCRF";
            int dests = 0;
            for (const auto& u : units) if (u.type == "DEST") ++dests;
            for (const auto& p : prod) if (p["type"].string() == "DEST") ++dests;
            if (dests < 2) return "DEST";
            return {};
        }
        if (st.mode != Mode::Navalwar) return {};
        int dests = 0, carriers = 0, aegis = 0, lcrf = 0;
        for (const auto& u : units) {
            if (u.type == "DEST") ++dests;
            else if (u.type == "CARRIER") ++carriers;
            else if (u.type == "AEGIS") ++aegis;
            else if (u.type == "LCRF") ++lcrf;
        }
        for (const auto& p : prod) {
            if (p["type"].string() == "DEST") ++dests;
            else if (p["type"].string() == "CARRIER") ++carriers;
            else if (p["type"].string() == "AEGIS") ++aegis;
            else if (p["type"].string() == "LCRF") ++lcrf;
        }
        (void)carriers; (void)aegis;
        if (!curEarlyDone && !curBaseThreat && dests >= 2) return {};
        if (dests < 2) return "DEST";
        if (lcrf < 1) return "LCRF";
        return {};
    }

    // ------------------------------------------------------------------
    // decide
    // ------------------------------------------------------------------
    std::vector<std::string> decide(const Value& view) {
        parseMatchInfo();
        const int tick = static_cast<int>(view["tick"].integer(0));
        st.tick = tick;
        st.frame = static_cast<int>(view["frame"].integer(0));
        const int frame = st.frame;
        const int seconds = frame / 45;

        const std::vector<UnitInfo> units = parseUnits(view["units"]);
        const std::vector<EnemyInfo> enemies = parseEnemies(view["enemies"]);
        const std::vector<Value>& buildings = view["buildings"].array();
        const std::vector<Value>& prod = view["production"].array();
        const std::vector<Value>& actions = view["actions"].array();
        const Value& eco = view["economy"];

        updateMemory(view, units, enemies, buildings);
        updateCoastalWater(view);

        if ((st.mode == Mode::Navalwar || st.mode == Mode::Megawealth) && st.baseKnown &&
            st.navalStartIdx < 0 && st.mapDef && st.frame < 45 * 40) {
            st.navalStartIdx = navalStartIndex();
        }
        // derived phase/threat flags
        {
            auto hb = [&](std::string_view t) {
                int n = 0;
                for (const auto& b : buildings) if (b["type"].string() == t) ++n;
                return n;
            };
            if (st.mode == Mode::Battle)
                curEarlyDone = hb("GATECH") >= 1;
            else if (st.mode == Mode::Meatgrind || st.mode == Mode::Unknown)
                curEarlyDone = hb("GAREFN") >= 2 && hb("GAPOWR") >= 2 && hb("GAAIRC") >= 1 &&
                               hb("GAWEAP") >= 1 && hb("GAPILE") >= 1;
            else if (st.mode == Mode::Navalwar)
                curEarlyDone = hb("GAYARD") >= 1 && hb("GAREFN") >= 2 && hb("GAPOWR") >= 2 &&
                               hb("GAAIRC") >= 1 && hb("GAPILE") >= 1;
            else if (st.mode == Mode::Megawealth)
                curEarlyDone = hb("GAYARD") >= 1 && hb("GAPILE") >= 1;
            curBaseThreat = false;
            for (const auto& e : enemies) {
                if (isEngineerType(e.type) || isHarvester(e.type)) {
                    if (!enemyNearBase(e, buildings)) continue;
                    curBaseThreat = true;
                    break;
                }
                if (enemyNearBase(e, buildings)) { curBaseThreat = true; break; }
            }
            curEnemyAir = false;
            for (const auto& e : enemies) {
                if (e.category == "aircraft" || isAircraftType(e.type) || e.type == "CARRIER" ||
                    e.type == "HORNET") { curEnemyAir = true; break; }
            }
        }

        OrderBook book;
        book.cap = view["maxOrdersPerStep"].integer(128);
        if (book.cap < 1) book.cap = 1;

        // 1. deploy MCV (skip while relocating naval base: relocation logic handles deployment)
        for (const Value& a : actions) {
            if (a["kind"].string() == "deploy") {
                std::string_view t = a["type"].string();
                if (isMCV(t) && !(st.mode == Mode::Navalwar && st.navalRelocating))
                    book.addCandidate(a, true, false);
            }
        }

        // 2. place ready buildings
        {
            std::map<std::string, std::pair<double, const Value*>> best;
            for (const Value& a : actions) {
                if (a["kind"].string() != "place") continue;
                std::string cat(a["category"].string());
                std::string type(a["type"].string());
                Pos p{static_cast<int>(a["x"].integer()), static_cast<int>(a["y"].integer())};
                double sc = placeScore(type, p, view);
                auto it = best.find(cat);
                if (it == best.end() || sc < it->second.first) best[cat] = {sc, &a};
            }
            for (const auto& kv : best) {
                if (kv.second.second) book.addCandidate(*kv.second.second, false, true);
            }
        }

        // cancel a GAYARD that cannot be placed (coastal modes) so production continues
        if ((st.mode == Mode::Navalwar || st.mode == Mode::Megawealth) && !st.navalSkipYard) {
            bool yardReady = false;
            for (const Value& p : prod) {
                if (p["category"].string() == "building" && p["type"].string() == "GAYARD" &&
                    p["state"].string() == "ready") yardReady = true;
            }
            if (yardReady) {
                bool anyPlace = false;
                for (const Value& a : actions) if (a["kind"].string() == "place") anyPlace = true;
                if (!anyPlace) {
                    if (st.navalYardReadyTick < 0) st.navalYardReadyTick = st.tick;
                    if (st.tick - st.navalYardReadyTick >= 6) {
                        for (const Value& a : actions) {
                            if (a["kind"].string() == "cancel" && a["type"].string() == "GAYARD") {
                                book.addCandidate(a, false, true);
                                st.navalSkipYard = true;
                                st.coastalYardBuilt = true;
                                st.navalStage = 4;
                                st.navalYardReadyTick = -1;
                                break;
                            }
                        }
                    }
                } else st.navalYardReadyTick = -1;
            }
        }

        // helper to check production lane active
        auto laneBusy = [&](std::string_view lane) {
            for (const auto& p : prod)
                if (p["category"].string() == lane) return true;
            return false;
        };
        auto findProduce = [&](std::string_view lane, std::string_view type) -> const Value* {
            for (const Value& a : actions) {
                if (a["kind"].string() == "produce" && a["category"].string() == lane &&
                    a["type"].string() == type)
                    return &a;
            }
            return nullptr;
        };

        // budget priority: keep critical buildings/tech funded by holding lower lanes
        bool haveGATECH = false;
        for (const auto& b : buildings)
            if (b["type"].string() == "GATECH") { haveGATECH = true; break; }
        bool allowInf = false, allowVeh = false, allowAir = false, allowNav = false;
        if (curEarlyDone) {
            if (st.mode == Mode::Battle) {
                allowInf = allowVeh = allowAir = allowNav = haveGATECH;
            } else if (st.mode == Mode::Navalwar) {
                int dests = 0, lcrf = 0;
                for (const auto& u : units) {
                    if (u.type == "DEST") ++dests;
                    else if (u.type == "LCRF") ++lcrf;
                }
                for (const auto& p : prod) {
                    if (p["type"].string() == "DEST") ++dests;
                    else if (p["type"].string() == "LCRF") ++lcrf;
                }
                bool haveGAWEAP = false;
                for (const auto& b : buildings) if (b["type"].string() == "GAWEAP") { haveGAWEAP = true; break; }
                allowNav = (dests < 2 || lcrf < 1);
                allowInf = allowVeh = allowAir = haveGAWEAP;
            } else if (st.mode == Mode::Megawealth) {
                if (!st.megaDropDone) {
                    allowInf = true;
                    allowNav = true;
                    allowVeh = false;
                    allowAir = false;
                } else {
                    allowInf = allowVeh = allowAir = allowNav = true;
                }
            } else {
                allowInf = allowVeh = allowAir = allowNav = true;
            }
        } else {
            if (st.mode == Mode::Navalwar || st.mode == Mode::Megawealth) {
                allowInf = true;  // desiredInfantry keeps only scout / 2 engineers
                if (st.coastalYardBuilt) {
                    allowVeh = true;
                    allowAir = true;
                    allowNav = true;
                }
            } else {
                allowInf = true;
                allowVeh = true;
                if (st.mode == Mode::Meatgrind) allowAir = true;
            }
        }
        if (curBaseThreat) allowInf = allowVeh = allowAir = allowNav = true;
        auto manageHold = [&](std::string_view lane, bool allowed) {
            bool has = false;
            for (const auto& p : prod) if (p["category"].string() == lane) { has = true; break; }
            if (!has) return;
            if (!allowed) {
                for (const Value& a : actions) {
                    if (a["kind"].string() == "hold" && a["category"].string() == lane) {
                        book.addCandidate(a, false, "hold");
                        return;
                    }
                }
            } else {
                for (const Value& a : actions) {
                    if (a["kind"].string() == "resume" && a["category"].string() == lane) {
                        book.addCandidate(a, false, "resume");
                        return;
                    }
                }
            }
        };
        manageHold("infantry", allowInf);
        manageHold("vehicle", allowVeh);
        manageHold("aircraft", allowAir);
        manageHold("naval", allowNav);

        // 3. building production
        if (!laneBusy("building")) {
            std::string want = desiredBuilding(view, buildings, prod);
            if (!want.empty()) {
                const Value* act = findProduce("building", want);
                if (act) book.addCandidate(*act, false, "building");
            }
        }

        // 4. defense production (if separate lane)
        if (!laneBusy("defense")) {
            std::string want = desiredDefense(view, buildings, prod);
            if (!want.empty()) {
                const Value* act = findProduce("defense", want);
                if (act) book.addCandidate(*act, false, "defense");
            }
        }

        // 5. unit production lanes
        {
            std::string want = allowInf ? desiredInfantry(view, units, prod) : std::string();
            if (!want.empty() && !laneBusy("infantry")) {
                if (const Value* act = findProduce("infantry", want))
                    book.addCandidate(*act, false, "infantry");
            }
        }
        if (allowVeh && !laneBusy("vehicle")) {
            std::string want = desiredVehicle(view, units, prod);
            if (!want.empty()) {
                if (const Value* act = findProduce("vehicle", want))
                    book.addCandidate(*act, false, "vehicle");
            }
        }
        if (allowAir && !laneBusy("aircraft")) {
            std::string want = desiredAircraft(view, units, prod);
            if (!want.empty()) {
                if (const Value* act = findProduce("aircraft", want))
                    book.addCandidate(*act, false, "aircraft");
            }
        }
        if (allowNav && !laneBusy("naval")) {
            std::string want = desiredNaval(view, units, prod);
            if (!want.empty()) {
                if (const Value* act = findProduce("naval", want))
                    book.addCandidate(*act, false, "naval");
            }
        }

        // 6. engineer capture/movement
        handleEngineers(view, units, actions, book);

        // 6a. coastal scout to reveal deep water for shipyard placement
        handleCoastalScout(view, units, book);

        // 6a2. megawealth landing craft logistics
        handleMegaTransport(view, units, actions, book);

        // 6b. megawealth air-lift engineers to oil wells
        handleMegaShad(view, units, actions, book);

        // 7. combat
        handleCombat(view, units, enemies, buildings, actions, book, seconds);

        return book.orders;
    }

    // ------------------------------------------------------------------
    // stepwise movement over explored terrain (for MCV / engineers)
    // ------------------------------------------------------------------
    std::optional<Pos> frontierStepGeneric(const std::unordered_map<long long, int>& explored,
                                           const std::unordered_map<long long, bool>& blocked,
                                           Pos from, Pos to, int maxSteps, int radius) {
        auto passableCell = [&](int x, int y) -> bool {
            long long k = cellKey(x, y);
            auto it = explored.find(k);
            if (it == explored.end()) return false;
            int kind = it->second;
            if (kind == 2 || kind == 6 || kind == 3) return false;
            if (blocked.count(k)) return false;
            return true;
        };
        std::unordered_map<long long, long long> parent;
        std::vector<long long> queue;
        long long start = cellKey(from);
        parent[start] = -1;
        queue.push_back(start);
        long long bestKey = start;
        double bestDist = dist(from, to);
        bool haveBest = false;
        for (size_t qi = 0; qi < queue.size() && queue.size() < 12000; ++qi) {
            long long cur = queue[qi];
            int cx = static_cast<int>(static_cast<uint32_t>(cur >> 16));
            int cy = static_cast<int>(static_cast<uint32_t>(cur & 0xffff));
            double d = dist(Pos{cx, cy}, to);
            if (d < bestDist - 0.05) { bestDist = d; bestKey = cur; haveBest = true; }
            static const int DX[4] = {1, -1, 0, 0};
            static const int DY[4] = {0, 0, 1, -1};
            for (int k = 0; k < 4; ++k) {
                int nx = cx + DX[k], ny = cy + DY[k];
                long long nk = cellKey(nx, ny);
                if (parent.count(nk)) continue;
                if (!passableCell(nx, ny)) continue;
                parent[nk] = cur;
                queue.push_back(nk);
            }
        }
        if (!haveBest) return std::nullopt;
        std::vector<long long> path;
        for (long long k = bestKey; k != -1; k = parent[k]) path.push_back(k);
        std::reverse(path.begin(), path.end());
        int steps = std::min<int>(static_cast<int>(path.size()) - 1, maxSteps);
        if (steps < 1) return std::nullopt;
        // stay within visible radius
        int chosen = 1;
        for (int si = 1; si <= steps; ++si) {
            Pos q{static_cast<int>(static_cast<uint32_t>(path[si] >> 16)),
                  static_cast<int>(static_cast<uint32_t>(path[si] & 0xffff))};
            if (dist(q, from) <= radius) chosen = si;
            else break;
        }
        long long wk = path[chosen];
        return Pos{static_cast<int>(static_cast<uint32_t>(wk >> 16)),
                   static_cast<int>(static_cast<uint32_t>(wk & 0xffff))};
    }

    Pos navalShoreForStart(int startIdx) const {
        static const Pos targets[4] = {{37, 99}, {106, 76}, {118, 92}, {105, 122}};
        if (startIdx >= 0 && startIdx < 4) return targets[startIdx];
        return {0, 0};
    }

    void handleNavalRelocate(const Value& view, const std::vector<UnitInfo>& units,
                             const std::vector<Value>& buildings, const std::vector<Value>& actions,
                             OrderBook& book) {
        if (st.mode != Mode::Navalwar) return;
        auto hb = [&](std::string_view t) {
            int n = 0;
            for (const auto& b : buildings) if (b["type"].string() == t) ++n;
            return n;
        };
        auto underConstruction = [&](std::string_view t) {
            for (const auto& b : buildings)
                if (b["type"].string() == t && b["underConstruction"].boolean(false)) return true;
            return false;
        };
        auto laneBusy = [&](std::string_view lane) {
            for (const auto& p : view["production"].array())
                if (p["category"].string() == lane) return true;
            return false;
        };
        if (!st.baseKnown) return;
        if (hb("GAYARD") > 0 && st.navalStage < 5) { st.navalStage = 5; st.navalRelocateDone = true; }

        if (st.navalStage == 0) {
            if (hb("GAPOWR") >= 1 && hb("GAREFN") >= 1 && !laneBusy("building") &&
                !underConstruction("GACNST"))
                st.navalStage = 1;
            return;
        }
        if (st.navalStage == 2) {
            if (hb("GAPILE") >= 1 && !underConstruction("GAPILE") && !laneBusy("building"))
                st.navalStage = 3;
            return;
        }
        if (st.navalStage != 1 && st.navalStage != 3) return;

        bool mcv = false;
        const UnitInfo* mcvUnit = nullptr;
        for (const auto& u : units) if (u.mcv) { mcv = true; mcvUnit = &u; break; }
        if (mcv) st.navalSawMcu = true;

        if (!st.navalRelocating) {
            if (st.navalStage == 3) {
                if (hb("GAPILE") < 1 || underConstruction("GAPILE")) return;
                if (laneBusy("building")) return;
            }
            double wx, wy;
            navalWaterDir(wx, wy);
            Pos bestPos = st.base;
            double bestProj = -1e18;
            for (const auto& b : buildings) {
                std::string_view bt = b["type"].string();
                bool shoreB = (bt == "GAPOWR" || bt == "GAREFN" || bt == "GAPILE");
                if (!shoreB) continue;
                Pos bp{static_cast<int>(b["x"].integer()), static_cast<int>(b["y"].integer())};
                double proj = (bp.x - st.base.x) * wx + (bp.y - st.base.y) * wy;
                if (proj > bestProj) { bestProj = proj; bestPos = bp; }
            }
            // hardcoded preferred yard anchor for this hop, then nearby fallbacks
            NavalChain ch = navalChain();
            Pos pref = (st.navalStage == 1) ? ch.a1 : ch.a2;
            st.navalAnchorList.clear();
            st.navalAnchorList.push_back(pref);
            struct Cand { Pos anchor; double d; };
            std::vector<Cand> cands;
            for (int dy = -3; dy <= 3; ++dy) {
                for (int dx = -3; dx <= 3; ++dx) {
                    if (dx == 0 && dy == 0) continue;
                    Pos a{bestPos.x + dx, bestPos.y + dy};
                    if (a == pref) continue;
                    double dd = dist(a, pref) + 0.2 * dist(a, bestPos);
                    cands.push_back({a, dd});
                }
            }
            std::sort(cands.begin(), cands.end(), [](const Cand& a, const Cand& b) { return a.d < b.d; });
            for (const auto& c : cands) st.navalAnchorList.push_back(c.anchor);
            st.navalBasePos = bestPos;
            st.navalShoreTargetSet = true;
            st.navalTryIdx = 0;
            st.navalTryTick = st.tick;
            st.navalRelocating = true;
            st.navalSawMcu = false;
            st.navalFallback = false;
            st.navalRelocStartTick = st.tick;
            if (hb("GACNST") > 0) {
                for (const Value& a : actions) {
                    if (a["kind"].string() == "undeploy" && a["type"].string() == "GACNST") {
                        book.addCandidate(a, true, false);
                        return;
                    }
                }
            }
            return;
        }

        // relocation in progress
        if (st.navalSawMcu && hb("GACNST") > 0 && !mcv) {
            st.navalRelocating = false;
            st.navalShoreTargetSet = false;
            st.navalTryIdx = 0;
            st.navalStage = (st.navalStage == 1) ? 2 : 4;
            return;
        }
        if (!mcv || !mcvUnit) return;

        if (!st.navalFallback && st.navalRelocStartTick > 0 &&
            st.tick - st.navalRelocStartTick > 18 * 45) {
            st.navalFallback = true;
            st.navalSkipYard = true;
        }
        Pos goal{st.myStart.x, st.myStart.y};
        if (!st.navalFallback) {
            if (st.navalAnchorList.empty()) {
                st.navalTryIdx = 0;
                return;
            }
            int ti = st.navalTryIdx % static_cast<int>(st.navalAnchorList.size());
            Pos anchor = st.navalAnchorList[ti];
            goal = Pos{anchor.x + 1, anchor.y + 1};
        }
        if (dist(mcvUnit->p, goal) <= 2.0) {
            if (mcvUnit->moving) return;  // wait until the MCV has stopped
            for (const Value& a : actions) {
                if (a["kind"].string() == "deploy" && a["type"].string() == "AMCV") {
                    book.addCandidate(a, true, false);
                    return;
                }
            }
            if (!st.navalFallback && dist(mcvUnit->p, goal) <= 1.6) {
                if (st.tick - st.navalTryTick >= 14) {
                    st.navalTryIdx = (st.navalTryIdx + 1) % static_cast<int>(st.navalAnchorList.size());
                    st.navalTryTick = st.tick;
                }
                return;
            }
        }
        std::unordered_map<long long, int> explored;
        for (const auto& row : view["exploredTerrain"].array()) {
            int ry = static_cast<int>(row["y"].integer(-1));
            int rx = static_cast<int>(row["x"].integer(512));
            if (ry < 0 || rx < 0) continue;
            std::string_view cells = row["cells"].string();
            for (size_t i = 0; i < cells.size(); ++i) {
                auto ec = ra_arena::decode_explored_cell(cells[i]);
                if (ec.kind >= 0) explored[cellKey(rx + static_cast<int>(i), ry)] = ec.kind;
            }
        }
        std::unordered_map<long long, bool> blocked;
        for (const auto& tile : view["terrain"].array()) {
            int x = static_cast<int>(tile["x"].integer(-1));
            int y = static_cast<int>(tile["y"].integer(-1));
            if (x < 0 || y < 0) continue;
            bool bad = tile["obstructed"].boolean(false);
            if (tile["passable"].kind() == Value::Kind::Int) {
                long long pm = tile["passable"].integer(-1);
                if (pm >= 0 && (pm & 1) == 0) bad = true;
            }
            if (tile["zones"].kind() == Value::Kind::Array &&
                !tile["zones"].array().empty() && tile["zones"][0].kind() == Value::Kind::Int) {
                if (tile["zones"][0].integer(1) <= 0) bad = true;
            }
            if (bad) blocked[cellKey(x, y)] = true;
        }
        auto wp = frontierStepGeneric(explored, blocked, mcvUnit->p, goal, 3, 3.5);
        if (wp) {
            int last = st.lastOrderTick.count(mcvUnit->id) ? st.lastOrderTick[mcvUnit->id] : -1000;
            bool correctDest = mcvUnit->hasDest && dist(mcvUnit->dest, *wp) <= 1.5;
            if (!correctDest && st.tick - last >= (mcvUnit->moving ? 5 : 2)) {
                std::string req = ra_arena::request::move(st.tick, mcvUnit->id, wp->x, wp->y);
                if (book.add(req, mcvUnit->id, {})) {
                    st.lastOrderTick[mcvUnit->id] = st.tick;
                    st.navalTryTick = st.tick;
                }
            }
        } else if (!st.navalFallback && st.tick - st.navalTryTick >= 26) {
            st.navalTryIdx = (st.navalTryIdx + 1) % static_cast<int>(st.navalAnchorList.size());
            st.navalTryTick = st.tick;
        }
    }

    // ------------------------------------------------------------------
    // engineers
    // ------------------------------------------------------------------
    void handleEngineers(const Value& view, const std::vector<UnitInfo>& units,
                         const std::vector<Value>& actions, OrderBook& book) {
        std::vector<const UnitInfo*> engineers;
        for (const auto& u : units) if (u.engineer) engineers.push_back(&u);
        if (engineers.empty()) return;

        // alias -> kind for neutral buildings (oil wells)
        std::unordered_map<std::string, std::string> neutralType;
        std::unordered_map<std::string, Pos> neutralPos;
        for (const auto& n : view["neutralBuildings"].array()) {
            std::string id(n["id"].string());
            neutralType[id] = std::string(n["type"].string());
            neutralPos[id] = Pos{static_cast<int>(n["x"].integer()), static_cast<int>(n["y"].integer())};
        }

        // explored terrain (kind per cell) and currently visible foot-passability
        std::unordered_map<long long, int> explored;
        for (const auto& row : view["exploredTerrain"].array()) {
            int ry = static_cast<int>(row["y"].integer(-1));
            int rx = static_cast<int>(row["x"].integer(512));
            if (ry < 0 || rx < 0) continue;
            std::string_view cells = row["cells"].string();
            for (size_t i = 0; i < cells.size(); ++i) {
                auto ec = ra_arena::decode_explored_cell(cells[i]);
                if (ec.kind >= 0) explored[cellKey(rx + static_cast<int>(i), ry)] = ec.kind;
            }
        }
        std::unordered_map<long long, bool> blockedCell;
        for (const auto& tile : view["terrain"].array()) {
            int x = static_cast<int>(tile["x"].integer(-1));
            int y = static_cast<int>(tile["y"].integer(-1));
            if (x < 0 || y < 0) continue;
            bool bad = tile["obstructed"].boolean(false);
            if (tile["passable"].kind() == Value::Kind::Int) {
                long long pm = tile["passable"].integer(-1);
                if (pm >= 0 && (pm & 1) == 0) bad = true;
            }
            if (tile["zones"].kind() == Value::Kind::Array &&
                !tile["zones"].array().empty() && tile["zones"][0].kind() == Value::Kind::Int) {
                if (tile["zones"][0].integer(1) <= 0) bad = true;
            }
            if (bad) blockedCell[cellKey(x, y)] = true;
        }
        auto passableCell = [&](int x, int y) -> bool {
            long long k = cellKey(x, y);
            auto it = explored.find(k);
            if (it == explored.end()) return false;
            if (it->second == 2 || it->second == 6 || it->second == 3) return false;
            if (blockedCell.count(k)) return false;
            return true;
        };
        // BFS frontier step toward target; returns a waypoint near the frontier or nullopt
        auto frontierStep = [&](Pos from, Pos to, int& outDist) -> std::optional<Pos> {
            std::unordered_map<long long, long long> parent;
            std::vector<long long> queue;
            long long start = cellKey(from);
            parent[start] = -1;
            queue.push_back(start);
            long long bestKey = start;
            double bestDist = dist(from, to);
            bool haveBest = false;
            for (size_t qi = 0; qi < queue.size() && queue.size() < 12000; ++qi) {
                long long cur = queue[qi];
                int cx = static_cast<int>(static_cast<uint32_t>(cur >> 16));
                int cy = static_cast<int>(static_cast<uint32_t>(cur & 0xffff));
                double d = dist(Pos{cx, cy}, to);
                if (d < bestDist - 0.05) { bestDist = d; bestKey = cur; haveBest = true; }
                static const int DX[4] = {1, -1, 0, 0};
                static const int DY[4] = {0, 0, 1, -1};
                for (int k = 0; k < 4; ++k) {
                    int nx = cx + DX[k], ny = cy + DY[k];
                    long long nk = cellKey(nx, ny);
                    if (parent.count(nk)) continue;
                    if (!passableCell(nx, ny)) continue;
                    parent[nk] = cur;
                    queue.push_back(nk);
                }
            }
            if (!haveBest) return std::nullopt;
            // reconstruct path from start to bestKey
            std::vector<long long> path;
            for (long long k = bestKey; k != -1; k = parent[k]) path.push_back(k);
            std::reverse(path.begin(), path.end());
            int steps = std::min<int>(static_cast<int>(path.size()) - 1, 3);
            if (steps < 1) return std::nullopt;
            long long wk = path[steps];
            outDist = steps;
            return Pos{static_cast<int>(static_cast<uint32_t>(wk >> 16)),
                       static_cast<int>(static_cast<uint32_t>(wk & 0xffff))};
        };

        // available capture candidates per engineer
        for (const UnitInfo* e : engineers) {
            const Value* bestCapture = nullptr;
            int bestScore = -1;
            for (const Value& a : actions) {
                if (a["kind"].string() != "capture") continue;
                if (a["unit"].string() != e->id) continue;
                std::string target(a["target"].string());
                auto it = neutralType.find(target);
                int score = 0;
                if (it != neutralType.end()) {
                    auto pit = neutralPos.find(target);
                    if (pit == neutralPos.end() || dist(pit->second, e->p) > 3.2) continue;
                    if (it->second == "CAOILD") score = 100;
                    else score = 60;
                } else score = 20;  // enemy building capture
                if (score > bestScore) { bestScore = score; bestCapture = &a; }
            }
            if (bestCapture) {
                int last = st.lastOrderTick.count(e->id) ? st.lastOrderTick[e->id] : -1000;
                if (st.tick - last >= 4 || e->mission.empty() || e->mission == "Guard") {
                    if (book.addCandidate(*bestCapture, true, false)) st.lastOrderTick[e->id] = st.tick;
                }
                st.engTarget.erase(e->id);
                continue;
            }
        }

        // assign remaining engineers to nearest unowned well
        std::unordered_set<long long> assigned;
        // sort engineers by id for determinism
        std::vector<const UnitInfo*> sorted = engineers;
        std::sort(sorted.begin(), sorted.end(), [](auto a, auto b) { return a->id < b->id; });
        for (const UnitInfo* e : sorted) {
            if (book.actors.count(e->id)) continue;
            if (st.mode == Mode::Megawealth && st.baseKnown && dist(e->p, st.base) < 15.0) {
                st.engTarget.erase(e->id);
                st.engStuckTicks[e->id] = 0;
                st.engLastPos[e->id] = e->p;
                continue;
            }
            // check if target assigned and still valid
            Pos target{0, 0};
            bool haveTarget = false;
            auto itT = st.engTarget.find(e->id);
            if (itT != st.engTarget.end()) {
                long long k = cellKey(itT->second);
                if (!st.ownWells.count(k) && !st.blockedWells.count(k) && !assigned.count(k)) {
                    target = itT->second;
                    haveTarget = true;
                }
            }
            if (!haveTarget) {
                double bd = 1e18;
                for (const auto& w : st.knownWells) {
                    long long k = cellKey(w);
                    if (st.ownWells.count(k) || st.blockedWells.count(k) || assigned.count(k)) continue;
                    if (st.mode == Mode::Navalwar && st.baseKnown && dist(w, st.base) > 28.0) continue;
                    double d = dist2(e->p, w);
                    if (d < bd) { bd = d; target = w; haveTarget = true; }
                }
                if (haveTarget) st.engTarget[e->id] = target;
            }
            if (!haveTarget) continue;
            assigned.insert(cellKey(target));
            // stuck detection
            auto itPos = st.engLastPos.find(e->id);
            if (itPos != st.engLastPos.end() && itPos->second == e->p) {
                st.engStuckTicks[e->id] += 16;
            } else {
                st.engLastPos[e->id] = e->p;
                st.engStuckTicks[e->id] = 0;
            }
            if (st.engStuckTicks[e->id] > 900 && dist(e->p, target) > 4.0) {
                st.blockedWells.insert(cellKey(target));
                st.engTarget.erase(e->id);
                continue;
            }
            if (st.mode == Mode::Megawealth && st.baseKnown && dist(e->p, st.base) < 15.0) {
                st.engTarget.erase(e->id);
                continue;
            }
            // capture range small wait
            if (dist(e->p, target) <= 1.8) {
                // close to well, wait for capture candidate (retry occasionally)
                if (st.engStuckTicks[e->id] > 240) {
                    st.blockedWells.insert(cellKey(target));
                    st.engTarget.erase(e->id);
                    st.engTryIdx[e->id] = 0;
                }
                continue;
            }
            // step along explored terrain toward the well (frontier exploration)
            int stepLen = 0;
            auto wp = frontierStep(e->p, target, stepLen);
            if (!wp) {
                if (st.engStuckTicks[e->id] > 220) {
                    st.blockedWells.insert(cellKey(target));
                    st.engTarget.erase(e->id);
                    st.engTryIdx[e->id] = 0;
                }
                continue;
            }
            if (e->hasDest && dist(e->dest, *wp) <= 1.5) continue;
            int last = st.lastOrderTick.count(e->id) ? st.lastOrderTick[e->id] : -1000;
            int gap = e->moving ? 6 : 3;
            if (st.tick - last < gap) continue;
            int t = st.tick;
            std::string req;
            if (e->hasCap("move")) req = ra_arena::request::move(t, e->id, wp->x, wp->y);
            else if (e->hasCap("march")) req = ra_arena::request::march(t, e->id, wp->x, wp->y);
            else continue;
            if (book.add(req, e->id, {})) {
                st.lastOrderTick[e->id] = t;
                st.lastOrderDest[e->id] = *wp;
            }
        }
    }

    // ------------------------------------------------------------------
    // megawealth: SHAD transport picks up engineers and drops them at wells
    // ------------------------------------------------------------------
    void handleMegaShad(const Value& view, const std::vector<UnitInfo>& units,
                        const std::vector<Value>& actions, OrderBook& book) {
        if (st.mode != Mode::Megawealth) return;
        const UnitInfo* shad = nullptr;
        for (const auto& u : units) if (u.type == "SHAD") { shad = &u; break; }
        if (!shad) return;
        int onboard = std::max(0, shad->occupants);

        auto airStep = [&](Pos target) -> bool {
            double d = dist(shad->p, target);
            if (d <= 0.5) return false;
            double f = std::min(1.0, 5.0 / d);
            Pos w{static_cast<int>(std::lround(shad->p.x + (target.x - shad->p.x) * f)),
                  static_cast<int>(std::lround(shad->p.y + (target.y - shad->p.y) * f))};
            if (w == shad->p) w = target;
            if (shad->hasDest && dist(shad->dest, w) <= 1.5 && shad->moving) return false;
            int last = st.lastOrderTick.count(shad->id) ? st.lastOrderTick[shad->id] : -1000;
            int gap = shad->moving ? 6 : 2;
            if (st.tick - last < gap) return false;
            std::string req = ra_arena::request::move(st.tick, shad->id, w.x, w.y);
            if (book.add(req, shad->id, {})) { st.lastOrderTick[shad->id] = st.tick; return true; }
            return false;
        };

        if (onboard == 0) {
            const UnitInfo* eng = nullptr;
            double bd = 1e18;
            for (const auto& u : units) {
                if (!u.engineer) continue;
                double d = dist2(u.p, shad->p);
                if (d < bd) { bd = d; eng = &u; }
            }
            if (!eng) { st.megaDropWellSet = false; return; }
            if (dist(shad->p, eng->p) > 7.0) {
                int last = st.lastOrderTick.count(shad->id) ? st.lastOrderTick[shad->id] : -1000;
                int gap = shad->moving ? 10 : 5;
                if (st.tick - last >= gap) {
                    std::string req = ra_arena::request::march(st.tick, shad->id, eng->p.x, eng->p.y);
                    if (book.add(req, shad->id, {})) st.lastOrderTick[shad->id] = st.tick;
                }
                return;
            }
            if (dist(shad->p, eng->p) > 1.9) {
                // pick a visible, passable, unoccupied cell adjacent to the engineer
                std::unordered_map<long long, bool> ok;
                for (const auto& tile : view["terrain"].array()) {
                    int x = static_cast<int>(tile["x"].integer(-1));
                    int y = static_cast<int>(tile["y"].integer(-1));
                    if (x < 0 || y < 0) continue;
                    bool bad = tile["obstructed"].boolean(false);
                    if (tile["passable"].kind() == Value::Kind::Int) {
                        long long pm = tile["passable"].integer(-1);
                        if (pm >= 0 && (pm & 1) == 0) bad = true;
                    }
                    if (!bad) ok[cellKey(x, y)] = true;
                }
                std::unordered_set<long long> occupied;
                for (const auto& u : units) occupied.insert(cellKey(u.p));
                for (const auto& b : view["buildings"].array()) {
                    int bx = static_cast<int>(b["x"].integer()), by = static_cast<int>(b["y"].integer());
                    for (int ddx = -1; ddx <= 1; ++ddx)
                        for (int ddy = -1; ddy <= 1; ++ddy) occupied.insert(cellKey(bx + ddx, by + ddy));
                }
                static const int DX[8] = {1,-1,0,0,1,1,-1,-1};
                static const int DY[8] = {0,0,1,-1,1,-1,1,-1};
                bool found = false;
                Pos best{0, 0}; double bd = 1e18;
                for (int k = 0; k < 8; ++k) {
                    Pos c{eng->p.x + DX[k], eng->p.y + DY[k]};
                    if (!ok.count(cellKey(c))) continue;
                    if (occupied.count(cellKey(c))) continue;
                    double d = dist(c, shad->p);
                    if (d < bd) { bd = d; best = c; found = true; }
                }
                if (found) airStep(best);
                return;
            }
            for (const Value& a : actions) {
                if (a["kind"].string() == "board" && a["unit"].string() == eng->id &&
                    a["target"].string() == shad->id) {
                    book.addCandidate(a, true, false);
                    return;
                }
            }
            int last = st.lastOrderTick.count(eng->id) ? st.lastOrderTick[eng->id] : -1000;
            if (st.tick - last >= 4 && eng->hasCap("board")) {
                std::string req = ra_arena::request::board(st.tick, eng->id, shad->id);
                if (book.add(req, eng->id, {})) st.lastOrderTick[eng->id] = st.tick;
            }
            return;
        }

        if (!st.mapDef || st.mapDef->wells.empty()) return;
        if (!st.megaDropWellSet || st.ownWells.count(cellKey(st.megaDropWell)) ||
            st.megaDropWells.count(cellKey(st.megaDropWell))) {
            double bd = 1e18;
            bool found = false;
            for (const auto& w : st.mapDef->wells) {
                if (st.ownWells.count(cellKey(w))) continue;
                if (st.megaDropWells.count(cellKey(w))) continue;
                double d = dist2(w, shad->p);
                if (d < bd) { bd = d; st.megaDropWell = w; found = true; }
            }
            if (!found) return;
            st.megaDropWellSet = true;
            st.megaDropOff = 0;
            st.megaDropTick = st.tick;
        }
        Pos dropWell = st.megaDropWell;
        static const int OFF[8][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1},
                                      {1, 1}, {-1, 1}, {1, -1}, {-1, -1}};
        Pos drop{dropWell.x + OFF[st.megaDropOff % 8][0],
                 dropWell.y + OFF[st.megaDropOff % 8][1]};
        double d = dist(shad->p, drop);
        if (d > 2.3) {
            int last = st.lastOrderTick.count(shad->id) ? st.lastOrderTick[shad->id] : -1000;
            int gap = shad->moving ? 8 : 4;
            if (st.tick - last >= gap) {
                std::string req = ra_arena::request::march(st.tick, shad->id, drop.x, drop.y);
                if (book.add(req, shad->id, {})) st.lastOrderTick[shad->id] = st.tick;
            }
            return;
        }
        for (const Value& a : actions) {
            if (a["kind"].string() == "unload" && a["unit"].string() == shad->id) {
                if (book.addCandidate(a, true, false)) {
                    st.megaDropWells.insert(cellKey(dropWell));
                    st.megaDropWellSet = false;
                    st.megaDropOff = 0;
                    st.megaDropTick = st.tick;
                    return;
                }
            }
        }
        if (st.tick - st.megaDropTick >= 8) {
            st.megaDropTick = st.tick;
            ++st.megaDropOff;
        }
    }

    // ------------------------------------------------------------------
    // combat
    // ------------------------------------------------------------------
    bool enemyNearBase(const EnemyInfo& e, const std::vector<Value>& buildings) const {
        if (!st.baseKnown) return false;
        if (e.building) return false;
        bool soft = isEngineerType(e.type) || isHarvester(e.type);
        bool artillery = (e.type == "V3" || e.type == "SREF" || e.type == "SNIPE" ||
                          e.type == "DRED" || e.type == "CARRIER" || e.type == "APOC");
        double rBase = soft ? 6.0 : (artillery ? 20.0 : 17.0);
        double rBld = soft ? 4.0 : (artillery ? 16.0 : 11.0);
        if (dist(e.p, st.base) < rBase) return true;
        for (const auto& b : buildings) {
            std::string_view bt = b["type"].string();
            if (bt == "CAOILD") continue;
            Pos bp{static_cast<int>(b["x"].integer()), static_cast<int>(b["y"].integer())};
            if (dist(e.p, bp) < rBld) return true;
        }
        return false;
    }

    bool targetHasAANear(const EnemyInfo& e, const std::vector<EnemyInfo>& enemies) const {
        if (isAA(e.type)) return true;
        for (const auto& o : enemies) {
            if (!isAA(o.type)) continue;
            if (dist(o.p, e.p) < 11.0) return true;
        }
        for (const auto& kv : st.enemyMem) {
            const EnemyInfo& o = kv.second;
            if (!isAA(o.type)) continue;
            if (st.frame - st.enemyMemTick.at(kv.first) > 900) continue;
            if (dist(o.p, e.p) < 11.0) return true;
        }
        return false;
    }

    static double unitWeaponRange(const UnitInfo& u) {
        if (u.type == "GGI") return 8.5;
        if (u.type == "MTNK") return 5.5;
        if (u.type == "FV") return 6.5;
        if (u.type == "BEAG") return 7.0;
        if (u.type == "DEST") return 8.5;
        if (u.type == "AEGIS") return 12.0;
        if (u.type == "CARRIER") return 25.0;
        if (u.type == "DLPH") return 7.0;
        if (u.type == "LCRF") return 0.0;
        if (u.category == "naval") return 8.0;
        return 6.0;
    }
    static double enemyDanger(const EnemyInfo& e, const UnitInfo& u) {
        double p = 2.0;
        if (e.building) {
            if (e.type == "GACNST" || e.type == "NACNST" || e.type == "YACNST") p = 6.0;
            else if (e.type == "GAREFN" || e.type == "NAREFN" || e.type == "YAREFN") p = 5.0;
            else if (e.type == "GAYARD" || e.type == "NAYARD" || e.type == "GAAIRC" ||
                     e.type == "NARADR" || e.type == "GATECH" || e.type == "NATECH") p = 5.0;
            else if (e.type == "GAWEAP" || e.type == "NAWEAP" || e.type == "GAPILE" ||
                     e.type == "NAHAND") p = 4.0;
            else if (e.type == "GAWEAT" || e.type == "NAMISL" || e.type == "GACSPH" ||
                     e.type == "NANRCT" || e.type == "NAIRON") p = 8.0;
            if (u.type == "GGI") p -= 4.5;
            if (u.type == "AEGIS") p -= 10.0;
            if (u.type == "CARRIER") p += 1.0;
        } else {
            if (e.type == "V3" || e.type == "DESO" || e.type == "SNIPE" || e.type == "YURI" ||
                e.type == "YURIPR") p = 8.0;
            else if (e.type == "DRED" || e.type == "CARRIER" || e.type == "BSUB" || e.type == "SQD") p = 7.5;
            else if (e.type == "TTNK" || e.type == "TNKD" || e.type == "APOC" || e.type == "MGTK" ||
                     e.type == "SREF" || e.type == "BFRT") p = 6.0;
            else if (isHarvester(e.type) || isEngineerType(e.type)) p = 5.0;
            else if (e.category == "aircraft") p = 5.5;
            else if (e.type == "HTNK" || e.type == "MTNK" || e.type == "LTNK" || e.type == "FV" ||
                     e.type == "HTK" || e.type == "DRON" || e.category == "naval") p = 4.0;
            else if (e.type == "GGI" || e.type == "FLAKT" || e.type == "E2" || e.type == "E1" ||
                     e.type == "SHK" || e.type == "INIT" || e.type == "DOG") p = 3.0;
            if (isAA(e.type)) p += 0.5;
            if (isEngineerType(e.type)) p = 6.0;
        }
        return p;
    }

    void handleMegaTransport(const Value& view, const std::vector<UnitInfo>& units,
                             const std::vector<Value>& actions, OrderBook& book) {
        if (st.mode != Mode::Megawealth && st.mode != Mode::Navalwar) return;
        const UnitInfo* tr = nullptr;
        for (const auto& u : units) if (u.type == "LCRF" || u.type == "SAPC") { tr = &u; break; }
        if (!tr) return;
        if (book.actors.count(tr->id)) return;
        int onboard = tr->occupants >= 0 ? tr->occupants : static_cast<int>(tr->passengers.size());
        int engOnboard = 0, combatOnboard = 0;
        for (const auto& a : tr->passengers) {
            auto it = st.aliasType.find(a);
            if (it == st.aliasType.end()) continue;
            if (isEngineerType(it->second)) ++engOnboard;
            else if (it->second != "CMIN" && it->second != "HARV") ++combatOnboard;
        }
        if (tr->passengers.empty() && onboard > 0) {
            if (!st.megaDropDone) engOnboard = onboard;
            else combatOnboard = onboard;
        }
        bool full = (tr->capacity > 0 ? onboard >= tr->capacity : onboard >= 8);
        if (tr->capacity > 0 && tr->passengerSizeUsed >= 0 && tr->passengerSizeUsed >= tr->capacity)
            full = true;

        std::vector<Pos> unowned;
        for (const auto& w : st.knownWells)
            if (!st.ownWells.count(cellKey(w))) unowned.push_back(w);

        std::vector<const UnitInfo*> groundEngineers, groundCombat;
        for (const auto& u : units) {
            if (u.type == "LCRF" || u.type == "SAPC") continue;
            if (u.engineer) groundEngineers.push_back(&u);
            else if (u.combat && !u.aircraft && u.category != "naval" &&
                     (!st.baseKnown || dist(u.p, st.base) <= 30.0))
                groundCombat.push_back(&u);
        }

        auto moveTransport = [&](Pos target) -> bool {
            double d = dist(tr->p, target);
            if (d <= 1.5) return false;
            bool correct = tr->hasDest && dist(tr->dest, target) <= 4.0 && tr->moving;
            if (correct) return false;
            int last = st.lastOrderTick.count(tr->id) ? st.lastOrderTick[tr->id] : -1000;
            int gap = tr->moving ? 16 : 6;
            if (st.tick - last < gap) return false;
            std::string req;
            if (tr->hasCap("march")) req = ra_arena::request::march(st.tick, tr->id, target.x, target.y);
            else if (tr->hasCap("move")) req = ra_arena::request::move(st.tick, tr->id, target.x, target.y);
            if (req.empty()) return false;
            if (book.add(req, tr->id, {})) {
                st.lastOrderTick[tr->id] = st.tick;
                st.lastOrderDest[tr->id] = target;
                return true;
            }
            return false;
        };
        auto tryBoard = [&](const UnitInfo& passenger) {
            for (const Value& a : actions) {
                if (a["kind"].string() == "board" && a["unit"].string() == passenger.id &&
                    a["target"].string() == tr->id) {
                    book.addCandidate(a, true, false);
                    return true;
                }
            }
            int last = st.lastOrderTick.count(passenger.id) ? st.lastOrderTick[passenger.id] : -1000;
            if (st.tick - last >= 4 && passenger.hasCap("board")) {
                std::string req = ra_arena::request::board(st.tick, passenger.id, tr->id);
                if (book.add(req, passenger.id, {})) { st.lastOrderTick[passenger.id] = st.tick; return true; }
            }
            return false;
        };
        auto movePassengerTo = [&](const UnitInfo& pas, Pos dst) {
            int last = st.lastOrderTick.count(pas.id) ? st.lastOrderTick[pas.id] : -1000;
            if (st.tick - last >= 5) {
                std::string req;
                if (pas.hasCap("march")) req = ra_arena::request::march(st.tick, pas.id, dst.x, dst.y);
                else if (pas.hasCap("move")) req = ra_arena::request::move(st.tick, pas.id, dst.x, dst.y);
                if (!req.empty() && book.add(req, pas.id, {})) st.lastOrderTick[pas.id] = st.tick;
            }
            book.actors.insert(pas.id);
        };
        Pos boardPos = st.baseKnown ? st.base : tr->p;
        if (st.baseKnown && st.enemyStartKnown) {
            double dx = st.enemyStart.x - st.base.x, dy = st.enemyStart.y - st.base.y;
            double dl = std::sqrt(dx * dx + dy * dy);
            if (dl > 1.0) {
                boardPos = Pos{static_cast<int>(std::lround(st.base.x + dx / dl * 7.0)),
                               static_cast<int>(std::lround(st.base.y + dy / dl * 7.0))};
            }
        }
        auto heavyPri = [&](const UnitInfo* u) -> int {
            if (u->type == "MTNK" || u->type == "SREF" || u->type == "FV" ||
                u->type == "TNKD" || u->type == "TTNK") return 0;
            return 1;
        };
        auto boardNearest = [&](const std::vector<const UnitInfo*>& candidates) -> bool {
            const Value* adjAct = nullptr;
            const UnitInfo* adjTarget = nullptr;
            int bestPri = 99;
            double bestD = 1e18;
            std::vector<const UnitInfo*> farBoardables;
            for (const UnitInfo* u : candidates) {
                const Value* act = nullptr;
                for (const Value& a : actions) {
                    if (a["kind"].string() == "board" && a["unit"].string() == u->id &&
                        a["target"].string() == tr->id) { act = &a; break; }
                }
                if (!act) continue;
                double d = dist(u->p, tr->p);
                if (d <= 2.2) {
                    int pri = heavyPri(u);
                    if (pri < bestPri || (pri == bestPri && d < bestD)) {
                        bestPri = pri; bestD = d; adjAct = act; adjTarget = u;
                    }
                } else {
                    farBoardables.push_back(u);
                }
            }
            if (adjAct && adjTarget) {
                int last = st.lastOrderTick.count(adjTarget->id) ? st.lastOrderTick[adjTarget->id] : -1000;
                if (st.tick - last >= 4) {
                    if (book.addCandidate(*adjAct, true, false)) st.lastOrderTick[adjTarget->id] = st.tick;
                }
                book.actors.insert(adjTarget->id);
                return true;
            }
            if (dist(tr->p, boardPos) > 3.0) {
                moveTransport(boardPos);
                return true;
            }
            if (!farBoardables.empty()) {
                int moved = 0;
                for (const UnitInfo* u : farBoardables) {
                    if (moved >= 10) break;
                    if (dist(u->p, boardPos) > 2.2) {
                        movePassengerTo(*u, boardPos);
                        ++moved;
                    }
                }
                if (moved > 0) return true;
            }
            const UnitInfo* nearest = nullptr;
            double nd = 1e18;
            for (const UnitInfo* u : candidates) {
                double d = dist2(u->p, tr->p) + heavyPri(u) * 1e7;
                if (d < nd) { nd = d; nearest = u; }
            }
            if (!nearest) return false;
            if (onboard > 0) {
                st.megaDelivering = true;
                return false;
            }
            if (dist(nearest->p, boardPos) > 2.2) {
                movePassengerTo(*nearest, boardPos);
                return true;
            }
            if (!tryBoard(*nearest)) movePassengerTo(*nearest, boardPos);
            return true;
        };
        auto driveAndUnload = [&](Pos drop, bool engineerDrop) {
            double d = dist(tr->p, drop);
            if (d > 4.0) { moveTransport(drop); return; }
            if (tr->moving) return;
            for (const Value& a : actions) {
                if (a["kind"].string() == "unload" && a["unit"].string() == tr->id) {
                    if (book.addCandidate(a, true, false)) {
                        if (engineerDrop && onboard <= 1) {
                            st.megaDropDone = true;
                            st.megaDelivering = false;
                            st.megaDropPointSet = false;
                        }
                        st.megaLoadTick = -1000;
                        return;
                    }
                }
            }
            if (st.tick - st.megaDropTick >= 8) {
                st.megaDropTick = st.tick;
                st.megaDropOff = (st.megaDropOff + 1) % 8;
            }
        };

        if (onboard == 0) {
            if (st.megaDelivering && st.mode == Mode::Megawealth && !st.megaDropDone)
                st.megaDropDone = true;
            st.megaDelivering = false;
            st.megaDropPointSet = false;
            st.megaLoadTick = -1000;
        }
        bool engineerPhase = (st.mode == Mode::Megawealth && !st.megaDropDone && !unowned.empty());
        const int batchTarget = (st.mode == Mode::Navalwar ? 12 : 4);
        if (engineerPhase) {
            int totalEng = static_cast<int>(groundEngineers.size()) + onboard;
            if (!st.megaDelivering) {
                if (onboard < 5 && !groundEngineers.empty()) {
                    if (boardNearest(groundEngineers)) return;
                    if (onboard == 0) return;
                }
                if (onboard < 5 && totalEng < 5) return;  // wait for more engineers to be produced
                if (onboard == 0) return;
                st.megaDelivering = true;
                st.megaDropPointSet = false;
            }
            if (onboard == 0) {
                st.megaDropDone = true;
                st.megaDelivering = false;
                return;
            }
            if (engOnboard > 0) {
                if (!st.megaDropPointSet) {
                    Pos well = unowned.empty() ? tr->p : unowned.front();
                    double bd = 1e18;
                    Pos ref = st.baseKnown ? st.base : tr->p;
                    for (const auto& w : unowned) {
                        double d = dist2(w, ref);
                        if (d < bd) { bd = d; well = w; }
                    }
                    static const int OFF[8][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1},
                                                  {1, 1}, {-1, 1}, {1, -1}, {-1, -1}};
                    st.megaDropPoint = Pos{well.x + OFF[st.megaDropOff % 8][0],
                                           well.y + OFF[st.megaDropOff % 8][1]};
                    st.megaDropPointSet = true;
                    st.megaDropTick = st.tick;
                }
                driveAndUnload(st.megaDropPoint, true);
                return;
            }
            // onboard has non-engineer units too? should not happen; fall through to combat delivery
        } else {
            if (onboard == 0) {
                boardNearest(groundCombat);
                return;
            }
            if (!st.megaDelivering) {
                if (onboard > 0 && st.megaLoadTick < 0) st.megaLoadTick = st.tick;
                bool heavyOnboard = false;
                for (const auto& a : tr->passengers) {
                    auto it = st.aliasType.find(a);
                    if (it != st.aliasType.end() && it->second != "GGI" && it->second != "ENGINEER")
                        heavyOnboard = true;
                }
                bool loadTimeout = (onboard > 0 && st.tick - st.megaLoadTick >= 22);
                bool departNow = (onboard > 0) && (loadTimeout ||
                                 (st.mode == Mode::Megawealth && heavyOnboard && onboard >= 3));
                if (!full && !departNow && onboard < batchTarget && !groundCombat.empty()) {
                    if (boardNearest(groundCombat)) return;
                }
                if (onboard == 0) return;
                st.megaDelivering = true;
                st.megaDropOff = 0;
                st.megaDropTick = st.tick;
            }
        }
        // combat delivery to enemy island
        if (onboard == 0) return;
        Pos ebase = st.enemyStart;
        Pos drop = ebase;
        if (st.enemyStartKnown && st.baseKnown) {
            double dx = st.base.x - ebase.x, dy = st.base.y - ebase.y;
            double dl = std::sqrt(dx * dx + dy * dy);
            if (dl > 1.0) {
                double off = (st.mode == Mode::Megawealth ? 10.0 : 20.0);
                drop = Pos{static_cast<int>(std::lround(ebase.x + dx / dl * off)),
                           static_cast<int>(std::lround(ebase.y + dy / dl * off))};
            }
        }
        static const int OFF2[8][2] = {{0, 0}, {2, 0}, {0, 2}, {-2, 0},
                                       {1, 1}, {-1, 1}, {1, -1}, {-1, -1}};
        drop.x += OFF2[st.megaDropOff % 8][0];
        drop.y += OFF2[st.megaDropOff % 8][1];
        driveAndUnload(drop, false);
    }

    void handleCoastalScout(const Value& view, const std::vector<UnitInfo>& units, OrderBook& book) {
        if (st.mode != Mode::Navalwar && st.mode != Mode::Megawealth) return;
        if (st.coastalYardBuilt || st.coastalWaterFound) return;
        Pos W = waterTargetForIndex(navalStartIndex());
        if (W.x == 0 && W.y == 0) return;
        const UnitInfo* scout = nullptr;
        for (const auto& u : units) {
            if (u.id == st.coastalScoutId && u.combat && !u.aircraft && u.category == "infantry") { scout = &u; break; }
        }
        if (!scout) {
            for (const auto& u : units) {
                if (u.combat && !u.aircraft && u.category == "infantry") {
                    scout = &u; st.coastalScoutId = u.id; break;
                }
            }
        }
        if (!scout) return;
        // gather explored land cells so the scout walks to land near the water target
        std::unordered_map<long long, int> ex;
        for (const auto& row : view["exploredTerrain"].array()) {
            int ry = static_cast<int>(row["y"].integer(-1));
            int rx = static_cast<int>(row["x"].integer(512));
            if (ry < 0 || rx < 0) continue;
            std::string_view cells = row["cells"].string();
            for (size_t i = 0; i < cells.size(); ++i) {
                auto ec = ra_arena::decode_explored_cell(cells[i]);
                if (ec.kind >= 0) ex[cellKey(rx + static_cast<int>(i), ry)] = ec.kind;
            }
        }
        auto nearestLand = [&](const Pos& goal) -> std::optional<Pos> {
            Pos best{0, 0}; double bd = 1e18; bool found = false;
            for (const auto& kv : ex) {
                int k = kv.second;
                if (!(k == 0 || k == 1 || k == 5 || k == 7)) continue;
                int x = static_cast<int>(static_cast<uint32_t>(kv.first >> 16));
                int y = static_cast<int>(static_cast<uint32_t>(kv.first & 0xffff));
                double d = dist2(Pos{x, y}, goal);
                if (d < bd) { bd = d; best = Pos{x, y}; found = true; }
            }
            if (!found) return std::nullopt;
            return best;
        };
        std::vector<Pos> goalPts;
        goalPts.push_back(W);
        double dx = W.x - st.base.x, dy = W.y - st.base.y;
        double dl = std::sqrt(dx * dx + dy * dy);
        if (dl > 0.1) {
            dx /= dl; dy /= dl;
            for (int k = 1; k <= 4; ++k)
                goalPts.push_back(Pos{static_cast<int>(std::lround(W.x + dx * 7.0 * k)),
                                      static_cast<int>(std::lround(W.y + dy * 7.0 * k))});
        }
        Pos target = W;
        bool haveTarget = false;
        int tries = 0;
        while (tries < static_cast<int>(goalPts.size()) && !haveTarget) {
            int gi = (st.coastalScoutIdx + tries) % static_cast<int>(goalPts.size());
            if (auto L = nearestLand(goalPts[gi])) {
                if (dist(*L, goalPts[gi]) <= 13.0) { target = *L; haveTarget = true; break; }
            }
            ++tries;
        }
        if (!haveTarget) return;
        if (dist(scout->p, target) <= 2.5) {
            st.coastalScoutIdx = (st.coastalScoutIdx + 1) % static_cast<int>(goalPts.size());
            return;
        }
        if (st.tick - st.coastalScoutTick >= 20 || (!scout->moving && st.tick - st.coastalScoutTick >= 8)) {
            if (scout->hasCap("attack_march")) {
                std::string req = ra_arena::request::attack_march(st.tick, scout->id, target.x, target.y);
                if (book.add(req, scout->id, {})) st.coastalScoutTick = st.tick;
            } else if (scout->hasCap("march")) {
                std::string req = ra_arena::request::march(st.tick, scout->id, target.x, target.y);
                if (book.add(req, scout->id, {})) st.coastalScoutTick = st.tick;
            }
        }
    }

    static Pos spreadRallyPos(Pos center, const std::string& id) {
        static const int OFF[13][2] = {{0, 0}, {2, 0}, {-2, 0}, {0, 2}, {0, -2},
                                       {2, 2}, {-2, 2}, {2, -2}, {-2, -2},
                                       {4, 0}, {-4, 0}, {0, 4}, {0, -4}};
        unsigned h = 2166136261u;
        for (char c : id) { h ^= static_cast<unsigned char>(c); h *= 16777619u; }
        int i = static_cast<int>(h % 13u);
        return Pos{center.x + OFF[i][0], center.y + OFF[i][1]};
    }

    void handleCombat(const Value& view, const std::vector<UnitInfo>& units,
                      const std::vector<EnemyInfo>& enemies, const std::vector<Value>& buildings,
                      const std::vector<Value>& actions, OrderBook& book, int seconds) {
        // presence sets
        std::unordered_set<std::string> present;
        for (const auto& u : units) present.insert(u.id);
        for (auto it = st.waveIds.begin(); it != st.waveIds.end();) {
            if (!present.count(*it)) it = st.waveIds.erase(it); else ++it;
        }
        for (auto it = st.homeIds.begin(); it != st.homeIds.end();) {
            if (!present.count(*it)) it = st.homeIds.erase(it); else ++it;
        }

        int armyStrength = 0;
        int combatCount = 0;
        Pos armySum{0, 0};
        for (const auto& u : units) {
            if (u.combat && u.type != "LCRF") {
                armyStrength += costOf(u.type);
                ++combatCount;
                armySum.x += u.p.x;
                armySum.y += u.p.y;
            }
        }
        Pos armyCenter = combatCount > 0 ? Pos{armySum.x / combatCount, armySum.y / combatCount}
                                        : st.base;

        bool baseThreat = false;
        const EnemyInfo* closestThreat = nullptr;
        double bestThreatD = 1e18;
        for (const auto& e : enemies) {
            if (enemyNearBase(e, buildings)) {
                baseThreat = true;
                double d = st.baseKnown ? dist(e.p, st.base) : 0.0;
                if (d < bestThreatD) { bestThreatD = d; closestThreat = &e; }
            }
        }
        if (baseThreat) st.lastBaseThreatFrame = st.frame;

        Pos rally = st.base;
        if (st.baseKnown && st.enemyStartKnown) {
            double d = dist(st.base, st.enemyStart);
            if (d > 1.0) {
                double dx = (st.enemyStart.x - st.base.x) / d;
                double dy = (st.enemyStart.y - st.base.y) / d;
                double roff = (st.mode == Mode::Meatgrind || st.mode == Mode::Unknown) ? 8.0 : 4.0;
                rally = {static_cast<int>(std::lround(st.base.x + dx * roff)),
                         static_cast<int>(std::lround(st.base.y + dy * roff))};
            }
        }
        bool coastalMode = (st.mode == Mode::Navalwar || st.mode == Mode::Megawealth);

        // wave launch for land modes
        if (!coastalMode) {
            if (!st.waveActive && !baseThreat) {
                bool ready = (st.mode == Mode::Meatgrind ||
                              st.mode == Mode::Unknown)
                                 ? ((armyStrength >= 7500) ||
                                    (seconds >= 250 && armyStrength >= 4800))
                                 : ((armyStrength >= 9000) ||
                                    (seconds >= 250 && armyStrength >= 5500));
                if (ready && combatCount >= 4) {
                    st.waveIds.clear();
                    st.homeIds.clear();
                    int homeG = 0, homeT = 0;
                    if (combatCount >= 8 && st.mode != Mode::Meatgrind &&
                        st.mode != Mode::Unknown) {
                        for (const auto& u : units) {
                            if (!u.combat || !present.count(u.id)) continue;
                            if (u.type == "GGI" && homeG < 2) { st.homeIds.insert(u.id); ++homeG; }
                            else if (u.type == "MTNK" && homeT < 1) { st.homeIds.insert(u.id); ++homeT; }
                        }
                    }
                    for (const auto& u : units) {
                        if (!u.combat) continue;
                        if (st.homeIds.count(u.id)) continue;
                        st.waveIds.insert(u.id);
                    }
                    if (!st.waveIds.empty()) {
                        st.waveActive = true;
                        st.launched = true;
                        st.launchTick = st.frame;
                        st.lastSearchTick = st.frame;
                    }
                }
            }
        } else {
            st.waveActive = false;
        }
        if (!coastalMode && st.waveActive && !baseThreat && armyStrength < 1200 &&
            st.frame - st.launchTick > 45 * 60) {
            st.waveActive = false;
            st.homeIds.clear();
        }

        // enemy water objective for coastal ships
        Pos seaObjective = st.enemyStart;
        if (st.enemyStartKnown) {
            Pos ew = waterTargetForIndex(startIndexForPos(st.enemyStart));
            if (ew.x != 0 || ew.y != 0) seaObjective = ew;
        }

        // choose land wave objective
        Pos objective = st.enemyStart;
        if (st.enemyStartKnown && st.baseKnown && dist(st.base, st.enemyStart) > 1.0) {
            double dx = st.base.x - st.enemyStart.x, dy = st.base.y - st.enemyStart.y;
            double dl = std::sqrt(dx * dx + dy * dy);
            objective = Pos{static_cast<int>(std::lround(st.enemyStart.x + dx / dl * 7.0)),
                            static_cast<int>(std::lround(st.enemyStart.y + dy / dl * 7.0))};
        }
        bool objectiveKnown = st.enemyStartKnown;
        if (st.waveActive || coastalMode) {
            const EnemyInfo* bestB = nullptr;
            double bestScore = 1e18;
            double cx = 0, cy = 0; int n = 0;
            for (const auto& u : units) {
                if (!u.combat) continue;
                if (coastalMode && u.category != "naval" && u.type != "BEAG") continue;
                cx += u.p.x; cy += u.p.y; ++n;
            }
            if (n == 0) { cx = armyCenter.x; cy = armyCenter.y; }
            else { cx /= n; cy /= n; }
            for (const auto& e : enemies) {
                if (!e.building) continue;
                double pri = 0.0;
                if (e.type == "GACNST" || e.type == "NACNST" || e.type == "YACNST") pri = -18.0;
                else if (e.type == "GAREFN" || e.type == "NAREFN" || e.type == "YAREFN") pri = -8.0;
                else if (e.type == "GAAIRC" || e.type == "NARADR" || e.type == "GAYARD" || e.type == "NAYARD") pri = -6.0;
                else if (e.type == "GAWEAP" || e.type == "NAWEAP" || e.type == "GAPILE" || e.type == "NAHAND") pri = -3.0;
                double sc = std::sqrt((e.p.x - cx) * (e.p.x - cx) + (e.p.y - cy) * (e.p.y - cy)) + pri;
                if (sc < bestScore) { bestScore = sc; bestB = &e; }
            }
            if (bestB) {
                objective = bestB->p;
                double dx = cx - bestB->p.x, dy = cy - bestB->p.y;
                double dl = std::sqrt(dx * dx + dy * dy);
                if (dl > 1.0) {
                    objective.x = static_cast<int>(std::lround(bestB->p.x + dx / dl * 3.0));
                    objective.y = static_cast<int>(std::lround(bestB->p.y + dy / dl * 3.0));
                }
                objectiveKnown = true;
            } else if (!coastalMode) {
                const EnemyInfo* memB = nullptr;
                double memD = 1e18;
                for (const auto& kv : st.enemyMem) {
                    int age = st.frame - st.enemyMemTick.at(kv.first);
                    if (age > 4000) continue;
                    double d = dist(kv.second.p, armyCenter) + age * 0.001;
                    if (d < memD) { memD = d; memB = &kv.second; }
                }
                if (memB) { objective = memB->p; objectiveKnown = true; }
            }
            if (!coastalMode && objectiveKnown && enemies.empty() && dist(armyCenter, objective) < 9.0) {
                if (st.frame - st.lastSearchTick > 45 * 5 && st.mapDef && !st.mapDef->starts.empty()) {
                    st.lastSearchTick = st.frame;
                    const Pos* next = nullptr;
                    double bd = -1;
                    for (const auto& s : st.mapDef->starts) {
                        if (dist2(s, st.myStart) < 4.0) continue;
                        if (dist(s, objective) < 6.0) continue;
                        double d = dist2(s, st.myStart);
                        if (d > bd) { bd = d; next = &s; }
                    }
                    if (next) { st.searchObjective = *next; }
                }
                if (st.searchObjective.x != 0 || st.searchObjective.y != 0) objective = st.searchObjective;
            }
        }

        // attack candidate lookup
        std::unordered_map<std::string, std::unordered_map<std::string, const Value*>> attackActs;
        std::unordered_map<std::string, std::vector<const Value*>> forceCellActs;
        for (const Value& a : actions) {
            std::string_view kind = a["kind"].string();
            if (kind == "attack") {
                std::string uid(a["unit"].string());
                std::string tid(a["target"].string());
                if (!uid.empty() && !tid.empty()) attackActs[uid][tid] = &a;
            } else if (kind == "force_attack" && a["unit"].string().size() > 0 &&
                       a["target"].string().empty() && a["x"].kind() == Value::Kind::Int) {
                forceCellActs[std::string(a["unit"].string())].push_back(&a);
            }
        }

        bool oldStyleMeat = (st.mode == Mode::Meatgrind || st.mode == Mode::Unknown);
        for (const auto& u : units) {
            if (!u.combat) continue;
            if (u.type == "SHAD" || u.type == "LCRF" || u.type == "SAPC") continue;
            if (book.actors.count(u.id)) continue;
            int last = st.lastOrderTick.count(u.id) ? st.lastOrderTick[u.id] : -1000;

            if (u.aircraft) {
                if (oldStyleMeat) {
                    bool hasAmmo = (u.ammo < 0) || (u.ammo > 0 && !u.reloading);
                    if (!hasAmmo) continue;
                    const EnemyInfo* best = nullptr;
                    double bestScore = 1e18;
                    bool homeThreat = false;
                    for (const auto& e : enemies)
                        if (!e.building && st.baseKnown && dist(e.p, st.base) < 24.0) homeThreat = true;
                    for (const auto& e : enemies) {
                        bool nearUs = st.baseKnown && dist(e.p, st.base) < 24.0;
                        bool valuable = isHarvester(e.type) || isEngineerType(e.type) ||
                                        e.building || e.category == "naval" || e.type == "DEST" ||
                                        e.type == "SUB" || e.type == "DRED" || e.type == "CARRIER" ||
                                        (homeThreat && !e.building) || isAA(e.type);
                        if (!valuable) continue;
                        if (targetHasAANear(e, enemies)) continue;
                        double d = dist(u.p, e.p);
                        if (d > 75.0) continue;
                        if (!nearUs && !e.building && !isHarvester(e.type) && !isEngineerType(e.type) &&
                            e.category != "naval" && d > 28.0)
                            continue;
                        double pri = 0.0;
                        if (isHarvester(e.type)) pri = -6.0;
                        else if (isEngineerType(e.type)) pri = -5.0;
                        else if (e.type == "GAREFN" || e.type == "NAREFN" || e.type == "YAREFN") pri = -4.0;
                        else if (nearUs && !e.building) pri = -3.0;
                        else if (e.building) pri = 0.0;
                        else pri = -2.0;
                        double sc = d + pri;
                        if (sc < bestScore) { bestScore = sc; best = &e; }
                    }
                    if (best) {
                        auto& m = attackActs[u.id];
                        auto it = m.find(best->id);
                        if (it != m.end()) {
                            book.addCandidate(*it->second, true, false);
                            st.lastOrderTick[u.id] = st.tick;
                        }
                    }
                    continue;
                }
                bool hasAmmo = (u.ammo < 0) || (u.ammo > 0 && !u.reloading);
                if (!hasAmmo) continue;
                const EnemyInfo* best = nullptr;
                double bestScore = 1e18;
                bool homeThreat = false;
                for (const auto& e : enemies)
                    if (!e.building && st.baseKnown && dist(e.p, st.base) < 24.0) homeThreat = true;
                for (const auto& e : enemies) {
                    bool nearUs = st.baseKnown && dist(e.p, st.base) < 24.0;
                    bool valuable = isHarvester(e.type) || isEngineerType(e.type) ||
                                    e.building || e.category == "naval" ||
                                    e.type == "DEST" || e.type == "SUB" || e.type == "DRED" ||
                                    e.type == "CARRIER" || e.type == "V3" || e.type == "DESO" ||
                                    (homeThreat && !e.building) || isAA(e.type);
                    if (!valuable) continue;
                    if (targetHasAANear(e, enemies)) continue;
                    double d = dist(u.p, e.p);
                    if (d > 130.0) continue;
                    double pri = enemyDanger(e, u) * 1.5;
                    double sc = d - pri;
                    if (sc < bestScore) { bestScore = sc; best = &e; }
                }
                if (best) {
                    auto& m = attackActs[u.id];
                    auto it = m.find(best->id);
                    if (it != m.end()) {
                        if (book.addCandidate(*it->second, true, false)) st.lastOrderTick[u.id] = st.tick;
                    }
                    continue;
                }
                // no safe visible target: fly toward enemy base if no known AA nearby
                if (u.hasCap("march") && u.hasCap("move")) {
                    Pos airObj = coastalMode ? seaObjective : objective;
                    if (!st.enemyStartKnown) airObj = st.enemyStart;
                    if (coastalMode && st.enemyStartKnown) {
                        Pos ebase = st.enemyStart;
                        bool aaNear = false;
                        for (const auto& kv : st.enemyMem) {
                            if (!isAA(kv.second.type)) continue;
                            if (st.frame - st.enemyMemTick.at(kv.first) > 1800) continue;
                            if (dist(kv.second.p, ebase) < 13.0) { aaNear = true; break; }
                        }
                        if (aaNear) continue;
                        airObj = ebase;
                    }
                    double d = dist(u.p, airObj);
                    bool correct = u.hasDest && dist(u.dest, airObj) <= 6.0;
                    if (d > 6.0 && !correct && st.tick - last >= (u.moving ? 30 : 12)) {
                        std::string req = ra_arena::request::march(st.tick, u.id, airObj.x, airObj.y);
                        if (book.add(req, u.id, {})) {
                            st.lastOrderTick[u.id] = st.tick;
                            st.lastOrderDest[u.id] = airObj;
                        }
                    }
                }
                continue;
            }

            // ground / naval unit: choose focused target
            double wr = unitWeaponRange(u);
            double acquire = oldStyleMeat ? 12.0 : std::max(9.0, wr + 3.0);
            const EnemyInfo* focus = nullptr;
            double bestScore = 1e18;
            for (const auto& e : enemies) {
                double d = dist(u.p, e.p);
                if (d > acquire) continue;
                double sc;
                if (oldStyleMeat) {
                    double pri = 0.0;
                    if (isHarvester(e.type) || isEngineerType(e.type)) pri = -3.0;
                    else if (e.building) {
                        if (e.type == "GACNST" || e.type == "NACNST" || e.type == "YACNST") pri = -4.0;
                        else if (e.type == "GAREFN" || e.type == "NAREFN") pri = -2.0;
                    } else {
                        pri = -1.0;
                    }
                    if (isAA(e.type)) pri -= 0.5;
                    if (baseThreat && enemyNearBase(e, buildings)) pri -= 4.0;
                    sc = d + pri;
                } else {
                    double pri = enemyDanger(e, u);
                    if (baseThreat && enemyNearBase(e, buildings)) pri += 4.0;
                    sc = d - pri * 1.25 - (100 - e.health) * 0.015;
                }
                if (sc < bestScore) { bestScore = sc; focus = &e; }
            }
            bool focusClose = false;
            if (focus) {
                const Value* act = nullptr;
                auto itU = attackActs.find(u.id);
                if (itU != attackActs.end()) {
                    auto itT = itU->second.find(focus->id);
                    if (itT != itU->second.end()) act = itT->second;
                }
                if (act) {
                    bool sameTarget = (!u.target.empty() && u.target == focus->id);
                    if (!sameTarget || st.tick - last >= 8) {
                        if (book.addCandidate(*act, true, false)) st.lastOrderTick[u.id] = st.tick;
                    }
                    continue;
                }
                auto itF = forceCellActs.find(u.id);
                bool forced = false;
                if (itF != forceCellActs.end()) {
                    for (const Value* a : itF->second) {
                        if (std::abs(static_cast<int>(a->operator[]("x").integer()) - focus->p.x) <= 1 &&
                            std::abs(static_cast<int>(a->operator[]("y").integer()) - focus->p.y) <= 1) {
                            if (st.tick - last >= 6) {
                                if (book.addCandidate(*a, true, false)) st.lastOrderTick[u.id] = st.tick;
                            }
                            forced = true; break;
                        }
                    }
                }
                if (forced) continue;
                if (!oldStyleMeat) focusClose = true;
            }

            if (oldStyleMeat) {
                Pos mdest = rally;
                if (baseThreat && closestThreat) mdest = closestThreat->p;
                else if (st.waveActive && objectiveKnown) mdest = objective;
                double md = dist(u.p, mdest);
                if (md > 4.0) {
                    bool correctDest = u.hasDest && dist(u.dest, mdest) <= 4.0;
                    if (!correctDest) {
                        int gap = u.moving ? 20 : (md > 18.0 ? 40 : 8);
                        if (st.tick - last >= gap) {
                            std::string req;
                            int t = st.tick;
                            if (md > 8.0 && u.hasCap("attack_march"))
                                req = ra_arena::request::attack_march(t, u.id, mdest.x, mdest.y);
                            else if (u.hasCap("attack_move"))
                                req = ra_arena::request::attack_move(t, u.id, mdest.x, mdest.y);
                            else if (u.hasCap("attack_march"))
                                req = ra_arena::request::attack_march(t, u.id, mdest.x, mdest.y);
                            else if (u.hasCap("march"))
                                req = ra_arena::request::march(t, u.id, mdest.x, mdest.y);
                            else if (u.hasCap("move"))
                                req = ra_arena::request::move(t, u.id, mdest.x, mdest.y);
                            if (!req.empty() && book.add(req, u.id, {})) st.lastOrderTick[u.id] = t;
                        }
                    }
                }
                continue;
            }

            // movement destination
            Pos dest = rally;
            bool attacker = false;
            if (focusClose) { dest = focus->p; attacker = true; }
            else if (coastalMode) {
                if (u.category == "naval") {
                    dest = seaObjective;
                    attacker = true;
                } else if (st.baseKnown && dist(u.p, st.base) > 20.0 && objectiveKnown) {
                    dest = objective;
                    attacker = true;
                } else {
                    dest = spreadRallyPos(rally, u.id);
                }
            } else {
                attacker = (st.waveActive && st.homeIds.count(u.id) == 0);
                if (baseThreat && closestThreat) dest = closestThreat->p;
                else if (attacker && objectiveKnown) dest = objective;
                else if (!attacker) dest = spreadRallyPos(rally, u.id);
            }
            double d = dist(u.p, dest);
            double thresh = attacker ? 3.5 : 4.5;
            if (d > thresh) {
                bool correct = u.hasDest && dist(u.dest, dest) <= 5.5;
                bool recentSame = false;
                auto itD = st.lastOrderDest.find(u.id);
                if (itD != st.lastOrderDest.end() && dist(itD->second, dest) <= 5.5 &&
                    st.tick - last < (u.moving ? 45 : 14))
                    recentSame = true;
                if (!(correct && (u.moving || st.tick - last < 45)) && !recentSame) {
                    int gap = u.moving ? 24 : 10;
                    if (st.tick - last >= gap) {
                        std::string req;
                        int t = st.tick;
                        if (u.hasCap("attack_march")) req = ra_arena::request::attack_march(t, u.id, dest.x, dest.y);
                        else if (u.hasCap("march")) req = ra_arena::request::march(t, u.id, dest.x, dest.y);
                        else if (u.hasCap("attack_move")) req = ra_arena::request::attack_move(t, u.id, dest.x, dest.y);
                        else if (u.hasCap("move")) req = ra_arena::request::move(t, u.id, dest.x, dest.y);
                        if (!req.empty() && book.add(req, u.id, {})) {
                            st.lastOrderTick[u.id] = t;
                            st.lastOrderDest[u.id] = dest;
                        }
                    }
                }
            }
        }
    }
};

}  // namespace

int main() {
    Bot bot;
    ra_arena::Options opt;
    opt.name = "korea-bot";
    opt.version = "1.0.0";
    opt.cache = &bot.cache;
    return ra_arena::run([&](const Value& view) { return bot.decide(view); }, opt);
}
