// sentinel：RA Arena C++20 选手 bot（VERA20K / RA2YR）。
//
// 策略概要
//   - 经济：MCV 展开 → 电厂/矿场/兵营/重工/雷达/战斗实验室/防空/船坞按需建造；
//     矿车自动采矿，工程师夺取中立油井；电力不足时优先补电厂并关高耗电建筑。
//   - 军事：步兵/车辆/飞机/海军按种类评分持续生产；集结后 attack_march 推进；
//     基地受威胁时全军回防拦截；视野内集火高价值目标（建筑>矿车>载具>步兵）。
//   - 侦察：空闲快单位 march 向未探索边缘推进，更新敌军记忆与敌军基地估计。
//   - 超武：核打击/空袭打敌军集群，时空/防御球支援己方集群。
//   - 模式自适应：navalwar 主打海军，meatgrind 禁高科技/空军，
//     megawealth 抢矿扩张，plot 无矿图转快攻。
//
// 候选 action id 与 "r:..." 参数化请求混用；对象别名仅当步有效，
// 跨步状态一律以 type+坐标跟踪（trackUnits）。

#include "ra_arena_bot.hpp"
#include "stats.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>
#include <cstdio>
#ifdef SENTINEL_DEBUG
static void dbgLog(const char* fmt, ...);
#endif

