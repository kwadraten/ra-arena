#include "ra_arena_bot.hpp"

#include <algorithm>
#include <cstdlib>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

namespace {

using ra_arena::Value;
using SV = std::string_view;

int cheb(int ax, int ay, int bx, int by) { return std::max(std::abs(ax - bx), std::abs(ay - by)); }

enum Mode { M_BATTLE, M_MEAT, M_NAVAL, M_MW };

struct TypeInfo {
    int price = -1;
    int frames = -1;
    int power = 0;
    int limit = 0;
    bool banned = false;
    bool known = false;
};

struct UnitMem {
    std::string type;
    int x = 0, y = 0;
    int idle = 0;
    int last_order_step = -100000;
    int ox = 0, oy = 0;
    bool ordered = false;
    bool home = false;
    int tx = 0, ty = 0;
    int cx = -1, cy = -1;
    bool has_target = false;
};

struct PlaceCand {
    std::string id;
    std::string type;
    std::string category;
    int x = 0, y = 0;
};

struct UnitAct {
    std::string id;
    std::string kind;
    int x = -1, y = -1;
    std::string target;
    std::string target_type;
    std::string target_cat;
    int target_health = 100;
    int target_x = 0, target_y = 0;
};

struct Bot {
    bool meta_loaded = false;
    Mode mode = M_BATTLE;
    bool mode_known = false;
    int map_w = 0, map_h = 0;
    std::unordered_map<std::string, TypeInfo> types;
    std::vector<UnitMem> mem;
    std::vector<std::pair<int, int>> ore;
    std::vector<std::pair<int, int>> enemy_bld;
    std::vector<std::pair<int, int>> enemy_seen;
    int last_enemy_step = -100000;
    std::map<std::string, int> lane_last_step;
    std::vector<char> block_seen;
    int bw = 16, bh = 16;
    int step = 0;
    int base_x = 0, base_y = 0;
    bool base_known = false;
    bool wave = false;
    int last_explore_step = -100000;
    std::pair<int, int> frontier{0, 0};
    bool frontier_valid = false;
    int spawn_ax = 0, spawn_ay = 0, spawn_bx = 0, spawn_by = 0;
    bool spawn_known = false;
    int guess_x = 0, guess_y = 0;
    bool guess_valid = false;
    std::vector<std::pair<int, int>> derrick_table;
    std::vector<std::pair<int, int>> bad_derricks;
    int last_rally_step = -100000;
    std::set<std::string> home_ids;
    std::vector<std::pair<int, int>> enemy_econ;
    std::set<int> visited;
    std::map<std::string, int> lane_free_step;
    std::map<std::string, int> goal_wait;
    std::set<std::string> unavailable;
};

Bot& bot() {
    static Bot b;
    return b;
}

const std::unordered_map<std::string, int>& value_table() {
    static const std::unordered_map<std::string, int> t = {
        {"MTNK", 700}, {"HTNK", 900}, {"TTNK", 1200}, {"APOC", 1750}, {"SREF", 1200}, {"MGTK", 1000},
        {"FV", 600},   {"HTK", 500},  {"ROBO", 600}, {"BEAG", 1200}, {"ORCA", 1200}, {"ZEP", 2000},
        {"E1", 200},   {"E2", 100},   {"GGI", 400},  {"SHK", 500},   {"INIT", 200},  {"YURI", 800},
        {"CMIN", 1400},{"HARV", 1400},{"SMIN", 1750},{"ENGINEER", 500}, {"SENGINEER", 500},
        {"DEST", 1000},{"AEGIS", 1200},{"CARRIER", 2000}, {"DRED", 2000}, {"SUB", 1000},
        {"SQD", 1000}, {"DLPH", 500}, {"HYD", 600}, {"BFRT", 2000}, {"V3", 800}, {"DRON", 500},
        {"DESO", 600}, {"TANY", 1500},{"BORIS", 1500}, {"LTNK", 700}, {"YTNK", 1200},
        {"AMCV", 2500},{"SMCV", 2500},{"PCV", 2500}, {"SHAD", 1000}, {"JUMPJET", 600},
        {"SNIPE", 600},{"GHOST", 1000},{"CIVAN", 1750}, {"CCOMAND", 2000}, {"PTROOP", 1000},
        {"GAPILL", 500},{"NASAM", 1000},{"ATESLA", 1500},{"TESLA", 1500},{"NAFLAK", 1000},
        {"GTGCAN", 2000},{"YAGGUN", 1000},{"NALASR", 500},{"NATBNK", 400},
        {"GAPOWR", 800},{"GAPILE", 500},{"GAREFN", 2000},{"GAWEAP", 2000},{"GAAIRC", 1000},
        {"GATECH", 2000},{"GAYARD", 1000},{"NARADR", 1000},{"NAWEAP", 2000},{"NAHAND", 500},
        {"NAREFN", 2000},{"NATECH", 2000},{"YACNST", 2500},{"GACNST", 2500},
    };
    return t;
}

int type_value(const Bot& b, const std::string& code) {
    auto it = b.types.find(code);
    if (it != b.types.end() && it->second.price > 0) return it->second.price;
    const auto& t = value_table();
    auto jt = t.find(code);
    if (jt != t.end()) return jt->second;
    return 600;
}

bool is_harvester(SV t) { return t == "CMIN" || t == "HARV" || t == "SMIN"; }
bool is_mcv(SV t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
bool is_engineer(SV t) { return t == "ENGINEER" || t == "SENGINEER" || t == "YENGINEER"; }
bool is_power(SV t) { return t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR" || t == "NANRCT"; }
bool is_refinery(SV t) { return t == "GAREFN" || t == "NAREFN" || t == "YAREFN"; }
bool is_defense(SV t) {
    return t == "GAPILL" || t == "NASAM" || t == "ATESLA" || t == "TESLA" || t == "NAFLAK" ||
           t == "GTGCAN" || t == "YAGGUN" || t == "NALASR" || t == "NATBNK";
}

struct Goal {
    const char* code;
    int count;
};

int plan_core(Mode m) {
    switch (m) {
        case M_MEAT: return 5;
        case M_NAVAL: return 4;
        case M_MW: return 4;
        default: return 5;
    }
}

const std::vector<Goal>& build_plan(Mode m) {
    static const std::vector<Goal> battle = {
        {"GAPOWR", 1}, {"GAPILE", 1}, {"GAREFN", 1}, {"GAWEAP", 1}, {"GAPILL", 1}, {"GAREFN", 2},
        {"GAPILL", 2}, {"GAAIRC", 1}, {"GAWEAP", 2}, {"GATECH", 1}, {"NASAM", 2}, {"GAPOWR", 3}};
    static const std::vector<Goal> meat = {
        {"GAPOWR", 1}, {"GAPILE", 1}, {"GAREFN", 1}, {"GAWEAP", 1}, {"GAPILL", 1}, {"GAREFN", 2},
        {"GAPILL", 2}, {"GAAIRC", 1}, {"GAWEAP", 2}, {"NASAM", 2}, {"GAPOWR", 4}};
    static const std::vector<Goal> naval = {
        {"GAPOWR", 1}, {"GAPILE", 1}, {"GAREFN", 1}, {"GAYARD", 1}, {"GAREFN", 2}, {"GAAIRC", 1},
        {"GAPILL", 2}, {"GATECH", 1}, {"GAWEAP", 1}, {"NASAM", 2}, {"GAPOWR", 3}};
    static const std::vector<Goal> mw = {
        {"GAPOWR", 1}, {"GAPILE", 1}, {"GAWEAP", 1}, {"GAPILL", 1}, {"GAPILL", 2},
        {"GAAIRC", 1}, {"GATECH", 1}, {"NASAM", 2}, {"GAPOWR", 2}};
    switch (m) {
        case M_MEAT: return meat;
        case M_NAVAL: return naval;
        case M_MW: return mw;
        default: return battle;
    }
}

const std::vector<Goal>& unit_plan(Mode m, const std::string& lane) {
    static const std::vector<Goal> empty;
    static const std::vector<Goal> b_veh = {{"MTNK", 16}, {"FV", 4}};
    static const std::vector<Goal> b_inf = {{"E1", 6}, {"GGI", 6}};
    static const std::vector<Goal> b_air = {{"BEAG", 6}};
    static const std::vector<Goal> m_veh = {{"MTNK", 16}, {"FV", 4}};
    static const std::vector<Goal> m_inf = {{"E1", 6}, {"GGI", 6}};
    static const std::vector<Goal> m_air = {{"BEAG", 8}};
    static const std::vector<Goal> n_nav = {{"DEST", 8}, {"AEGIS", 3}, {"CARRIER", 4}};
    static const std::vector<Goal> n_veh = {{"FV", 8}};
    static const std::vector<Goal> n_inf = {{"E1", 4}, {"GGI", 3}};
    static const std::vector<Goal> n_air = {{"BEAG", 6}};
    static const std::vector<Goal> w_veh = {{"MTNK", 12}, {"FV", 1}};
    static const std::vector<Goal> w_inf = {{"E1", 3}, {"GGI", 2}};
    static const std::vector<Goal> w_air = {{"BEAG", 6}};
    const bool veh = lane == "vehicle", inf = lane == "infantry", air = lane == "aircraft",
               nav = lane == "naval";
    switch (m) {
        case M_MEAT: return veh ? m_veh : inf ? m_inf : air ? m_air : empty;
        case M_NAVAL: return nav ? n_nav : veh ? n_veh : inf ? n_inf : air ? n_air : empty;
        case M_MW: return veh ? w_veh : inf ? w_inf : air ? w_air : empty;
        default: return veh ? b_veh : inf ? b_inf : air ? b_air : empty;
    }
}

struct MapSpawn {
    const char* name;
    int ax, ay, bx, by;
};

const MapSpawn kMaps[] = {
    {"XMP32S8.MAP", 39, 82, 88, 33},
    {"TOUROFEGYPT.MAP", 20, 70, 41, 91},
    {"XTsunami.MAP", 54, 97, 96, 57},
    {"XMP10S4.MAP", 80, 40, 124, 81},
};

struct MapDerricks {
    const char* name;
    int n;
    int xy[16];
};

const MapDerricks kDerricks[] = {
    {"XMP10S4.MAP", 8, {72, 73, 78, 72, 112, 51, 96, 95, 56, 116, 71, 79, 90, 96, 97, 90}},
    {"XTsunami.MAP", 8, {100, 149, 50, 106, 86, 49, 143, 93, 84, 52, 51, 109, 83, 136, 145, 96}},
};

Mode parse_mode(SV id, SV map_name) {
    if (id == "meatgrind") return M_MEAT;
    if (id == "navalwar") return M_NAVAL;
    if (id == "megawealth") return M_MW;
    if (id == "battle") return M_BATTLE;
    if (map_name.find("TOUROFEGYPT") != SV::npos) return M_MEAT;
    if (map_name.find("XTsunami") != SV::npos) return M_NAVAL;
    if (map_name.find("XMP10S4") != SV::npos) return M_MW;
    return M_BATTLE;
}

void update_meta(Bot& b, const Value& mi) {
    const Value& mode = mi["mode"];
    const Value& map = mi["map"];
    SV id = mode["id"].string();
    SV name = map["name"].string();
    for (const MapDerricks& md : kDerricks) {
        if (name.find(md.name) != SV::npos) {
            b.derrick_table.clear();
            for (int i = 0; i < md.n; ++i) b.derrick_table.push_back({md.xy[i * 2], md.xy[i * 2 + 1]});
            break;
        }
    }
    for (const MapSpawn& ms : kMaps) {
        if (name.find(ms.name) != SV::npos) {
            b.spawn_ax = ms.ax;
            b.spawn_ay = ms.ay;
            b.spawn_bx = ms.bx;
            b.spawn_by = ms.by;
            b.spawn_known = true;
            break;
        }
    }
    if (!id.empty() || !name.empty()) {
        b.mode = parse_mode(id, name);
        b.mode_known = true;
    }
    int w = static_cast<int>(map["width"].integer(0));
    int h = static_cast<int>(map["height"].integer(0));
    if (b.block_seen.empty()) {
        b.map_w = 512;
        b.map_h = 512;
        b.bw = 16;
        b.bh = 16;
        b.block_seen.assign(256, 0);
    }
    const Value& base = mi["baseRevision"];
    if (base.is_null()) b.types.clear();
    for (const Value& r : mi["typeRules"].array()) {
        SV code = r["code"].string();
        if (code.empty()) continue;
        TypeInfo ti;
        ti.known = true;
        ti.banned = r["access"].string() == "banned";
        if (r["price"].kind() == Value::Kind::Int) ti.price = static_cast<int>(r["price"].integer(0));
        if (r["buildFrames"].kind() == Value::Kind::Int) ti.frames = static_cast<int>(r["buildFrames"].integer(0));
        if (r["power"].kind() == Value::Kind::Int) ti.power = static_cast<int>(r["power"].integer(0));
        if (r["buildLimit"].kind() == Value::Kind::Int) ti.limit = static_cast<int>(r["buildLimit"].integer(0));
        b.types[std::string(code)] = ti;
    }
    b.meta_loaded = true;
}

struct Orders {
    std::vector<std::string> out;
    std::set<std::string> actors;
    std::set<std::string> lanes;
    int cap = 128;

    bool actor(const std::string& id, const std::string& act) {
        if (id.empty() || act.empty()) return false;
        if (static_cast<int>(out.size()) >= cap) return false;
        if (actors.count(id)) return false;
        actors.insert(id);
        out.push_back(act);
        return true;
    }
    bool lane(const std::string& name, const std::string& act) {
        if (act.empty()) return false;
        if (static_cast<int>(out.size()) >= cap) return false;
        if (lanes.count(name)) return false;
        lanes.insert(name);
        out.push_back(act);
        return true;
    }
    bool raw(const std::string& act) {
        if (act.empty()) return false;
        if (static_cast<int>(out.size()) >= cap) return false;
        out.push_back(act);
        return true;
    }
};

struct UnitInfo {
    std::string id;
    std::string type;
    std::string category;
    int x = 0, y = 0;
    int health = 100;
    int mem = -1;
    bool cap_attack_move = false;
    bool cap_attack_march = false;
    bool cap_move = false;
    bool cap_march = false;
    bool cap_scatter = false;
};

struct EnemyInfo {
    std::string id;
    std::string type;
    std::string category;
    int x = 0, y = 0;
    int health = 100;
};

bool has_cap(const Value& u, const char* name) {
    for (const Value& c : u["capabilities"].array())
        if (c.string() == name) return true;
    return false;
}

std::string req(int tick, const char* kind, const std::string& actor, int x, int y) {
    std::string s = "r:" + std::to_string(tick) + ":" + kind + ":" + actor + ":" +
                    std::to_string(x) + ":" + std::to_string(y);
    return s;
}

void update_explored(Bot& b, const Value& view) {
    if (b.block_seen.empty()) return;
    for (const Value& row : view["exploredTerrain"].array()) {
        int y = static_cast<int>(row["y"].integer(-1));
        int x0 = static_cast<int>(row["x"].integer(0));
        SV cells = row["cells"].string();
        if (y < 0) continue;
        int by = y / 32;
        if (by < 0 || by >= b.bh) continue;
        for (std::size_t i = 0; i < cells.size(); i += 3) {
            char c = cells[i];
            if (c == 'f') continue;
            int x = x0 + static_cast<int>(i);
            int bx = x / 32;
            if (bx < 0 || bx >= b.bw) continue;
            b.block_seen[static_cast<std::size_t>(by * b.bw + bx)] = 1;
        }
    }
}

std::pair<int, int> pick_frontier(const Bot& b, int ax, int ay) {
    int best = -1;
    long long best_score = 0;
    for (int by = 0; by < b.bh; ++by) {
        for (int bx = 0; bx < b.bw; ++bx) {
            if (b.block_seen[static_cast<std::size_t>(by * b.bw + bx)]) continue;
            int cx = bx * 32 + 16, cy = by * 32 + 16;
            if (b.base_known && cheb(cx, cy, b.base_x, b.base_y) < 24) continue;
            if (b.visited.count(by * b.bw + bx)) continue;
            long long s = -static_cast<long long>(cheb(cx, cy, ax, ay)) * 4 -
                         cheb(cx, cy, b.map_w / 2, b.map_h / 2);
            if (best < 0 || s > best_score) {
                best = by * b.bw + bx;
                best_score = s;
            }
        }
    }
    if (best < 0) return {256, 256};
    int by = best / b.bw, bx = best % b.bw;
    return {bx * 32 + 16, by * 32 + 16};
}

std::vector<std::string> decide_impl(const Value& view) {
    Bot& b = bot();
    const int tick = static_cast<int>(view["tick"].integer(0));
    b.step = tick;
    const Value& mi = view["matchInfo"];
    if (!mi.is_null()) update_meta(b, mi);

    Orders orders;
    orders.cap = static_cast<int>(view["maxOrdersPerStep"].integer(128));
    if (orders.cap < 1) orders.cap = 1;
    if (orders.cap > 128) orders.cap = 128;

    const std::vector<Value>& actions = view["actions"].array();
    const std::vector<Value>& buildings_v = view["buildings"].array();
    const std::vector<Value>& units_v = view["units"].array();
    const std::vector<Value>& enemies_v = view["enemies"].array();
    const std::vector<Value>& prod_v = view["production"].array();
    const Value& eco = view["economy"];

    const int credits = static_cast<int>(eco["credits"].integer(0));
    const int p_out = static_cast<int>(eco["powerOutput"].integer(0));
    const int p_drain = static_cast<int>(eco["powerDrain"].integer(0));

    std::vector<UnitInfo> units;
    units.reserve(units_v.size());
    std::unordered_map<std::string, int> unit_count;
    for (const Value& u : units_v) {
        UnitInfo ui;
        ui.id = std::string(u["id"].string());
        ui.type = std::string(u["type"].string());
        ui.category = std::string(u["category"].string());
        ui.x = static_cast<int>(u["x"].integer(0));
        ui.y = static_cast<int>(u["y"].integer(0));
        ui.health = static_cast<int>(u["health"].integer(100));
        for (const Value& c : u["capabilities"].array()) {
            SV cs = c.string();
            if (cs == "attack_move") ui.cap_attack_move = true;
            else if (cs == "attack_march") ui.cap_attack_march = true;
            else if (cs == "move") ui.cap_move = true;
            else if (cs == "march") ui.cap_march = true;
            else if (cs == "scatter") ui.cap_scatter = true;
        }
        units.push_back(ui);
        unit_count[ui.type]++;
    }

    std::unordered_map<std::string, int> bld_count;
    int bsum_x = 0, bsum_y = 0, bn = 0;
    for (const Value& v : buildings_v) {
        std::string t(v["type"].string());
        bld_count[t]++;
        bsum_x += static_cast<int>(v["x"].integer(0));
        bsum_y += static_cast<int>(v["y"].integer(0));
        ++bn;
    }
    if (b.spawn_known) {
        const int da = cheb(b.spawn_ax, b.spawn_ay, b.base_x, b.base_y);
        const int db = cheb(b.spawn_bx, b.spawn_by, b.base_x, b.base_y);
        if (da <= db) { b.guess_x = b.spawn_bx; b.guess_y = b.spawn_by; }
        else { b.guess_x = b.spawn_ax; b.guess_y = b.spawn_ay; }
        b.guess_valid = true;
    }
    if (bn > 0) {
        b.base_x = bsum_x / bn;
        b.base_y = bsum_y / bn;
        b.base_known = true;
    } else if (!units.empty()) {
        for (const auto& u : units)
            if (is_mcv(u.type)) {
                b.base_x = u.x;
                b.base_y = u.y;
                b.base_known = true;
            }
    }

    std::unordered_map<std::string, int> queued;
    std::set<std::string> busy_lanes;
    for (const Value& p : prod_v) {
        std::string t(p["type"].string());
        std::string c(p["category"].string());
        int q = static_cast<int>(p["queued"].integer(0));
        queued[t] += 1 + std::max(0, q);
        busy_lanes.insert(c);
    }
    for (const char* lane : {"building", "defense", "infantry", "vehicle", "aircraft", "naval"}) {
        if (busy_lanes.count(lane)) b.lane_free_step[lane] = -1;
        else if (!b.lane_free_step.count(lane) || b.lane_free_step[lane] < 0) b.lane_free_step[lane] = tick;
    }
    auto lane_ready = [&](const std::string& lane) {
        if (busy_lanes.count(lane)) return false;
        auto it = b.lane_free_step.find(lane);
        if (it == b.lane_free_step.end() || it->second < 0) return false;
        return tick - it->second >= 3;
    };

    std::vector<EnemyInfo> enemies;
    enemies.reserve(enemies_v.size());
    for (const Value& e : enemies_v) {
        EnemyInfo ei;
        ei.id = std::string(e["id"].string());
        ei.type = std::string(e["type"].string());
        ei.category = std::string(e["category"].string());
        ei.x = static_cast<int>(e["x"].integer(0));
        ei.y = static_cast<int>(e["y"].integer(0));
        ei.health = static_cast<int>(e["health"].integer(100));
        enemies.push_back(ei);
        if (ei.category != "building" && (is_harvester(ei.type))) {
            bool dup = false;
            for (auto& p : b.enemy_econ)
                if (cheb(p.first, p.second, ei.x, ei.y) <= 3) { p = {ei.x, ei.y}; dup = true; break; }
            if (!dup) {
                b.enemy_econ.push_back({ei.x, ei.y});
                if (b.enemy_econ.size() > 8) b.enemy_econ.erase(b.enemy_econ.begin());
            }
        }
        if (ei.category == "building") {
            bool dup = false;
            for (auto& p : b.enemy_bld)
                if (cheb(p.first, p.second, ei.x, ei.y) <= 1) {
                    p = {ei.x, ei.y};
                    dup = true;
                    break;
                }
            if (!dup) {
                b.enemy_bld.push_back({ei.x, ei.y});
                if (b.enemy_bld.size() > 48) b.enemy_bld.erase(b.enemy_bld.begin());
            }
        }
    }
    if (!enemies.empty()) {
        b.last_enemy_step = tick;
        for (const auto& e : enemies) {
            if (e.category == "building") continue;
            b.enemy_seen.push_back({e.x, e.y});
        }
        if (b.enemy_seen.size() > 24) b.enemy_seen.erase(b.enemy_seen.begin(), b.enemy_seen.end() - 24);
    }

    std::vector<std::pair<int, int>> derricks;
    for (const Value& n : view["neutralBuildings"].array()) {
        SV t = n["type"].string();
        if (t == "CAOILD" || t == "CAOILB" || t.find("OIL") != SV::npos)
            derricks.push_back({static_cast<int>(n["x"].integer(0)), static_cast<int>(n["y"].integer(0))});
    }
    for (const auto& d : b.derrick_table) {
        bool owned = false;
        for (const Value& v : buildings_v)
            if (cheb(static_cast<int>(v["x"].integer(0)), static_cast<int>(v["y"].integer(0)), d.first, d.second) <= 2)
                owned = true;
        if (owned) continue;
        bool known = false;
        for (const auto& e : derricks)
            if (cheb(e.first, e.second, d.first, d.second) <= 2) known = true;
        if (!known) derricks.push_back(d);
    }

    for (const Value& t : view["terrain"].array()) {
        if (t["kind"].integer(-1) != 5) continue;
        int x = static_cast<int>(t["x"].integer(0)), y = static_cast<int>(t["y"].integer(0));
        bool dup = false;
        for (auto& p : b.ore)
            if (p.first == x && p.second == y) { dup = true; break; }
        if (!dup && b.ore.size() < 4000) b.ore.push_back({x, y});
    }

    std::vector<UnitMem> old_mem;
    old_mem.swap(b.mem);
    std::vector<char> used(old_mem.size(), 0);
    for (auto& u : units) {
        int best = -1, best_d = 5;
        for (std::size_t i = 0; i < old_mem.size(); ++i) {
            if (used[i] || old_mem[i].type != u.type) continue;
            int d = cheb(old_mem[i].x, old_mem[i].y, u.x, u.y);
            if (d < best_d) { best_d = d; best = static_cast<int>(i); }
        }
        UnitMem m;
        if (best >= 0) {
            used[static_cast<std::size_t>(best)] = 1;
            m = old_mem[static_cast<std::size_t>(best)];
            m.idle = (m.x == u.x && m.y == u.y) ? m.idle + 1 : 0;
        } else {
            m.type = u.type;
            m.idle = 0;
            m.home = false;
            m.has_target = false;
        }
        m.x = u.x;
        m.y = u.y;
        m.ordered = false;
        b.mem.push_back(m);
        u.mem = static_cast<int>(b.mem.size()) - 1;
    }

    std::vector<PlaceCand> places;
    std::vector<std::pair<std::string, std::string>> deploys;
    std::map<std::string, std::vector<std::pair<std::string, std::string>>> produce;
    std::unordered_map<std::string, std::vector<UnitAct>> unit_acts;
    for (const Value& a : actions) {
        SV kind = a["kind"].string();
        if (kind == "place") {
            PlaceCand pc;
            pc.id = std::string(a["id"].string());
            pc.type = std::string(a["type"].string());
            pc.category = std::string(a["category"].string());
            pc.x = static_cast<int>(a["x"].integer(0));
            pc.y = static_cast<int>(a["y"].integer(0));
            places.push_back(pc);
        } else if (kind == "produce") {
            std::string cat(a["category"].string());
            produce[cat].push_back({std::string(a["type"].string()), std::string(a["id"].string())});
        } else if (kind == "deploy") {
            SV dt = a["type"].string();
            if (is_mcv(dt) || dt == "CMIN" || dt == "HARV" || dt == "SMIN")
                deploys.push_back({std::string(a["unit"].string()), std::string(a["id"].string())});
        } else {
            SV u = a["unit"].string();
            if (u.empty()) continue;
            UnitAct ua;
            ua.id = std::string(a["id"].string());
            ua.kind = std::string(kind);
            if (a["x"].kind() == Value::Kind::Int) ua.x = static_cast<int>(a["x"].integer(0));
            if (a["y"].kind() == Value::Kind::Int) ua.y = static_cast<int>(a["y"].integer(0));
            ua.target = std::string(a["target"].string());
            unit_acts[std::string(u)].push_back(ua);
        }
    }
    for (auto& kv : unit_acts) {
        for (auto& ua : kv.second) {
            if (ua.target.empty()) continue;
            for (const auto& e : enemies)
                if (e.id == ua.target) {
                    ua.target_type = e.type;
                    ua.target_cat = e.category;
                    ua.target_health = e.health;
                    ua.target_x = e.x;
                    ua.target_y = e.y;
                    break;
                }
        }
    }

    for (const auto& d : deploys) {
        if (orders.actors.count(d.first)) continue;
        bool mcv = false;
        for (const auto& u : units)
            if (u.id == d.first && is_mcv(u.type)) mcv = true;
        if (mcv) orders.actor(d.first, d.second);
    }

    auto count_of = [&](const std::string& code) {
        int n = 0;
        auto it = unit_count.find(code);
        if (it != unit_count.end()) n += it->second;
        auto jt = bld_count.find(code);
        if (jt != bld_count.end()) n += jt->second;
        auto kt = queued.find(code);
        if (kt != queued.end()) n += kt->second;
        return n;
    };
    auto price_of = [&](const std::string& code) {
        auto it = b.types.find(code);
        if (it != b.types.end() && it->second.price > 0) return it->second.price;
        const auto& t = value_table();
        auto jt = t.find(code);
        if (jt != t.end()) return jt->second;
        return 1000;
    };

    {
        std::set<std::string> offered_bld, offered_def;
        for (const auto& c : produce["building"]) offered_bld.insert(c.first);
        for (const auto& c : produce["defense"]) offered_def.insert(c.first);
        bool power_queued = false;
        for (const auto& kv : queued)
            if (is_power(kv.first)) power_queued = true;
        std::string want, want_lane;
        if (!power_queued && p_drain + 80 > p_out) {
            for (const auto& code : offered_bld)
                if (is_power(code) && price_of(code) <= credits) { want = code; want_lane = "building"; break; }
        }
        if (want.empty()) {
            const auto& plan = build_plan(b.mode);
            const int core = plan_core(b.mode);
            for (std::size_t gi = 0; gi < plan.size(); ++gi) {
                const Goal& g = plan[gi];
                if (static_cast<int>(gi) >= core && credits < (b.mode == M_MW ? 6000 : 3500)) break;
                if (count_of(g.code) >= g.count) continue;
                if (b.unavailable.count(g.code)) continue;
                const bool in_b = offered_bld.count(g.code) > 0;
                const bool in_d = offered_def.count(g.code) > 0;
                if (!in_b && !in_d) {
                    int w = ++b.goal_wait[g.code];
                    if (w > 200) b.unavailable.insert(g.code);
                    else break;
                    continue;
                }
                if (price_of(g.code) > credits) break;
                want = g.code;
                want_lane = in_b ? "building" : "defense";
                break;
            }
        }
        if (!want.empty() && lane_ready(want_lane)) {
            auto last = b.lane_last_step.find(want_lane);
            if (last == b.lane_last_step.end() || tick - last->second >= 2) {
                for (const auto& c : produce[want_lane])
                    if (c.first == want) {
                        if (orders.lane(want_lane, c.second)) b.lane_last_step[want_lane] = tick;
                        break;
                    }
            }
        }
    }

    for (const std::string& lane : {"building", "defense"}) {
        const PlaceCand* best = nullptr;
        long long best_score = 0;
        for (const PlaceCand& pc : places) {
            if (pc.category != lane) continue;
            long long score = 0;
            if (is_refinery(pc.type)) {
                int best_ore = 1000;
                for (const auto& o : b.ore) best_ore = std::min(best_ore, cheb(o.first, o.second, pc.x, pc.y));
                score = -best_ore * 10 - cheb(pc.x, pc.y, b.base_x, b.base_y);
            } else if (is_defense(pc.type)) {
                int ax = b.base_x, ay = b.base_y;
                int rx = b.base_x, ry = b.base_y;
                bool have_ref = false;
                for (const Value& v : buildings_v)
                    if (is_refinery(v["type"].string())) {
                        rx = static_cast<int>(v["x"].integer(0));
                        ry = static_cast<int>(v["y"].integer(0));
                        have_ref = true;
                    }
                if (have_ref) { ax = (ax + rx) / 2; ay = (ay + ry) / 2; }
                if (!b.enemy_bld.empty()) {
                    ax = b.enemy_bld.back().first;
                    ay = b.enemy_bld.back().second;
                } else if (!b.enemy_seen.empty()) {
                    ax = b.enemy_seen.back().first;
                    ay = b.enemy_seen.back().second;
                }
                int dx = ax - b.base_x, dy = ay - b.base_y;
                int d = std::max(1, std::max(std::abs(dx), std::abs(dy)));
                int tx = b.base_x + dx * 5 / d, ty = b.base_y + dy * 5 / d;
                score = -cheb(pc.x, pc.y, tx, ty) * 10;
            } else {
                score = -cheb(pc.x, pc.y, b.base_x, b.base_y);
                for (const auto& u : units)
                    if (cheb(u.x, u.y, pc.x, pc.y) <= 2) score -= 40;
                for (const Value& v : buildings_v) {
                    SV bt = v["type"].string();
                    if (bt != "GAWEAP" && bt != "NAWEAP" && bt != "GAPILE" && bt != "NAHAND" &&
                        bt != "GACNST" && bt != "NACNST" && bt != "GAYARD" && bt != "NAYARD")
                        continue;
                    if (cheb(static_cast<int>(v["x"].integer(0)), static_cast<int>(v["y"].integer(0)),
                             pc.x, pc.y) <= 5)
                        score -= 60;
                }
            }
            if (!best || score > best_score) { best = &pc; best_score = score; }
        }
        if (best && orders.lane(lane, best->id)) b.lane_last_step[std::string("place_") + lane] = tick;
    }

    int harvesters = 0, engineers = 0, army_value = 0, army_count = 0;
    int army_x = 0, army_y = 0;
    for (const auto& u : units) {
        if (is_harvester(u.type)) ++harvesters;
        else if (is_engineer(u.type)) ++engineers;
        else if (!is_mcv(u.type)) {
            ++army_count;
            army_value += type_value(b, u.type) * (50 + u.health) / 150;
            army_x += u.x;
            army_y += u.y;
        }
    }
    if (army_count > 0) { army_x /= army_count; army_y /= army_count; }
    else { army_x = b.base_x; army_y = b.base_y; }

    int refineries = bld_count["GAREFN"] + bld_count["NAREFN"] + bld_count["YAREFN"];

    for (const std::string& lane : {"vehicle", "infantry", "aircraft", "naval"}) {
        const auto it = produce.find(lane);
        if (it == produce.end() || it->second.empty()) continue;
        if (!lane_ready(lane)) continue;
        auto last = b.lane_last_step.find(lane);
        if (last != b.lane_last_step.end() && tick - last->second < 2) continue;
        std::string want;
        if (lane == "infantry" && b.mode == M_NAVAL && bld_count["GAYARD"] == 0) continue;
        if (lane == "aircraft" && b.mode == M_MW && army_value < 4500) continue;
        if (lane == "vehicle" && b.mode != M_MW && refineries > 0) {
            int target = std::min(2 * refineries + 1, 5);
            if (harvesters + queued["CMIN"] < target && credits >= price_of("CMIN")) {
                for (const auto& c : it->second)
                    if (c.first == "CMIN" && price_of("CMIN") <= credits) { want = "CMIN"; break; }
            }
        }
        if (want.empty() && lane == "infantry" &&
            (!derricks.empty() || (engineers + queued["ENGINEER"] < 1 && tick < 16 * 60 * 4))) {
            const int eng_cap = derricks.empty() ? 1 : 2;
            if (engineers + queued["ENGINEER"] < eng_cap) {
                for (const auto& c : it->second)
                    if (is_engineer(c.first) && price_of(c.first) <= credits) { want = c.first; break; }
            }
        }
        if (want.empty()) {
            const auto& plan = unit_plan(b.mode, lane);
            int best_def = 0;
            for (const Goal& g : plan) {
                bool offered = false;
                for (const auto& c : it->second)
                    if (c.first == g.code) { offered = true; break; }
                if (!offered) continue;
                if (price_of(g.code) > credits) continue;
                int def = g.count - count_of(g.code);
                if (def > best_def) { best_def = def; want = g.code; }
            }
            if (want.empty() && credits >= 3500) {
                for (const Goal& g : plan) {
                    bool offered = false;
                    for (const auto& c : it->second)
                        if (c.first == g.code) { offered = true; break; }
                    if (!offered) continue;
                    if (price_of(g.code) > credits) continue;
                    want = g.code;
                    break;
                }
            }
        }
        if (want.empty()) continue;
        if (credits < price_of(want)) continue;
        for (const auto& c : it->second)
            if (c.first == want) {
                if (orders.lane(lane, c.second)) b.lane_last_step[lane] = tick;
                break;
            }
    }

    if (tick - b.last_explore_step >= 16) {
        update_explored(b, view);
        for (int v : b.visited) b.block_seen[static_cast<std::size_t>(v)] = 1;
        b.last_explore_step = tick;
        b.frontier = pick_frontier(b, army_x, army_y);
        b.frontier_valid = true;
    }

    int obj_x = b.base_x, obj_y = b.base_y;
    bool have_obj = false;
    int threat_x = 0, threat_y = 0;
    bool defend = false;
    auto near_own = [&](int x, int y, int r) {
        if (cheb(x, y, b.base_x, b.base_y) <= r) return true;
        for (const Value& v : buildings_v)
            if (cheb(x, y, static_cast<int>(v["x"].integer(0)), static_cast<int>(v["y"].integer(0))) <= r)
                return true;
        return false;
    };
    if (b.base_known) {
        int best_d = 100000;
        for (const auto& e : enemies) {
            if (e.category == "building") continue;
            if (!near_own(e.x, e.y, 18)) continue;
            int d = cheb(e.x, e.y, b.base_x, b.base_y);
            if (is_engineer(e.type)) d -= 100;
            if (d < best_d) { best_d = d; defend = true; threat_x = e.x; threat_y = e.y; }
        }
    }
    if (defend) {
        obj_x = threat_x;
        obj_y = threat_y;
        have_obj = true;
    } else if (!b.enemy_econ.empty()) {
        obj_x = b.enemy_econ.back().first;
        obj_y = b.enemy_econ.back().second;
        have_obj = true;
    } else if (!b.enemy_bld.empty()) {
        int n = 0, sx = 0, sy = 0;
        std::size_t start = b.enemy_bld.size() > 8 ? b.enemy_bld.size() - 8 : 0;
        for (std::size_t i = start; i < b.enemy_bld.size(); ++i) {
            sx += b.enemy_bld[i].first;
            sy += b.enemy_bld[i].second;
            ++n;
        }
        obj_x = sx / std::max(1, n);
        obj_y = sy / std::max(1, n);
        have_obj = true;
    } else if (!b.enemy_seen.empty() && tick - b.last_enemy_step < 1200) {
        obj_x = b.enemy_seen.back().first;
        obj_y = b.enemy_seen.back().second;
        have_obj = true;
    } else if (b.guess_valid) {
        obj_x = b.guess_x;
        obj_y = b.guess_y;
        have_obj = true;
    } else if (b.frontier_valid) {
        obj_x = b.frontier.first;
        obj_y = b.frontier.second;
        have_obj = true;
        if (army_count > 0 && cheb(army_x, army_y, obj_x, obj_y) <= 12)
            b.visited.insert(std::min(b.bh - 1, std::max(0, obj_y / 32)) * b.bw +
                             std::min(b.bw - 1, std::max(0, obj_x / 32)));
    }

    int threshold = 4200;
    switch (b.mode) {
        case M_MW: threshold = 3200; break;
        case M_NAVAL: threshold = 3000; break;
        case M_MEAT: threshold = 3600; break;
        default: threshold = 4200; break;
    }
    if (b.wave) threshold = threshold * 2 / 3;
    bool attack = army_value >= threshold || (tick > 16 * 60 * 8 && army_value >= 1200);
    if (!b.enemy_bld.empty() || tick - b.last_enemy_step < 2400 || tick > 16 * 60 * 6) {
        if (attack) b.wave = true;
    } else {
        attack = false;
    }
    int rally_x = b.base_x, rally_y = b.base_y;
    if (have_obj) {
        int dx = obj_x - b.base_x, dy = obj_y - b.base_y;
        int d = std::max(1, std::max(std::abs(dx), std::abs(dy)));
        rally_x = b.base_x + dx * 8 / d;
        rally_y = b.base_y + dy * 8 / d;
    }
    bool obj_valid = false;
    if (have_obj && obj_x >= 0 && obj_y >= 0 && obj_x <= 300 && obj_y <= 300) obj_valid = true;
    int goal_x = (attack && have_obj) ? obj_x : rally_x;
    int goal_y = (attack && have_obj) ? obj_y : rally_y;
    goal_x = std::min(511, std::max(0, goal_x));
    goal_y = std::min(511, std::max(0, goal_y));
    b.home_ids.clear();
    {
        int home_keep = 0;
        if (attack && !defend) home_keep = std::max(4, army_count / 2);
        std::vector<int> combat;
        int home_count = 0;
        for (const auto& u : units) {
            if (is_harvester(u.type) || is_engineer(u.type) || is_mcv(u.type)) continue;
            if (u.mem < 0) continue;
            combat.push_back(u.mem);
            if (b.mem[static_cast<std::size_t>(u.mem)].home) ++home_count;
        }
        if (home_count < home_keep) {
            std::vector<std::pair<int, int>> cand;
            for (int mi : combat) {
                UnitMem& m = b.mem[static_cast<std::size_t>(mi)];
                if (m.home) continue;
                cand.push_back({cheb(m.x, m.y, b.base_x, b.base_y), mi});
            }
            std::sort(cand.begin(), cand.end());
            for (std::size_t i = 0; i < cand.size() && home_count < home_keep; ++i) {
                b.mem[static_cast<std::size_t>(cand[i].second)].home = true;
                ++home_count;
            }
        } else if (home_count > home_keep) {
            std::vector<std::pair<int, int>> cand;
            for (int mi : combat) {
                UnitMem& m = b.mem[static_cast<std::size_t>(mi)];
                if (!m.home) continue;
                cand.push_back({cheb(m.x, m.y, b.base_x, b.base_y), mi});
            }
            std::sort(cand.begin(), cand.end());
            for (std::size_t i = cand.size(); i > 0 && home_count > home_keep; --i) {
                b.mem[static_cast<std::size_t>(cand[i - 1].second)].home = false;
                --home_count;
            }
        }
        for (const auto& u : units) {
            if (u.mem < 0) continue;
            if (b.mem[static_cast<std::size_t>(u.mem)].home) b.home_ids.insert(u.id);
        }
    }

    int enemy_units_visible = 0;
    for (const auto& e : enemies)
        if (e.category != "building") ++enemy_units_visible;

    for (const auto& u : units) {
        if (orders.actors.count(u.id)) continue;
        auto it = unit_acts.find(u.id);
        if (it == unit_acts.end()) continue;
        UnitMem& m = b.mem[static_cast<std::size_t>(u.mem)];
        const auto& acts = it->second;

        if (is_mcv(u.type)) {
            continue;
        }

        if (is_harvester(u.type)) {
            if (m.idle < 4) continue;
            if (tick - m.last_order_step < 45) continue;
            const UnitAct* best = nullptr;
            int best_d = 100000;
            for (const auto& a : acts) {
                if (a.kind != "harvest" || a.x < 0) continue;
                int d = cheb(a.x, a.y, u.x, u.y);
                if (d < best_d) { best_d = d; best = &a; }
            }
            if (best && orders.actor(u.id, best->id)) m.last_order_step = tick;
            continue;
        }

        if (is_engineer(u.type)) {
            const UnitAct* cap = nullptr;
            for (const auto& a : acts)
                if (a.kind == "capture" && !a.target.empty()) { cap = &a; break; }
            if (cap) {
                if (orders.actor(u.id, cap->id)) m.last_order_step = tick;
                continue;
            }
            bool taken = false;
            if (m.has_target) {
                for (const Value& v : buildings_v)
                    if (cheb(static_cast<int>(v["x"].integer(0)), static_cast<int>(v["y"].integer(0)),
                             m.tx, m.ty) <= 2)
                        taken = true;
            }
            if (!m.has_target || taken) {
                int best = 1000000;
                int bx = 0, by = 0;
                bool found = false;
                for (const auto& d : derricks) {
                    bool used = false;
                    for (const auto& bd : b.bad_derricks)
                        if (cheb(bd.first, bd.second, d.first, d.second) <= 2) used = true;
                    for (const auto& other : b.mem)
                        if (other.has_target && cheb(other.tx, other.ty, d.first, d.second) <= 3) used = true;
                    if (used) continue;
                    int dd = cheb(d.first, d.second, u.x, u.y);
                    if (dd < best) { best = dd; bx = d.first; by = d.second; found = true; }
                }
                if (found) {
                    m.tx = bx;
                    m.ty = by;
                    m.has_target = true;
                } else if (!m.has_target) {
                    m.tx = (b.base_x + b.guess_x) / 2;
                    m.ty = (b.base_y + b.guess_y) / 2;
                    m.has_target = true;
                }
            }
            const int dx = m.tx, dy = m.ty;
            if (cheb(u.x, u.y, dx, dy) <= 2 && m.idle > 40) {
                b.bad_derricks.push_back({dx, dy});
                m.has_target = false;
            }
            if (m.idle >= 2 || cheb(m.ox, m.oy, dx, dy) > 3) {
                const UnitAct* mv = nullptr;
                int md = 100000;
                for (const auto& a : acts) {
                    if (a.kind != "move" || a.x < 0) continue;
                    if (a.x == m.cx && a.y == m.cy) continue;
                    int d = cheb(a.x, a.y, dx, dy);
                    if (d < md) { md = d; mv = &a; }
                }
                if (mv && orders.actor(u.id, mv->id)) {
                    m.last_order_step = tick;
                    m.ox = dx;
                    m.oy = dy;
                    m.cx = mv->x;
                    m.cy = mv->y;
                } else if (cheb(u.x, u.y, dx, dy) > 6 && dx >= 0 && dy >= 0 && dx <= 300 && dy <= 300 &&
                           tick - m.last_order_step >= 8) {
                    const std::string r = req(tick, "march", u.id, dx, dy);
                    if (orders.actor(u.id, r)) {
                        m.last_order_step = tick;
                        m.ox = dx;
                        m.oy = dy;
                    }
                }
            }
            continue;
        }

        const UnitAct* best_attack = nullptr;
        long long best_score = -1000000000LL;
        const bool wave_unit = !b.home_ids.count(u.id);
        for (const auto& a : acts) {
            if (a.kind != "attack" || a.target.empty()) continue;
            if (a.target_type.empty()) continue;
            int d = cheb(a.target_x, a.target_y, u.x, u.y);
            const bool eng = is_engineer(a.target_type);
            if (d > 12 && !(eng && d <= 30)) continue;
            long long v = type_value(b, a.target_type);
            long long s = v * (200 - a.target_health) / 100 / (1 + d);
            if (a.target_cat == "building") {
                s = s * (enemy_units_visible > 0 ? 2 : 6) / 10;
                if (is_defense(a.target_type)) s = s * 2;
                if (a.target_type == "GAWEAP" || a.target_type == "NAWEAP" || a.target_type == "YAWEAP" ||
                    a.target_type == "GAREFN" || a.target_type == "NAREFN" || a.target_type == "GAPILE" ||
                    a.target_type == "NAHAND" || a.target_type == "GAAIRC" || a.target_type == "NARADR")
                    s = s * 3;
            } else if (eng) {
                s = s * 4 + (near_own(a.target_x, a.target_y, 22) ? 200000 : 0);
            } else if (is_harvester(a.target_type) || is_mcv(a.target_type)) {
                s = s * 3 + (wave_unit ? 3000 : 0);
            }
            if (b.base_known && near_own(a.target_x, a.target_y, 20)) s += 400;
            if (s > best_score) { best_score = s; best_attack = &a; }
        }
        if (best_attack) {
            if (orders.actor(u.id, best_attack->id)) {
                m.last_order_step = tick;
                m.ordered = true;
            }
            continue;
        }

        if (m.idle >= 20 && tick - m.last_order_step >= 40 && u.cap_scatter) {
            const std::string r = "r:" + std::to_string(tick) + ":scatter:" + u.id;
            if (orders.actor(u.id, r)) {
                m.last_order_step = tick;
                continue;
            }
        }
        int ux = goal_x, uy = goal_y;
        if (b.home_ids.count(u.id)) { ux = rally_x; uy = rally_y; }
        ux += ((u.mem * 7) % 9) - 4;
        uy += ((u.mem * 13) % 9) - 4;
        ux = std::min(400, std::max(0, ux));
        uy = std::min(400, std::max(0, uy));
        if (cheb(u.x, u.y, ux, uy) <= 4) continue;
        if (m.idle < 2 && tick - m.last_order_step < 8) continue;

        const int dgoal = cheb(u.x, u.y, ux, uy);
        if (dgoal <= 4) continue;
        if (dgoal > 7 && obj_valid && ux >= 0 && uy >= 0 && ux <= 300 && uy <= 300) {
            const char* kind = nullptr;
            if (u.cap_attack_march) kind = "attack_march";
            else if (u.cap_attack_move) kind = "attack_move";
            else if (u.cap_march) kind = "march";
            else if (u.cap_move) kind = "move";
            if (kind && tick - m.last_order_step >= 8) {
                const std::string r = req(tick, kind, u.id, ux, uy);
                if (orders.actor(u.id, r)) {
                    m.last_order_step = tick;
                    m.ox = ux;
                    m.oy = uy;
                    m.ordered = true;
                    continue;
                }
            }
        }
        const UnitAct* mv = nullptr;
        int md = dgoal;
        const bool stuck = m.idle >= 6;
        for (const auto& a : acts) {
            if (a.kind != "attack_move" && a.kind != "move") continue;
            if (a.x < 0 || a.y < 0) continue;
            if (a.x == u.x && a.y == u.y) continue;
            int d = cheb(a.x, a.y, ux, uy);
            if (a.kind == "move") d += 1;
            if (stuck) d = std::max(0, d - dgoal) * 2 + std::abs(cheb(a.x, a.y, u.x, u.y) - 4);
            if (d < md) { md = d; mv = &a; }
        }
        if (mv && orders.actor(u.id, mv->id)) {
            m.last_order_step = tick;
            m.ox = ux;
            m.oy = uy;
            m.ordered = true;
        }
    }

    if (b.mode != M_MW && refineries == 0 && queued["GAREFN"] == 0 && credits < 1500 && bn > 1) {
        const Value* victim = nullptr;
        int victim_price = 0;
        for (const Value& v : buildings_v) {
            SV t = v["type"].string();
            if (t != "GAWEAP" && t != "GAAIRC" && t != "GATECH" && t != "GADEPT" && t != "GAROBO" &&
                t != "GAOREP" && t != "NASAM")
                continue;
            int pr = type_value(b, std::string(t));
            if (pr > victim_price) { victim_price = pr; victim = &v; }
        }
        if (victim) {
            std::string id((*victim)["id"].string());
            auto it = unit_acts.find(id);
            if (it != unit_acts.end())
                for (const auto& a : it->second)
                    if (a.kind == "sell") { orders.actor(id, a.id); break; }
        }
    }

    if (tick - b.last_rally_step >= 200) {
        bool sent = false;
        for (const Value& v : buildings_v) {
            bool can = false;
            for (const Value& c : v["capabilities"].array())
                if (c.string() == "set_rally") can = true;
            if (!can) continue;
            std::string id(v["id"].string());
            if (orders.actors.count(id)) continue;
            const std::string r = req(tick, "set_rally", id, rally_x, rally_y);
            if (orders.actor(id, r)) { sent = true; break; }
        }
        if (sent) b.last_rally_step = tick;
    }

    for (const Value& v : buildings_v) {
        if (static_cast<int>(v["health"].integer(100)) >= 70) continue;
        if (credits < 400) continue;
        std::string id(v["id"].string());
        if (orders.actors.count(id)) continue;
        auto it = unit_acts.find(id);
        if (it == unit_acts.end()) continue;
        for (const auto& a : it->second)
            if (a.kind == "repair") { orders.actor(id, a.id); break; }
    }

    return orders.out;
}

std::vector<std::string> decide(const Value& view) {
    try {
        return decide_impl(view);
    } catch (...) {
        return {};
    }
}

}  // namespace

int main() {
    ra_arena::Options opt;
    opt.name = "korea-eagle";
    opt.version = "1.0.0";
    opt.match_info = true;
    return ra_arena::run(decide, opt);
}
