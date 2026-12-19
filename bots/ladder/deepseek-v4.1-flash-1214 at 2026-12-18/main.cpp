// Raptor - RA Arena C++20 bot
#include "ra_arena_bot.hpp"
#include "data.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

using namespace ra_arena;

namespace {

// ---------------------------------------------------------------------------
// Static rules lookup
// ---------------------------------------------------------------------------
const data::TypeSpec* specOf(std::string_view code) {
    static const std::unordered_map<std::string_view, const data::TypeSpec*> table = [] {
        std::unordered_map<std::string_view, const data::TypeSpec*> m;
        for (const auto& t : data::kTypes) m.emplace(std::string_view(t.code), &t);
        return m;
    }();
    auto it = table.find(code);
    return it == table.end() ? nullptr : it->second;
}

bool endsWith(std::string_view s, std::string_view suf) {
    return s.size() >= suf.size() && s.substr(s.size() - suf.size()) == suf;
}
bool startsWith(std::string_view s, std::string_view pre) {
    return s.size() >= pre.size() && s.substr(0, pre.size()) == pre;
}

bool isMcv(std::string_view t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
bool isHarvester(std::string_view t) {
    if (t == "CMIN" || t == "HARV" || t == "SMIN") return true;
    auto* s = specOf(t); return s && s->harvester && s->cat == 'V';
}
bool isEngineer(std::string_view t) {
    if (t == "ENGINEER" || t == "SENGINEER" || t == "YENGINEER") return true;
    auto* s = specOf(t); return s && s->engineer;
}
bool isDog(std::string_view t) {
    return t == "ADOG" || t == "DOG" || t == "YADOG" || t == "YDOG";
}
bool isAttackAircraft(std::string_view t) {
    return t == "JUMPJET" || t == "DISK" || t == "ZEP" || t == "ORCA" ||
           t == "BEAGLE" || t == "BLACK_EAGLE" || t == "SHAD";
}
bool isPowerType(std::string_view t) {
    return t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR" || t == "NANRCT";
}
bool isRefineryType(std::string_view t) {
    return endsWith(t, "REFN");
}
bool isBarracksType(std::string_view t) {
    return endsWith(t, "PILE") || endsWith(t, "HAND") || t == "YABRCK";
}
bool isWarFactoryType(std::string_view t) {
    return endsWith(t, "WEAP");
}
bool isNavalYardType(std::string_view t) {
    return t == "GAYARD" || t == "NAYARD" || t == "YAYARD";
}
bool isRadarType(std::string_view t) {
    return t == "GAAIRC" || t == "AMRADR" || t == "NARADR" || t == "NAPSIS";
}
bool isLabType(std::string_view t) {
    return t == "GATECH" || t == "NATECH" || t == "YATECH";
}
bool isRepairType(std::string_view t) {
    return t == "GADEPT" || t == "NADEPT" || t == "YADEPT";
}
bool isConstructionYard(std::string_view t) {
    return t == "GACNST" || t == "NACNST" || t == "YACNST";
}
bool isSuperWeaponBuilding(std::string_view t) {
    return t == "GACSPH" || t == "GAWEAT" || t == "NAMISL" || t == "NAIRON" ||
           t == "NACLON" || t == "YAGNTC" || t == "YAPPET" || t == "NACLON";
}
bool isOffensiveSuperWeaponBuilding(std::string_view t) {
    return t == "GAWEAT" || t == "NAMISL" || t == "YAGNTC" || t == "YAPPET";
}
bool isTechPowerType(std::string_view t) { return t == "NANRCT" || t == "GAOREP" || t == "NAINDP"; }
bool isCapturableNeutralType(std::string_view t) {
    return t == "CAOILD" || t == "CAOUTP" || t == "CAPOWR" || t == "CAAIRP" ||
           t == "CAMACH" || t == "CATHOSP" || t == "CAHOSP" || t == "CASLAB";
}
bool isAADefenseType(std::string_view t) {
    return t == "NASAM" || t == "NAFLAK";
}
bool isBaseTowerType(std::string_view t) {
    return t == "ATESLA" || t == "TESLA" || t == "YAGGUN" || t == "GTGCAN" || t == "YAPSYT";
}
bool isGroundDefenseType(std::string_view t) {
    return t == "GAPILL" || t == "NALASR" || t == "YAGGUN" || t == "ATESLA" ||
           t == "TESLA" || t == "GTGCAN" || t == "YAPSYT";
}

// ---------------------------------------------------------------------------
// Parsed observation types
// ---------------------------------------------------------------------------
struct Unit {
    std::string id, type, category, owner, mode;
    int x = 0, y = 0, health = 100;
    int cargo = 0, occupants = 0, capacity = 0, veterancy = 0;
    bool has_caps = false;
    std::vector<std::string> caps;

    bool cap(std::string_view c) const {
        if (!has_caps) return false;
        for (const auto& s : caps) if (s == c) return true;
        return false;
    }
};

struct Act {
    std::string id, kind, unit, type, category, target;
    int x = -1, y = -1;
    bool has_xy = false;
};

struct Prod {
    std::string category, type, state;
    int progress = 0, queued = 0;
};

struct EnemyB {
    std::string type;
    int x = 0, y = 0;
    int health = 100;
    int lastFrame = 0;
    bool stale = false;
};

struct NeutralB {
    std::string type;
    int x = 0, y = 0;
    int health = 100;
    int lastFrame = 0;
    bool seen = false;
};

constexpr int GRID = 512;
constexpr int GCELLS = GRID * GRID;
constexpr int PASSABLE_UNKNOWN = -1;
constexpr int WATER_KIND = 2;

inline int cellIdx(int x, int y) { return y * GRID + x; }
inline bool validCell(int x, int y) { return x >= 0 && y >= 0 && x < GRID && y < GRID; }
inline int manhattan(int x1, int y1, int x2, int y2) { return std::abs(x1 - x2) + std::abs(y1 - y2); }
inline int cheb(int x1, int y1, int x2, int y2) {
    return std::max(std::abs(x1 - x2), std::abs(y1 - y2));
}

Unit parseUnit(const Value& v) {
    Unit u;
    u.id = std::string(v["id"].string());
    u.type = std::string(v["type"].string());
    u.category = std::string(v["category"].string());
    u.owner = std::string(v["owner"].string());
    u.mode = std::string(v["mode"].string());
    u.x = static_cast<int>(v["x"].integer(0));
    u.y = static_cast<int>(v["y"].integer(0));
    u.health = static_cast<int>(v["health"].integer(100));
    u.cargo = static_cast<int>(v["cargo"].integer(0));
    u.occupants = static_cast<int>(v["occupants"].integer(0));
    u.capacity = static_cast<int>(v["capacity"].integer(0));
    u.veterancy = static_cast<int>(v["veterancy"].integer(0));
    const Value& caps = v["capabilities"];
    if (caps.is_array()) {
        u.has_caps = true;
        u.caps.reserve(caps.size());
        for (const auto& c : caps.array()) u.caps.emplace_back(c.string());
    }
    return u;
}

std::vector<Unit> parseUnits(const Value& arr) {
    std::vector<Unit> out;
    if (!arr.is_array()) return out;
    out.reserve(arr.size());
    for (const auto& v : arr.array()) out.push_back(parseUnit(v));
    return out;
}

Act parseAct(const Value& v) {
    Act a;
    a.id = std::string(v["id"].string());
    a.kind = std::string(v["kind"].string());
    a.unit = std::string(v["unit"].string());
    a.type = std::string(v["type"].string());
    a.category = std::string(v["category"].string());
    a.target = std::string(v["target"].string());
    if (v["x"].is_number() && v["y"].is_number()) {
        a.x = static_cast<int>(v["x"].integer(-1));
        a.y = static_cast<int>(v["y"].integer(-1));
        a.has_xy = a.x >= 0 && a.y >= 0;
    }
    return a;
}

// ---------------------------------------------------------------------------
// Persistent world state
// ---------------------------------------------------------------------------
struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used_actor;
    std::unordered_set<std::string> used_lane;
    int cap = 128;

    bool actorFree(const std::string& actor) const {
        return actor.empty() || !used_actor.count(actor);
    }
    void markActor(const std::string& actor) { if (!actor.empty()) used_actor.insert(actor); }
    void markLane(const std::string& lane) { if (!lane.empty()) used_lane.insert(lane); }

    bool addAction(const Act& a, const std::string& actor, const std::string& lane) {
        if (a.id.empty() || static_cast<int>(orders.size()) >= cap) return false;
        if (!actorFree(actor)) return false;
        if (!lane.empty() && used_lane.count(lane)) return false;
        orders.push_back(a.id);
        markActor(actor);
        markLane(lane);
        return true;
    }
    bool addRequest(std::string req, const std::string& actor, const std::string& lane = {}) {
        if (req.empty() || static_cast<int>(orders.size()) >= cap) return false;
        if (!actorFree(actor)) return false;
        if (!lane.empty() && used_lane.count(lane)) return false;
        orders.push_back(std::move(req));
        markActor(actor);
        markLane(lane);
        return true;
    }
};

struct Bot {
    MatchCache cache;

    // persistent map memory
    std::vector<int8_t> baseKind;
    std::vector<int8_t> liveKind;
    std::vector<uint8_t> liveKindKnown;
    std::vector<uint8_t> liveBlocked;
    std::vector<uint8_t> seen;
    std::vector<uint8_t> visibleNow;
    std::vector<uint8_t> sampledNow;
    std::vector<int16_t> bfsDist;
    std::vector<int> exploredCells;
    struct ResInfo { uint8_t type = 2; int lastSeen = -100000; };
    std::unordered_map<int, ResInfo> resources; // 2 ore, 3 gem

    // persistent object memory
    std::unordered_map<int, EnemyB> enemyBld;
    std::unordered_map<int, NeutralB> neutralB;
    int lastEnemyAirFrame = -100000;
    int emptyEnemySteps = 0;
    int lastEnemySeenFrame = -1;
    int lastEnemyX = -1, lastEnemyY = -1;
    bool lastEnemyIsBuilding = false;

    // own base / opening info
    int startX = 0, startY = 0;
    bool haveStart = false;
    int side = -1;
    int family = 0; // 0 allied, 1 soviet, 2 yuri
    int mapW = 0, mapH = 0;
    bool hasDims = false;
    int rallyX = -1, rallyY = -1;

    // options
    bool hasMatchInfo = false;
    std::string modeId;
    bool optSuperWeapons = false;
    bool optShortGame = true;
    bool optBases = true;
    int optUnitCount = 0;
    int optStartingCredits = 10000;
    int competitorSeats = 2;

    // planning state
    int exploreDir = 0;
    int lastExploreChange = 0;
    int lastDirChangeFrame = 0;
    int lastScoutOrderFrame = -1000;
    int lastScoutUnitIdx = -1;
    std::string scoutOrderedTarget; // not by id
    int scoutTargetX = -1, scoutTargetY = -1;
    int lastProdCheckFrame = 0;
    std::unordered_map<std::string, int> unitLastOrderFrame;
    std::unordered_map<std::string, std::pair<int,int>> unitLastOrderTarget;
    std::unordered_map<std::string, std::string> unitLastOrderKind;
    std::unordered_map<std::string, std::string> unitLastAttackTarget;
    int exploreGoalX = -1, exploreGoalY = -1;
    bool exploreGoalValid = false;
    int exploreGoalFrame = -100000;
    int exploreGoalDir = 0;
    std::unordered_map<std::string, std::pair<int,int>> harvLastPos;
    std::unordered_map<std::string, int> harvLastCargo;
    std::unordered_map<std::string, int> harvProgressFrame;
    std::unordered_map<std::string, int> harvTargetCell;
    int lastRepairFrame = -1000;
    int lastSellFrame = -10000;
    int lastEngineerBuildFrame = -1000;
    std::string focusTargetId;
    int lastStageX = 0, lastStageY = 0;
    std::string scoutId;
    int lastScoutPosX = -1, lastScoutPosY = -1, lastScoutMoveFrame = -10000;
    int exploreRejectX = -1, exploreRejectY = -1;
    std::unordered_set<std::string> heldLanes;
    std::unordered_set<std::string> waveIds;
    bool attackCommitted = false;
    bool aggressiveEarly = false;
    int noEnemyBldVisibleSteps = 0;
    bool exploreBiasCenter = true;
    bool exploreTowardTarget = false;
    bool exploreUsePreferred = false;
    bool everSeenEnemyBld = false;
    int readyYardSinceFrame = -1;
    bool skipNavalYard = false;
    bool ignoreTreesForBfs = false;
    bool preferExploreFast = false;
    std::vector<uint8_t> treeBlockedOnly;
    int explorePreferredX = -1, explorePreferredY = -1;
    int exploreTowardX = -1, exploreTowardY = -1;
    struct ExpGoal { int x = -1, y = -1, frame = -10000; };
    std::unordered_map<std::string, ExpGoal> unitExploreGoals;
    int waveNumber = 0;

    Bot() : baseKind(GCELLS, PASSABLE_UNKNOWN), liveKind(GCELLS, PASSABLE_UNKNOWN),
            liveKindKnown(GCELLS, 0), liveBlocked(GCELLS, 0), treeBlockedOnly(GCELLS, 0), seen(GCELLS, 0),
            visibleNow(GCELLS, 0), sampledNow(GCELLS, 0), bfsDist(GCELLS, -1) {}

    // ------------------------------------------------------------------
    // Observation ingestion
    // ------------------------------------------------------------------
    void parseMatchInfo(const Value& view) {
        hasMatchInfo = cache.revision() > 0;
        if (!hasMatchInfo) return;
        const Value& info = cache.info();
        modeId = std::string(info["mode"]["id"].string());
        int w = static_cast<int>(info["map"]["width"].integer(0));
        int h = static_cast<int>(info["map"]["height"].integer(0));
        if (w > 0 && h > 0) { mapW = w; mapH = h; hasDims = true; }
        competitorSeats = static_cast<int>(info["competitorSeats"].integer(2));
        const Value& opts = info["currentOptions"];
        if (opts.is_object()) {
            optSuperWeapons = opts["superWeapons"].boolean(false);
            optShortGame = opts["shortGame"].boolean(true);
            optBases = opts["bases"].boolean(true);
            optUnitCount = static_cast<int>(opts["unitCount"].integer(0));
            optStartingCredits = static_cast<int>(opts["startingCredits"].integer(10000));
        }
        (void)view;
    }

