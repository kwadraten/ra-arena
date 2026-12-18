// World model: parsed observation, persistent map knowledge, enemy memory, order book.
#pragma once

#include <algorithm>
#include <climits>
#include <cmath>
#include <cstdint>
#include <cstdarg>
#include <cstdio>
#include <string>
#include <string_view>
#include <unordered_map>
#include <tuple>
#include <unordered_set>
#include <vector>

#include "knowledge.hpp"

using ra_arena::Value;

namespace pol {

constexpr int kMap = 512;
constexpr int kCells = kMap * kMap;
inline int idx(int x, int y) { return y * kMap + x; }
inline bool in_map(int x, int y) { return x >= 0 && y >= 0 && x < kMap && y < kMap; }
inline int dist2(int ax, int ay, int bx, int by) { const int dx = ax - bx, dy = ay - by; return dx * dx + dy * dy; }
inline double dist(int ax, int ay, int bx, int by) { return std::sqrt((double)dist2(ax, ay, bx, by)); }

struct Obj {
    std::string_view id, type, category, owner;
    int x = 0, y = 0, health = 100, cargo = -1, veterancy = 0;
    const Value* raw = nullptr;
    bool cap(std::string_view k) const {
        if (!raw) return false;
        for (const Value& c : raw->operator[]("capabilities").array()) if (c.string() == k) return true;
        return false;
    }
    bool is_building() const { return category == "building"; }
    bool is_airborne() const { const TypeInfo* t = type_info(type); return t && t->airborne; }
};

struct Mem {  // remembered enemy object
    std::string type;
    int x, y, last_seen, health;
    bool building;
};

struct UnitState {
    std::string role;         // "", "scout", "engi"
    int first_seen_tick = 0;  // tick the object was first observed (new units need a few ticks to leave their factory)
    int last_health = 100;
    int hit_tick = -1000;     // last tick this unit lost health
    int last_order_tick = -1000;
    int last_x = -1, last_y = -1, still_ticks = 0;
    int target_x = -1, target_y = -1;
    std::string order;        // last order kind
    std::string target_id;    // last attack target alias hint (position based)
    int tx = -1, ty = -1;     // last attack target position
};

struct Bot {
    // ---- map memory
    std::vector<uint8_t> explored, visible, kind, ore, blocked, walkable;
    std::vector<int32_t> ore_tick;
    std::vector<uint8_t> visited;
    // ---- observation
    std::vector<Obj> units, buildings, enemies, neutrals;
    const Value* prod_view = nullptr;
    const Value* actions = nullptr;
    // ---- persistent
    std::unordered_map<std::string, UnitState> state;
    std::vector<Mem> memory;
    long long tick = 0, frame = 0;
    int credits = 0, power_out = 0, power_drain = 0;
    int max_orders = 128;
    int rx = 100, ry = 100;
    std::string log;
    // ---- derived
    int con_x = -1, con_y = -1;
    int base_x = 0, base_y = 0;
    int spawn_x = -1, spawn_y = -1;
    int enemy_x = -1, enemy_y = -1;
    int rally_x = -1, rally_y = -1;
    std::string map_name;
    bool attacking = false;
    int stuck_place = 0;
    bool spacer_pending = false;
    bool spacer_mode = false;
    std::unordered_map<std::string, int> ghosts;        // produced but never seen (or instantly lost)
    std::unordered_map<std::string, int> ghost_tick;
    int ghost_pending_tick[2] = {-1, -1};
    std::string ghost_pending_type[2];
    std::unordered_map<std::string, int> ghost_baseline;
    std::string last_lane_head[2];                       // infantry / vehicle lane heads
    int rally_fail = 0;
    int rally_dir = 0;
    int rally_set_tick = 0;
    bool con_seen = false;
    std::unordered_set<std::string> blacklist;
    bool barracks_sold = false;
    bool enemies_near_seen = false;
    int attack_started_tick = -1;
    int attacks_done = 0;
    int attack_stall = 0;
    int last_big_threat_tick = -1000;   // a real attack on our base was repelled around then
    int air_seen_tick = -1;
    double attack_best_d = 1e9;
    int mcv_deploy_tick = -100;
    long long last_threat_value = 0;
    int last_threat_tick = -1000;
    int army_peak = 0;