namespace {

using ra_arena::Value;
using std::string;
using std::string_view;
using std::vector;

// ===========================================================================
// 基础工具
// ===========================================================================

inline bool ends_with(string_view s, string_view suf) {
    return s.size() >= suf.size() && s.substr(s.size() - suf.size()) == suf;
}
inline int cheb(int x1, int y1, int x2, int y2) {
    int dx = x1 - x2; if (dx < 0) dx = -dx;
    int dy = y1 - y2; if (dy < 0) dy = -dy;
    return dx > dy ? dx : dy;
}
inline int iabs(int x) { return x < 0 ? -x : x; }

// ===========================================================================
// 规则数据查询（stats.hpp）
// ===========================================================================

const ra_stats::Obj* objOf(string_view code) {
    static std::unordered_map<string, const ra_stats::Obj*> m;
    if (m.empty()) {
        m.reserve(ra_stats::kNumObjs * 2);
        for (size_t i = 0; i < std::size(ra_stats::kObjs); ++i)
            m.emplace(ra_stats::kObjs[i].code, &ra_stats::kObjs[i]);
    }
    auto it = m.find(string(code));
    return it == m.end() ? nullptr : it->second;
}

const ra_stats::Weapon* weaponOf(string_view name) {
    static std::unordered_map<string, const ra_stats::Weapon*> m;
    if (m.empty()) {
        m.reserve(std::size(ra_stats::kWeapons) * 2);
        for (size_t i = 0; i < std::size(ra_stats::kWeapons); ++i)
            m.emplace(ra_stats::kWeapons[i].name, &ra_stats::kWeapons[i]);
    }
    auto it = m.find(string(name));
    return it == m.end() ? nullptr : it->second;
}

int whIndex(string_view name) {
    static std::unordered_map<string, int> m;
    if (m.empty()) {
        for (size_t i = 0; i < std::size(ra_stats::kWarheads); ++i)
            m.emplace(ra_stats::kWarheads[i], (int)i);
    }
    auto it = m.find(string(name));
    return it == m.end() ? -1 : it->second;
}

int armorCol(int armor) { return armor >= 0 && armor <= 8 ? armor : 4; }

// ===========================================================================
// 单位战斗评估
// ===========================================================================

struct WpnEval {
    double dps = 0, rng = 0;
    bool aa = false, ag = false;
    int wh = -1;
};

struct TypeEval {
    const ra_stats::Obj* obj = nullptr;
    WpnEval prim, sec;
    double maxRng = 0;
    bool canAir = false, canGround = false;
};

const TypeEval& typeEval(const char* code) {
    static std::unordered_map<string, TypeEval> cache;
    auto it = cache.find(code);
    if (it != cache.end()) return it->second;
    TypeEval e;
    e.obj = objOf(code);
    if (e.obj) {
        auto fill = [&](const char* wname, WpnEval& out) {
            if (!wname || !*wname) return;
            const ra_stats::Weapon* w = weaponOf(wname);
            if (!w) return;
            out.rng = w->rng;
            out.aa = w->aa != 0;
            out.ag = w->ag != 0;
            out.wh = whIndex(w->wh);
            double rof = w->rof > 0.01 ? w->rof : 1.0;
            out.dps = w->dmg * (60.0 / rof);
        };
        fill(e.obj->prim, e.prim);
        fill(e.obj->secw, e.sec);
        e.maxRng = std::max(e.prim.rng, e.sec.rng);
        e.canAir = e.prim.aa || e.sec.aa;
        e.canGround = e.prim.ag || e.sec.ag;
    }
    return cache.emplace(code, e).first->second;
}

inline double wpnDps(const WpnEval& w, int ac, bool targetAir) {
    if (w.wh < 0 || w.dps <= 0) return 0;
    if (targetAir ? !w.aa : !w.ag) return 0;
    double mult = ra_stats::kVerses[w.wh][ac] / 100.0;
    return mult > 0 ? w.dps * mult : 0;
}

double unitDpsVs(const char* ucode, const ra_stats::Obj* target, bool targetAir) {
    const TypeEval& e = typeEval(ucode);
    if (!e.obj) return 0;
    int ac = armorCol(target ? target->armor : 4);
    double best = wpnDps(e.prim, ac, targetAir);
    if (e.sec.wh >= 0) best = std::max(best, wpnDps(e.sec, ac, targetAir));
    return best;
}

// ===========================================================================
// 类型谓词
// ===========================================================================

inline bool isMCV(string_view t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
inline bool isHarvester(string_view t) {
    const ra_stats::Obj* o = objOf(t);
    return o && (o->flags & ra_stats::F_HARV);
}
inline bool isEngineer(string_view t) {
    const ra_stats::Obj* o = objOf(t);
    return o && (o->flags & ra_stats::F_ENG);
}
inline bool isDeployer(string_view t) {
    const ra_stats::Obj* o = objOf(t);
    return o && (o->flags & ra_stats::F_DEPLOY);
}
inline bool isAircraftType(string_view t) {
    const ra_stats::Obj* o = objOf(t);
    return o && (o->flags & ra_stats::F_AIR);
}
inline bool isNavalType(string_view t) {
    const ra_stats::Obj* o = objOf(t);
    return o && (o->flags & ra_stats::F_NAVAL);
}
bool isPowerPlant(string_view t)  { return ends_with(t, "POWR"); }
bool isRefinery(string_view t)   { return ends_with(t, "REFN"); }
bool isBarracks(string_view t) {
    return ends_with(t, "PILE") || ends_with(t, "HAND") || ends_with(t, "BRCK");
}
bool isWarFactory(string_view t) { return ends_with(t, "WEAP"); }
bool isRadar(string_view t) {
    return ends_with(t, "AIRC") || ends_with(t, "ADR") || ends_with(t, "RADR") ||
           ends_with(t, "PSIS") || t == "NAPSIS" || ends_with(t, "PSYT");
}
bool isBattleLab(string_view t) { return ends_with(t, "TECH"); }
bool isServiceDepot(string_view t){ return ends_with(t, "DEPT"); }
bool isShipyard(string_view t)  { return ends_with(t, "YARD"); }
bool isConYard(string_view t) {
    const ra_stats::Obj* o = objOf(t);
    return o && (o->flags & ra_stats::F_CY);
}
bool isWallType(string_view t) {
    return ends_with(t, "WALL") || ends_with(t, "FWLL") || t == "CAKRMW";
}
bool isDefenseBld(string_view t) {
    const ra_stats::Obj* o = objOf(t);
    if (!o || !(o->flags & ra_stats::F_BLD)) return false;
    if (o->flags & (ra_stats::F_CY | ra_stats::F_REFINERY)) return false;
    if (isPowerPlant(t) || isBarracks(t) || isWarFactory(t) || isShipyard(t) ||
        isRadar(t) || isBattleLab(t) || isServiceDepot(t) || isConYard(t)) return false;
    return true;   // 剩余 Building 类 = 防御/墙/特殊
}

// ===========================================================================
// 视图解析
// ===========================================================================

struct UInfo {
    string id, type;
    int x = 0, y = 0, hp = -1;
    string mode, cat;
    int vet = 0, cargo = 0, capacity = 0;
    const ra_stats::Obj* obj = nullptr;
    std::unordered_set<string> caps;
    bool hasCap(const char* c) const { return caps.count(c) != 0; }
};

struct Step {
    int tick = 0, frame = 0, maxOrders = 128;
    int rallyX = 0, rallyY = 0;
    int credits = 0, powerOut = 0, powerDrain = 0;
    vector<UInfo> units, buildings, enemies, neutrals, allies;
    vector<const Value*> acts[26];
    const Value* view = nullptr;
};

int kindIndex(string_view k) {
    static const char* names[] = {
        "wait","move","attack_move","march","attack_march","harvest","force_attack",
        "attack","capture","infiltrate","engineer_repair","disguise","board",
        "repair_vehicle","sell_wall","detonate","deploy","unload","repair","undeploy",
        "sell","produce","hold","resume","cancel","place"};
    for (int i = 0; i < 26; ++i) if (k == names[i]) return i;
    return -1;
}

UInfo parseUnit(const Value& v) {
    UInfo u;
    u.id = string(v["id"].string());
    u.type = string(v["type"].string());
    u.x = (int)v["x"].integer();
    u.y = (int)v["y"].integer();
    u.hp = (int)v["health"].integer(-1);
    u.mode = string(v["mode"].string());
    u.cat = string(v["category"].string());
    u.vet = (int)v["veterancy"].integer(0);
    u.cargo = (int)v["cargo"].integer(0);
    u.capacity = (int)v["capacity"].integer(0);
    u.obj = objOf(u.type);
    if (v["capabilities"].is_array())
        for (const Value& c : v["capabilities"].array())
            u.caps.emplace(c.string());
    return u;
}

void parseStep(const Value& view, Step& s) {
    s.tick = (int)view["tick"].integer();
    s.frame = (int)view["frame"].integer();
    s.maxOrders = (int)view["maxOrdersPerStep"].integer(128);
    if (s.maxOrders < 1) s.maxOrders = 1;
    if (s.maxOrders > 128) s.maxOrders = 128;
    const auto& rally = view["rally"].array();
    if (rally.size() >= 2) { s.rallyX = (int)rally[0].integer(); s.rallyY = (int)rally[1].integer(); }
    const Value& eco = view["economy"];
    if (!eco.is_null()) {
        s.credits = (int)eco["credits"].integer();
        s.powerOut = (int)eco["powerOutput"].integer();
        s.powerDrain = (int)eco["powerDrain"].integer();
    }
    for (const Value& v : view["units"].array()) s.units.push_back(parseUnit(v));
    for (const Value& v : view["buildings"].array()) s.buildings.push_back(parseUnit(v));
    for (const Value& v : view["enemies"].array()) s.enemies.push_back(parseUnit(v));
    for (const Value& v : view["neutralBuildings"].array()) s.neutrals.push_back(parseUnit(v));
    if (view["allies"].is_array())
        for (const Value& v : view["allies"].array()) s.allies.push_back(parseUnit(v));
    for (const Value& a : view["actions"].array()) {
        int ki = kindIndex(a["kind"].string());
        if (ki >= 0) s.acts[ki].push_back(&a);
    }
    s.view = &view;
}

// ===========================================================================
// OrderBook
// ===========================================================================

struct OrderBook {
    vector<string> orders;
    std::unordered_set<string> usedUnit;
    std::unordered_set<string> usedLane;
    long long cap = 128;
    bool full() const { return (long long)orders.size() >= cap; }
    bool pushId(const char* id, const char* unit = nullptr, const char* lane = nullptr) {
        if (full()) return false;
        if (unit && !usedUnit.insert(unit).second) return false;
        if (lane && !usedLane.insert(lane).second) return false;
        if (!id || !*id) return false;
        orders.emplace_back(id);
        return true;
    }
    bool pushAct(const Value& a, const char* unitField = "unit", const char* laneField = nullptr) {
        return pushId(a["id"].string().data(),
                       unitField ? a[unitField].string().data() : nullptr,
                       laneField ? a[laneField].string().data() : nullptr);
    }
    bool pushReq(const string& req, const char* unitKey = nullptr) {
        if (full() || req.empty()) return false;
        if (unitKey && !usedUnit.insert(unitKey).second) return false;
        orders.push_back(req);
        return true;
    }
};

const Value* findAct(const Step& s, const char* kind, string_view type = "",
                     string_view cat = "", string_view unit = "") {
    int ki = kindIndex(kind);
    if (ki < 0) return nullptr;
    for (const Value* a : s.acts[ki]) {
        if (!type.empty() && a->operator[]("type").string() != type) continue;
        if (!cat.empty() && a->operator[]("category").string() != cat) continue;
        if (!unit.empty() && a->operator[]("unit").string() != unit) continue;
        return a;
    }
    return nullptr;
}
vector<const Value*> findActs(const Step& s, const char* kind, string_view cat = "") {
    vector<const Value*> out;
    int ki = kindIndex(kind);
    if (ki < 0) return out;
    for (const Value* a : s.acts[ki]) {
        if (!cat.empty() && a->operator[]("category").string() != cat) continue;
        out.push_back(a);
    }
    return out;
}

// 参数化 r: 请求一旦被引擎拒绝(engine_validation)即判 invalid_action 弃权。
// 实测 set_rally/move/march 的 cell 目标稍有不符就被拒 → 全面禁用参数化指令，
// 只使用引擎本步提供的候选 action id（天然合法）。本函数保留仅为占位。
bool tacticalMove(const Step& s, OrderBook& ob, const UInfo& u, int x, int y, bool attack) {
    (void)s; (void)ob; (void)u; (void)x; (void)y; (void)attack; return false;
}

// ===========================================================================
// 持久状态
// ===========================================================================

struct Brain {
    ra_arena::MatchCache cache;
    string mapName, theater, modeId, modeClass;
    int mapW = 0, mapH = 0;
    bool swEnabled = false, shroud = false, fogOfWar = false;
    bool navalMode = false, meatMode = false, megaMode = false, plotMode = false;
    bool infoParsed = false;

    std::vector<uint8_t> ore;
    std::vector<int8_t> gkind;
    std::vector<uint8_t> gvis;
    int oreCells = 0;

    struct ERec { string type; int x = 0, y = 0, hp = -1, frame = 0; bool bld = false; bool air = false; };
    vector<ERec> enemyMem;
    int enemyBaseX = -1, enemyBaseY = -1, enemyBaseFrame = -99999;
    int ownBaseX = -1, ownBaseY = -1;

    struct ARec {
        string type; int x = 0, y = 0;
        string role; int tx = -1, ty = -1; int tick = 0;
        int startTick = 0;   // 角色首次赋予的时刻：用于 harvest 等长任务的超时自愈
    };
    vector<ARec> assign;

    int lastPowerToggleTick = -1000;
    int lastRallyTick = -1000, rallyTX = -1, rallyTY = -1;
    int scoutTick = 0, engineerSent = 0, lastSwTick = -1000;
    int lastAttackWave = -1;
    int mcvDeployTick = -10000;   // MCV deploy 下达时刻：部署动画期间不许移动打断

    Brain() {
        ore.assign(512 * 512, 0);
        gkind.assign(512 * 512, -1);
        gvis.assign(512 * 512, 0);
    }
};

Brain& brain() { static Brain b; return b; }

// ===========================================================================
// 地图知识 / 敌军记忆 / 单位跟踪
// ===========================================================================

void updateMapKnowledge(Brain& B, const Step& s) {
    const Value& view = *s.view;
    for (const Value& t : view["terrain"].array()) {
        int x = (int)t["x"].integer(), y = (int)t["y"].integer();
        int kind = (int)t["kind"].integer(-1);
        if (x < 0 || y < 0 || x >= 512 || y >= 512) continue;
        size_t idx = (size_t)y * 512 + x;
        if (kind == 5 && !B.ore[idx]) { B.ore[idx] = 1; ++B.oreCells; }
        B.gvis[idx] = 1;
    }
    if (view["exploredTerrain"].is_array()) {
        for (const Value& row : view["exploredTerrain"].array()) {
            int ry = (int)row["y"].integer(-1), rx = (int)row["x"].integer(-1);
            string cells = string(row["cells"].string());
            if (ry < 0 || ry >= 512 || rx < 0) continue;
            int n = (int)cells.size();
            if (rx + n > 512) n = 512 - rx;
            for (int i = 0; i < n; ++i) {
                char c = cells[i];
                int k = -1; bool vis = false;
                if (c >= '0' && c <= '9') k = c - '0';
                else if (c >= 'a' && c <= 'b') k = c - 'a' + 10;
                else if (c >= 'g' && c <= 'r') { k = c - 'g'; vis = true; }
                else continue;
                size_t idx = (size_t)ry * 512 + (rx + i);
                if (k >= 0 && k <= 11) B.gkind[idx] = (int8_t)k;
                if (vis) B.gvis[idx] = 1;
            }
        }
    }
}

bool nearestOre(const Brain& B, int x, int y, int& ox, int& oy, int maxR = 80) {
    for (int r = 2; r <= maxR; r += 3) {
        int bd = 1 << 30, bx = -1, by = -1;
        for (int dy = -r; dy <= r; dy += 3) {
            for (int dx = -r; dx <= r; dx += 3) {
                if (std::max(iabs(dx), iabs(dy)) < r - 2) continue;
                int nx = x + dx, ny = y + dy;
                if (nx < 0 || ny < 0 || nx >= 512 || ny >= 512) continue;
                if (!B.ore[(size_t)ny * 512 + nx]) continue;
                int d = cheb(x, y, nx, ny);
                if (d < bd) { bd = d; bx = nx; by = ny; }
            }
        }
        if (bx >= 0) { ox = bx; oy = by; return true; }
    }
    return false;
}

void updateEnemyMemory(Brain& B, const Step& s) {
    int sx = 0, sy = 0, sc = 0;
    for (const UInfo& e : s.enemies) {
        const ra_stats::Obj* o = e.obj;
        bool bld = o && (o->flags & ra_stats::F_BLD);
        bool air = o && (o->flags & ra_stats::F_AIR);
        if (bld) { sx += e.x; sy += e.y; ++sc; }
        bool merged = false;
        for (auto& r : B.enemyMem) {
            if (r.type == e.type && cheb(r.x, r.y, e.x, e.y) <= 3 && s.frame - r.frame < 3000) {
                r.x = e.x; r.y = e.y; r.hp = e.hp; r.frame = s.frame; r.bld = bld; r.air = air;
                merged = true; break;
            }
        }
        if (!merged) B.enemyMem.push_back({e.type, e.x, e.y, e.hp, s.frame, bld, air});
    }
    if ((s.frame & 1023) == 0) {
        vector<Brain::ERec> keep;
        for (auto& r : B.enemyMem)
            if (s.frame - r.frame < (r.bld ? 24000 : 7000)) keep.push_back(r);
        B.enemyMem.swap(keep);
    }
    if (sc > 0) { B.enemyBaseX = sx / sc; B.enemyBaseY = sy / sc; B.enemyBaseFrame = s.frame; }
}

void trackUnits(Brain& B, const Step& s) {
    vector<char> used(B.assign.size(), 0);
    std::unordered_map<string, vector<int>> byType;
    for (size_t i = 0; i < B.assign.size(); ++i) byType[B.assign[i].type].push_back((int)i);

    auto matchOne = [&](const UInfo& u, int thresh) -> int {
        auto it = byType.find(u.type);
        if (it == byType.end()) return -1;
        int best = -1, bd = 1 << 30;
        for (int idx : it->second) {
            if (used[idx]) continue;
            Brain::ARec& a = B.assign[idx];
            if (s.tick - a.tick > 400) continue;
            int d = cheb(a.x, a.y, u.x, u.y);
            if (d < bd) { bd = d; best = idx; }
        }
        if (best >= 0 && bd <= thresh) { used[best] = 1; return best; }
        return -1;
    };
    for (const UInfo& u : s.buildings) {
        int idx = matchOne(u, 2);
        if (idx < 0) B.assign.push_back({u.type, u.x, u.y, "bld", -1, -1, s.tick});
        else { Brain::ARec& a = B.assign[idx]; a.x = u.x; a.y = u.y; a.tick = s.tick; }
    }
    for (const UInfo& u : s.units) {
        int thresh = 12;
        if (u.obj && (u.obj->flags & (ra_stats::F_HARV | ra_stats::F_ENG))) thresh = 6;
        if (isAircraftType(u.type)) thresh = 22;
        int idx = matchOne(u, thresh);
        if (idx < 0) B.assign.push_back({u.type, u.x, u.y, "idle", -1, -1, s.tick});
        else { Brain::ARec& a = B.assign[idx]; a.x = u.x; a.y = u.y; a.tick = s.tick; }
    }
    if ((s.tick & 31) == 0) {
        vector<Brain::ARec> keep;
        for (auto& a : B.assign) if (s.tick - a.tick <= 400) keep.push_back(a);
        B.assign.swap(keep);
    }
}

Brain::ARec* findAssign(Brain& B, const Step& s, const UInfo& u) {
    Brain::ARec* best = nullptr; int bd = 1 << 30;
    for (auto& a : B.assign) {
        if (a.type != u.type || s.tick - a.tick > 3) continue;
        int d = cheb(a.x, a.y, u.x, u.y);
        if (d < bd) { bd = d; best = &a; }
    }
    return best;
}

// 用合法候选 move/attack_move 逐步逼近目标。
// 参数化 r: 单元格移动会判 invalid_action（实测 move/march 远目标均触发），一律改用候选 id。
bool moveToward(const Step& s, OrderBook& ob, Brain& B, const UInfo& u, int tx, int ty, bool attack) {
    const char* order[2] = {attack ? "attack_move" : "move", attack ? "move" : "attack_move"};
    const Value* best = nullptr; int bd = 1 << 30, bx = -1, by = -1;
    for (int oi = 0; oi < 2 && !best; ++oi) {
        int ki = kindIndex(order[oi]);
        if (ki < 0) continue;
        for (const Value* a : s.acts[ki]) {
            if (a->operator[]("unit").string() != u.id) continue;
            int x = (int)a->operator[]("x").integer(), y = (int)a->operator[]("y").integer();
            int d = cheb(x, y, tx, ty);
            if (d < bd) { bd = d; best = a; bx = x; by = y; }
        }
    }
    if (!best) return false;
    Brain::ARec* a = findAssign(B, s, u);
    if (a && a->role == "mv" && a->tx == bx && a->ty == by && s.tick - a->tick < 60) return true;
    if (ob.pushAct(*best)) {
        if (a) { a->role = "mv"; a->tx = bx; a->ty = by; a->tick = s.tick; }
        else B.assign.push_back({u.type, u.x, u.y, "mv", bx, by, s.tick});
        return true;
    }
    return false;
}

// ===========================================================================
// 全局评估
// ===========================================================================

inline bool u_isInfantry(const UInfo& u);

struct Eval {
    const Step& s; Brain& B;
    int combatUnits = 0, harvesters = 0, engineers = 0;
    int infantry = 0, vehicles = 0, aircraft = 0, naval = 0;
    int armyPower = 0, enemyPower = 0;
    bool baseThreat = false, enemyHasAir = false;
    int enemyVehicles = 0, enemyInfantry = 0, enemyHarvesters = 0;
    int baseX = 0, baseY = 0;
    int objX = -1, objY = -1;
    bool attacking = false;
    Eval(const Step& st, Brain& b) : s(st), B(b) {}
};

inline bool u_isInfantry(const UInfo& u) {
    return u.cat == "infantry" || u.cat == "Infantry" || u.cat == "Soldier";
}

void computeEval(Eval& E) {
    Brain& B = E.B; const Step& s = E.s;
    long long bx = 0, by = 0; int bc = 0;
    for (const UInfo& b : s.buildings) { bx += b.x; by += b.y; ++bc; }
    if (bc == 0) for (const UInfo& u : s.units) if (isMCV(u.type)) { bx = u.x; by = u.y; bc = 1; break; }
    if (bc == 0) { bx = s.rallyX; by = s.rallyY; bc = 1; }
    E.baseX = (int)(bx / std::max(1, bc));
    E.baseY = (int)(by / std::max(1, bc));
    B.ownBaseX = E.baseX; B.ownBaseY = E.baseY;

    for (const UInfo& u : s.units) {
        const ra_stats::Obj* o = u.obj;
        if (!o) { ++E.vehicles; ++E.combatUnits; continue; }
        if (o->flags & ra_stats::F_HARV) { ++E.harvesters; continue; }
        if (o->flags & ra_stats::F_ENG) { ++E.engineers; continue; }
        bool combat = true;
        if (o->flags & ra_stats::F_AIR) ++E.aircraft;
        else if (o->flags & ra_stats::F_NAVAL) ++E.naval;
        else if (u_isInfantry(u)) ++E.infantry;
        else ++E.vehicles;
        if (combat) {
            ++E.combatUnits;
            double dps = unitDpsVs(u.type.c_str(), nullptr, false);
            int hp = u.hp > 0 ? u.hp : o->hp;
            E.armyPower += (int)(dps * 2 + hp / 20);
        }
    }
    for (const UInfo& e : s.enemies) {
        const ra_stats::Obj* o = e.obj;
        bool bld = o && (o->flags & ra_stats::F_BLD);
        if (bld) {
            E.enemyPower += 300;
            if (cheb(e.x, e.y, E.baseX, E.baseY) < 25) E.baseThreat = true;
            continue;
        }
        if (o && (o->flags & ra_stats::F_HARV)) { ++E.enemyHarvesters; E.enemyPower += 50; continue; }
        if (o && (o->flags & ra_stats::F_AIR)) E.enemyHasAir = true;
        if (u_isInfantry(e)) ++E.enemyInfantry; else ++E.enemyVehicles;
        double dps = unitDpsVs(e.type.c_str(), nullptr, false);
        int hp = e.hp > 0 ? e.hp : (o ? o->hp : 100);
        E.enemyPower += (int)(dps * 2 + hp / 20);
        if (cheb(e.x, e.y, E.baseX, E.baseY) < 18) E.baseThreat = true;
    }
    for (const auto& r : B.enemyMem) {
        if (!r.bld && s.frame - r.frame < 1500 && cheb(r.x, r.y, E.baseX, E.baseY) < 15) E.baseThreat = true;
        if (r.air) E.enemyHasAir = true;
    }

    int armySize = E.combatUnits;
    bool econReady = s.buildings.size() >= 4;
    E.attacking = false;
    if (econReady && armySize >= 6 && !E.baseThreat) E.attacking = true;
    if (econReady && armySize >= 14) E.attacking = true;
    if ((B.plotMode || B.megaMode) && armySize >= 5) E.attacking = true;
    if (B.navalMode && E.naval >= 3 && !E.baseThreat) E.attacking = true;

    if (B.enemyBaseX >= 0 && s.frame - B.enemyBaseFrame < 30000) {
        E.objX = B.enemyBaseX; E.objY = B.enemyBaseY;
    } else {
        long long ex = 0, ey = 0; int ec = 0;
        for (const auto& r : B.enemyMem) {
            if (s.frame - r.frame > 8000) continue;
            ex += r.x; ey += r.y; ++ec;
        }
        if (ec > 0) { E.objX = (int)(ex / ec); E.objY = (int)(ey / ec); }
        else {
            E.objX = 256 - E.baseX; E.objY = 256 - E.baseY;
            E.objX = std::clamp(E.objX, 0, 511); E.objY = std::clamp(E.objY, 0, 511);
        }
    }
}

// ===========================================================================
// 子系统
// ===========================================================================

void mcvLogic(const Step& s, OrderBook& ob, Brain& B) {
    const UInfo* mcv = nullptr;
    for (const UInfo& u : s.units) if (isMCV(u.type)) { mcv = &u; break; }
    if (!mcv) return;
    for (const UInfo& b : s.buildings)
        if (b.obj && (b.obj->flags & ra_stats::F_CY)) return;
    // deploy 候选是逐单位的，必须匹配 MCV 自己的 unit id，
    // 否则会拿到步兵等单位的 deploy（unitCount>0 时必现）导致 MCV 永不部署
    for (const Value* a : findActs(s, "deploy")) {
        if (a->operator[]("unit").string() == mcv->id) {
            ob.pushAct(*a);
            B.mcvDeployTick = s.tick;
            return;
        }
    }
    // 部署动画进行中（deploy 候选暂时消失）：保持不动，绝不 moveToward 打断
    if (s.tick - B.mcvDeployTick < 300) return;
    int tx = B.ownBaseX >= 0 ? B.ownBaseX : mcv->x;
    int ty = B.ownBaseY >= 0 ? B.ownBaseY : mcv->y;
    if (cheb(mcv->x, mcv->y, tx, ty) > 5)
        moveToward(s, ob, B, *mcv, tx, ty, false);
}

// 返回 place 用掉的 category（"building"/"defense"/""）
string placeLogic(const Step& s, OrderBook& ob, Brain& B, Eval& E) {
    auto places = findActs(s, "place");
    if (places.empty()) return "";
    const Value* best = nullptr; double bs = -1e18;
    for (const Value* a : places) {
        string cat = string(a->operator[]("category").string());
        string type = string(a->operator[]("type").string());
        int x = (int)a->operator[]("x").integer(), y = (int)a->operator[]("y").integer();
        double score = -cheb(x, y, E.baseX, E.baseY) * 2.0;
        // 关键经济建筑优先落位，别让矿场/战车厂在队列里干等
        if (isRefinery(type)) score += 500;
        if (isWarFactory(type)) score += 400;
        if (isBarracks(type)) score += 200;
        if (isPowerPlant(type)) score += 150;
        if (isRefinery(type)) {
            int ox, oy;
            if (nearestOre(B, x, y, ox, oy, 40)) score -= cheb(x, y, ox, oy) * 3.0;
            else score -= 300;
        }
        if (cat == "defense") score -= 40;
        if (x < 16 || y < 16 || x > 495 || y > 495) score -= 120;
        if (isConYard(type)) score += 60;
        if (score > bs) { bs = score; best = a; }
    }
    if (best) {
        ob.pushAct(*best, nullptr, "category");
        return string(best->operator[]("category").string());
    }
    return "";
}

// 对所有 offered building 候选打分，返回最优 action（无候选/不需要时 nullptr）。
// 引擎只提供当前可建造的类型，且 building 线是串行的——宁可建次优也别闲置。
const Value* pickBuildingProduce(const Step& s, Brain& B, Eval& E, const string& placedCat) {
    if (placedCat == "building") return nullptr;
    std::unordered_set<string> have, queued;
    std::unordered_map<string, int> ownCnt, qCnt;
    for (const UInfo& b : s.buildings) { have.insert(b.type); ++ownCnt[b.type]; }
    for (const Value& p : (*s.view)["production"].array()) {
        string t = string(p["type"].string());
        string st = string(p["state"].string());
        if (st == "building" || st == "paused" || st == "ready" || st == "queued") {
            queued.insert(t);
            qCnt[t] += std::max(1, (int)p["queued"].integer(0));
        }
    }
    auto hasK = [&](auto pred) { for (auto& t : have) if (pred(t)) return true; return false; };
    // 统计"已建成数量 + 生产队列数量"（同名建筑可有多座，必须按数量计）
    auto countK = [&](auto pred) {
        int n = 0;
        for (auto& kv : ownCnt) if (pred(kv.first)) n += kv.second;
        for (auto& kv : qCnt) if (pred(kv.first)) n += kv.second;
        return n;
    };
    int refineries = countK(isRefinery), powerN = countK(isPowerPlant);
    int nBarracks = countK(isBarracks), nWarFac = countK(isWarFactory);
    int nRadar = countK(isRadar), nBattle = countK(isBattleLab);
    int nDepot = countK(isServiceDepot), nShip = countK(isShipyard);
    int deficit = E.s.powerDrain - E.s.powerOut;
    // 电力只在"没电厂 / 真实赤字 / 基础两座"时才建，杜绝电厂刷屏
    bool powerCritical = powerN == 0;
    bool powerDeficit = deficit > 0 && powerN < 8;
    bool powerBase = powerN < 2 && !powerCritical;
    int wantRef = B.megaMode ? 5 : (B.plotMode ? 1 : 3);

    const Value* best = nullptr; double bs = -1e18;
    for (const Value* a : findActs(s, "produce", "building")) {
        string t = string(a->operator[]("type").string());
        if (queued.count(t)) continue;                    // 已在队列/建造中
        const ra_stats::Obj* o = objOf(t);
        double cost = o && o->cost > 0 ? o->cost : 800;
        if (E.s.credits < cost / 3) continue;             // 太穷先攒钱
        double sc = 0;
        // 每类建筑设硬上限：达到上限一律 <25 → 返回 nullptr，把信用留给部队
        if (isConYard(t)) sc += (countK(isConYard) == 0 ? 10000 : 5);
        else if (isPowerPlant(t)) {
            if (powerCritical) sc += 9000;
            else if (powerDeficit) sc += 4000 + std::min(2000, deficit);
            else if (powerBase) sc += 3000;
            else sc += 10;                                // 电力充足→不再建
        } else if (isBarracks(t)) sc += nBarracks == 0 ? 8000 : (nBarracks < 2 && s.tick > 2600 ? 300 : 8);
        else if (isWarFactory(t)) sc += nWarFac == 0 ? 8600 : (nWarFac < 2 ? 900 : 8);   // 战车厂=车辆+矿车产地
        else if (isRefinery(t)) {
            if (B.oreCells > 0)
                sc += refineries == 0 ? 7200 : (refineries < wantRef ? 2400 : 8);
            else sc += (B.plotMode ? 5 : -1000);          // 无矿图不建矿场
        } else if (isRadar(t)) {
            bool needAA = E.enemyHasAir;
            bool late = E.armyPower > 3500 || s.tick > 2000 || B.megaMode || B.meatMode;
            if (nRadar == 0 && (needAA || late || B.megaMode || B.meatMode))
                sc += needAA ? 3400 : 2200;
            else sc += 8;                                 // 雷达最多一座
        } else if (isBattleLab(t)) {
            if ((B.meatMode || B.megaMode) && nBattle == 0) sc += 1800;
            else if (!B.meatMode && !B.megaMode && nBattle == 0 && s.tick > 2600) sc += 1200;
            else sc += 8;
        } else if (isServiceDepot(t)) sc += nDepot == 0 && s.buildings.size() > 10 && s.credits > 3000 ? 1500 : 8;
        else if (isShipyard(t)) sc += (B.navalMode || B.mapW > 200) ? (nShip == 0 ? 1900 : 8) : 30;
        else if (isDefenseBld(t) && !isWallType(t)) sc += 15;   // 防御交给 defense 线
        else sc += 5;
        if (sc > bs) { bs = sc; best = a; }
    }
    // 核心建筑链已齐且无赤字时不再消耗信用建楼，让位给部队生产
    if (best && bs < 25) return nullptr;
    return best;
}

void productionLogic(const Step& s, OrderBook& ob, Brain& B, Eval& E) {
    std::unordered_map<string, vector<const Value*>> byCat;
    for (const Value* a : findActs(s, "produce"))
        byCat[string(a->operator[]("category").string())].push_back(a);
    std::unordered_map<string, int> unitCount, queued;
    for (const UInfo& u : s.units) unitCount[u.type]++;
    int qByCat[8] = {};
    auto catIdx = [](const string& c) {
        if (c == "infantry") return 0; if (c == "vehicle") return 1;
        if (c == "aircraft") return 2; if (c == "naval") return 3;
        if (c == "building") return 4; if (c == "defense") return 5;
        return 6;
    };
    for (const Value& p : (*s.view)["production"].array()) {
        string t = string(p["type"].string());
        string st = string(p["state"].string());
        int q = std::max(1, (int)p["queued"].integer(0));
        if (st == "building" || st == "paused" || st == "ready" || st == "queued") {
            queued[t] += q;
            qByCat[catIdx(string(p["category"].string()))] += q;
        }
    }
    int qInfantry = qByCat[0], qVehicles = qByCat[1], qAir = qByCat[2];
    int infTotal = E.infantry + qInfantry, vehTotal = E.vehicles + qVehicles;
    int armyTotal = E.combatUnits + qInfantry + qVehicles + qAir;
    int refineries = 0, warFacN = 0;
    for (const UInfo& b : s.buildings) {
        if (isRefinery(b.type)) ++refineries;
        if (isWarFactory(b.type)) ++warFacN;
    }
    // 矿车需求只看是否探测到矿（oreCells），不能用 plotMode——plot-ore 图也含 "plot"/"YiKuaiDi"
    // 多建矿场+矿车拉高收入上限，靠数量弥补对手 1.25x 经济加成
    int wantHarvesters = std::min(2 + refineries, 6);
    if (B.megaMode) wantHarvesters = std::min(2 + refineries * 2, 8);
    if (B.oreCells == 0) wantHarvesters = 0;
    // 经济未转起来（有矿但尚无矿车收入）时只养少量步兵，信用留给战车厂/矿车/矿场
    bool econSecure = (B.oreCells == 0) || (E.harvesters > 0);
    int armyCap = econSecure ? 34 : 8;
    (void)warFacN;

    auto affordable = [&](const char* t) {
        const ra_stats::Obj* o = objOf(t);
        int price = o && o->cost > 0 ? o->cost : 500;
        return s.credits > price / 2;
    };

    // vehicle
    if (auto it = byCat.find("vehicle"); it != byCat.end() && !ob.usedLane.count("vehicle")) {
        if (E.harvesters < wantHarvesters) {
            for (const Value* a : it->second) {
                string t = string(a->operator[]("type").string());
                if (isHarvester(t) && queued[t] == 0 && affordable(t.c_str())) {
                    ob.pushAct(*a, nullptr, "category"); break;
                }
            }
        }
        if (!ob.usedLane.count("vehicle") && armyTotal < armyCap) {
            const Value* best = nullptr; double bs = -1e18;
            for (const Value* a : it->second) {
                string t = string(a->operator[]("type").string());
                const ra_stats::Obj* o = objOf(t);
                if (!o || isMCV(t) || isHarvester(t)) continue;
                int have = unitCount[t] + queued[t];
                if (have >= 6 || !affordable(t.c_str())) continue;
                double dps = unitDpsVs(t.c_str(), nullptr, false);
                double cost = o->cost > 0 ? o->cost : 100;
                double score = dps * 30.0 / cost * 100.0 + o->hp / 50.0;
                const TypeEval& te = typeEval(t.c_str());
                if (te.canAir && E.enemyHasAir) score += 60;
                if (E.enemyVehicles > E.enemyInfantry * 2 && !te.canAir) score += 25;
                if (B.meatMode && o->tech >= 8) score -= 900;
                if (B.navalMode && !isNavalType(t)) score -= 80;
                if (isNavalType(t) && !B.navalMode) score -= 120;
                if (score > bs) { bs = score; best = a; }
            }
            if (best) ob.pushAct(*best, nullptr, "category");
        }
    }
    // infantry —— 全局限量，避免步兵塞满生产线挤占坦克/经济
    if (auto it = byCat.find("infantry"); it != byCat.end() && !ob.usedLane.count("infantry")) {
        int infCap = B.plotMode ? 12 : 7;
        if (B.megaMode) infCap = 16;
        if (!econSecure) infCap = std::min(infCap, 8);
        if (infTotal < infCap && armyTotal < armyCap) {
        const Value* best = nullptr; double bs = -1e18;
        for (const Value* a : it->second) {
            string t = string(a->operator[]("type").string());
            const ra_stats::Obj* o = objOf(t);
            if (!o || !affordable(t.c_str())) continue;
            if (isEngineer(t)) {
                if (E.engineers >= 2 || B.engineerSent >= 2) continue;
            }
            int have = unitCount[t] + queued[t];
            if (have >= 8) continue;
            double dps = unitDpsVs(t.c_str(), nullptr, false);
            double cost = o->cost > 0 ? o->cost : 100;
            double score = dps * 30.0 / cost * 100.0 + o->hp / 40.0;
            if (o->cost < 300) score += 45;
            if (B.meatMode && o->tech >= 8) score -= 900;
            if (score > bs) { bs = score; best = a; }
        }
        if (best) ob.pushAct(*best, nullptr, "category");
        }
    }
    // aircraft
    if (auto it = byCat.find("aircraft"); it != byCat.end() && !ob.usedLane.count("aircraft")) {
        if (!B.megaMode && !B.meatMode && E.aircraft < 4 && s.credits > 800) {
            const Value* best = nullptr; double bs = -1e18;
            for (const Value* a : it->second) {
                string t = string(a->operator[]("type").string());
                const ra_stats::Obj* o = objOf(t);
                if (!o || !(o->flags & ra_stats::F_AIR) || !affordable(t.c_str())) continue;
                double dps = unitDpsVs(t.c_str(), nullptr, false);
                double cost = o->cost > 0 ? o->cost : 1000;
                double score = dps * 20.0 / cost * 100.0 + (typeEval(t.c_str()).canAir ? 20 : 0);
                if (B.meatMode && o->tech >= 8) continue;
                if (score > bs) { bs = score; best = a; }
            }
            if (best) ob.pushAct(*best, nullptr, "category");
        }
    }
    // naval
    if (auto it = byCat.find("naval"); it != byCat.end() && !ob.usedLane.count("naval")) {
        if ((B.navalMode || (E.naval < 2 && B.mapW > 0)) && s.credits > 600) {
            const Value* best = nullptr; double bs = -1e18;
            for (const Value* a : it->second) {
                string t = string(a->operator[]("type").string());
                const ra_stats::Obj* o = objOf(t);
                if (!o || !(o->flags & ra_stats::F_NAVAL) || !affordable(t.c_str())) continue;
                double dps = unitDpsVs(t.c_str(), nullptr, false);
                double cost = o->cost > 0 ? o->cost : 1000;
                double score = dps * 20.0 / cost * 100.0 + o->hp / 60.0;
                if (score > bs) { bs = score; best = a; }
            }
            if (best) ob.pushAct(*best, nullptr, "category");
        }
    }
    // defense
    if (auto it = byCat.find("defense"); it != byCat.end() && !ob.usedLane.count("defense")) {
        int defCount = 0;
        for (const UInfo& b : s.buildings)
            if (isDefenseBld(b.type) || isWallType(b.type)) ++defCount;
        // 静态防御只在有威胁或经济富余时建，早期不浪费信用
        int defTarget = E.baseThreat ? 3 : (econSecure && s.credits > 2500 ? 1 : 0);
        if (defCount < defTarget && s.credits > 800 && !ob.usedLane.count("defense")) {
            const Value* best = nullptr; double bs = -1e18;
            for (const Value* a : it->second) {
                string t = string(a->operator[]("type").string());
                const ra_stats::Obj* o = objOf(t);
                if (!o || isWallType(t) || !affordable(t.c_str())) continue;
                double dps = unitDpsVs(t.c_str(), nullptr, false);
                double cost = o->cost > 0 ? o->cost : 500;
                double score = dps * 25.0 / cost * 100.0;
                if (E.enemyHasAir && typeEval(t.c_str()).canAir) score += 90;
                if (score > bs) { bs = score; best = a; }
            }
            if (best) ob.pushAct(*best, nullptr, "category");
        }
    }
}

// 找最近的未探索格（gkind<0），用于矿车找矿
bool nearestUnexplored(const Brain& B, int x, int y, int& ox, int& oy, int maxR = 120) {
    for (int r = 4; r <= maxR; r += 4) {
        int bd = 1 << 30, bx = -1, by = -1;
        for (int dy = -r; dy <= r; dy += 4) {
            for (int dx = -r; dx <= r; dx += 4) {
                if (std::max(iabs(dx), iabs(dy)) < r - 3) continue;
                int nx = x + dx, ny = y + dy;
                if (nx < 0 || ny < 0 || nx >= 512 || ny >= 512) continue;
                if (B.gkind[(size_t)ny * 512 + nx] >= 0) continue;
                int d = cheb(x, y, nx, ny);
                if (d < bd) { bd = d; bx = nx; by = ny; }
            }
        }
        if (bx >= 0) { ox = bx; oy = by; return true; }
    }
    return false;
}

void harvestLogic(const Step& s, OrderBook& ob, Brain& B, Eval& E) {
    auto harvests = findActs(s, "harvest");
    for (const UInfo& u : s.units) {
        if (!isHarvester(u.type) || ob.usedUnit.count(u.id)) continue;
        // 逃跑：敌人近身时向基地移动
        bool danger = false;
        for (const UInfo& e : s.enemies)
            if (cheb(e.x, e.y, u.x, u.y) < 7 && !(e.obj && (e.obj->flags & ra_stats::F_BLD))) { danger = true; break; }
        if (danger) {
            if (moveToward(s, ob, B, u, E.baseX, E.baseY, false)) {
                Brain::ARec* da = findAssign(B, s, u);
                if (da) { da->role = "flee"; da->tick = s.tick; }
                continue;
            }
        }
        // 本单位的收获候选（harvest 带 unit 字段）
        const Value* best = nullptr; int bd = 1 << 30, hx = -1, hy = -1;
        for (const Value* a : harvests) {
            if (a->operator[]("unit").string() != u.id) continue;
            int x = (int)a->operator[]("x").integer(), y = (int)a->operator[]("y").integer();
            int d = cheb(u.x, u.y, x, y);
            if (d < bd) { bd = d; best = a; hx = x; hy = y; }
        }
        if (best && bd <= 45) {
            Brain::ARec* a = findAssign(B, s, u);
            // harvest 是持续行为：一次下达后矿车自动往返，切忌频繁改令重置采集
            bool need = !a || a->role != "harvest" || s.tick - a->tick > 700;
            if (need && ob.pushAct(*best)) {
                if (a) { a->role = "harvest"; a->tx = hx; a->ty = hy; a->tick = s.tick; a->startTick = s.tick; }
                else B.assign.push_back({u.type, u.x, u.y, "harvest", hx, hy, s.tick, s.tick});
            } else if (a && a->role == "harvest") {
                a->tick = s.tick;   // 采集AI运行中，刷新记录防 assign 过期被误当新任务
            }
            continue;
        }
        // 无收获候选：若已在 harvest 模式，交给引擎采集AI自动"采矿→回场卸货→再采矿"，
        // 绝不 moveToward 打断（此前满载矿车返程被就近找矿拉回矿点→永不卸货→零收入）。
        // 但设上限：超过 ~2600 tick 仍无进展则解除托管，防采集AI卡死导致永久停产。
        Brain::ARec* a = findAssign(B, s, u);
        if (a && a->role == "harvest" && s.tick - a->startTick < 2600) { a->tick = s.tick; continue; }
        // 带货但不在 harvest 模式 → 手动送回矿场卸货
        if (u.cargo > 0) {
            int ox = -1, oy = -1, bd2 = 1 << 30;
            for (const UInfo& b : s.buildings) {
                if (!isRefinery(b.type)) continue;
                int d = cheb(u.x, u.y, b.x, b.y);
                if (d < bd2) { bd2 = d; ox = b.x; oy = b.y; }
            }
            if (ox < 0) { ox = E.baseX; oy = E.baseY; }
            bool needMove = !a || s.tick - a->tick > 250;
            if (needMove && moveToward(s, ob, B, u, ox, oy, false)) {
                if (a) { a->role = "toRef"; a->tx = ox; a->ty = oy; a->tick = s.tick; }
                else B.assign.push_back({u.type, u.x, u.y, "toRef", ox, oy, s.tick});
            }
            continue;
        }
        // 空车且无收获候选：向已知矿场推进；无矿则向未探索区行进找矿
        int ox = -1, oy = -1; string role;
        if (B.oreCells > 0 && nearestOre(B, u.x, u.y, ox, oy, 260)) {
            role = "toOre";
        } else if (nearestUnexplored(B, u.x, u.y, ox, oy, 140)) {
            role = "findOre";
        } else {
            continue;
        }
        bool needMove = !a || (a->role != role) || s.tick - a->tick > 250;
        if (!needMove) continue;
        if (moveToward(s, ob, B, u, ox, oy, false)) {
            if (a) { a->role = role; a->tx = ox; a->ty = oy; a->tick = s.tick; }
            else B.assign.push_back({u.type, u.x, u.y, role, ox, oy, s.tick});
        }
    }
}

void engineerLogic(const Step& s, OrderBook& ob, Brain& B, Eval& E) {
    auto caps = findActs(s, "capture");
    if (caps.empty()) return;
    for (const UInfo& u : s.units) {
        if (!isEngineer(u.type) || ob.usedUnit.count(u.id)) continue;
        // 已在执行 capture（近距离有 capture 候选且上次已派）→ 跳过重复
        const Value* best = nullptr; int bd = 1 << 30;
        for (const Value* a : caps) {
            int x = (int)a->operator[]("x").integer(), y = (int)a->operator[]("y").integer();
            int d = cheb(u.x, u.y, x, y);
            if (d < bd) { bd = d; best = a; }
        }
        if (!best) continue;
        if (B.engineerSent == 0 || bd <= 2) {
            if (ob.pushAct(*best)) ++B.engineerSent;
        }
    }
}

// 攻击候选评分辅助
const UInfo* enemyById(const Step& s, const string& id) {
    for (const UInfo& e : s.enemies) if (e.id == id) return &e;
    return nullptr;
}

double enemyScore(const UInfo& e, const UInfo* prio) {
    const ra_stats::Obj* o = e.obj;
    bool bld = o && (o->flags & ra_stats::F_BLD);
    double sc;
    if (bld) sc = 10000 + (o ? o->cost : 0) / 10.0;
    else {
        double dps = unitDpsVs(e.type.c_str(), nullptr, false);
        int hp = e.hp > 0 ? e.hp : (o ? o->hp : 100);
        sc = dps * 20 + hp;
        if (o && (o->flags & ra_stats::F_HARV)) sc += 1500;
        if (o && (o->flags & ra_stats::F_AIR)) sc += 600;   // 优先打飞机
    }
    if (e.hp > 0 && o) sc += (o->hp - e.hp) * 2;
    if (&e == prio) sc += 4000;
    return sc;
}

void combatLogic(const Step& s, OrderBook& ob, Brain& B, Eval& E) {
    const UInfo* prio = nullptr; double pscore = -1e18;
    for (const UInfo& e : s.enemies) {
        double sc = enemyScore(e, nullptr) - cheb(e.x, e.y, E.baseX, E.baseY) * 2;
        if (sc > pscore) { pscore = sc; prio = &e; }
    }
    // 威胁点：靠近基地的敌人质心（防御时拦截用）
    long long tx = 0, ty = 0; int tc = 0;
    for (const UInfo& e : s.enemies)
        if (cheb(e.x, e.y, E.baseX, E.baseY) < 25) { tx += e.x; ty += e.y; ++tc; }
    int threatX = tc ? (int)(tx / tc) : E.baseX;
    int threatY = tc ? (int)(ty / tc) : E.baseY;

    int kiAttack = kindIndex("attack");
    for (const UInfo& u : s.units) {
        const ra_stats::Obj* o = u.obj;
        if (!o) continue;
        if (o->flags & (ra_stats::F_HARV | ra_stats::F_ENG)) continue;
        if (isMCV(u.type)) continue;   // MCV 交给 mcvLogic 部署，移动会取消 deploy
        if (ob.usedUnit.count(u.id)) continue;

        // 1) attack 候选（敌人在射程内）→ 集火
        const Value* atk = nullptr; double bestScore = -1e18;
        for (const Value* a : s.acts[kiAttack]) {
            if (a->operator[]("unit").string() != u.id) continue;
            string tgt = string(a->operator[]("target").string());
            const UInfo* eu = enemyById(s, tgt);
            if (!eu) continue;
            double sc = enemyScore(*eu, prio);
            // 该单位打这个目标的实际伤害加权
            bool air = eu->obj && (eu->obj->flags & ra_stats::F_AIR);
            sc *= 0.5 + unitDpsVs(u.type.c_str(), eu->obj, air) / 50.0;
            if (sc > bestScore) { bestScore = sc; atk = a; }
        }
        if (atk) {
            ob.pushAct(*atk);
            Brain::ARec* ar = findAssign(B, s, u);
            if (ar) { ar->role = "engage"; ar->tick = s.tick; }
            continue;
        }

        // 2) 移动
        bool defend = E.baseThreat || !E.attacking;
        int mx, my;
        string role;
        if (defend) {
            role = "defend";
            // 劣势时退守基地一线借建筑掩护，优势时才出击拦截敌军
            bool outmatched = E.enemyPower > E.armyPower * 1.25 + 200;
            if (tc > 0 && !outmatched) { mx = threatX; my = threatY; }
            else if (tc > 0) {
                int dx = threatX - E.baseX, dy = threatY - E.baseY;
                int len = std::max(1, std::max(iabs(dx), iabs(dy)));
                mx = E.baseX + dx * 7 / len;
                my = E.baseY + dy * 7 / len;
            }
            else { mx = E.baseX; my = E.baseY; }
        } else {
            role = "attack";
            mx = E.objX; my = E.objY;
        }
        // 运输车：跟随大部队
        if (o->passengers > 0) { role = defend ? "defend" : "attack"; mx = defend ? threatX : E.objX; my = defend ? threatY : E.objY; }
        // 飞机：对地攻击用 attack_march，对敌军上空巡逻
        bool isAir = (o->flags & ra_stats::F_AIR) != 0;

        Brain::ARec* ar = findAssign(B, s, u);
        bool need = !ar || ar->role != role || ar->tx != mx || ar->ty != my || s.tick - ar->tick > 250;
        if (!need) continue;
        if (cheb(u.x, u.y, mx, my) <= 3 && role == "defend" && tc == 0) {
            // 已在阵地，不动
            if (ar) { ar->role = role; ar->tx = mx; ar->ty = my; ar->tick = s.tick; }
            continue;
        }
        // 选命令类型：defend 且无目标→行军，defend 有目标/进攻→攻击移动
        bool attack = !defend || tc > 0;
        if (moveToward(s, ob, B, u, mx, my, attack)) {
            if (ar) { ar->role = role; ar->tx = mx; ar->ty = my; ar->tick = s.tick; }
            else B.assign.push_back({u.type, u.x, u.y, role, mx, my, s.tick});
        }
    }
}

void scoutLogic(const Step& s, OrderBook& ob, Brain& B, Eval& E) {
    if (s.tick - B.scoutTick < 300) return;
    B.scoutTick = s.tick;
    // 优先侦察敌方基地/敌情：已知基地直奔，否则朝地图对侧（敌方大概率位置）推进
    int tx = -1, ty = -1;
    if (B.enemyBaseX >= 0 && s.frame - B.enemyBaseFrame < 30000) { tx = B.enemyBaseX; ty = B.enemyBaseY; }
    else {
        // 朝敌方集结点/记忆位置侦察，找不到再随机探索
        long long ex = 0, ey = 0; int ec = 0;
        for (const auto& r : B.enemyMem) {
            if (s.frame - r.frame > 6000) continue;
            ex += r.x; ey += r.y; ++ec;
        }
        if (ec > 0) { tx = (int)(ex / ec); ty = (int)(ey / ec); }
        else { tx = 511 - E.baseX; ty = 511 - E.baseY; }
        tx = std::clamp(tx, 8, 503); ty = std::clamp(ty, 8, 503);
    }
    // 若目标点已探索且附近无未探索格，退回最近未探索点
    int fx = -1, fy = -1, bd = 1 << 30;
    for (int tries = 0; tries < 500; ++tries) {
        int ang = (tries * 37 + s.tick) % 360;
        int dist = 15 + (tries % 70);
        int nx = E.baseX + (int)(dist * std::cos(ang * 3.14159265 / 180.0));
        int ny = E.baseY + (int)(dist * std::sin(ang * 3.14159265 / 180.0));
        if (nx < 0 || ny < 0 || nx >= 512 || ny >= 512) continue;
        if (B.gkind[(size_t)ny * 512 + nx] < 0) {
            int d = cheb(nx, ny, tx >= 0 ? tx : E.baseX, ty >= 0 ? ty : E.baseY);
            if (d < bd) { bd = d; fx = nx; fy = ny; }
        }
    }
    int gx = (tx >= 0) ? tx : fx;
    int gy = (ty >= 0) ? ty : fy;
    if (gx < 0 || gy < 0) return;
    // 派最快的单位侦察（优先非战斗核心单位）
    const UInfo* scout = nullptr; int bestSpeed = -1;
    for (const UInfo& u : s.units) {
        const ra_stats::Obj* o = u.obj;
        if (!o || o->flags & (ra_stats::F_HARV | ra_stats::F_ENG | ra_stats::F_BLD)) continue;
        if (isMCV(u.type)) continue;   // MCV 留给部署，别派去侦察
        if (!u.hasCap("march") && !u.hasCap("move")) continue;
        int spd = o->speed_x10;
        if (spd > bestSpeed) { bestSpeed = spd; scout = &u; }
    }
    if (!scout || ob.usedUnit.count(scout->id)) return;
    moveToward(s, ob, B, *scout, gx, gy, false);
}

void superweaponLogic(const Step& s, OrderBook& ob, Brain& B, Eval& E) {
    // 超武均为参数化 r: 请求，目标 cell 略有不符即 invalid_action 弃权 → 暂禁用。
    (void)s; (void)ob; (void)B; (void)E;
}

void miscLogic(const Step& s, OrderBook& ob, Brain& B, Eval& E) {
    // power_toggle 在多数对局规则中被禁用(allowPowerToggle=false)，且为参数化请求 → 移除。
    // set_rally 的 cell 目标稍有不符即 invalid_action 弃权 → 移除，单位改用候选 move 指令。
    // 维修受损关键建筑（health 为 0-100 百分比）
    for (const Value* a : findActs(s, "repair")) {
        if (ob.full()) break;
        string ut = string(a->operator[]("type").string());
        string uid = string(a->operator[]("unit").string());
        for (const UInfo& b : s.buildings) {
            if (b.id != uid || b.type != ut) continue;
            bool key = isConYard(ut) || isWarFactory(ut) || isRefinery(ut) || isPowerPlant(ut);
            if (key && b.hp > 0 && b.hp < 55) ob.pushAct(*a);
            break;
        }
    }
}

void parseMatchInfo(Brain& B, const Value& view) {
    const Value& info = B.cache.info();
    if (info.is_null()) return;
    B.infoParsed = true;
    const Value& map = info["map"];
    B.mapName = string(map["name"].string());
    B.mapW = (int)map["width"].integer();
    B.mapH = (int)map["height"].integer();
    B.theater = string(map["theater"].string());
    const Value& mode = info["mode"];
    B.modeId = string(mode["id"].string());
    B.modeClass = string(mode["modeClass"].string());
    const Value& opts = info["currentOptions"];
    if (!opts.is_null()) {
        B.swEnabled = opts["superWeapons"].boolean(false);
        B.shroud = opts["shroud"].boolean(false);
        B.fogOfWar = opts["fogOfWar"].boolean(false);
    }
    B.navalMode = B.modeId == "navalwar" || B.modeClass.find("naval") != string::npos;
    B.meatMode = B.modeId == "meatgrind" || B.modeClass.find("meat") != string::npos;
    B.megaMode = B.modeId == "megawealth" || B.modeClass.find("mega") != string::npos;
    B.plotMode = B.mapName.find("plot") != string::npos ||
                 B.mapName.find("YiKuaiDi") != string::npos ||
                 (B.mapW > 0 && B.mapW <= 100);
}

// ===========================================================================
// 主决策
// ===========================================================================

vector<string> decide(const Value& view) {
    Brain& B = brain();
    Step s;
    parseStep(view, s);
    B.cache.apply(view);
    parseMatchInfo(B, view);
    updateMapKnowledge(B, s);
    updateEnemyMemory(B, s);
    trackUnits(B, s);

    OrderBook ob;
    ob.cap = s.maxOrders;

    Eval E(s, B);
    computeEval(E);

    if (B.oreCells == 0 && s.frame > 3000) {
        int explored = 0;
        for (size_t i = 0; i < B.gkind.size(); i += 131) if (B.gkind[i] >= 0) ++explored;
        if (explored > 150) B.plotMode = true;
    }

    mcvLogic(s, ob, B);
    string placedCat = placeLogic(s, ob, B, E);

    if (const Value* act = pickBuildingProduce(s, B, E, placedCat))
        ob.pushAct(*act, nullptr, "category");

    productionLogic(s, ob, B, E);
    superweaponLogic(s, ob, B, E);
    harvestLogic(s, ob, B, E);
    engineerLogic(s, ob, B, E);
    combatLogic(s, ob, B, E);
    scoutLogic(s, ob, B, E);
    miscLogic(s, ob, B, E);

    if ((s.tick & 255) == 0) B.engineerSent = 0;
#ifdef SENTINEL_DEBUG
    {
        FILE* f = fopen("/tmp/sentinel-orders.log", "a");
        if (f) {
            fprintf(f, "=== tick %d frame %d orders=%zu\n", s.tick, s.frame, ob.orders.size());
            for (auto& o : ob.orders) fprintf(f, "  %s\n", o.c_str());
            fclose(f);
        }
    }
#endif
    return ob.orders;
}

}  // namespace

int main() {
    ra_arena::Options opt;
    opt.name = "sentinel";
    opt.version = "0.1.0";
    opt.match_info = true;
    opt.cache = &brain().cache;
    return ra_arena::run(decide, opt);
}
