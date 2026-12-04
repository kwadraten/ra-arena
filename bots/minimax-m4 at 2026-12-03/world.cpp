#include "world.h"

#include "maps.h"

namespace polaris {

namespace {

struct MapInfo {
    int ax, ay, bx, by, cx, cy;  // spawn A, spawn B, map centre
    PlayRect play;               // playable rectangle: verified bounds minus one cell of margin
    int sites_a[3][3];           // MCV cells where the conyard fits and a whole base has room,
    int sites_b[3][3];           // with the distance from the cell at which deploying is allowed
};

// Documented 1v1 spawns of the four ladder maps, their playable rectangles (verified with march
// probes: ice u[101,282] v[-83,83], hail-mary u[88,232] v[-72,70], egypt u[74,188] v[-60,60],
// dune u[85,180] v[-65,65]) and the deploy sites that leave room for a full base.
constexpr MapInfo kMaps[] = {
    // ice, second seat: the yard has to stay where it is.  Five cells further north the engine
    // offers five refinery candidates in total (the lake on one side, the map edge on the other),
    // and the big field stays outside the build radius all the same.
    {39, 82, 146, 76, 100, 100, {102, 279, -82, 82}, {{77, 63, 2}, {72, 60, 2}, {-1, -1, 2}},
     {{145, 73, 2}, {150, 70, 2}, {-1, -1, 2}}},
    // hail-mary and egypt hand the first seat a spawn with no ore within twenty cells, so the
    // first site of those spawns is a few cells towards the field: the build radius then
    // reaches it and the harvesters stop walking half the map for every load.
    {79, 109, 89, 61, 84, 85, {89, 230, -71, 69}, {{79, 101, 2}, {79, 109, 2}, {-1, -1, 2}},
     {{89, 61, 2}, {-1, -1, 2}, {-1, -1, 2}}},
    {41, 91, 91, 41, 66, 66, {75, 186, -59, 59}, {{45, 83, 2}, {41, 91, 2}, {-1, -1, 2}},
     {{91, 41, 2}, {-1, -1, 2}, {-1, -1, 2}}},
    {56, 81, 82, 54, 69, 68, {86, 177, -64, 64}, {{56, 81, 2}, {-1, -1, 2}, {-1, -1, 2}},
     {{82, 54, 2}, {-1, -1, 2}, {-1, -1, 2}}},
};

bool overlay_blocks(std::string_view o) {
    return contains(o, "ROCK") || contains(o, "WALL") || contains(o, "FNC") || contains(o, "FENCE");
}

}  // namespace

void World::parse_obj(const Value& v, bool building) {
    Obj o;
    o.id = std::string(v["id"].string());
    o.type = std::string(v["type"].string());
    o.category = std::string(v["category"].string());
    o.x = static_cast<int>(v["x"].integer());
    o.y = static_cast<int>(v["y"].integer());
    if (v["health"].is_number()) o.health = static_cast<int>(v["health"].integer());
    if (v["veterancy"].is_number()) o.veterancy = static_cast<int>(v["veterancy"].integer());
    if (v["cargo"].is_number()) o.cargo = static_cast<int>(v["cargo"].integer());
    o.is_building = building;
    o.info = type_info(o.type, o.category);
    if (building || o.info.cls == 4) {
        o.is_building = true;
        o.bk = building_kind(o.type);
    }
    for (const Value& c : v["capabilities"].array()) o.caps |= cap_bit(c.string());
    (building ? step.buildings : step.units).push_back(std::move(o));
}

void World::begin_step(const Value& view) {
    ++step_no;
    step = Step{};
    step.tick = static_cast<int>(view["tick"].integer());
    step.frame = static_cast<int>(view["frame"].integer());
    step.max_orders = static_cast<int>(view["maxOrdersPerStep"].integer(128));
    if (step.max_orders < 1) step.max_orders = 1;
    if (step.max_orders > 128) step.max_orders = 128;
    const Value& rally = view["rally"];
    step.rally_x = static_cast<int>(rally[0].integer());
    step.rally_y = static_cast<int>(rally[1].integer());
    const Value& eco = view["economy"];
    if (eco.is_object()) {
        step.has_economy = true;
        step.credits = eco["credits"].integer();
        step.power_out = static_cast<int>(eco["powerOutput"].integer());
        step.power_drain = static_cast<int>(eco["powerDrain"].integer());
    }
    for (const Value& u : view["units"].array()) parse_obj(u, false);
    for (const Value& b : view["buildings"].array()) parse_obj(b, true);
    for (const Value& e : view["enemies"].array()) {
        Enemy en;
        en.id = std::string(e["id"].string());
        en.type = std::string(e["type"].string());
        en.category = std::string(e["category"].string());
        en.x = static_cast<int>(e["x"].integer());
        en.y = static_cast<int>(e["y"].integer());
        if (e["health"].is_number()) en.health = static_cast<int>(e["health"].integer());
        en.info = type_info(en.type, en.category);
        en.is_building = en.category == "building" || en.info.cls == 4;
        if (en.is_building) {
            en.info.cls = 4;
            en.bk = building_kind(en.type);
            en.is_combat = en.bk == BK_DEFENSE;
        } else {
            const bool proj = is_projectile(en.type);  // a missile in flight is not an aircraft
            // jump-jet infantry carry the air flag but are infantry: only a real aircraft counts
            en.is_air = !proj && en.category == "aircraft";
            en.is_combat = !proj && (en.info.flags & TF_COMBAT) != 0;
            if (en.is_air && en.is_combat) seen_air = true;
            if (en.info.flags & TF_MCV) {
                en_mcv_seen = true;
                en_mcv_x = en.x;
                en_mcv_y = en.y;
            }
        }
        step.enemies.push_back(std::move(en));
    }
    for (const Value& n : view["neutralBuildings"].array()) {
        Obj o;
        o.id = std::string(n["id"].string());
        o.type = std::string(n["type"].string());
        o.category = std::string(n["category"].string());
        o.x = static_cast<int>(n["x"].integer());
        o.y = static_cast<int>(n["y"].integer());
        if (n["health"].is_number()) o.health = static_cast<int>(n["health"].integer());
        o.is_building = true;
        o.info = type_info(o.type, "building");
        o.bk = building_kind(o.type);
        step.neutrals.push_back(std::move(o));
    }
    for (const Value& a : view["actions"].array()) {
        Action act;
        act.id = std::string(a["id"].string());
        act.kind = std::string(a["kind"].string());
        act.unit = std::string(a["unit"].string());
        act.type = std::string(a["type"].string());
        act.category = std::string(a["category"].string());
        act.target = std::string(a["target"].string());
        if (a["x"].is_number()) act.x = static_cast<int>(a["x"].integer());
        if (a["y"].is_number()) act.y = static_cast<int>(a["y"].integer());
        step.actions.push_back(std::move(act));
    }
    for (const Value& p : view["production"].array()) {
        Prod pr;
        pr.category = std::string(p["category"].string());
        pr.type = std::string(p["type"].string());
        pr.state = std::string(p["state"].string());
        pr.progress = static_cast<int>(p["progress"].integer());
        pr.queued = static_cast<int>(p["queued"].integer());
        step.production.push_back(std::move(pr));
    }
    for (const Value& s : view["superweapons"].array()) {
        step.superweapons.emplace_back(std::string(s["type"].string()), std::string(s["target"].string()));
    }
    if (step_no == 1) start_credits = step.credits;
    for (const Action& a : step.actions) {
        if (a.kind == "produce" && a.category == "building" && (a.type == "NAMISL" || a.type == "GAMISL")) {
            sw_enabled = true;
        }
    }
    update_map(view);
    track_objects();
    identify_spawn();
    // the base is the conyard, else any building, else the spawn
    have_base = false;
    for (const Obj& b : step.buildings) {
        if (b.bk == BK_CONYARD) {
            base_x = b.x + 1;
            base_y = b.y + 1;
            have_base = true;
            break;
        }
    }
    if (!have_base && !step.buildings.empty()) {
        base_x = step.buildings[0].x + 1;
        base_y = step.buildings[0].y + 1;
        have_base = true;
    }
    if (!have_base) {
        base_x = my_sx;
        base_y = my_sy;
    }
    // Where the enemy's army was last seen far from our own base: when no building of it has
    // been seen yet, that is the best hint there is about where its base stands.
    {
        long long sx = 0, sy = 0;
        int n = 0;
        for (const Enemy& e : step.enemies) {
            if (e.is_building || !e.is_combat) continue;
            if (sqdist(e.x, e.y, base_x, base_y) < 25 * 25) continue;
            sx += e.x;
            sy += e.y;
            ++n;
        }
        if (n > 0) {
            en_seen_x = static_cast<int>(sx / n);
            en_seen_y = static_cast<int>(sy / n);
            en_seen_step = step_no;
        }
    }
    // expire temporary nav blocks
    temp_block.erase(std::remove_if(temp_block.begin(), temp_block.end(),
                                   [&](const std::pair<int, int>& t) { return t.second <= step_no; }),
                    temp_block.end());
}

void World::update_map(const Value& view) {
    for (int c : now_list) flags[c] = static_cast<std::uint8_t>(flags[c] & ~F_NOW);
    now_list.clear();
    for (int c : vis_list) flags[c] = static_cast<std::uint8_t>(flags[c] & ~F_VIS);
    vis_list.clear();
    for (int c : bld_list) flags[c] = static_cast<std::uint8_t>(flags[c] & ~F_BLD);
    bld_list.clear();

    for (const Value& t : view["terrain"].array()) {
        const int x = static_cast<int>(t["x"].integer(-1));
        const int y = static_cast<int>(t["y"].integer(-1));
        if (!inside(x, y)) continue;
        const int c = cell_of(x, y);
        const int k = static_cast<int>(t["kind"].integer(-1));
        if (k >= 0 && k <= 11) kind[c] = static_cast<std::uint8_t>(k);
        std::uint8_t f = static_cast<std::uint8_t>(flags[c] | F_NOW | F_EVER | F_VIS | F_EXP);
        const Value& g = t["gems"];
        if (g.is_boolean() && g.boolean()) f |= F_GEMS; else f = static_cast<std::uint8_t>(f & ~F_GEMS);
        if (kind[c] != 5 && !(f & F_GEMS)) ore_dead[c] = 1;
        const std::string_view obj = t["object"].string();
        if (!obj.empty()) f |= F_OBJ; else f = static_cast<std::uint8_t>(f & ~F_OBJ);
        const std::string_view ov = t["overlay"].string();
        if (!ov.empty() && overlay_blocks(ov)) f |= F_ROCK; else f = static_cast<std::uint8_t>(f & ~F_ROCK);
        flags[c] = f;
        now_list.push_back(c);
        vis_list.push_back(c);
        if (x < min_x) min_x = x;
        if (x > max_x) max_x = x;
        if (y < min_y) min_y = y;
        if (y > max_y) max_y = y;
    }

    for (const Value& row : view["exploredTerrain"].array()) {
        const int y = static_cast<int>(row["y"].integer(-1));
        const int x0 = static_cast<int>(row["x"].integer(-1));
        const std::string_view cells = row["cells"].string();
        if (y < 0 || y >= kN || x0 < 0) continue;
        for (std::size_t i = 0; i < cells.size(); ++i) {
            const int x = x0 + static_cast<int>(i);
            if (x >= kN) break;
            const char ch = cells[i];
            int k = -1;
            bool vis = false;
            if (ch >= '0' && ch <= '9') k = ch - '0';
            else if (ch >= 'a' && ch <= 'b') k = ch - 'a' + 10;
            else if (ch >= 'g' && ch <= 'r') { k = ch - 'g'; vis = true; }
            else continue;
            const int c = cell_of(x, y);
            std::uint8_t f = static_cast<std::uint8_t>(flags[c] | F_EXP);
            if (kind[c] == kUnknown || vis) kind[c] = static_cast<std::uint8_t>(k);
            if (vis) {
                if (!(f & F_VIS)) vis_list.push_back(c);
                f |= F_VIS;
            }
            flags[c] = f;
            if (x < min_x) min_x = x;
            if (x > max_x) max_x = x;
            if (y < min_y) min_y = y;
            if (y > max_y) max_y = y;
        }
    }

    auto mark = [&](int ax, int ay, int w, int h) {
        for (int y = ay; y < ay + h; ++y) {
            for (int x = ax; x < ax + w; ++x) {
                if (!inside(x, y)) continue;
                const int c = cell_of(x, y);
                if (!(flags[c] & F_BLD)) {
                    flags[c] = static_cast<std::uint8_t>(flags[c] | F_BLD);
                    bld_list.push_back(c);
                }
            }
        }
    };
    for (const Obj& b : step.buildings) {
        const Footprint fp = footprint_of(b.type);
        mark(b.x, b.y, fp.w, fp.h);
    }
    for (const Enemy& e : step.enemies) {
        if (!e.is_building) continue;
        const Footprint fp = footprint_of(e.type);
        mark(e.x, e.y, fp.w, fp.h);
    }
}

void World::track_objects() {
    // Our own buildings that were here last step and are gone now.  Whatever was hidden under
    // them shows up in the same step, and the referee hands it to us even when it is the enemy's.
    if (step_no - reveal_step > 2) reveal_cells.clear();
    for (const auto& kv : blds) {
        const BldMem& m = kv.second;
        if (m.seen != step_no - 1) continue;
        bool still = false;
        for (const Obj& b : step.buildings) {
            if (m.type == b.type && cheb(m.x, m.y, b.x, b.y) <= 1) {
                still = true;
                break;
            }
        }
        if (still) continue;
        const Footprint fp = footprint_of(m.type);
        for (int y = m.y; y < m.y + fp.h; ++y) {
            for (int x = m.x; x < m.x + fp.w; ++x) reveal_cells.push_back(cell_of(x, y));
        }
        reveal_step = step_no;
    }
    for (const Obj& u : step.units) {
        auto it = units.find(u.id);
        if (it == units.end()) {
            std::string best;
            int bd = 3;
            for (const auto& kv : units) {
                const UnitMem& m = kv.second;
                if (m.seen == step_no - 1 && m.type == u.type) {
                    const int d = cheb(m.x, m.y, u.x, u.y);
                    if (d < bd) {
                        bd = d;
                        best = kv.first;
                    }
                }
            }
            if (!best.empty()) {
                UnitMem m = units[best];
                units.erase(best);
                m.alias = u.id;
                // a new id counts as a new unit: a tank that inherits the memory of one that just
                // died beside the factory must not be ordered in its first step either
                m.born_step = step_no;
                m.born_x = u.x;
                m.born_y = u.y;
                it = units.emplace(u.id, std::move(m)).first;
            } else {
                it = units.emplace(u.id, UnitMem{}).first;
                it->second.alias = u.id;
                it->second.type = u.type;
                it->second.born_step = step_no;
                it->second.born_x = u.x;
                it->second.born_y = u.y;
                it->second.role = (u.info.flags & TF_ENG) ? R_ENG : R_HOME;
                if (step_no - reveal_step <= 1) {
                    for (int c : reveal_cells) {
                        if (cheb(u.x, u.y, cell_x(c), cell_y(c)) <= 2) {
                            it->second.foreign = true;
                            break;
                        }
                    }
                }
            }
        }
        UnitMem& m = it->second;
        if (m.prev_x == u.x && m.prev_y == u.y) {
            ++m.stuck;
            ++m.idle;
        } else {
            m.stuck = 0;
            m.idle = 0;
        }
        m.prev_x = u.x;
        m.prev_y = u.y;
        m.x = u.x;
        m.y = u.y;
        m.health = u.health;
        m.seen = step_no;
        m.type = u.type;
        if (u.cargo != m.cargo) {
            m.cargo = u.cargo;
            m.cargo_step = step_no;
        }
    }
    for (auto it = units.begin(); it != units.end();) {
        if (step_no - it->second.seen > 900) it = units.erase(it);
        else ++it;
    }

    for (const Obj& b : step.buildings) {
        auto it = blds.find(b.id);
        if (it == blds.end()) {
            std::string best;
            for (const auto& kv : blds) {
                const BldMem& m = kv.second;
                if (m.seen == step_no - 1 && m.type == b.type && cheb(m.x, m.y, b.x, b.y) <= 1) {
                    best = kv.first;
                    break;
                }
            }
            if (!best.empty()) {
                BldMem m = blds[best];
                blds.erase(best);
                m.alias = b.id;
                it = blds.emplace(b.id, std::move(m)).first;
            } else {
                it = blds.emplace(b.id, BldMem{}).first;
                it->second.alias = b.id;
                it->second.type = b.type;
            }
        }
        BldMem& m = it->second;
        if (m.health >= 100 && b.health < 100) m.repair_sent = false;
        m.x = b.x;
        m.y = b.y;
        m.health = b.health;
        m.seen = step_no;
        m.type = b.type;
    }
    for (auto it = blds.begin(); it != blds.end();) {
        if (step_no - it->second.seen > 900) it = blds.erase(it);
        else ++it;
    }

    for (const Enemy& e : step.enemies) {
        if (!e.is_building) continue;
        bool found = false;
        for (EnemyBld& b : enemy_blds) {
            if (cheb(b.x, b.y, e.x, e.y) <= 1) {
                b.x = e.x;
                b.y = e.y;
                b.type = e.type;
                b.seen = step_no;
                found = true;
                break;
            }
        }
        if (!found) enemy_blds.push_back({e.x, e.y, e.type, step_no});
    }
    for (auto it = enemy_blds.begin(); it != enemy_blds.end();) {
        bool present = false;
        for (const Enemy& e : step.enemies) {
            if (e.is_building && cheb(e.x, e.y, it->x, it->y) <= 1) {
                present = true;
                break;
            }
        }
        const int c = cell_of(it->x, it->y);
        if (!present && inside(it->x, it->y) && (flags[c] & F_VIS)) it = enemy_blds.erase(it);
        else ++it;
    }
}

void World::identify_spawn() {
    if (spawn_known) return;
    int px = -1, py = -1;
    for (const Obj& u : step.units) {
        if (u.info.flags & TF_MCV) {
            px = u.x;
            py = u.y;
        }
    }
    if (px < 0) {
        for (const Obj& b : step.buildings) {
            if (b.bk == BK_CONYARD) {
                px = b.x + 1;
                py = b.y + 1;
            }
        }
    }
    if (px < 0) return;
    int best = 12 * 12;
    for (int i = 0; i < static_cast<int>(sizeof(kMaps) / sizeof(kMaps[0])); ++i) {
        const MapInfo& m = kMaps[i];
        const int da = sqdist(px, py, m.ax, m.ay);
        const int db = sqdist(px, py, m.bx, m.by);
        if (da < best) {
            best = da;
            map_index = i;
            my_sx = m.ax; my_sy = m.ay; en_sx = m.bx; en_sy = m.by; cen_x = m.cx; cen_y = m.cy;
            my_side = 0;
        }
        if (db < best) {
            best = db;
            map_index = i;
            my_sx = m.bx; my_sy = m.by; en_sx = m.ax; en_sy = m.ay; cen_x = m.cx; cen_y = m.cy;
            my_side = 1;
        }
    }
    if (best < 12 * 12) {
        spawn_known = true;
        play = kMaps[map_index].play;
        load_static_map();
        load_sites();
        return;
    }
    // unknown map: mirror the spawn about the public rally cell
    cen_x = step.rally_x;
    cen_y = step.rally_y;
    my_sx = px;
    my_sy = py;
    en_sx = 2 * cen_x - px;
    en_sy = 2 * cen_y - py;
    spawn_known = true;
}

const NavField& World::field_to(int goal) {
    for (auto& f : fields) {
        if (f.goal == goal && step_no - f.built <= 4) return f;
    }
    NavField& f = fields[field_rr];
    field_rr = (field_rr + 1) % static_cast<int>(fields.size());
    f.clear();
    f.goal = goal;
    f.built = step_no;
    // The four ladder maps fit in a 200x200 box; a wider window would only waste time and made
    // long-range goals (the enemy base is ~110 cells away on ice) unreachable before.
    const int x0 = 0, x1 = 255, y0 = 0, y1 = 255;
    int cur = 0;
    f.dist[goal] = 0;
    f.next[goal] = -1;
    f.touched.push_back(goal);
    f.buckets[0].push_back(goal);
    std::size_t pending = 1;
    while (pending > 0 && cur < 24000) {
        auto& b = f.buckets[cur & 7];
        if (b.empty()) {
            ++cur;
            continue;
        }
        const std::size_t n = b.size();
        for (std::size_t i = 0; i < n; ++i) {
            const int c = b[i];
            if (f.dist[c] != cur) continue;
            const int cx = cell_x(c), cy = cell_y(c);
            for (int dy = -1; dy <= 1; ++dy) {
                const int ny = cy + dy;
                if (ny < y0 || ny > y1) continue;
                for (int dx = -1; dx <= 1; ++dx) {
                    if (!dx && !dy) continue;
                    const int nx = cx + dx;
                    if (nx < x0 || nx > x1) continue;
                    const int nc = cell_of(nx, ny);
                    if (f.dist[nc] <= cur) continue;
                    int w = nav_cost(nc);
                    if (w < 0) continue;
                    if (temp_blocked(nc, step_no)) continue;
                    const int nd = cur + w + ((dx && dy) ? 1 : 0);
                    if (nd < f.dist[nc]) {
                        if (f.dist[nc] == INT_MAX) f.touched.push_back(nc);
                        f.dist[nc] = nd;
                        f.next[nc] = c;
                        f.buckets[nd & 7].push_back(nc);
                        ++pending;
                    }
                }
            }
        }
        pending -= n;
        b.clear();
        ++cur;
    }
    return f;
}

bool World::waypoint(const NavField& f, int from, int max_steps, int& wx, int& wy) const {
    int c = from;
    if (f.dist[c] == INT_MAX) {
        // the unit stands where the field never reached: start from the best cell nearby
        int best = -1, bd = INT_MAX;
        for (int dy = -2; dy <= 2; ++dy) {
            for (int dx = -2; dx <= 2; ++dx) {
                const int x = cell_x(from) + dx, y = cell_y(from) + dy;
                if (!inside(x, y)) continue;
                const int n = cell_of(x, y);
                if (f.dist[n] < bd && (flags[n] & F_NOW) && known_passable(n) && !(flags[n] & F_BLD)) {
                    bd = f.dist[n];
                    best = n;
                }
            }
        }
        if (best < 0) return false;
        wx = cell_x(best);
        wy = cell_y(best);
        return true;
    }
    int best_open = -1, best_any = -1;
    for (int i = 0; i <= max_steps; ++i) {
        if (i >= 1 && (flags[c] & F_NOW) && known_passable(c) && !(flags[c] & F_BLD)) {
            best_any = c;
            if (!(flags[c] & F_OBJ)) best_open = c;
        }
        if (i == max_steps) break;
        const int n = f.next[c];
        if (n < 0) break;
        c = n;
    }
    const int best = best_open >= 0 ? best_open : best_any;
    if (best < 0) return false;
    wx = cell_x(best);
    wy = cell_y(best);
    return true;
}

void World::refresh_ore() {
    if (step_no - ore_step < 12) return;
    ore_step = step_no;
    ore.clear();
    const int x1 = std::max(max_x, map_max_x), y1 = std::max(max_y, map_max_y);
    for (int y = 0; y <= y1 && y < kN; ++y) {
        for (int x = 0; x <= x1 && x < kN; ++x) {
            const int c = cell_of(x, y);
            if (is_ore(c) && !ore_dead[c]) ore.push_back(c);
        }
    }
}

// Decode the compact static tables of the recognised map: terrain kinds, ore, gems, terrain
// objects, blocking overlays and oil derricks.  Everything the bot later sees overrides these.
void World::load_static_map() {
    static_ore.clear();
    ore_static.assign(kCells, 0);
    derricks.clear();
    map_max_x = map_max_y = 0;
    if (map_index < 0 || map_index >= static_cast<int>(sizeof(kStaticMaps) / sizeof(kStaticMaps[0]))) return;
    const StaticMap& m = kStaticMaps[map_index];
    map_max_x = m.max_x;
    map_max_y = m.max_y;
    auto num = [](const char*& p, int& out) {
        int v = 0;
        bool any = false;
        while (*p >= '0' && *p <= '9') {
            v = v * 10 + (*p - '0');
            ++p;
            any = true;
        }
        out = v;
        return any;
    };
    {
        const char* p = m.cells;
        while (*p) {
            int y = 0;
            if (!num(p, y)) break;
            if (*p != ':') break;
            ++p;
            int x = 0;
            while (*p && *p != ';') {
                const char ch = *p++;
                int n = 1;
                if (*p == ':') {
                    ++p;
                    if (!num(p, n)) break;
                }
                for (int i = 0; i < n; ++i, ++x) {
                    if (!inside(x, y)) continue;
                    const int c = cell_of(x, y);
                    if (kind[c] != kUnknown) continue;
                    if (ch == 'x') {
                        kind[c] = kOob;
                    } else if (ch >= '0' && ch <= '9') {
                        kind[c] = static_cast<std::uint8_t>(ch - '0');
                    } else if (ch >= 'a' && ch <= 'b') {
                        kind[c] = static_cast<std::uint8_t>(ch - 'a' + 10);
                    }
                }
                if (*p == ',') ++p;
            }
            if (*p == ';') ++p;
            else break;
        }
    }
    auto spans = [&](const char* p, auto&& fn) {
        while (*p) {
            int y = 0;
            if (!num(p, y)) break;
            if (*p != ':') break;
            ++p;
            while (true) {
                int x0 = 0, x1 = 0;
                if (!num(p, x0)) break;
                x1 = x0;
                if (*p == '-') {
                    ++p;
                    if (!num(p, x1)) break;
                }
                for (int x = x0; x <= x1 && inside(x, y); ++x) fn(cell_of(x, y));
                if (*p != ',') break;
                ++p;
            }
            if (*p == ';') ++p;
            else if (*p) break;
        }
    };
    spans(m.ore, [&](int c) {
        static_ore.push_back(c);
        ore_static[c] = 1;
        if (kind[c] != kOob) kind[c] = 5;
    });
    spans(m.gems, [&](int c) {
        static_ore.push_back(c);
        ore_static[c] = 1;
        flags[c] = static_cast<std::uint8_t>(flags[c] | F_GEMS);
        if (kind[c] != kOob) kind[c] = 5;
    });
    // The enemy's base is next to the biggest ore field on its side of the map: a spawn with no
    // ore near it (ice, seat one) is left behind for the field thirty cells away, and a wave that
    // marches on the spawn walks straight past the base it is meant to destroy.
    en_field_x = en_field_y = -1;
    if (!static_ore.empty()) {
        std::vector<std::uint8_t> seen(kCells, 0);
        int best_score = 0, best_dist = 0;
        for (int start : static_ore) {
            if (seen[start]) continue;
            std::vector<int> stack{start};
            std::vector<int> comp;
            seen[start] = 1;
            int n = 0, near = -1, nd = INT_MAX;
            long long sx = 0, sy = 0;
            while (!stack.empty()) {
                const int c = stack.back();
                stack.pop_back();
                ++n;
                const int x = cell_x(c), y = cell_y(c);
                sx += x;
                sy += y;
                const int d = sqdist(x, y, en_sx, en_sy);
                if (d < nd) {
                    nd = d;
                    near = c;
                }
                for (int dy = -1; dy <= 1; ++dy) {
                    for (int dx = -1; dx <= 1; ++dx) {
                        if ((!dx && !dy) || !inside(x + dx, y + dy)) continue;
                        const int nc = cell_of(x + dx, y + dy);
                        if (!seen[nc] && ore_static[nc]) {
                            seen[nc] = 1;
                            stack.push_back(nc);
                        }
                    }
                }
            }
            const int dist = static_cast<int>(std::sqrt(static_cast<double>(nd)));
            for (int c : comp) ore_field[c] = static_cast<std::uint16_t>(std::min(n, 60000));
            if (dist > 80) continue;
            const int score = n - 2 * dist;
            if (score > best_score) {
                best_score = score;
                best_dist = dist;
                // a few cells off the field, on the side the enemy comes from
                const int cx = static_cast<int>(sx / n), cy = static_cast<int>(sy / n);
                int gx = cell_x(near), gy = cell_y(near);
                const int ddx = gx - cx, ddy = gy - cy;
                const int len = std::max(std::abs(ddx), std::abs(ddy));
                if (len > 0) {
                    gx += ddx / len * 4;
                    gy += ddy / len * 4;
                }
                en_field_x = gx;
                en_field_y = gy;
            }
        }
        // a field right beside the spawn means the base stays at the spawn
        if (best_dist <= 15) en_field_x = en_field_y = -1;
    }
    spans(m.trees, [&](int c) { flags[c] = static_cast<std::uint8_t>(flags[c] | F_OBJ); });
    spans(m.rocks, [&](int c) { flags[c] = static_cast<std::uint8_t>(flags[c] | F_ROCK); });
    {
        const char* p = m.derricks;
        while (*p) {
            int x = 0, y = 0;
            if (!num(p, x)) break;
            if (*p != ',') break;
            ++p;
            if (!num(p, y)) break;
            derricks.emplace_back(x, y);
            if (*p == ';') ++p;
            else break;
        }
    }
}
// Deploy sites of the recognised map for the spawn this seat was given.
void World::load_sites() {
    sites.clear();
    site_dists.clear();
    site_i = 0;
    site_x = site_y = -1;
    site_dist = 2;
    if (map_index < 0 || map_index >= static_cast<int>(sizeof(kMaps) / sizeof(kMaps[0]))) return;
    const MapInfo& m = kMaps[map_index];
    const auto& list = my_side == 0 ? m.sites_a : m.sites_b;
    for (const auto& s : list) {
        if (s[0] >= 0 && in_playable(s[0], s[1])) {
            sites.emplace_back(s[0], s[1]);
            site_dists.push_back(s[2]);
        }
    }
    if (!sites.empty()) {
        site_x = sites[0].first;
        site_y = sites[0].second;
        site_dist = site_dists[0];
    }
}

void World::refresh_sectors() {
    if (step_no - sector_step < 24) return;
    sector_step = step_no;
    sectors.clear();
    constexpr int S = 16;
    for (int sy = 0; sy < 256; sy += S) {
        for (int sx = 0; sx < 256; sx += S) {
            if (cheb(sx + S / 2, sy + S / 2, cen_x, cen_y) > 100) continue;
            int unknown = 0, total = 0;
            for (int y = sy; y < sy + S; y += 2) {
                for (int x = sx; x < sx + S; x += 2) {
                    ++total;
                    if (kind[cell_of(x, y)] == kUnknown) ++unknown;
                }
            }
            if (unknown * 2 >= total && in_playable(sx + S / 2, sy + S / 2)) {
                sectors.emplace_back(sx + S / 2, sy + S / 2);
            }
        }
    }
}

void World::refresh_stage() {
    if (stage_x >= 0 && step_no - stage_step < 20) return;
    stage_step = step_no;
    int dx = cen_x - base_x, dy = cen_y - base_y;
    const double len = std::sqrt(static_cast<double>(dx) * dx + static_cast<double>(dy) * dy);
    if (len >= 1.0) {
        // close enough to the yard that the turrets around the refinery cover the army while it
        // waits: a staging point further out is where the tanks were picked off one by one
        dx = static_cast<int>(std::lround(dx * 7.0 / len));
        dy = static_cast<int>(std::lround(dy * 7.0 / len));
    } else {
        dx = 0;
        dy = 0;
    }
    const int px = base_x + dx, py = base_y + dy;
    int best = -1, bd = INT_MAX;
    for (int r = 0; r <= 16; ++r) {
        for (int y = py - r; y <= py + r; ++y) {
            for (int x = px - r; x <= px + r; ++x) {
                if (cheb(x, y, px, py) != r || !inside(x, y)) continue;
                const int c = cell_of(x, y);
                if (!open_cell(c) || is_ore(c) || !in_playable(x, y)) continue;
                // the army gathers around this point, so it has to stand clear of our own
                // footprints: a unit that wanders under a building is invisible until it falls
                if (!clear_of_bld(x, y, 3)) continue;
                const int d = sqdist(x, y, px, py);
                if (d < bd) {
                    bd = d;
                    best = c;
                }
            }
        }
        if (best >= 0 && r >= 3) break;
    }
    if (best >= 0) {
        stage_x = cell_x(best);
        stage_y = cell_y(best);
    }
}

}  // namespace polaris
