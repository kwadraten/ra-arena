#include "ra_arena_bot.hpp"

#include <algorithm>
#include <climits>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace {

using ra_arena::Value;

constexpr int kSide = 512;

inline int cellIndex(int x, int y) { return y * kSide + x; }
inline int manhattan(int x1, int y1, int x2, int y2) {
    return std::abs(x1 - x2) + std::abs(y1 - y2);
}
inline int dist2(int x1, int y1, int x2, int y2) {
    const int dx = x1 - x2;
    const int dy = y1 - y2;
    return dx * dx + dy * dy;
}

bool ends_with(std::string_view s, std::string_view suffix) {
    return s.size() >= suffix.size() && s.substr(s.size() - suffix.size()) == suffix;
}

bool isMcu(std::string_view t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
bool isHarvester(std::string_view t) { return t == "CMIN" || t == "HARV" || t == "SMIN"; }
bool isEngineer(std::string_view t) {
    return t == "ENGINEER" || t == "SENGINEER" || t == "YENGINEER";
}

bool isAircraftType(std::string_view t) {
    return t == "ORCA" || t == "BEAG" || t == "SHAD" || t == "JUMPJET" || t == "ZEP" ||
           t == "DISK" || t == "BPLN" || t == "BEAGLE" || t == "HIND" || t == "SCHP";
}

bool isNavalType(std::string_view t) {
    return t == "DEST" || t == "AEGIS" || t == "CARRIER" || t == "DRED" || t == "SUB" ||
           t == "HYD" || t == "DLPH" || t == "BSUB" || t == "SQD" || t == "TUG" ||
           t == "NAVY" || t == "PT" || t == "MISS" || t == "LCRF";
}

bool isBuildingType(std::string_view t) {
    if (t == "CAOILD" || t == "GACNST" || t == "NACNST" || t == "YACNST") return true;
    if (ends_with(t, "CNST") || ends_with(t, "POWR") || ends_with(t, "PILE") ||
        ends_with(t, "HAND") || ends_with(t, "REFN") || ends_with(t, "WEAP") ||
        ends_with(t, "AIRC") || ends_with(t, "ADR") || ends_with(t, "YARD") || ends_with(t, "TECH") ||
        ends_with(t, "OREP") || ends_with(t, "PILL") || ends_with(t, "SAM") ||
        ends_with(t, "DEPT") || ends_with(t, "RADR") || ends_with(t, "PSIS") ||
        ends_with(t, "GAP") || ends_with(t, "CLON") || ends_with(t, "PSYT") ||
        ends_with(t, "BUNK") || ends_with(t, "TESLA") || ends_with(t, "FLAK"))
        return true;
    return false;
}

std::string objCategory(const Value& v) {
    const auto c = v["category"].string();
    if (!c.empty()) return std::string(c);
    const auto t = v["type"].string();
    if (isBuildingType(t)) return "building";
    if (isAircraftType(t)) return "aircraft";
    if (isNavalType(t)) return "naval";
    if (isHarvester(t) || isMcu(t) || t == "FV" || t == "TNKD" || t == "MTNK" ||
        t == "HTNK" || t == "LTNK" || t == "HTK" || t == "DRON" || t == "SREF" ||
        t == "APOC" || t == "MGTK" || t == "TTNK" || t == "BFRT" || t == "V3" ||
        t == "DTRUCK" || t == "BFRT" || t == "TELE" || t == "MIND")
        return "vehicle";
    return "infantry";
}

bool hasCapability(const Value& u, std::string_view cap) {
    for (const Value& c : u["capabilities"].array())
        if (c.string() == cap) return true;
    return false;
}

long long fallbackPrice(std::string_view t) {
    if (t == "GAPOWR") return 800;
    if (t == "GAPILE") return 500;
    if (t == "GAREFN") return 2000;
    if (t == "GAWEAP") return 2000;
    if (t == "GAAIRC" || t == "AMRADR") return 1000;
    if (t == "GAYARD") return 1000;
    if (t == "GATECH") return 2000;
    if (t == "GAOREP") return 2500;
    if (t == "GADEPT") return 800;
    if (t == "GAPILL") return 500;
    if (t == "NASAM") return 1000;
    if (t == "GGI") return 400;
    if (t == "ENGINEER") return 500;
    if (t == "TNKD") return 900;
    if (t == "FV") return 600;
    if (t == "MTNK") return 700;
    if (t == "CMIN") return 1400;
    if (t == "ORCA") return 1200;
    if (t == "DEST") return 1000;
    if (t == "AEGIS") return 1200;
    if (t == "CARRIER") return 2000;
    if (t == "SREF") return 1200;
    return 1000;
}

long long priceOf(const ra_arena::MatchCache& cache, std::string_view type) {
    if (const Value* rule = cache.type(type)) {
        const Value& p = (*rule)["price"];
        if (p.kind() == Value::Kind::Int && p.integer() >= 0) return p.integer();
    }
    return fallbackPrice(type);
}

int powerOf(std::string_view t) {
    if (t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR") return 200;
    if (t == "GAPILE") return -10;
    if (t == "GAREFN") return -50;
    if (t == "GAWEAP") return -25;
    if (t == "GAAIRC" || t == "AMRADR") return -50;
    if (t == "GAYARD") return -25;
    if (t == "GATECH") return -100;
    if (t == "GAOREP") return -200;
    if (t == "NASAM") return -50;
    return 0;
}

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> actors;
    std::unordered_set<std::string> lanes;
    long long cap = 128;

    bool push(const std::string& id, std::string_view actor, std::string_view lane) {
        if (id.empty() || static_cast<long long>(orders.size()) >= cap) return false;
        std::string a(actor);
        std::string l(lane);
        if (!a.empty() && actors.count(a)) return false;
        if (!l.empty() && lanes.count(l)) return false;
        orders.push_back(id);
        if (!a.empty()) actors.insert(std::move(a));
        if (!l.empty()) lanes.insert(std::move(l));
        return true;
    }
};

enum class Mode { Unknown, Battle, Megawealth, Meatgrind, Navalwar };

struct OreInfo {
    int x = 0;
    int y = 0;
    bool gems = false;
    int lastTick = 0;
};

struct EnemyBldg {
    int x = 0;
    int y = 0;
    int lastTick = 0;
    std::string type;
};

struct NeutralInfo {
    int x = 0;
    int y = 0;
    int lastTick = 0;
    std::string type;
};

struct MoveMemo {
    int tx = 0;
    int ty = 0;
    int lastTick = 0;
    int lastX = 0;
    int lastY = 0;
    int stuck = 0;
    int ax = -1;
    int ay = -1;
};

struct HarvMemo {
    int lastTick = -1000;
    int lastX = -1;
    int lastY = -1;
    int idle = 0;
    long long lastCargo = -2;
};

struct VehMemo {
    int x = -1;
    int y = -1;
    int still = 0;
};

std::vector<int> parseInts(std::string_view s) {
    std::vector<int> out;
    int i = 0;
    const int n = static_cast<int>(s.size());
    while (i < n && out.size() < 8) {
        while (i < n && (s[i] < '0' || s[i] > '9') && s[i] != '-') ++i;
        if (i >= n) break;
        int sign = 1;
        if (s[i] == '-') {
            sign = -1;
            ++i;
        }
        if (i >= n || s[i] < '0' || s[i] > '9') continue;
        int v = 0;
        while (i < n && s[i] >= '0' && s[i] <= '9') {
            if (v < 1000000) v = v * 10 + (s[i] - '0');
            ++i;
        }
        out.push_back(sign * v);
    }
    return out;
}

class Brain {
public:
    ra_arena::MatchCache cache;
    Mode mode = Mode::Unknown;
    bool haveMap = false;
    int mapL = 0;
    int mapT = 0;
    int mapR = 511;
    int mapB = 511;
    int mapW = 0;
    int mapH = 0;
    int baseX = 256;
    int baseY = 256;
    bool haveBase = false;
    bool waterNearBase = false;
    bool shipyardFailed = false;
    int shipyardFailures = 0;
    std::vector<std::uint8_t> grid;
    std::unordered_map<int, OreInfo> ore;
    std::map<int, EnemyBldg> enemyBldgs;
    std::map<int, NeutralInfo> neutrals;
    int lastEnemyX = 0;
    int lastEnemyY = 0;
    int lastEnemyTick = -100000;
    std::map<std::string, MoveMemo> memo;
    std::map<std::string, HarvMemo> harvMemo;
    std::map<std::string, VehMemo> vehMemo;
    int gaweapSoldTick = -100000;
    std::vector<int> bfsSeen;
    int bfsStamp = 0;
    int exploreX = -1;
    int exploreY = -1;
    int exploreTick = -1000;
    std::vector<std::pair<int, int>> spawns;
    int ownSpawn = -1;
    int searchIndex = 0;
    int searchChanged = 0;
    bool oilSeeded = false;
    int expMinX = 511;
    int expMaxX = 0;
    int expMinY = 511;
    int expMaxY = 0;
    int readyStall = 0;
    bool combatProduced = false;
    int engineersOrdered = 0;
    std::string readyType;
    std::map<std::string, int> blockedUntil;

    Brain()
        : grid(static_cast<std::size_t>(kSide) * kSide, 255),
          bfsSeen(static_cast<std::size_t>(kSide) * kSide, 0) {}

    std::vector<std::string> decide(const Value& view);
};

std::vector<std::string> Brain::decide(const Value& view) {
    const int tick = static_cast<int>(view["tick"].integer(0));
    const Value& eco = view["economy"];
    const bool haveEco = eco.is_object();
    const long long credits = eco["credits"].integer(0);
    const long long powerOut = eco["powerOutput"].integer(0);
    const long long powerDrain = eco["powerDrain"].integer(0);
    const std::vector<Value>& units = view["units"].array();
    const std::vector<Value>& buildings = view["buildings"].array();
    const std::vector<Value>& enemies = view["enemies"].array();
    const std::vector<Value>& neutralView = view["neutralBuildings"].array();
    const std::vector<Value>& actions = view["actions"].array();
    const std::vector<Value>& prod = view["production"].array();
    const std::vector<Value>& terrain = view["terrain"].array();

    OrderBook book;
    book.cap = view["maxOrdersPerStep"].integer(128);
    if (book.cap < 1) book.cap = 1;
    if (book.cap > 128) book.cap = 128;

    const auto modeId = cache.info()["mode"]["id"].string();
    const std::string mapName(cache.info()["map"]["name"].string());
    if (modeId == "megawealth")
        mode = Mode::Megawealth;
    else if (modeId == "meatgrind")
        mode = Mode::Meatgrind;
    else if (modeId == "navalwar")
        mode = Mode::Navalwar;
    else if (!modeId.empty())
        mode = Mode::Battle;

    const bool noRefinery = (mode == Mode::Megawealth) || (cache.tech_allowed("GAREFN") == false);
    const bool mega = noRefinery;
    const bool meat = (mode == Mode::Meatgrind);
    const bool naval = (mode == Mode::Navalwar);
    const bool noTech = (cache.tech_allowed("GATECH") == false);
    const bool noNavy = (cache.tech_allowed("GAYARD") == false);
    const bool tnkdAllowed = (cache.tech_allowed("TNKD") != false);

    const Value& mapInfo = cache.info()["map"];
    if (mapInfo.is_object()) {
        const long long w = mapInfo["width"].integer(0);
        const long long h = mapInfo["height"].integer(0);
        if (w > 0 && h > 0 && w <= kSide && h <= kSide) {
            mapW = static_cast<int>(w);
            mapH = static_cast<int>(h);
            mapL = 0;
            mapT = 0;
            mapR = mapW - 1;
            mapB = mapH - 1;
            haveMap = true;
            const auto nums = parseInts(mapInfo["coordinates"].string());
            if (nums.size() == 4) {
                const int a = nums[0], b = nums[1], c = nums[2], d = nums[3];
                if (a >= 0 && b >= 0 && c > a && d > b && c < kSide && d < kSide) {
                    mapL = a;
                    mapT = b;
                    mapR = c;
                    mapB = d;
                } else if (a >= 0 && b >= 0 && c > 0 && d > 0 && a + c <= kSide && b + d <= kSide) {
                    mapL = a;
                    mapT = b;
                    mapR = a + c - 1;
                    mapB = b + d - 1;
                }
            }
            if (mapR - mapL < 8 || mapB - mapT < 8) {
                mapL = 0;
                mapT = 0;
                mapR = mapW - 1;
                mapB = mapH - 1;
            }
        }
    }

    for (const Value& b : buildings) {
        if (b["type"].string() == "GACNST") {
            baseX = static_cast<int>(b["x"].integer(256));
            baseY = static_cast<int>(b["y"].integer(256));
            haveBase = true;
            break;
        }
    }
    if (!haveBase) {
        for (const Value& u : units) {
            if (isMcu(u["type"].string())) {
                baseX = static_cast<int>(u["x"].integer(256));
                baseY = static_cast<int>(u["y"].integer(256));
                haveBase = true;
                break;
            }
        }
    }
    if (!haveBase && !buildings.empty()) {
        baseX = static_cast<int>(buildings[0]["x"].integer(256));
        baseY = static_cast<int>(buildings[0]["y"].integer(256));
        haveBase = true;
    }
    if (haveBase && spawns.empty()) {
        const std::vector<std::vector<std::pair<int, int>>> maps = {
            {{39,82},{88,34},{151,119},{87,157},{50,121},{119,152},{146,76},{120,83}},
            {{22,72},{41,91},{62,111},{72,22},{91,41},{111,61}},
            {{56,99},{100,58},{134,98},{106,141}},
            {{125,81},{84,40},{44,87},{80,124}}
        };
        int bestD = 36;
        for (const auto& candidate : maps) {
            for (int i = 0; i < static_cast<int>(candidate.size()); ++i) {
                const int d = dist2(baseX, baseY, candidate[i].first, candidate[i].second);
                if (d < bestD) {
                    bestD = d;
                    spawns = candidate;
                    ownSpawn = i;
                }
            }
        }
        if (!spawns.empty()) {
            searchIndex = (ownSpawn + 1) % spawns.size();
            searchChanged = tick;
        }
    }

    auto noteWater = [&](int x, int y, int kind) {
        if (kind == 2 && std::abs(x - baseX) <= 30 && std::abs(y - baseY) <= 30)
            waterNearBase = true;
    };
    for (const Value& row : view["exploredTerrain"].array()) {
        const int ry = static_cast<int>(row["y"].integer(-1));
        const int rx = static_cast<int>(row["x"].integer(kSide));
        if (ry < 0 || ry >= kSide) continue;
        const auto cells = row["cells"].string();
        for (std::size_t i = 0; i < cells.size(); ++i) {
            const int px = rx + static_cast<int>(i);
            if (px < 0 || px >= kSide) continue;
            const char ch = cells[i];
            int k = -1;
            if (ch >= '0' && ch <= '9')
                k = ch - '0';
            else if (ch >= 'a' && ch <= 'b')
                k = 10 + (ch - 'a');
            else if (ch >= 'g' && ch <= 'r')
                k = ch - 'g';
            if (k >= 0 && k <= 11) {
                grid[cellIndex(px, ry)] = static_cast<std::uint8_t>(k);
                noteWater(px, ry, k);
                if (px < expMinX) expMinX = px;
                if (px > expMaxX) expMaxX = px;
                if (ry < expMinY) expMinY = ry;
                if (ry > expMaxY) expMaxY = ry;
            }
        }
    }
    for (const Value& tile : terrain) {
        const int x = static_cast<int>(tile["x"].integer(-1));
        const int y = static_cast<int>(tile["y"].integer(-1));
        const int k = static_cast<int>(tile["kind"].integer(-1));
        if (x < 0 || x >= kSide || y < 0 || y >= kSide || k < 0 || k > 11) continue;
        grid[cellIndex(x, y)] = static_cast<std::uint8_t>(k);
        noteWater(x, y, k);
        if (x < expMinX) expMinX = x;
        if (x > expMaxX) expMaxX = x;
        if (y < expMinY) expMinY = y;
        if (y > expMaxY) expMaxY = y;
        if (k == 5) {
            OreInfo oi;
            oi.x = x;
            oi.y = y;
            oi.gems = tile["gems"].boolean(false);
            oi.lastTick = tick;
            ore[cellIndex(x, y)] = oi;
        }
    }
    if (ore.size() > 4096) {
        for (auto it = ore.begin(); it != ore.end();) {
            if (tick - it->second.lastTick > 2000)
                it = ore.erase(it);
            else
                ++it;
        }
    }

    std::unordered_map<std::string, const Value*> unitById, bldById, enemyById, neutralById;
    std::unordered_map<std::string, int> unitCount, bldCount;
    for (const Value& u : units) {
        const std::string id(u["id"].string());
        if (!id.empty()) unitById[id] = &u;
        ++unitCount[std::string(u["type"].string())];
    }
    for (const Value& b : buildings) {
        const std::string id(b["id"].string());
        if (!id.empty()) bldById[id] = &b;
        ++bldCount[std::string(b["type"].string())];
    }

    std::unordered_set<int> visibleEnemyBldKeys;
    for (const Value& e : enemies) {
        const std::string id(e["id"].string());
        if (!id.empty()) enemyById[id] = &e;
        const int ex = static_cast<int>(e["x"].integer(0));
        const int ey = static_cast<int>(e["y"].integer(0));
        lastEnemyX = ex;
        lastEnemyY = ey;
        lastEnemyTick = tick;
        if (objCategory(e) == "building") {
            const int key = cellIndex(ex, ey);
            EnemyBldg eb;
            eb.x = ex;
            eb.y = ey;
            eb.lastTick = tick;
            eb.type = std::string(e["type"].string());
            enemyBldgs[key] = eb;
            visibleEnemyBldKeys.insert(key);
        }
    }
    std::unordered_set<int> visibleNeutralKeys;
    for (const Value& n : neutralView) {
        const std::string id(n["id"].string());
        if (!id.empty()) neutralById[id] = &n;
        const int nx = static_cast<int>(n["x"].integer(0));
        const int ny = static_cast<int>(n["y"].integer(0));
        const int key = cellIndex(nx, ny);
        NeutralInfo ni;
        ni.x = nx;
        ni.y = ny;
        ni.lastTick = tick;
        ni.type = std::string(n["type"].string());
        neutrals[key] = ni;
        visibleNeutralKeys.insert(key);
    }
    for (const Value& b : buildings) {
        const int bx = static_cast<int>(b["x"].integer(0));
        const int by = static_cast<int>(b["y"].integer(0));
        const auto bt = b["type"].string();
        for (auto it = neutrals.begin(); it != neutrals.end();) {
            const bool sameCell = (it->second.x == bx && it->second.y == by);
            const bool capturedOil = bt == "CAOILD" && it->second.type == "CAOILD" &&
                                     !visibleNeutralKeys.count(it->first) &&
                                     manhattan(bx, by, it->second.x, it->second.y) <= 2;
            if (sameCell || capturedOil)
                it = neutrals.erase(it);
            else
                ++it;
        }
    }
    for (const Value& u : units) {
        const int ux = static_cast<int>(u["x"].integer(0));
        const int uy = static_cast<int>(u["y"].integer(0));
        for (auto it = neutrals.begin(); it != neutrals.end();) {
            if (!visibleNeutralKeys.count(it->first) && it->second.lastTick < tick &&
                manhattan(ux, uy, it->second.x, it->second.y) <= 2)
                it = neutrals.erase(it);
            else
                ++it;
        }
    }
    for (auto it = neutrals.begin(); it != neutrals.end();) {
        if (it->second.lastTick >= 0 && tick - it->second.lastTick > 2500)
            it = neutrals.erase(it);
        else
            ++it;
    }
    if (!oilSeeded && (mode == Mode::Megawealth || mapName == "XMP10S4.MAP")) {
        oilSeeded = true;
        const std::vector<std::pair<int, int>> oil = {
            {72,73},{78,72},{112,51},{96,95},{56,116},{71,79},{90,96},{97,90}
        };
        for (auto [x, y] : oil) {
            const int key = cellIndex(x, y);
            if (!neutrals.count(key)) neutrals[key] = NeutralInfo{x, y, -10000, "CAOILD"};
        }
    }

    for (auto it = enemyBldgs.begin(); it != enemyBldgs.end();) {
        const bool stale = tick - it->second.lastTick > 1200;
        bool gone = false;
        if (!stale && !visibleEnemyBldKeys.count(it->first) && it->second.lastTick < tick) {
            for (const Value& u : units) {
                if (manhattan(static_cast<int>(u["x"].integer(0)),
                              static_cast<int>(u["y"].integer(0)),
                              it->second.x, it->second.y) <= 3) {
                    gone = true;
                    break;
                }
            }
        }
        if (stale || gone)
            it = enemyBldgs.erase(it);
        else
            ++it;
    }

    std::vector<const Value*> candDeploy, candPlace, candProduce, candAttack, candAttackMove,
        candMove, candHarvest, candCapture, candEngRepair, candRepair, candCancel, candBoard;
    for (const Value& a : actions) {
        const auto k = a["kind"].string();
        if (k == "deploy")
            candDeploy.push_back(&a);
        else if (k == "place")
            candPlace.push_back(&a);
        else if (k == "produce")
            candProduce.push_back(&a);
        else if (k == "attack")
            candAttack.push_back(&a);
        else if (k == "attack_move")
            candAttackMove.push_back(&a);
        else if (k == "move")
            candMove.push_back(&a);
        else if (k == "harvest")
            candHarvest.push_back(&a);
        else if (k == "capture")
            candCapture.push_back(&a);
        else if (k == "engineer_repair")
            candEngRepair.push_back(&a);
        else if (k == "repair")
            candRepair.push_back(&a);
        else if (k == "cancel")
            candCancel.push_back(&a);
        else if (k == "board")
            candBoard.push_back(&a);
    }

    auto findProduce = [&](std::string_view cat, std::string_view type) -> const Value* {
        for (const Value* a : candProduce) {
            if ((*a)["category"].string() == cat && (*a)["type"].string() == type) return a;
        }
        return nullptr;
    };
    auto offered = [&](std::string_view cat, std::string_view type) -> bool {
        return findProduce(cat, type) != nullptr;
    };
    auto prodCat = [&](std::string_view cat) -> const Value* {
        for (const Value& p : prod)
            if (p["category"].string() == cat) return &p;
        return nullptr;
    };

    long long planned = 0;
    for (const Value& p : prod) {
        const auto stt = p["state"].string();
        const long long price = priceOf(cache, p["type"].string());
        if (stt == "building" || stt == "paused") {
            const long long prog = std::clamp<long long>(p["progress"].integer(0), 0, 100);
            planned += price * (100 - prog) / 100;
        } else if (stt == "queued") {
            const long long q = std::max<long long>(0, p["queued"].integer(0));
            planned += price * (1 + q);
        }
    }
    auto canAfford = [&](std::string_view type, long long reserve = 0) -> bool {
        const long long price = priceOf(cache, type);
        return credits >= price + reserve;
    };

    auto cntUnit = [&](std::string_view t) -> int {
        const auto it = unitCount.find(std::string(t));
        return it == unitCount.end() ? 0 : it->second;
    };
    auto cntBld = [&](std::string_view t) -> int {
        const auto it = bldCount.find(std::string(t));
        return it == bldCount.end() ? 0 : it->second;
    };

    const int tnkd = cntUnit("TNKD");
    const int fv = cntUnit("FV");
    const int mtnk = cntUnit("MTNK");
    const int combatVeh = tnkd + fv + mtnk;
    const int dest = cntUnit("DEST");
    const int aegis = cntUnit("AEGIS");
    const int carrier = cntUnit("CARRIER");
    const int landing = cntUnit("LCRF") + cntUnit("SAPC");
    const int totalShips = dest + aegis + carrier + landing;
    const int ownOil = cntBld("CAOILD");
    int knownOil = 0;
    for (const auto& kv : neutrals)
        if (kv.second.type == "CAOILD") ++knownOil;
    const int refs = cntBld("GAREFN");
    const int harvesters = cntUnit("CMIN");
    const int engineer = cntUnit("ENGINEER");
    const int ggi = cntUnit("GGI");
    const int orca = cntUnit("ORCA");
    if (tnkd + fv + mtnk + cntUnit("SREF") > 0) combatProduced = true;
    for (const Value& p : prod) {
        const auto pt = p["type"].string();
        if (pt == "TNKD" || pt == "FV" || pt == "MTNK" || pt == "SREF") combatProduced = true;
    }
    int enemyInf = 0, enemyVeh = 0, enemyAir = 0, enemyNav = 0, enemyBld = 0;
    for (const Value& e : enemies) {
        const auto c = objCategory(e);
        if (c == "infantry")
            ++enemyInf;
        else if (c == "vehicle")
            ++enemyVeh;
        else if (c == "aircraft")
            ++enemyAir;
        else if (c == "naval")
            ++enemyNav;
        else if (c == "building")
            ++enemyBld;
    }

    bool enemyNearBase = false;
    const Value* nearEnemy = nullptr;
    int nearDist = INT_MAX;
    for (const Value& e : enemies) {
        const int d = manhattan(static_cast<int>(e["x"].integer(0)),
                                static_cast<int>(e["y"].integer(0)), baseX, baseY);
        if (d <= 24 && d < nearDist) {
            nearDist = d;
            nearEnemy = &e;
            enemyNearBase = true;
        }
    }

    for (const Value* a : candDeploy) {
        const std::string actor((*a)["unit"].string());
        if (actor.empty()) continue;
        const auto uit = unitById.find(actor);
        if (uit == unitById.end()) continue;
        if (!isMcu(uit->second->operator[]("type").string())) continue;
        book.push(std::string((*a)["id"].string()), actor, {});
    }

    auto placeScore = [&](const Value& a) -> double {
        const int x = static_cast<int>(a["x"].integer(0));
        const int y = static_cast<int>(a["y"].integer(0));
        const auto t = a["type"].string();
        const double baseDist = manhattan(x, y, baseX, baseY);
        double crowd = 0.0;
        for (const Value& b : buildings) {
            const int bx = static_cast<int>(b["x"].integer(0));
            const int by = static_cast<int>(b["y"].integer(0));
            if (bx == x && by == y) continue;
            const int d = manhattan(x, y, bx, by);
            if (d < 5) crowd += (5 - d) * 8.0;
        }
        if (t == "GAREFN") {
            int bestOre = 100000;
            for (const auto& kv : ore) {
                const int d = manhattan(x, y, kv.second.x, kv.second.y);
                if (d < bestOre) bestOre = d;
            }
            if (bestOre < 100000) return bestOre * 2.0 + baseDist * 0.5 + crowd;
            return baseDist + crowd;
        }
        return baseDist + crowd;
    };
    std::unordered_map<std::string, const Value*> bestPlace;
    std::unordered_map<std::string, double> bestPlaceScore;
    for (const Value* a : candPlace) {
        std::string lane((*a)["category"].string());
        if (lane.empty()) lane = "building";
        if (book.lanes.count(lane)) continue;
        const double sc = placeScore(*a);
        const auto it = bestPlace.find(lane);
        if (it == bestPlace.end() || sc < bestPlaceScore[lane]) {
            bestPlace[lane] = a;
            bestPlaceScore[lane] = sc;
        }
    }
    for (auto& kv : bestPlace) {
        const Value* a = kv.second;
        std::string lane((*a)["category"].string());
        if (lane.empty()) lane = "building";
        book.push(std::string((*a)["id"].string()), {}, lane);
    }

    auto haveRadar = [&]() -> bool {
        return cntBld("GAAIRC") > 0 || cntBld("AMRADR") > 0;
    };
    auto radarType = [&]() -> std::string {
        if (offered("building", "GAAIRC")) return "GAAIRC";
        if (offered("building", "AMRADR")) return "AMRADR";
        if (cntBld("AMRADR") > 0) return "AMRADR";
        return "GAAIRC";
    };
    auto wantedBuildings = [&]() -> std::vector<std::string> {
        std::vector<std::string> w;
        auto have = [&](std::string_view t) { return cntBld(t) > 0; };
        if (mega) {
            if (!have("GAPOWR")) w.push_back("GAPOWR");
            if (!have("GAPILE")) w.push_back("GAPILE");
            if (!have("GAWEAP") && tick - gaweapSoldTick > 80 &&
                (ownOil >= 1 || gaweapSoldTick < 0))
                w.push_back("GAWEAP");
            if (!noNavy && !have("GAYARD") && !shipyardFailed && combatVeh >= 2)
                w.push_back("GAYARD");
            if (!haveRadar()) w.push_back(radarType());
            if (!noTech && !have("GATECH") && ownOil >= 1 && credits >= 3500)
                w.push_back("GATECH");
        } else if (meat) {
            if (!have("GAPOWR")) w.push_back("GAPOWR");
            if (!have("GAPILE")) w.push_back("GAPILE");
            if (!have("GAREFN")) w.push_back("GAREFN");
            if (!have("GAWEAP") && tick - gaweapSoldTick > 80) w.push_back("GAWEAP");
            if (!haveRadar()) w.push_back(radarType());
            if (refs < 2 && tnkd >= 1 && credits >= 2000) w.push_back("GAREFN");
            if (refs < 3 && tnkd >= 3 && credits >= 3200) w.push_back("GAREFN");
        } else if (naval) {
            if (!have("GAPOWR")) w.push_back("GAPOWR");
            if (!have("GAREFN")) w.push_back("GAREFN");
            if (!noNavy && !have("GAYARD") && !shipyardFailed && waterNearBase)
                w.push_back("GAYARD");
            if (!have("GAPILE")) w.push_back("GAPILE");
            if (!haveRadar()) w.push_back(radarType());
            if (!have("GAWEAP") && tick - gaweapSoldTick > 80) w.push_back("GAWEAP");
            if (!noTech && !have("GATECH") && have("GAYARD") && totalShips >= 2 &&
                credits >= 3000)
                w.push_back("GATECH");
            if (refs < 2 && totalShips >= 2 && credits >= 2200) w.push_back("GAREFN");
        } else {
            if (!have("GAPOWR")) w.push_back("GAPOWR");
            if (!have("GAPILE")) w.push_back("GAPILE");
            if (!noRefinery && !have("GAREFN")) w.push_back("GAREFN");
            if (!have("GAWEAP") && tick - gaweapSoldTick > 80) w.push_back("GAWEAP");
            if (!haveRadar()) w.push_back(radarType());
            if (refs < 2 && tnkd >= 1 && credits >= 2000) w.push_back("GAREFN");
            if (!noTech && !have("GATECH") && refs >= 2 && credits >= 2200) w.push_back("GATECH");
            if (!noTech && !have("GAOREP") && have("GATECH") && refs >= 2 && credits >= 3500)
                w.push_back("GAOREP");
        }
        return w;
    };

    auto chooseBuilding = [&]() -> std::string {
        std::string out;
        auto tryType = [&](const std::string& t) -> int {
            const auto bit = blockedUntil.find(t);
            if (bit != blockedUntil.end() && tick < bit->second) return 0;
            if (!findProduce("building", t)) return 0;
            if (!canAfford(t)) return -1;
            out = t;
            return 1;
        };
        if (haveEco && powerOut < powerDrain + 10 && cntBld("GAPOWR") < 8) {
            const int r = tryType("GAPOWR");
            if (r == 1) return out;
            if (r == -1) return "";
        }
        for (const std::string& t : wantedBuildings()) {
            if (t == "GAPOWR") {
                const int r = tryType(t);
                if (r == 1) return out;
                if (r == -1) return "";
                continue;
            }
            const int pd = powerOf(t);
            if (pd < 0 && haveEco && powerOut - powerDrain < (-pd) + 10 &&
                cntBld("GAPOWR") < 8) {
                const int rp = tryType("GAPOWR");
                if (rp == 1) return out;
                if (rp == -1) return "";
            }
            const int r = tryType(t);
            if (r == 1) return out;
            if (r == -1) return "";
        }
        if (haveEco && powerOut - powerDrain < 40 && cntBld("GAPOWR") < 8) {
            const int rp = tryType("GAPOWR");
            if (rp == 1) return out;
        }
        return "";
    };

    const Value* pb = prodCat("building");
    const bool buildingReady = pb && pb->operator[]("state").string() == "ready";
    if (buildingReady) {
        const std::string rt(pb->operator[]("type").string());
        bool hasPlace = false;
        for (const Value* a : candPlace) {
            if ((*a)["type"].string() == rt) {
                hasPlace = true;
                break;
            }
        }
        if (hasPlace) {
            readyStall = 0;
            readyType.clear();
        } else {
            if (readyType == rt)
                ++readyStall;
            else {
                readyType = rt;
                readyStall = 1;
            }
            if (readyStall > 160 && !book.lanes.count("building")) {
                for (const Value* a : candCancel) {
                    const auto c = (*a)["category"].string();
                    if (!c.empty() && c != "building") continue;
                    const auto ty = (*a)["type"].string();
                    if (!ty.empty() && ty != rt) continue;
                    if (book.push(std::string((*a)["id"].string()), {}, "building")) {
                        readyStall = 0;
                        readyType.clear();
                        if (rt == "GAYARD") {
                            ++shipyardFailures;
                            if (shipyardFailures >= 3) shipyardFailed = true;
                            blockedUntil[rt] = tick + 80;
                        } else {
                            blockedUntil[rt] = tick + 300;
                        }
                        break;
                    }
                }
            }
        }
    } else {
        readyStall = 0;
        readyType.clear();
    }

    if (!book.lanes.count("building") && !prodCat("building")) {
        const std::string want = chooseBuilding();
        if (!want.empty()) {
            const Value* c = findProduce("building", want);
            if (c && canAfford(want)) {
                std::string lane((*c)["category"].string());
                if (lane.empty()) lane = "building";
                if (book.push(std::string((*c)["id"].string()), {}, lane))
                    planned += priceOf(cache, want);
            }
        }
    }

    if (!book.lanes.count("defense") && !prodCat("defense") &&
        (enemyNearBase || (tick > 1200 && combatVeh >= 1))) {
        const int pill = cntBld("GAPILL");
        const int pillTarget = mega ? 2 : 3;
        const Value* defense = pill < pillTarget ? findProduce("defense", "GAPILL") : nullptr;
        if (!defense && enemyAir > 0) defense = findProduce("defense", "NASAM");
        if (defense) {
            const std::string dtype((*defense)["type"].string());
            if (canAfford(dtype, 300)) {
                const std::string lane((*defense)["category"].string());
                if (book.push(std::string((*defense)["id"].string()), {}, lane))
                    planned += priceOf(cache, dtype);
            }
        }
    }

    auto produceUnit = [&](const std::string& cat, const std::string& type) -> bool {
        if (book.lanes.count(cat)) return false;
        if (prodCat(cat)) return false;
        const Value* c = findProduce(cat, type);
        if (!c) return false;
        if (!canAfford(type)) return false;
        std::string lane((*c)["category"].string());
        if (lane.empty()) lane = cat;
        if (lane != cat && book.lanes.count(lane)) return false;
        if (!book.push(std::string((*c)["id"].string()), {}, lane)) return false;
        if (type == "ENGINEER") ++engineersOrdered;
        planned += priceOf(cache, type);
        return true;
    };

    if (!book.lanes.count("vehicle") && !prodCat("vehicle")) {
        std::string want;
        if (!mega && refs > 0 && harvesters < refs && offered("vehicle", "CMIN") &&
            canAfford("CMIN"))
            want = "CMIN";
        if (want.empty() && !mega && refs >= 2 && harvesters < refs + 1 && combatVeh >= 2 &&
            credits >= 3000 && offered("vehicle", "CMIN") && canAfford("CMIN", 500))
            want = "CMIN";
        if (want.empty()) {
            int maxVeh = 32;
            if (mega)
                maxVeh = (ownOil == 0) ? 5 : std::min(18, 6 + 3 * ownOil);
            else if (naval)
                maxVeh = 16;
            if (combatVeh < maxVeh) {
                const bool tnkdOff = offered("vehicle", "TNKD");
                const bool fvOff = offered("vehicle", "FV");
                const bool mtnkOff = offered("vehicle", "MTNK");
                const bool srefOff = offered("vehicle", "SREF");
                const int sref = cntUnit("SREF");
                const bool enemyPressure = (enemyInf >= 3 || enemyAir > 0);
                const int fvTarget = std::max(1, std::min(4, (tnkd + 2) / 3 + (enemyAir > 0 ? 1 : 0)));
                if (fv < fvTarget && fvOff && tnkd >= 1) {
                    want = "FV";
                } else if (srefOff && sref < std::min(8, combatVeh / 4) && combatVeh >= 4) {
                    want = "SREF";
                } else if (tnkdOff && (mtnk >= tnkd || !mtnkOff || naval)) {
                    want = "TNKD";
                } else if (mtnkOff && !naval) {
                    want = "MTNK";
                } else if (tnkdOff) {
                    want = "TNKD";
                } else if (fvOff && enemyPressure) {
                    want = "FV";
                } else if (srefOff) {
                    want = "SREF";
                } else if (mtnkOff) {
                    want = "MTNK";
                } else if (fvOff) {
                    want = "FV";
                }
            }
        }
        if (!want.empty()) produceUnit("vehicle", want);
    }

    if (!book.lanes.count("infantry") && !prodCat("infantry")) {
        std::string want;
        int desiredEng = 0;
        if (mega) {
            desiredEng = ownOil == 0 ? std::min(2, knownOil) : std::min(3, ownOil + 1);
        } else if (meat) {
            desiredEng = (combatVeh >= 5 && refs >= 2) ? 1 : 0;
        } else {
            desiredEng = (combatVeh >= 4 && knownOil > 0) ? 1 : 0;
        }
        if (engineer + engineersOrdered < desiredEng + (mega && ownOil > 0 ? 1 : 0) && offered("infantry", "ENGINEER") &&
            canAfford("ENGINEER"))
            want = "ENGINEER";
        if (want.empty()) {
            int ggiTarget = 4;
            if (mega)
                ggiTarget = (ownOil >= 1 ? 3 : 1) + (enemyInf >= 2 ? 1 : 0);
            else if (meat)
                ggiTarget = 4 + (enemyInf >= 4 ? 2 : 0);
            else if (naval)
                ggiTarget = 3;
            if (enemyAir > 0) ggiTarget += 2;
            ggiTarget = std::min(ggiTarget, 10);
            const int earlyCap = meat ? 3 : 2;
            if (combatVeh == 0 && ggi >= earlyCap) ggiTarget = 0;
            if (ggi < ggiTarget && offered("infantry", "GGI") && canAfford("GGI"))
                want = "GGI";
        }
        if (!want.empty()) produceUnit("infantry", want);
    }

    if (!book.lanes.count("aircraft") && !prodCat("aircraft")) {
        if (offered("aircraft", "ORCA")) {
            int target = 0;
            if (mega)
                target = (ownOil >= 1)
                             ? std::min(3, 1 + ownOil)
                             : ((!waterNearBase || shipyardFailed) ? 1 : 0);
            else if (naval || meat)
                target = 0;
            else
                target = (tnkd >= 3 && credits >= 3500) ? 4 : 2;
            if (orca < target && combatVeh >= 5) {
                if (canAfford("ORCA", (mega && ownOil == 0) ? 0 : (mega ? 300 : 0)))
                    produceUnit("aircraft", "ORCA");
            }
        }
    }

    if (!book.lanes.count("naval") && !prodCat("naval") && cntBld("GAYARD") > 0) {
        const int maxShips = naval ? 10 : (mega ? 6 : 8);
        if (totalShips < maxShips) {
            std::string want;
            const bool destOff = offered("naval", "DEST");
            const bool aegisOff = offered("naval", "AEGIS");
            const bool carrierOff = offered("naval", "CARRIER");
            const bool landingOff = offered("naval", "LCRF") || offered("naval", "SAPC");
            if (landingOff && totalShips >= 1 && landing < (totalShips >= 5 ? 2 : 1))
                want = offered("naval", "LCRF") ? "LCRF" : "SAPC";
            if (want.empty() && carrierOff && totalShips >= 4 && carrier == 0 && credits >= 2400)
                want = "CARRIER";
            else if (want.empty() && carrierOff && totalShips >= 6 && carrier < 2 && credits >= 2800)
                want = "CARRIER";
            if (want.empty()) {
                if (totalShips <= 1) {
                    want = destOff ? "DEST" : (aegisOff ? "AEGIS" : "");
                } else {
                    bool wantAegis = (dest >= aegis * 2 + 1) ||
                                     (enemyAir > 0 && aegis <= dest / 2);
                    if (enemyNav > 0 && dest <= aegis) wantAegis = false;
                    if (wantAegis)
                        want = aegisOff ? "AEGIS" : (destOff ? "DEST" : "");
                    else
                        want = destOff ? "DEST" : (aegisOff ? "AEGIS" : "");
                }
            }
            if (!want.empty() && canAfford(want)) produceUnit("naval", want);
        }
    }

    std::unordered_map<std::string, const Value*> capPick;
    std::unordered_map<std::string, double> capScore;
    for (const Value* a : candCapture) {
        const std::string actor((*a)["unit"].string());
        if (actor.empty() || book.actors.count(actor)) continue;
        const std::string target((*a)["target"].string());
        const auto uit = unitById.find(actor);
        if (uit == unitById.end()) continue;
        const int ax = static_cast<int>(uit->second->operator[]("x").integer(0));
        const int ay = static_cast<int>(uit->second->operator[]("y").integer(0));
        double sc = 100.0;
        const auto nit = neutralById.find(target);
        if (nit != neutralById.end()) {
            const int tx = static_cast<int>(nit->second->operator[]("x").integer(0));
            const int ty = static_cast<int>(nit->second->operator[]("y").integer(0));
            if (manhattan(ax, ay, tx, ty) > (mega ? 45 : 18)) continue;
            sc = (nit->second->operator[]("type").string() == "CAOILD") ? 1000.0 : 500.0;
        } else {
            continue;
        }
        const auto it = capPick.find(actor);
        if (it == capPick.end() || sc > capScore[actor]) {
            capPick[actor] = a;
            capScore[actor] = sc;
        }
    }
    for (auto& kv : capPick) {
        const Value* a = kv.second;
        const std::string actor((*a)["unit"].string());
        book.push(std::string((*a)["id"].string()), actor, {});
    }

    for (const Value* a : candEngRepair) {
        const std::string actor((*a)["unit"].string());
        const std::string target((*a)["target"].string());
        if (actor.empty() || book.actors.count(actor)) continue;
        const auto bit = bldById.find(target);
        if (bit == bldById.end()) continue;
        const long long h = bit->second->operator[]("health").integer(100);
        if (h > 0 && h <= 75 && credits >= 100)
            book.push(std::string((*a)["id"].string()), actor, {});
    }

    struct Rep {
        const Value* a;
        int prio;
        int h;
    };
    std::vector<Rep> reps;
    for (const Value* a : candRepair) {
        const std::string actor((*a)["unit"].string());
        if (actor.empty() || book.actors.count(actor)) continue;
        const auto bit = bldById.find(actor);
        if (bit == bldById.end()) continue;
        const Value& b = *bit->second;
        const auto t = b["type"].string();
        const long long h = b["health"].integer(100);
        const int thresh = (t == "GACNST" || t == "GAWEAP" || t == "GAREFN" ||
                            t == "GAAIRC" || t == "GAYARD")
                               ? 85
                               : 70;
        if (h <= 0 || h > thresh || credits < 150) continue;
        int prio = 20;
        if (t == "GACNST")
            prio = 100;
        else if (t == "GAREFN")
            prio = 80;
        else if (t == "GAWEAP")
            prio = 70;
        else if (t == "GAAIRC")
            prio = 60;
        else if (t == "GAYARD")
            prio = 55;
        else if (t == "GAPOWR")
            prio = 50;
        reps.push_back({a, prio, static_cast<int>(h)});
    }
    std::sort(reps.begin(), reps.end(), [](const Rep& x, const Rep& y) {
        if (x.h != y.h) return x.h < y.h;
        return x.prio > y.prio;
    });
    int repN = 0;
    for (const Rep& r : reps) {
        if (repN >= 3) break;
        const std::string actor((*r.a)["unit"].string());
        if (book.push(std::string((*r.a)["id"].string()), actor, {})) ++repN;
    }

    for (const Value* a : candHarvest) {
        const std::string actor((*a)["unit"].string());
        if (actor.empty() || book.actors.count(actor)) continue;
        const auto uit = unitById.find(actor);
        if (uit == unitById.end()) continue;
        const Value& u = *uit->second;
        const long long cargo = u["cargo"].integer(-1);
        const int ux = static_cast<int>(u["x"].integer(0));
        const int uy = static_cast<int>(u["y"].integer(0));
        HarvMemo& hm = harvMemo[actor];
        if (cargo > 0) {
            hm.idle = 0;
            hm.lastX = ux;
            hm.lastY = uy;
            hm.lastCargo = cargo;
            continue;
        }
        if (hm.lastX == ux && hm.lastY == uy)
            ++hm.idle;
        else {
            hm.idle = 0;
            hm.lastX = ux;
            hm.lastY = uy;
        }
        const bool unloaded = (hm.lastCargo > 0 && cargo < hm.lastCargo);
        hm.lastCargo = cargo;
        const bool firstOrder = (hm.lastTick < 0);
        const bool retry = (hm.idle >= 30 && tick - hm.lastTick >= 40);
        if (firstOrder || retry || unloaded) {
            if (book.push(std::string((*a)["id"].string()), actor, {})) {
                hm.lastTick = tick;
                hm.idle = 0;
            }
        }
    }

    auto roleScore = [&](std::string_view atype, bool actorBld, const std::string& tcat,
                         std::string_view ttype) -> double {
        (void)ttype;
        if (actorBld) {
            if (tcat == "aircraft") return 80;
            if (tcat == "infantry") return 70;
            if (tcat == "vehicle") return 60;
            if (tcat == "building") return 50;
            if (tcat == "naval") return 40;
            return 50;
        }
        if (atype == "TNKD") {
            if (tcat == "vehicle" || tcat == "naval") return 100;
            if (tcat == "infantry") return 1;
            if (tcat == "building") return 0;
            if (tcat == "aircraft") return 0;
            return 40;
        }
        if (atype == "FV") {
            if (tcat == "aircraft") return 100;
            if (tcat == "infantry") return 90;
            if (tcat == "vehicle") return 60;
            if (tcat == "building") return 35;
            if (tcat == "naval") return 25;
            return 50;
        }
        if (atype == "GGI") {
            if (tcat == "infantry") return 100;
            if (tcat == "aircraft") return 85;
            if (tcat == "vehicle") return 20;
            if (tcat == "building") return 15;
            if (tcat == "naval") return 10;
            return 30;
        }
        if (atype == "MTNK") {
            if (tcat == "vehicle") return 90;
            if (tcat == "building") return 80;
            if (tcat == "infantry") return 60;
            if (tcat == "aircraft") return 0;
            if (tcat == "naval") return 30;
            return 50;
        }
        if (atype == "ORCA") {
            if (tcat == "building") return 95;
            if (tcat == "vehicle") return 80;
            if (tcat == "infantry") return 60;
            if (tcat == "naval") return 55;
            if (tcat == "aircraft") return 0;
            return 50;
        }
        if (atype == "DEST") {
            if (tcat == "naval") return 100;
            if (tcat == "building") return 70;
            if (tcat == "vehicle") return 50;
            if (tcat == "infantry") return 40;
            if (tcat == "aircraft") return 0;
            return 50;
        }
        if (atype == "AEGIS") {
            if (tcat == "aircraft") return 100;
            return -1;
        }
        if (atype == "CARRIER") {
            if (tcat == "building") return 85;
            if (tcat == "vehicle") return 70;
            if (tcat == "naval") return 60;
            if (tcat == "infantry") return 50;
            if (tcat == "aircraft") return 0;
            return 50;
        }
        if (tcat == "aircraft") return 70;
        if (tcat == "vehicle") return 70;
        if (tcat == "infantry") return 60;
        if (tcat == "building") return 50;
        if (tcat == "naval") return 40;
        return 50;
    };
    auto targetBonus = [&](const Value& tv, int tx, int ty, int ax, int ay) -> double {
        double b = 0.0;
        const long long h = tv["health"].integer(-1);
        if (h >= 0) b += (100 - std::clamp<long long>(h, 0, 100)) * 0.3;
        const auto tt = tv["type"].string();
        if (tt == "GACNST" || tt == "NACNST" || tt == "YACNST")
            b += 60;
        else if (tt == "GAREFN" || tt == "GAWEAP" || tt == "GAYARD" || tt == "GAAIRC" ||
                 tt == "GATECH" || tt == "GAOREP")
            b += 35;
        else if (tt == "NAWEAP" || tt == "NAREFN" || tt == "NARADR" || tt == "NATECH" ||
                 tt == "NAYARD")
            b += 35;
        else if (tt == "GAPOWR" || tt == "GAPILE")
            b += 10;
        else if (isHarvester(tt))
            b += 30;
        else if (isEngineer(tt))
            b += 15;
        if (manhattan(tx, ty, baseX, baseY) <= 24) b += 70;
        b -= manhattan(ax, ay, tx, ty) * 0.8;
        return b;
    };

    struct AtkPick {
        const Value* a = nullptr;
        double sc = -1e18;
    };
    std::unordered_map<std::string, AtkPick> atkPick;
    for (const Value* a : candAttack) {
        const std::string actor((*a)["unit"].string());
        if (actor.empty() || book.actors.count(actor)) continue;
        const std::string target((*a)["target"].string());
        const auto eit = enemyById.find(target);
        if (eit == enemyById.end()) continue;
        const Value& tv = *eit->second;
        const Value* av = nullptr;
        bool actorBld = false;
        const auto uit = unitById.find(actor);
        if (uit != unitById.end()) {
            av = uit->second;
        } else {
            const auto bit = bldById.find(actor);
            if (bit != bldById.end()) {
                av = bit->second;
                actorBld = true;
            }
        }
        if (!av) continue;
        const std::string atype(av->operator[]("type").string());
        const std::string tcat = objCategory(tv);
        const int ax = static_cast<int>(av->operator[]("x").integer(0));
        const int ay = static_cast<int>(av->operator[]("y").integer(0));
        const int tx = static_cast<int>(tv["x"].integer(0));
        const int ty = static_cast<int>(tv["y"].integer(0));
        const double rs = roleScore(atype, actorBld, tcat, tv["type"].string());
        if (rs <= 0) continue;
        if (atype == "TNKD" && rs <= 1) continue;
        const double sc = rs + targetBonus(tv, tx, ty, ax, ay);
        const auto it = atkPick.find(actor);
        if (it == atkPick.end() || sc > it->second.sc)
            atkPick[actor] = AtkPick{a, sc};
    }
    for (auto& kv : atkPick) {
        const Value* a = kv.second.a;
        const std::string actor((*a)["unit"].string());
        book.push(std::string((*a)["id"].string()), actor, {});
    }

    auto passKind = [](int k, int domain, bool relaxed) -> bool {
        if (k < 0 || k > 11) return false;
        if (domain == 2) return true;
        if (domain == 1) return k == 2;
        if (k == 0 || k == 1 || k == 5 || k == 7) return true;
        return relaxed && k != 2;
    };
    auto gridAt = [&](int x, int y) -> int {
        if (x < 0 || x >= kSide || y < 0 || y >= kSide) return -1;
        const int k = grid[cellIndex(x, y)];
        return k == 255 ? -1 : k;
    };

    bool listsBuilt = false;
    std::vector<int> landCells, landRelaxedCells, waterCells, allCells;
    auto ensureLists = [&]() {
        if (listsBuilt) return;
        listsBuilt = true;
        for (int y = 0; y < kSide; ++y) {
            for (int x = 0; x < kSide; ++x) {
                const int k = grid[y * kSide + x];
                if (k == 255) continue;
                const int idx = y * kSide + x;
                allCells.push_back(idx);
                if (k == 0 || k == 1 || k == 5 || k == 7)
                    landCells.push_back(idx);
                else if (k == 2)
                    waterCells.push_back(idx);
                else
                    landRelaxedCells.push_back(idx);
            }
        }
    };

    auto resolveCell = [&](int tx, int ty, int domain) -> std::pair<int, int> {
        tx = std::clamp(tx, 0, kSide - 1);
        ty = std::clamp(ty, 0, kSide - 1);
        for (int pass = 0; pass < 2; ++pass) {
            const bool relaxed = (pass == 1);
            if (pass == 1 && domain != 0) break;
            for (int r = 0; r <= 10; ++r) {
                int bestX = -1, bestY = -1, bestD = INT_MAX;
                for (int y = ty - r; y <= ty + r; ++y) {
                    for (int x = tx - r; x <= tx + r; ++x) {
                        if (x < 0 || x >= kSide || y < 0 || y >= kSide) continue;
                        if (r > 0 && std::max(std::abs(x - tx), std::abs(y - ty)) != r) continue;
                        const int k = gridAt(x, y);
                        if (k < 0) continue;
                        if (!passKind(k, domain, relaxed)) continue;
                        const int d = dist2(x, y, tx, ty);
                        if (d < bestD) {
                            bestD = d;
                            bestX = x;
                            bestY = y;
                        }
                    }
                }
                if (bestX >= 0) return {bestX, bestY};
            }
        }
        ensureLists();
        const std::vector<int>* lists[3] = {nullptr, nullptr, nullptr};
        if (domain == 1) {
            lists[0] = &waterCells;
        } else if (domain == 0) {
            lists[0] = &landCells;
            lists[1] = &landRelaxedCells;
        } else {
            lists[0] = &allCells;
        }
        for (int li = 0; li < 3; ++li) {
            if (!lists[li]) continue;
            int bestX = -1, bestY = -1, bestD = INT_MAX;
            for (int idx : *lists[li]) {
                const int x = idx % kSide;
                const int y = idx / kSide;
                const int d = dist2(x, y, tx, ty);
                if (d < bestD) {
                    bestD = d;
                    bestX = x;
                    bestY = y;
                }
            }
            if (bestX >= 0) return {bestX, bestY};
        }
        return {tx, ty};
    };

    auto visibleTarget = [&](int tx, int ty, int domain, int ux, int uy) -> std::pair<int, int> {
        int bestX = -1, bestY = -1, bestD = INT_MAX;
        for (const Value& tile : terrain) {
            const int x = static_cast<int>(tile["x"].integer(-1));
            const int y = static_cast<int>(tile["y"].integer(-1));
            const int k = static_cast<int>(tile["kind"].integer(-1));
            if (x < 0 || y < 0 || x >= kSide || y >= kSide) continue;
            if (x == ux && y == uy) continue;
            if (passKind(k, domain, false)) {
                const int d = dist2(x, y, tx, ty);
                if (d < bestD) {
                    bestD = d;
                    bestX = x;
                    bestY = y;
                }
            }
        }
        if (bestX >= 0 && bestX == ux && bestY == uy) {
            for (const Value& tile : terrain) {
                const int x = static_cast<int>(tile["x"].integer(-1));
                const int y = static_cast<int>(tile["y"].integer(-1));
                const int k = static_cast<int>(tile["kind"].integer(-1));
                if (x == ux && y == uy) continue;
                if (x < 0 || y < 0 || x >= kSide || y >= kSide) continue;
                if (passKind(k, domain, false)) {
                    const int d = dist2(x, y, tx, ty);
                    if (d < bestD) {
                        bestD = d;
                        bestX = x;
                        bestY = y;
                    }
                }
            }
        }
        if (bestX >= 0 && bestX == ux && bestY == uy) return {-1, -1};
        return {bestX, bestY};
    };

    auto isFrontierCell = [&](int x, int y) -> bool {
        for (int dy = -1; dy <= 1; ++dy) {
            for (int dx = -1; dx <= 1; ++dx) {
                if (dx == 0 && dy == 0) continue;
                const int nx = x + dx, ny = y + dy;
                if (nx < 0 || nx >= kSide || ny < 0 || ny >= kSide) continue;
                if (grid[ny * kSide + nx] == 255) return true;
            }
        }
        return false;
    };
    auto mirrorTarget = [&]() -> std::pair<int, int> {
        if (expMaxX - expMinX < 24 || expMaxY - expMinY < 24) return {-1, -1};
        const int mx = expMinX + expMaxX - baseX;
        const int my = expMinY + expMaxY - baseY;
        if (mx < 0 || mx >= kSide || my < 0 || my >= kSide) return {-1, -1};
        if (manhattan(mx, my, baseX, baseY) < 20) return {-1, -1};
        return {mx, my};
    };
    auto pickReachableFrontier = [&](int sx, int sy, int domain, int ex, int ey,
                                     bool farFromBase, int targetX,
                                     int targetY) -> std::pair<int, int> {
        if (sx < 0 || sx >= kSide || sy < 0 || sy >= kSide) return {-1, -1};
        const int sk = gridAt(sx, sy);
        if (sk < 0 || !passKind(sk, domain, false)) return {-1, -1};
        if (++bfsStamp <= 0 || bfsStamp == INT_MAX) {
            std::fill(bfsSeen.begin(), bfsSeen.end(), 0);
            bfsStamp = 1;
        }
        const int stamp = bfsStamp;
        std::vector<int> q;
        q.reserve(2048);
        const int startIdx = cellIndex(sx, sy);
        bfsSeen[startIdx] = stamp;
        q.push_back(startIdx);
        int bestX = -1, bestY = -1;
        long long bestScore = LLONG_MIN;
        const int farWeight = farFromBase ? 40 : 10;
        for (std::size_t qi = 0; qi < q.size(); ++qi) {
            const int idx = q[qi];
            const int x = idx % kSide;
            const int y = idx / kSide;
            const int k = grid[idx];
            bool unknownNb = false;
            for (int dy = -1; dy <= 1 && !unknownNb; ++dy) {
                for (int dx = -1; dx <= 1; ++dx) {
                    if (dx == 0 && dy == 0) continue;
                    const int nx = x + dx, ny = y + dy;
                    if (nx < 0 || nx >= kSide || ny < 0 || ny >= kSide) continue;
                    if (grid[ny * kSide + nx] == 255) {
                        unknownNb = true;
                        break;
                    }
                }
            }
            if (unknownNb && passKind(k, domain, false) && !(x == ex && y == ey) &&
                !(x == sx && y == sy)) {
                long long sc = static_cast<long long>(manhattan(baseX, baseY, x, y)) * farWeight -
                               static_cast<long long>(manhattan(sx, sy, x, y)) * 2LL;
                if (targetX >= 0 && targetY >= 0) {
                    sc = -static_cast<long long>(manhattan(x, y, targetX, targetY)) * 20LL -
                         static_cast<long long>(manhattan(sx, sy, x, y)) * 2LL;
                }
                if (sc > bestScore) {
                    bestScore = sc;
                    bestX = x;
                    bestY = y;
                }
            }
            const int dxs[4] = {1, -1, 0, 0};
            const int dys[4] = {0, 0, 1, -1};
            for (int d = 0; d < 4; ++d) {
                const int nx = x + dxs[d], ny = y + dys[d];
                if (nx < 0 || nx >= kSide || ny < 0 || ny >= kSide) continue;
                const int nidx = ny * kSide + nx;
                if (bfsSeen[nidx] == stamp) continue;
                const int nk = grid[nidx];
                if (nk == 255 || !passKind(nk, domain, false)) continue;
                bfsSeen[nidx] = stamp;
                q.push_back(nidx);
            }
        }
        return {bestX, bestY};
    };

    auto issueMove = [&](const Value& u, int rawTx, int rawTy, bool aggressive) -> bool {
        const std::string actor(u["id"].string());
        if (actor.empty() || book.actors.count(actor)) return false;
        const int ux = static_cast<int>(u["x"].integer(0));
        const int uy = static_cast<int>(u["y"].integer(0));
        const std::string ucat = objCategory(u);
        const int domain = (ucat == "naval") ? 1 : (ucat == "aircraft" ? 2 : 0);
        rawTx = std::clamp(rawTx, 0, kSide - 1);
        rawTy = std::clamp(rawTy, 0, kSide - 1);
        const bool canAttackMarch = hasCapability(u, "attack_march");
        const bool canMarch = hasCapability(u, "march");
        const bool marchCap = aggressive ? (canAttackMarch || canMarch) : (canMarch || canAttackMarch);
        auto mIt = memo.find(actor);
        int stuck = 0;
        bool localFallback = false;
        if (marchCap && mIt != memo.end()) {
            const bool moved = (ux != mIt->second.lastX || uy != mIt->second.lastY);
            const bool same = (mIt->second.tx == rawTx && mIt->second.ty == rawTy);
            if (!moved && tick - mIt->second.lastTick < 6) return false;
            if (same) {
                if (moved && tick - mIt->second.lastTick < 4) return false;
                if (!moved) {
                    if (tick - mIt->second.lastTick < 8) return false;
                    stuck = mIt->second.stuck + 1;
                    localFallback = true;
                }
            }
        }
        if (marchCap) {
            if (localFallback) {
                const Value* bestCand = nullptr;
                int bestD = INT_MAX;
                auto consider = [&](const std::vector<const Value*>& list) {
                    for (const Value* a : list) {
                        if ((*a)["unit"].string() != actor) continue;
                        const int x = static_cast<int>((*a)["x"].integer(-1));
                        const int y = static_cast<int>((*a)["y"].integer(-1));
                        if (x < 0 || y < 0) continue;
                        if (x == ux && y == uy) continue;
                        const int d = manhattan(x, y, ux, uy) * 1000 + manhattan(x, y, rawTx, rawTy);
                        if (d < bestD) {
                            bestD = d;
                            bestCand = a;
                        }
                    }
                };
                if (aggressive) {
                    consider(candAttackMove);
                    if (!bestCand) consider(candMove);
                } else {
                    consider(candMove);
                    if (!bestCand) consider(candAttackMove);
                }
                if (bestCand &&
                    book.push(std::string((*bestCand)["id"].string()), actor, {})) {
                    const int cx = static_cast<int>((*bestCand)["x"].integer(-1));
                    const int cy = static_cast<int>((*bestCand)["y"].integer(-1));
                    memo[actor] = MoveMemo{rawTx, rawTy, tick, ux, uy, stuck, cx, cy};
                    return true;
                }
            }
            const std::string capName =
                aggressive ? (canAttackMarch ? "attack_march" : "march")
                           : (canMarch ? "march" : "attack_march");
            int tx = rawTx;
            int ty = rawTy;
            const int gk = gridAt(rawTx, rawTy);
            const bool useRaw = (gk < 0 || passKind(gk, domain, false));
            if (!useRaw) {
                const auto p = resolveCell(rawTx, rawTy, domain);
                tx = p.first;
                ty = p.second;
            }
            if ((tx == ux && ty == uy) || stuck >= 1) {
                const auto p = pickReachableFrontier(ux, uy, domain, -1, -1, false, rawTx, rawTy);
                if (p.first >= 0) {
                    tx = p.first;
                    ty = p.second;
                }
            }
            const int tk = gridAt(tx, ty);
            if ((tx == ux && ty == uy) || (tk >= 0 && !passKind(tk, domain, false))) {
                memo[actor] = MoveMemo{rawTx, rawTy, tick, ux, uy, stuck, tx, ty};
                return false;
            }
            const std::string req =
                capName == "attack_march"
                    ? ra_arena::request::attack_march(tick, actor, tx, ty)
                    : ra_arena::request::march(tick, actor, tx, ty);
            if (book.push(req, actor, {})) {
                memo[actor] = MoveMemo{rawTx, rawTy, tick, ux, uy, stuck, tx, ty};
                return true;
            }
            return false;
        }
        const Value* bestCand = nullptr;
        int bestD = INT_MAX;
        auto consider = [&](const std::vector<const Value*>& list) {
            for (const Value* a : list) {
                if ((*a)["unit"].string() != actor) continue;
                const int x = static_cast<int>((*a)["x"].integer(-1));
                const int y = static_cast<int>((*a)["y"].integer(-1));
                if (x < 0 || y < 0) continue;
                if (x == ux && y == uy) continue;
                const int d = dist2(x, y, rawTx, rawTy);
                if (d < bestD) {
                    bestD = d;
                    bestCand = a;
                }
            }
        };
        if (aggressive) {
            consider(candAttackMove);
            if (!bestCand) consider(candMove);
        } else {
            consider(candMove);
            if (!bestCand) consider(candAttackMove);
        }
        if (bestCand) {
            if (book.push(std::string((*bestCand)["id"].string()), actor, {})) {
                const int cx = static_cast<int>((*bestCand)["x"].integer(-1));
                const int cy = static_cast<int>((*bestCand)["y"].integer(-1));
                memo[actor] = MoveMemo{rawTx, rawTy, tick, ux, uy, stuck, cx, cy};
                return true;
            }
            return false;
        }
        std::string capName;
        bool wantAttackMove = aggressive;
        if (wantAttackMove) {
            if (hasCapability(u, "attack_move"))
                capName = "attack_move";
            else if (hasCapability(u, "move")) {
                capName = "move";
                wantAttackMove = false;
            }
        } else {
            if (hasCapability(u, "move"))
                capName = "move";
            else if (hasCapability(u, "attack_move")) {
                capName = "attack_move";
                wantAttackMove = true;
            }
        }
        if (!capName.empty()) {
            const auto p = visibleTarget(rawTx, rawTy, domain, ux, uy);
            if (p.first >= 0) {
                const std::string req =
                    wantAttackMove
                        ? ra_arena::request::attack_move(tick, actor, p.first, p.second)
                        : ra_arena::request::move(tick, actor, p.first, p.second);
                if (book.push(req, actor, {})) {
                    memo[actor] = MoveMemo{rawTx, rawTy, tick, ux, uy, stuck, p.first, p.second};
                    return true;
                }
            }
        }
        return false;
    };

    auto stableExploreTarget = [&](const Value& u, int domain) -> std::pair<int, int> {
        const std::string actor(u["id"].string());
        const int ux = static_cast<int>(u["x"].integer(0));
        const int uy = static_cast<int>(u["y"].integer(0));
        const auto it = memo.find(actor);
        if (it != memo.end()) {
            const int ax = it->second.ax;
            const int ay = it->second.ay;
            if (ax >= 0 && manhattan(ux, uy, ax, ay) > 2 &&
                tick - it->second.lastTick < 120) {
                const int k = gridAt(ax, ay);
                if (k >= 0 && passKind(k, domain, false) && isFrontierCell(ax, ay))
                    return {ax, ay};
            }
        }
        const auto mt = mirrorTarget();
        if (mt.first >= 0) {
            auto p = pickReachableFrontier(ux, uy, domain, -1, -1, false, mt.first, mt.second);
            if (p.first >= 0) return p;
        }
        return pickReachableFrontier(ux, uy, domain, -1, -1, false, -1, -1);
    };
    auto globalExploreTarget = [&]() -> std::pair<int, int> {
        if (exploreX >= 0) {
            const int k = gridAt(exploreX, exploreY);
            if (k >= 0 && passKind(k, 0, false) && isFrontierCell(exploreX, exploreY) &&
                tick - exploreTick < 100)
                return {exploreX, exploreY};
        }
        std::pair<int, int> p{-1, -1};
        const auto mt = mirrorTarget();
        if (mt.first >= 0) {
            p = pickReachableFrontier(baseX, baseY, 0, -1, -1, true, mt.first, mt.second);
            if (p.first < 0)
                p = pickReachableFrontier(baseX, baseY, 2, -1, -1, true, mt.first, mt.second);
        }
        if (p.first < 0) p = pickReachableFrontier(baseX, baseY, 0, -1, -1, true, -1, -1);
        if (p.first < 0) p = pickReachableFrontier(baseX, baseY, 2, -1, -1, true, -1, -1);
        if (p.first >= 0) {
            exploreX = p.first;
            exploreY = p.second;
            exploreTick = tick;
        }
        return p;
    };

    const Value* gaweapB = nullptr;
    for (const Value& b : buildings) {
        if (b["type"].string() == "GAWEAP") {
            gaweapB = &b;
            break;
        }
    }
    if (gaweapB) {
        const int gx = static_cast<int>(gaweapB->operator[]("x").integer(0));
        const int gy = static_cast<int>(gaweapB->operator[]("y").integer(0));
        bool trapped = false;
        for (const Value& u : units) {
            const auto t = u["type"].string();
            if (!(t == "FV" || t == "TNKD" || t == "MTNK")) continue;
            const int ux = static_cast<int>(u["x"].integer(0));
            const int uy = static_cast<int>(u["y"].integer(0));
            const std::string id(u["id"].string());
            auto it = vehMemo.find(id);
            if (it != vehMemo.end() && it->second.x == ux && it->second.y == uy)
                ++it->second.still;
            else
                vehMemo[id] = VehMemo{ux, uy, 0};
            if (vehMemo[id].still >= 8 && std::abs(ux - (gx + 2)) <= 1 &&
                std::abs(uy - (gy + 1)) <= 1)
                trapped = true;
        }
    const bool batchReady = !prodCat("vehicle") && combatVeh >= 2;
        if (trapped && !enemyNearBase && batchReady) {
            const std::string gid(gaweapB->operator[]("id").string());
            if (!book.actors.count(gid)) {
                for (const Value& a : actions) {
                    if (a["kind"].string() == "sell" && a["unit"].string() == gid) {
                        if (book.push(std::string(a["id"].string()), gid, {})) {
                            gaweapSoldTick = tick;
                            vehMemo.clear();
                        }
                        break;
                    }
                }
            }
        }
    }

    std::unordered_set<int> assignedNeutral;
    for (const Value& u : units) {
        const std::string actor(u["id"].string());
        if (actor.empty() || book.actors.count(actor)) continue;
        if (!isEngineer(u["type"].string())) continue;
        const int ux = static_cast<int>(u["x"].integer(0));
        const int uy = static_cast<int>(u["y"].integer(0));
        int tx = -1, ty = -1;
        int bestPri = INT_MAX, bestD = INT_MAX, bestKey = -1;
        for (const auto& kv : neutrals) {
            if (assignedNeutral.count(kv.first)) continue;
            const int pri = (kv.second.type == "CAOILD") ? 0 : 1;
            const int d = manhattan(ux, uy, kv.second.x, kv.second.y);
            if (pri < bestPri || (pri == bestPri && d < bestD)) {
                bestPri = pri;
                bestD = d;
                tx = kv.second.x;
                ty = kv.second.y;
                bestKey = kv.first;
            }
        }
        if (bestKey >= 0) {
            assignedNeutral.insert(bestKey);
            if (!mega || combatVeh >= 1 || ggi >= 2 || tick > 500)
                issueMove(u, tx, ty, false);
            else if (manhattan(ux, uy, baseX, baseY) > 8)
                issueMove(u, baseX + 3, baseY + 3, false);
        } else if (mega && knownOil == 0 && ownOil == 0 && (combatVeh >= 2 || tick > 500)) {
            const auto sc = stableExploreTarget(u, 0);
            if (sc.first >= 0) issueMove(u, sc.first, sc.second, false);
        } else if (haveBase && manhattan(ux, uy, baseX, baseY) > 10) {
            issueMove(u, baseX, baseY, false);
        }
    }

    bool needScout = false;
    if (mega && knownOil == 0 && ownOil == 0) needScout = true;
    if (naval && !waterNearBase && !shipyardFailed && cntBld("GAYARD") == 0 && tick < 250)
        needScout = true;
    if (enemyBldgs.empty() && enemies.empty() && tick >= 20) needScout = true;
    if (needScout && !enemyNearBase && (combatVeh >= 2 || tick > 600)) {
        const Value* scout = nullptr;
        for (const Value& u : units) {
            const std::string actor(u["id"].string());
            if (actor.empty() || book.actors.count(actor)) continue;
            if (u["type"].string() == "FV") {
                scout = &u;
                break;
            }
        }
        if (!scout) {
            for (const Value& u : units) {
                const std::string actor(u["id"].string());
                if (actor.empty() || book.actors.count(actor)) continue;
                if (u["type"].string() == "GGI") {
                    scout = &u;
                    break;
                }
            }
        }
        if (scout) {
            const auto sc = stableExploreTarget(*scout, 0);
            if (sc.first >= 0) issueMove(*scout, sc.first, sc.second, false);
        }
    }

    int objX = baseX, objY = baseY;
    bool haveObj = false;
    const Value* bestVis = nullptr;
    double bestVisScore = -1e18;
    for (const Value& e : enemies) {
        const int ex = static_cast<int>(e["x"].integer(0));
        const int ey = static_cast<int>(e["y"].integer(0));
        double sc = 0.0;
        if (manhattan(ex, ey, baseX, baseY) <= 24) sc += 200.0;
        if (objCategory(e) == "building") sc += 50.0;
        sc -= manhattan(ex, ey, baseX, baseY) * 0.5;
        const auto et = e["type"].string();
        if (et == "GACNST" || et == "NACNST" || et == "YACNST")
            sc += 40.0;
        else if (isHarvester(et))
            sc += 30.0;
        else if (isEngineer(et))
            sc += 10.0;
        if (sc > bestVisScore) {
            bestVisScore = sc;
            bestVis = &e;
        }
    }
    if (bestVis) {
        objX = static_cast<int>(bestVis->operator[]("x").integer(baseX));
        objY = static_cast<int>(bestVis->operator[]("y").integer(baseY));
        haveObj = true;
    } else if (!enemyBldgs.empty()) {
        double best = 1e18;
        for (const auto& kv : enemyBldgs) {
            const double sc = manhattan(kv.second.x, kv.second.y, baseX, baseY);
            if (sc < best) {
                best = sc;
                objX = kv.second.x;
                objY = kv.second.y;
                haveObj = true;
            }
        }
    } else if (tick - lastEnemyTick < 500) {
        objX = lastEnemyX;
        objY = lastEnemyY;
        haveObj = true;
    } else if (!spawns.empty() && (combatVeh >= 2 || totalShips >= 1 || tick > 600)) {
        int nearestSpawnD = INT_MAX;
        for (const Value& u : units) {
            const auto ut = u["type"].string();
            if (ut != "TNKD" && ut != "MTNK" && ut != "FV" && ut != "SREF") continue;
            nearestSpawnD = std::min(nearestSpawnD,
                manhattan(static_cast<int>(u["x"].integer(0)), static_cast<int>(u["y"].integer(0)),
                          spawns[searchIndex].first, spawns[searchIndex].second));
        }
        if (nearestSpawnD <= 10 || tick - searchChanged > 1800) {
            searchIndex = (searchIndex + 1) % spawns.size();
            searchChanged = tick;
        }
        objX = spawns[searchIndex].first;
        objY = spawns[searchIndex].second;
        haveObj = true;
    }
    if (!haveObj) {
        const auto sc = globalExploreTarget();
        if (sc.first >= 0) {
            objX = sc.first;
            objY = sc.second;
            haveObj = true;
        }
    }
    if (!haveObj) {
        const Value& rally = view["rally"];
        if (rally.size() >= 2) {
            objX = static_cast<int>(rally[0].integer(baseX));
            objY = static_cast<int>(rally[1].integer(baseY));
        }
    }

    for (const Value& u : units) {
        const auto ut = u["type"].string();
        if (ut != "LCRF" && ut != "SAPC") continue;
        if (u["occupants"].integer(0) <= 0) continue;
        const std::string actor(u["id"].string());
        if (actor.empty() || book.actors.count(actor)) continue;
        const int ux = static_cast<int>(u["x"].integer(0));
        const int uy = static_cast<int>(u["y"].integer(0));
        bool nearLand = false;
        for (int dy = -3; dy <= 3 && !nearLand; ++dy)
            for (int dx = -3; dx <= 3; ++dx) {
                const int k = gridAt(ux + dx, uy + dy);
                if (k >= 0 && passKind(k, 0, false)) { nearLand = true; break; }
            }
        if (nearLand) {
            for (const Value& a : actions) {
                if (a["kind"].string() == "unload" && a["unit"].string() == actor) {
                    book.push(std::string(a["id"].string()), actor, {});
                    break;
                }
            }
        }
    }

    int ggiSeen = ggi;
    bool fvEscortDone = false;
    for (const Value& u : units) {
        const std::string actor(u["id"].string());
        if (actor.empty() || book.actors.count(actor)) continue;
        const std::string utype(u["type"].string());
        if (isMcu(utype) || isHarvester(utype) || isEngineer(utype)) continue;
        if ((utype == "TNKD" || utype == "MTNK" || utype == "FV" || utype == "SREF") &&
            landing > 0 && !enemyNearBase) {
            const int ux = static_cast<int>(u["x"].integer(0));
            const int uy = static_cast<int>(u["y"].integer(0));
            const Value* transport = nullptr;
            int bestD = INT_MAX;
            for (const Value& ship : units) {
                const auto st = ship["type"].string();
                if (st != "LCRF" && st != "SAPC") continue;
                const int ox = static_cast<int>(ship["x"].integer(0));
                const int oy = static_cast<int>(ship["y"].integer(0));
                const int d = manhattan(ux, uy, ox, oy);
                const int occ = ship["occupants"].integer(0);
                const int cap = ship["capacity"].integer(12);
                if (occ < cap && d < bestD) {
                    bestD = d;
                    transport = &ship;
                }
            }
            if (transport) {
                const std::string sid((*transport)["id"].string());
                if (bestD <= 3) {
                    bool boarded = false;
                    for (const Value* a : candBoard) {
                        if ((*a)["unit"].string() == actor && (*a)["target"].string() == sid) {
                            boarded = book.push(std::string((*a)["id"].string()), actor, {});
                            break;
                        }
                    }
                    if (boarded) continue;
                }
                if (bestD <= 20) {
                    issueMove(u, static_cast<int>((*transport)["x"].integer(0)),
                              static_cast<int>((*transport)["y"].integer(0)), false);
                    continue;
                }
            }
        }
        const std::string ucat = objCategory(u);
        if (!(ucat == "vehicle" || ucat == "infantry" || ucat == "aircraft" || ucat == "naval"))
            continue;
        const int ux = static_cast<int>(u["x"].integer(0));
        const int uy = static_cast<int>(u["y"].integer(0));
        int tx = objX, ty = objY;
        bool aggressive = true;
        if (utype == "AEGIS") {
            aggressive = false;
            int bx = -1, by = -1, bestD = INT_MAX;
            for (const Value& o : units) {
                if (o["type"].string() != "DEST") continue;
                const int ox = static_cast<int>(o["x"].integer(0));
                const int oy = static_cast<int>(o["y"].integer(0));
                const int d = manhattan(ux, uy, ox, oy);
                if (d < bestD) {
                    bestD = d;
                    bx = ox;
                    by = oy;
                }
            }
            if (bx >= 0) {
                tx = bx;
                ty = by;
            } else {
                tx = baseX;
                ty = baseY;
            }
        } else if (ucat == "naval") {
            if (enemyNav == 0 && enemies.empty() && enemyBldgs.empty()) {
                std::pair<int, int> wf{-1, -1};
                const auto mt = mirrorTarget();
                if (mt.first >= 0)
                    wf = pickReachableFrontier(ux, uy, 1, -1, -1, true, mt.first, mt.second);
                if (wf.first < 0) wf = stableExploreTarget(u, 1);
                if (wf.first >= 0) {
                    tx = wf.first;
                    ty = wf.second;
                }
            }
            if (enemyNav > 0) {
                int bx = -1, by = -1, bestD = INT_MAX;
                for (const Value& e : enemies) {
                    if (objCategory(e) != "naval") continue;
                    const int ex = static_cast<int>(e["x"].integer(0));
                    const int ey = static_cast<int>(e["y"].integer(0));
                    const int d = manhattan(ux, uy, ex, ey);
                    if (d < bestD) {
                        bestD = d;
                        bx = ex;
                        by = ey;
                    }
                }
                if (bx >= 0) {
                    tx = bx;
                    ty = by;
                }
            }
        } else if (utype == "GGI") {
            const bool sendAttack =
                (combatVeh >= 5 && tick > 2500 && (!enemyBldgs.empty() || enemyBld > 0 || tick > 180));
            if (enemyNearBase && nearEnemy) {
                tx = static_cast<int>(nearEnemy->operator[]("x").integer(baseX));
                ty = static_cast<int>(nearEnemy->operator[]("y").integer(baseY));
                aggressive = true;
            } else if (sendAttack && ggiSeen > 1) {
                --ggiSeen;
                tx = objX;
                ty = objY;
                aggressive = true;
            } else {
                if (manhattan(ux, uy, baseX, baseY) > 7) {
                    tx = baseX;
                    ty = baseY;
                    aggressive = false;
                } else {
                    continue;
                }
            }
        } else if (utype == "TNKD" || utype == "MTNK" || utype == "SREF") {
            if (!enemyNearBase && combatVeh < 5) {
                const int bd = manhattan(ux, uy, baseX, baseY);
                if (bd <= 9) continue;
                const unsigned h = std::hash<std::string>{}(actor);
                const int dx = static_cast<int>(h % 11) - 5;
                const int dy = static_cast<int>((h / 11) % 11) - 5;
                tx = baseX + dx;
                ty = baseY + dy;
                aggressive = false;
            }
        } else if (utype == "FV") {
            if (!enemyNearBase && combatVeh < 5) {
                if (manhattan(ux, uy, baseX, baseY) <= 9) continue;
                tx = baseX - 4;
                ty = baseY + 4;
                aggressive = false;
            }
            if (!fvEscortDone && knownOil > 0 && engineer > 0) {
                int bx = -1, by = -1, bestD = INT_MAX;
                for (const auto& kv : neutrals) {
                    if (kv.second.type != "CAOILD") continue;
                    const int d = manhattan(ux, uy, kv.second.x, kv.second.y);
                    if (d < bestD) {
                        bestD = d;
                        bx = kv.second.x;
                        by = kv.second.y;
                    }
                }
                if (bx >= 0) {
                    tx = bx;
                    ty = by;
                    fvEscortDone = true;
                }
            }
        }
        issueMove(u, tx, ty, aggressive);
    }

    for (auto it = memo.begin(); it != memo.end();) {
        if (tick - it->second.lastTick > 300)
            it = memo.erase(it);
        else
            ++it;
    }
    for (auto it = harvMemo.begin(); it != harvMemo.end();) {
        if (tick - it->second.lastTick > 400 && it->second.lastTick >= 0)
            it = harvMemo.erase(it);
        else
            ++it;
    }
    for (auto it = vehMemo.begin(); it != vehMemo.end();) {
        if (!unitById.count(it->first))
            it = vehMemo.erase(it);
        else
            ++it;
    }
    return book.orders;
}

}  // namespace

int main() {
    Brain brain;
    return ra_arena::run(
        [&](const Value& view) { return brain.decide(view); },
        {.name = "strike", .version = "1.0.0", .cache = &brain.cache, .match_info = true});
}
