// taegeuk bot - entry point, observation parsing, top-level flow
#include "bot.hpp"
#include "mapdata.h"

#include <cstdlib>
#include <cstring>

namespace bot {

void World::parse(const Value& view) {
    init();
    tick = (int)view["tick"].integer(0);
    frame = (int)view["frame"].integer(0);
    maxOrders = (int)view["maxOrdersPerStep"].integer(128);
    if (maxOrders < 1) maxOrders = 1;
    rallyX = (int)view["rally"][0].integer(-1);
    rallyY = (int)view["rally"][1].integer(-1);
    credits = (int)view["economy"]["credits"].integer(0);
    powerOut = (int)view["economy"]["powerOutput"].integer(0);
    powerDrain = (int)view["economy"]["powerDrain"].integer(0);

    auto load = [&](const char* key, std::vector<Unit>& out) {
        out.clear();
        for (const Value& v : view[key].array()) {
            Unit u;
            u.id.assign(v["id"].string());
            u.type.assign(v["type"].string());
            u.cat.assign(v["category"].string());
            u.mode.assign(v["mode"].string());
            u.mission.assign(v["mission"].string());
            u.x = (int)v["x"].integer(0);
            u.y = (int)v["y"].integer(0);
            u.hp = (int)v["health"].integer(100);
            u.cargo = (int)v["cargo"].integer(-1);
            u.ammo = (int)v["ammo"].integer(-1);
            u.maxAmmo = (int)v["maxAmmo"].integer(-1);
            u.destX = (int)v["destinationX"].integer(-1);
            u.destY = (int)v["destinationY"].integer(-1);
            u.tx = (int)v["targetX"].integer(-1);
            u.ty = (int)v["targetY"].integer(-1);
            u.moving = v["moving"].boolean(false);
            u.deployed = v["deployed"].boolean(false);
            u.constructing = v["underConstruction"].boolean(false);
            u.online = v["online"].boolean(true);
            u.veterancy = (int)v["veterancy"].integer(0);
            u.raw = &v;
            out.push_back(std::move(u));
        }
    };
    load("units", units);
    load("buildings", buildings);
    load("enemies", enemies);
    load("neutralBuildings", neutrals);

    actions.clear();
    for (const Value& v : view["actions"].array()) {
        Action a;
        a.id.assign(v["id"].string());
        a.kind.assign(v["kind"].string());
        a.unit.assign(v["unit"].string());
        a.type.assign(v["type"].string());
        a.category.assign(v["category"].string());
        a.target.assign(v["target"].string());
        a.x = (int)v["x"].integer(-1);
        a.y = (int)v["y"].integer(-1);
        a.raw = &v;
        actions.push_back(std::move(a));
    }
    production.clear();
    for (const Value& v : view["production"].array()) {
        Prod p;
        p.category.assign(v["category"].string());
        p.type.assign(v["type"].string());
        p.state.assign(v["state"].string());
        p.progress = (int)v["progress"].integer(0);
        p.queued = (int)v["queued"].integer(0);
        production.push_back(std::move(p));
    }

    // match info (may be absent on later ticks)
    const Value& mi = view["matchInfo"];
    if (!mi.is_null()) {
        std::string m(mi["mode"]["id"].string());
        if (!m.empty()) mode = m;
        mapName.assign(mi["map"]["name"].string());
        mapW = (int)mi["map"]["width"].integer(mapW);
        mapH = (int)mi["map"]["height"].integer(mapH);
        for (const Value& t : mi["typeRules"].array()) {
            TypeRule r;
            r.code.assign(t["code"].string());
            if (r.code.empty()) continue;
            r.access.assign(t["access"].string());
            r.price = (int)t["price"].integer(0);
            r.buildFrames = (int)t["buildFrames"].integer(0);
            r.power = (int)t["power"].integer(0);
            r.techLevel = (int)t["techLevel"].integer(0);
            r.speed = (int)t["speed"].integer(0);
            r.sight = (int)t["sight"].integer(0);
            r.pDmg = (int)t["primaryDamage"].integer(0);
            r.pRange = (int)t["primaryRange"].integer(0);
            r.pRof = (int)t["primaryRof"].integer(0);
            r.sDmg = (int)t["secondaryDamage"].integer(0);
            r.sRange = (int)t["secondaryRange"].integer(0);
            auto it = rules.find(r.code);
            if (it == rules.end()) rules[r.code] = r;
            else if (r.access != "unknown" || it->second.access == "unknown") it->second = r;
        }
    }
    // map name from file -> upper case table lookup
    if (!map) {
        std::string up;
        for (char c : mapName) up.push_back(c >= 'a' && c <= 'z' ? (char)(c - 32) : c);
        for (const MapDef& m : kMaps)
            if (up == m.file) { map = &m; break; }
        if (!map && !mapName.empty()) {
            // fuzzy: match by prefix (e.g. XTsunami.MAP vs XTSUNAMI.MAP already handled) - fall back to closest start later
        }
        // load static map knowledge (terrain kinds + resource cells)
        for (const MapData& md : kMapData) {
            std::string up2;
            for (const char* c = md.file; *c; ++c) up2.push_back(*c >= 'a' && *c <= 'z' ? (char)(*c - 32) : *c);
            if (up2 != up) continue;
            const char* k = md.kinds;
            int i = 0;
            while (*k && i < md.w * md.h) {
                int run = (int)(strchr(kMapAlphabet, *k) - kMapAlphabet) + 1; ++k;
                int v = (int)(strchr(kMapAlphabet, *k) - kMapAlphabet); ++k;
                if (v == 12) v = -1;
                for (int r = 0; r < run && i < md.w * md.h; ++r, ++i) {
                    int x = md.x0 + i % md.w, y = md.y0 + i / md.w;
                    if (in(x, y)) kind[idx(x, y)] = (int8_t)v;
                }
            }
            const char* o = md.ore;
            while (*o) {
                int x = std::atoi(o);
                while (*o && *o != ',') ++o;
                if (*o) ++o;
                int y = std::atoi(o);
                while (*o && *o != ',') ++o;
                if (*o) ++o;
                int g = std::atoi(o);
                while (*o && *o != ';') ++o;
                if (*o) ++o;
                if (in(x, y) && ore[idx(x, y)] == 0) ore[idx(x, y)] = (int16_t)(g ? 2 : 1);
            }
            break;
        }
    }

    // explored terrain
    for (const Value& row : view["exploredTerrain"].array()) {
        int y = (int)row["y"].integer(-1);
        int x0 = (int)row["x"].integer(-1);
        if (y < 0 || x0 < 0 || y >= kCells) continue;
        const auto cells = row["cells"].string();
        for (size_t i = 0; i < cells.size(); ++i) {
            int x = x0 + (int)i;
            if (x >= kCells) break;
            char c = cells[i];
            int k = -1; bool v = false;
            if (c >= '0' && c <= '9') k = c - '0';
            else if (c >= 'a' && c <= 'b') k = c - 'a' + 10;
            else if (c >= 'g' && c <= 'r') { k = c - 'g'; v = true; }
            if (k >= 0) { kind[idx(x, y)] = (int8_t)k; vis[idx(x, y)] = v ? 1 : 0; }
            else vis[idx(x, y)] = 0;
        }
    }
    // terrain samples (visible cells) - ore memory
    for (const Value& t : view["terrain"].array()) {
        int x = (int)t["x"].integer(-1), y = (int)t["y"].integer(-1);
        if (!in(x, y)) continue;
        int k = (int)t["kind"].integer(-1);
        if (k >= 0) { kind[idx(x, y)] = (int8_t)k; vis[idx(x, y)] = 1; }
        const Value& ov = t["ore"];
        int oreVal = ov.is_null() ? (k == 5 ? 1 : 0) : (int)ov.integer(0);
        ore[idx(x, y)] = (int16_t)std::min(oreVal, 32000);
    }

    // base centre
    baseX = -1; baseY = -1;
    for (const Unit& b : buildings)
        if (is_conyard(b.type)) { baseX = b.x + 1; baseY = b.y + 1; break; }
    if (baseX < 0)
        for (const Unit& u : units)
            if (is_mcv(u.type)) { baseX = u.x; baseY = u.y; break; }
    if (baseX < 0) {
        int sx = 0, sy = 0, n = 0;
        for (const Unit& b : buildings) { sx += b.x; sy += b.y; ++n; }
        if (n > 0) { baseX = sx / n; baseY = sy / n; }
    }
    if (baseX < 0 && !units.empty()) { baseX = units[0].x; baseY = units[0].y; }

    // start matching / enemy guess
    if (startIdx < 0 && baseX >= 0 && map) {
        int best = 100000;
        for (int i = 0; i < map->n; ++i) {
            int d = dist2(baseX, baseY, map->sx[i], map->sy[i]);
            if (d < best) { best = d; startIdx = i; }
        }
        if (best > 400) startIdx = -1;
    }
    if (map && derricks.empty()) {
        for (int i = 0; i < map->nd; ++i) derricks.push_back({map->dx[i], map->dy[i]});
    }
    for (const Unit& nb : neutrals)
        if (nb.type == "CAOILD") {
            bool known = false;
            for (auto& d : derricks)
                if (std::abs(d.first - nb.x) <= 1 && std::abs(d.second - nb.y) <= 1) known = true;
            if (!known) derricks.push_back({nb.x, nb.y});
        }
    if (enemyGX < 0 && baseX >= 0) {
        if (startIdx >= 0 && map) {
            int p = map->pair[startIdx];
            enemyGX = map->sx[p]; enemyGY = map->sy[p];
        } else if (map) {
            int best = -1, bi = 0;
            for (int i = 0; i < map->n; ++i) {
                int d = dist2(baseX, baseY, map->sx[i], map->sy[i]);
                if (d > best) { best = d; bi = i; }
            }
            enemyGX = map->sx[bi]; enemyGY = map->sy[bi];
        } else {
            enemyGX = mapW > 0 ? std::max(0, mapW - 1 - baseX) : 100;
            enemyGY = mapH > 0 ? std::max(0, mapH - 1 - baseY) : 100;
        }
    }
    // enemy memory
    if (firstEnemyTick < 0 && !enemies.empty()) firstEnemyTick = tick;
    for (const Unit& e : enemies) remember_enemy(e);
    update_enemy_base();
}

}  // namespace bot

namespace bot { World g_world; }

int main() {
    return ra_arena::run([](const ra_arena::Value& view) -> std::vector<std::string> {
        bot::World& w = bot::g_world;
        w.parse(view);
        bot::Orders o(w.tick, w.maxOrders);
        if (w.mode == "megawealth") bot::mw_hook(w, o);
        if (w.mode == "navalwar") bot::naval_hook(w, o);
        bot::base_manage(w, o);
        bot::econ_plan(w, o);
        bot::combat_manage(w, o);
        return o.finish();
    }, {"taegeuk", "1.0.0"});
}
