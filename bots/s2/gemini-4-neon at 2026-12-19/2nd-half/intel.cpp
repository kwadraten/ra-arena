#include "bot.hpp"

#include <cctype>
#include <initializer_list>

namespace kb {
namespace {

std::string lower_ascii(std::string_view s) {
    std::string out(s);
    for (char& c : out) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    return out;
}

bool type_in(std::string_view t, std::initializer_list<std::string_view> list) {
    for (std::string_view v : list) {
        if (t == v) return true;
    }
    return false;
}

bool enemy_is_building(const UnitInfo& e) {
    return e.category == "building" || is_building_type(e.type);
}

bool memory_is_building(const RememberedEnemy& m) {
    return m.is_building || m.category == "building" || is_building_type(m.type);
}

UnitInfo parse_unit(const Value& v) {
    UnitInfo info;
    info.id = std::string(v["id"].string());
    info.type = std::string(v["type"].string());
    info.category = std::string(v["category"].string());
    info.mode = std::string(v["mode"].string());
    info.owner = std::string(v["owner"].string());
    info.x = static_cast<int>(v["x"].integer(0));
    info.y = static_cast<int>(v["y"].integer(0));
    info.health = static_cast<int>(v["health"].integer(100));
    info.cargo = static_cast<int>(v["cargo"].integer(0));
    info.occupants = static_cast<int>(v["occupants"].integer(0));
    info.capacity = static_cast<int>(v["capacity"].integer(0));
    info.veterancy = static_cast<int>(v["veterancy"].integer(0));
    for (const auto& c : v["capabilities"].array()) {
        const std::string_view cap = c.string();
        if (cap == "move") info.can_move = true;
        else if (cap == "attack_move") info.can_attack_move = true;
        else if (cap == "march") info.can_march = true;
        else if (cap == "attack_march") info.can_attack_march = true;
        else if (cap == "guard") info.can_guard = true;
        else if (cap == "guard_cell") info.can_guard_cell = true;
        else if (cap == "stop") info.can_stop = true;
        else if (cap == "scatter") info.can_scatter = true;
        else if (cap == "enter") info.can_enter = true;
        else if (cap == "garrison") info.can_garrison = true;
        else if (cap == "move_target") info.can_move_target = true;
        else if (cap == "attack_move_target") info.can_attack_move_target = true;
        else if (cap == "plant_c4") info.can_plant_c4 = true;
    }
    return info;
}

void clear_tick_state(BotState& st) {
    st.units.clear();
    st.buildings.clear();
    st.enemies.clear();
    st.neutrals.clear();
    st.actions.clear();
    st.production.clear();

    st.act_deploy.clear();
    st.act_place.clear();
    st.act_produce.clear();
    st.act_attack.clear();
    st.act_attack_move.clear();
    st.act_move.clear();
    st.act_harvest.clear();
    st.act_capture.clear();
    st.act_repair.clear();
    st.act_board.clear();
    st.act_unload.clear();
    st.act_sell.clear();
    st.act_hold.clear();
    st.act_resume.clear();
    st.act_cancel.clear();

    st.bld_count.clear();
    st.unit_count.clear();
    st.prod_active.clear();
    st.prod_type.clear();
    st.prod_state.clear();
    st.offered_produce.clear();
    st.unit_idx_by_id.clear();
    st.bld_idx_by_id.clear();
    st.enemy_idx_by_id.clear();
    st.ready_superweapons.clear();
    st.oil_derricks_owned = 0;
}

void parse_roster(BotState& st, const Value& view) {
    for (const auto& v : view["units"].array()) {
        UnitInfo u = parse_unit(v);
        const int idx = static_cast<int>(st.units.size());
        st.unit_count[u.type] += 1;
        st.unit_idx_by_id[u.id] = idx;
        st.units.push_back(std::move(u));
    }
    for (const auto& v : view["buildings"].array()) {
        UnitInfo b = parse_unit(v);
        const int idx = static_cast<int>(st.buildings.size());
        st.bld_count[b.type] += 1;
        if (b.type == "CAOILD") st.oil_derricks_owned += 1;
        st.bld_idx_by_id[b.id] = idx;
        st.buildings.push_back(std::move(b));
    }
    for (const auto& v : view["enemies"].array()) {
        UnitInfo e = parse_unit(v);
        const int idx = static_cast<int>(st.enemies.size());
        st.enemy_idx_by_id[e.id] = idx;
        st.enemies.push_back(std::move(e));
    }
    for (const auto& v : view["neutralBuildings"].array()) {
        st.neutrals.push_back(parse_unit(v));
    }
}

void parse_production(BotState& st, const Value& view) {
    for (const auto& v : view["production"].array()) {
        ProdInfo p;
        p.category = std::string(v["category"].string());
        p.type = std::string(v["type"].string());
        p.state = std::string(v["state"].string());
        p.progress = static_cast<int>(v["progress"].integer(0));
        p.queued = static_cast<int>(v["queued"].integer(0));
        const bool active = p.state == "ready" || p.state == "building" ||
                            p.state == "paused" || p.state == "queued";
        if (!p.category.empty() && active) {
            st.prod_active[p.category] = true;
            st.prod_type[p.category] = p.type;
            st.prod_state[p.category] = p.state;
        }
        st.production.push_back(std::move(p));
    }
}

void parse_actions(BotState& st, const Value& view) {
    for (const auto& v : view["actions"].array()) {
        ActionInfo a;
        a.id = std::string(v["id"].string());
        a.kind = std::string(v["kind"].string());
        a.unit = std::string(v["unit"].string());
        a.type = std::string(v["type"].string());
        a.category = std::string(v["category"].string());
        a.target = std::string(v["target"].string());
        a.x = static_cast<int>(v["x"].integer(-1));
        a.y = static_cast<int>(v["y"].integer(-1));
        const int idx = static_cast<int>(st.actions.size());
        if (a.kind == "deploy") st.act_deploy.push_back(idx);
        else if (a.kind == "place") st.act_place.push_back(idx);
        else if (a.kind == "produce") st.act_produce.push_back(idx);
        else if (a.kind == "attack") st.act_attack.push_back(idx);
        else if (a.kind == "attack_move") st.act_attack_move.push_back(idx);
        else if (a.kind == "move") st.act_move.push_back(idx);
        else if (a.kind == "harvest") st.act_harvest.push_back(idx);
        else if (a.kind == "capture") st.act_capture.push_back(idx);
        else if (a.kind == "repair") st.act_repair.push_back(idx);
        else if (a.kind == "board") st.act_board.push_back(idx);
        else if (a.kind == "unload") st.act_unload.push_back(idx);
        else if (a.kind == "sell") st.act_sell.push_back(idx);
        else if (a.kind == "hold") st.act_hold.push_back(idx);
        else if (a.kind == "resume") st.act_resume.push_back(idx);
        else if (a.kind == "cancel") st.act_cancel.push_back(idx);
        if (a.kind == "produce" && !a.type.empty()) {
            st.offered_produce.insert(a.type);
        }
        st.actions.push_back(std::move(a));
    }
}

void parse_superweapons(BotState& st, const Value& view) {
    for (const auto& v : view["superweapons"].array()) {
        st.ready_superweapons.emplace_back(std::string(v["type"].string()),
                                           std::string(v["target"].string()));
    }
}

const Point kXmp32Spawns[] = {
    {39, 82}, {88, 34}, {151, 119}, {87, 157},
    {50, 121}, {119, 152}, {146, 76}, {120, 83}
};

const Point kEgyptSpawns[] = {
    {22, 72}, {41, 91}, {62, 111}, {72, 22}, {91, 41}, {111, 61}
};

const Point kEgyptPyramids[] = {
    {36, 61}, {72, 96}, {60, 31}, {104, 73}
};

const Point kTsunamiSpawns[] = {
    {56, 99}, {100, 58}, {134, 98}, {106, 141}
};

const Point kTsunamiOils[] = {
    {50, 106}, {51, 109}, {86, 49}, {84, 52},
    {143, 93}, {145, 96}, {100, 149}, {83, 136}
};

const Point kTsunamiWaterRallies[] = {
    {96, 96}, {73, 76}, {120, 73}, {101, 114}
};

const Point kMp10Spawns[] = {
    {125, 81}, {84, 40}, {44, 87}, {80, 124}
};

const Point kMp10Oils[] = {
    {72, 73}, {78, 72}, {71, 79}, {90, 96},
    {96, 95}, {97, 90}, {112, 51}, {56, 116}
};

const Point kMp10WaterRallies[] = {
    {99, 74}, {75, 96}, {92, 58}, {71, 110}
};

int closest_index(const Point* pts, int count, int x, int y) {
    int best = 0;
    int best_d2 = std::numeric_limits<int>::max();
    for (int i = 0; i < count; ++i) {
        const int d2 = dist2(pts[i].x, pts[i].y, x, y);
        if (d2 < best_d2) {
            best_d2 = d2;
            best = i;
        }
    }
    return best;
}

void set_spawn_candidates(BotState& st, const Point* spawns, int count,
                          int own_idx, int first_idx, int second_idx) {
    st.candidate_enemy_spawns.clear();
    auto add = [&](int idx) {
        if (idx < 0 || idx >= count || idx == own_idx) return;
        const Point p = spawns[idx];
        for (const Point& existing : st.candidate_enemy_spawns) {
            if (existing.x == p.x && existing.y == p.y) return;
        }
        st.candidate_enemy_spawns.push_back(p);
    };
    add(first_idx);
    add(second_idx);
    std::vector<int> rest;
    rest.reserve(static_cast<std::size_t>(count));
    for (int i = 0; i < count; ++i) {
        if (i == own_idx || i == first_idx || i == second_idx) continue;
        rest.push_back(i);
    }
    std::sort(rest.begin(), rest.end(), [&](int a, int b) {
        const int da = dist2(spawns[a].x, spawns[a].y, st.home.x, st.home.y);
        const int db = dist2(spawns[b].x, spawns[b].y, st.home.x, st.home.y);
        if (da != db) return da < db;
        return a < b;
    });
    for (int idx : rest) add(idx);
}

void load_map_geometry(BotState& st, int map_id) {
    st.known_oils.clear();
    st.known_pyramids.clear();
    st.water_rally_points.clear();

    if (map_id == 0) {
        st.map_width = 200;
        st.map_height = 200;
        st.iso_w = 90;
        st.iso_h = 110;
        st.diag_s_min = 104;
        st.diag_s_max = 276;
        st.diag_d_min = -80;
        st.diag_d_max = 80;
        const int own = closest_index(kXmp32Spawns, 8, st.home.x, st.home.y);
        int first = 0;
        int second = -1;
        if (own == 0) {
            first = 1;
            second = 6;
        } else if (own == 1 || own == 6) {
            first = 0;
        } else {
            static const int partner[8] = {1, 0, 3, 2, 5, 4, 0, 6};
            first = partner[own];
        }
        set_spawn_candidates(st, kXmp32Spawns, 8, own, first, second);
        return;
    }

    if (map_id == 1) {
        st.map_width = 132;
        st.map_height = 132;
        st.iso_w = 65;
        st.iso_h = 67;
        st.diag_s_min = 76;
        st.diag_s_max = 184;
        st.diag_d_min = -58;
        st.diag_d_max = 58;
        const int own = closest_index(kEgyptSpawns, 6, st.home.x, st.home.y);
        int first = 0;
        int second = -1;
        if (own == 0) {
            first = 1;
            second = 4;
        } else if (own == 1) {
            first = 0;
            second = 4;
        } else if (own == 4) {
            first = 1;
        } else {
            static const int partner[6] = {1, 0, 3, 2, 1, 4};
            first = partner[own];
        }
        set_spawn_candidates(st, kEgyptSpawns, 6, own, first, second);
        st.known_pyramids.assign(kEgyptPyramids, kEgyptPyramids + 4);
        return;
    }

    if (map_id == 2) {
        st.map_width = 193;
        st.map_height = 193;
        st.iso_w = 94;
        st.iso_h = 99;
        st.diag_s_min = 107;
        st.diag_s_max = 277;
        st.diag_d_min = -87;
        st.diag_d_max = 87;
        st.is_island_map = true;
        const int own = closest_index(kTsunamiSpawns, 4, st.home.x, st.home.y);
        int first = 0;
        int second = -1;
        if (own == 0) {
            first = 1;
            second = 2;
        } else if (own == 1) {
            first = 0;
            second = 2;
        } else if (own == 2) {
            first = 3;
        } else {
            first = 2;
        }
        set_spawn_candidates(st, kTsunamiSpawns, 4, own, first, second);
        st.known_oils.assign(kTsunamiOils, kTsunamiOils + 8);
        st.water_rally_points.assign(kTsunamiWaterRallies, kTsunamiWaterRallies + 4);
        return;
    }

    if (map_id == 3) {
        st.map_width = 164;
        st.map_height = 164;
        st.iso_w = 79;
        st.iso_h = 85;
        st.diag_s_min = 90;
        st.diag_s_max = 234;
        st.diag_d_min = -72;
        st.diag_d_max = 72;
        st.is_island_map = true;
        const int own = closest_index(kMp10Spawns, 4, st.home.x, st.home.y);
        int first = 0;
        int second = -1;
        if (own == 0) {
            first = 1;
            second = 2;
        } else if (own == 1) {
            first = 0;
            second = 2;
        } else if (own == 2) {
            first = 3;
        } else {
            first = 2;
        }
        set_spawn_candidates(st, kMp10Spawns, 4, own, first, second);
        st.known_oils.assign(kMp10Oils, kMp10Oils + 8);
        st.water_rally_points.assign(kMp10WaterRallies, kMp10WaterRallies + 4);
    }
}

void init_map_knowledge(BotState& st) {
    st.candidate_enemy_spawns.clear();
    st.known_oils.clear();
    st.known_pyramids.clear();
    st.water_rally_points.clear();

    const std::string lower = lower_ascii(st.map_name);
    int map_id = -1;
    if (lower.find("xmp32s8") != std::string::npos) map_id = 0;
    else if (lower.find("tourofegypt") != std::string::npos) map_id = 1;
    else if (lower.find("xtsunami") != std::string::npos) map_id = 2;
    else if (lower.find("xmp10s4") != std::string::npos) map_id = 3;

    if (map_id < 0) {
        struct MapDef {
            const Point* spawns;
            int count;
        };
        static const MapDef maps[] = {
            {kXmp32Spawns, 8},
            {kEgyptSpawns, 6},
            {kTsunamiSpawns, 4},
            {kMp10Spawns, 4}
        };
        int best_d2 = std::numeric_limits<int>::max();
        int best_map = -1;
        for (int m = 0; m < 4; ++m) {
            for (int i = 0; i < maps[m].count; ++i) {
                const int d2 = dist2(st.home.x, st.home.y, maps[m].spawns[i].x, maps[m].spawns[i].y);
                if (d2 < best_d2) {
                    best_d2 = d2;
                    best_map = m;
                }
            }
        }
        if (best_map >= 0 && best_d2 <= 25) {
            map_id = best_map;
        }
    }

    if (map_id >= 0) {
        load_map_geometry(st, map_id);
        return;
    }

    st.candidate_enemy_spawns.push_back(st.rally);
    st.candidate_enemy_spawns.push_back(Point{st.map_width - st.home.x, st.map_height - st.home.y});
}

void update_terrain(BotState& st, const Value& view, const TerrainGrid& grid) {
    for (std::uint32_t s : grid.samples()) {
        const int x = static_cast<int>(s % 512u);
        const int y = static_cast<int>(s / 512u);
        if (x < 0 || y < 0 || x >= BotState::kGridDim || y >= BotState::kGridDim) continue;
        const int kind = grid.kind_at(x, y);
        if (kind < 0) continue;
        const int idx = y * BotState::kGridDim + x;
        st.terrain_kind[static_cast<std::size_t>(idx)] = static_cast<int8_t>(kind);
        if (kind == 5) {
            const uint8_t ore = (grid.gems_at(x, y) == 1) ? 2 : 1;
            if (st.ore_grid[static_cast<std::size_t>(idx)] == 0) {
                ++st.total_ore_seen;
            }
            st.ore_grid[static_cast<std::size_t>(idx)] = ore;
            if (st.home.valid()) {
                const int d2 = dist2(x, y, st.home.x, st.home.y);
                if (!st.nearest_ore.valid() ||
                    d2 < dist2(st.nearest_ore.x, st.nearest_ore.y, st.home.x, st.home.y)) {
                    st.nearest_ore = Point{x, y};
                }
            } else if (!st.nearest_ore.valid()) {
                st.nearest_ore = Point{x, y};
            }
        }
    }

    const auto& rows = view["exploredTerrain"].array();
    if (!rows.empty()) {
        st.has_explored_terrain = true;
        if (st.tick < 5 || st.tick % 4 == 0) {
            for (const auto& row : rows) {
                const int ry = static_cast<int>(row["y"].integer(-1));
                const int rx = static_cast<int>(row["x"].integer(-1));
                if (ry < 0 || ry >= BotState::kGridDim || rx >= BotState::kGridDim) continue;
                const std::string_view cells = row["cells"].string();
                for (std::size_t i = 0; i < cells.size(); ++i) {
                    const int x = rx + static_cast<int>(i);
                    if (x < 0) continue;
                    if (x >= BotState::kGridDim) break;
                    const ra_arena::ExploredCell cell =
                        ra_arena::decode_explored_cell(cells[i]);
                    if (cell.kind >= 0 && cell.kind <= 11) {
                        st.terrain_kind[static_cast<std::size_t>(ry * BotState::kGridDim + x)] =
                            static_cast<int8_t>(cell.kind);
                    }
                }
            }
        }
    }
}

std::string classify_country(std::string_view country) {
    const std::string c = lower_ascii(country);
    if (c.empty()) return {};
    if (c.find("yuri") != std::string::npos) return "yuri";
    if (c.find("soviet") != std::string::npos || c.find("russ") != std::string::npos ||
        c.find("iraq") != std::string::npos || c.find("arab") != std::string::npos ||
        c.find("africa") != std::string::npos || c.find("libya") != std::string::npos ||
        c.find("confed") != std::string::npos || c.find("cuba") != std::string::npos) {
        return "soviet";
    }
    if (c.find("all") != std::string::npos || c.find("america") != std::string::npos ||
        c.find("korea") != std::string::npos || c.find("french") != std::string::npos ||
        c.find("german") != std::string::npos || c.find("brit") != std::string::npos) {
        return "allies";
    }
    return {};
}

std::string classify_enemy_type(std::string_view t) {
    if (t.empty()) return {};
    if (t == "NAPSIS") return "yuri";
    if (t.starts_with("YA") || type_in(t, {"SMIN", "YTNK", "LTNK", "BSUB", "YURI", "YURIPR",
                                           "INIT", "BRUTE", "DISK", "MIND", "PCV", "VIRUS",
                                           "YHVR"})) {
        return "yuri";
    }
    if (t.starts_with("NA") || type_in(t, {"HTNK", "HTK", "APOC", "E2", "HARV", "SUB",
                                           "DRED", "DESO", "V3", "ZEP", "SMCV", "FLAKT",
                                           "SHK", "DOG", "SQD", "SAPC"})) {
        return "soviet";
    }
    if (t.starts_with("GA") || type_in(t, {"MTNK", "MGTK", "SREF", "E1", "CMIN", "DEST",
                                           "BEAG", "ORCA", "FV", "GGI", "ADOG", "TANY",
                                           "GHOST", "JUMPJET", "SHAD", "HORNET", "CARRIER",
                                           "DLPH", "AEGIS", "LCRF", "AMCV", "SNIPE", "SPY"})) {
        return "allies";
    }
    return {};
}

void update_enemy_intel(BotState& st, const Value& view) {
    for (const auto& p : view["players"].array()) {
        if (p["own"].boolean(false)) continue;
        std::string faction = classify_country(p["country"].string());
        if (!faction.empty()) {
            st.enemy_faction = std::move(faction);
            break;
        }
    }

    st.enemy_inf_seen_near_home = 0;
    st.enemy_eng_seen_near_home = 0;
    st.enemy_tank_seen = 0;
    if (!st.enemies.empty()) st.last_enemy_seen_frame = st.frame;

    int enemy_inf_total = 0;
    int enemy_air_units = 0;

    for (const auto& e : st.enemies) {
        if (st.enemy_faction.empty()) {
            std::string faction = classify_enemy_type(e.type);
            if (!faction.empty()) st.enemy_faction = std::move(faction);
        }
        // Only flag enemy_has_air when enemy actually fields real combat aircraft or Carriers!
        // Never waste 2000-3800 credits on Patriots/IFVs just because enemy built GAAIRC (for radar/tech) or 1 scout!
        if (type_in(e.type, {"BEAG", "ORCA", "ZEP", "SCHP", "DISK", "HORNET", "CARRIER"})) {
            st.enemy_has_air = true;
            ++enemy_air_units;
        } else if (e.type == "JUMPJET") {
            ++enemy_air_units;
            if (enemy_air_units >= 2) st.enemy_has_air = true;
        }
        if (is_naval_unit(e.type) || is_shipyard(e.type)) st.enemy_has_naval = true;
        if (e.type == "SUB" || e.type == "BSUB") st.enemy_has_subs = true;
        if (is_enemy_mind_controller(e.type)) st.enemy_has_yuri_mc = true;
        if (is_superweapon_building(e.type)) st.enemy_has_superweapon = true;
        if (e.type == "DESO") st.enemy_has_deso = true;

        if (is_infantry_type(e.type)) {
            ++enemy_inf_total;
            if (dist2(e.x, e.y, st.home.x, st.home.y) <= 32 * 32) {
                ++st.enemy_inf_seen_near_home;
                if (e.type == "ENGINEER" || e.type == "SENGINEER" || e.type == "YENGINEER") {
                    ++st.enemy_eng_seen_near_home;
                }
            }
        } else if (type_in(e.type, {"HTNK", "MTNK", "LTNK", "APOC", "TTNK", "TNKD", "MGTK", "SREF", "BFRT", "ROBO"})) {
            ++st.enemy_tank_seen;
        }
    }
    // Only flag enemy_inf_rush when enemy infantry are ACTUALLY approaching OUR BASE (within 32 cells!),
    // NOT when our scout dog sees 5 enemy defenders sitting inside their own base!
    if (st.frame < 6000 && (st.enemy_inf_seen_near_home >= 4 || st.enemy_eng_seen_near_home >= 1)) {
        st.enemy_inf_rush = true;
    }
    if (!view["enemySuperweaponTimers"].array().empty()) {
        st.enemy_has_superweapon = true;
    }

    const int frame = st.frame;
    auto own_near = [&](int x, int y, int r2) {
        for (const auto& u : st.units) {
            if (dist2(u.x, u.y, x, y) <= r2) return true;
        }
        for (const auto& b : st.buildings) {
            if (dist2(b.x, b.y, x, y) <= r2) return true;
        }
        return false;
    };
    auto visible_enemy_near = [&](int x, int y, int r2) {
        for (const auto& e : st.enemies) {
            if (dist2(e.x, e.y, x, y) <= r2) return true;
        }
        return false;
    };

    st.remembered_enemies.erase(
        std::remove_if(st.remembered_enemies.begin(), st.remembered_enemies.end(),
                       [&](const RememberedEnemy& m) {
                           if (!memory_is_building(m) && frame - m.last_seen_frame > 600) return true;
                           if (own_near(m.x, m.y, 25) && !visible_enemy_near(m.x, m.y, 25)) {
                               return true;
                           }
                           return false;
                       }),
        st.remembered_enemies.end());

    for (const auto& e : st.enemies) {
        const bool bldg = enemy_is_building(e);
        RememberedEnemy* match = nullptr;
        int best_d2 = std::numeric_limits<int>::max();
        const int limit = bldg ? 16 : 256;
        for (auto& m : st.remembered_enemies) {
            if (m.type != e.type) continue;
            const int d2 = dist2(m.x, m.y, e.x, e.y);
            if (d2 <= limit && d2 < best_d2) {
                best_d2 = d2;
                match = &m;
            }
        }
        if (match) {
            match->x = e.x;
            match->y = e.y;
            match->category = e.category;
            match->last_seen_frame = frame;
            match->is_building = bldg;
            match->is_base_core = is_conyard(e.type);
        } else {
            RememberedEnemy m;
            m.x = e.x;
            m.y = e.y;
            m.type = e.type;
            m.category = e.category;
            m.last_seen_frame = frame;
            m.is_building = bldg;
            m.is_base_core = is_conyard(e.type);
            st.remembered_enemies.push_back(std::move(m));
        }
    }

    bool have_base = false;
    int best_tier = -1;
    int best_base_d2 = std::numeric_limits<int>::max();
    for (const auto& e : st.enemies) {
        if (!enemy_is_building(e)) continue;
        int tier = 1;
        if (is_conyard(e.type)) tier = 3;
        else if (is_war_factory(e.type) || is_refinery(e.type) ||
                 is_shipyard(e.type) || is_power(e.type)) {
            tier = 2;
        }
        const int d2 = dist2(e.x, e.y, st.home.x, st.home.y);
        if (!have_base || tier > best_tier || (tier == best_tier && d2 < best_base_d2)) {
            have_base = true;
            best_tier = tier;
            best_base_d2 = d2;
            st.primary_enemy_base = Point{e.x, e.y};
        }
    }
    if (have_base) st.enemy_base_confirmed = true;

    bool have_threat = false;
    int best_threat_d2 = std::numeric_limits<int>::max();
    Point threat_pos{0, 0};
    for (const auto& e : st.enemies) {
        bool threat = false;
        if (st.home.valid() && dist2(e.x, e.y, st.home.x, st.home.y) <= 24 * 24) {
            threat = true;
        }
        if (!threat) {
            for (const auto& b : st.buildings) {
                if (dist2(e.x, e.y, b.x, b.y) <= 14 * 14) {
                    threat = true;
                    break;
                }
            }
        }
        if (threat) {
            const int d2 = st.home.valid() ? dist2(e.x, e.y, st.home.x, st.home.y) : 0;
            if (!have_threat || d2 < best_threat_d2) {
                have_threat = true;
                best_threat_d2 = d2;
                threat_pos = Point{e.x, e.y};
            }
        }
    }
    if (have_threat) {
        st.last_base_under_attack_frame = frame;
        st.last_threat_pos = threat_pos;
    }

    if (frame > 200 && !st.candidate_enemy_spawns.empty()) {
        const int n = static_cast<int>(st.candidate_enemy_spawns.size());
        int idx = st.next_scout_spawn_idx % n;
        if (idx < 0) idx += n;
        for (int steps = 0; steps < n; ++steps) {
            const Point c = st.candidate_enemy_spawns[static_cast<std::size_t>(idx)];
            if (!own_near(c.x, c.y, 12 * 12)) break;
            bool enemy_bld_near = false;
            for (const auto& e : st.enemies) {
                if (!enemy_is_building(e)) continue;
                if (dist2(e.x, e.y, c.x, c.y) <= 12 * 12) {
                    enemy_bld_near = true;
                    break;
                }
            }
            if (enemy_bld_near) break;
            idx = (idx + 1) % n;
        }
        st.next_scout_spawn_idx = idx;
    }
}

int building_target_priority(std::string_view t) {
    if (is_conyard(t)) return 7;
    if (is_superweapon_building(t)) return 6;
    if (is_war_factory(t) || is_shipyard(t) || is_radar(t)) return 5;
    if (is_refinery(t)) return 4;
    if (is_power(t)) return 3;
    if (is_ground_defense(t) || is_aa_defense(t)) return 2;
    return 1;
}

int remembered_building_priority(std::string_view t) {
    if (is_conyard(t)) return 5;
    if (is_superweapon_building(t)) return 4;
    if (is_war_factory(t) || is_shipyard(t) || is_radar(t) || is_barracks(t)) return 3;
    if (is_power(t)) return 2;
    return 1;
}

int generic_target_value(const UnitInfo& e) {
    const std::string_view t = e.type;
    const int hp = std::clamp(e.health, 0, 100);
    int score = 0;
    // CRITICAL ANTI-ASTRA RULE: Enemy Engineers near our base MUST DIE IMMEDIATELY!
    if (type_in(t, {"ENGINEER", "SENGINEER", "YENGINEER"})) {
        score += 520;
    } else if (type_in(t, {"YURI", "YURIPR", "MIND", "DESO", "SREF", "MGTK", "APOC",
                    "TESLA", "ATESLA", "GTGCAN", "YAPSYT", "V3", "DRED", "CARRIER", "ZEP"})) {
        score += 360;
    } else if (!enemy_is_building(e)) {
        if (is_harvester(t)) score += 235;
        else if (is_infantry_type(t)) score += 240;
        else if (is_aircraft_unit(t) || is_naval_unit(t)) score += 270;
        else score += 290;
    } else {
        if (is_conyard(t)) score += 275;
        else if (is_superweapon_building(t)) score += 265;
        else if (is_war_factory(t) || is_shipyard(t) || is_barracks(t) ||
                 is_radar(t) || is_tech_lab(t)) {
            score += 250;
        } else if (is_refinery(t)) score += 235;
        else if (is_power(t)) score += 225;
        else if (is_ground_defense(t) || is_aa_defense(t)) score += 220;
        else score += 190;
    }
    score += (100 - hp) * 2;
    return score;
}

bool is_aa_target_for_beag(std::string_view t) {
    return type_in(t, {"NASAM", "NAFLAK", "YAGGUN", "AEGIS", "HYD", "YTNK"});
}

bool is_cheap_infantry_for_beag(std::string_view t) {
    return type_in(t, {"E1", "E2", "DOG", "ADOG", "INIT"});
}

int beag_target_value(const UnitInfo& e) {
    const std::string_view t = e.type;
    const int hp = std::clamp(e.health, 0, 100);
    int score = 0;
    bool matched = false;
    if (is_conyard(t)) {
        score += 500;
        matched = true;
    } else if (is_superweapon_building(t)) {
        score += 550;
        matched = true;
    } else if (is_tech_lab(t)) {
        score += 450;
        matched = true;
    } else if (is_shipyard(t)) {
        score += 420;
        matched = true;
    } else if (is_war_factory(t)) {
        score += 420;
        matched = true;
    } else if (is_refinery(t)) {
        score += 400;
        matched = true;
    } else if (is_radar(t)) {
        score += 380;
        matched = true;
    } else if (t == "CAOILD") {
        score += 380;
        matched = true;
    } else if (is_power(t)) {
        score += 360;
        matched = true;
    } else if (t == "NACLON") {
        score += 420;
        matched = true;
    } else if (type_in(t, {"MIND", "DISK", "YURIPR", "APOC", "SREF", "MGTK", "V3",
                           "DRED", "CARRIER", "BSUB"})) {
        score += 350;
        matched = true;
    } else if (type_in(t, {"CMIN", "HARV", "SMIN"})) {
        score += 320;
        matched = true;
    }

    const bool aa = is_aa_target_for_beag(t);
    const bool cheap = is_cheap_infantry_for_beag(t);
    if (!matched && !aa && !cheap) {
        if (enemy_is_building(e)) score += 180;
        else if (!is_infantry_type(t)) score += 120;
    }
    if (aa) score -= 80;
    if (cheap) score -= 250;
    score += (100 - hp) * 3;
    return score;
}

} // namespace

void update_intel(BotState& st, const Value& view, const TerrainGrid& grid,
                  const MatchCache& cache) {
    st.tick = static_cast<int>(view["tick"].integer(st.tick));
    st.frame = static_cast<int>(view["frame"].integer(st.frame));

    const auto& rally = view["rally"];
    st.rally.x = static_cast<int>(rally[0].integer(st.rally.x));
    st.rally.y = static_cast<int>(rally[1].integer(st.rally.y));

    const auto& eco = view["economy"];
    if (!eco.is_null()) {
        st.credits = static_cast<int>(eco["credits"].integer(st.credits));
        st.power_out = static_cast<int>(eco["powerOutput"].integer(st.power_out));
        st.power_drain = static_cast<int>(eco["powerDrain"].integer(st.power_drain));
    }
    st.peak_credits = std::max(st.peak_credits, st.credits);

    if (cache.revision() > 0) {
        const auto& info = cache.info();
        const std::string_view mode_id = info["mode"]["id"].string();
        bool mode_found = false;
        if (mode_id == "battle") {
            st.mode = GameMode::Battle;
            mode_found = true;
        } else if (mode_id == "meatgrind") {
            st.mode = GameMode::Meatgrind;
            mode_found = true;
        } else if (mode_id == "navalwar") {
            st.mode = GameMode::NavalWar;
            mode_found = true;
        } else if (mode_id == "megawealth") {
            st.mode = GameMode::MegaWealth;
            mode_found = true;
        }
        if (!mode_found && mode_id.empty() && st.mode == GameMode::Unknown) {
            const auto garefn = cache.tech_allowed("GAREFN");
            const auto mtnk = cache.tech_allowed("MTNK");
            const auto gatech = cache.tech_allowed("GATECH");
            if (garefn.has_value() && !*garefn) st.mode = GameMode::MegaWealth;
            else if (mtnk.has_value() && !*mtnk) st.mode = GameMode::NavalWar;
            else if (gatech.has_value() && !*gatech) st.mode = GameMode::Meatgrind;
            else st.mode = GameMode::Battle;
        }

        const auto& map = info["map"];
        const std::string_view map_name = map["name"].string();
        if (!map_name.empty()) st.map_name = std::string(map_name);
        const std::int64_t width = map["width"].integer(0);
        const std::int64_t height = map["height"].integer(0);
        // NOTE: In RA2/VERA rx-ry coordinates, playable coords span [0, width + height]!
        if (width > 0 && height > 0) {
            const int iw = static_cast<int>(width);
            const int ih = static_cast<int>(height);
            st.iso_w = iw;
            st.iso_h = ih;
            const int rx_span = iw + ih;
            st.map_width = rx_span;
            st.map_height = rx_span;
            // Conservative diamond fallback if map_id isn't one of the 4 exact maps
            if (!st.initialized) {
                st.diag_s_min = iw + 12;
                st.diag_s_max = iw + 2 * ih - 14;
                st.diag_d_min = -(iw - 8);
                st.diag_d_max = (iw - 8);
            }
        }
    }

    clear_tick_state(st);
    parse_roster(st, view);
    parse_production(st, view);
    parse_actions(st, view);
    parse_superweapons(st, view);

    if (st.mode == GameMode::Unknown && !st.buildings.empty() && !st.offered_produce.empty()) {
        bool have_power_building = false;
        bool have_war_factory = false;
        bool have_radar = false;
        for (const auto& b : st.buildings) {
            if (is_power(b.type)) have_power_building = true;
            if (is_war_factory(b.type)) have_war_factory = true;
            if (is_radar(b.type)) have_radar = true;
        }
        auto offers = [&](std::initializer_list<std::string_view> types) {
            for (std::string_view t : types) {
                if (st.offered_produce.count(std::string(t))) return true;
            }
            return false;
        };
        if (have_power_building && !offers({"GAREFN", "NAREFN", "YAREFN"})) {
            st.mode = GameMode::MegaWealth;
        } else if (have_war_factory && !offers({"MTNK", "HTNK", "LTNK", "YTNK"})) {
            st.mode = GameMode::NavalWar;
        } else if (have_war_factory && have_radar && !offers({"GATECH", "NATECH", "YATECH"})) {
            st.mode = GameMode::Meatgrind;
        } else if (have_power_building && offers({"GAREFN", "NAREFN", "YAREFN"}) &&
                   have_war_factory && offers({"MTNK", "HTNK", "LTNK", "YTNK"}) &&
                   have_radar && offers({"GATECH", "NATECH", "YATECH"})) {
            st.mode = GameMode::Battle;
        }
    }

    if (!st.initialized) {
        bool found = false;
        for (const auto& u : st.units) {
            if (u.type == "AMCV" || is_mcv(u.type)) {
                st.home = Point{u.x, u.y};
                found = true;
                break;
            }
        }
        if (!found) {
            for (const auto& b : st.buildings) {
                if (b.type == "GACNST" || is_conyard(b.type)) {
                    st.home = Point{b.x, b.y};
                    found = true;
                    break;
                }
            }
        }
        if (!found && !st.units.empty()) {
            st.home = Point{st.units.front().x, st.units.front().y};
            found = true;
        }
        if (!found && !st.buildings.empty()) {
            st.home = Point{st.buildings.front().x, st.buildings.front().y};
            found = true;
        }
        if (!found) st.home = st.rally;
        init_map_knowledge(st);
        st.initialized = true;
    }

    for (const auto& b : st.buildings) {
        if (b.type == "GACNST" || is_conyard(b.type)) {
            st.home = Point{b.x, b.y};
            st.has_ever_deployed = true;
            break;
        }
    }

    update_terrain(st, view, grid);
    if (st.mode == GameMode::NavalWar || st.mode == GameMode::MegaWealth) {
        st.is_island_map = true;
    }
    update_enemy_intel(st, view);
}

Point pick_enemy_target_point(const BotState& st) {
    bool have_best = false;
    int best_priority = -1;
    int best_d2 = std::numeric_limits<int>::max();
    Point best{0, 0};

    for (const auto& e : st.enemies) {
        if (!enemy_is_building(e)) continue;
        const int priority = building_target_priority(e.type);
        const int d2 = dist2(e.x, e.y, st.home.x, st.home.y);
        if (!have_best || priority > best_priority ||
            (priority == best_priority && d2 < best_d2)) {
            have_best = true;
            best_priority = priority;
            best_d2 = d2;
            best = Point{e.x, e.y};
        }
    }
    if (have_best) return best;

    have_best = false;
    best_priority = -1;
    best_d2 = std::numeric_limits<int>::max();
    for (const auto& m : st.remembered_enemies) {
        if (!memory_is_building(m)) continue;
        const int priority = remembered_building_priority(m.type);
        const int d2 = dist2(m.x, m.y, st.home.x, st.home.y);
        if (!have_best || priority > best_priority ||
            (priority == best_priority && d2 < best_d2)) {
            have_best = true;
            best_priority = priority;
            best_d2 = d2;
            best = Point{m.x, m.y};
        }
    }
    if (have_best) return best;

    if (st.enemy_base_confirmed && st.primary_enemy_base.valid()) {
        return st.primary_enemy_base;
    }

    have_best = false;
    best_d2 = std::numeric_limits<int>::max();
    for (const auto& e : st.enemies) {
        const int d2 = dist2(e.x, e.y, st.home.x, st.home.y);
        if (!have_best || d2 < best_d2) {
            have_best = true;
            best_d2 = d2;
            best = Point{e.x, e.y};
        }
    }
    if (have_best) return best;

    if (!st.candidate_enemy_spawns.empty()) {
        const int n = static_cast<int>(st.candidate_enemy_spawns.size());
        int idx = st.next_scout_spawn_idx % n;
        if (idx < 0) idx += n;
        return st.candidate_enemy_spawns[static_cast<std::size_t>(idx)];
    }
    return st.rally;
}

int score_enemy_target(const BotState& st, const UnitInfo& e,
                       std::string_view attacker_type, int ax, int ay) {
    (void)st;
    const std::string_view t = e.type;
    int score = 0;

    if (attacker_type == "BEAG") {
        score = beag_target_value(e);
    } else if (attacker_type == "AEGIS") {
        if (is_aircraft_unit(t)) score += 1000;
        else score -= 10000;
    } else if (attacker_type == "DLPH" || attacker_type == "DEST") {
        if (t == "BSUB") score += 500;
        else if (t == "SUB") score += 450;
        else if (t == "DRED" || t == "CARRIER") score += 420;
        else if (t == "SQD") score += 400;
        else if (t == "HYD" || t == "DEST") score += 350;
        else if (type_in(t, {"LCRF", "SAPC", "YHVR"})) score += 300;
        if (attacker_type == "DEST" &&
            type_in(t, {"YAYARD", "NAYARD", "GAYARD"})) {
            score += 380;
        }
    } else if (attacker_type == "CARRIER") {
        if (t == "BSUB") {
            score -= 500;
        } else if (type_in(t, {"YAYARD", "NAYARD", "GAYARD", "GACNST", "NACNST", "YACNST",
                               "GAPOWR", "NAPOWR", "YAPOWR", "NANRCT", "DRED", "CARRIER"}) ||
                   is_aa_defense(t) || type_in(t, {"AEGIS", "HYD", "YTNK", "FLAKT"})) {
            score += 400;
        } else if (enemy_is_building(e)) {
            score += 120;
        } else if (!is_infantry_type(t)) {
            score += 60;
        }
    } else {
        score = generic_target_value(e);
        if (attacker_type == "FV" || attacker_type == "GGI") {
            if (is_aircraft_unit(t)) score += 500;
            if (attacker_type == "GGI" &&
                type_in(t, {"HTNK", "APOC", "MTNK", "LTNK", "TTNK"})) {
                score += 300;
            }
        } else if (attacker_type == "SREF" || attacker_type == "MGTK") {
            if (attacker_type == "MGTK" && !enemy_is_building(e)) score += 350;
            if (attacker_type == "SREF" && enemy_is_building(e)) score += 400;
        }
    }

    score -= static_cast<int>(dist(ax, ay, e.x, e.y) * 4.0);
    return score;
}

bool issue_move_or_march(const BotState& st, OrderBook& book, const UnitInfo& u,
                         int tx, int ty, bool attack_move) {
    if (u.id.empty() || book.actor_used(u.id)) return false;

    // Strictly clamp target into playable isometric diamond so VERA20K NEVER rejects with engine_validation!
    const Point p = st.clamp_playable(tx, ty);
    tx = p.x;
    ty = p.y;

    // For surface ships (DEST, CARRIER, AEGIS, DLPH), prefer a nearby known WATER cell inside the diamond
    // if (tx, ty) is already known to be non-water!
    if ((u.type == "DEST" || u.type == "CARRIER" || u.type == "AEGIS" || u.type == "DLPH") &&
        st.cell_kind(tx, ty) >= 0 && !st.is_water(tx, ty)) {
        Point best_w{0, 0};
        int best_d2 = std::numeric_limits<int>::max();
        for (int r = 2; r <= 18; r += 2) {
            for (int dy = -r; dy <= r; dy += 2) {
                for (int dx = -r; dx <= r; dx += 2) {
                    if (std::abs(dx) != r && std::abs(dy) != r) continue;
                    int nx = tx + dx, ny = ty + dy;
                    if (!st.in_playable_diamond(nx, ny)) continue;
                    if (!st.is_water(nx, ny)) continue;
                    int d2 = dx * dx + dy * dy;
                    if (d2 < best_d2) { best_d2 = d2; best_w = {nx, ny}; }
                }
            }
            if (best_w.valid()) break;
        }
        if (best_w.valid()) {
            tx = best_w.x;
            ty = best_w.y;
        }
    }

    const bool cell_known = st.cell_kind(tx, ty) >= 0;

    if (st.has_explored_terrain) {
        if (attack_move && u.can_attack_march) {
            return book.push_raw(ra_arena::request::attack_march(st.tick, u.id, tx, ty), u.id);
        }
        if (u.can_march) {
            return book.push_raw(ra_arena::request::march(st.tick, u.id, tx, ty), u.id);
        }
    }
    if (attack_move && u.can_attack_move && cell_known) {
        return book.push_raw(ra_arena::request::attack_move(st.tick, u.id, tx, ty), u.id);
    }
    if (u.can_move && cell_known) {
        return book.push_raw(ra_arena::request::move(st.tick, u.id, tx, ty), u.id);
    }

    const ActionInfo* best = nullptr;
    int best_d2 = std::numeric_limits<int>::max();
    auto search = [&](const std::vector<int>& indices) {
        for (int idx : indices) {
            if (idx < 0 || static_cast<std::size_t>(idx) >= st.actions.size()) continue;
            const ActionInfo& a = st.actions[static_cast<std::size_t>(idx)];
            if (a.unit != u.id || a.x < 0 || a.y < 0) continue;
            const int d2 = dist2(a.x, a.y, tx, ty);
            if (d2 < best_d2) {
                best_d2 = d2;
                best = &a;
            }
        }
    };
    if (attack_move) {
        search(st.act_attack_move);
        if (!best) search(st.act_move);
    } else {
        search(st.act_move);
    }
    if (!best) return false;
    return book.push_action(*best);
}

} // namespace kb
