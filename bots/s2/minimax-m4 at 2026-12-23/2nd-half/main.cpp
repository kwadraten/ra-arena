// korea-storm: RA Arena season 2 bot (Korea / Alliance, side 1).
//
// Single-file strategy:
//   * mode detection from matchInfo (battle / meatgrind / navalwar / megawealth)
//   * per-mode build order driven by what the engine actually offers this step
//   * continuous unit production with a weighted composition per mode
//   * army control: defend the base, then hunt the enemy down (sweep unexplored
//     terrain, then attack remembered enemy structures) so games end before the
//     frame limit instead of drawing
//   * engineers capture oil derricks / repair, harvesters are left to the engine
#include "ra_arena_bot.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace {

using ra_arena::TerrainGrid;
using ra_arena::Value;

// ---------------------------------------------------------------------------
// persistent (per match) memory
// ---------------------------------------------------------------------------

struct Seen {
    int x = 0, y = 0, frame = -100000;
    std::string type;
};

int g_ax = -1, g_ay = -1;         // base anchor
int g_mapW = 0, g_mapH = 0;       // observed map extent (upper bound, cells)
std::unordered_map<std::string, int> g_readySince;
std::unordered_map<std::string, int> g_skipUntil;   // type -> frame until which we ignore it
std::vector<int> g_badCells;      // flattened rejected/unreachable march targets (y*512+x)
std::vector<std::pair<int, int>> g_passable;  // per 8x8 block representative passable cell
std::vector<std::pair<int, int>> g_recentTargets;
std::unordered_map<std::string, std::pair<int, int>> g_scoutTarget;
int g_tgtX = -1, g_tgtY = -1, g_tgtSince = 0;
int g_cenX = -1, g_cenY = -1;
std::vector<std::string> g_lastOrders;
std::string g_mode;               // battle / meatgrind / navalwar / megawealth / unknown
bool g_modeKnown = false;
std::vector<Seen> g_enemyBld;     // remembered enemy structures
std::vector<unsigned char> g_expl;  // coarse explored grid (8-cell blocks)
int g_exW = 0, g_exH = 0;
int g_huntX = -1, g_huntY = -1, g_huntFrame = -100000;
int g_frame = 0;
constexpr int kGrid = 512;
std::vector<std::uint8_t> g_ter;      // bit0 ground, bit1 water, bit2 air, 0 = unknown
std::vector<std::uint8_t> g_vis;      // visible this step
std::vector<std::int32_t> g_dist;     // BFS distance to the current target
std::vector<std::uint32_t> g_stamp;
std::uint32_t g_stampId = 0;
int g_mask = 1;
int g_bfsX = -100000, g_bfsY = -100000, g_bfsMask = 0;
std::string g_mapName;
std::vector<std::pair<int, int>> g_oil;
bool g_water_near = false;
int g_waterX = -1, g_waterY = -1;
std::vector<std::pair<int, int>> g_waterCells;
ra_arena::MatchCache* g_cache = nullptr;
int g_armyPhase = 0;              // 0 gather, 1 attack
bool g_seen_enemy_base = false;
int g_attackSince = -1;

constexpr int kBlock = 8;
constexpr int kMaxBlocks = 64;

// ---------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------

bool ieq(std::string_view a, std::string_view b) {
    if (a.size() != b.size()) return false;
    for (std::size_t i = 0; i < a.size(); ++i) {
        char x = a[i], y = b[i];
        if (x >= 'a' && x <= 'z') x = char(x - 32);
        if (y >= 'a' && y <= 'z') y = char(y - 32);
        if (x != y) return false;
    }
    return true;
}
bool ends_with(std::string_view s, std::string_view suffix) {
    return s.size() >= suffix.size() && ieq(s.substr(s.size() - suffix.size()), suffix);
}
int dist(int x1, int y1, int x2, int y2) {
    return std::max(std::abs(x1 - x2), std::abs(y1 - y2));
}
int dist2(int x1, int y1, int x2, int y2) {
    const int dx = x1 - x2, dy = y1 - y2;
    return dx * dx + dy * dy;
}

bool is_mcv(std::string_view t) { return ieq(t, "AMCV") || ieq(t, "SMCV") || ieq(t, "PCV"); }
bool is_harvester(std::string_view t) { return ieq(t, "CMIN") || ieq(t, "HARV") || ieq(t, "SMIN"); }
bool is_engineer(std::string_view t) {
    return ieq(t, "ENGINEER") || ieq(t, "SENGINEER") || ieq(t, "YENGINEER");
}
bool is_conyard(std::string_view t) { return ieq(t, "GACNST") || ieq(t, "NACNST") || ieq(t, "YACNST"); }
bool is_oil(std::string_view t) { return ieq(t, "CAOILD"); }
bool is_transport(std::string_view t) {
    return ieq(t, "LCRF") || ieq(t, "SAPC") || ieq(t, "DTRUCK") || ieq(t, "TRUCKA");
}

bool is_power(std::string_view t) { return ends_with(t, "POWR") || ieq(t, "NANRCT"); }
bool is_barracks(std::string_view t) { return ends_with(t, "PILE") || ends_with(t, "HAND") || ieq(t, "YABRCK"); }
bool is_refinery(std::string_view t) { return ends_with(t, "REFN"); }
bool is_weapon(std::string_view t) { return ends_with(t, "WEAP"); }
bool is_yard(std::string_view t) { return ends_with(t, "YARD"); }
bool is_radar(std::string_view t) { return ieq(t, "GAAIRC") || ieq(t, "NARADR") || ieq(t, "AMRADR") || ieq(t, "NAPSIS"); }
bool is_tech(std::string_view t) { return ends_with(t, "TECH"); }
bool is_pill(std::string_view t) { return ieq(t, "GAPILL") || ieq(t, "NALASR"); }
bool is_sam(std::string_view t) { return ieq(t, "NASAM") || ieq(t, "NAFLAK") || ieq(t, "YAGGUN"); }

// Power of a building type (used before typeRules is available).
int power_of(std::string_view t) {
    if (is_power(t)) return ieq(t, "GAPOWR") ? 200 : (ieq(t, "NANRCT") ? 2000 : 150);
    if (is_barracks(t)) return -10;
    if (is_refinery(t)) return -50;
    if (is_weapon(t)) return -25;
    if (is_yard(t)) return -25;
    if (is_radar(t)) return -50;
    if (is_tech(t)) return -100;
    if (is_sam(t)) return -50;
    if (ieq(t, "ATESLA") || ieq(t, "TESLA")) return -75;
    if (ends_with(t, "DEPT")) return -25;
    if (ieq(t, "GTGCAN")) return -100;
    return 0;
}

int price_of(std::string_view t) {
    if (is_power(t)) return ieq(t, "GAPOWR") ? 800 : 600;
    if (is_barracks(t)) return 500;
    if (is_refinery(t)) return 2000;
    if (is_weapon(t)) return 2000;
    if (is_yard(t)) return 1000;
    if (is_radar(t)) return 1000;
    if (is_tech(t)) return 2000;
    if (is_pill(t)) return 500;
    if (is_sam(t)) return 1000;
    return 800;
}

// Rough combat value of a unit type (credits) used for army threshold checks.
int unit_value(std::string_view t) {
    static const std::pair<std::string_view, int> table[] = {
        {"MTNK", 700}, {"HTNK", 900}, {"LTNK", 700}, {"TTNK", 1200}, {"APOC", 1750},
        {"FV", 600},   {"SREF", 1200}, {"MGTK", 1000}, {"BFRT", 2000}, {"BEAG", 1200},
        {"ORCA", 1200}, {"SHAD", 1000}, {"ZEP", 2000}, {"DEST", 1000}, {"AEGIS", 1200},
        {"CARRIER", 2000}, {"DRED", 2000}, {"SUB", 1000}, {"SQD", 1000}, {"DLPH", 500},
        {"HYD", 600}, {"BSUB", 2000}, {"HTK", 500}, {"FLAKT", 300}, {"ROBO", 600},
        {"E1", 200}, {"E2", 100}, {"GGI", 400}, {"SHK", 500}, {"DESO", 600},
        {"SNIPE", 600}, {"TANY", 1500}, {"BORIS", 1500}, {"YURI", 800}, {"INIT", 200},
        {"JUMPJET", 600}, {"V3", 800}, {"DRON", 500}, {"ADOG", 200}, {"DOG", 200},
        {"CLEG", 1500}, {"GHOST", 1000}, {"IVAN", 600}, {"PTROOP", 1000},
    };
    for (const auto& [name, v] : table)
        if (ieq(t, name)) return v;
    return 500;
}

