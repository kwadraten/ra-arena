// kstorm main: protocol loop, world snapshot, persistent memory.
#include "bot.hpp"

#include <cstring>

namespace kst {

namespace {

struct WpTable {
    const char* map;
    std::vector<std::pair<int, int>> pts;
    int pairA, pairB;
};

const std::vector<WpTable>& tables() {
    static const std::vector<WpTable> t = {
        {"XMP32S8", {{39, 82}, {88, 34}, {151, 119}, {87, 157}, {50, 121}, {119, 152}, {146, 76}, {120, 83}}, 0, 1},
        {"TOUROFEGYPT", {{22, 72}, {41, 91}, {62, 111}, {72, 22}, {91, 41}, {111, 61}}, 0, 1},
        {"XTSUNAMI", {{56, 99}, {100, 58}, {134, 98}, {106, 141}}, 0, 1},
        {"XMP10S4", {{125, 81}, {84, 40}, {44, 87}, {80, 124}}, 0, 1},
    };
    return t;
}

bool map_matches(const std::string& name, const char* key) {
    auto lower = [](std::string s) {
        for (char& c : s) if (c >= 'A' && c <= 'Z') c = static_cast<char>(c - 'A' + 'a');
        return s;
    };
    return lower(name).find(lower(key)) != std::string::npos;
}

void parse_obj(const ra_arena::Value& v, Obj& o) {
    o.id.assign(v["id"].string());
    o.type.assign(v["type"].string());
    o.category.assign(v["category"].string());
    o.mode.assign(v["mode"].string());
    o.x = static_cast<int>(v["x"].integer());
    o.y = static_cast<int>(v["y"].integer());
    o.hp = static_cast<int>(v["health"].integer(100));
    if (v["cargo"].is_number()) { o.cargo = static_cast<int>(v["cargo"].integer()); o.has_cargo = true; }
    o.capacity = static_cast<int>(v["capacity"].integer(0));
    o.occupants = static_cast<int>(v["occupants"].integer(0));
    const auto& caps = v["capabilities"].array();
    o.caps.clear();
    o.caps.reserve(caps.size());
    for (const auto& c : caps) o.caps.emplace_back(c.string());
}

void update_map(State& s, const ra_arena::Value& view) {
    MapMem& m = s.map;
    for (const auto& row : view["exploredTerrain"].array()) {
        const int y = static_cast<int>(row["y"].integer(-1));
        int x = static_cast<int>(row["x"].integer(-1));
        if (y < 0 || y >= kMapSide || x < 0) continue;
        const std::string_view cells = row["cells"].string();
        for (std::size_t i = 0; i < cells.size() && x + static_cast<int>(i) < kMapSide; ++i) {
            const char ch = cells[i];
            int kind = -1;
            bool vis = false;
            if (ch >= '0' && ch <= '9') kind = ch - '0';
            else if (ch >= 'a' && ch <= 'b') kind = ch - 'a' + 10;
            else if (ch >= 'g' && ch <= 'r') { kind = ch - 'g'; vis = true; }
            if (kind < 0) continue;
            const int cx = x + static_cast<int>(i);
            const int id = m.idx(cx, y);
            m.kind[id] = static_cast<uint8_t>(kind);
            uint8_t f = m.flags[id] & (2 | 1 | 16);  // keep obstacle + remembered ore/gems bits
            if (kind == 2) f |= 4;
            if (kind == 5) f |= 1;
            if (vis) f |= 8;
            m.flags[id] = f;
        }
    }
    for (const auto& t : view["terrain"].array()) {
        const int x = static_cast<int>(t["x"].integer(-1));
        const int y = static_cast<int>(t["y"].integer(-1));
        if (!m.in(x, y)) continue;
        const int kind = static_cast<int>(t["kind"].integer(-1));
        const int id = m.idx(x, y);
        if (kind >= 0 && kind <= 11) {
            m.kind[id] = static_cast<uint8_t>(kind);
            if (kind == 2) m.flags[id] |= 4;
            m.flags[id] &= ~(1 | 16);
            if (kind == 5) m.flags[id] |= 1;
        } else {
            m.flags[id] &= ~(1 | 16);
        }
        m.flags[id] |= 8;
        const std::string_view obj = t["object"].string();
        const std::string_view ov = t["overlay"].string();
        if (!obj.empty()) {
            // Trees / ore spikes / rocks are obstacles.
            if (obj.rfind("TREE", 0) == 0 || obj.rfind("TIBTRE", 0) == 0 || obj.find("ROCK") != std::string_view::npos ||
                obj.find("BOX") != std::string_view::npos)
                m.flags[id] |= 2;
        }
        if (!ov.empty()) {
            if (ov.find("WALL") != std::string_view::npos || ov.find("ROCK") != std::string_view::npos)
                m.flags[id] |= 2;
        }
        if (t["gems"].boolean()) m.flags[id] |= 16;
        if (kind == 5) m.flags[id] |= 1;
    }
}

void update_enemy_memory(State& s, const World& w) {
    for (const Obj& e : w.enemies) {
        bool found = false;
        for (EnemyMem& m : s.enemiesSeen) {
            if (m.type == e.type && dist(m.x, m.y, e.x, e.y) <= 6) {
                m.x = e.x; m.y = e.y; m.tick = w.tick; m.hp = e.hp; m.category = e.category; found = true; break;
            }
        }
        if (!found) s.enemiesSeen.push_back({e.type, e.category, e.x, e.y, w.tick, e.hp});
        if (s.firstEnemySeenTick < 0) s.firstEnemySeenTick = w.tick;
    }
    // No fog of war: once seen, cells stay visible, so stale means gone.
    s.enemiesSeen.erase(std::remove_if(s.enemiesSeen.begin(), s.enemiesSeen.end(),
                                      [&](const EnemyMem& m) { return w.tick - m.tick > 3; }),
                         s.enemiesSeen.end());
    // Enemy base: prefer construction yard; otherwise nearest enemy building to our base.
    bool haveConyard = false;
    for (const EnemyMem& m : s.enemiesSeen)
        if (m.category == "building" && is_conyard(m.type)) haveConyard = true;
    int bx = -1, by = -1, bd = 1 << 30;
    for (const EnemyMem& m : s.enemiesSeen) {
        if (m.category != "building") continue;
        if (haveConyard && !is_conyard(m.type)) continue;
        int d = dist2(m.x, m.y, s.baseX, s.baseY);
        if (d < bd) { bd = d; bx = m.x; by = m.y; }
    }
    if (bx >= 0) { s.enemyBaseKnown = true; s.enemyBaseX = bx; s.enemyBaseY = by; s.enemyBaseTick = w.tick; }
    // Neutral buildings memory (oil derricks). tick = last tick seen as neutral.
    for (const Obj& n : w.neutral) {
        bool found = false;
        for (EnemyMem& m : s.neutralMem)
            if (m.type == n.type && dist2(m.x, m.y, n.x, n.y) <= 4) { m.tick = w.tick; found = true; break; }
        if (!found) s.neutralMem.push_back({n.type, "neutral", n.x, n.y, w.tick, n.hp});
    }
}

void match_units(State& s, World& w) {
    for (UnitMem& m : s.umem) m.matched = false;
    auto match_list = [&](std::vector<Obj>& list) {
        for (Obj& o : list) {
            o.mem_id = -1;
            int best = -1, bestd = 1 << 30;
            for (std::size_t i = 0; i < s.umem.size(); ++i) {
                UnitMem& m = s.umem[i];
                if (m.matched || m.type != o.type) continue;
                if (o.is_building() && (m.x != o.x || m.y != o.y)) continue;
                int d = dist2(m.x, m.y, o.x, o.y);
                if (o.is_building()) d = (d == 0) ? 0 : d;
                if (d < bestd) { bestd = d; best = static_cast<int>(i); }
            }
            const int limit = o.is_building() ? 0 : 144;  // 12 cells
            if (best >= 0 && bestd <= limit) {
                UnitMem& m = s.umem[best];
                m.matched = true;
                if (m.x == o.x && m.y == o.y) m.still_ticks++; else m.still_ticks = 0;
                m.x = o.x; m.y = o.y; m.tick = w.tick; m.hp = o.hp; m.cargo = o.cargo;
                o.mem_id = best;
            } else {
                UnitMem m;
                m.id = static_cast<int>(s.umem.size());
                m.type = o.type; m.x = o.x; m.y = o.y; m.tick = w.tick; m.hp = o.hp; m.cargo = o.cargo;
                m.matched = true;
                s.umem.push_back(m);
                o.mem_id = static_cast<int>(s.umem.size()) - 1;
            }
        }
    };
    match_list(w.units);
    match_list(w.buildings);
    // Forget units not seen for a long time (dead), except keep buildings' memory briefly.
    std::vector<UnitMem> keep;
    keep.reserve(s.umem.size());
    std::vector<int> remap(s.umem.size(), -1);
    for (std::size_t i = 0; i < s.umem.size(); ++i) {
        UnitMem& m = s.umem[i];
        if (m.matched || w.tick - m.tick <= 2) { remap[i] = static_cast<int>(keep.size()); keep.push_back(std::move(m)); }
    }
    s.umem.swap(keep);
    auto remap_list = [&](std::vector<Obj>& list) {
        for (Obj& o : list) if (o.mem_id >= 0) o.mem_id = remap[o.mem_id];
    };
    remap_list(w.units);
    remap_list(w.buildings);
}

}  // namespace

const std::vector<std::pair<int, int>>& map_waypoints(const std::string& mapName) {
    static const std::vector<std::pair<int, int>> empty;
    for (const WpTable& t : tables())
        if (map_matches(mapName, t.map)) return t.pts;
    return empty;
}
int paired_waypoint(const std::string& mapName, int wp) {
    for (const WpTable& t : tables())
        if (map_matches(mapName, t.map)) return wp == t.pairA ? t.pairB : (wp == t.pairB ? t.pairA : -1);
    return -1;
}

UnitMem& mem_of(State& s, const Obj& o) { return s.umem[o.mem_id]; }

void build_world(const ra_arena::Value& view, World& w, State& s) {
    w.view = &view;
    w.tick = static_cast<int>(view["tick"].integer());
    w.frame = static_cast<int>(view["frame"].integer());
    w.maxOrders = static_cast<int>(view["maxOrdersPerStep"].integer(128));
    if (w.maxOrders < 1) w.maxOrders = 1;
    w.credits = static_cast<int>(view["economy"]["credits"].integer());
    w.powerOut = static_cast<int>(view["economy"]["powerOutput"].integer());
    w.powerDrain = static_cast<int>(view["economy"]["powerDrain"].integer());
    for (const auto& u : view["units"].array()) { Obj o; parse_obj(u, o); w.units.push_back(std::move(o)); }
    for (const auto& u : view["buildings"].array()) { Obj o; parse_obj(u, o); o.category = "building"; w.buildings.push_back(std::move(o)); }
    for (const auto& u : view["enemies"].array()) { Obj o; parse_obj(u, o); w.enemies.push_back(std::move(o)); }
    for (const auto& u : view["neutralBuildings"].array()) { Obj o; parse_obj(u, o); w.neutral.push_back(std::move(o)); }
    for (const auto& a : view["actions"].array()) {
        Action act;
        act.id.assign(a["id"].string());
        act.kind.assign(a["kind"].string());
        act.unit.assign(a["unit"].string());
        act.type.assign(a["type"].string());
        act.category.assign(a["category"].string());
        act.target.assign(a["target"].string());
        act.x = a["x"].is_number() ? static_cast<int>(a["x"].integer()) : -1;
        act.y = a["y"].is_number() ? static_cast<int>(a["y"].integer()) : -1;
        w.actions.push_back(std::move(act));
    }
    for (const auto& p : view["production"].array()) {
        Prod pr;
        pr.category.assign(p["category"].string());
        pr.type.assign(p["type"].string());
        pr.state.assign(p["state"].string());
        pr.progress = static_cast<int>(p["progress"].integer());
        pr.queued = static_cast<int>(p["queued"].integer());
        w.production.push_back(std::move(pr));
    }
    for (const auto& p : view["players"].array()) {
        Player pl;
        pl.name.assign(p["name"].string());
        pl.country.assign(p["country"].string());
        pl.own = p["own"].boolean();
        pl.defeated = p["defeated"].boolean();
        w.players.push_back(std::move(pl));
        if (!pl.own && !pl.defeated && s.enemyCountry.empty()) s.enemyCountry = pl.country;
    }
    w.rally.clear();
    for (const auto& r : view["rally"].array()) w.rally.push_back(static_cast<int>(r.integer()));

    // Match info (mode / map): use the cache when populated, else read the view directly.
    if (s.mapName.empty() || s.mode.empty()) {
        const auto& mi = view["matchInfo"];
        if (!mi.is_null()) {
            std::string mn(mi["map"]["name"].string());
            if (!mn.empty() && s.mapName.empty()) {
                s.mapName = mn;
                s.mapW = static_cast<int>(mi["map"]["width"].integer());
                s.mapH = static_cast<int>(mi["map"]["height"].integer());
            }
            std::string md(mi["mode"]["id"].string());
            if (!md.empty() && s.mode.empty()) s.mode = md;
        }
    }
    if (!s.waypoints.size()) {
        s.waypoints = map_waypoints(s.mapName);
    }
    update_map(s, view);
    s.map.clear_buildings();
    auto mark = [&](const Obj& b) {
        int fw, fh;
        if (!foundation(b.type, fw, fh)) { fw = 2; fh = 2; }
        s.map.mark_building(b.x, b.y, fw, fh);
        // Margin around factories / refineries / yards: units standing there (docks, exits)
        // are treated as not orderable.
        if (b.type == "GAWEAP" || b.type == "GAREFN" || b.type == "GAPILE" || b.type == "GAYARD" ||
            b.type == "GADEPT" || b.type == "GAAIRC" || b.type == "GACNST") {
            for (int yy = b.y - 1; yy < b.y + fh + 1; ++yy)
                for (int xx = b.x - 1; xx < b.x + fw + 1; ++xx)
                    if (s.map.in(xx, yy)) { int id = s.map.idx(xx, yy); if (s.map.bld[id] == 0) s.map.bld[id] = 2; }
        }
    };
    for (const Obj& b : w.buildings) mark(b);
    for (const Obj& b : w.enemies) if (b.is_building()) mark(b);
    for (const Obj& b : w.neutral) mark(b);
    match_units(s, w);

    // Base position: conyard if present, else initial spawn.
    if (s.spawnX < 0 && !w.units.empty()) {
        for (const Obj& o : w.units)
            if (is_mcv(o.type)) { s.spawnX = o.x; s.spawnY = o.y; break; }
        if (s.spawnX < 0) { s.spawnX = w.units[0].x; s.spawnY = w.units[0].y; }
        if (s.spawnX >= 0 && !s.waypoints.empty()) {
            int best = 0, bestd = 1 << 30;
            for (std::size_t i = 0; i < s.waypoints.size(); ++i) {
                int d = dist2(s.waypoints[i].first, s.waypoints[i].second, s.spawnX, s.spawnY);
                if (d < bestd) { bestd = d; best = static_cast<int>(i); }
            }
            s.myWaypoint = best;
            s.enemyWaypoint = paired_waypoint(s.mapName, best);
            if (s.enemyWaypoint < 0) {
                // farthest waypoint from us
                int worst = 0, wd = -1;
                for (std::size_t i = 0; i < s.waypoints.size(); ++i) {
                    if ((int)i == best) continue;
                    int d = dist2(s.waypoints[i].first, s.waypoints[i].second, s.spawnX, s.spawnY);
                    if (d > wd) { wd = d; worst = static_cast<int>(i); }
                }
                s.enemyWaypoint = worst;
            }
        }
    }
    for (const Obj& b : w.buildings)
        if (is_conyard(b.type)) { s.baseX = b.x; s.baseY = b.y; break; }
    if (s.baseX < 0) { s.baseX = s.spawnX; s.baseY = s.spawnY; }
    if (s.baseX < 0 && !w.buildings.empty()) { s.baseX = w.buildings[0].x; s.baseY = w.buildings[0].y; }
    // Waypoints may only become available after the first tick (matchInfo cache); recompute
    // my/enemy waypoint as soon as they are known.
    if (!s.waypoints.empty() && (s.myWaypoint < 0 || s.enemyWaypoint < 0)) {
        int px = s.spawnX >= 0 ? s.spawnX : s.baseX;
        int py = s.spawnY >= 0 ? s.spawnY : s.baseY;
        if (px >= 0) {
            int best = 0, bestd = 1 << 30;
            for (std::size_t i = 0; i < s.waypoints.size(); ++i) {
                int d = dist2(s.waypoints[i].first, s.waypoints[i].second, px, py);
                if (d < bestd) { bestd = d; best = static_cast<int>(i); }
            }
            s.myWaypoint = best;
            s.enemyWaypoint = paired_waypoint(s.mapName, best);
            if (s.enemyWaypoint < 0) {
                int worst = 0, wd = -1;
                for (std::size_t i = 0; i < s.waypoints.size(); ++i) {
                    if ((int)i == best) continue;
                    int d = dist2(s.waypoints[i].first, s.waypoints[i].second, px, py);
                    if (d > wd) { wd = d; worst = static_cast<int>(i); }
                }
                s.enemyWaypoint = worst;
            }
        }
    }

    update_enemy_memory(s, w);

    // Income estimate.
    if (s.creditsTick == w.tick - 1) s.incomePerTick = w.credits - s.creditsPrev; else s.incomePerTick = 0;
    s.creditsPrev = w.credits; s.creditsTick = w.tick;
}

}  // namespace kst