    Bot() {
        explored.assign(kCells, 0); visible.assign(kCells, 0); kind.assign(kCells, 0); ore.assign(kCells, 0);
        blocked.assign(kCells, 0); walkable.assign(kCells, 0); ore_tick.assign(kCells, -1); visited.assign(kCells, 0);
    }
    void logf(const char* fmt, ...) {
        va_list ap; va_start(ap, fmt);
        char buf[400];
        vsnprintf(buf, sizeof buf, fmt, ap);
        va_end(ap);
        log += buf;
    }
};

// ---------------------------------------------------------------------------
// Order book
// ---------------------------------------------------------------------------
struct Orders {
    std::vector<std::string> out;
    std::unordered_set<std::string> used, lanes;
    int cap = 128;
    long long tick = 0;
    bool full() const { return (int)out.size() >= cap; }
    bool actor_free(std::string_view id) const { return !used.count(std::string(id)); }
    void take(std::string_view id) { used.insert(std::string(id)); }
    bool lane_free(std::string_view c) const { return !lanes.count(std::string(c)); }
    void req(std::string_view kind, std::string_view actor, int x, int y) {
        if (full() || !in_map(x, y)) return;
        out.push_back("r:" + std::to_string(tick) + ":" + std::string(kind) + ":" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y));
        take(actor);
    }
    void req_target(std::string_view kind, std::string_view actor, std::string_view target) {
        if (full()) return;
        out.push_back("r:" + std::to_string(tick) + ":" + std::string(kind) + ":" + std::string(actor) + ":" + std::string(target));
        take(actor);
    }
    bool act(const Value& a) {
        if (full()) return false;
        std::string id(a["id"].string());
        if (id.empty()) return false;
        std::string u(a["unit"].string());
        if (!u.empty() && !actor_free(u)) return false;
        std::string k(a["kind"].string()), c(a["category"].string());
        if ((k == "produce" || k == "hold" || k == "resume" || k == "cancel") && !lane_free(c)) return false;
        if (k == "place" && !lane_free("__place__")) return false;
        out.push_back(id);
        if (!u.empty()) take(u);
        if (k == "produce" || k == "hold" || k == "resume" || k == "cancel") lanes.insert(c);
        if (k == "place") lanes.insert("__place__");
        return true;
    }
};

// ---------------------------------------------------------------------------
// Parsing / updates
// ---------------------------------------------------------------------------
inline void parse_objects(const Value& arr, std::vector<Obj>& out) {
    out.clear();
    for (const Value& v : arr.array()) {
        Obj o;
        o.raw = &v;
        o.id = v["id"].string(); o.type = v["type"].string(); o.category = v["category"].string();
        o.x = (int)v["x"].integer(); o.y = (int)v["y"].integer();
        o.health = (int)v["health"].integer(100);
        o.cargo = v["cargo"].is_number() ? (int)v["cargo"].integer() : -1;
        o.veterancy = (int)v["veterancy"].integer(0);
        o.owner = v["owner"].string();
        out.push_back(o);
    }
}

inline bool land_kind(int k) { return k == 0 || k == 1 || k == 5 || k == 7; }

inline void update_map(Bot& b, const Value& view) {
    std::fill(b.visible.begin(), b.visible.end(), 0);
    for (const Value& row : view["exploredTerrain"].array()) {
        const int y = (int)row["y"].integer(-1);
        const int x0 = (int)row["x"].integer(kMap);
        const auto cells = row["cells"].string();
        if (y < 0 || y >= kMap) continue;
        for (size_t i = 0; i < cells.size(); ++i) {
            const int x = x0 + (int)i;
            if (x >= kMap) break;
            if (x < 0) continue;
            char c = cells[i];
            int k = -1;
            if (c >= '0' && c <= '9') k = c - '0';
            else if (c >= 'a' && c <= 'b') k = c - 'a' + 10;
            else if (c >= 'g' && c <= 'r') k = c - 'g';
            if (k < 0) continue;
            const int at = idx(x, y);
            if (!b.explored[at]) b.explored[at] = (uint8_t)(k + 1);
            if (land_kind(k)) b.walkable[at] = 1;
        }
    }
    for (const Value& t : view["terrain"].array()) {
        const int x = (int)t["x"].integer(-1), y = (int)t["y"].integer(-1);
        if (!in_map(x, y)) continue;
        const int k = (int)t["kind"].integer(-1);
        if (k < 0) continue;
        const int at = idx(x, y);
        b.visible[at] = 1;
        b.kind[at] = (uint8_t)(k + 1);
        if (k == 5) { b.ore[at] = t["gems"].boolean() ? 2 : 1; b.ore_tick[at] = (int)b.tick; }
        else b.ore[at] = 0;
        const bool has_obj = !t["object"].string().empty();
        const bool has_ovl = !t["overlay"].string().empty();
        b.blocked[at] = (has_obj || has_ovl) ? 1 : 0;
        if (land_kind(k)) { b.walkable[at] = 1; b.explored[at] = (uint8_t)(k + 1); }
    }
}