bool is_combat_unit(std::string_view type, std::string_view category) {
    if (is_mcv(type) || is_harvester(type) || is_engineer(type)) return false;
    if (ieq(type, "SPY") || ieq(type, "DOG") || ieq(type, "ADOG")) return false;
    if (ieq(type, "CMIN") || ieq(type, "AMCV")) return false;
    if (category == "building" || category == "defense") return false;
    return true;
}

// ---------------------------------------------------------------------------
// order book
// ---------------------------------------------------------------------------

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used;       // actor aliases
    std::unordered_set<std::string> used_lane;  // production categories
    long long cap = 128;

    bool full() const { return static_cast<long long>(orders.size()) >= cap; }
    bool raw(std::string id) {
        if (id.empty() || full()) return false;
        orders.push_back(std::move(id));
        return true;
    }
    bool candidate(const Value& act, const char* unit_field = "unit", const char* lane_field = nullptr) {
        if (full()) return false;
        std::string unit;
        if (unit_field) unit = std::string(act[unit_field].string());
        std::string lane;
        if (lane_field) lane = std::string(act[lane_field].string());
        if (!unit.empty() && used.count(unit)) return false;
        if (!lane.empty() && used_lane.count(lane)) return false;
        std::string id{act["id"].string()};
        if (id.empty()) return false;
        orders.push_back(std::move(id));
        if (!unit.empty()) used.insert(unit);
        if (!lane.empty()) used_lane.insert(lane);
        return true;
    }
    bool request(std::string req, std::string_view actor) {
        if (req.empty() || full()) return false;
        if (!actor.empty() && used.count(std::string(actor))) return false;
        orders.push_back(std::move(req));
        if (!actor.empty()) used.insert(std::string(actor));
        return true;
    }
};

// ---------------------------------------------------------------------------
// world snapshot helpers
// ---------------------------------------------------------------------------

struct UnitInfo {
    std::string id;
    std::string type;
    std::string category;
    int x = 0, y = 0;
    int health = 100;
    bool has_dest = false;
    int dx = 0, dy = 0;
    std::string mission;
    std::string target;
    bool moving = false;
    bool can_march = false, can_attack_march = false, can_attack_move = false;
    bool can_attack_target = false;
    bool can_board = false;
    int capacity = -1;
    int occupants = -1;
};

UnitInfo read_unit(const Value& u) {
    UnitInfo i;
    i.id = std::string(u["id"].string());
    i.type = std::string(u["type"].string());
    i.category = std::string(u["category"].string());
    i.x = static_cast<int>(u["x"].integer());
    i.y = static_cast<int>(u["y"].integer());
    i.health = static_cast<int>(u["health"].integer(100));
    i.mission = std::string(u["mission"].string());
    i.target = std::string(u["target"].string());
    i.moving = u["moving"].boolean(false);
    if (u["destinationX"].is_number() && u["destinationY"].is_number()) {
        i.has_dest = true;
        i.dx = static_cast<int>(u["destinationX"].integer());
        i.dy = static_cast<int>(u["destinationY"].integer());
    }
    i.capacity = static_cast<int>(u["capacity"].integer(-1));
    i.occupants = static_cast<int>(u["occupants"].integer(-1));
    for (const Value& c : u["capabilities"].array()) {
        const std::string_view s = c.string();
        if (s == "board") i.can_board = true;
        if (s == "march") i.can_march = true;
        else if (s == "attack_march") i.can_attack_march = true;
        else if (s == "attack_move") i.can_attack_move = true;
        else if (s == "attack_move_target") i.can_attack_target = true;
    }
    return i;
}

struct ProdInfo {
    std::unordered_map<std::string, int> pending;  // type -> count including in-progress
    std::unordered_map<std::string, int> ready;    // type -> count ready to place
    bool lane_busy(std::string_view lane) const {
        for (const auto& [k, v] : pending) (void)v, (void)k;
        return false;
    }
};

void block_mark(int cx, int cy) {
    if (g_expl.empty()) return;
    if (cx < 0 || cy < 0 || cx >= g_exW || cy >= g_exH) return;
    g_expl[static_cast<std::size_t>(cy) * g_exW + cx] = 1;
}
bool block_known(int cx, int cy) {
    if (g_expl.empty()) return true;
    if (cx < 0 || cy < 0 || cx >= g_exW || cy >= g_exH) return true;
    return g_expl[static_cast<std::size_t>(cy) * g_exW + cx] != 0;
}

void update_explored(const Value& view) {
    const auto& rows = view["exploredTerrain"].array();
    for (const Value& row : rows) {
        const int y = static_cast<int>(row["y"].integer());
        const int x0 = static_cast<int>(row["x"].integer());
        const std::string_view cells = row["cells"].string();
        for (std::size_t i = 0; i < cells.size(); ++i) {
            if (cells[i] == 'f') continue;
            block_mark((x0 + static_cast<int>(i)) / kBlock, y / kBlock);
        }
    }
    for (const Value& u : view["units"].array()) {
        const int x = static_cast<int>(u["x"].integer());
        const int y = static_cast<int>(u["y"].integer());
        for (int dy = -6; dy <= 6; dy += 3)
            for (int dx = -6; dx <= 6; dx += 3) block_mark((x + dx) / kBlock, (y + dy) / kBlock);
    }
    for (const Value& u : view["enemies"].array()) {
        const int x = static_cast<int>(u["x"].integer());
        const int y = static_cast<int>(u["y"].integer());
        for (int dy = -6; dy <= 6; dy += 3)
            for (int dx = -6; dx <= 6; dx += 3) block_mark((x + dx) / kBlock, (y + dy) / kBlock);
    }
}

void note_passable(int x, int y) {
    if (g_passable.empty()) g_passable.assign(static_cast<std::size_t>(kMaxBlocks) * kMaxBlocks, {-1, -1});
    const int bx = x / kBlock, by = y / kBlock;
    if (bx < 0 || by < 0 || bx >= kMaxBlocks || by >= kMaxBlocks) return;
    g_passable[static_cast<std::size_t>(by) * kMaxBlocks + bx] = {x, y};
}

bool is_bad_cell(int x, int y) {
    const int key = y * 512 + x;
    return std::find(g_badCells.begin(), g_badCells.end(), key) != g_badCells.end();
}
void mark_bad(int x, int y) {
    const int key = y * 512 + x;
    if (std::find(g_badCells.begin(), g_badCells.end(), key) == g_badCells.end()) {
        g_badCells.push_back(key);
        if (g_badCells.size() > 400) g_badCells.erase(g_badCells.begin());
    }
}

inline bool in_grid(int x, int y) { return x >= 0 && y >= 0 && x < kGrid && y < kGrid; }
inline std::size_t cell_of(int x, int y) { return static_cast<std::size_t>(y) * kGrid + x; }

void terrain_init() {
    if (g_ter.empty()) {
        g_ter.assign(static_cast<std::size_t>(kGrid) * kGrid, 0);
        g_vis.assign(static_cast<std::size_t>(kGrid) * kGrid, 0);
        g_dist.assign(static_cast<std::size_t>(kGrid) * kGrid, -1);
        g_stamp.assign(static_cast<std::size_t>(kGrid) * kGrid, 0);
    }
}