int main() {
    using namespace kst;
    static State state;
    ra_arena::MatchCache cache;
    return ra_arena::run([&](const ra_arena::Value& view) -> std::vector<std::string> {
        if (cache.revision() > 0) {
            const auto& info = cache.info();
            std::string mode(info["mode"]["id"].string());
            if (!mode.empty()) state.mode = mode;
            std::string mapName(info["map"]["name"].string());
            if (!mapName.empty() && mapName != state.mapName) {
                state.mapName = mapName;
                state.waypoints = map_waypoints(mapName);
                state.mapW = static_cast<int>(info["map"]["width"].integer());
                state.mapH = static_cast<int>(info["map"]["height"].integer());
                state.enemyWaypoint = -1;
                // recompute my waypoint on next build_world
            }
        }
        World w;
        build_world(view, w, state);
        OrderBook ob;
        ob.tick = w.tick;
        ob.cap = static_cast<std::size_t>(w.maxOrders);
        ob.attach(w, state);
        // Deploy MCV whenever offered.
        for (const Action& a : w.actions)
            if (a.kind == "deploy" && a.type.size() && is_mcv(a.type)) ob.push(a);
        economy_update(w, state, ob);
        combat_update(w, state, ob);
        if (ob.orders.size() > ob.cap) ob.orders.resize(ob.cap);
        return std::move(ob.orders);
    }, {.name = "kstorm", .version = "0.1", .cache = &cache});
}