    void updateTerrain(const Value& view, int frame) {
        std::fill(visibleNow.begin(), visibleNow.end(), 0);
        std::fill(sampledNow.begin(), sampledNow.end(), 0);
        const Value& et = view["exploredTerrain"];
        if (et.is_array()) {
            for (const auto& row : et.array()) {
                int y = static_cast<int>(row["y"].integer(-1));
                int x0 = static_cast<int>(row["x"].integer(-1));
                if (y < 0 || y >= GRID || x0 < 0 || x0 >= GRID) continue;
                std::string_view cells = row["cells"].string();
                for (size_t i = 0; i < cells.size(); ++i) {
                    int x = x0 + static_cast<int>(i);
                    if (x < 0 || x >= GRID) break;
                    char c = cells[i];
                    int kind = -1;
                    bool vis = false;
                    if (c >= 'g' && c <= 'r') { kind = c - 'g'; vis = true; }
                    else if (c >= '0' && c <= '9') { kind = c - '0'; vis = false; }
                    else if (c >= 'a' && c <= 'b') { kind = c - 'a' + 10; vis = false; }
                    else continue;
                    int idx = cellIdx(x, y);
                    if (baseKind[idx] == PASSABLE_UNKNOWN) exploredCells.push_back(idx);
                    baseKind[idx] = static_cast<int8_t>(kind);
                    seen[idx] = 1;
                    if (vis) visibleNow[idx] = 1;
                }
            }
        }
        const Value& terr = view["terrain"];
        if (terr.is_array()) {
            for (const auto& t : terr.array()) {
                int x = static_cast<int>(t["x"].integer(-1));
                int y = static_cast<int>(t["y"].integer(-1));
                if (!validCell(x, y)) continue;
                int kind = static_cast<int>(t["kind"].integer(-1));
                int idx = cellIdx(x, y);
                if (kind >= 0) {
                    sampledNow[idx] = 1;
                    liveKind[idx] = static_cast<int8_t>(kind);
                    liveKindKnown[idx] = 1;
                    bool kindOk = (kind == 0 || kind == 1 || kind == 4 || kind == 5 || kind == 7);
                    bool pass = kindOk;
                    std::string ovName = std::string(t["overlay"].string());
                    bool bridgeOv = (ovName.rfind("BRIDGE", 0) == 0 || ovName.rfind("RAILBRDG", 0) == 0 || ovName.rfind("LOBRDG", 0) == 0);
                    std::string objName = std::string(t["object"].string());
                    bool treeObj = (objName.rfind("TREE", 0) == 0 || objName.rfind("TIBTRE", 0) == 0);
                    bool overlayBlocks = !ovName.empty() && !bridgeOv;
                    bool otherObjBlocks = !objName.empty() && !treeObj;
                    if (!objName.empty() || overlayBlocks) pass = false;
                    liveBlocked[idx] = pass ? 0 : 1;
                    treeBlockedOnly[idx] = (kindOk && !overlayBlocks && !otherObjBlocks && !objName.empty() && treeObj) ? 1 : 0;
                }
                if (kind == 5) {
                    bool gems = t["gems"].boolean(false);
                    resources[idx] = ResInfo{static_cast<uint8_t>(gems ? 3 : 2), frame};
                } else {
                    auto it = resources.find(idx);
                    if (it != resources.end()) resources.erase(it);
                }
                // If exploredTerrain was absent, populate base knowledge from samples.
                if (!et.is_array() && kind >= 0) {
                    if (baseKind[idx] == PASSABLE_UNKNOWN) exploredCells.push_back(idx);
                    baseKind[idx] = static_cast<int8_t>(kind == 5 ? 0 : kind);
                    seen[idx] = 1;
                    visibleNow[idx] = 1;
                }
            }
        }
        (void)frame;
    }

    void updateObjects(const Value& view, const std::vector<Unit>& enemies,
                       const std::vector<Unit>& neutral, int frame) {
        std::unordered_set<int> curEnemyBld;
        for (const auto& e : enemies) {
            if (!validCell(e.x, e.y)) continue;
            auto* sp = specOf(e.type);
            bool isBld = e.category == "building" || (sp && sp->building);
            if (isBld) {
                int idx = cellIdx(e.x, e.y);
                curEnemyBld.insert(idx);
                EnemyB& b = enemyBld[idx];
                b.type = e.type; b.x = e.x; b.y = e.y; b.health = e.health;
                b.lastFrame = frame; b.stale = false;
            }
            if (isAttackAircraft(e.type) || (e.category == "aircraft" && e.type != "PDPLANE" && e.type != "SPYPLANE"))
                lastEnemyAirFrame = frame;
            updateLastEnemy(e, isBld, frame);
        }
        if (curEnemyBld.empty()) ++noEnemyBldVisibleSteps;
        else { noEnemyBldVisibleSteps = 0; everSeenEnemyBld = true; }
        // Erase remembered enemy buildings that are currently visible but absent.
        for (auto it = enemyBld.begin(); it != enemyBld.end(); ) {
            int idx = it->first;
            if (sampledNow[idx] && !curEnemyBld.count(idx)) it = enemyBld.erase(it);
            else ++it;
        }
        // Neutral buildings memory
        std::unordered_set<int> curNeutral;
        for (const auto& n : neutral) {
            if (!validCell(n.x, n.y)) continue;
            int idx = cellIdx(n.x, n.y);
            curNeutral.insert(idx);
            NeutralB& b = neutralB[idx];
            b.type = n.type; b.x = n.x; b.y = n.y; b.health = n.health;
            b.lastFrame = frame; b.seen = true;
        }
        for (auto it = neutralB.begin(); it != neutralB.end(); ) {
            int idx = it->first;
            if (sampledNow[idx] && !curNeutral.count(idx)) it = neutralB.erase(it);
            else ++it;
        }
        (void)view;
    }

    void updateLastEnemy(const Unit& e, bool isBld, int frame) {
        lastEnemySeenFrame = frame;
        lastEnemyX = e.x; lastEnemyY = e.y; lastEnemyIsBuilding = isBld;
    }

    void detectSide(const Value& view, const std::vector<Unit>& units,
                    const std::vector<Unit>& buildings) {
        if (side >= 0) return;
        const Value& players = view["players"];
        if (players.is_array()) {
            for (const auto& p : players.array()) {
                if (!p["own"].boolean(false)) continue;
                std::string c = std::string(p["country"].string());
                if (c == "Americans") side = 0;
                else if (c == "Alliance") side = 1;
                else if (c == "French") side = 2;
                else if (c == "Germans") side = 3;
                else if (c == "British") side = 4;
                else if (c == "Africans") side = 5;
                else if (c == "Arabs") side = 6;
                else if (c == "Confederation") side = 7;
                else if (c == "Russians") side = 8;
                else if (c == "YuriCountry") side = 9;
                if (side >= 0) break;
            }
        }
        if (side < 0) {
            auto check = [&](const std::string& t) {
                if (t.empty()) return -1;
                if (startsWith(t, "GA") || t == "AMCV" || t == "AMRADR") return 0;
                if (startsWith(t, "NA") || t == "SMCV") return 1;
                if (startsWith(t, "YA") || t == "PCV") return 2;
                return -1;
            };
            for (const auto& b : buildings) { int s = check(b.type); if (s >= 0) { side = (s == 0 ? 0 : (s == 1 ? 8 : 9)); break; } }
            if (side < 0) for (const auto& u : units) { int s = check(u.type); if (s >= 0) { side = (s == 0 ? 0 : (s == 1 ? 8 : 9)); break; } }
        }
        if (side < 0) side = 0;
        family = side <= 4 ? 0 : (side <= 8 ? 1 : 2);
    }

    void recordStart(const std::vector<Unit>& units, const std::vector<Unit>& buildings) {
        if (haveStart) return;
        for (const auto& u : units) if (isMcv(u.type)) { startX = u.x; startY = u.y; haveStart = true; return; }
        if (!buildings.empty()) { startX = buildings[0].x; startY = buildings[0].y; haveStart = true; }
    }

    // ------------------------------------------------------------------
    // Helpers
    // ------------------------------------------------------------------
    bool cellInsideExplored(int x, int y) const {
        return validCell(x, y) && seen[cellIdx(x, y)] != 0;
    }
    bool cellVisible(int x, int y) const {
        return validCell(x, y) && visibleNow[cellIdx(x, y)] != 0;
    }
    bool cellSampledNow(int x, int y) const {
        return validCell(x, y) && sampledNow[cellIdx(x, y)] != 0;
    }
    bool cellPassable(int x, int y) const {
        if (!validCell(x, y)) return false;
        int k = baseKind[cellIdx(x, y)];
        if (k == PASSABLE_UNKNOWN) return false;
        return k == 0 || k == 1 || k == 4 || k == 5 || k == 7;
    }

    bool cellPassableFor(const Unit& u, int x, int y) const {
        if (!validCell(x, y)) return false;
        int idx = cellIdx(x, y);
        if (!seen[idx]) return false;
        if (liveBlocked[idx]) return false;
        int k = baseKind[idx];
        if (k == PASSABLE_UNKNOWN) return false;
        auto* sp = specOf(u.type);
        bool naval = (u.category == "naval") || (sp && sp->naval);
        if (naval) return k == WATER_KIND || (liveKindKnown[idx] && liveKind[idx] == WATER_KIND);
        if (liveKindKnown[idx]) {
            int lk = liveKind[idx];
            if (!(lk == 0 || lk == 1 || lk == 4 || lk == 5 || lk == 7)) return false;
        }
        return k == 0 || k == 1 || k == 4 || k == 5 || k == 7;
    }

    // Build a movement request honoring VERA validation (visible -> move/attack_move,
    // explored-not-visible -> march/attack_march). Returns empty if unavailable.
    std::string makeMoveRequest(const Unit& u, int tick, bool attack, int tx, int ty) const {
        if (!validCell(tx, ty)) return {};
        if (!cellPassableFor(u, tx, ty)) return {};
        bool sampled = cellSampledNow(tx, ty);
        if (attack) {
            if (sampled && u.cap("attack_move"))
                return request::attack_move(tick, u.id, tx, ty);
            if (!sampled && u.cap("attack_march"))
                return request::attack_march(tick, u.id, tx, ty);
            if (u.cap("attack_march")) return request::attack_march(tick, u.id, tx, ty);
            if (sampled && u.cap("attack_move")) return request::attack_move(tick, u.id, tx, ty);
        } else {
            if (sampled && u.cap("move")) return request::move(tick, u.id, tx, ty);
            if (!sampled && u.cap("march")) return request::march(tick, u.id, tx, ty);
            if (u.cap("march")) return request::march(tick, u.id, tx, ty);
            if (sampled && u.cap("move")) return request::move(tick, u.id, tx, ty);
        }
        return {};
    }

    bool cellOccupied(int x, int y, const std::unordered_set<int>& occ) const {
        return occ.count(cellIdx(x, y)) != 0;
    }

    // Choose a passable, unoccupied explored cell near a desired coordinate.
    bool chooseFreeCell(const Unit& u, int tx, int ty, int radius,
                        const std::unordered_set<int>& occ,
                        const std::unordered_set<int>& reserved,
                        int& ox, int& oy) const {
        for (int r = 0; r <= radius; ++r) {
            int bestD = std::numeric_limits<int>::max();
            bool found = false;
            for (int dx = -r; dx <= r; ++dx) {
                for (int dy = -r; dy <= r; ++dy) {
                    if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                    int x = tx + dx, y = ty + dy;
                    if (!validCell(x, y)) continue;
                    if (!cellPassableFor(u, x, y)) continue;
                    if (!seen[cellIdx(x, y)]) continue;
                    int idx = cellIdx(x, y);
                    if (occ.count(idx) || reserved.count(idx)) continue;
                    int d = manhattan(u.x, u.y, x, y);
                    if (d < bestD) { bestD = d; ox = x; oy = y; found = true; }
                }
            }
            if (found) return true;
        }
        return false;
    }

    bool staticGroundPassable(int x, int y) const {
        if (!validCell(x, y)) return false;
        int idx = cellIdx(x, y);
        if (!seen[idx]) return false;
        if (liveBlocked[idx] && !(ignoreTreesForBfs && treeBlockedOnly[idx])) return false;
        int k = baseKind[idx];
        if (!(k == 0 || k == 1 || k == 4 || k == 5 || k == 7)) return false;
        if (liveKindKnown[idx]) {
            int lk = liveKind[idx];
            if (!(lk == 0 || lk == 1 || lk == 4 || lk == 5 || lk == 7)) return false;
        }
        return true;
    }

    void computeBfsField(int gx, int gy) {
        std::fill(bfsDist.begin(), bfsDist.end(), static_cast<int16_t>(-1));
        if (!validCell(gx, gy)) return;
        int start = -1;
        if (staticGroundPassable(gx, gy)) start = cellIdx(gx, gy);
        else {
            for (int r = 1; r <= 4 && start < 0; ++r) {
                for (int dx = -r; dx <= r && start < 0; ++dx) {
                    for (int dy = -r; dy <= r; ++dy) {
                        if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                        int x = gx + dx, y = gy + dy;
                        if (!staticGroundPassable(x, y)) continue;
                        start = cellIdx(x, y); break;
                    }
                }
            }
        }
        if (start < 0) return;
        static std::vector<int> q;
        q.clear();
        q.reserve(16384);
        bfsDist[start] = 0;
        q.push_back(start);
        for (size_t head = 0; head < q.size(); ++head) {
            int idx = q[head];
            int x = idx % GRID, y = idx / GRID;
            int nd = bfsDist[idx] + 1;
            for (int dy = -1; dy <= 1; ++dy) {
                for (int dx = -1; dx <= 1; ++dx) {
                    if (!dx && !dy) continue;
                    int nx = x + dx, ny = y + dy;
                    if (!staticGroundPassable(nx, ny)) continue;
                    int ni = cellIdx(nx, ny);
                    if (bfsDist[ni] >= 0) continue;
                    bfsDist[ni] = static_cast<int16_t>(nd);
                    q.push_back(ni);
                }
            }
        }
    }

    // Pick an engine-offered move / attack_move candidate that heads toward goal.
    const Act* pickMoveAct(const Unit& u, const std::vector<Act>& acts, int gx, int gy,
                           bool preferAttack, const std::unordered_set<int>& occ,
                           const std::unordered_set<int>& reserved,
                           int lastTX, int lastTY, bool avoidLast, bool useBfs = false) const {
        const Act* best = nullptr;
        int bestScore = std::numeric_limits<int>::max();
        auto considerKind = [&](const char* kind) {
            for (const auto& a : acts) {
                if (a.unit != u.id || a.kind != kind) continue;
                if (!a.has_xy) continue;
                int x = a.x, y = a.y;
                if (!validCell(x, y)) continue;
                if (x == u.x && y == u.y) continue;
                int idx = cellIdx(x, y);
                if (occ.count(idx) || reserved.count(idx)) continue;
                if (avoidLast && x == lastTX && y == lastTY) continue;
                int dNow = manhattan(u.x, u.y, gx, gy);
                int bd = useBfs ? bfsDist[idx] : -1;
                int curBd = useBfs ? bfsDist[cellIdx(u.x, u.y)] : -1;
                int dGoal = (useBfs && bd >= 0) ? bd : manhattan(x, y, gx, gy);
                bool notCloser = (useBfs && bd >= 0 && curBd >= 0) ? (bd >= curBd) : (manhattan(x, y, gx, gy) >= dNow);
                int score = dGoal * 16 + (notCloser ? 80 : 0) + manhattan(u.x, u.y, x, y);
                if (score < bestScore) { bestScore = score; best = &a; }
            }
        };
        if (preferAttack) {
            considerKind("attack_move");
            if (!best) considerKind("move");
        } else {
            considerKind("move");
            if (!best) considerKind("attack_move");
        }
        return best;
    }

