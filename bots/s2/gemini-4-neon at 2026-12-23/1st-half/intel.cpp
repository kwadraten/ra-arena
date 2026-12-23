#include "bot_state.hpp"

#include <cmath>

namespace valkyrie {

namespace {

UnitInfo parse_unit(const Value& v) {
    UnitInfo u;
    u.id = std::string(v["id"].string());
    u.type = std::string(v["type"].string());
    u.category = std::string(v["category"].string());
    u.mode = std::string(v["mode"].string());
    u.owner = std::string(v["owner"].string());
    u.mission = std::string(v["mission"].string());
    u.target = std::string(v["target"].string());
    u.x = static_cast<int>(v["x"].integer(0));
    u.y = static_cast<int>(v["y"].integer(0));
    u.health = static_cast<int>(v["health"].integer(100));
    u.cargo = static_cast<int>(v["cargo"].integer(-1));
    u.occupants = static_cast<int>(v["occupants"].integer(-1));
    u.capacity = static_cast<int>(v["capacity"].integer(-1));
    u.passenger_size_used = static_cast<int>(v["passengerSizeUsed"].integer(-1));
    u.veterancy = static_cast<int>(v["veterancy"].integer(0));
    u.ammo = static_cast<int>(v["ammo"].integer(-1));
    u.max_ammo = static_cast<int>(v["maxAmmo"].integer(-1));
    u.dest_x = static_cast<int>(v["destinationX"].integer(-1));
    u.dest_y = static_cast<int>(v["destinationY"].integer(-1));
    u.moving = v["moving"].boolean(false);
    u.reloading = v["reloading"].boolean(false);
    u.weapon_ready = v["weaponReady"].boolean(true);
    u.target_in_range = v["targetInRange"].boolean(false);
    u.can_fire_at_target = v["canFireAtTarget"].boolean(false);
    u.online = v["online"].boolean(true);
    u.under_construction = v["underConstruction"].boolean(false);
    u.deployed = v["deployed"].boolean(false);
    u.cloaked = v["cloaked"].boolean(false);
    u.parasite = v["parasite"].boolean(false);
    for (const auto& c : v["capabilities"].array()) {
        u.capabilities.emplace_back(c.string());
    }
    for (const auto& p : v["passengers"].array()) {
        u.passengers.emplace_back(p.string());
    }
    return u;
}

bool contains_ci(std::string_view haystack, std::string_view needle) {
    if (needle.empty()) return true;
    if (haystack.size() < needle.size()) return false;
    for (std::size_t i = 0; i + needle.size() <= haystack.size(); ++i) {
        bool ok = true;
        for (std::size_t j = 0; j < needle.size(); ++j) {
            char a = static_cast<char>(std::tolower(static_cast<unsigned char>(haystack[i + j])));
            char b = static_cast<char>(std::tolower(static_cast<unsigned char>(needle[j])));
            if (a != b) { ok = false; break; }
        }
        if (ok) return true;
    }
    return false;
}

void init_map_geometry(BotState& s) {
    if (!s.candidate_enemy_starts.empty() || !s.initial_spawn.valid()) return;

    struct MapConfig {
        std::vector<Point> starts;
        std::vector<std::pair<int, int>> diagonals;
        std::vector<Point> oils;
        bool island = false;
    };

    MapConfig cfg;
    if (contains_ci(s.map_name, "XMP32S8") || s.mode == GameMode::Battle) {
        cfg.starts = {{39,82}, {88,34}, {151,119}, {87,157}, {50,121}, {119,152}, {146,76}, {120,83}};
        cfg.diagonals = {{0,6}, {1,3}, {2,4}, {5,7}};
        cfg.island = false;
    } else if (contains_ci(s.map_name, "TOUROFEGYPT") || s.mode == GameMode::Meatgrind) {
        cfg.starts = {{22,72}, {41,91}, {62,111}, {72,22}, {91,41}, {111,61}};
        cfg.diagonals = {{0,5}, {1,4}, {2,3}};
        cfg.island = false;
    } else if (contains_ci(s.map_name, "XTsunami") || s.mode == GameMode::Navalwar) {
        cfg.starts = {{56,99}, {100,58}, {134,98}, {106,141}};
        cfg.diagonals = {{0,2}, {1,3}};
        cfg.oils = {{100,149}, {50,106}, {86,49}, {143,93}, {84,52}, {51,109}, {83,136}, {145,96}};
        cfg.island = true;
    } else if (contains_ci(s.map_name, "XMP10S4") || s.mode == GameMode::Megawealth) {
        cfg.starts = {{125,81}, {84,40}, {44,87}, {80,124}};
        cfg.diagonals = {{0,2}, {1,3}};
        cfg.oils = {{72,73}, {78,72}, {112,51}, {96,95}, {56,116}, {71,79}, {90,96}, {97,90}};
        cfg.island = true;
    }

    if (cfg.island) s.island_map = true;

    // Seed known oils for Tsunami / Megawealth
    for (const Point& p : cfg.oils) {
        bool exists = false;
        for (const auto& ko : s.known_oils) {
            if (chebyshev(ko.pos, p) <= 2) { exists = true; break; }
        }
        if (!exists) s.known_oils.push_back({p, "neutral", 0});
    }

    int own_idx = -1;
    int best_d2 = 16 * 16;
    for (int i = 0; i < static_cast<int>(cfg.starts.size()); ++i) {
        int d2 = dist2(s.initial_spawn, cfg.starts[i]);
        if (d2 < best_d2) {
            best_d2 = d2;
            own_idx = i;
        }
    }

    if (own_idx >= 0) {
        int diag_idx = -1;
        for (auto [a, b] : cfg.diagonals) {
            if (a == own_idx) diag_idx = b;
            else if (b == own_idx) diag_idx = a;
        }
        if (diag_idx >= 0 && diag_idx < static_cast<int>(cfg.starts.size())) {
            s.candidate_enemy_starts.push_back(cfg.starts[diag_idx]);
        }
        std::vector<int> rest;
        for (int i = 0; i < static_cast<int>(cfg.starts.size()); ++i) {
            if (i == own_idx || i == diag_idx) continue;
            rest.push_back(i);
        }
        std::sort(rest.begin(), rest.end(), [&](int a, int b) {
            return dist2(s.initial_spawn, cfg.starts[a]) > dist2(s.initial_spawn, cfg.starts[b]);
        });
        for (int idx : rest) {
            s.candidate_enemy_starts.push_back(cfg.starts[idx]);
        }
    } else {
        // Generic map fallback: reflect across estimated center
        int cx = s.map_width > 0 ? s.map_width : 90;
        int cy = s.map_height > 0 ? s.map_height : 90;
        Point refl{std::clamp(2 * cx - s.initial_spawn.x, 10, 400),
                   std::clamp(2 * cy - s.initial_spawn.y, 10, 400)};
        s.candidate_enemy_starts.push_back(refl);
    }

    if (!s.candidate_enemy_starts.empty()) {
        s.predicted_enemy_base = s.candidate_enemy_starts[0];
    }
}

void upsert_known_oil(BotState& s, Point p, const std::string& owner) {
    for (auto& ko : s.known_oils) {
        if (chebyshev(ko.pos, p) <= 2) {
            ko.pos = p;
            ko.last_owner = owner;
            ko.last_seen_frame = s.frame;
            return;
        }
    }
    s.known_oils.push_back({p, owner, s.frame});
}

}  // namespace

// --- Classification helpers ---

bool is_mcv(std::string_view t) {
    return t == "AMCV" || t == "SMCV" || t == "PCV";
}

bool is_conyard(std::string_view t) {
    return t == "GACNST" || t == "NACNST" || t == "YACNST";
}

bool is_harvester(std::string_view t) {
    return t == "CMIN" || t == "HARV" || t == "SMIN";
}

bool is_refinery(std::string_view t) {
    return t == "GAREFN" || t == "NAREFN" || t == "YAREFN";
}

bool is_power_plant(std::string_view t) {
    return t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR" || t == "NANRCT";
}

bool is_war_factory(std::string_view t) {
    return t == "GAWEAP" || t == "NAWEAP" || t == "YAWEAP";
}

bool is_barracks(std::string_view t) {
    return t == "GAPILE" || t == "NAHAND" || t == "YABRCK";
}

bool is_radar(std::string_view t) {
    return t == "GAAIRC" || t == "AMRADR" || t == "NARADR" || t == "NAPSIS";
}

bool is_tech_lab(std::string_view t) {
    return t == "GATECH" || t == "NATECH" || t == "YATECH";
}

bool is_shipyard(std::string_view t) {
    return t == "GAYARD" || t == "NAYARD" || t == "YAYARD";
}

bool is_superweapon_building(std::string_view t) {
    return t == "GAWEAT" || t == "GACSPH" || t == "NAMISL" || t == "NAIRON" ||
           t == "YAPPET" || t == "YAGNTC";
}

bool is_base_defense(std::string_view t) {
    return t == "GAPILL" || t == "NASAM" || t == "ATESLA" || t == "GTGCAN" ||
           t == "NALASR" || t == "NAFLAK" || t == "TESLA" || t == "NABNKR" ||
           t == "YAGGUN" || t == "YAPSYT" || t == "NATBNK";
}

bool is_anti_air_building(std::string_view t) {
    return t == "NASAM" || t == "NAFLAK" || t == "YAGGUN";
}

bool is_anti_air_unit(std::string_view t) {
    return t == "FV" || t == "GGI" || t == "HTK" || t == "FLAKT" ||
           t == "YTNK" || t == "AEGIS" || t == "HYD" || t == "APOC" ||
           t == "JUMPJET" || t == "DISK" || t == "BFRT";
}

bool is_aircraft_unit(std::string_view t) {
    return t == "BEAG" || t == "ORCA" || t == "JUMPJET" || t == "ZEP" ||
           t == "DISK" || t == "SCHP" || t == "SHAD" || t == "HORNET" || t == "ASW";
}

bool is_naval_unit(std::string_view t) {
    return t == "DEST" || t == "AEGIS" || t == "CARRIER" || t == "DLPH" || t == "LCRF" ||
           t == "SUB" || t == "HYD" || t == "SQD" || t == "DRED" || t == "SAPC" ||
           t == "BSUB" || t == "YHVR";
}

bool is_amphibious_unit(std::string_view t) {
    return t == "LCRF" || t == "SAPC" || t == "YHVR" || t == "ROBO" ||
           t == "TANY" || t == "GHOST" || t == "YURIPR";
}

bool is_engineer(std::string_view t) {
    return t == "ENGINEER" || t == "SENGINEER" || t == "YENGINEER";
}

bool is_oil_derrick(std::string_view t) {
    return t == "CAOILD";
}

bool is_combat_ground_unit(const UnitInfo& u) {
    if (is_mcv(u.type) || is_harvester(u.type) || is_engineer(u.type)) return false;
    if (is_aircraft_unit(u.type) || is_naval_unit(u.type)) return false;
    if (u.type == "ADOG" || u.type == "DOG" || u.type == "SPY" || u.type == "ROBO") return false;
    return u.category == "vehicle" || u.category == "infantry";
}

int enemy_priority_score(const UnitInfo& e, bool for_air, bool for_naval) {
    const std::string_view t = e.type;
    if (for_air) {
        if (is_superweapon_building(t)) return 1000;
        if (is_conyard(t)) return 960;
        if (is_tech_lab(t)) return 920;
        if (is_war_factory(t)) return 900;
        if (is_shipyard(t)) return 880;
        if (t == "GAAIRC" || t == "AMRADR") return 870;
        if (is_oil_derrick(t)) return 830;
        if (is_refinery(t)) return 820;
        if (t == "NANRCT") return 850;
        if (is_power_plant(t)) return 760;
        if (is_radar(t)) return 750;
        if (t == "GAOREP" || t == "NAINDP" || t == "NACLON" || t == "GAROBO") return 790;
        if (t == "DRED" || t == "CARRIER" || t == "BSUB") return 840;
        if (t == "SREF" || t == "MGTK" || t == "APOC" || t == "MIND" || t == "TELE" || t == "V3" || t == "BFRT") return 810;
        if (t == "TNKD" || t == "TTNK" || t == "DESO" || t == "YURI" || t == "YURIPR" || t == "TANY") return 760;
        if (t == "CMIN" || t == "HARV" || t == "SMIN") return 700;
        if (t == "GTGCAN" || t == "ATESLA" || t == "TESLA" || t == "YAPSYT") return 690;
        if (is_barracks(t)) return 640;
        if (t == "HTNK" || t == "MTNK" || t == "LTNK" || t == "DEST") return 620;
        if (is_anti_air_building(t)) return 320;
        if (is_anti_air_unit(t)) return 260;
        if (e.category == "building") return 500;
        return 350;
    }

    if (for_naval) {
        if (t == "BSUB" || t == "DRED" || t == "CARRIER") return 950;
        if (t == "SQD" || t == "SUB" || t == "DEST") return 880;
        if (t == "AEGIS" || t == "HYD" || t == "DLPH") return 820;
        if (t == "LCRF" || t == "SAPC" || t == "YHVR") return 790;
        if (is_shipyard(t)) return 900;
        if (is_superweapon_building(t) || is_conyard(t)) return 860;
        if (is_oil_derrick(t) || is_refinery(t) || is_war_factory(t) || is_power_plant(t)) return 750;
        if (is_base_defense(t)) return 700;
        if (e.category == "building") return 620;
        return 500;
    }

    // Ground combat priority
    if (t == "SREF" || t == "MGTK" || t == "MIND" || t == "TELE" || t == "YURI" || t == "YURIPR" || t == "TANY" || t == "DESO") return 950;
    if (t == "APOC" || t == "BFRT" || t == "TNKD" || t == "TTNK" || t == "V3" || t == "DTRUCK") return 890;
    if (t == "HTNK" || t == "MTNK" || t == "LTNK" || t == "YTNK" || t == "ROBO" || t == "DRON") return 830;
    if (t == "FV" || t == "HTK" || t == "BRUTE" || t == "SHK" || t == "GGI" || t == "FLAKT" || t == "VIRUS" || t == "SNIPE") return 770;
    if (t == "ZEP" || t == "DISK" || t == "SCHP" || t == "JUMPJET" || t == "BEAG" || t == "ORCA") return 860;
    if (t == "E1" || t == "E2" || t == "INIT" || t == "TERROR" || t == "ADOG" || t == "DOG") return 650;
    if (is_engineer(t) || t == "SPY") return 820;
    if (is_mcv(t)) return 920;
    if (is_harvester(t)) return 720;
    if (is_base_defense(t)) return 760;
    if (is_superweapon_building(t)) return 880;
    if (is_conyard(t) || is_war_factory(t) || is_tech_lab(t)) return 810;
    if (is_refinery(t) || is_radar(t) || is_barracks(t) || is_shipyard(t)) return 730;
    if (is_power_plant(t) || is_oil_derrick(t)) return 690;
    if (e.category == "building") return 600;
    return 500;
}

Point BotState::primary_enemy_target() const {
    // 1. Highest-priority visible enemy building
    int best_score = -1;
    Point best{0, 0};
    for (const auto& e : enemies) {
        if (e.category == "building") {
            int sc = enemy_priority_score(e, true, false);
            if (sc > best_score) {
                best_score = sc;
                best = e.pos();
            }
        }
    }
    if (best_score >= 0) return best;

    // 2. Remembered enemy building
    for (const auto& [key, rb] : remembered_enemy_buildings) {
        int sc = 500;
        if (is_conyard(rb.type)) sc = 960;
        else if (is_superweapon_building(rb.type)) sc = 1000;
        else if (is_war_factory(rb.type) || is_shipyard(rb.type)) sc = 900;
        else if (is_tech_lab(rb.type)) sc = 920;
        else if (is_refinery(rb.type) || is_radar(rb.type)) sc = 820;
        else if (is_power_plant(rb.type)) sc = 760;
        if (sc > best_score) {
            best_score = sc;
            best = rb.pos;
        }
    }
    if (best_score >= 0) return best;

    // 3. Any visible enemy unit
    for (const auto& e : enemies) {
        if (!is_aircraft_unit(e.type)) {
            return e.pos();
        }
    }

    // 4. Confirmed enemy base if still not confirmed wiped
    if (confirmed_enemy_base.valid()) {
        if (!map.is_visible(confirmed_enemy_base.x, confirmed_enemy_base.y)) {
            return confirmed_enemy_base;
        }
    }

    // 5. Next unexplored / unverified candidate enemy start
    if (!candidate_enemy_starts.empty()) {
        for (int i = 0; i < static_cast<int>(candidate_enemy_starts.size()); ++i) {
            int idx = (active_scout_target_idx + i) % static_cast<int>(candidate_enemy_starts.size());
            Point p = candidate_enemy_starts[idx];
            if (!map.is_visible(p.x, p.y)) return p;
        }
        return candidate_enemy_starts[active_scout_target_idx % candidate_enemy_starts.size()];
    }

    if (predicted_enemy_base.valid()) return predicted_enemy_base;
    return {std::max(10, home_base.x), std::max(10, home_base.y)};
}

Point BotState::rally_point() const {
    Point target = primary_enemy_target();
    if (!home_base.valid()) return target;
    double dx = static_cast<double>(target.x - home_base.x);
    double dy = static_cast<double>(target.y - home_base.y);
    double len = std::hypot(dx, dy);
    if (len < 1.0) return home_base;
    double step = island_map ? 6.0 : 11.0;
    int rx = std::clamp(static_cast<int>(std::round(home_base.x + dx / len * step)), 2, 509);
    int ry = std::clamp(static_cast<int>(std::round(home_base.y + dy / len * step)), 2, 509);
    // Snap to nearest explored land cell if rally point fell on water
    if (map.is_water(rx, ry)) {
        for (int r = 1; r <= 6; ++r) {
            for (int oy = -r; oy <= r; ++oy) {
                for (int ox = -r; ox <= r; ++ox) {
                    int nx = rx + ox, ny = ry + oy;
                    if (MapMemory::in_bounds(nx, ny) && map.is_land(nx, ny)) {
                        return {nx, ny};
                    }
                }
            }
        }
    }
    return {rx, ry};
}

Point BotState::clear_approach_cell(Point target, Point from, bool water_only) const {
    auto is_blocked = [&](int x, int y) {
        if (!MapMemory::in_bounds(x, y)) return true;
        int idx = y * MapMemory::kSide + x;
        int8_t k = map.kind[idx];
        if (water_only) {
            if (k >= 0 && k != 2) return true;
        } else {
            if (k == 2 || k == 3) return true;  // water or impassable cliff/rock
        }
        if (map.obstructed[idx]) return true;
        // Also avoid enemy building footprints!
        for (const auto& e : enemies) {
            if (e.category == "building" && std::abs(e.x - x) <= 2 && std::abs(e.y - y) <= 2) return true;
        }
        for (const auto& [key, rb] : remembered_enemy_buildings) {
            if (std::abs(rb.pos.x - x) <= 2 && std::abs(rb.pos.y - y) <= 2) return true;
        }
        for (const auto& b : buildings) {
            if (std::abs(b.x - x) <= 1 && std::abs(b.y - y) <= 1) return true;
        }
        return false;
    };

    if (!is_blocked(target.x, target.y)) return target;

    // Search expanding rings around target, preferring cells on the side facing `from`
    Point best = target;
    double best_score = 1e9;
    for (int r = 3; r <= 12; r += 2) {
        for (int dy = -r; dy <= r; dy += 2) {
            for (int dx = -r; dx <= r; dx += 2) {
                if (std::abs(dx) < r - 1 && std::abs(dy) < r - 1) continue;
                int nx = target.x + dx, ny = target.y + dy;
                if (is_blocked(nx, ny)) continue;
                double sc = dist({nx, ny}, target) * 2.0 + dist({nx, ny}, from) * 0.25;
                if (sc < best_score) {
                    best_score = sc;
                    best = {nx, ny};
                }
            }
        }
        if (best_score < 1e8) return best;
    }

    // Fallback: step 5 cells from target back toward `from`
    double dx = static_cast<double>(from.x - target.x);
    double dy = static_cast<double>(from.y - target.y);
    double len = std::hypot(dx, dy);
    if (len > 1.0) {
        return {std::clamp(static_cast<int>(std::round(target.x + dx / len * 6.0)), 2, 509),
                std::clamp(static_cast<int>(std::round(target.y + dy / len * 6.0)), 2, 509)};
    }
    return target;
}

void update_intel(BotState& s, const Value& view, const TerrainGrid& grid, const MatchCache& cache) {
    s.tick = static_cast<int>(view["tick"].integer(0));
    s.frame = static_cast<int>(view["frame"].integer(0));
    s.max_orders = std::clamp(static_cast<int>(view["maxOrdersPerStep"].integer(128)), 1, 128);

    const Value& eco = view["economy"];
    if (!eco.is_null()) {
        s.credits = static_cast<int>(eco["credits"].integer(s.credits));
        s.power_output = static_cast<int>(eco["powerOutput"].integer(0));
        s.power_drain = static_cast<int>(eco["powerDrain"].integer(0));
        s.low_power = s.power_output < s.power_drain;
        if (s.credits > s.peak_credits) s.peak_credits = s.credits;
        s.credits_history[s.credits_hist_idx] = s.credits;
        s.credits_hist_idx = (s.credits_hist_idx + 1) % 8;
    }

    // Read MatchInfo metadata (mode & map)
    if (cache.revision() > 0) {
        const Value& info = cache.info();
        std::string_view mid = info["mode"]["id"].string();
        if (mid == "battle") s.mode = GameMode::Battle;
        else if (mid == "meatgrind") s.mode = GameMode::Meatgrind;
        else if (mid == "navalwar") s.mode = GameMode::Navalwar;
        else if (mid == "megawealth") s.mode = GameMode::Megawealth;

        std::string_view mname = info["map"]["name"].string();
        if (!mname.empty()) s.map_name = std::string(mname);
        int mw = static_cast<int>(info["map"]["width"].integer(0));
        int mh = static_cast<int>(info["map"]["height"].integer(0));
        if (mw > 0) s.map_width = mw;
        if (mh > 0) s.map_height = mh;
    }

    // Players info
    for (const auto& pl : view["players"].array()) {
        bool own = pl["own"].boolean(false);
        bool defeated = pl["defeated"].boolean(false);
        std::string_view name = pl["name"].string();
        std::string_view country = pl["country"].string();
        if (own) {
            s.own_player_name = std::string(name);
        } else if (!defeated) {
            s.enemy_player_name = std::string(name);
            if (!country.empty()) {
                s.enemy_country = std::string(country);
                s.enemy_is_yuri = (country == "YuriCountry");
                s.enemy_is_soviet = (country == "Russians" || country == "Arabs" ||
                                     country == "Africans" || country == "Confederation");
                s.enemy_is_allied = (country == "Americans" || country == "Alliance" ||
                                     country == "French" || country == "Germans" || country == "British");
                s.enemy_is_korea = (country == "Alliance");
            }
        }
    }

    // Clear per-tick vectors and maps
    s.units.clear();
    s.buildings.clear();
    s.enemies.clear();
    s.neutral_buildings.clear();
    s.actions.clear();
    s.production.clear();
    s.superweapons.clear();
    s.sw_timers.clear();
    s.enemy_sw_timers.clear();

    s.unit_by_id.clear();
    s.building_by_id.clear();
    s.enemy_by_id.clear();
    s.neutral_by_id.clear();
    s.actions_by_kind.clear();
    s.actions_by_unit.clear();
    s.produce_action_by_type.clear();
    s.own_building_count.clear();
    s.own_unit_count.clear();
    s.enemy_type_count.clear();

    // Units
    const auto& uarr = view["units"].array();
    s.units.reserve(uarr.size());
    for (const auto& v : uarr) {
        UnitInfo u = parse_unit(v);
        int idx = static_cast<int>(s.units.size());
        s.unit_by_id[u.id] = idx;
        s.own_unit_count[u.type]++;
        s.units.push_back(std::move(u));
    }

    // Buildings
    const auto& barr = view["buildings"].array();
    s.buildings.reserve(barr.size());
    for (const auto& v : barr) {
        UnitInfo b = parse_unit(v);
        int idx = static_cast<int>(s.buildings.size());
        s.building_by_id[b.id] = idx;
        s.own_building_count[b.type]++;
        if (is_oil_derrick(b.type)) {
            upsert_known_oil(s, b.pos(), "own");
        }
        s.buildings.push_back(std::move(b));
    }

    // Enemies
    const auto& earr = view["enemies"].array();
    s.enemies.reserve(earr.size());
    for (const auto& v : earr) {
        UnitInfo e = parse_unit(v);
        int idx = static_cast<int>(s.enemies.size());
        s.enemy_by_id[e.id] = idx;
        s.enemy_type_count[e.type]++;
        if (is_oil_derrick(e.type)) {
            upsert_known_oil(s, e.pos(), "enemy");
        }
        s.enemies.push_back(std::move(e));
    }

    // Neutral buildings
    const auto& narr = view["neutralBuildings"].array();
    s.neutral_buildings.reserve(narr.size());
    for (const auto& v : narr) {
        UnitInfo nb = parse_unit(v);
        int idx = static_cast<int>(s.neutral_buildings.size());
        s.neutral_by_id[nb.id] = idx;
        if (is_oil_derrick(nb.type)) {
            upsert_known_oil(s, nb.pos(), "neutral");
        }
        s.neutral_buildings.push_back(std::move(nb));
    }

    // Actions
    const auto& aarr = view["actions"].array();
    s.actions.reserve(aarr.size());
    for (const auto& v : aarr) {
        ActionInfo a;
        a.id = std::string(v["id"].string());
        a.kind = std::string(v["kind"].string());
        a.unit = std::string(v["unit"].string());
        a.type = std::string(v["type"].string());
        a.category = std::string(v["category"].string());
        a.target = std::string(v["target"].string());
        if (!v["x"].is_null() && !v["y"].is_null()) {
            a.x = static_cast<int>(v["x"].integer(-1));
            a.y = static_cast<int>(v["y"].integer(-1));
            a.has_xy = (a.x >= 0 && a.y >= 0);
        }
        int idx = static_cast<int>(s.actions.size());
        s.actions_by_kind[a.kind].push_back(idx);
        if (!a.unit.empty()) {
            s.actions_by_unit[a.unit].push_back(idx);
        }
        if (a.kind == "produce" && !a.type.empty()) {
            s.produce_action_by_type[a.type] = idx;
        }
        s.actions.push_back(std::move(a));
    }

    // Production
    for (const auto& v : view["production"].array()) {
        ProdInfo p;
        p.category = std::string(v["category"].string());
        p.type = std::string(v["type"].string());
        p.state = std::string(v["state"].string());
        p.progress = static_cast<int>(v["progress"].integer(0));
        p.queued = static_cast<int>(v["queued"].integer(0));
        s.production.push_back(std::move(p));
    }

    // Superweapons
    for (const auto& v : view["superweapons"].array()) {
        s.superweapons.push_back({std::string(v["type"].string()), std::string(v["target"].string())});
    }
    for (const auto& v : view["superweaponTimers"].array()) {
        s.sw_timers.push_back({std::string(v["type"].string()),
                               std::string(v["state"].string()),
                               static_cast<int>(v["framesRemaining"].integer(0))});
    }
    for (const auto& v : view["enemySuperweaponTimers"].array()) {
        s.enemy_sw_timers.push_back({std::string(v["player"].string()),
                                     std::string(v["type"].string()),
                                     static_cast<int>(v["displaySecondsRemaining"].integer(0))});
        if (s.enemy_superweapon_seen_frame < 0) s.enemy_superweapon_seen_frame = s.frame;
    }

    // Update initial_spawn and home_base
    if (!s.initial_spawn.valid()) {
        for (const auto& u : s.units) {
            if (is_mcv(u.type)) { s.initial_spawn = u.pos(); break; }
        }
        if (!s.initial_spawn.valid()) {
            for (const auto& b : s.buildings) {
                if (is_conyard(b.type)) { s.initial_spawn = b.pos(); break; }
            }
        }
        if (!s.initial_spawn.valid() && !s.buildings.empty()) {
            s.initial_spawn = s.buildings.front().pos();
        }
    }

    bool found_cy = false;
    for (const auto& b : s.buildings) {
        if (is_conyard(b.type)) {
            s.home_base = b.pos();
            found_cy = true;
            break;
        }
    }
    if (!found_cy && !s.buildings.empty()) {
        long long sx = 0, sy = 0;
        for (const auto& b : s.buildings) { sx += b.x; sy += b.y; }
        s.home_base = {static_cast<int>(sx / s.buildings.size()),
                       static_cast<int>(sy / s.buildings.size())};
    } else if (!found_cy && !s.home_base.valid() && s.initial_spawn.valid()) {
        s.home_base = s.initial_spawn;
    }

    // Fallback mode inference if matchInfo was absent
    if (s.mode == GameMode::Unknown) {
        if (contains_ci(s.map_name, "XMP32S8")) s.mode = GameMode::Battle;
        else if (contains_ci(s.map_name, "TOUROFEGYPT")) s.mode = GameMode::Meatgrind;
        else if (contains_ci(s.map_name, "XTsunami")) s.mode = GameMode::Navalwar;
        else if (contains_ci(s.map_name, "XMP10S4")) s.mode = GameMode::Megawealth;
        else if (s.has_building("GAPOWR") && !s.can_produce_type("GAREFN") && s.can_produce_type("GAYARD")) {
            s.mode = GameMode::Megawealth;
        }
    }

    // Initialize map starts & known oils once initial_spawn is known
    init_map_geometry(s);

    // Update MapMemory from exploredTerrain
    const auto& exp_rows = view["exploredTerrain"].array();
    if (!exp_rows.empty()) {
        std::fill(s.map.visible.begin(), s.map.visible.end(), 0);
        int water_cnt = 0;
        int land_cnt = 0;
        for (const auto& row : exp_rows) {
            int ry = static_cast<int>(row["y"].integer(-1));
            int rx = static_cast<int>(row["x"].integer(-1));
            if (ry < 0 || ry >= MapMemory::kSide || rx < 0 || rx >= MapMemory::kSide) continue;
            std::string_view cells = row["cells"].string();
            int base = ry * MapMemory::kSide;
            for (std::size_t i = 0; i < cells.size(); ++i) {
                int x = rx + static_cast<int>(i);
                if (x >= MapMemory::kSide) break;
                auto dec = ra_arena::decode_explored_cell(cells[i]);
                if (dec.kind < 0) continue;
                int idx = base + x;
                s.map.kind[idx] = static_cast<int8_t>(dec.kind);
                if (dec.visible) {
                    s.map.visible[idx] = 1;
                    s.map.last_seen_frame[idx] = s.frame;
                }
                if (dec.kind == 2) ++water_cnt;
                else ++land_cnt;
                if (x < s.map.min_x) s.map.min_x = x;
                if (x > s.map.max_x) s.map.max_x = x;
                if (ry < s.map.min_y) s.map.min_y = ry;
                if (ry > s.map.max_y) s.map.max_y = ry;
            }
        }
        s.map.water_cells = water_cnt;
        s.map.land_cells = land_cnt;
        if (water_cnt + land_cnt > 400 && water_cnt * 4 > (water_cnt + land_cnt)) {
            s.island_map = true;
        }
    }

    // Update terrain details (ore, gems, obstructed, passable)
    bool refresh_ore = (s.tick % 10 == 0 || s.map.ore_samples.empty());
    if (refresh_ore) {
        s.map.ore_samples.clear();
        s.map.gem_samples.clear();
    }
    const auto& tarr = view["terrain"].array();
    for (const auto& t : tarr) {
        int x = static_cast<int>(t["x"].integer(-1));
        int y = static_cast<int>(t["y"].integer(-1));
        if (!MapMemory::in_bounds(x, y)) continue;
        int idx = y * MapMemory::kSide + x;
        int k = static_cast<int>(t["kind"].integer(-1));
        if (k >= 0) s.map.kind[idx] = static_cast<int8_t>(k);
        if (exp_rows.empty()) s.map.visible[idx] = 1;
        s.map.last_seen_frame[idx] = s.frame;
        bool is_gem = t["gems"].boolean(false);
        s.map.gems[idx] = is_gem ? 1 : 0;
        if (!t["obstructed"].is_null()) {
            s.map.obstructed[idx] = t["obstructed"].boolean(false) ? 1 : 0;
        }
        if (!t["passable"].is_null()) {
            s.map.passable[idx] = static_cast<uint8_t>(t["passable"].integer(0) & 0xFF);
        }
        if (refresh_ore && k == 5) {
            if (is_gem) s.map.gem_samples.push_back({x, y});
            else s.map.ore_samples.push_back({x, y});
        }
    }
    if (tarr.empty() && refresh_ore) {
        for (std::uint32_t packed : grid.samples()) {
            int y = static_cast<int>(packed / 512);
            int x = static_cast<int>(packed % 512);
            int k = grid.kind_at(x, y);
            if (k == 5) {
                if (grid.gems_at(x, y) == 1) s.map.gem_samples.push_back({x, y});
                else s.map.ore_samples.push_back({x, y});
            }
        }
    }

    // Update remembered enemy buildings
    for (const auto& e : s.enemies) {
        if (e.category == "building") {
            int key = e.x * MapMemory::kSide + e.y;
            s.remembered_enemy_buildings[key] = {e.pos(), e.type, e.category, s.frame, e.health, true};
            if (is_conyard(e.type) || is_war_factory(e.type) || is_refinery(e.type) ||
                is_power_plant(e.type) || is_shipyard(e.type)) {
                if (!s.enemy_base_found || is_conyard(e.type)) {
                    s.confirmed_enemy_base = e.pos();
                    s.enemy_base_found = true;
                }
            }
        }
    }

    // Prune remembered buildings whose cells are currently visible and have no enemy building nearby
    for (auto it = s.remembered_enemy_buildings.begin(); it != s.remembered_enemy_buildings.end(); ) {
        Point p = it->second.pos;
        if (s.map.is_visible(p.x, p.y)) {
            bool still_there = false;
            for (const auto& e : s.enemies) {
                if (e.category == "building" && chebyshev(e.pos(), p) <= 2) {
                    still_there = true;
                    break;
                }
            }
            if (!still_there) {
                it = s.remembered_enemy_buildings.erase(it);
                continue;
            }
        }
        ++it;
    }

    // Prune destroyed known oils if cell is visible and absent from own/enemy/neutral
    for (auto it = s.known_oils.begin(); it != s.known_oils.end(); ) {
        Point p = it->pos;
        if (s.map.is_visible(p.x, p.y) && s.frame - it->last_seen_frame > 32) {
            bool found = false;
            for (const auto& nb : s.neutral_buildings)
                if (is_oil_derrick(nb.type) && chebyshev(nb.pos(), p) <= 2) { found = true; break; }
            if (!found) {
                for (const auto& b : s.buildings)
                    if (is_oil_derrick(b.type) && chebyshev(b.pos(), p) <= 2) { found = true; break; }
            }
            if (!found) {
                for (const auto& e : s.enemies)
                    if (is_oil_derrick(e.type) && chebyshev(e.pos(), p) <= 2) { found = true; break; }
            }
            if (!found) {
                it = s.known_oils.erase(it);
                continue;
            }
        }
        ++it;
    }

    // Advance active_scout_target_idx if current candidate start is visible and empty
    if (!s.candidate_enemy_starts.empty() && !s.enemy_base_found) {
        Point cur = s.candidate_enemy_starts[s.active_scout_target_idx % s.candidate_enemy_starts.size()];
        if (s.map.is_visible(cur.x, cur.y)) {
            bool has_enemy_near = false;
            for (const auto& e : s.enemies) {
                if (e.category == "building" && dist2(e.pos(), cur) <= 18 * 18) {
                    has_enemy_near = true;
                    break;
                }
            }
            if (!has_enemy_near) {
                s.active_scout_target_idx = (s.active_scout_target_idx + 1) % static_cast<int>(s.candidate_enemy_starts.size());
                s.predicted_enemy_base = s.candidate_enemy_starts[s.active_scout_target_idx];
            }
        }
    }

    // Threat assessment
    s.threat_near_base = 0;
    s.enemy_air_threat = 0;
    s.enemy_naval_threat = 0;
    s.enemy_tank_threat = 0;
    s.enemy_inf_threat = 0;
    for (const auto& e : s.enemies) {
        if (e.category != "building" && !is_harvester(e.type) && !is_mcv(e.type)) {
            if (s.home_base.valid() && dist2(e.pos(), s.home_base) <= 28 * 28) {
                s.threat_near_base++;
            }
        }
        if (is_aircraft_unit(e.type) || e.type == "GAAIRC" || e.type == "AMRADR") s.enemy_air_threat++;
        if (is_naval_unit(e.type) || is_shipyard(e.type)) s.enemy_naval_threat++;
        if (e.category == "vehicle" && !is_harvester(e.type) && !is_mcv(e.type) && !is_aircraft_unit(e.type)) {
            s.enemy_tank_threat++;
        }
        if (e.category == "infantry") s.enemy_inf_threat++;
        if (is_superweapon_building(e.type) && s.enemy_superweapon_seen_frame < 0) {
            s.enemy_superweapon_seen_frame = s.frame;
        }
    }
    s.early_rush_defense = (s.frame < 12000 && s.threat_near_base > 0);

    // Track stuck units & BEAG losses
    int cur_beags = s.count_unit("BEAG");
    if (cur_beags < s.prev_beag_count) {
        s.total_beags_lost += (s.prev_beag_count - cur_beags);
    }
    s.prev_beag_count = cur_beags;

    for (const auto& u : s.units) {
        auto it = s.last_unit_pos.find(u.id);
        if (it != s.last_unit_pos.end() && it->second == u.pos()) {
            s.stuck_ticks[u.id]++;
        } else {
            s.stuck_ticks[u.id] = 0;
        }
        s.last_unit_pos[u.id] = u.pos();
    }
}

}  // namespace valkyrie