// Breadth-first distance field toward (tx,ty). Unknown cells are treated as
// passable so the search can route into unexplored terrain; known blocked
// cells are not traversable for the given movement class mask.
void bfs_to(int tx, int ty, int mask, int max_nodes = 150000) {
    terrain_init();
    g_mask = mask;
    ++g_stampId;
    std::vector<std::pair<int, int>> queue;
    queue.reserve(4096);
    const std::size_t start = cell_of(tx, ty);
    g_dist[start] = 0;
    g_stamp[start] = g_stampId;
    queue.push_back({tx, ty});
    std::size_t head = 0;
    while (head < queue.size() && head < static_cast<std::size_t>(max_nodes)) {
        const auto [cx, cy] = queue[head++];
        const int d = g_dist[cell_of(cx, cy)];
        for (int dy = -1; dy <= 1; ++dy) {
            for (int dx = -1; dx <= 1; ++dx) {
                if (dx == 0 && dy == 0) continue;
                const int nx = cx + dx, ny = cy + dy;
                if (!in_grid(nx, ny)) continue;
                const std::size_t nc = cell_of(nx, ny);
                if (g_stamp[nc] == g_stampId) continue;
                const std::uint8_t t = g_ter[nc];
                if (t != 0 && (t & mask) == 0) continue;   // known and impassable
                g_stamp[nc] = g_stampId;
                g_dist[nc] = d + 1;
                queue.push_back({nx, ny});
            }
        }
    }
}

// Walk the distance field from (ux,uy) toward the target and return the
// farthest currently visible cell along the way.
bool path_step(int ux, int uy, int& out_x, int& out_y) {
    if (g_dist.empty()) return false;
    int cx = ux, cy = uy;
    bool found = false;
    for (int step = 0; step < 14; ++step) {
        const int cur = g_dist[cell_of(cx, cy)];
        int bx = -1, by = -1, bd = (cur < 0 ? 1 << 30 : cur);
        for (int dy = -1; dy <= 1; ++dy) {
            for (int dx = -1; dx <= 1; ++dx) {
                if (dx == 0 && dy == 0) continue;
                const int nx = cx + dx, ny = cy + dy;
                if (!in_grid(nx, ny)) continue;
                const std::size_t nc = cell_of(nx, ny);
                if (g_stamp[nc] != g_stampId) continue;
                const int d = g_dist[nc];
                if (d >= 0 && d < bd) { bd = d; bx = nx; by = ny; }
            }
        }
        if (bx < 0) break;
        cx = bx;
        cy = by;
        const std::uint8_t t = g_ter[cell_of(cx, cy)];
        if (g_vis[cell_of(cx, cy)] && (t == 0 || (t & g_mask) != 0)) {
            out_x = cx;
            out_y = cy;
            found = true;
        }
    }
    return found;
}

void ensure_bfs(int tx, int ty, int mask) {
    if (tx == g_bfsX && ty == g_bfsY && mask == g_bfsMask) return;
    bfs_to(tx, ty, mask);
    g_bfsX = tx;
    g_bfsY = ty;
    g_bfsMask = mask;
}

void remember_enemy_building(int x, int y, int frame, std::string_view type) {
    for (auto& s : g_enemyBld) {
        if (dist(s.x, s.y, x, y) <= 3) {
            s.x = x;
            s.y = y;
            s.frame = frame;
            if (!type.empty()) s.type = std::string(type);
            return;
        }
    }
    if (g_enemyBld.size() < 96) g_enemyBld.push_back({x, y, frame, std::string(type)});
}

// higher = more valuable to destroy
int structure_priority(std::string_view t) {
    if (ends_with(t, "WALL")) return -1000;
    if (is_power(t)) return 130;
    if (is_conyard(t)) return 120;
    if (is_weapon(t) || is_yard(t)) return 110;
    if (is_radar(t) || is_tech(t)) return 100;
    if (is_refinery(t)) return 90;
    if (is_barracks(t)) return 80;
    if (is_sam(t) || ieq(t, "ATESLA") || ieq(t, "TESLA") || is_pill(t) || ieq(t, "GTGCAN"))
        return 40;
    return 60;
}

// ---------------------------------------------------------------------------
// production plan
// ---------------------------------------------------------------------------

using BPred = bool (*)(std::string_view);

struct BuildWant {
    BPred pred;
    int count;
    int reserve;  // credits that must remain for units after paying
};

int count_own(const std::vector<UnitInfo>& buildings, BPred pred) {
    int n = 0;
    for (const auto& b : buildings)
        if (pred(b.type)) ++n;
    return n;
}

int price_of_type(BPred pred) {
    if (pred == is_power) return 800;
    if (pred == is_barracks) return 500;
    if (pred == is_refinery) return 2000;
    if (pred == is_weapon) return 2000;
    if (pred == is_yard) return 1000;
    if (pred == is_radar) return 1000;
    if (pred == is_tech) return 2000;
    if (pred == is_sam) return 1000;
    if (pred == is_pill) return 500;
    return 800;
}

// returns the predicate of the next wanted building, or nullptr
BPred next_building(const std::vector<UnitInfo>& buildings,
                    const std::unordered_map<std::string, int>& pending,
                    long long credits, bool mw, int& want_count,
                    const std::unordered_map<std::string, int>* skip = nullptr,
                    int frame = 0) {
    static const BuildWant battle[] = {
        {is_power, 1, 0},     {is_barracks, 1, 0}, {is_refinery, 1, 0},
        {is_weapon, 1, 0},    {is_radar, 1, 300},  {is_pill, 1, 400},
        {is_refinery, 2, 1200}, {is_weapon, 2, 1800}, {is_tech, 1, 2500},
        {is_sam, 1, 2500},    {is_pill, 2, 2500},
    };
    static const BuildWant meat[] = {
        {is_power, 1, 0},     {is_barracks, 1, 0}, {is_refinery, 1, 0},
        {is_weapon, 1, 0},    {is_radar, 1, 300},  {is_pill, 1, 400},
        {is_refinery, 2, 1200}, {is_weapon, 2, 1800}, {is_sam, 2, 2500},
        {is_pill, 2, 2500},
    };
    static const BuildWant naval_sea[] = {
        {is_power, 1, 0},     {is_barracks, 1, 0}, {is_refinery, 1, 0},
        {is_radar, 1, 200},   {is_refinery, 2, 300}, {is_yard, 1, 600},
        {is_weapon, 1, 1200}, {is_yard, 2, 2000},  {is_tech, 1, 2500},
        {is_sam, 1, 2500},    {is_pill, 2, 2500},
    };
    static const BuildWant naval_land[] = {
        {is_power, 1, 0},     {is_barracks, 1, 0}, {is_refinery, 1, 0},
        {is_weapon, 1, 0},    {is_refinery, 2, 300}, {is_radar, 1, 500},
        {is_weapon, 2, 1800}, {is_tech, 1, 2500},  {is_sam, 2, 2500},
        {is_pill, 2, 2500},
    };
    static const BuildWant wealth[] = {
        {is_power, 1, 0},     {is_barracks, 1, 0}, {is_radar, 1, 0},
        {is_pill, 1, 600},    {is_yard, 1, 2500},  {is_weapon, 1, 2500},
        {is_sam, 1, 2500},    {is_weapon, 2, 3500}, {is_tech, 1, 4000},
    };
    const BuildWant* plan = battle;
    std::size_t n = sizeof(battle) / sizeof(battle[0]);
    if (g_mode == "meatgrind") { plan = meat; n = sizeof(meat) / sizeof(meat[0]); }
    else if (g_mode == "navalwar") {
        if (g_water_near) { plan = naval_sea; n = sizeof(naval_sea) / sizeof(naval_sea[0]); }
        else { plan = naval_land; n = sizeof(naval_land) / sizeof(naval_land[0]); }
    }
    else if (g_mode == "megawealth") { plan = wealth; n = sizeof(wealth) / sizeof(wealth[0]); }
    (void)mw;
    for (std::size_t i = 0; i < n; ++i) {
        const auto& w = plan[i];
        if (skip) {
            bool skipped = false;
            for (const auto& [t, until] : *skip)
                if (until > frame && w.pred(t)) skipped = true;
            if (skipped) continue;
        }
        int have = count_own(buildings, w.pred);
        for (const auto& [t, c] : pending)
            if (w.pred(t)) have += c;
        if (have < w.count && credits >= w.reserve + price_of_type(w.pred)) {
            want_count = w.count;
            return w.pred;
        }
    }
    return nullptr;
}

struct UnitWant {
    const char* type;
    int weight;
};

struct LanePlan {
    const char* lane;
    std::vector<UnitWant> wants;
    int depth;
};