    // Approach a target while keeping the unit near its preferred weapon range.
    const Act* pickApproachAct(const Unit& u, const std::vector<Act>& acts, int gx, int gy,
                               int weaponRange, const std::unordered_set<int>& occ,
                               const std::unordered_set<int>& reserved,
                               int lastTX, int lastTY) const {
        const Act* best = nullptr;
        int bestScore = std::numeric_limits<int>::max();
        int curD = manhattan(u.x, u.y, gx, gy);
        int minD = std::max(1, weaponRange - 1);
        for (const auto& a : acts) {
            if (a.unit != u.id) continue;
            if (a.kind != "attack_move" && a.kind != "move") continue;
            if (!a.has_xy) continue;
            int x = a.x, y = a.y;
            if (!validCell(x, y) || (x == u.x && y == u.y)) continue;
            int idx = cellIdx(x, y);
            if (occ.count(idx) || reserved.count(idx)) continue;
            if (x == lastTX && y == lastTY) continue;
            int d = manhattan(x, y, gx, gy);
            if (d < minD) continue;
            int score = std::abs(d - weaponRange) * 20 + manhattan(u.x, u.y, x, y) * 2;
            if (d >= curD) score += 60; // don't move away unless unavoidable
            if (a.kind == "attack_move") score -= 2;
            if (score < bestScore) { bestScore = score; best = &a; }
        }
        return best;
    }

    int baseCenterX(const std::vector<Unit>& bld) const {
        if (!bld.empty()) {
            long long sx = 0; for (const auto& b : bld) sx += b.x;
            return static_cast<int>(sx / static_cast<long long>(bld.size()));
        }
        return startX;
    }
    int baseCenterY(const std::vector<Unit>& bld) const {
        if (!bld.empty()) {
            long long sy = 0; for (const auto& b : bld) sy += b.y;
            return static_cast<int>(sy / static_cast<long long>(bld.size()));
        }
        return startY;
    }

    std::pair<int,int> mapCenter() const {
        if (hasDims) {
            int c = (mapW + mapH) / 2;
            return {c, c};
        }
        if (rallyX >= 0 && rallyY >= 0) return {rallyX, rallyY};
        // Estimate from explored bbox midpoint
        int minx = 512, maxx = 0, miny = 512, maxy = 0;
        for (int idx : exploredCells) {
            int x = idx % GRID, y = idx / GRID;
            minx = std::min(minx, x); maxx = std::max(maxx, x);
            miny = std::min(miny, y); maxy = std::max(maxy, y);
        }
        if (minx <= maxx) return {(minx + maxx) / 2, (miny + maxy) / 2};
        return {startX, startY};
    }

    // Pick a known explored, passable cell near a target point.
    bool findNearbyPassable(int cx, int cy, int maxRadius, int& ox, int& oy) const {
        int bestD = std::numeric_limits<int>::max();
        bool found = false;
        int r = std::max(0, maxRadius);
        for (int idx : exploredCells) {
            int x = idx % GRID, y = idx / GRID;
            if (!cellPassable(x, y)) continue;
            int dx = std::abs(x - cx), dy = std::abs(y - cy);
            if (std::max(dx, dy) > r) continue;
            int d = dx * 2 + dy * 2 + std::abs(dx - dy);
            if (d < bestD) { bestD = d; ox = x; oy = y; found = true; }
        }
        return found;
    }

    // Compute harvest/refinery count helpers
    int countHarvesters(const std::vector<Unit>& units) const {
        int n = 0;
        for (const auto& u : units) if (isHarvester(u.type) && u.type != "SMIN") ++n;
        return n;
    }

    // Pick best resource cell for a harvester.
    bool bestResourceFor(const Unit& u, const std::vector<Unit>& bld, int frame,
                         const std::unordered_set<int>& occ, int& ox, int& oy) const {
        if (resources.empty()) return false;
        int rx = 0, ry = 0;
        bool haveRef = false;
        int bestR = std::numeric_limits<int>::max();
        for (const auto& b : bld) {
            if (isRefineryType(b.type)) {
                int d = manhattan(u.x, u.y, b.x, b.y);
                if (d < bestR) { bestR = d; rx = b.x; ry = b.y; haveRef = true; }
            }
        }
        if (!haveRef) { rx = baseCenterX(bld); ry = baseCenterY(bld); }
        int bestScore = std::numeric_limits<int>::max();
        bool found = false;
        for (const auto& kv : resources) {
            int idx = kv.first;
            int x = idx % GRID, y = idx / GRID;
            if (x <= 0 || y <= 0 || x >= GRID - 1 || y >= GRID - 1) continue;
            if (occ.count(idx)) continue;
            int age = frame - kv.second.lastSeen;
            if (age > 800) continue;
            int du = manhattan(u.x, u.y, x, y);
            int dc = manhattan(x, y, rx, ry);
            int score = du + dc + (kv.second.type == 3 ? -6 : 0) + (age > 120 ? 25 : 0);
            if (du > 90) score += 1000;
            if (score < bestScore) { bestScore = score; ox = x; oy = y; found = true; }
        }
        return found;
    }

    // pick explore frontier cell maximizing projection along one of 8 directions
    std::pair<int,int> dirVec(int dir) const {
        static constexpr int dx[8] = {1, 1, 0, -1, -1, -1, 0, 1};
        static constexpr int dy[8] = {0, 1, 1, 1, 0, -1, -1, -1};
        return {dx[dir & 7], dy[dir & 7]};
    }

    bool frontierCell(int x, int y) const {
        static constexpr int nx[8] = {1,-1,0,0,1,-1,1,-1};
        static constexpr int ny[8] = {0,0,1,-1,1,1,-1,-1};
        for (int k = 0; k < 8; ++k) {
            int ax = x + nx[k], ay = y + ny[k];
            if (!validCell(ax, ay)) return true;
            if (!seen[cellIdx(ax, ay)]) return true;
        }
        return false;
    }

    bool pickExploreTarget(int& tx, int& ty, int fromX, int fromY) const {
        if (exploredCells.empty() || !validCell(fromX, fromY)) return false;
        // BFS over explored passable cells so we pick a frontier that is actually reachable.
        std::vector<int> dist(GCELLS, -1);
        std::vector<int> q;
        q.reserve(4096);
        int sidx = cellIdx(fromX, fromY);
        dist[sidx] = 0;
        q.push_back(sidx);
        static constexpr int nx[8] = {1,-1,0,0,1,-1,1,-1};
        static constexpr int ny[8] = {0,0,1,-1,1,1,-1,-1};
        for (size_t qi = 0; qi < q.size(); ++qi) {
            int idx = q[qi];
            int x = idx % GRID, y = idx / GRID;
            for (int k = 0; k < 4; ++k) {
                int ax = x + nx[k], ay = y + ny[k];
                if (!validCell(ax, ay)) continue;
                int ni = cellIdx(ax, ay);
                if (dist[ni] >= 0 || !seen[ni] || !staticGroundPassable(ax, ay)) continue;
                dist[ni] = dist[idx] + 1;
                q.push_back(ni);
            }
        }
        auto [mcx, mcy] = mapCenter();
        int bestScore = std::numeric_limits<int>::max();
        bool found = false;
        for (int idx : exploredCells) {
            int x = idx % GRID, y = idx / GRID;
            if (!staticGroundPassable(x, y)) continue;
            if (x == exploreRejectX && y == exploreRejectY) continue;
            if (manhattan(fromX, fromY, x, y) <= 2) continue;
            if (dist[idx] < 0) continue;
            if (!frontierCell(x, y)) continue;
            // Head toward the map center (usually between the two starts) so the scout
            // finds the opponent instead of sweeping empty corners.
            int score;
            if (exploreTowardTarget) {
                score = manhattan(x, y, exploreTowardX, exploreTowardY) * 5 + dist[idx];
            } else if (exploreUsePreferred && explorePreferredX >= 0) {
                score = manhattan(x, y, explorePreferredX, explorePreferredY) * 5 + dist[idx];
            } else {
                score = dist[idx] * 3 + (exploreBiasCenter ? manhattan(x, y, mcx, mcy) * 4 : 0);
            }
            if (score < bestScore) { bestScore = score; tx = x; ty = y; found = true; }
        }
        if (!found) {
            // fallback: nearest reachable explored cell in current direction
            auto [dx, dy] = dirVec(exploreDir);
            int bestScore = std::numeric_limits<int>::min();
            for (int idx : exploredCells) {
                int x = idx % GRID, y = idx / GRID;
                if (!staticGroundPassable(x, y) || dist[idx] < 0) continue;
                int score = (x - fromX) * dx + (y - fromY) * dy - dist[idx];
                if (score > bestScore) { bestScore = score; tx = x; ty = y; found = true; }
            }
        }
        return found;
    }

    // count resource cells near point
    int resourceCountNear(int cx, int cy, int radius, int frame) const {
        int n = 0;
        for (const auto& kv : resources) {
            int x = kv.first % GRID, y = kv.first / GRID;
            if (manhattan(x, y, cx, cy) <= radius) ++n;
        }
        return n;
    }