inline void update_memory(Bot& b) {
    std::vector<bool> seen(b.memory.size(), false);
    for (const auto& e : b.enemies) {
        bool matched = false;
        for (size_t i = 0; i < b.memory.size(); ++i) {
            Mem& m = b.memory[i];
            if (m.type != std::string(e.type)) continue;
            const int tol = e.is_building() ? 1 : 9;
            if (dist2(e.x, e.y, m.x, m.y) <= tol) { m.x = e.x; m.y = e.y; m.last_seen = (int)b.tick; m.health = e.health; seen[i] = true; matched = true; break; }
        }
        if (!matched) { b.memory.push_back({std::string(e.type), e.x, e.y, (int)b.tick, e.health, e.is_building()}); seen.push_back(true); }
    }
    b.memory.erase(std::remove_if(b.memory.begin(), b.memory.end(), [&](const Mem& m) {
        const size_t i = (size_t)(&m - b.memory.data());
        (void)i;
        if (m.building) {
            if (in_map(m.x, m.y) && b.visible[idx(m.x, m.y)] && b.tick - m.last_seen >= 3) return true;  // was visible, no longer there
            return b.tick - m.last_seen > 3000;
        }
        return b.tick - m.last_seen > 40;
    }), b.memory.end());
}

inline void update_base(Bot& b) {
    b.con_x = b.con_y = -1;
    for (const auto& bl : b.buildings) if (is_conyard(bl.type)) { b.con_x = bl.x; b.con_y = bl.y; break; }
    if (b.con_x >= 0) { b.base_x = b.con_x + 1; b.base_y = b.con_y + 1; return; }
    double sx = 0, sy = 0; int n = 0;
    for (const auto& bl : b.buildings) { sx += bl.x; sy += bl.y; ++n; }
    if (n) { b.base_x = (int)(sx / n + 0.5); b.base_y = (int)(sy / n + 0.5); return; }
    if (!b.units.empty()) { b.base_x = b.units[0].x; b.base_y = b.units[0].y; }
}

inline int nearest_ore(const Bot& b, int x, int y, int maxr, bool gems_only = false) {
    int best = -1, bd = maxr * maxr;
    for (int yy = std::max(0, y - maxr); yy <= std::min(kMap - 1, y + maxr); ++yy)
        for (int xx = std::max(0, x - maxr); xx <= std::min(kMap - 1, x + maxr); ++xx) {
            const uint8_t o = b.ore[idx(xx, yy)];
            if (!o || (gems_only && o != 2)) continue;
            const int d = dist2(xx, yy, x, y);
            if (d < bd) { bd = d; best = idx(xx, yy); }
        }
    return best;
}

// ore cell with the most ore neighbours near (x,y): good harvest anchor
inline int best_ore_anchor(const Bot& b, int x, int y, int maxr) {
    int best = -1; long long bs = LLONG_MIN;
    for (int yy = std::max(0, y - maxr); yy <= std::min(kMap - 1, y + maxr); ++yy)
        for (int xx = std::max(0, x - maxr); xx <= std::min(kMap - 1, x + maxr); ++xx) {
            if (!b.ore[idx(xx, yy)]) continue;
            int cnt = 0;
            for (int dy = -2; dy <= 2; ++dy) for (int dx = -2; dx <= 2; ++dx) if (in_map(xx + dx, yy + dy) && b.ore[idx(xx + dx, yy + dy)]) ++cnt;
            long long score = (long long)cnt * 6 - dist2(xx, yy, x, y) / 4 + (b.ore[idx(xx, yy)] == 2 ? 10 : 0);
            if (score > bs) { bs = score; best = idx(xx, yy); }
        }
    return best;
}

inline int count_type(const std::vector<Obj>& v, std::string_view t) { int n = 0; for (const Obj& o : v) if (o.type == t) ++n; return n; }

// production helpers (view["production"])
inline bool lane_busy(const Bot& b, std::string_view cat) {
    for (const Value& p : b.prod_view->array()) if (p["category"].string() == cat) return true;
    return false;
}
inline std::string lane_head_state(const Bot& b, std::string_view cat) {
    for (const Value& p : b.prod_view->array()) if (p["category"].string() == cat) return std::string(p["state"].string());
    return "";
}
inline std::string lane_head_type(const Bot& b, std::string_view cat) {
    for (const Value& p : b.prod_view->array()) if (p["category"].string() == cat) return std::string(p["type"].string());
    return "";
}
inline int queued_count(const Bot& b, std::string_view type) {
    int n = 0;
    for (const Value& p : b.prod_view->array()) if (p["type"].string() == type) n += 1 + (int)p["queued"].integer(0);
    return n;
}
inline const Value* find_produce(const Value& actions, std::string_view category, std::string_view type) {
    for (const Value& a : actions.array()) {
        if (a["kind"].string() != "produce") continue;
        if (a["category"].string() != category) continue;
        if (a["type"].string() == type) return &a;
    }
    return nullptr;
}
inline bool offered_produce(const Value& actions, std::string_view category, std::string_view type) { return find_produce(actions, category, type) != nullptr; }

}  // namespace pol