std::vector<LanePlan> lane_plans() {
    if (g_mode == "navalwar") {
        if (g_water_near) {
            return {
                {"naval", {{"LCRF", 1}, {"DEST", 8}, {"AEGIS", 2}, {"CARRIER", 2}}, 2},
                {"vehicle", {{"FV", 2}, {"HTK", 1}}, 1},
                {"infantry", {{"GGI", 3}, {"E1", 2}}, 2},
                {"aircraft", {{"BEAG", 4}}, 2},
            };
        }
        return {
            {"vehicle", {{"FV", 4}, {"HTK", 2}}, 2},
            {"infantry", {{"GGI", 4}, {"E1", 1}}, 2},
            {"aircraft", {{"BEAG", 5}}, 2},
        };
    }
    if (g_mode == "meatgrind") {
        return {
            {"vehicle", {{"MTNK", 5}, {"FV", 2}, {"HTK", 1}}, 3},
            {"infantry", {{"GGI", 3}, {"E1", 2}}, 2},
            {"aircraft", {{"BEAG", 5}}, 2},
        };
    }
    if (g_mode == "megawealth") {
        return {
            {"naval", {{"LCRF", 3}, {"DEST", 1}}, 1},
            {"aircraft", {{"BEAG", 6}}, 2},
            {"vehicle", {{"MTNK", 5}, {"FV", 2}}, 2},
            {"infantry", {{"GGI", 2}, {"E1", 2}}, 1},
        };
    }
    return {
        {"vehicle", {{"MTNK", 6}, {"SREF", 3}, {"FV", 1}}, 2},
        {"infantry", {{"GGI", 3}, {"E1", 2}}, 2},
        {"aircraft", {{"BEAG", 4}}, 2},
        {"naval", {{"DEST", 3}, {"CARRIER", 2}, {"AEGIS", 1}}, 1},
    };
}

// ---------------------------------------------------------------------------
// main decision
// ---------------------------------------------------------------------------

// Order a unit toward (tx,ty) using a currently visible cell as a stepping stone:
// the engine only reliably moves units to cells it can currently sample.
bool order_toward(OrderBook& book, int tick, const UnitInfo& u, int tx, int ty) {
    if (dist(u.x, u.y, tx, ty) <= 2) return false;
    int bx = -1, by = -1;
    if (!(in_grid(u.x, u.y) && path_step(u.x, u.y, bx, by))) {
        // no route known: head for the visible cell closest to the target
        const int cur = dist2(u.x, u.y, tx, ty);
        long long best = 1LL << 60;
        for (int yy = std::max(0, u.y - 12); yy <= std::min(kGrid - 1, u.y + 12); ++yy) {
            for (int xx = std::max(0, u.x - 12); xx <= std::min(kGrid - 1, u.x + 12); ++xx) {
                if (!g_vis[cell_of(xx, yy)]) continue;
                const std::uint8_t t = g_ter[cell_of(xx, yy)];
                if (t == 0 || (t & g_mask) == 0) continue;
                const long long d = dist2(xx, yy, tx, ty);
                if (d < cur && d < best) { best = d; bx = xx; by = yy; }
            }
        }
        if (bx < 0) { bx = tx; by = ty; }
    }
    if (u.can_attack_march)
        return book.request(ra_arena::request::attack_march(tick, u.id, bx, by), u.id);
    if (u.can_march)
        return book.request(ra_arena::request::march(tick, u.id, bx, by), u.id);
    if (u.can_attack_move)
        return book.request(ra_arena::request::attack_move(tick, u.id, bx, by), u.id);
    return false;
}