    // ------------------------------------------------------------------
    // Main decision
    // ------------------------------------------------------------------
    std::vector<std::string> decide(const Value& view) {
        const int tick = static_cast<int>(view["tick"].integer(0));
        const int frame = static_cast<int>(view["frame"].integer(0));
        exploreBiasCenter = frame < 6000;
        exploreTowardTarget = false;
        preferExploreFast = !(hasDims && mapW == 70 && mapH == 60);
        exploreUsePreferred = (preferExploreFast && !everSeenEnemyBld);
        ignoreTreesForBfs = exploreUsePreferred;
        parseMatchInfo(view);

        std::vector<Unit> units = parseUnits(view["units"]);
        std::vector<Unit> buildings = parseUnits(view["buildings"]);
        {
            int myx = baseCenterX(buildings), myy = baseCenterY(buildings);
            auto [mcx, mcy] = mapCenter();
            int px = 2 * mcx - myx, py = 2 * mcy - myy;
            if (validCell(px, py)) { explorePreferredX = px; explorePreferredY = py; }
            else { explorePreferredX = mcx; explorePreferredY = mcy; }
        }
        std::vector<Unit> enemies = parseUnits(view["enemies"]);
        std::vector<Unit> neutrals = parseUnits(view["neutralBuildings"]);
        std::vector<Prod> prods;
        if (view["production"].is_array()) {
            for (const auto& p : view["production"].array()) {
                Prod pr;
                pr.category = std::string(p["category"].string());
                pr.type = std::string(p["type"].string());
                pr.state = std::string(p["state"].string());
                pr.progress = static_cast<int>(p["progress"].integer(0));
                pr.queued = static_cast<int>(p["queued"].integer(0));
                prods.push_back(std::move(pr));
            }
        }
        std::vector<Act> acts;
        if (view["actions"].is_array()) {
            acts.reserve(view["actions"].size());
            for (const auto& a : view["actions"].array()) acts.push_back(parseAct(a));
        }
        if (view["rally"].is_array() && view["rally"].size() >= 2) {
            rallyX = static_cast<int>(view["rally"][0].integer(-1));
            rallyY = static_cast<int>(view["rally"][1].integer(-1));
        }
        long long creditsLL = view["economy"]["credits"].integer(0);
        int credits = static_cast<int>(std::clamp<long long>(creditsLL, -1000000, 1000000));
        int powerOut = static_cast<int>(view["economy"]["powerOutput"].integer(0));
        int powerDrain = static_cast<int>(view["economy"]["powerDrain"].integer(0));

        detectSide(view, units, buildings);
        recordStart(units, buildings);
        updateTerrain(view, frame);
        updateObjects(view, enemies, neutrals, frame);

        std::unordered_set<int> occAll;
        for (const auto& b : buildings) if (validCell(b.x, b.y)) occAll.insert(cellIdx(b.x, b.y));
        for (const auto& b : neutrals) if (validCell(b.x, b.y)) occAll.insert(cellIdx(b.x, b.y));
        for (const auto& e : enemies) if (validCell(e.x, e.y)) occAll.insert(cellIdx(e.x, e.y));
        for (const auto& u : units) if (validCell(u.x, u.y)) occAll.insert(cellIdx(u.x, u.y));

        OrderBook ob;
        ob.cap = static_cast<int>(view["maxOrdersPerStep"].integer(128));
        if (ob.cap < 1) ob.cap = 1;
        if (ob.cap > 128) ob.cap = 128;

        const bool hasCY = [&] {
            for (const auto& b : buildings) if (isConstructionYard(b.type)) return true;
            return false;
        }();

        // ---------- 1. deploy MCV / SMIN ----------
        for (const auto& a : acts) {
            if (a.kind != "deploy" || a.unit.empty()) continue;
            // find unit type from units list
            std::string ut;
            for (const auto& u : units) if (u.id == a.unit) { ut = a.type.empty() ? u.type : a.type; break; }
            if (ut.empty()) ut = a.type;
            if (isMcv(ut) && !hasCY) {
                if (ob.addAction(a, a.unit, "")) break;
            } else if (ut == "SMIN") {
                // Deploy mobile slave miner to refinery
                bool hasRef = false;
                for (const auto& b : buildings) if (isRefineryType(b.type)) hasRef = true;
                if (!hasRef && ob.addAction(a, a.unit, "")) break;
            }
        }

        // ---------- 2. place ready buildings (building / defense lanes) ----------
        // Group place candidates by category; choose best one per category.
        {
            std::unordered_map<std::string, const Act*> bestPlace;
            std::unordered_map<std::string, int> bestPlaceScore;
            const int bcx = baseCenterX(buildings);
            const int bcy = baseCenterY(buildings);
            int coreX = bcx, coreY = bcy;
            for (const auto& b : buildings) if (isConstructionYard(b.type)) { coreX = b.x; coreY = b.y; break; }
            int enemyTX = -1, enemyTY = -1;
            int bestEnemyD = std::numeric_limits<int>::max();
            for (const auto& e : enemies) {
                auto* esp = specOf(e.type);
                if (isHarvester(e.type) || isMcv(e.type)) continue;
                int d = manhattan(e.x, e.y, coreX, coreY);
                if (d < bestEnemyD && d <= 28) {
                    bool isBld = e.category == "building" || (esp && esp->building);
                    if (!isBld || isGroundDefenseType(e.type) || isAADefenseType(e.type) || isBaseTowerType(e.type)) {
                        bestEnemyD = d; enemyTX = e.x; enemyTY = e.y;
                    }
                }
            }
            if (enemyTX < 0) {
                for (const auto& kv : enemyBld) {
                    const EnemyB& eb = kv.second;
                    int d = manhattan(eb.x, eb.y, bcx, bcy);
                    if (d < bestEnemyD) { bestEnemyD = d; enemyTX = eb.x; enemyTY = eb.y; }
                }
            }
            for (const auto& a : acts) {
                if (a.kind != "place") continue;
                std::string lane = a.category.empty() ? std::string("building") : a.category;
                int score = 0;
                auto* sp = specOf(a.type);
                int nearbyBld = 0;
                for (const auto& b : buildings) {
                    if (std::max(std::abs(a.x - b.x), std::abs(a.y - b.y)) <= 3) ++nearbyBld;
                }
                if (isRefineryType(a.type)) {
                    // closest to resource cells, moderate closeness to base
                    int bestResD = 60;
                    for (const auto& kv : resources) {
                        int rx = kv.first % GRID, ry = kv.first / GRID;
                        int d = manhattan(a.x, a.y, rx, ry);
                        if (kv.second.type == 3) d -= 3;
                        if (d < bestResD) bestResD = d;
                    }
                    score = bestResD * 2 + manhattan(a.x, a.y, coreX, coreY) * 2;
                } else if (lane == "defense" || (sp && !sp->building)) {
                    int tx = enemyTX >= 0 ? enemyTX : ((hasDims) ? (mapW + mapH) / 2 : bcx);
                    int ty = enemyTY >= 0 ? enemyTY : ((hasDims) ? (mapW + mapH) / 2 : bcy);
                    if (enemyTX < 0 && lastEnemyX >= 0 && frame - lastEnemySeenFrame <= 1200) {
                        tx = lastEnemyX; ty = lastEnemyY;
                    }
                    int dx = tx - coreX, dy = ty - coreY;
                    int m = std::max(std::abs(dx), std::abs(dy));
                    int off = 4;
                    int px = coreX + (m > 0 ? (dx * off) / m : 0);
                    int py = coreY + (m > 0 ? (dy * off) / m : 0);
                    if (aggressiveEarly) {
                        // Cover base buildings, favoring those not already covered by defense.
                        int range = isBaseTowerType(a.type) ? 8 : (isAADefenseType(a.type) ? 10 : 5);
                        int coverage = 0;
                        for (const auto& b : buildings) {
                            if (isGroundDefenseType(b.type) || isBaseTowerType(b.type) || isAADefenseType(b.type)) continue;
                            int d = manhattan(a.x, a.y, b.x, b.y);
                            if (d > range + 1) continue;
                            bool alreadyCovered = false;
                            for (const auto& db : buildings) {
                                bool bd = isGroundDefenseType(db.type) || isBaseTowerType(db.type) || isAADefenseType(db.type);
                                if (!bd) continue;
                                int dr = isBaseTowerType(db.type) ? 8 : (isAADefenseType(db.type) ? 10 : 5);
                                if (manhattan(db.x, db.y, b.x, b.y) <= dr + 1) { alreadyCovered = true; break; }
                            }
                            if (alreadyCovered) continue;
                            int w = isRefineryType(b.type) ? 4 : (isConstructionYard(b.type) ? 5 : (isWarFactoryType(b.type) ? 3 : (isLabType(b.type) ? 3 : 1)));
                            coverage += w * (range + 2 - d);
                        }
                        score = -coverage * 12 + manhattan(a.x, a.y, px, py) * 2;
                    } else {
                        int coverCost = 0;
                        for (const auto& b : buildings) {
                            if (b.type == a.type) continue;
                            int w = isRefineryType(b.type) ? 3 : ((isConstructionYard(b.type) || isWarFactoryType(b.type)) ? 2 : 1);
                            coverCost += w * std::min(18, manhattan(a.x, a.y, b.x, b.y));
                        }
                        score = manhattan(a.x, a.y, px, py) * 12 + coverCost * 2;
                    }
                } else if (isNavalYardType(a.type)) {
                    score = manhattan(a.x, a.y, coreX, coreY) * 2;
                } else {
                    // compact base placement
                    score = manhattan(a.x, a.y, coreX, coreY);
                }
                // avoid placing on known resources
                if (validCell(a.x, a.y) && resources.count(cellIdx(a.x, a.y))) score += 25;
                // leave corridors between buildings so harvesters/units are not boxed in
                score += nearbyBld * ((lane == "defense" && aggressiveEarly) ? 45 : 18);
                auto it = bestPlaceScore.find(lane);
                if (it == bestPlaceScore.end() || score < it->second) {
                    bestPlaceScore[lane] = score;
                    bestPlace[lane] = &a;
                }
            }
            // place building lane first, then defense; only if lane not used
            static const char* lanes[] = {"building", "defense", "infantry", "vehicle", "naval", "aircraft"};
            for (const char* lname : lanes) {
                auto it = bestPlace.find(lname);
                if (it == bestPlace.end()) continue;
                if (ob.addAction(*it->second, "", lname)) {
                    // one place per lane max; continue for other lanes if any
                }
            }
        }

        // active production helper
        auto laneActive = [&](std::string_view lane) -> bool {
            for (const auto& p : prods) if (p.category == lane) return true;
            if (ob.used_lane.count(std::string(lane))) return true;
            return false;
        };
        auto findProduce = [&](std::string_view lane, auto&& pred) -> const Act* {
            for (const auto& a : acts) {
                if (a.kind != "produce") continue;
                if (a.category != lane) continue;
                if (pred(a.type)) return &a;
            }
            return nullptr;
        };

        const bool modeNaval = (modeId == "navalwar");
        const bool modeMeat = (modeId == "meatgrind");
        (void)modeMeat;
        const int bcx = baseCenterX(buildings);
        const int bcy = baseCenterY(buildings);

        // Unit composition counts (computed early for build planning)
        int countCombatVehEarly = 0;
        int ownEngineerCount = 0;
        int combatInfCount = 0;
        int countSREF = 0, countMTNK = 0, countTechUnits = 0;
        int aaInfCount = 0;
        int aaVehCount = 0;
        int shipCount = 0;
        for (const auto& u : units) {
            auto* sp = specOf(u.type);
            if (isEngineer(u.type)) ++ownEngineerCount;
            if (sp && sp->cat == 'I' && sp->combat) {
                ++combatInfCount;
                if (sp->aa) ++aaInfCount;
            }
            if (sp && sp->cat == 'V' && sp->combat && !sp->harvester) {
                ++countCombatVehEarly;
                if (sp->aa) ++aaVehCount;
            }
            if (u.type == "SREF") ++countSREF;
            if (u.type == "MTNK") ++countMTNK;
            if (u.type == "SREF" || u.type == "MGTK" || u.type == "V3" || u.type == "APOC" ||
                u.type == "YTNK" || u.type == "DISK" || u.type == "MIND") ++countTechUnits;
            if (sp && (sp->cat == 'N' || sp->naval)) ++shipCount;
        }

        // utility predicates for roles
        auto predPower = [&](const std::string& t) {
            if (t == "NANRCT") return false; // handled separately
            return isPowerType(t) && t != "NANRCT";
        };
        auto predRefn = [&](const std::string& t) { return isRefineryType(t); };
        auto predBarracks = [&](const std::string& t) { return isBarracksType(t); };
        auto predWF = [&](const std::string& t) { return isWarFactoryType(t); };
        auto predRadar = [&](const std::string& t) { return isRadarType(t); };
        auto predLab = [&](const std::string& t) { return isLabType(t); };
        auto predYard = [&](const std::string& t) { return isNavalYardType(t); };
        auto predRepair = [&](const std::string& t) { return isRepairType(t); };
        auto predSuper = [&](const std::string& t) { return isOffensiveSuperWeaponBuilding(t); };

        int countPower = 0, countRefn = 0, countBarracks = 0, countWF = 0;
        int countRadar = 0, countLab = 0, countYard = 0, countRepair = 0;
        int countDefense = 0, countSuper = 0, countAAdef = 0, countGroundDef = 0;
        int countTower = 0, countPillbox = 0;
        for (const auto& b : buildings) {
            if (isPowerType(b.type)) ++countPower;
            if (isRefineryType(b.type)) ++countRefn;
            if (isBarracksType(b.type)) ++countBarracks;
            if (isWarFactoryType(b.type)) ++countWF;
            if (isRadarType(b.type)) ++countRadar;
            if (isLabType(b.type)) ++countLab;
            if (isNavalYardType(b.type)) ++countYard;
            if (isRepairType(b.type)) ++countRepair;
            if (isAADefenseType(b.type)) { ++countDefense; ++countAAdef; }
            if (isGroundDefenseType(b.type) && !isBaseTowerType(b.type)) { ++countDefense; ++countGroundDef; }
            if (isBaseTowerType(b.type)) { ++countDefense; ++countTower; if (b.type == "YAGGUN") ++countAAdef; }
            if (b.type == "GAPILL" || b.type == "NALASR") ++countPillbox;
            if (isSuperWeaponBuilding(b.type)) ++countSuper;
        }
        {
            int extra = 0;
            for (const auto& b : buildings) {
                if (!isAADefenseType(b.type) && !isGroundDefenseType(b.type) && !isBaseTowerType(b.type) && b.category == "defense") ++extra;
            }
            countDefense += extra;
        }

        // threat near base
        bool baseThreat = false;
        int threatCX = bcx, threatCY = bcy;
        for (const auto& b : buildings) if (isConstructionYard(b.type)) { threatCX = b.x; threatCY = b.y; break; }
        int nearestThreatD = 9999;
        for (const auto& e : enemies) {
            auto* esp = specOf(e.type);
            bool isBld = e.category == "building" || (esp && esp->building);
            if (isBld) {
                bool armed = (esp && esp->combat) || isGroundDefenseType(e.type) || isAADefenseType(e.type) || isBaseTowerType(e.type);
                if (!armed) continue;
                if (manhattan(e.x, e.y, threatCX, threatCY) <= 16) baseThreat = true;
                else {
                    for (const auto& b : buildings) {
                        if (manhattan(e.x, e.y, b.x, b.y) <= 9) { baseThreat = true; break; }
                    }
                }
                continue;
            }
            if (isHarvester(e.type) || isEngineer(e.type) || isMcv(e.type)) continue;
            int d = manhattan(e.x, e.y, threatCX, threatCY);
            if (d < nearestThreatD) nearestThreatD = d;
            if (d <= 24) { baseThreat = true; continue; }
            bool nearHarv = false, nearBld = false;
            for (const auto& u : units) if (isHarvester(u.type) && manhattan(e.x, e.y, u.x, u.y) <= 11) { nearHarv = true; break; }
            if (!nearHarv) {
                for (const auto& b : buildings) if (manhattan(e.x, e.y, b.x, b.y) <= 9) { nearBld = true; break; }
            }
            if (nearHarv || nearBld) baseThreat = true;
        }
        bool enemyAirNow = false;
        for (const auto& e : enemies) {
            if (isAttackAircraft(e.type) || (e.category == "aircraft" && e.type != "PDPLANE" && e.type != "SPYPLANE")) enemyAirNow = true;
        }
        const bool airThreat = enemyAirNow || (frame - lastEnemyAirFrame <= 900);
        if (frame < 9000 && baseThreat) aggressiveEarly = true;

        if (modeNaval && !skipNavalYard) {
            bool yardReady = false;
            std::string yardType;
            for (const auto& p : prods) {
                if (p.category == "building" && isNavalYardType(p.type) && p.state == "ready") { yardReady = true; yardType = p.type; break; }
            }
            if (yardReady) {
                bool hasPlace = false;
                for (const auto& a : acts) if (a.kind == "place" && a.category == "building" && isNavalYardType(a.type)) { hasPlace = true; break; }
                if (!hasPlace) {
                    if (readyYardSinceFrame < 0) readyYardSinceFrame = frame;
                    if (frame - readyYardSinceFrame >= 120) {
                        for (const auto& a : acts) {
                            if (a.kind == "cancel" && a.category == "building" && a.type == yardType) {
                                ob.addAction(a, "", "building");
                                skipNavalYard = true;
                                readyYardSinceFrame = -1;
                                break;
                            }
                        }
                    }
                } else {
                    readyYardSinceFrame = -1;
                }
            } else {
                readyYardSinceFrame = -1;
            }
        }

        // ---------- 3. building production ----------
        if (!laneActive("building") && countDefense >= 0) {
            const int rawMargin = powerOut - powerDrain;
            const bool powerBlackout = (countPower > 0 && powerOut == 0 && powerDrain > 0);
            const int margin = powerBlackout ? 1000 : rawMargin;
            auto pickBuildingCandidate = [&](auto&& pred) -> const Act* {
                return findProduce("building", [&](const std::string& t) { return pred(t); });
            };
            const Act* choice = nullptr;

            // power need decision
            bool needPowerNow = (countPower == 0);
            if (!powerBlackout && powerOut < powerDrain + 5) needPowerNow = true;

            // determine next structural desire (non-power)
            enum Role { R_NONE, R_REFN, R_BARR, R_WF, R_YARD, R_RADAR, R_LAB, R_SUPER, R_REPAIR, R_REFN2, R_REFN3 };
            Role nextRole = R_NONE;
            auto* noneSpec = (const data::TypeSpec*)nullptr; (void)noneSpec;

            auto availableRole = [&](Role r, const Act*& out) -> bool {
                switch (r) {
                    case R_REFN: out = pickBuildingCandidate(predRefn); break;
                    case R_BARR: out = pickBuildingCandidate(predBarracks); break;
                    case R_WF: out = pickBuildingCandidate(predWF); break;
                    case R_YARD: out = pickBuildingCandidate(predYard); break;
                    case R_RADAR: out = pickBuildingCandidate(predRadar); break;
                    case R_LAB: out = pickBuildingCandidate(predLab); break;
                    case R_SUPER: out = pickBuildingCandidate(predSuper); break;
                    case R_REPAIR: out = pickBuildingCandidate(predRepair); break;
                    case R_REFN2: out = pickBuildingCandidate(predRefn); break;
                    case R_REFN3: out = pickBuildingCandidate(predRefn); break;
                    default: out = nullptr; break;
                }
                return out != nullptr;
            };

            const int richNear = resourceCountNear(bcx, bcy, 32, frame);
            int maxRefn = 1;
            if (richNear >= 12 || frame > 2500) maxRefn = 2;
            if (aggressiveEarly) {
                if (countLab > 0 && countSREF >= 2 && richNear >= 26) maxRefn = 3;
            } else if (richNear >= 26 && countWF > 0 && countRadar > 0) maxRefn = 3;
            if (countLab > 0 && richNear >= 42 && frame > 3200 && countSREF >= 4) maxRefn = 4;
            if (!preferExploreFast && countLab > 0 && richNear >= 70 && frame > 9000 && credits > 1500) maxRefn = 5;
            int desiredRefn = maxRefn;
            if (countRefn == 0) desiredRefn = 1;
            const bool needSecondRefn = (richNear >= 12 || frame > 2500);
            if (countRefn == 0) nextRole = R_REFN;
            else if (countBarracks == 0) nextRole = R_BARR;
            else if (modeNaval && countYard == 0 && !skipNavalYard) nextRole = R_YARD;
            else if (countWF == 0) nextRole = R_WF;
            else if (countRefn < desiredRefn && countRefn >= 1 && countWF >= 1) nextRole = R_REFN2;
            else if (countRadar == 0) nextRole = R_RADAR;
            else if (countTower < 1 && countRadar > 0 && countPillbox < (aggressiveEarly ? 2 : 1000)) {
                nextRole = R_NONE;
                if (margin < 85) needPowerNow = true;
            }
            else if (nextRole == R_NONE && countLab == 0 && countWF > 0 && frame > 1900 &&
                     (countRefn >= 2 || !needSecondRefn)) nextRole = R_LAB;
            else if (nextRole == R_NONE && optSuperWeapons && countLab > 0 && countSuper == 0 && frame > 9000 && credits >= 1500) nextRole = R_SUPER;


            const Act* nextAct = nullptr;
            if (nextRole != R_NONE) availableRole(nextRole, nextAct);

            // if next desired building requires power and margin would go negative -> build power first
            if (nextAct) {
                auto* sp = specOf(nextAct->type);
                int drain = sp ? sp->power : 0;
                if (margin + drain < 5 && nextAct->type != "NANRCT") needPowerNow = true;
            }
            if (countPower > 0 && margin < 15) needPowerNow = true;
            // Keep enough power headroom for a base defense tower
            int wantTowers = (baseThreat || frame > 20000) ? 2 : 1;
            if (countRadar > 0 && countTower < wantTowers && countPower > 0 && margin < 80) needPowerNow = true;

            if (needPowerNow) {
                choice = pickBuildingCandidate(predPower);
                if (!choice) {
                    // maybe NANRCT available
                    choice = findProduce("building", [](const std::string& t) { return t == "NANRCT"; });
                }
            }
            if (!choice) choice = nextAct;
            if (!choice && countPower > 0) {
                // fallback: maybe extra power if margin small
                int pThreshold = (aggressiveEarly && countLab > 0 && countSREF < 4) ? 0 : 40;
                if (margin < pThreshold) choice = pickBuildingCandidate(predPower);
            }
            if (choice) {
                // do not start huge superweapon when broke
                bool allow = true;
                if (isSuperWeaponBuilding(choice->type) && credits < 600) allow = false;
                if (isLabType(choice->type) && credits < 100) allow = false;
                if (allow) ob.addAction(*choice, "", "building");
            }
        }

        // ---------- 4. unit production lanes ----------
        const int harvesterCount = countHarvesters(units);
        const int combatVehCount = countCombatVehEarly;
        // pending captures count
        int captureTargetsNear = 0;
        int captureTargetsFar = 0;
        for (const auto& nb : neutrals) {
            if (!isCapturableNeutralType(nb.type)) continue;
            int d = manhattan(nb.x, nb.y, bcx, bcy);
            bool valuable = (nb.type == "CAOILD" || nb.type == "CAPOWR" || nb.type == "CAOUTP" || nb.type == "CASLAB" || nb.type == "CAMACH");
            if (d <= 22 && valuable) ++captureTargetsNear;
        }
        // Engineer production
        auto predEngineer = [](const std::string& t) { return isEngineer(t); };
        auto predHarvester = [&](const std::string& t) { return isHarvester(t) && (t != "SMIN" || family == 2); };
        auto predCheapInf = [&](const std::string& t) {
            auto* sp = specOf(t);
            return sp && sp->cat == 'I' && sp->combat && !sp->engineer && !isDog(t) && sp->cost <= 250;
        };
        auto predAAInf = [&](const std::string& t) {
            return t == "GGI" || t == "FLAKT";
        };

        // Preserve income for active critical building production when cash is tight.
        const bool allowUnitStart = !laneActive("building") || credits >= (aggressiveEarly ? 1000 : 700);
        // Vehicle lane
        if (!laneActive("vehicle") && ob.actorFree("") && (allowUnitStart || countLab > 0) &&
            (!aggressiveEarly || countLab > 0 || !laneActive("building") || credits >= 1500) &&
            !(countRadar > 0 && countTower == 0 && credits < 1800)) {
            const Act* pick = nullptr;
            // MCV rebuild if no CY and no MCV
            bool haveCyOrMcv = hasCY;
            for (const auto& u : units) if (isMcv(u.type)) haveCyOrMcv = true;
            if (!haveCyOrMcv) {
                pick = findProduce("vehicle", [](const std::string& t) { return isMcv(t); });
            }
            if (!pick && countRefn > 0 && family != 2) {
                int desiredHarv = countRefn;
                if (desiredHarv > harvesterCount && !baseThreat) {
                    // replace/build harvester only if war factory exists and affordable-ish
                    if (countWF > 0 && credits >= 100)
                        pick = findProduce("vehicle", predHarvester);
                }
            }
            if (!pick) {
                // side-specific vehicle preferences
                auto isVehCombat = [](const std::string& t) {
                    auto* sp = specOf(t);
                    return sp && sp->cat == 'V' && sp->combat && !sp->harvester && !sp->mcv && !sp->engineer;
                };
                bool wantAA = airThreat && aaVehCount < 1;
                if (family == 0) {
                    if (wantAA) pick = findProduce("vehicle", [&](const std::string& t) { return t == "FV" || t == "HTK"; });
                    if (!pick && aggressiveEarly) {
                        if (countLab > 0) {
                            if (countMTNK < 2 && countSREF >= 1)
                                pick = findProduce("vehicle", [](const std::string& t) { return t == "MTNK"; });
                            else if (countSREF < 6)
                                pick = findProduce("vehicle", [](const std::string& t) { return t == "SREF"; });
                            else
                                pick = findProduce("vehicle", [](const std::string& t) { return t == "MTNK"; });
                        } else if (baseThreat && countMTNK < 2) {
                            pick = findProduce("vehicle", [](const std::string& t) { return t == "MTNK"; });
                        }
                    }
                    if (!pick && countLab > 0) {
                        // Prism Tanks are long-ranged siege / anti-infantry powerhouses.
                        if (countSREF < countMTNK * 2 + 1)
                            pick = findProduce("vehicle", [](const std::string& t) { return t == "SREF"; });
                        else
                            pick = findProduce("vehicle", [](const std::string& t) { return t == "MTNK"; });
                    }
                    if (!pick && (countLab > 0 || countMTNK < (aggressiveEarly ? 2 : 3)))
                        pick = findProduce("vehicle", [](const std::string& t) { return t == "MTNK"; });
                    if (!pick && countLab > 0)
                        pick = findProduce("vehicle", [&](const std::string& t) { return t == "TNKD" || t == "FV"; });
                } else if (family == 1) {
                    if (wantAA) pick = findProduce("vehicle", [](const std::string& t) { return t == "HTK"; });
                    if (!pick && countLab > 0) {
                        // V3 long-range artillery + Rhino screen
                        if (combatVehCount % 3 == 2)
                            pick = findProduce("vehicle", [](const std::string& t) { return t == "V3"; });
                    }
                    if (!pick) pick = findProduce("vehicle", [](const std::string& t) { return t == "HTNK"; });
                    if (!pick) pick = findProduce("vehicle", [](const std::string& t) { return t == "APOC" || t == "V3" || t == "HTK" || t == "TTNK"; });
                } else {
                    if (wantAA || (combatVehCount >= 2 && combatVehCount % 3 == 2))
                        pick = findProduce("vehicle", [](const std::string& t) { return t == "YTNK"; });
                    if (!pick && countLab > 0) {
                        if (combatVehCount % 5 == 4)
                            pick = findProduce("vehicle", [](const std::string& t) { return t == "MIND" || t == "DISK"; });
                    }
                    if (!pick) pick = findProduce("vehicle", [](const std::string& t) { return t == "LTNK"; });
                    if (!pick) pick = findProduce("vehicle", [](const std::string& t) { return t == "YTNK" || t == "MIND" || t == "DISK"; });
                }
                if (!pick) {
                    // generic fallback: best offered combat vehicle by score
                    double best = -1;
                    for (const auto& a : acts) {
                        if (a.kind != "produce" || a.category != "vehicle") continue;
                        if (!isVehCombat(a.type)) continue;
                        auto* sp = specOf(a.type);
                        if (!sp) continue;
                        double val = (sp->dps + sp->dps_light * 0.5) * sp->hp / std::max(1, sp->cost);
                        if (airThreat && sp->aa) val *= 2.0;
                        if (val > best) { best = val; pick = &a; }
                    }
                }
            }
            if (pick) {
                if (credits >= 0) ob.addAction(*pick, "", "vehicle");
            }
        }

        // Infantry lane
        if (!laneActive("infantry") && (allowUnitStart || (aggressiveEarly && aaInfCount < 3))) {
            const Act* pick = nullptr;
            // engineer for capturable buildings (near first)
            if (aggressiveEarly ? (countLab > 0 || frame > 9000) : true) {
                if (captureTargetsNear > 0 && ownEngineerCount < captureTargetsNear && credits >= 100) {
                    pick = findProduce("infantry", predEngineer);
                } else if (captureTargetsNear == 0 && captureTargetsFar > 0 && ownEngineerCount < std::min(2, captureTargetsFar) && frame > 800 && credits >= 300) {
                    pick = findProduce("infantry", predEngineer);
                }
            }
            if (!pick && aggressiveEarly && aaInfCount < 3 && frame > 15000 && credits >= 400) {
                pick = findProduce("infantry", predAAInf);
            }
            if (!pick && airThreat && aaInfCount < 1) {
                pick = findProduce("infantry", predAAInf);
            }
            // One cheap scout while enemy base is still unknown.
            if (!pick && !aggressiveEarly && enemyBld.empty() && frame > 800 && credits >= 250) {
                bool haveScoutInf = false;
                for (const auto& u : units) {
                    auto* sp = specOf(u.type);
                    if (sp && sp->cat == 'I' && sp->combat && !sp->engineer && sp->cost <= 250) { haveScoutInf = true; break; }
                }
                if (!haveScoutInf) pick = findProduce("infantry", predCheapInf);
            }
            // Early cheap infantry are skipped in favor of vehicles and static defense.
            int earlyInfTarget = 0;
            (void)earlyInfTarget;
            // special infantry sometimes (sniper/desolator)
            if (!pick && countLab > 0 && credits > 700 && frame > 2500) {
                if (side == 6 && (combatInfCount % 6 == 5))
                    pick = findProduce("infantry", [](const std::string& t) { return t == "DESO"; });
                if (side == 4 && (combatInfCount % 6 == 5))
                    pick = findProduce("infantry", [](const std::string& t) { return t == "SNIPE"; });
            }
            if (pick) ob.addAction(*pick, "", "infantry");
        }

        // Defense lane
        int richNearDef = resourceCountNear(bcx, bcy, 32, frame);
        const bool defenseBlackout = (countPower > 0 && powerOut == 0 && powerDrain > 0);
        const int defensePowerMargin = defenseBlackout ? 1000 : (powerOut - powerDrain);
        int earlyTowerTarget = 1;
        bool earlyTowerNeed = countRadar > 0 && countTower < earlyTowerTarget;
        if (!laneActive("defense") && (allowUnitStart || baseThreat || earlyTowerNeed || aggressiveEarly) &&
            (!laneActive("vehicle") || baseThreat || earlyTowerNeed || aggressiveEarly)) {
            const Act* pick = nullptr;
            // AA first when enemy aircraft are actually overhead
            if (airThreat && countAAdef < 1) {
                int bestCost = std::numeric_limits<int>::max();
                for (const auto& a : acts) {
                    if (a.kind != "produce" || a.category != "defense") continue;
                    if (!isAADefenseType(a.type) && a.type != "YAGGUN") continue;
                    auto* sp = specOf(a.type);
                    if (sp && sp->cost < bestCost) { bestCost = sp->cost; pick = &a; }
                }
            }
            // Cheap pillboxes early (2 normal, 4 under base attack).
            int wantPillbox = 2;
            if (!pick && countPillbox < wantPillbox && countBarracks > 0 && (frame > 800 || baseThreat) && credits >= 150) {
                for (const auto& a : acts) {
                    if (a.kind != "produce" || a.category != "defense") continue;
                    if (a.type == "GAPILL" || a.type == "NALASR") { pick = &a; break; }
                }
            }
            // Prism / Tesla / Gattling base towers (1 early, 2 under pressure/late)
            int wantTowers = (baseThreat || frame > 20000 || aggressiveEarly) ? 2 : 1;
            int towerCash = (countTower >= 1) ? (aggressiveEarly ? 150 : 300) : 300;
            if (!pick && countTower < wantTowers && countRadar > 0 && credits >= towerCash &&
                defensePowerMargin >= 85) {
                for (const auto& a : acts) {
                    if (a.kind != "produce" || a.category != "defense") continue;
                    if (isBaseTowerType(a.type)) { pick = &a; break; }
                }
            }
            // Dedicated AA when aircraft actually appear (or very late).
            int wantAA = airThreat ? 1 : (frame > 12000 ? 1 : 0);
            if (!pick && countRadar > 0 && countTower >= 1 && countAAdef < wantAA &&
                credits >= 300 && defensePowerMargin >= 20) {
                for (const auto& a : acts) {
                    if (a.kind != "produce" || a.category != "defense") continue;
                    if (isAADefenseType(a.type)) { pick = &a; break; }
                }
            }
            if (pick) ob.addAction(*pick, "", "defense");
        }

        // Naval lane
        if (!laneActive("naval") && countYard > 0 && allowUnitStart) {
            const Act* pick = nullptr;
            bool wantAA = airThreat;
            if (family == 0) {
                if (wantAA) pick = findProduce("naval", [](const std::string& t) { return t == "AEGIS"; });
                if (!pick) pick = findProduce("naval", [](const std::string& t) { return t == "DEST"; });
                if (!pick) pick = findProduce("naval", [](const std::string& t) { return t == "CARRIER" || t == "AEGIS" || t == "DLPH"; });
            } else if (family == 1) {
                if (wantAA) pick = findProduce("naval", [](const std::string& t) { return t == "HYD"; });
                if (!pick && countLab > 0 && credits > 1500) pick = findProduce("naval", [](const std::string& t) { return t == "DRED"; });
                if (!pick) pick = findProduce("naval", [](const std::string& t) { return t == "SUB"; });
                if (!pick) pick = findProduce("naval", [](const std::string& t) { return t == "DRED" || t == "HYD" || t == "SQP"; });
            } else {
                if (!pick) pick = findProduce("naval", [](const std::string& t) { return t == "BSUB"; });
                if (!pick) pick = findProduce("naval", [](const std::string& t) { return t == "HYD" || t == "AEGIS" || t == "DEST" || t == "DRED"; });
            }
            if (!pick) {
                double best = -1;
                for (const auto& a : acts) {
                    if (a.kind != "produce" || a.category != "naval") continue;
                    auto* sp = specOf(a.type);
                    if (!sp || !sp->combat) continue;
                    double val = (sp->dps + sp->hp * 0.05) / std::max(1, sp->cost);
                    if (val > best) { best = val; pick = &a; }
                }
            }
            if (pick && credits >= 100) ob.addAction(*pick, "", "naval");
        }

        // ---------- 5. engineer capture / movement ----------
        // Build action map for capture candidates
        std::unordered_map<std::string, std::unordered_map<std::string, const Act*>> captureActs; // unit -> target -> act
        for (const auto& a : acts) {
            if (a.kind == "capture" && !a.unit.empty() && !a.target.empty()) {
                captureActs[a.unit][a.target] = &a;
            }
        }
        auto currentEnemyAt = [&](int x, int y) -> const Unit* {
            for (const auto& e : enemies) if (e.x == x && e.y == y) return &e;
            return nullptr;
        };
        // Map neutral target coords to current alias if visible
        std::unordered_map<int, std::string> neutralAlias;
        for (const auto& n : neutrals) if (validCell(n.x, n.y)) neutralAlias[cellIdx(n.x, n.y)] = n.id;

        // Occupied building cells (to avoid moving onto objects).
        std::unordered_set<int> occupiedBld;
        for (const auto& b : buildings) if (validCell(b.x, b.y)) occupiedBld.insert(cellIdx(b.x, b.y));
        for (const auto& b : neutrals) if (validCell(b.x, b.y)) occupiedBld.insert(cellIdx(b.x, b.y));
        for (const auto& b : enemies) if (validCell(b.x, b.y) && (b.category == "building")) occupiedBld.insert(cellIdx(b.x, b.y));

        std::unordered_set<int> assignedTargets;
        for (const auto& u : units) {
            if (!isEngineer(u.type)) continue;
            if (!ob.actorFree(u.id)) continue;
            // if capture candidates are offered, pick a distinct valuable target
            auto it = captureActs.find(u.id);
            if (it != captureActs.end() && !it->second.empty()) {
                const Act* best = nullptr;
                int bestScore = std::numeric_limits<int>::max();
                for (const auto& kv : it->second) {
                    const Act* a = kv.second;
                    int tx = a->has_xy ? a->x : u.x;
                    int ty = a->has_xy ? a->y : u.y;
                    for (const auto& n : neutrals) {
                        if (n.id == a->target) { tx = n.x; ty = n.y; break; }
                    }
                    int key = validCell(tx, ty) ? cellIdx(tx, ty) : -1;
                    if (key >= 0 && assignedTargets.count(key)) continue;
                    int score = manhattan(u.x, u.y, tx, ty);
                    for (const auto& n : neutrals) {
                        if (n.id == a->target) {
                            if (n.type == "CAOILD") score -= 40;
                            else if (n.type == "CAOUTP" || n.type == "CAPOWR") score -= 25;
                            else if (n.type == "CAMACH" || n.type == "CASLAB") score -= 20;
                        }
                    }
                    if (score < bestScore) { bestScore = score; best = a; }
                }
                if (best) {
                    int tx = best->has_xy ? best->x : u.x;
                    int ty = best->has_xy ? best->y : u.y;
                    for (const auto& n : neutrals) if (n.id == best->target) { tx = n.x; ty = n.y; break; }
                    bool sameTarget = false;
                    auto oit = unitLastOrderTarget.find(u.id);
                    auto kit = unitLastOrderKind.find(u.id);
                    if (oit != unitLastOrderTarget.end() && kit != unitLastOrderKind.end() && kit->second == "capture" &&
                        oit->second.first == tx && oit->second.second == ty) sameTarget = true;
                    int lastOrder = -10000;
                    auto fit = unitLastOrderFrame.find(u.id);
                    if (fit != unitLastOrderFrame.end()) lastOrder = fit->second;
                    bool reissue = !sameTarget || (frame - lastOrder) > 40;
                    if (reissue) {
                        if (ob.addAction(*best, u.id, "")) {
                            unitLastOrderFrame[u.id] = frame;
                            unitLastOrderTarget[u.id] = {tx, ty};
                            unitLastOrderKind[u.id] = "capture";
                            if (validCell(tx, ty)) assignedTargets.insert(cellIdx(tx, ty));
                        }
                    } else if (validCell(tx, ty)) {
                        assignedTargets.insert(cellIdx(tx, ty));
                    }
                    continue;
                }
            }
            // otherwise move toward nearest capturable neutral building (if any)
            const NeutralB* target = nullptr;
            int bestScore = std::numeric_limits<int>::max();
            for (const auto& kv : neutralB) {
                const NeutralB& nb = kv.second;
                if (!isCapturableNeutralType(nb.type)) continue;
                if (validCell(nb.x, nb.y) && assignedTargets.count(cellIdx(nb.x, nb.y))) continue;
                int d = manhattan(u.x, u.y, nb.x, nb.y);
                int db = manhattan(nb.x, nb.y, bcx, bcy);
                if (db > 45) continue;
                int score = d + db / 3 - (nb.type == "CAOILD" ? 20 : 0);
                if (score < bestScore) { bestScore = score; target = &nb; }
            }
            if (target) {
                if (validCell(target->x, target->y)) assignedTargets.insert(cellIdx(target->x, target->y));
                // find free explored passable cell adjacent to the building
                int px = -1, py = -1;
                {
                    std::unordered_set<int> reserved;
                    std::unordered_set<int> occ = occAll;
                    if (validCell(target->x, target->y)) occ.insert(cellIdx(target->x, target->y));
                    for (int r = 1; r <= 3 && px < 0; ++r) {
                        int bestD = std::numeric_limits<int>::max();
                        for (int dx = -r; dx <= r; ++dx) {
                            for (int dy = -r; dy <= r; ++dy) {
                                if (std::max(std::abs(dx), std::abs(dy)) != r) continue;
                                int nx = target->x + dx, ny = target->y + dy;
                                if (!cellInsideExplored(nx, ny) || !cellPassable(nx, ny)) continue;
                                if (occ.count(cellIdx(nx, ny))) continue;
                                int d = manhattan(u.x, u.y, nx, ny);
                                if (d < bestD) { bestD = d; px = nx; py = ny; }
                            }
                        }
                    }
                }
                if (px >= 0 && manhattan(u.x, u.y, px, py) > 0) {
                    int ltx2 = -1, lty2 = -1;
                    auto ot2 = unitLastOrderTarget.find(u.id);
                    if (ot2 != unitLastOrderTarget.end()) { ltx2 = ot2->second.first; lty2 = ot2->second.second; }
                    int lf = -10000;
                    auto oit2 = unitLastOrderFrame.find(u.id);
                    if (oit2 != unitLastOrderFrame.end()) lf = oit2->second;
                    if (frame - lf >= 48) {
                        std::unordered_set<int> reserved;
                        const Act* ma = pickMoveAct(u, acts, px, py, false, occAll, reserved, ltx2, lty2, false);
                        if (ma && ob.addAction(*ma, u.id, "")) {
                            unitLastOrderFrame[u.id] = frame;
                            unitLastOrderTarget[u.id] = {ma->x, ma->y};
                            unitLastOrderKind[u.id] = "move";
                        }
                    }
                }
            }
        }

        // ---------- 6. harvester logic ----------
        std::unordered_map<std::string, std::vector<const Act*>> harvestActs;
        for (const auto& a : acts) {
            if (a.kind == "harvest" && !a.unit.empty() && a.has_xy) harvestActs[a.unit].push_back(&a);
        }
        // nearest refinery per harvester (helper lambda)
        auto nearestRefinery = [&](const Unit& u) -> std::pair<int,int> {
            int bestR = std::numeric_limits<int>::max();
            int rx = bcx, ry = bcy;
            for (const auto& b : buildings) if (isRefineryType(b.type)) {
                int d = manhattan(u.x, u.y, b.x, b.y);
                if (d < bestR) { bestR = d; rx = b.x; ry = b.y; }
            }
            return {rx, ry};
        };
        std::unordered_set<int> harvAssigned;
        for (const auto& u : units) {
            if (!isHarvester(u.type) || u.type == "SMIN") continue;
            if (!ob.actorFree(u.id)) continue;
            // progress tracking
            bool changed = false;
            auto ppIt = harvLastPos.find(u.id);
            auto pcIt = harvLastCargo.find(u.id);
            if (ppIt == harvLastPos.end() || pcIt == harvLastCargo.end()) {
                changed = true;
                harvLastPos[u.id] = {u.x, u.y};
                harvLastCargo[u.id] = u.cargo;
                harvProgressFrame[u.id] = frame;
            } else if (ppIt->second.first != u.x || ppIt->second.second != u.y || pcIt->second != u.cargo) {
                changed = true;
                ppIt->second = {u.x, u.y};
                pcIt->second = u.cargo;
                harvProgressFrame[u.id] = frame;
            }
            (void)changed;
            int lastOrder = -100000;
            auto oit = unitLastOrderFrame.find(u.id);
            if (oit != unitLastOrderFrame.end()) lastOrder = oit->second;
            std::string lastKind;
            auto kit = unitLastOrderKind.find(u.id);
            if (kit != unitLastOrderKind.end()) lastKind = kit->second;
            int lastTX = -1, lastTY = -1;
            auto ot = unitLastOrderTarget.find(u.id);
            if (ot != unitLastOrderTarget.end()) { lastTX = ot->second.first; lastTY = ot->second.second; }
            int lastProgress = harvProgressFrame.count(u.id) ? harvProgressFrame[u.id] : frame;
            bool stalled = (frame - lastProgress) > 150;
            auto tit = harvTargetCell.find(u.id);
            int targetCell = tit == harvTargetCell.end() ? -1 : tit->second;
            bool haveTarget = false;
            if (targetCell >= 0) {
                auto rit = resources.find(targetCell);
                if (rit != resources.end() && frame - rit->second.lastSeen <= 800) haveTarget = true;
            }

            // Emergency sell of a cheap boxing-in building if a harvester is trapped.
            if (stalled && frame - lastSellFrame > 240 && units.size() >= 0) {
                const Act* sellAct = nullptr;
                int bestCost = std::numeric_limits<int>::max();
                for (const auto& a : acts) {
                    if (a.kind != "sell") continue;
                    if (a.type == "GACNST" || isRefineryType(a.type) || isLabType(a.type) || isWarFactoryType(a.type)) continue;
                    for (const auto& b : buildings) {
                        if (b.type != a.type) continue;
                        if (manhattan(b.x, b.y, u.x, u.y) > 4) continue;
                        auto* bsp = specOf(b.type);
                        int c = bsp ? bsp->cost : 500;
                        if (c < bestCost) { bestCost = c; sellAct = &a; }
                        break;
                    }
                }
                if (sellAct && ob.addAction(*sellAct, sellAct->unit, "")) {
                    lastSellFrame = frame;
                    continue;
                }
            }
            // Carrying ore: let it auto-return to refinery, but nudge it if stuck.
            if (u.cargo > 0) {
                if (targetCell >= 0) harvAssigned.insert(targetCell);
                if (stalled && frame - lastOrder >= 32) {
                    auto [rx, ry] = nearestRefinery(u);
                    computeBfsField(rx, ry);
                    int uidx = validCell(u.x, u.y) ? cellIdx(u.x, u.y) : -1;
                    if (uidx >= 0 && bfsDist[uidx] >= 0) {
                        std::unordered_set<int> reserved;
                        const Act* ma = pickMoveAct(u, acts, rx, ry, false, occAll, reserved, lastTX, lastTY, false, true);
                        if (ma && ob.addAction(*ma, u.id, "")) {
                            unitLastOrderFrame[u.id] = frame;
                            unitLastOrderTarget[u.id] = {ma->x, ma->y};
                            unitLastOrderKind[u.id] = "move";
                            harvProgressFrame[u.id] = frame;
                        }
                    }
                }
                continue;
            }
            // Active harvest mission to a still-existing resource cell: leave it alone.
            if (lastKind == "harvest" && haveTarget && !stalled) {
                harvAssigned.insert(targetCell);
                continue;
            }
            // Choose a new harvest target from engine candidates.
            const Act* pick = nullptr;
            auto it = harvestActs.find(u.id);
            if (it != harvestActs.end() && !it->second.empty()) {
                auto [rx, ry] = nearestRefinery(u);
                int bestScore = std::numeric_limits<int>::max();
                for (const Act* a : it->second) {
                    if (!a->has_xy) continue;
                    int idx = validCell(a->x, a->y) ? cellIdx(a->x, a->y) : -1;
                    int score = manhattan(u.x, u.y, a->x, a->y) + manhattan(a->x, a->y, rx, ry) / 2;
                    if (idx >= 0) {
                        auto rit = resources.find(idx);
                        if (rit != resources.end() && rit->second.type == 3) score -= 6;
                        if (harvAssigned.count(idx)) score += 100;
                    }
                    if (score < bestScore) { bestScore = score; pick = a; }
                }
            }
            if (pick) {
                int idx = cellIdx(pick->x, pick->y);
                harvAssigned.insert(idx);
                if (ob.addAction(*pick, u.id, "")) {
                    unitLastOrderFrame[u.id] = frame;
                    unitLastOrderTarget[u.id] = {pick->x, pick->y};
                    unitLastOrderKind[u.id] = "harvest";
                    harvProgressFrame[u.id] = frame;
                    harvTargetCell[u.id] = idx;
                }
                continue;
            }
            // No harvest candidate: persist a resource destination and travel there.
            int rx = -1, ry = -1;
            bool reusedTarget = false;
            if (targetCell >= 0) {
                auto rit = resources.find(targetCell);
                if (rit != resources.end() && frame - rit->second.lastSeen <= 800) {
                    rx = targetCell % GRID; ry = targetCell / GRID;
                    reusedTarget = true;
                }
            }
            if (!reusedTarget) {
                for (int tries = 0; tries < 8; ++tries) {
                    if (!bestResourceFor(u, buildings, frame, occAll, rx, ry)) { rx = -1; ry = -1; break; }
                    int rIdx = validCell(rx, ry) ? cellIdx(rx, ry) : -1;
                    if (rIdx < 0 || !cellPassable(rx, ry)) { if (rIdx >= 0) resources.erase(rIdx); rx = -1; ry = -1; continue; }
                    computeBfsField(rx, ry);
                    int uidx = validCell(u.x, u.y) ? cellIdx(u.x, u.y) : -1;
                    if (uidx >= 0 && bfsDist[uidx] >= 0) {
                        harvTargetCell[u.id] = rIdx;
                        break;
                    }
                    // Unreachable resource cell (cliff pocket/island): forget it.
                    resources.erase(rIdx);
                    rx = -1; ry = -1;
                }
            }
            if (rx >= 0) {
                int rIdx = validCell(rx, ry) ? cellIdx(rx, ry) : -1;
                if (rIdx >= 0) harvAssigned.insert(rIdx);
                computeBfsField(rx, ry);
                int uidx = validCell(u.x, u.y) ? cellIdx(u.x, u.y) : -1;
                if (uidx < 0 || bfsDist[uidx] < 0) {
                    harvTargetCell.erase(u.id);
                    if (rIdx >= 0) resources.erase(rIdx);
                } else {
                    int dist = manhattan(u.x, u.y, rx, ry);
                    if (dist <= 2 && reusedTarget) {
                        // reached an exhausted/stale location: forget it
                        harvTargetCell.erase(u.id);
                    } else if (dist > 2 && (frame - lastOrder) >= 32) {
                        std::unordered_set<int> reserved;
                        const Act* ma = pickMoveAct(u, acts, rx, ry, false, occAll, reserved, lastTX, lastTY, false, true);
                        if (ma && ob.addAction(*ma, u.id, "")) {
                            unitLastOrderFrame[u.id] = frame;
                            unitLastOrderTarget[u.id] = {ma->x, ma->y};
                            unitLastOrderKind[u.id] = "move";
                            if (rIdx >= 0) harvTargetCell[u.id] = rIdx;
                        }
                    }
                }
            }
        }

        // ---------- 7. combat units ----------
        // Build attack candidate lookup: unit -> target -> act
        std::unordered_map<std::string, std::unordered_map<std::string, const Act*>> attackActs;
        for (const auto& a : acts) {
            if (a.kind == "attack" && !a.unit.empty() && !a.target.empty()) {
                attackActs[a.unit][a.target] = &a;
            }
        }
        std::vector<const Unit*> combat;
        for (const auto& u : units) {
            auto* sp = specOf(u.type);
            if (isEngineer(u.type) || isHarvester(u.type) || isMcv(u.type) || isDog(u.type)) continue;
            bool isCombat = false;
            if (sp) isCombat = sp->combat;
            if (!sp) {
                if (u.category == "infantry" || u.category == "vehicle" || u.category == "aircraft" || u.category == "naval")
                    isCombat = true;
            }
            if (isCombat && u.category != "building") combat.push_back(&u);
        }
        if (!combat.empty()) {
            int mainCX = bcx, mainCY = bcy;
            for (const auto& b : buildings) if (isConstructionYard(b.type)) { mainCX = b.x; mainCY = b.y; break; }

            // Strategic target: nearest non-capturable enemy building.
            int stratTX = -1, stratTY = -1;
            bool haveStrat = false;
            if (!enemyBld.empty()) {
                auto pickStrat = [&](bool includeCapturable) {
                    int bestScore = std::numeric_limits<int>::max();
                    for (const auto& kv : enemyBld) {
                        const EnemyB& eb = kv.second;
                        if (!includeCapturable && isCapturableNeutralType(eb.type)) continue;
                        int d = manhattan(eb.x, eb.y, bcx, bcy);
                        int score = d;
                        if (isConstructionYard(eb.type)) score -= 25;
                        else if (isRefineryType(eb.type)) score -= 12;
                        else if (isWarFactoryType(eb.type)) score -= 10;
                        if (score < bestScore) { bestScore = score; stratTX = eb.x; stratTY = eb.y; haveStrat = true; }
                    }
                };
                pickStrat(false);
                if (!haveStrat) pickStrat(true);
            }

            // Scout: fastest combat unit while the enemy base is unknown.
            if (!haveStrat) {
                const Unit* bestScout = nullptr;
                int bestSpeed = -1;
                int bestCost = std::numeric_limits<int>::max();
                for (const Unit* up : combat) {
                    auto* sp = specOf(up->type);
                    int spd = sp ? sp->speed : 4;
                    int c = sp ? sp->cost : 500;
                    if (spd > bestSpeed ||
                        (spd == bestSpeed && (c < bestCost || (c == bestCost && up->id < (bestScout ? bestScout->id : std::string()))))) {
                        bestSpeed = spd; bestCost = c; bestScout = up;
                    }
                }
                scoutId = bestScout ? bestScout->id : std::string();
            }

            // Once the main fight is over and no enemy base is known, sweep the map with
            // several fast tanks to find expanded/hidden enemy bases quickly.
            bool multiExplore = !haveStrat && frame > 7000;
            std::unordered_set<std::string> explorerIds;
            if (multiExplore) {
                std::vector<const Unit*> sweepers = combat;
                std::sort(sweepers.begin(), sweepers.end(), [&](const Unit* a, const Unit* b) {
                    auto* sa = specOf(a->type); auto* sb = specOf(b->type);
                    int va = sa ? sa->speed : 4, vb = sb ? sb->speed : 4;
                    if (va != vb) return va > vb;
                    return a->id < b->id;
                });
                int take = std::min(12, static_cast<int>(sweepers.size()));
                for (int i = 0; i < take; ++i) explorerIds.insert(sweepers[i]->id);
            }

            // Classify main attack units (long range / tech) vs home defenders.
            auto isAttackerType = [&](const Unit& u) -> bool {
                if (family == 0) return u.type == "SREF" || u.type == "MGTK";
                if (family == 1) return u.type == "V3" || u.type == "APOC";
                return u.type == "YTNK" || u.type == "DISK" || u.type == "MIND" || u.type == "LTNK";
            };
            std::vector<const Unit*> attackers;
            for (const Unit* up : combat) if (isAttackerType(*up)) attackers.push_back(up);
            if (!multiExplore && frame > 7000 && attackers.empty() && noEnemyBldVisibleSteps > 60) {
                multiExplore = true;
                std::vector<const Unit*> sweepers = combat;
                std::sort(sweepers.begin(), sweepers.end(), [&](const Unit* a, const Unit* b) {
                    auto* sa = specOf(a->type); auto* sb = specOf(b->type);
                    int va = sa ? sa->speed : 4, vb = sb ? sb->speed : 4;
                    if (va != vb) return va > vb;
                    return a->id < b->id;
                });
                int take = std::min(12, static_cast<int>(sweepers.size()));
                for (int i = 0; i < take; ++i) explorerIds.insert(sweepers[i]->id);
            }

            // Only the attacking group's own position decides whether it breaks off to defend home.
            int agx = mainCX, agy = mainCY;
            if (!attackers.empty()) {
                long long axs = 0, ays = 0;
                for (const Unit* up : attackers) { axs += up->x; ays += up->y; }
                agx = static_cast<int>(axs / static_cast<long long>(attackers.size()));
                agy = static_cast<int>(ays / static_cast<long long>(attackers.size()));
            } else {
                long long allX = 0, allY = 0;
                for (const Unit* up : combat) { allX += up->x; allY += up->y; }
                agx = static_cast<int>(allX / static_cast<long long>(combat.size()));
                agy = static_cast<int>(allY / static_cast<long long>(combat.size()));
            }
            bool attackersAtHome = manhattan(agx, agy, mainCX, mainCY) <= 18;
            bool defenseMode = baseThreat && attackersAtHome;
            if (!haveStrat || attackers.empty()) attackCommitted = false;
            if (!attackCommitted) {
                if (family == 0) attackCommitted = static_cast<int>(attackers.size()) >= (preferExploreFast ? 6 : 4);
                else attackCommitted = static_cast<int>(attackers.size()) >= 3 ||
                                       (countLab > 0 && countTechUnits >= 2 && combat.size() >= 5);
            }
            bool attackMode = haveStrat && !defenseMode && attackCommitted && !attackers.empty();

            // Group used for focus selection: attackers while pushing, all combat at home.
            const std::vector<const Unit*>& focusGroup = attackMode ? attackers : combat;
            long long gxs = 0, gys = 0;
            for (const Unit* up : focusGroup) { gxs += up->x; gys += up->y; }
            int gx = focusGroup.empty() ? agx : static_cast<int>(gxs / static_cast<long long>(focusGroup.size()));
            int gy = focusGroup.empty() ? agy : static_cast<int>(gys / static_cast<long long>(focusGroup.size()));
            bool groupNearBasePre = manhattan(gx, gy, mainCX, mainCY) <= 18;

            // Score and pick a sticky focus target.
            const int nEnemies = static_cast<int>(enemies.size());
            std::vector<int> enemyScore(nEnemies, 0);
            for (int i = 0; i < nEnemies; ++i) {
                const Unit& e = enemies[i];
                auto* sp = specOf(e.type);
                int pri = 50;
                bool isBld = (e.category == "building") || (sp && sp->building);
                if (isBld) {
                    if (isConstructionYard(e.type)) pri = 145;
                    else if (isSuperWeaponBuilding(e.type)) pri = 140;
                    else if (isWarFactoryType(e.type)) pri = 128;
                    else if (isRefineryType(e.type)) pri = 112;
                    else if (isGroundDefenseType(e.type) || isBaseTowerType(e.type)) pri = 170;
                    else if (isAADefenseType(e.type)) pri = airThreat ? 110 : 20;
                    else if (isBarracksType(e.type)) pri = 88;
                    else if (isRadarType(e.type)) pri = 84;
                    else if (isCapturableNeutralType(e.type)) pri = 10;
                    else pri = 70;
                } else {
                    int cost = sp ? sp->cost : 300;
                    pri = 95 + (sp ? static_cast<int>(std::min(60.0f, sp->dps + sp->dps_light / 2.0f) / 2.0f) : 0) + std::min(40, cost / 25);
                    if (isHarvester(e.type)) pri = 95;
                    if (isEngineer(e.type)) pri = 55;
                    if (isMcv(e.type)) pri = 155;
                    if (isDog(e.type)) pri = 40;
                    pri += (100 - e.health) / 5;
                }
                if (manhattan(e.x, e.y, gx, gy) <= 18) pri += 55;
                if (groupNearBasePre && manhattan(e.x, e.y, bcx, bcy) <= 24) pri += 60;
                if (!isBld) {
                    int nearHarv = 9999;
                    bool groupNearHarv = false;
                    for (const auto& hu : units) if (isHarvester(hu.type)) {
                        int dh = manhattan(e.x, e.y, hu.x, hu.y);
                        if (dh < nearHarv) nearHarv = dh;
                        if (manhattan(gx, gy, hu.x, hu.y) <= 18) groupNearHarv = true;
                    }
                    if (nearHarv <= 12 && groupNearHarv) pri += 70;
                }
                enemyScore[i] = pri;
            }
            const Unit* focusEnemy = nullptr;
            {
                auto considerEnemies = [&](int maxDist) -> std::pair<const Unit*, int> {
                    int bestScore = std::numeric_limits<int>::min();
                    const Unit* bestEnemy = nullptr;
                    for (int i = 0; i < nEnemies; ++i) {
                        const Unit& e = enemies[i];
                        if (!groupNearBasePre && manhattan(e.x, e.y, mainCX, mainCY) <= 18) continue;
                        int dg = manhattan(e.x, e.y, gx, gy);
                        if (maxDist > 0 && dg > maxDist) continue;
                        int sc = enemyScore[i] * 3 - dg * 20 - manhattan(e.x, e.y, bcx, bcy) / 2;
                        if (sc > bestScore) { bestScore = sc; bestEnemy = &e; }
                    }
                    return {bestEnemy, bestScore};
                };
                auto [bestEnemy, bestScore] = considerEnemies(16);
                if (!bestEnemy) { auto alt = considerEnemies(32); bestEnemy = alt.first; bestScore = alt.second; }
                if (!bestEnemy) { auto alt = considerEnemies(0); bestEnemy = alt.first; bestScore = alt.second; }
                const Unit* cur = nullptr;
                int curSc = std::numeric_limits<int>::min();
                if (!focusTargetId.empty()) {
                    for (int i = 0; i < nEnemies; ++i) {
                        if (enemies[i].id == focusTargetId) {
                            if (manhattan(enemies[i].x, enemies[i].y, gx, gy) <= 50) {
                                cur = &enemies[i];
                                curSc = enemyScore[i] * 3 - manhattan(enemies[i].x, enemies[i].y, gx, gy) * 20 - manhattan(enemies[i].x, enemies[i].y, bcx, bcy) / 2;
                            }
                            break;
                        }
                    }
                }
                if (cur && bestEnemy && curSc >= bestScore - 60) focusEnemy = cur;
                else focusEnemy = bestEnemy;
                focusTargetId = focusEnemy ? focusEnemy->id : std::string();
            }

            // Staging point near the forward base tower / construction yard.
            int stageX = bcx, stageY = bcy;
            {
                int anchorX = bcx, anchorY = bcy;
                for (const auto& b : buildings) if (isConstructionYard(b.type)) { anchorX = b.x; anchorY = b.y; break; }
                auto [mx, my] = mapCenter();
                int desiredX = anchorX + ((mx > anchorX) ? 1 : (mx < anchorX ? -1 : 0)) * 4;
                int desiredY = anchorY + ((my > anchorY) ? 1 : (my < anchorY ? -1 : 0)) * 4;
                const Unit* fwdTower = nullptr;
                int bestTowerD = std::numeric_limits<int>::max();
                for (const auto& b : buildings) {
                    if (!isBaseTowerType(b.type)) continue;
                    int d = manhattan(b.x, b.y, mx, my);
                    if (d < bestTowerD) { bestTowerD = d; fwdTower = &b; }
                }
                if (fwdTower) {
                    int tdx = (anchorX > fwdTower->x) ? 1 : (anchorX < fwdTower->x ? -1 : 0);
                    int tdy = (anchorY > fwdTower->y) ? 1 : (anchorY < fwdTower->y ? -1 : 0);
                    desiredX = fwdTower->x + tdx * 3;
                    desiredY = fwdTower->y + tdy * 3;
                }
                int sx, sy;
                if (findNearbyPassable(desiredX, desiredY, 8, sx, sy)) { stageX = sx; stageY = sy; }
                else {
                    int tmpX, tmpY;
                    if (findNearbyPassable(anchorX, anchorY, 10, tmpX, tmpY)) { stageX = tmpX; stageY = tmpY; }
                }
            }
            lastStageX = stageX; lastStageY = stageY;

            // Exploration goal update for the scout.
            int scoutX = gx, scoutY = gy;
            if (!scoutId.empty()) {
                for (const Unit* up : combat) if (up->id == scoutId) { scoutX = up->x; scoutY = up->y; break; }
            }
            if (!haveStrat) {
                if (scoutX != lastScoutPosX || scoutY != lastScoutPosY) {
                    lastScoutPosX = scoutX; lastScoutPosY = scoutY;
                    lastScoutMoveFrame = frame;
                }
                int distGoal = exploreGoalValid ? manhattan(scoutX, scoutY, exploreGoalX, exploreGoalY) : 9999;
                if (!exploreGoalValid || frame - exploreGoalFrame > 240 || distGoal <= 2 ||
                    frame - lastScoutMoveFrame > 60) {
                    if (exploreGoalValid && distGoal > 2 && frame - lastScoutMoveFrame > 60) {
                        exploreRejectX = exploreGoalX; exploreRejectY = exploreGoalY;
                    }
                    int tx0, ty0;
                    if (pickExploreTarget(tx0, ty0, scoutX, scoutY)) {
                        exploreGoalX = tx0; exploreGoalY = ty0;
                        exploreGoalValid = true;
                    }
                    exploreGoalFrame = frame;
                }
            } else {
                exploreGoalValid = false;
            }

            // BFS field toward current movement objective.
            int goalX = stageX, goalY = stageY;
            bool movingToEnemyBase = attackMode && haveStrat && !defenseMode;
            if (movingToEnemyBase) { goalX = stratTX; goalY = stratTY; }
            else if (!haveStrat && exploreGoalValid) { goalX = exploreGoalX; goalY = exploreGoalY; }
            computeBfsField(goalX, goalY);
            if (movingToEnemyBase) {
                bool anyReach = false;
                for (const Unit* up : attackers) {
                    if (validCell(up->x, up->y) && bfsDist[cellIdx(up->x, up->y)] >= 0) { anyReach = true; break; }
                }
                bool nearbyEnemy = false;
                for (const auto& e : enemies) {
                    if (manhattan(e.x, e.y, gx, gy) <= 24) { nearbyEnemy = true; break; }
                }
                if (!anyReach && !nearbyEnemy) {
                    // Route isn't revealed yet: explore toward the target to open a path.
                    movingToEnemyBase = false;
                    attackMode = false;
                    defenseMode = false;
                    multiExplore = true;
                    explorerIds.clear();
                    if (multiExplore) {
                        for (const Unit* up : combat) explorerIds.insert(up->id);
                    }
                    exploreTowardTarget = true;
                    exploreTowardX = stratTX; exploreTowardY = stratTY;
                }
            }

            // For an Allied push, escort a few MBTs alongside the lead Prism Tank as a screen.
            int anchorX = -1, anchorY = -1;
            std::unordered_set<std::string> escortIds;
            bool havePrismAttacker = false;
            for (const Unit* up : attackers) if (up->type == "SREF" || up->type == "MGTK") { havePrismAttacker = true; break; }
            if (movingToEnemyBase && family == 0 && havePrismAttacker && !attackers.empty()) {
                int bestAD = std::numeric_limits<int>::max();
                for (const Unit* up : attackers) {
                    if (!validCell(up->x, up->y)) continue;
                    int d = bfsDist[cellIdx(up->x, up->y)];
                    if (d >= 0 && d < bestAD) { bestAD = d; anchorX = up->x; anchorY = up->y; }
                }
                if (anchorX < 0) { anchorX = attackers[0]->x; anchorY = attackers[0]->y; }
                std::vector<const Unit*> tanks;
                for (const Unit* up : combat) {
                    if (up->type == "MTNK" || up->type == "TNKD") tanks.push_back(up);
                }
                std::sort(tanks.begin(), tanks.end(), [&](const Unit* a, const Unit* b) {
                    int da = validCell(a->x, a->y) ? bfsDist[cellIdx(a->x, a->y)] : 9999;
                    int db = validCell(b->x, b->y) ? bfsDist[cellIdx(b->x, b->y)] : 9999;
                    if (da != db) return da < db;
                    return a->id < b->id;
                });
                int maxEsc = std::max(0, static_cast<int>(tanks.size()) - 2);
                maxEsc = std::min(3, maxEsc);
                for (int i = 0; i < maxEsc; ++i) escortIds.insert(tanks[i]->id);
            }

            // Helper to decide if an enemy threatens the base (for home defenders).
            auto enemyThreatensBase = [&](const Unit& e) -> bool {
                auto* esp = specOf(e.type);
                bool isBld = e.category == "building" || (esp && esp->building);
                if (isBld) {
                    bool armed = (esp && esp->combat) || isGroundDefenseType(e.type) || isAADefenseType(e.type) || isBaseTowerType(e.type);
                    bool capturable = isCapturableNeutralType(e.type);
                    if (!armed && !capturable) return false;
                    if (manhattan(e.x, e.y, mainCX, mainCY) <= 20) return true;
                    for (const auto& b : buildings) if (manhattan(e.x, e.y, b.x, b.y) <= 11) return true;
                    return false;
                }
                if (isHarvester(e.type) || isMcv(e.type)) return false;
                if (manhattan(e.x, e.y, mainCX, mainCY) <= 22) return true;
                for (const auto& hu : units) if (isHarvester(hu.type) && manhattan(e.x, e.y, hu.x, hu.y) <= 11) return true;
                for (const auto& b : buildings) if (manhattan(e.x, e.y, b.x, b.y) <= 10) return true;
                return false;
            };

            std::unordered_set<int> reservedTargets;
            for (const Unit* up : combat) {
                const Unit& u = *up;
                if (!ob.actorFree(u.id)) continue;
                auto* usp = specOf(u.type);
                int weaponR = usp ? static_cast<int>(usp->range) : 5;
                int engageR = weaponR + 3;
                bool isAttacker = movingToEnemyBase && isAttackerType(u);
                bool isEscort = movingToEnemyBase && escortIds.count(u.id) != 0;
                bool isExplorer = multiExplore && explorerIds.count(u.id) != 0;
                // Ranged siege units back off if an enemy closes inside their comfort range.
                if (weaponR >= 8 && u.type == "SREF" && (isAttacker || aggressiveEarly)) {
                    int nearest = std::numeric_limits<int>::max();
                    const Unit* nearE = nullptr;
                    for (const auto& e : enemies) {
                        int de = manhattan(u.x, u.y, e.x, e.y);
                        if (de < nearest) { nearest = de; nearE = &e; }
                    }
                    if (nearE && nearest <= weaponR - 2) {
                        const Act* retreat = nullptr;
                        int bestScore = std::numeric_limits<int>::min();
                        for (const auto& a : acts) {
                            if (a.unit != u.id) continue;
                            if (a.kind != "attack_move" && a.kind != "move") continue;
                            if (!a.has_xy) continue;
                            if (!validCell(a.x, a.y) || (a.x == u.x && a.y == u.y)) continue;
                            int idx = cellIdx(a.x, a.y);
                            if (occAll.count(idx) || reservedTargets.count(idx)) continue;
                            int newMin = std::numeric_limits<int>::max();
                            for (const auto& e : enemies) newMin = std::min(newMin, manhattan(a.x, a.y, e.x, e.y));
                            if (newMin <= nearest) continue;
                            int score = newMin * 20 - (haveStrat ? manhattan(a.x, a.y, stratTX, stratTY) : manhattan(a.x, a.y, mainCX, mainCY));
                            if (score > bestScore) { bestScore = score; retreat = &a; }
                        }
                        if (retreat && ob.addAction(*retreat, u.id, "")) {
                            reservedTargets.insert(cellIdx(retreat->x, retreat->y));
                            unitLastOrderFrame[u.id] = frame;
                            unitLastOrderTarget[u.id] = {retreat->x, retreat->y};
                            unitLastOrderKind[u.id] = "move";
                            unitLastAttackTarget.erase(u.id);
                            continue;
                        }
                    }
                }
                const Unit* tgt = nullptr;

                if (isEscort) {
                    int bestD = std::numeric_limits<int>::max();
                    const Unit* bestE = nullptr;
                    for (const auto& e : enemies) {
                        int de = manhattan(u.x, u.y, e.x, e.y);
                        if (de > engageR) continue;
                        if (de < bestD) { bestD = de; bestE = &e; }
                    }
                    if (bestE) tgt = bestE;
                    else if (focusEnemy && manhattan(u.x, u.y, focusEnemy->x, focusEnemy->y) <= engageR) tgt = focusEnemy;
                } else if (isAttacker) {
                    if (focusEnemy && manhattan(u.x, u.y, focusEnemy->x, focusEnemy->y) <= engageR) tgt = focusEnemy;
                } else {
                    // Home defender: pick the nearest threatening enemy within response range.
                    bool nearBase = manhattan(u.x, u.y, mainCX, mainCY) <= 24;
                    if (!nearBase) {
                        for (const auto& hu : units) if (isHarvester(hu.type) && manhattan(u.x, u.y, hu.x, hu.y) <= 14) { nearBase = true; break; }
                    }
                    if (nearBase) {
                        int bestScore = std::numeric_limits<int>::max();
                        const Unit* bestE = nullptr;
                        for (const auto& e : enemies) {
                            int de = manhattan(u.x, u.y, e.x, e.y);
                            if (aggressiveEarly) {
                                if (de > 20) continue;
                                bool threat = enemyThreatensBase(e);
                                if (!threat && de > engageR) continue;
                                if (!threat && de > weaponR) continue;
                                if (manhattan(e.x, e.y, mainCX, mainCY) > 14) {
                                    bool closeBuilding = false;
                                    for (const auto& bb : buildings) if (manhattan(e.x, e.y, bb.x, bb.y) <= 8) { closeBuilding = true; break; }
                                    bool closeHarv = false;
                                    for (const auto& hu : units) if (isHarvester(hu.type) && manhattan(e.x, e.y, hu.x, hu.y) <= 8) { closeHarv = true; break; }
                                    if (!closeBuilding && !closeHarv) continue;
                                }
                                auto* esp = specOf(e.type);
                                int ecost = esp ? esp->cost : 300;
                                int score = de * 10 - ecost / 2;
                                if (isEngineer(e.type)) {
                                    int bd = 99;
                                    for (const auto& bb : buildings) bd = std::min(bd, manhattan(e.x, e.y, bb.x, bb.y));
                                    if (bd <= 12) score -= 500;
                                }
                                if (score < bestScore) { bestScore = score; bestE = &e; }
                            } else {
                                if (de > 18) continue;
                                bool threat = enemyThreatensBase(e);
                                if (!threat && de > engageR) continue;
                                if (!threat && de > weaponR) continue;
                                if (de < bestScore) { bestScore = de; bestE = &e; }
                            }
                        }
                        tgt = bestE;
                    } else if (focusEnemy && manhattan(u.x, u.y, focusEnemy->x, focusEnemy->y) <= weaponR) {
                        tgt = focusEnemy;
                    }
                }

                int lastOrder = -1000;
                auto oit = unitLastOrderFrame.find(u.id);
                if (oit != unitLastOrderFrame.end()) lastOrder = oit->second;
                bool cooldown = (frame - lastOrder) >= 48;
                int lox = -1, loy = -1;
                std::string lastKind;
                auto ot = unitLastOrderTarget.find(u.id);
                if (ot != unitLastOrderTarget.end()) { lox = ot->second.first; loy = ot->second.second; }
                auto kit = unitLastOrderKind.find(u.id);
                if (kit != unitLastOrderKind.end()) lastKind = kit->second;
                bool nearLastTarget = (lox < 0) || (manhattan(u.x, u.y, lox, loy) <= 1);

                if (tgt) {
                    int dfTgt = manhattan(u.x, u.y, tgt->x, tgt->y);
                    bool sameTarget = false;
                    auto lat2 = unitLastAttackTarget.find(u.id);
                    if (lastKind == "attack" && lat2 != unitLastAttackTarget.end() && lat2->second == tgt->id) sameTarget = true;
                    bool oldOrder = sameTarget && (frame - lastOrder) < 240;
                    if (!oldOrder) {
                        auto ait = attackActs.find(u.id);
                        if (ait != attackActs.end()) {
                            auto tit = ait->second.find(tgt->id);
                            if (tit != ait->second.end()) {
                                if (ob.addAction(*tit->second, u.id, "")) {
                                    unitLastOrderFrame[u.id] = frame;
                                    unitLastOrderTarget[u.id] = {lox, loy};
                                    unitLastOrderKind[u.id] = "attack";
                                    unitLastAttackTarget[u.id] = tgt->id;
                                    reservedTargets.insert(cellIdx(tgt->x, tgt->y));
                                }
                                continue;
                            }
                        }
                        if (cooldown || nearLastTarget) {
                            const Act* ma = pickApproachAct(u, acts, tgt->x, tgt->y, weaponR, occAll, reservedTargets, lox, loy);
                            if (!ma && dfTgt > weaponR) {
                                ma = pickMoveAct(u, acts, tgt->x, tgt->y, true, occAll, reservedTargets, lox, loy, false);
                            }
                            if (ma && ob.addAction(*ma, u.id, "")) {
                                reservedTargets.insert(cellIdx(ma->x, ma->y));
                                unitLastOrderFrame[u.id] = frame;
                                unitLastOrderTarget[u.id] = {ma->x, ma->y};
                                unitLastOrderKind[u.id] = "move";
                            }
                        }
                    }
                    continue;
                }

                unitLastAttackTarget.erase(u.id);
                int tx = -1, ty = -1;
                bool needMove = false;
                bool useBfsNow = false;
                if (isEscort && anchorX >= 0) {
                    tx = anchorX; ty = anchorY;
                    needMove = (manhattan(u.x, u.y, anchorX, anchorY) > 2);
                    useBfsNow = false;
                } else if (isAttacker) {
                    tx = stratTX; ty = stratTY;
                    needMove = true;
                    useBfsNow = true;
                } else if (isExplorer) {
                    ExpGoal& eg = unitExploreGoals[u.id];
                    bool needNew = (eg.x < 0) || (frame - eg.frame > 240) ||
                                   (manhattan(u.x, u.y, eg.x, eg.y) <= 2) ||
                                   !validCell(eg.x, eg.y);
                    if (needNew) {
                        int gx2 = -1, gy2 = -1;
                        bool found = false;
                        for (int attempt = 0; attempt < 4 && !found; ++attempt) {
                            int tx0, ty0;
                            if (!pickExploreTarget(tx0, ty0, u.x, u.y)) break;
                            bool clash = false;
                            for (const auto& kv : unitExploreGoals) {
                                if (kv.first == u.id) continue;
                                if (manhattan(kv.second.x, kv.second.y, tx0, ty0) <= 4) { clash = true; exploreRejectX = tx0; exploreRejectY = ty0; break; }
                            }
                            if (!clash) { gx2 = tx0; gy2 = ty0; found = true; }
                        }
                        if (found) { eg.x = gx2; eg.y = gy2; eg.frame = frame; }
                        else { eg.x = 0; eg.y = 0; eg.frame = frame; }
                    }
                    tx = eg.x; ty = eg.y;
                    needMove = (manhattan(u.x, u.y, tx, ty) > 1);
                    useBfsNow = true;
                } else if (!haveStrat && u.id == scoutId && !baseThreat) {
                    tx = exploreGoalX; ty = exploreGoalY;
                    needMove = true;
                    useBfsNow = true;
                } else {
                    tx = stageX; ty = stageY;
                    needMove = (manhattan(u.x, u.y, stageX, stageY) > 5);
                    useBfsNow = false;
                }
                if (needMove) {
                    bool farGoal = manhattan(u.x, u.y, tx, ty) > 1;
                    if (farGoal && (cooldown || nearLastTarget || std::abs(lox - tx) + std::abs(loy - ty) > 4)) {
                        if (isExplorer && useBfsNow) computeBfsField(tx, ty);
                        const Act* ma = pickMoveAct(u, acts, tx, ty, true, occAll, reservedTargets, lox, loy, false, useBfsNow);
                        if (ma && ob.addAction(*ma, u.id, "")) {
                            reservedTargets.insert(cellIdx(ma->x, ma->y));
                            unitLastOrderFrame[u.id] = frame;
                            unitLastOrderTarget[u.id] = {ma->x, ma->y};
                            unitLastOrderKind[u.id] = "move";
                        }
                    }
                } else if (lastKind == "attack") {
                    for (const auto& a : acts) {
                        if (a.kind == "stop" && a.unit == u.id) {
                            if (ob.addAction(a, u.id, "")) {
                                unitLastOrderFrame[u.id] = frame;
                                unitLastOrderKind[u.id] = "stop";
                            }
                            break;
                        }
                    }
                }
            }
        }

        // ---------- 8. superweapon use ----------
        if (view["superweapons"].is_array()) {
            const auto& sws = view["superweapons"].array();
            for (const auto& sw : sws) {
                std::string type = std::string(sw["type"].string());
                std::string tgtKind = std::string(sw["target"].string());
                bool offensive = (type.find("Nuke") != std::string::npos || type.find("Lightning") != std::string::npos ||
                                  type.find("PsychicDominator") != std::string::npos || type.find("Genetic") != std::string::npos);
                if (!offensive) continue;
                int tx = -1, ty = -1;
                bool have = false;
                if (!enemies.empty()) {
                    // target cluster: choose enemy with high score (building preferred)
                    int best = -1;
                    for (size_t i = 0; i < enemies.size(); ++i) {
                        const Unit& e = enemies[i];
                        int sc = (e.category == "building" ? 100 : 50) + e.health / 5;
                        if (sc > best) { best = sc; tx = e.x; ty = e.y; have = true; }
                    }
                } else if (!enemyBld.empty()) {
                    for (const auto& kv : enemyBld) { tx = kv.second.x; ty = kv.second.y; have = true; break; }
                }
                if (have && tgtKind != "none") {
                    if (tx >= 0 && ty >= 0 && tx < 512 && ty < 512) {
                        std::string req = request::superweapon(tick, type, tx, ty);
                        if (ob.addRequest(req, "", "superweapon")) break;
                    }
                }
            }
        }

        return ob.orders;
    }
};

} // namespace

int main() {
    Bot bot;
    return run([&](const Value& view) -> std::vector<std::string> {
        return bot.decide(view);
    }, {.name = "raptor", .version = "0.1.0", .cache = &bot.cache});
}
