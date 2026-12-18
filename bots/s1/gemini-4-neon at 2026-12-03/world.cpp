#include "world.hpp"

#include <algorithm>
#include <cmath>
#include <limits>

namespace overmind {

WorldState::WorldState()
    : base_kind(kMapCells, -1),
      res_flags(kMapCells, 0),
      blocked_flags(kMapCells, 0),
      vis_tick(kMapCells, -1),
      coarse_added(kMapCells, 0),
      res_in_list(kMapCells, 0),
      sector_visited(32 * 32, 0) {
    coarse_passable.reserve(8192);
    coarse_explored.reserve(8192);
    resource_cells.reserve(2048);
}

bool WorldState::cell_explored(int x, int y) const {
    if (x < 0 || x >= kMapSize || y < 0 || y >= kMapSize) return false;
    return base_kind[y * kMapSize + x] >= 0;
}

bool WorldState::cell_passable_ground(int x, int y) const {
    if (x < 0 || x >= kMapSize || y < 0 || y >= kMapSize) return false;
    int idx = y * kMapSize + x;
    return is_passable_ground_kind(base_kind[idx]) && blocked_flags[idx] == 0;
}

bool WorldState::cell_visible_now(int x, int y) const {
    if (x < 0 || x >= kMapSize || y < 0 || y >= kMapSize) return false;
    return vis_tick[y * kMapSize + x] == static_cast<std::int32_t>(tick);
}

int WorldState::cell_kind(int x, int y) const {
    if (x < 0 || x >= kMapSize || y < 0 || y >= kMapSize) return -1;
    return base_kind[y * kMapSize + x];
}

void WorldState::parse_players(const ra_arena::Value& view) {
    if (!enemy_country.empty()) return;
    for (const auto& p : view["players"].array()) {
        bool own = p["own"].boolean(false);
        std::string name(p["name"].string());
        std::string country(p["country"].string());
        if (own) {
            own_name = name;
        } else {
            enemy_name = name;
            enemy_country = country;
            if (country == "Americans" || country == "Alliance" || country == "French" ||
                country == "Germans" || country == "British") {
                enemy_faction = EnemyFaction::Allied;
            } else if (country == "Africans" || country == "Arabs" ||
                       country == "Confederation" || country == "Russians") {
                enemy_faction = EnemyFaction::Soviet;
            } else if (country == "YuriCountry") {
                enemy_faction = EnemyFaction::Yuri;
            }
        }
    }
}

void WorldState::parse_terrain(const ra_arena::Value& view, const ra_arena::TerrainGrid& grid) {
    current_terrain_passable.clear();
    const std::int32_t cur_t = static_cast<std::int32_t>(tick);

    // 1. Parse compact exploredTerrain rows (base terrain + live sight mask)
    for (const auto& row : view["exploredTerrain"].array()) {
        int y = static_cast<int>(row["y"].integer(-1));
        int x0 = static_cast<int>(row["x"].integer(-1));
        std::string_view cells = row["cells"].string();
        if (y < 0 || y >= kMapSize || x0 < 0) continue;
        for (std::size_t i = 0; i < cells.size(); ++i) {
            int x = x0 + static_cast<int>(i);
            if (x >= kMapSize) break;
            auto ec = ra_arena::decode_explored_cell(cells[i]);
            if (ec.kind < 0) continue;
            int idx = y * kMapSize + x;
            base_kind[idx] = static_cast<std::int8_t>(ec.kind);
            if (ec.visible) {
                vis_tick[idx] = cur_t;
            }
            if ((x & 1) == 0 && (y & 1) == 0) {
                if ((coarse_added[idx] & 1u) == 0) {
                    coarse_added[idx] |= 1u;
                    coarse_explored.push_back({x, y});
                }
                if (is_passable_ground_kind(ec.kind) && (coarse_added[idx] & 2u) == 0) {
                    coarse_added[idx] |= 2u;
                    coarse_passable.push_back({x, y});
                }
            }
        }
    }

    // 2. Parse live TerrainGrid samples (gems, objects, overlays, resource depletion)
    for (std::uint32_t packed : grid.samples()) {
        int y = static_cast<int>(packed / kMapSize);
        int x = static_cast<int>(packed % kMapSize);
        if (x < 0 || x >= kMapSize || y < 0 || y >= kMapSize) continue;
        int kind = grid.kind_at(x, y);
        if (kind < 0) continue;
        int idx = y * kMapSize + x;
        base_kind[idx] = static_cast<std::int8_t>(kind);
        vis_tick[idx] = cur_t;

        std::string_view obj = grid.object_at(x, y);
        std::string_view ovl = grid.overlay_at(x, y);
        int gems = grid.gems_at(x, y);

        std::uint8_t blk = 0;
        if (!obj.empty()) {
            if (obj.substr(0, 6) == "TIBTRE") {
                res_flags[idx] |= 4u;
            } else {
                blk = 1;
            }
        }
        if (!ovl.empty()) {
            // Bridges are passable; rocks and walls block ground movement
            if (ovl.substr(0, 5) != "LOBRD" && ovl.substr(0, 5) != "BRIDG" &&
                ovl != "RUBBLE_OVERLAY") {
                blk = 1;
            }
        }
        blocked_flags[idx] = blk;

        if (kind == 5) {
            std::uint8_t rf = (res_flags[idx] & 4u);
            rf |= (gems == 1) ? 2u : 1u;
            res_flags[idx] = rf;
            if (!res_in_list[idx]) {
                res_in_list[idx] = 1;
                resource_cells.push_back({x, y});
            }
        } else {
            // Keep ore drill bit if present, clear harvested ore/gem bits
            res_flags[idx] &= 4u;
            if ((res_flags[idx] & 4u) && !res_in_list[idx]) {
                res_in_list[idx] = 1;
                resource_cells.push_back({x, y});
            }
        }

        if (is_passable_ground_kind(kind) && blk == 0) {
            current_terrain_passable.push_back({x, y});
            if ((x & 1) == 0 && (y & 1) == 0 && (coarse_added[idx] & 2u) == 0) {
                coarse_added[idx] |= 2u;
                coarse_passable.push_back({x, y});
            }
        }
        if ((x & 1) == 0 && (y & 1) == 0 && (coarse_added[idx] & 1u) == 0) {
            coarse_added[idx] |= 1u;
            coarse_explored.push_back({x, y});
        }
    }
}

void WorldState::init_scout_targets() {
    if (!scout_targets.empty() || !home_pos.valid() || !rally.valid()) return;
    int rx = rally.x;
    int ry = rally.y;
    int dx = home_pos.x - rx;
    int dy = home_pos.y - ry;

    auto add_cand = [&](int x, int y) {
        x = std::clamp(x, 4, kMapSize - 5);
        y = std::clamp(y, 4, kMapSize - 5);
        Pos p{x, y};
        if (dist2(p, home_pos) < 225) return;
        for (const Pos& e : scout_targets) {
            if (dist2(p, e) < 144) return;
        }
        scout_targets.push_back(p);
    };

    // 1. Direct 180-degree opposite spawn (highest probability in 1v1)
    add_cand(rx - dx, ry - dy);
    // 2. Orthogonal 90/270-degree spawns (4-player & 8-player maps)
    add_cand(rx - dy, ry + dx);
    add_cand(rx + dy, ry - dx);
    // 3. Axis reflections
    add_cand(rx - dx, ry + dy);
    add_cand(rx + dx, ry - dy);
    // 4. Inner-ring 8-point compass around rally (catches mid-edge spawns like ice (78,71)!)
    int r = static_cast<int>(std::sqrt(static_cast<double>(dx * dx + dy * dy)));
    if (r < 25) r = 40;
    for (int k = 0; k < 8; ++k) {
        double ang = (k * kPi) / 4.0;
        int px = rx + static_cast<int>(std::round(r * 0.62 * std::cos(ang)));
        int py = ry + static_cast<int>(std::round(r * 0.62 * std::sin(ang)));
        add_cand(px, py);
    }
    // 5. Center rally (usually rich gems!)
    add_cand(rx, ry);
    // 6. Outer-ring 8-point compass around rally (for 8-player corners)
    for (int k = 0; k < 8; ++k) {
        double ang = (k * kPi) / 4.0 + kPi / 8.0;
        int px = rx + static_cast<int>(std::round(r * 0.92 * std::cos(ang)));
        int py = ry + static_cast<int>(std::round(r * 0.92 * std::sin(ang)));
        add_cand(px, py);
    }
    scout_visited_tick.assign(scout_targets.size(), -10000);
    if (!scout_targets.empty()) {
        enemy_base_est = scout_targets[0];
    }
}

void WorldState::update_ore_patches() {
    if (tick % 12 != 0 && !ore_patches.empty()) return;
    ore_patches.clear();

    // Prune depleted resource cells periodically
    std::vector<Pos> active;
    active.reserve(resource_cells.size());
    for (const Pos& p : resource_cells) {
        int idx = p.y * kMapSize + p.x;
        if (res_flags[idx] != 0) {
            active.push_back(p);
        } else {
            res_in_list[idx] = 0;
        }
    }
    resource_cells.swap(active);

    // Greedy spatial clustering into 10-tile-radius ore/gem patches
    for (const Pos& p : resource_cells) {
        int idx = p.y * kMapSize + p.x;
        std::uint8_t rf = res_flags[idx];
        int best = -1;
        int best_d2 = 100;  // radius 10
        for (int i = 0; i < static_cast<int>(ore_patches.size()); ++i) {
            int d2 = dist2(p, ore_patches[i].center);
            if (d2 <= best_d2) {
                best_d2 = d2;
                best = i;
            }
        }
        if (best < 0) {
            OrePatch op;
            op.center = p;
            if (rf & 2u) op.gem_tiles = 1;
            else if (rf & 1u) op.ore_tiles = 1;
            if (rf & 4u) op.drill_tiles = 1;
            ore_patches.push_back(op);
        } else {
            auto& op = ore_patches[best];
            int n = op.gem_tiles + op.ore_tiles + op.drill_tiles;
            if (n < 64) {
                op.center.x = (op.center.x * n + p.x) / (n + 1);
                op.center.y = (op.center.y * n + p.y) / (n + 1);
            }
            if (rf & 2u) op.gem_tiles++;
            else if (rf & 1u) op.ore_tiles++;
            if (rf & 4u) op.drill_tiles++;
        }
    }
}

void WorldState::update_intel() {
    // 1. Update home_pos & base_centroid
    if (!buildings.empty()) {
        int sx = 0, sy = 0;
        bool found_cy = false;
        for (const auto& b : buildings) {
            sx += b.pos.x;
            sy += b.pos.y;
            if (is_conyard(b.type)) {
                home_pos = b.pos;
                has_conyard_ever = true;
                found_cy = true;
                if (prev_conyard_hp - b.health >= 15 || b.health <= 55) {
                    conyard_critical_hit = true;
                } else {
                    conyard_critical_hit = false;
                }
                prev_conyard_hp = b.health;
            }
        }
        base_centroid = {sx / static_cast<int>(buildings.size()),
                         sy / static_cast<int>(buildings.size())};
        if (!found_cy && !home_pos.valid()) {
            home_pos = base_centroid;
        }
    } else if (!home_pos.valid() && !units.empty()) {
        for (const auto& u : units) {
            if (is_mcv(u.type)) {
                home_pos = u.pos;
                break;
            }
        }
        if (!home_pos.valid()) home_pos = units[0].pos;
        base_centroid = home_pos;
    }

    init_scout_targets();

    // Mark scout waypoints & 16x16 map sectors visited when our units reach them
    for (const auto& u : units) {
        if (u.type == "SLAV" || !u.pos.valid()) continue;
        int sx = std::clamp(u.pos.x / 16, 0, 31);
        int sy = std::clamp(u.pos.y / 16, 0, 31);
        sector_visited[sy * 32 + sx] = 1;
    }
    if (tick % 16 == 0) {
        shroud_frontier_targets.clear();
        // Find explored cells in unvisited 16x16 sectors that border unexplored shroud!
        std::array<Pos, 1024> sector_best;
        std::array<bool, 1024> sector_has{};
        for (const Pos& p : coarse_explored) {
            int sx = p.x / 16;
            int sy = p.y / 16;
            int sid = sy * 32 + sx;
            if (sector_visited[sid] || sector_has[sid]) continue;
            // Check if near unexplored shroud (radius 6)
            bool near_shroud = false;
            static constexpr int kOff[4][2] = {{6, 0}, {-6, 0}, {0, 6}, {0, -6}};
            for (const auto& o : kOff) {
                int nx = p.x + o[0], ny = p.y + o[1];
                if (nx >= 4 && nx < kMapSize - 4 && ny >= 4 && ny < kMapSize - 4 &&
                    !cell_explored(nx, ny)) {
                    near_shroud = true;
                    break;
                }
            }
            if (near_shroud) {
                sector_has[sid] = true;
                sector_best[sid] = p;
            }
        }
        for (int sid = 0; sid < 1024; ++sid) {
            if (sector_has[sid]) shroud_frontier_targets.push_back(sector_best[sid]);
        }
    }

    for (std::size_t i = 0; i < scout_targets.size(); ++i) {
        Pos sp = scout_targets[i];
        bool seen = cell_visible_now(sp.x, sp.y);
        if (!seen) {
            // Check if any own unit is within 7 tiles of it
            for (const auto& u : units) {
                if (dist2(u.pos, sp) <= 49) {
                    seen = true;
                    break;
                }
            }
        }
        if (seen) scout_visited_tick[i] = static_cast<int>(tick);
    }

    // 2. Detect superweapons enabled from produce or superweapons list
    if (!superweapons.empty()) superweapons_enabled = true;
    for (const auto& a : actions) {
        if (a.kind == "produce" && is_superweapon_building(a.type)) {
            superweapons_enabled = true;
            break;
        }
    }

    // 3. Update known neutral buildings
    for (const auto& n : neutrals) {
        if (!is_capturable_tech_neutral(n.type) && n.capacity <= 0) continue;
        bool updated = false;
        for (auto& kn : known_neutrals) {
            if (dist2(kn.pos, n.pos) <= 4 && kn.type == n.type) {
                kn.last_seen_tick = static_cast<int>(tick);
                kn.capacity = n.capacity;
                updated = true;
                break;
            }
        }
        if (!updated) {
            known_neutrals.push_back({n.type, n.pos, n.capacity, static_cast<int>(tick)});
        }
    }
    // Prune captured/destroyed neutrals if currently visible and gone
    known_neutrals.erase(
        std::remove_if(known_neutrals.begin(), known_neutrals.end(), [&](const KnownNeutral& kn) {
            if (!cell_visible_now(kn.pos.x, kn.pos.y)) return false;
            for (const auto& n : neutrals) {
                if (dist2(n.pos, kn.pos) <= 4) return false;
            }
            return true;
        }),
        known_neutrals.end());

    // 4. Update enemy threats, known enemy buildings, and base under attack
    enemy_current_combat_power = 0;
    int vis_tanks = 0;
    int vis_inf = 0;
    base_under_attack = false;
    base_crisis = false;
    home_crisis = false;
    base_threat_power = 0;
    base_threat_pos = {-1, -1};
    int best_threat_d2 = std::numeric_limits<int>::max();
    bool core_building_close_threat = false;
    int home_threat_power = 0;

    for (const auto& e : enemies) {
        // Ignore rogue freed neutral slaves for strategic base threat unless right on our base
        bool is_rogue_slav = (e.type == "SLAV" && e.owner.empty());
        if (!is_rogue_slav) {
            last_enemy_seen = e.pos;
            last_enemy_seen_tick = static_cast<int>(tick);
        }

        bool is_bld = (e.category == "building" || e.category == "defense" ||
                       is_conyard(e.type) || is_refinery(e.type) || is_war_factory(e.type) ||
                       is_barracks(e.type) || is_power_building(e.type) ||
                       is_tech_building(e.type) || is_defense_building(e.type) ||
                       is_superweapon_building(e.type));

        if (is_bld) {
            bool is_def = (e.category == "defense" || is_defense_building(e.type));
            if (is_def && (e.type == "GTGCAN" || e.type == "ATESLA" || e.type == "TESLA" ||
                           e.type == "YAPSYT")) {
                enemy_heavy_def_seen_tick = static_cast<int>(tick);
            }
            if (is_superweapon_building(e.type)) {
                enemy_sw_seen_tick = static_cast<int>(tick);
                superweapons_enabled = true;
            }
            bool found = false;
            for (auto& kb : known_enemy_buildings) {
                if (dist2(kb.pos, e.pos) <= 4 && kb.type == e.type) {
                    kb.last_seen_tick = static_cast<int>(tick);
                    kb.last_hp = e.health;
                    kb.is_defense = is_def;
                    found = true;
                    break;
                }
            }
            if (!found && !is_wall_type(e.type)) {
                known_enemy_buildings.push_back(
                    {e.type, e.pos, static_cast<int>(tick), e.health, is_def});
            }
        } else {
            if (is_air_unit(e.type)) enemy_air_seen_tick = static_cast<int>(tick);
            if (e.type == "DESO") enemy_deso_seen_tick = static_cast<int>(tick);
            if (e.type == "DRON") enemy_drone_seen_tick = static_cast<int>(tick);
            if (e.category == "vehicle" && !is_harvester(e.type) && !is_mcv(e.type)) ++vis_tanks;
            if (e.category == "infantry" && e.type != "SLAV") ++vis_inf;
            if (!is_rogue_slav) enemy_current_combat_power += unit_power_value(e.type);

            // Check if threatening OUR ACTUAL BASE BUILDINGS or Slave Miners
            // (EXCLUDE captured forward neutral tech buildings like CAOILD/CAAIRP so a lone
            // enemy passing a midfield Oil Derrick NEVER triggers base_crisis!)
            int min_b_d2 = std::numeric_limits<int>::max();
            for (const auto& b : buildings) {
                if (is_capturable_tech_neutral(b.type)) continue;
                if (home_pos.valid() && dist2(b.pos, home_pos) > 625 && b.type != "YAREFN") continue;
                min_b_d2 = std::min(min_b_d2, dist2(e.pos, b.pos));
            }
            for (const auto& u : units) {
                if (u.type == "SMIN" || u.type == "PCV") {
                    min_b_d2 = std::min(min_b_d2, dist2(e.pos, u.pos));
                }
            }
            int alert_r2 = is_air_unit(e.type) ? 625 : 324;  // 25 tiles air, 18 tiles ground
            if (min_b_d2 <= alert_r2 && (!is_rogue_slav || min_b_d2 <= 100)) {
                base_under_attack = true;
                base_threat_power += unit_power_value(e.type);
                bool near_home_core = home_pos.valid() && dist2(e.pos, home_pos) <= 324;
                if (near_home_core && !is_rogue_slav) {
                    home_threat_power += unit_power_value(e.type);
                    if (min_b_d2 <= 121) core_building_close_threat = true;
                }
                if (min_b_d2 < best_threat_d2) {
                    best_threat_d2 = min_b_d2;
                    base_threat_pos = e.pos;
                }
            }
        }
    }

    if (base_under_attack && (base_threat_power >= 18 || core_building_close_threat)) {
        base_crisis = true;
    }
    if (home_threat_power >= 18 || core_building_close_threat) {
        home_crisis = true;
    }

    if (vis_tanks > enemy_max_tanks_seen) enemy_max_tanks_seen = vis_tanks;
    if (vis_inf >= 5) enemy_inf_mass_seen_tick = static_cast<int>(tick);

    // Prune destroyed enemy buildings when their tile is visible now
    known_enemy_buildings.erase(
        std::remove_if(known_enemy_buildings.begin(), known_enemy_buildings.end(),
                       [&](const KnownEnemyBuilding& kb) {
                           if (!cell_visible_now(kb.pos.x, kb.pos.y)) return false;
                           for (const auto& e : enemies) {
                               if (dist2(e.pos, kb.pos) <= 4) return false;
                           }
                           return true;
                       }),
        known_enemy_buildings.end());

    // Update enemy_base_est from known enemy buildings
    if (!known_enemy_buildings.empty()) {
        enemy_base_confirmed = true;
        // Prefer ConYard, then War Factory, then Superweapon, then Refinery, then centroid
        int best_pri = -1;
        Pos best_p = known_enemy_buildings[0].pos;
        for (const auto& kb : known_enemy_buildings) {
            int pri = 1;
            if (is_conyard(kb.type)) pri = 100;
            else if (is_superweapon_building(kb.type)) pri = 80;
            else if (is_war_factory(kb.type)) pri = 70;
            else if (is_refinery(kb.type)) pri = 50;
            else if (is_power_building(kb.type)) pri = 40;
            else if (is_tech_building(kb.type)) pri = 45;
            else if (is_barracks(kb.type)) pri = 35;
            else if (kb.is_defense) pri = 20;
            if (pri > best_pri) {
                best_pri = pri;
                best_p = kb.pos;
            }
        }
        enemy_base_est = best_p;
    } else {
        enemy_base_confirmed = false;
        // Pick the stalest unvisited scout target as our current search target
        int oldest = std::numeric_limits<int>::max();
        for (std::size_t i = 0; i < scout_targets.size(); ++i) {
            if (scout_visited_tick[i] < oldest) {
                oldest = scout_visited_tick[i];
                enemy_base_est = scout_targets[i];
            }
        }
    }
}

void WorldState::update(const ra_arena::Value& view, const ra_arena::TerrainGrid& grid) {
    tick = view["tick"].integer(0);
    frame = view["frame"].integer(0);
    max_orders = static_cast<int>(std::clamp<std::int64_t>(view["maxOrdersPerStep"].integer(128), 1, 128));

    const auto& r = view["rally"];
    if (r.is_array() && r.size() >= 2) {
        rally.x = static_cast<int>(r[0].integer(64));
        rally.y = static_cast<int>(r[1].integer(64));
    }

    const auto& eco = view["economy"];
    has_economy = !eco.is_null();
    if (has_economy) {
        credits = static_cast<int>(eco["credits"].integer(0));
        power_output = static_cast<int>(eco["powerOutput"].integer(0));
        power_drain = static_cast<int>(eco["powerDrain"].integer(0));
        if (initial_credits < 0) initial_credits = credits;
    }

    parse_players(view);

    // Parse own units
    units.clear();
    unit_idx.clear();
    for (const auto& u : view["units"].array()) {
        UnitInfo ui;
        ui.id = std::string(u["id"].string());
        ui.type = std::string(u["type"].string());
        ui.category = std::string(u["category"].string());
        ui.mode = std::string(u["mode"].string());
        ui.pos.x = static_cast<int>(u["x"].integer(-1));
        ui.pos.y = static_cast<int>(u["y"].integer(-1));
        ui.health = static_cast<int>(u["health"].integer(100));
        ui.cargo = static_cast<int>(u["cargo"].integer(-1));
        ui.veterancy = static_cast<int>(u["veterancy"].integer(0));
        for (const auto& c : u["capabilities"].array()) {
            ui.caps |= cap_bit(c.string());
        }
        unit_idx[ui.id] = static_cast<int>(units.size());
        units.push_back(std::move(ui));
    }
    if (initial_combat_units < 0) {
        int c = 0;
        for (const auto& u : units) {
            if (!is_mcv(u.type) && !is_harvester(u.type) && u.type != "SLAV") ++c;
        }
        initial_combat_units = c;
    }

    // Parse own buildings
    buildings.clear();
    bld_idx.clear();
    for (const auto& b : view["buildings"].array()) {
        BuildingInfo bi;
        bi.id = std::string(b["id"].string());
        bi.type = std::string(b["type"].string());
        bi.category = std::string(b["category"].string());
        bi.pos.x = static_cast<int>(b["x"].integer(-1));
        bi.pos.y = static_cast<int>(b["y"].integer(-1));
        bi.health = static_cast<int>(b["health"].integer(100));
        bi.occupants = static_cast<int>(b["occupants"].integer(-1));
        bi.capacity = static_cast<int>(b["capacity"].integer(-1));
        for (const auto& c : b["capabilities"].array()) {
            bi.caps |= cap_bit(c.string());
        }
        bld_idx[bi.id] = static_cast<int>(buildings.size());
        buildings.push_back(std::move(bi));
    }

    // Parse enemies
    enemies.clear();
    enemy_idx.clear();
    for (const auto& e : view["enemies"].array()) {
        EnemyInfo ei;
        ei.id = std::string(e["id"].string());
        ei.type = std::string(e["type"].string());
        ei.category = std::string(e["category"].string());
        ei.owner = std::string(e["owner"].string());
        ei.pos.x = static_cast<int>(e["x"].integer(-1));
        ei.pos.y = static_cast<int>(e["y"].integer(-1));
        ei.health = static_cast<int>(e["health"].integer(100));
        ei.capacity = static_cast<int>(e["capacity"].integer(-1));
        enemy_idx[ei.id] = static_cast<int>(enemies.size());
        enemies.push_back(std::move(ei));
    }

    // Parse neutrals
    neutrals.clear();
    neutral_idx.clear();
    for (const auto& n : view["neutralBuildings"].array()) {
        NeutralInfo ni;
        ni.id = std::string(n["id"].string());
        ni.type = std::string(n["type"].string());
        ni.pos.x = static_cast<int>(n["x"].integer(-1));
        ni.pos.y = static_cast<int>(n["y"].integer(-1));
        ni.health = static_cast<int>(n["health"].integer(100));
        ni.occupants = static_cast<int>(n["occupants"].integer(-1));
        ni.capacity = static_cast<int>(n["capacity"].integer(-1));
        neutral_idx[ni.id] = static_cast<int>(neutrals.size());
        neutrals.push_back(std::move(ni));
    }

    // Parse production
    production.clear();
    for (const auto& p : view["production"].array()) {
        ProdInfo pi;
        pi.category = std::string(p["category"].string());
        pi.type = std::string(p["type"].string());
        pi.state = std::string(p["state"].string());
        pi.progress = static_cast<int>(p["progress"].integer(0));
        pi.queued = static_cast<int>(p["queued"].integer(0));
        production.push_back(std::move(pi));
    }

    // Parse superweapons
    superweapons.clear();
    for (const auto& s : view["superweapons"].array()) {
        SWInfo si;
        si.type = std::string(s["type"].string());
        si.target = std::string(s["target"].string());
        superweapons.push_back(std::move(si));
    }

    // Parse actions
    actions.clear();
    actions_by_unit.clear();
    actions_by_kind.clear();
    for (const auto& a : view["actions"].array()) {
        ActionInfo ai;
        ai.id = std::string(a["id"].string());
        ai.kind = std::string(a["kind"].string());
        ai.unit = std::string(a["unit"].string());
        ai.type = std::string(a["type"].string());
        ai.category = std::string(a["category"].string());
        ai.target = std::string(a["target"].string());
        ai.pos.x = static_cast<int>(a["x"].integer(-1));
        ai.pos.y = static_cast<int>(a["y"].integer(-1));
        int idx = static_cast<int>(actions.size());
        if (!ai.unit.empty()) actions_by_unit[ai.unit].push_back(idx);
        actions_by_kind[ai.kind].push_back(idx);
        actions.push_back(std::move(ai));
    }

    parse_terrain(view, grid);
    update_ore_patches();
    update_intel();
}

Pos WorldState::nearest_shroud_frontier(Pos from, Pos desired, bool is_air) const {
    const auto& pool = is_air ? coarse_explored : coarse_passable;
    if (pool.empty()) return rally;

    Pos best = rally;
    double best_score = 1e18;
    const double base_d = dist(from, desired);

    for (const Pos& p : pool) {
        if (!is_air && blocked_flags[p.y * kMapSize + p.x]) continue;
        double d_goal = dist(p, desired);
        double d_self = dist(p, from);
        // Slightly prefer cells that make meaningful progress beyond current position
        double score = d_goal;
        if (d_self < 3.0 && d_goal > 6.0) score += 12.0;
        // Bonus if adjacent to unexplored shroud when goal is in shroud
        if (!cell_explored(desired.x, desired.y)) {
            bool near_shroud = false;
            static constexpr int kDx[4] = {3, -3, 0, 0};
            static constexpr int kDy[4] = {0, 0, 3, -3};
            for (int k = 0; k < 4; ++k) {
                int nx = p.x + kDx[k], ny = p.y + kDy[k];
                if (nx >= 0 && nx < kMapSize && ny >= 0 && ny < kMapSize && !cell_explored(nx, ny)) {
                    near_shroud = true;
                    break;
                }
            }
            if (near_shroud && d_goal < base_d + 15.0) score -= 3.5;
        }
        if (score < best_score) {
            best_score = score;
            best = p;
        }
    }
    return best;
}

Pos WorldState::safe_nav_cell(Pos from, Pos desired, bool is_air) const {
    if (!desired.valid()) return rally;
    if (desired == rally) return rally;
    // If desired cell is explored and valid for this movement domain, go straight there!
    if (cell_explored(desired.x, desired.y)) {
        if (is_air) return desired;
        if (cell_passable_ground(desired.x, desired.y)) return desired;
        // Search tiny 5x5 neighborhood around desired for a passable explored cell
        int best_d2 = 1000;
        Pos best{-1, -1};
        for (int dy = -3; dy <= 3; ++dy) {
            for (int dx = -3; dx <= 3; ++dx) {
                int nx = desired.x + dx, ny = desired.y + dy;
                if (cell_passable_ground(nx, ny)) {
                    int d2 = dx * dx + dy * dy;
                    if (d2 < best_d2) {
                        best_d2 = d2;
                        best = {nx, ny};
                    }
                }
            }
        }
        if (best.valid()) return best;
    }

    // If desired is in shroud, advance via nearest explored frontier (100% guaranteed on-map!).
    // Also check if `rally` itself is closer to `desired` than our explored frontier!
    Pos frontier = nearest_shroud_frontier(from, desired, is_air);
    if (dist2(rally, desired) + 64 < dist2(frontier, desired) && dist2(from, rally) > 49) {
        return rally;
    }
    return frontier;
}

Pos WorldState::visible_step_cell(Pos from, Pos desired) const {
    if (current_terrain_passable.empty()) return {-1, -1};
    Pos best{-1, -1};
    double best_score = 1e18;
    for (const Pos& p : current_terrain_passable) {
        if (p == from) continue;
        double d_goal = dist(p, desired);
        double d_self = dist(p, from);
        if (d_self > 12.0) continue;
        double score = d_goal + 0.1 * d_self;
        if (score < best_score) {
            best_score = score;
            best = p;
        }
    }
    return best;
}

Pos WorldState::nearest_visible_cell(Pos desired, int max_radius) const {
    if (!desired.valid()) return {-1, -1};
    if (cell_visible_now(desired.x, desired.y)) return desired;
    Pos best{-1, -1};
    int best_d2 = max_radius * max_radius + 1;
    for (int dy = -max_radius; dy <= max_radius; ++dy) {
        for (int dx = -max_radius; dx <= max_radius; ++dx) {
            int nx = desired.x + dx;
            int ny = desired.y + dy;
            if (!cell_visible_now(nx, ny)) continue;
            int d2 = dx * dx + dy * dy;
            if (d2 < best_d2) {
                best_d2 = d2;
                best = {nx, ny};
            }
        }
    }
    return best;
}

Pos WorldState::pick_visible_shroud_frontier(Pos desired) const {
    Pos best_frontier{-1, -1};
    double best_frontier_sc = 1e18;
    Pos best_any{-1, -1};
    double best_any_sc = 1e18;
    Pos ref = desired.valid() ? desired : rally;

    for (const Pos& p : coarse_explored) {
        if (!cell_visible_now(p.x, p.y)) continue;
        double d = dist(p, ref);
        if (d < best_any_sc) {
            best_any_sc = d;
            best_any = p;
        }
        bool near_shroud = false;
        static constexpr int kDx[4] = {4, -4, 0, 0};
        static constexpr int kDy[4] = {0, 0, 4, -4};
        for (int k = 0; k < 4; ++k) {
            int nx = p.x + kDx[k];
            int ny = p.y + kDy[k];
            if (nx >= 2 && nx < kMapSize - 2 && ny >= 2 && ny < kMapSize - 2 &&
                !cell_explored(nx, ny)) {
                near_shroud = true;
                break;
            }
        }
        if (near_shroud && d < best_frontier_sc) {
            best_frontier_sc = d;
            best_frontier = p;
        }
    }
    if (best_frontier.valid()) return best_frontier;
    if (best_any.valid()) return best_any;
    for (const Pos& p : current_terrain_passable) {
        if (cell_visible_now(p.x, p.y)) return p;
    }
    return {-1, -1};
}

bool WorldState::is_inside_friendly_war_factory(const UnitInfo& u) const {
    if (is_air_unit(u.type) || u.category == "infantry" || is_infantry_type(u.type)) return false;
    for (const auto& b : buildings) {
        if (!is_war_factory(b.type)) continue;
        // Vehicles spawn at (wx+2, wy+1) and roll out east to (wx+4..wx+5, wy+1).
        // Never issue orders while inside [wx-1..wx+3, wy-1..wy+2] or rollout cancels!
        if (u.pos.x >= b.pos.x - 1 && u.pos.x <= b.pos.x + 3 &&
            u.pos.y >= b.pos.y - 1 && u.pos.y <= b.pos.y + 2) {
            return true;
        }
    }
    return false;
}

int WorldState::count_unit(std::string_view type) const {
    int n = 0;
    for (const auto& u : units)
        if (u.type == type) ++n;
    return n;
}

int WorldState::count_building(std::string_view type) const {
    int n = 0;
    for (const auto& b : buildings)
        if (b.type == type) ++n;
    return n;
}

int WorldState::count_harvesters_total() const {
    return count_unit("SMIN") + count_building("YAREFN");
}

int WorldState::count_slaves() const {
    return count_unit("SLAV");
}

int WorldState::count_open_cells_around(Pos p, int radius) const {
    int open = 0;
    for (int dy = -radius; dy <= radius; ++dy) {
        for (int dx = -radius; dx <= radius; ++dx) {
            if (dx == 0 && dy == 0) continue;
            int nx = p.x + dx;
            int ny = p.y + dy;
            if (!cell_passable_ground(nx, ny)) continue;
            bool bld_hit = false;
            for (const auto& b : buildings) {
                if (cheb(b.pos, {nx, ny}) <= 1) {
                    bld_hit = true;
                    break;
                }
            }
            if (!bld_hit) ++open;
        }
    }
    return open;
}

bool WorldState::near_any_enemy(Pos p, int radius) const {
    int r2 = radius * radius;
    for (const auto& e : enemies) {
        if (e.type == "SLAV") continue;
        if (dist2(p, e.pos) <= r2) return true;
    }
    for (const auto& kb : known_enemy_buildings) {
        if (dist2(p, kb.pos) <= r2) return true;
    }
    return false;
}

bool WorldState::is_in_production(std::string_view type) const {
    for (const auto& p : production)
        if (p.type == type) return true;
    return false;
}

bool WorldState::is_lane_busy(std::string_view lane) const {
    for (const auto& p : production)
        if (p.category == lane) return true;
    return false;
}

bool WorldState::is_lane_ready(std::string_view lane) const {
    for (const auto& p : production)
        if (p.category == lane && p.state == "ready") return true;
    return false;
}

int WorldState::own_combat_power() const {
    int p = 0;
    for (const auto& u : units) {
        if (is_mcv(u.type) || is_harvester(u.type) || u.type == "SLAV" || is_engineer(u.type)) continue;
        p += unit_power_value(u.type);
    }
    return p;
}

int WorldState::own_ground_combat_count() const {
    int n = 0;
    for (const auto& u : units) {
        if (is_mcv(u.type) || is_harvester(u.type) || u.type == "SLAV" || is_engineer(u.type) ||
            is_air_unit(u.type)) {
            continue;
        }
        ++n;
    }
    return n;
}

int WorldState::own_disc_count() const {
    return count_unit("DISK");
}

const ActionInfo* WorldState::find_unit_action(const std::string& uid, std::string_view kind) const {
    auto it = actions_by_unit.find(uid);
    if (it == actions_by_unit.end()) return nullptr;
    for (int idx : it->second) {
        if (actions[idx].kind == kind) return &actions[idx];
    }
    return nullptr;
}

const ActionInfo* WorldState::find_unit_attack_target(const std::string& uid,
                                                     const std::string& target_id) const {
    auto it = actions_by_unit.find(uid);
    if (it == actions_by_unit.end()) return nullptr;
    for (int idx : it->second) {
        const auto& a = actions[idx];
        if (a.kind == "attack" && a.target == target_id) return &a;
    }
    return nullptr;
}

const ActionInfo* WorldState::find_produce_action(std::string_view type,
                                                  std::string_view lane) const {
    auto it = actions_by_kind.find("produce");
    if (it == actions_by_kind.end()) return nullptr;
    for (int idx : it->second) {
        const auto& a = actions[idx];
        if (a.type == type && (lane.empty() || a.category == lane)) return &a;
    }
    return nullptr;
}

}  // namespace overmind