std::vector<std::string> decide(const Value& view, const TerrainGrid& grid) {
    OrderBook book;
    long long cap = view["maxOrdersPerStep"].integer(128);
    if (cap < 1) cap = 1;
    if (cap > 128) cap = 128;
    book.cap = cap;

    g_frame = static_cast<int>(view["frame"].integer());
    const int tick = static_cast<int>(view["tick"].integer());

    const auto& actions = view["actions"].array();
    const auto& prod = view["production"].array();
    const Value& eco = view["economy"];
    const long long credits = eco["credits"].integer(0);
    const long long powerOut = eco["powerOutput"].integer(0);
    const long long powerDrain = eco["powerDrain"].integer(0);

    std::vector<UnitInfo> units, buildings, enemies;
    units.reserve(view["units"].array().size());
    for (const Value& u : view["units"].array()) units.push_back(read_unit(u));
    for (const Value& b : view["buildings"].array()) buildings.push_back(read_unit(b));
    for (const Value& e : view["enemies"].array()) enemies.push_back(read_unit(e));

    // --- map / mode bootstrap -------------------------------------------------
    if (g_mapW <= 0 || g_mapH <= 0) {
        int maxx = 0, maxy = 0;
        for (const Value& row : view["exploredTerrain"].array()) {
            maxy = std::max(maxy, static_cast<int>(row["y"].integer()));
            maxx = std::max(maxx, static_cast<int>(row["x"].integer()) +
                                      static_cast<int>(row["cells"].string().size()));
        }
        for (const auto& u : units) { maxx = std::max(maxx, u.x); maxy = std::max(maxy, u.y); }
        for (const auto& b : buildings) { maxx = std::max(maxx, b.x); maxy = std::max(maxy, b.y); }
        g_mapW = std::max(maxx + 24, 64);
        g_mapH = std::max(maxy + 24, 64);
        if (g_mapW > 512) g_mapW = 512;
        if (g_mapH > 512) g_mapH = 512;
    }
    if (g_expl.empty()) {
        g_exW = kMaxBlocks;
        g_exH = kMaxBlocks;
        g_expl.assign(static_cast<std::size_t>(g_exW) * g_exH, 0);
    }
    // grow the believed map extent from everything we can see
    {
        int maxx = g_mapW, maxy = g_mapH;
        for (const Value& row : view["exploredTerrain"].array()) {
            maxy = std::max(maxy, static_cast<int>(row["y"].integer()) + 1);
            maxx = std::max(maxx, static_cast<int>(row["x"].integer()) +
                                      static_cast<int>(row["cells"].string().size()));
        }
        for (const auto& u : units) { maxx = std::max(maxx, u.x + 1); maxy = std::max(maxy, u.y + 1); }
        for (const auto& b : buildings) { maxx = std::max(maxx, b.x + 1); maxy = std::max(maxy, b.y + 1); }
        for (const auto& e : enemies) { maxx = std::max(maxx, e.x + 1); maxy = std::max(maxy, e.y + 1); }
        for (const Value& n : view["neutralBuildings"].array()) {
            maxx = std::max(maxx, static_cast<int>(n["x"].integer()) + 1);
            maxy = std::max(maxy, static_cast<int>(n["y"].integer()) + 1);
        }
        g_mapW = std::min(512, maxx + 24);
        g_mapH = std::min(512, maxy + 24);
    }

    if (!g_modeKnown) {
        // matchInfo is delivered through the SDK cache; fall back to rule sniffing.
        const Value& mi = g_cache ? g_cache->info() : view["matchInfo"];
        if (!mi.is_null()) {
            g_mapName = std::string(mi["map"]["name"].string());
            for (char& ch : g_mapName) ch = static_cast<char>(std::toupper(ch));
            if (g_mapName.find("XMP10S4") != std::string::npos) {
                g_oil = {{72, 73}, {78, 72}, {112, 51}, {96, 95}, {56, 116}, {71, 79}, {90, 96}, {97, 90}};
            } else if (g_mapName.find("XTSUNAMI") != std::string::npos) {
                g_oil = {{50, 106}, {51, 109}, {143, 93}, {145, 96}, {83, 136}, {100, 149}, {84, 52}, {86, 49}};
            }
            if (g_mapName.find("XTSUNAMI") != std::string::npos ||
                g_mapName.find("XMP10S4") != std::string::npos)
                g_water_near = true;
            const std::string_view id = mi["mode"]["id"].string();
            if (!id.empty()) { g_mode = std::string(id); g_modeKnown = true; }
        }
    }

    // --- anchor ---------------------------------------------------------------
    int conx = -1, cony = -1;
    bool has_conyard = false;
    for (const auto& b : buildings)
        if (is_conyard(b.type)) { conx = b.x; cony = b.y; has_conyard = true; break; }
    if (conx < 0) {
        for (const auto& u : units)
            if (is_mcv(u.type)) { conx = u.x; cony = u.y; break; }
    }
    if (conx >= 0 && g_ax < 0) { g_ax = conx; g_ay = cony; }
    if (g_ax < 0 && !units.empty()) { g_ax = units[0].x; g_ay = units[0].y; }
    if (g_ax < 0) { g_ax = 128; g_ay = 128; }
    if (g_mapW < g_ax + 110) g_mapW = std::min(512, g_ax + 110);
    if (g_mapH < g_ay + 110) g_mapH = std::min(512, g_ay + 110);

    // terrain memory: remember passability and what is visible right now
    terrain_init();
    std::fill(g_vis.begin(), g_vis.end(), 0);
    for (const Value& t : view["terrain"].array()) {
        const long long passable = t["passable"].integer(-1);
        const int tx = static_cast<int>(t["x"].integer());
        const int ty = static_cast<int>(t["y"].integer());
        if (!in_grid(tx, ty)) continue;
        g_vis[cell_of(tx, ty)] = 1;
        if (passable < 0) continue;
        std::uint8_t bits = 0;
        if (passable & 0x03) bits |= 1;
        if (passable & 32) bits |= 2;
        if (passable & 16) bits |= 4;
        if (bits == 0) bits = 8;   // sampled and impassable for everything
        g_ter[cell_of(tx, ty)] = bits;
    }
    for (const auto& b : buildings)
        for (int dy = 0; dy <= 2; ++dy)
            for (int dx = 0; dx <= 2; ++dx)
                if (in_grid(b.x + dx, b.y + dy)) g_ter[cell_of(b.x + dx, b.y + dy)] = 0;
    for (const auto& e : enemies)
        if (e.category == "building" || e.category == "defense")
            for (int dy = 0; dy <= 2; ++dy)
                for (int dx = 0; dx <= 2; ++dx)
                    if (in_grid(e.x + dx, e.y + dy)) g_ter[cell_of(e.x + dx, e.y + dy)] = 0;

    update_explored(view);
    for (const Value& t : view["terrain"].array()) {
        const long long passable = t["passable"].integer(-1);
        if (passable <= 0) continue;
        if ((passable & 32) == 0 || (passable & 0x03) != 0) continue;  // water only
        const int tx = static_cast<int>(t["x"].integer());
        const int ty = static_cast<int>(t["y"].integer());
        const int wd = dist(tx, ty, g_ax, g_ay);
        if (wd <= 60) {
            g_water_near = true;
            if (g_waterX < 0 || wd < dist(g_waterX, g_waterY, g_ax, g_ay)) {
                g_waterX = tx;
                g_waterY = ty;
            }
            if (g_waterCells.size() < 48) {
                bool dup = false;
                for (const auto& c : g_waterCells)
                    if (dist(c.first, c.second, tx, ty) <= 5) { dup = true; break; }
                if (!dup) g_waterCells.push_back({tx, ty});
            }
        }
    }
    for (const Value& t : view["terrain"].array()) {
        const long long passable = t["passable"].integer(-1);
        if (passable <= 0) continue;
        if ((passable & 0x03) == 0) continue;  // needs Foot or Track
        note_passable(static_cast<int>(t["x"].integer()), static_cast<int>(t["y"].integer()));
    }
    for (const auto& u : units)
        if (u.category != "aircraft") note_passable(u.x, u.y);
    for (const auto& b : buildings) note_passable(b.x, b.y);
    for (const auto& e : enemies) {
        if (e.category == "building" || e.category == "defense") {
            remember_enemy_building(e.x, e.y, g_frame, e.type);
            g_seen_enemy_base = true;
        }
        else if (e.category != "naval" || g_water_near)
            remember_enemy_building(e.x, e.y, g_frame, e.type);
    }

    // --- learn from last step's rejections -----------------------------------
    for (const Value& r : view["orderResults"].array()) {
        const std::string_view st = r["status"].string();
        if (st == "admitted" || st == "submitted") continue;
        const long long idx = r["index"].integer(-1);
        if (idx < 0 || idx >= static_cast<long long>(g_lastOrders.size())) continue;
        const std::string& ord = g_lastOrders[static_cast<std::size_t>(idx)];
        if (ord.find(":march") == std::string::npos && ord.find(":move") == std::string::npos) continue;
        const std::size_t c1 = ord.rfind(':');
        if (c1 == std::string::npos || c1 == 0) continue;
        const std::size_t c0 = ord.rfind(':', c1 - 1);
        if (c0 == std::string::npos) continue;
        const int y = std::atoi(ord.c_str() + c1 + 1);
        const int x = std::atoi(ord.c_str() + c0 + 1);
        if (x < 0 || y < 0 || x > 511 || y > 511) continue;
        const int key = y * 512 + x;
        if (std::find(g_badCells.begin(), g_badCells.end(), key) == g_badCells.end()) {
            g_badCells.push_back(key);
            if (g_badCells.size() > 400) g_badCells.erase(g_badCells.begin());
        }
    }

    // --- production bookkeeping ----------------------------------------------
    std::unordered_map<std::string, int> pending;   // type -> pending count
    std::unordered_map<std::string, int> ready;     // type -> ready-to-place count
    std::unordered_map<std::string, int> lane_busy; // category -> any entry
    for (const Value& p : prod) {
        const std::string type{p["type"].string()};
        const std::string cat{p["category"].string()};
        const std::string_view state = p["state"].string();
        const int queued = static_cast<int>(p["queued"].integer(0));
        lane_busy[cat] = 1;
        if (state == "ready") ready[type] += 1;
        else pending[type] += 1 + std::max(0, queued);
    }

    // --- 1. deploy MCV --------------------------------------------------------
    if (!has_conyard) {
        for (const Value& act : actions) {
            if (act["kind"].string() != "deploy") continue;
            if (!is_mcv(act["type"].string())) continue;
            if (book.candidate(act)) break;
        }
    }

    // --- 2. place ready buildings --------------------------------------------
    // one placement per production category per step
    {
        const Value* best = nullptr;
        std::string best_cat;
        long long best_score = 0;
        for (const Value& act : actions) {
            if (act["kind"].string() != "place") continue;
            const std::string cat{act["category"].string()};
            if (book.used_lane.count(cat)) continue;
            const std::string_view type = act["type"].string();
            const int x = static_cast<int>(act["x"].integer());
            const int y = static_cast<int>(act["y"].integer());
            long long score = dist2(x, y, g_ax, g_ay);
            if (is_power(type)) score = score / 4;              // keep power close
            else if (is_refinery(type)) score = score / 2;
            else if (is_sam(type) || is_pill(type)) score = std::abs(dist(x, y, g_ax, g_ay) - 7) * 40;
            if (!best || score < best_score) {
                best = &act;
                best_score = score;
                best_cat = cat;
            }
        }
        if (best) book.candidate(*best, nullptr, "category");
    }

    // --- 2b. cancel ready buildings the engine cannot place ------------------
    {
        bool any_place = false;
        for (const Value& act : actions)
            if (act["kind"].string() == "place") { any_place = true; break; }
        if (!any_place) {
            for (const Value& p : prod) {
                if (p["state"].string() != "ready") continue;
                const std::string type{p["type"].string()};
                int& since = g_readySince[type];
                if (since == 0) since = g_frame > 0 ? g_frame : 1;
                const int patience = is_yard(type) ? 600 : 400;
                if (g_frame - since < patience) continue;
                for (const Value& act : actions) {
                    if (act["kind"].string() != "cancel") continue;
                    if (act["type"].string() != type) continue;
                    if (book.candidate(act, nullptr, "category")) {
                        since = 0;
                        g_skipUntil[type] = g_frame + (is_yard(type) ? 200 : 2500);
                        break;
                    }
                }
                break;
            }
        } else {
            for (const auto& [t, c] : ready) (void)c, g_readySince[t] = 0;
        }
    }

    // --- 3. building production ----------------------------------------------
    {
        long long pending_power = 0;
        for (const auto& [t, c] : pending) pending_power += power_of(t) * c;
        for (const auto& [t, c] : ready) pending_power += power_of(t) * c;
        const long long margin = powerOut - powerDrain + pending_power;
        BPred want = nullptr;
        int want_count = 0;
        const bool mw = g_mode == "megawealth";
        if (margin < 60) want = is_power;
        else want = next_building(buildings, pending, credits, mw, want_count, &g_skipUntil, g_frame);
        if (want) {
            for (const Value& act : actions) {
                if (act["kind"].string() != "produce") continue;
                if (act["category"].string() != "building") continue;
                if (!want(act["type"].string())) continue;
                if (book.candidate(act, nullptr, "category")) break;
            }
        }
    }

    // --- 4. unit production ---------------------------------------------------
    {
        int harvesters = 0, engineers = 0, infantry_count = 0, transports = 0;
        long long army_hint = 0;
        for (const auto& u : units)
            if (is_combat_unit(u.type, u.category)) army_hint += unit_value(u.type);
        for (const auto& u : units) {
            if (is_harvester(u.type)) ++harvesters;
            if (is_engineer(u.type)) ++engineers;
            if (u.category == "infantry") ++infantry_count;
            if (is_transport(u.type)) ++transports;
        }
        const bool have_refinery = count_own(buildings, is_refinery) > 0;
        const bool mw = g_mode == "megawealth";
        // oil derricks we could grab
        int oil_visible = 0;
        for (const Value& n : view["neutralBuildings"].array())
            if (is_oil(n["type"].string())) ++oil_visible;

        for (const LanePlan& lane : lane_plans()) {
            const std::string lane_name{lane.lane};
            if (book.used_lane.count(lane_name)) continue;
            // harvesters / engineers first
            std::string want;
            if (lane_name == "vehicle" && have_refinery && !mw &&
                harvesters < (count_own(buildings, is_yard) > 0 || army_hint >= 2500 ? 4 : 3)) {
                for (const Value& act : actions)
                    if (act["kind"].string() == "produce" && act["category"].string() == "vehicle" &&
                        is_harvester(act["type"].string())) { want = std::string(act["type"].string()); break; }
            }
            const bool want_oil = (oil_visible > 0 || !g_oil.empty()) && g_water_near;
            if (lane_name == "naval" && want_oil && transports < 1) {
                for (const Value& act : actions)
                    if (act["kind"].string() == "produce" && act["category"].string() == "naval" &&
                        is_transport(act["type"].string())) { want = std::string(act["type"].string()); break; }
            }
            if (lane_name == "infantry" && want_oil && engineers < 4 && transports > 0) {
                for (const Value& act : actions)
                    if (act["kind"].string() == "produce" && act["category"].string() == "infantry" &&
                        is_engineer(act["type"].string())) { want = std::string(act["type"].string()); break; }
            }
            if (want.empty() && mw && want_oil && lane_name == "infantry") {
                if (infantry_count < 8) {
                    for (const Value& act : actions)
                        if (act["kind"].string() == "produce" &&
                            act["category"].string() == "infantry" &&
                            ieq(act["type"].string(), "E1")) { want = "E1"; break; }
                }
                if (want.empty()) continue;
            }
            // in megawealth the transport + engineer play comes before any army
            if (mw && want_oil && (lane_name == "aircraft" || lane_name == "vehicle") &&
                (transports < 1 || engineers < 2) && credits < 4500)
                continue;
            if (want.empty()) {
                // weighted pick: most under-represented offered type
                std::unordered_map<std::string, int> have;
                for (const auto& u : units) have[u.type] += 1;
                for (const auto& [t, c] : pending) have[t] += c;
                double best_score = -1.0;
                for (const Value& act : actions) {
                    if (act["kind"].string() != "produce") continue;
                    if (act["category"].string() != lane_name) continue;
                    const std::string type{act["type"].string()};
                    if (is_mcv(type) || is_harvester(type) || is_engineer(type)) continue;
                    if (ieq(type, "SPY") || ieq(type, "DOG") || ieq(type, "ADOG")) continue;
                    for (const UnitWant& w : lane.wants) {
                        if (!ieq(type, w.type)) continue;
                        int owned = 0;
                        for (const auto& [ht, hc] : have)
                            if (ieq(ht, w.type)) owned += hc;
                        const double score = double(w.weight) / (1.0 + owned);
                        if (score > best_score) { best_score = score; want = type; }
                        break;
                    }
                }
            }
            if (want.empty()) continue;
            int queued_now = 0;
            auto it = pending.find(want);
            if (it != pending.end()) queued_now = it->second;
            if (queued_now >= lane.depth) continue;
            // keep a reserve so cheap infantry never starve the vehicle line
            long long reserve = 0;
            if (lane_name == "infantry") reserve = 2200;
            else if (lane_name == "aircraft") reserve = (mw && transports < 1) ? 2600 : 1200;
            else if (lane_name == "vehicle") reserve = (mw && transports < 1) ? 2200 : 0;
            if (lane_name == "infantry" && infantry_count >= 6) continue;
            if (credits < unit_value(want) + reserve) continue;
            for (const Value& act : actions) {
                if (act["kind"].string() != "produce") continue;
                if (act["category"].string() != lane_name) continue;
                if (act["type"].string() != want) continue;
                if (book.candidate(act, nullptr, "category")) break;
            }
        }
    }

    // --- 5. repair damaged buildings -----------------------------------------
    {
        int repairs = 0;
        for (const Value& act : actions) {
            if (act["kind"].string() != "repair") continue;
            if (repairs >= 3) break;
            if (book.candidate(act)) ++repairs;
        }
    }

    // --- 6. transports and engineers -----------------------------------------
    {
        std::vector<const UnitInfo*> ships;
        for (const auto& u : units)
            if (is_transport(u.type)) ships.push_back(&u);

        // oil derricks we do not own yet
        std::vector<std::pair<int, int>> derricks;
        auto owned = [&](int ox, int oy) {
            for (const auto& b : buildings)
                if (dist(b.x, b.y, ox, oy) <= 3) return true;
            return false;
        };
        for (const Value& n : view["neutralBuildings"].array())
            if (is_oil(n["type"].string())) {
                const int nx = static_cast<int>(n["x"].integer());
                const int ny = static_cast<int>(n["y"].integer());
                if (!owned(nx, ny)) derricks.push_back({nx, ny});
            }
        for (const auto& o : g_oil)
            if (!owned(o.first, o.second)) {
                bool dup = false;
                for (const auto& d : derricks)
                    if (dist(d.first, d.second, o.first, o.second) <= 3) dup = true;
                if (!dup) derricks.push_back(o);
            }

        // ships carrying passengers sail to the nearest free derrick and unload
        std::vector<std::pair<int, int>> taken;
        for (const UnitInfo* sh : ships) {
            if (book.used.count(sh->id)) continue;
            const bool loaded = sh->occupants > 0;
            if (!loaded) continue;
            int tx = -1, ty = -1, best = 1 << 30;
            for (const auto& d : derricks) {
                bool busy = false;
                for (const auto& t : taken)
                    if (dist(t.first, t.second, d.first, d.second) <= 3) busy = true;
                if (busy) continue;
                const int dd = dist2(d.first, d.second, sh->x, sh->y);
                if (dd < best) { best = dd; tx = d.first; ty = d.second; }
            }
            if (tx < 0) continue;
            taken.push_back({tx, ty});
            if (dist(sh->x, sh->y, tx, ty) <= 9) {
                for (const Value& act : actions) {
                    if (act["kind"].string() != "unload") continue;
                    if (act["unit"].string() != sh->id) continue;
                    if (book.candidate(act)) break;
                }
            } else {
                ensure_bfs(tx, ty, 2);
                order_toward(book, tick, *sh, tx, ty);
            }
        }

        // engineers: capture, else board a ship, else walk to a derrick
        for (const auto& u : units) {
            if (!is_engineer(u.type)) continue;
            if (book.used.count(u.id)) continue;
            bool done = false;
            for (const Value& act : actions) {
                if (act["kind"].string() != "capture") continue;
                if (act["unit"].string() != u.id) continue;
                const std::string tgt{act["target"].string()};
                bool is_oil_target = false;
                for (const Value& n : view["neutralBuildings"].array())
                    if (n["id"].string() == tgt && is_oil(n["type"].string())) is_oil_target = true;
                if (!is_oil_target) continue;
                if (book.candidate(act)) { done = true; break; }
            }
            if (done) continue;

            // board the nearest ship that still has room
            const UnitInfo* ship = nullptr;
            int best = 1 << 30;
            for (const UnitInfo* sh : ships) {
                if (sh->capacity > 0 && sh->occupants >= sh->capacity) continue;
                const int d = dist2(sh->x, sh->y, u.x, u.y);
                if (d < best) { best = d; ship = sh; }
            }
            if (ship) {
                if (best <= 64 && u.can_board) {
                    if (book.request(ra_arena::request::board(tick, u.id, ship->id), u.id)) continue;
                }
                ensure_bfs(ship->x, ship->y, 1);
                order_toward(book, tick, u, ship->x, ship->y);
                continue;
            }
            // no ship: walk to a derrick if land reaches it
            int tx = -1, ty = -1, bd = 1 << 30;
            for (const auto& d : derricks) {
                const int dd = dist2(d.first, d.second, u.x, u.y);
                if (dd < bd) { bd = dd; tx = d.first; ty = d.second; }
            }
            if (tx >= 0 && dist(u.x, u.y, tx, ty) > 2) {
                ensure_bfs(tx, ty, 1);
                order_toward(book, tick, u, tx, ty);
            }
        }
    }

    // --- 7. idle harvesters ---------------------------------------------------
    for (const auto& u : units) {
        if (!is_harvester(u.type)) continue;
        if (book.used.count(u.id)) continue;
        if (u.moving) continue;
        if (u.mission == "Harvest" || u.mission == "Enter" || u.mission == "Unload" ||
            u.mission == "Move" || u.mission == "Dock")
            continue;
        if (u.mission != "None" && u.mission != "Guard" && u.mission != "Sleep" &&
            u.mission != "Idle" && !u.mission.empty())
            continue;
        // find nearest ore sample in the visible terrain
        int tx = -1, ty = -1, best = 1 << 30;
        for (const auto& s : grid.samples()) {
            const int x = static_cast<int>(s % 512), y = static_cast<int>(s / 512);
            if (grid.kind_at(x, y) != 5) continue;
            const int d = dist2(x, y, u.x, u.y);
            if (d < best) { best = d; tx = x; ty = y; }
        }
        if (tx < 0) continue;
        for (const Value& act : actions) {
            if (act["kind"].string() != "harvest") continue;
            if (act["unit"].string() != u.id) continue;
            if (book.candidate(act)) break;
        }
    }

    // --- 8. army --------------------------------------------------------------
    std::vector<const UnitInfo*> army;
    int ax = 0, ay = 0;
    long long army_value = 0;
    for (const auto& u : units) {
        if (!is_combat_unit(u.type, u.category)) continue;
        army.push_back(&u);
        ax += u.x;
        ay += u.y;
        army_value += unit_value(u.type);
    }
    const int cx = army.empty() ? g_ax : ax / static_cast<int>(army.size());
    const int cy = army.empty() ? g_ay : ay / static_cast<int>(army.size());

    // threat near base? (any enemy close to the anchor or to one of our buildings)
    int threatX = -1, threatY = -1, threatD = 1 << 30;
    for (const auto& e : enemies) {
        int d = dist(e.x, e.y, g_ax, g_ay);
        for (const auto& b : buildings) d = std::min(d, dist(e.x, e.y, b.x, b.y));
        if (d < 30 && d < threatD) { threatD = d; threatX = e.x; threatY = e.y; }
    }

    // choose a strategic target
    int tx = -1, ty = -1;
    bool defend = threatX >= 0;
    if (defend) {
        tx = threatX;
        ty = threatY;
    } else {
        // best remembered enemy structure: value over distance
        long long best = -(1LL << 40);
        for (const auto& s : g_enemyBld) {
            const int prio = structure_priority(s.type);
            if (prio < 0) continue;
            const long long score = prio * 400LL - dist2(s.x, s.y, cx, cy) / 8;
            if (score > best) { best = score; tx = s.x; ty = s.y; }
        }
        if (tx < 0) {
            // nothing known about the enemy: head for the farthest unexplored
            // block inside the believed map bounds (1v1 starts sit on a diagonal)
            // before the enemy base is known: go far (1v1 starts sit on a
            // diagonal); afterwards sweep the nearest unexplored block so the
            // last structures and units get found and the game can be closed
            const bool sweep = g_seen_enemy_base || (g_frame > 9000 && g_enemyBld.empty());
            long long bestd = sweep ? (1LL << 60) : -1;
            const int bxmax = std::min(g_exW, (g_mapW + kBlock - 1) / kBlock);
            const int bymax = std::min(g_exH, (g_mapH + kBlock - 1) / kBlock);
            for (int by = 0; by < bymax; ++by) {
                for (int bx = 0; bx < bxmax; ++bx) {
                    if (block_known(bx, by)) continue;
                    const int px = bx * kBlock + kBlock / 2;
                    const int py = by * kBlock + kBlock / 2;
                    if (is_bad_cell(px, py)) continue;
                    const long long d = sweep ? dist2(px, py, cx, cy) : dist2(px, py, g_ax, g_ay);
                    if (sweep ? (d < bestd) : (d > bestd)) { bestd = d; tx = px; ty = py; }
                }
            }
            if (tx < 0 && !g_passable.empty()) {
                long long bd = -1;
                for (const auto& cell : g_passable) {
                    if (cell.first < 0 || is_bad_cell(cell.first, cell.second)) continue;
                    const long long d = dist2(cell.first, cell.second, g_ax, g_ay);
                    if (d > bd) { bd = d; tx = cell.first; ty = cell.second; }
                }
            }
        }
        if (tx < 0 && !g_passable.empty()) {
            // fallback: any known passable cell far from the base
            long long bestd = -1;
            for (const auto& cell : g_passable) {
                if (cell.first < 0 || is_bad_cell(cell.first, cell.second)) continue;
                const long long d = dist2(cell.first, cell.second, g_ax, g_ay);
                if (d > bestd) { bestd = d; tx = cell.first; ty = cell.second; }
            }
        }
        if (tx < 0) { tx = g_mapW / 2; ty = g_mapH / 2; }
        g_huntX = tx;
        g_huntY = ty;
    }

    // forget enemy structures we can currently see are gone
    for (std::size_t i = 0; i < g_enemyBld.size();) {
        const Seen& sb = g_enemyBld[i];
        bool visible = in_grid(sb.x, sb.y) && g_vis[cell_of(sb.x, sb.y)];
        bool present = false;
        if (visible)
            for (const auto& e : enemies)
                if ((e.category == "building" || e.category == "defense") &&
                    dist(e.x, e.y, sb.x, sb.y) <= 3) { present = true; break; }
        if (visible && !present) g_enemyBld.erase(g_enemyBld.begin() + static_cast<long>(i));
        else ++i;
    }

    // one distance field per step for the main strategic target
    {
        int mask = 1;
        bool any_naval = false, any_air = false;
        for (const UnitInfo* u : army) {
            if (u->category == "naval") any_naval = true;
            if (u->category == "aircraft") any_air = true;
        }
        if (any_naval) mask |= 2;
        if (any_air) mask |= 4;
        if (in_grid(tx, ty)) ensure_bfs(tx, ty, mask);
    }

    // stagnation watchdog: keep the same target for too long without arriving
    if (!defend && tx >= 0) {
        if (tx != g_tgtX || ty != g_tgtY) {
            g_tgtX = tx;
            g_tgtY = ty;
            g_tgtSince = g_frame;
            g_cenX = cx;
            g_cenY = cy;
        } else if (g_frame - g_tgtSince > 900 && dist(cx, cy, tx, ty) > 10) {
            mark_bad(tx, ty);
            g_recentTargets.push_back({tx, ty});
            if (g_recentTargets.size() > 10) g_recentTargets.erase(g_recentTargets.begin());
            g_tgtX = -1;
        }
        if (dist(cx, cy, tx, ty) <= 8) {
            g_recentTargets.push_back({tx, ty});
            if (g_recentTargets.size() > 10) g_recentTargets.erase(g_recentTargets.begin());
            g_tgtX = -1;
        }
    }

    const bool hold_for_yard = [&] {
        for (const Value& p : prod)
            if (is_yard(p["type"].string())) return true;
        return false;
    }();
    const bool attack_ready =
        army_value >= 8000 || (g_frame > 26000 && army_value >= 4000) ||
        (g_mode == "megawealth" && army_value >= 3500) || g_armyPhase == 1;
    if (!defend && attack_ready) {
        if (g_armyPhase == 0) { g_armyPhase = 1; g_attackSince = g_frame; }
    }
    const bool attacking = defend || (g_armyPhase == 1 && !hold_for_yard);

    // attack candidates: (unit,target) -> action
    std::unordered_map<std::string, const Value*> attack_acts;
    attack_acts.reserve(actions.size() * 2);
    for (const Value& act : actions) {
        if (act["kind"].string() != "attack") continue;
        const std::string_view u = act["unit"].string();
        const std::string_view t = act["target"].string();
        if (u.empty() || t.empty()) continue;
        std::string key;
        key.reserve(u.size() + t.size() + 1);
        key.append(u).append("|").append(t);
        attack_acts.emplace(std::move(key), &act);
    }

    // when the enemy base is still unknown only a couple of scouts explore
    const bool enemy_known = !g_enemyBld.empty();
    std::unordered_set<std::string> scouts;
    if (!enemy_known && !defend && army.size() > 3) {
        std::vector<std::pair<int, const UnitInfo*>> by_value;
        by_value.reserve(army.size());
        for (const UnitInfo* u : army) {
            int v = unit_value(u->type);
            if (u->category == "aircraft") v = -1;   // aircraft scout best
            by_value.push_back({v, u});
        }
        std::sort(by_value.begin(), by_value.end(),
                  [](const auto& a, const auto& b) { return a.first < b.first; });
        for (std::size_t i = 0; i < 2 && i < by_value.size(); ++i)
            scouts.insert(by_value[i].second->id);
    }

    // one local scout keeps revealing the area around the base (needed to find
    // shoreline for shipyard placement and to spot early rushes)
    std::unordered_set<std::string> local_scout;
    int lsx = -1, lsy = -1;
    {
        long long bestd = 1LL << 60;
        const int bxmax = std::min(g_exW, (g_mapW + kBlock - 1) / kBlock);
        const int bymax = std::min(g_exH, (g_mapH + kBlock - 1) / kBlock);
        for (int by = 0; by < bymax; ++by)
            for (int bx = 0; bx < bxmax; ++bx) {
                if (block_known(bx, by)) continue;
                const int px = bx * kBlock + kBlock / 2;
                const int py = by * kBlock + kBlock / 2;
                const int dd = dist(px, py, g_ax, g_ay);
                if (dd > 26 || is_bad_cell(px, py)) continue;
                const long long d = dist2(px, py, g_ax, g_ay);
                if (d < bestd) { bestd = d; lsx = px; lsy = py; }
            }
        bool yard_waiting = false;
        for (const Value& p : prod)
            if (is_yard(p["type"].string())) yard_waiting = true;
        const int want_scouts = yard_waiting ? 3 : 1;
        std::vector<std::pair<int, int>> shore_targets;
        if (yard_waiting && !g_waterCells.empty()) {
            // nearest water first, then the spots farthest from the ones already picked
            std::vector<std::pair<int, int>> pool = g_waterCells;
            std::sort(pool.begin(), pool.end(), [&](const auto& a, const auto& b) {
                return dist2(a.first, a.second, g_ax, g_ay) < dist2(b.first, b.second, g_ax, g_ay);
            });
            shore_targets.push_back(pool.front());
            while (shore_targets.size() < 3 && pool.size() > shore_targets.size()) {
                int besti = -1;
                long long bestd = -1;
                for (std::size_t i = 0; i < pool.size(); ++i) {
                    long long d = 1LL << 60;
                    for (const auto& t : shore_targets)
                        d = std::min(d, (long long)dist2(pool[i].first, pool[i].second, t.first, t.second));
                    if (d > bestd) { bestd = d; besti = static_cast<int>(i); }
                }
                if (besti < 0) break;
                shore_targets.push_back(pool[besti]);
            }
            lsx = shore_targets[0].first;
            lsy = shore_targets[0].second;
        }
        if (lsx >= 0 && !army.empty()) {
            for (int n = 0; n < want_scouts; ++n) {
                const UnitInfo* pick = nullptr;
                int bestv = 1 << 30;
                for (const UnitInfo* u : army) {
                    if (scouts.count(u->id) || local_scout.count(u->id)) continue;
                    const int v = unit_value(u->type) + dist(u->x, u->y, lsx, lsy) * 50;
                    if (v < bestv) { bestv = v; pick = u; }
                }
                if (!pick) break;
                local_scout.insert(pick->id);
            }
        }
    }

    // home guard: the units closest to the base stay behind
    std::unordered_set<std::string> guard;
    if (army.size() > 6) {
        std::vector<std::pair<int, const UnitInfo*>> by_base;
        by_base.reserve(army.size());
        for (const UnitInfo* u : army) by_base.push_back({dist2(u->x, u->y, g_ax, g_ay), u});
        std::sort(by_base.begin(), by_base.end(),
                  [](const auto& a, const auto& b) { return a.first < b.first; });
        const std::size_t keep = std::min<std::size_t>(4, army.size() / 4);
        for (std::size_t i = 0; i < keep; ++i) guard.insert(by_base[i].second->id);
    }

    for (const UnitInfo* up : army) {
        const UnitInfo& u = *up;
        if (book.full()) break;
        if (book.used.count(u.id)) continue;

        if (local_scout.count(u.id) && !defend && lsx >= 0) {
            auto it = g_scoutTarget.find(u.id);
            const int sx = it == g_scoutTarget.end() ? lsx : it->second.first;
            const int sy = it == g_scoutTarget.end() ? lsy : it->second.second;
            if (dist(u.x, u.y, sx, sy) > 2) {
                ensure_bfs(sx, sy, 1);
                order_toward(book, tick, u, sx, sy);
            }
            continue;
        }

        // direct fire order on the best visible enemy
        const UnitInfo* best_e = nullptr;
        long long best_score = 0;
        for (const auto& e : enemies) {
            std::string key;
            key.reserve(u.id.size() + e.id.size() + 1);
            key.append(u.id).append("|").append(e.id);
            if (!attack_acts.count(key)) continue;
            const int d = dist(u.x, u.y, e.x, e.y);
            long long score = 1000 - d * 10;
            if (e.category == "building" || e.category == "defense")
                score += structure_priority(e.type);
            else
                score += 70;   // armed units first: they shoot back
            if (u.target == e.id) score += 200;   // keep current target
            if (score < 0) continue;
            if (score > best_score) { best_score = score; best_e = &e; }
        }
        if (best_e && dist(u.x, u.y, best_e->x, best_e->y) <= 16) {
            std::string key;
            key.reserve(u.id.size() + best_e->id.size() + 1);
            key.append(u.id).append("|").append(best_e->id);
            auto it = attack_acts.find(key);
            if (it != attack_acts.end()) {
                if (u.target != best_e->id || !u.moving) book.candidate(*it->second);
                if (book.used.count(u.id)) continue;
            }
        }

        if (!attacking) {
            // gather in front of the base toward the enemy side
            const int gx = g_ax + (tx > g_ax ? 5 : -5);
            const int gy = g_ay + (ty > g_ay ? 5 : -5);
            if (dist(u.x, u.y, gx, gy) > 6 && !(u.has_dest && dist(u.dx, u.dy, gx, gy) <= 3))
                order_toward(book, tick, u, gx, gy);
            continue;
        }

        if (guard.count(u.id)) {
            if (dist(u.x, u.y, g_ax, g_ay) > 10 &&
                !(u.has_dest && dist(u.dx, u.dy, g_ax, g_ay) <= 4)) {
                order_toward(book, tick, u, g_ax + 2, g_ay + 2);
            }
            continue;
        }

        // move toward the strategic target through currently visible cells
        if (dist(u.x, u.y, tx, ty) <= 3) continue;
        if (u.has_dest && dist(u.dx, u.dy, tx, ty) <= 3) continue;
        order_toward(book, tick, u, tx, ty);
    }

    g_lastOrders = book.orders;
    return book.orders;
}

}  // namespace

int main() {
    static ra_arena::MatchCache cache;
    g_cache = &cache;
    ra_arena::Options opt;
    opt.name = "korea-storm";
    opt.version = "1.0.0";
    opt.cache = &cache;
    opt.match_info = true;
    return ra_arena::run(decide, opt);
}
