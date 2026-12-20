#include "ra_arena_bot.hpp"
#include "map_data.hpp"
#include "map_terrain.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <deque>
#include <limits>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace {

using ra_arena::Value;
using ra_arena_mapdata::MapData;
using ra_arena_mapdata::SpawnCell;

enum class Mode { Unknown, Battle, Meatgrind, Navalwar, Megawealth };

struct UnitObs {
    std::string id, type, category;
    int x = 0, y = 0, health = 100;
    std::vector<std::string> caps;
};

struct Action {
    std::string id, kind, unit, type, category, target;
    int x = -1, y = -1;
};

struct ProdObs {
    std::string category, type, state;
    int progress = 0, queued = 0;
};

struct EnemyObs {
    std::string id, type, category;
    int x = 0, y = 0, health = 100;
};

struct Sight {
    std::string type;
    int x = 0, y = 0, frame = 0;
    bool building = false;
};

struct BldMemo {
    std::string type;
    int x = 0, y = 0;
    int frame = 0;
};

struct UState {
    int last_tick = -99999;
    std::string last_kind;
    int target_x = -1, target_y = -1;
    int last_x = -99999, last_y = -99999;
    int last_move_tick = -99999;
    int last_attack_tick = -99999;
    int board_issue_tick = -99999;
    bool board_ordered = false;
    bool boarded = false;
    int assigned_well = -1;
    int transport_phase = 0;
    int last_unload_tick = -99999;
    int last_target_pick_tick = -99999;
    int last_claim_tick = -99999;
    int last_beag_tick = -99999;
    int last_beag_kind = 0;  // 1 attack, 2 march
    int role = 0;            // 1 = home guard
};

struct State {
    std::string map_name, mode_id;
    Mode mode = Mode::Unknown;
    const MapData* map = nullptr;
    int own_wp = -1;
    int own_comp = 0;
    int spawn_x = 0, spawn_y = 0;
    int base_x = 0, base_y = 0;
    bool have_base = false;
    bool mcv_march_sent = false;
    int last_mcv_march_tick = -99999;
    int last_mcv_x = -99999, last_mcv_y = -99999;
    int mcv_still_tick = -99999;
    int last_deploy_attempt_tick = -99999;
    bool relocated_ready = false;

    // terrain component labels
    bool comp_ready = false;
    int gx0 = 0, gy0 = 0, gw = 0, gh = 0;
    std::vector<int> comp;
    std::vector<std::vector<std::pair<int, int>>> comp_cells;

    std::unordered_map<std::string, UState> us;
    std::vector<Sight> sightings;
    std::vector<Sight> aa_sites;
    int last_enemy_seen_frame = -99999;
    bool saw_enemy_any = false;
    int enemy_guess_x = 0, enemy_guess_y = 0;
    int enemy_base_x = 0, enemy_base_y = 0;
    int last_enemy_base_update = -99999;
    int search_index = 0;
    int last_search_switch = -99999;
    int last_any_enemy_frame = -99999;

    // well claims: well index -> engineer id
    std::map<int, std::string> well_claim;
    std::set<std::string> seen_engineers;
    std::map<std::string, int> ready_stuck;
    std::set<std::string> cargo_order_ids;
    std::set<std::string> cargo_gone_ids;
    int mega_phase = 0;
    int mega_phase_tick = 0;
    int last_transport_log = -99999;
    int last_build_order_tick = -99999;

    // persistent enemy building memory + sweep search for stalemates
    std::vector<BldMemo> bld_memo;
    std::vector<std::pair<int, int>> sweep_points;
    int sweep_index = 0;
    int last_sweep_tick = -99999;
    int sweep_target_x = -1, sweep_target_y = -1;
    int last_superweapon_tick = -99999;
};

State g;

bool has_cap(const UnitObs& u, std::string_view cap) {
    for (const auto& c : u.caps)
        if (c == cap) return true;
    return false;
}

int dist2(int x1, int y1, int x2, int y2) {
    int dx = x1 - x2, dy = y1 - y2;
    return dx * dx + dy * dy;
}
double distd(int x1, int y1, int x2, int y2) {
    return std::hypot(double(x1 - x2), double(y1 - y2));
}

int price_of(std::string_view t) {
    static const std::map<std::string_view, int> p = {
        {"GAPOWR", 800}, {"GAREFN", 2000}, {"GAPILE", 500}, {"GAWEAP", 2000},
        {"GAAIRC", 1000}, {"GATECH", 2000}, {"GADEPT", 800}, {"GAYARD", 1000},
        {"GAPILL", 500}, {"NASAM", 1000}, {"ATESLA", 1500}, {"GAOREP", 2500},
        {"GASPYSAT", 1500}, {"GAWEAT", 5000}, {"GACSPH", 2500},
        {"BEAG", 1200}, {"MTNK", 700}, {"FV", 600}, {"SREF", 1200}, {"MGTK", 1000},
        {"CMIN", 1400},
        {"GGI", 400}, {"E1", 200}, {"ENGINEER", 500}, {"DEST", 1000},
        {"LCRF", 900}, {"AEGIS", 1200}, {"CARRIER", 2000},
    };
    auto it = p.find(t);
    return it == p.end() ? 1000 : it->second;
}

int power_cost_of(std::string_view t) {
    // positive = consumes power
    static const std::map<std::string_view, int> p = {
        {"GAREFN", 50}, {"GAPILE", 10}, {"GAWEAP", 25}, {"GAAIRC", 50},
        {"GATECH", 100}, {"GADEPT", 25}, {"GAYARD", 25}, {"GAPILL", 0},
        {"NASAM", 50}, {"ATESLA", 75}, {"GAOREP", 200}, {"GAPOWR", -200},
        {"GASPYSAT", 100}, {"GAWEAT", 200}, {"GACSPH", 200},
    };
    auto it = p.find(t);
    return it == p.end() ? 0 : it->second;
}

bool is_building_type(std::string_view t) {
    static const std::unordered_set<std::string_view> s = {
        "GACNST", "NACNST", "YACNST", "GAPOWR", "NAPOWR", "YAPOWR",
        "GAREFN", "NAREFN", "YAREFN", "GAPILE", "NAHAND", "YABRCK",
        "GAWEAP", "NAWEAP", "YAWEAP", "GAAIRC", "NARADR", "NAPSIS", "AMRADR",
        "GAYARD", "NAYARD", "YAYARD", "GATECH", "NATECH", "YATECH", "GADEPT",
        "NADEPT", "GAOREP", "GAWEAT", "GACSPH", "NAMISL", "NAIRON", "YAPPET",
        "YAGNTC", "GAPILL", "NALASR", "NASAM", "NAFLAK", "ATESLA", "TESLA",
        "YAPSYT", "NAPSIS", "GASPYSAT", "NANRCT", "YAGRND", "CAOILD", "CAOUTP",
        "CAEGYP02", "INBLULMP", "INREDLMP",
    };
    return s.count(t) > 0;
}

bool is_aa_type(std::string_view t) {
    static const std::unordered_set<std::string_view> s = {
        "NASAM", "NAFLAK", "ATESLA", "AEGIS", "HYD", "FLAKT", "YAPSYT",
        "HTK", "APOC", "NAFLAK",
    };
    return s.count(t) > 0;
}

bool is_defense_building(std::string_view t) {
    return t == "ATESLA" || t == "TESLA" || t == "GAPILL" || t == "NALASR" ||
           t == "NASAM" || t == "NAFLAK" || t == "YAPSYT";
}

bool is_mcv(std::string_view t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
bool is_harvester(std::string_view t) { return t == "CMIN" || t == "HARV" || t == "SMIN"; }
bool is_engineer(std::string_view t) { return t == "ENGINEER"; }
bool is_combat_ground(std::string_view t) {
    return t == "MTNK" || t == "FV" || t == "SREF" || t == "MGTK" || t == "GGI" ||
           t == "E1" || t == "BFRT" || t == "GGI";
}

int terrain_kind(int x, int y) {
    if (g.map_name.empty()) return -1;
    return ra_terrain::terrain_at(g.map_name, x, y);
}
bool is_water(int x, int y) { return terrain_kind(x, y) == 2; }
bool is_land(int x, int y) {
    int k = terrain_kind(x, y);
    return k >= 0 && k != 2;
}

void ensure_components() {
    if (g.comp_ready || g.map_name.empty()) return;
    for (const auto& gr : ra_terrain::k_grids) {
        if (g.map_name != gr.name) continue;
        g.gx0 = gr.x0; g.gy0 = gr.y0; g.gw = gr.w; g.gh = gr.h;
        g.comp.assign(static_cast<size_t>(gr.w) * gr.h, 0);
        int cid = 0;
        std::deque<std::pair<int, int>> q;
        for (int yy = 0; yy < gr.h; ++yy) {
            for (int xx = 0; xx < gr.w; ++xx) {
                if (g.comp[yy * gr.w + xx] != 0) continue;
                int kx = xx + gr.x0, ky = yy + gr.y0;
                int k = ra_terrain::terrain_at(g.map_name, kx, ky);
                if (k < 0 || k == 2) continue;
                ++cid;
                if (static_cast<int>(g.comp_cells.size()) <= cid) g.comp_cells.resize(cid + 1);
                g.comp[yy * gr.w + xx] = cid;
                q.push_back({xx, yy});
                while (!q.empty()) {
                    auto [cx, cy] = q.front(); q.pop_front();
                    g.comp_cells[cid].push_back({cx + gr.x0, cy + gr.y0});
                    static const int dx[4] = {1, -1, 0, 0};
                    static const int dy[4] = {0, 0, 1, -1};
                    for (int i = 0; i < 4; ++i) {
                        int nx = cx + dx[i], ny = cy + dy[i];
                        if (nx < 0 || ny < 0 || nx >= gr.w || ny >= gr.h) continue;
                        if (g.comp[ny * gr.w + nx] != 0) continue;
                        int nk = ra_terrain::terrain_at(g.map_name, nx + gr.x0, ny + gr.y0);
                        if (nk < 0 || nk == 2) continue;
                        g.comp[ny * gr.w + nx] = cid;
                        q.push_back({nx, ny});
                    }
                }
            }
        }
        g.sweep_points.clear();
        for (int yy = 0; yy < gr.h; yy += 12) {
            for (int xx = 0; xx < gr.w; xx += 12) {
                int kx = xx + gr.x0, ky = yy + gr.y0;
                int k = ra_terrain::terrain_at(g.map_name, kx, ky);
                if (k >= 0 && k != 2) g.sweep_points.push_back({kx, ky});
            }
        }
        g.comp_ready = true;
        break;
    }
}

int comp_at(int x, int y) {
    if (!g.comp_ready) return 0;
    int ix = x - g.gx0, iy = y - g.gy0;
    if (ix < 0 || iy < 0 || ix >= g.gw || iy >= g.gh) return 0;
    return g.comp[iy * g.gw + ix];
}

int spawn_waypoint_near(int x, int y) {
    if (!g.map) return -1;
    int best = -1;
    double bd = 6.0;
    for (int i = 0; i < g.map->spawn_count; ++i) {
        double d = distd(x, y, g.map->spawns[i].x, g.map->spawns[i].y);
        if (d < bd) { bd = d; best = g.map->spawns[i].waypoint; }
    }
    return best;
}

void compute_enemy_guess() {
    if (!g.map) return;
    if (g.own_wp == 0) {
        // paired wp1
    }
    int target_wp = -1;
    if (g.own_wp == 0) target_wp = 1;
    else if (g.own_wp == 1) target_wp = 0;
    else {
        for (int i = 0; i < g.map->spawn_count; ++i) {
            if (g.map->spawns[i].waypoint != g.own_wp) { target_wp = g.map->spawns[i].waypoint; break; }
        }
    }
    for (int i = 0; i < g.map->spawn_count; ++i) {
        if (g.map->spawns[i].waypoint == target_wp) {
            g.enemy_guess_x = g.map->spawns[i].x;
            g.enemy_guess_y = g.map->spawns[i].y;
            return;
        }
    }
    g.enemy_guess_x = g.spawn_x + 40;
    g.enemy_guess_y = g.spawn_y;
}

void set_map_mode(const std::string& mname, const std::string& mid) {
    if (!mname.empty()) g.map_name = mname;
    if (!mid.empty()) g.mode_id = mid;
    if (!g.map_name.empty()) {
        g.map = ra_arena_mapdata::find_map(g.map_name);
        if (g.map) {
            if (g.mode == Mode::Unknown) {
                std::string_view mm = g.map->mode;
                if (mm == "yr:battle") g.mode = Mode::Battle;
                else if (mm == "yr:meatgrind") g.mode = Mode::Meatgrind;
                else if (mm == "yr:navalwar") g.mode = Mode::Navalwar;
                else if (mm == "yr:megawealth") g.mode = Mode::Megawealth;
            }
        }
    }
    if (g.mode == Mode::Unknown && !g.mode_id.empty()) {
        if (g.mode_id == "battle") g.mode = Mode::Battle;
        else if (g.mode_id == "meatgrind") g.mode = Mode::Meatgrind;
        else if (g.mode_id == "navalwar") g.mode = Mode::Navalwar;
        else if (g.mode_id == "megawealth") g.mode = Mode::Megawealth;
    }
    if (g.map) {
        ensure_components();
    }
}

// shoreline relocation targets (MCV march destination) verified by probing
bool shore_target(int wp, int& tx, int& ty) {
    if (!g.map) return false;
    std::string_view mn = g.map->map;
    if (mn == "XTsunami.MAP") {
        switch (wp) {
            case 0: tx = 36; ty = 99; return true;
            case 1: tx = 97; ty = 30; return true;
            case 2: tx = 111; ty = 98; return true;
            case 3: tx = 105; ty = 121; return true;
        }
    } else if (mn == "XMP10S4.MAP") {
        switch (wp) {
            case 0: tx = 121; ty = 86; return true;
            case 1: tx = 77; ty = 45; return true;
            case 2: tx = 42; ty = 79; return true;
            case 3: tx = 86; ty = 117; return true;
        }
    }
    return false;
}

bool need_relocate() {
    return (g.mode == Mode::Navalwar || g.mode == Mode::Megawealth) && g.map &&
           (g.map_name == "XTsunami.MAP" || g.map_name == "XMP10S4.MAP");
}

int well_count() { return g.map ? g.map->oil_well_count : 0; }
int well_x(int i) { return g.map->oil_wells[i].x; }
int well_y(int i) { return g.map->oil_wells[i].y; }

// megawealth central-island drop cell per own spawn
bool mega_drop_for_wp(int wp, int& x, int& y) {
    switch (wp) {
        case 0: x = 107; y = 84; return true;
        case 1: x = 83; y = 62; return true;
        case 2: x = 63; y = 81; return true;
        case 3: x = 85; y = 106; return true;
    }
    return false;
}

// landing cell on island containing target waypoint (navalwar assault / megawealth enemy)
bool landing_on_spawn_island(int wp, int& x, int& y) {
    if (!g.map) return false;
    for (int i = 0; i < g.map->landing_cell_count; ++i) {
        const auto& lc = g.map->landing_cells[i];
        if (lc.spawn_waypoint == wp) { x = lc.x; y = lc.y; return true; }
    }
    for (int i = 0; i < g.map->spawn_count; ++i)
        if (g.map->spawns[i].waypoint == wp) { x = g.map->spawns[i].x; y = g.map->spawns[i].y; return true; }
    return false;
}

std::string find_prod_candidate(const std::vector<Action>& acts, const std::string& cat,
                                const std::string& type) {
    for (const auto& a : acts)
        if (a.kind == "produce" && a.category == cat && a.type == type) return a.id;
    return {};
}

int count_type_in(const std::vector<UnitObs>& v, std::string_view t) {
    int n = 0;
    for (const auto& u : v) if (u.type == t) ++n;
    return n;
}

int count_btype(const std::vector<UnitObs>& v, std::string_view t) {
    int n = 0;
    for (const auto& u : v) if (u.type == t) ++n;
    return n;
}

}  // namespace

namespace {

// ---------------------------------------------------------------------------
// Per-decision context
// ---------------------------------------------------------------------------
struct Ctx {
    const Value* view = nullptr;
    int tick = 0, frame = 0;
    int credits = 0, power_out = 0, power_drain = 0;
    std::vector<UnitObs> units, buildings;
    std::vector<EnemyObs> enemies;
    std::vector<UnitObs> neutrals;
    std::vector<ProdObs> prods;
    std::vector<Action> acts;
    std::unordered_map<std::string, EnemyObs> enemy_by_id;
    std::unordered_map<std::string, std::pair<int, int>> neutral_pos;
    std::unordered_map<std::string, std::pair<int, int>> enemy_building_pos;
    std::vector<std::pair<std::string, std::string>> superweapons;
    int cap = 128;
    bool has_explored = false;
    int step_commit = 0;

    std::vector<std::string> orders;
    std::unordered_set<std::string> used_actor;
    std::unordered_set<std::string> used_lane;

    bool full() const { return int(orders.size()) >= cap; }

    bool push_id(const std::string& id, const std::string& actor = {}, const std::string& lane = {}) {
        if (id.empty() || full()) return false;
        if (!actor.empty() && used_actor.count(actor)) return false;
        if (!lane.empty() && used_lane.count(lane)) return false;
        orders.push_back(id);
        if (!actor.empty()) used_actor.insert(actor);
        if (!lane.empty()) used_lane.insert(lane);
        return true;
    }
    bool push_req(const std::string& req, const std::string& actor, const std::string& lane = {}) {
        if (req.empty() || full()) return false;
        if (!actor.empty() && used_actor.count(actor)) return false;
        if (!lane.empty() && used_lane.count(lane)) return false;
        orders.push_back(req);
        if (!actor.empty()) used_actor.insert(actor);
        if (!lane.empty()) used_lane.insert(lane);
        return true;
    }
};

bool lane_busy(const Ctx& c, const std::string& cat) {
    for (const auto& p : c.prods)
        if (p.category == cat) return true;
    return false;
}

const UnitObs* find_unit(const Ctx& c, const std::string& id) {
    for (const auto& u : c.units) if (u.id == id) return &u;
    return nullptr;
}

int count_bld(const Ctx& c, std::string_view t) {
    int n = 0;
    for (const auto& b : c.buildings) if (b.type == t) ++n;
    return n;
}
int count_unit(const Ctx& c, std::string_view t) {
    int n = 0;
    for (const auto& u : c.units) if (u.type == t) ++n;
    return n;
}
bool has_bld_or_prod(const Ctx& c, std::string_view t) {
    for (const auto& b : c.buildings) if (b.type == t) return true;
    for (const auto& p : c.prods) if (p.type == t) return true;
    return false;
}

int available_cash(const Ctx& c) {
    int pending = 0;
    for (const auto& p : c.prods) {
        int pr = price_of(p.type);
        if (p.state == "queued") pending += pr * (1 + std::max(0, p.queued));
        else if (p.state == "ready") pending += pr * std::max(0, p.queued);
        else pending += pr * std::max(0, 100 - p.progress) / 100 + pr * std::max(0, p.queued);
    }
    return c.credits - pending - c.step_commit;
}

// ---------------------------------------------------------------------------
// Placement selection
// ---------------------------------------------------------------------------
void do_placements(Ctx& c) {
    std::vector<const Action*> places;
    for (const auto& a : c.acts) if (a.kind == "place") places.push_back(&a);
    if (places.empty()) return;

    // group by category (channel)
    std::map<std::string, std::vector<const Action*>> by_cat;
    for (const auto* a : places) by_cat[a->category.empty() ? "building" : a->category].push_back(a);

    int bx = g.base_x, by = g.base_y;
    double ex = double(g.enemy_base_x - bx), ey = double(g.enemy_base_y - by);
    double el = std::hypot(ex, ey);
    if (el < 1.0) { ex = 0; ey = -1; el = 1; }
    ex /= el; ey /= el;

    for (auto& [cat, list] : by_cat) {
        if (c.used_lane.count(cat) || c.full()) continue;
        const Action* best = nullptr;
        double best_score = 1e18;
        for (const auto* a : list) {
            double dx = 0, dy = 0;
            const std::string& t = a->type;
            if (t == "GAPOWR") { dx = -ex * 5.5 - ey * 2.0; dy = -ey * 5.5 + ex * 2.0; }
            else if (t == "GAREFN") {
                // toward nearest ore cluster rep if available; spread refineries across clusters
                const auto* sf = (g.map && g.own_wp >= 0) ? ra_arena_mapdata::find_spawn_facts(*g.map, g.own_wp) : nullptr;
                int refn = 0;
                for (const auto& b : c.buildings) if (b.type == "GAREFN") ++refn;
                int ci = 0;
                if (g.mode == Mode::Battle || g.mode == Mode::Meatgrind) ci = refn % 3;
                if (sf && sf->nearest_clusters[ci].distance > 0) {
                    double ox = sf->nearest_clusters[ci].x - bx;
                    double oy = sf->nearest_clusters[ci].y - by;
                    double ol = std::hypot(ox, oy); if (ol < 1) ol = 1;
                    dx = ox / ol * 5.0; dy = oy / ol * 5.0;
                } else if (sf && sf->nearest_clusters[0].distance > 0) {
                    double ox = sf->nearest_clusters[0].x - bx;
                    double oy = sf->nearest_clusters[0].y - by;
                    double ol = std::hypot(ox, oy); if (ol < 1) ol = 1;
                    dx = ox / ol * 5.0; dy = oy / ol * 5.0;
                } else { dx = -ex * 3.0; dy = -ey * 3.0; }
            } else if (t == "GAAIRC") { dx = -ex * 3.5 + ey * 3.5; dy = -ey * 3.5 - ex * 3.5; }
            else if (t == "GAPILE") { dx = ex * 3.0 - ey * 3.0; dy = ey * 3.0 + ex * 3.0; }
            else if (t == "GAWEAP") { dx = -ey * 5.0; dy = ex * 5.0; }
            else if (t == "GATECH" || t == "GADEPT" || t == "GAOREP" || t == "GASPYSAT" ||
                     t == "GAWEAT" || t == "GACSPH") { dx = -ex * 6.0; dy = -ey * 6.0; }
            else if (t == "GAYARD") {
                // just pick candidate nearest to base center
                dx = 0; dy = 0;
            } else if (t == "GAPILL") { dx = ex * 4.5; dy = ey * 4.5; }
            else if (t == "NASAM") { dx = ex * 5.5 - ey * 3.5; dy = ey * 5.5 + ex * 3.5; }
            else if (t == "ATESLA") { dx = ex * 5.0; dy = ey * 5.0; }
            else { dx = 0; dy = 0; }
            double px = bx + dx, py = by + dy;
            double score = distd(a->x, a->y, int(std::lround(px)), int(std::lround(py))) +
                           0.10 * distd(a->x, a->y, bx, by);
            if (score < best_score) { best_score = score; best = a; }
        }
        if (best) {
            c.push_id(best->id, {}, cat);
        }
    }
}

// ---------------------------------------------------------------------------
// Building production plan
// ---------------------------------------------------------------------------
std::string choose_building(const Ctx& c) {
    if (c.full()) return {};
    auto offered = [&](const std::string& t) {
        return !find_prod_candidate(c.acts, "building", t).empty();
    };
    std::vector<std::pair<std::string, int>> needs;
    auto add = [&](const char* t, int n) { needs.push_back({t, n}); };
    int credits = available_cash(c);
    int low_power = (c.power_out < c.power_drain + 45) ? 1 : 0;
    int t_sec = c.frame / 45;
    bool enemy_pressure = false;
    for (const auto& e : c.enemies) {
        bool bld = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
        if (!bld && distd(e.x, e.y, g.base_x, g.base_y) < 32.0) { enemy_pressure = true; break; }
    }
    int field_army = 0;
    for (const auto& u : c.units)
        if (is_combat_ground(u.type) && g.us[u.id].role != 1) ++field_army;
    bool safe = !enemy_pressure;
    bool have_army = field_army >= 6;

    if (g.mode == Mode::Battle) {
        if (low_power) add("GAPOWR", count_bld(c, "GAPOWR") + 1);
        add("GAPOWR", 1);
        add("GAREFN", 1);
        add("GAPILE", 1);
        if (t_sec > 32) add("GAREFN", 2);
        add("GAAIRC", 1);
        if (t_sec > 55) add("GAREFN", 3);
        add("GAWEAP", 1);
        if (t_sec > 105 && count_bld(c, "GATECH") < 1 &&
            c.power_drain + 100 > c.power_out - 10 && count_bld(c, "GAPOWR") < 2)
            add("GAPOWR", 2);
        if (count_bld(c, "GATECH") < 1 && t_sec > 110) add("GATECH", 1);
        if (count_bld(c, "GAREFN") < 4 && t_sec > 130) add("GAREFN", 4);
        if (count_bld(c, "GATECH") >= 1 && t_sec > 210 && safe &&
            (have_army || t_sec > 420))
            add("GAREFN", 5);
        if (count_bld(c, "GATECH") >= 1 && count_bld(c, "GAREFN") < 6 && t_sec > 340 &&
            safe && ((have_army && field_army >= 7) || t_sec > 620))
            add("GAREFN", 6);
        if (count_bld(c, "GATECH") >= 1 && count_bld(c, "GAWEAP") < 2 && t_sec > 400 &&
            count_bld(c, "GAREFN") >= 5 && safe && (have_army || t_sec > 900))
            add("GAWEAP", 2);
        if (count_bld(c, "GATECH") >= 1 && count_bld(c, "GAOREP") < 1 && t_sec > 500 &&
            count_bld(c, "GAREFN") >= 5 && safe && (have_army || t_sec > 900))
            add("GAOREP", 1);
        if (count_bld(c, "GAPOWR") < 3 && (c.power_drain + 100 > c.power_out)) add("GAPOWR", 3);
        if (count_bld(c, "GAPOWR") < 4 && c.power_drain + 150 > c.power_out) add("GAPOWR", 4);
        if (count_bld(c, "GAPOWR") < 14 && c.power_drain + 80 > c.power_out)
            add("GAPOWR", count_bld(c, "GAPOWR") + 1);
    } else if (g.mode == Mode::Meatgrind) {
        if (low_power) add("GAPOWR", count_bld(c, "GAPOWR") + 1);
        add("GAPOWR", 1);
        add("GAREFN", 1);
        add("GAPILE", 1);
        if (t_sec > 30) add("GAREFN", 2);
        add("GAWEAP", 1);
        if (t_sec > 55) add("GAREFN", 3);
        add("GAAIRC", 1);
        if (t_sec > 85) add("GAREFN", 4);
        if (t_sec > 210 && safe && (have_army || t_sec > 420)) add("GAREFN", 5);
        if (t_sec > 340 && safe && ((have_army && field_army >= 7) || t_sec > 620)) add("GAREFN", 6);
        if (count_bld(c, "GATECH") < 1 && t_sec > 115) add("GATECH", 1);
        if (count_bld(c, "GAWEAP") < 2 && t_sec > 400 && count_bld(c, "GAREFN") >= 5 &&
            safe && (have_army || t_sec > 900))
            add("GAWEAP", 2);
        if (count_bld(c, "GAPOWR") < 2 && c.power_drain + 70 > c.power_out) add("GAPOWR", 2);
        if (count_bld(c, "GAPOWR") < 3 && c.power_drain + 70 > c.power_out) add("GAPOWR", 3);
        if (count_bld(c, "GAPOWR") < 14 && c.power_drain + 80 > c.power_out)
            add("GAPOWR", count_bld(c, "GAPOWR") + 1);
    } else if (g.mode == Mode::Navalwar) {
        if (low_power) add("GAPOWR", count_bld(c, "GAPOWR") + 1);
        add("GAPOWR", 1);
        add("GAREFN", 1);
        add("GAPILE", 1);
        add("GAYARD", 1);
        add("GAAIRC", 1);
        if (t_sec > 50) add("GAREFN", 2);
        if (t_sec > 80) add("GAWEAP", 1);
        if (t_sec > 115 && count_bld(c, "GATECH") < 1 &&
            c.power_drain + 110 > c.power_out - 10 && count_bld(c, "GAPOWR") < 2)
            add("GAPOWR", 2);
        if (count_bld(c, "GATECH") < 1 && t_sec > 120) add("GATECH", 1);
        if (count_bld(c, "GAPOWR") < 3 && c.power_drain + 100 > c.power_out) add("GAPOWR", 3);
        if (t_sec > 130) add("GAREFN", 3);
        if (t_sec > 190) add("GAREFN", 4);
    } else if (g.mode == Mode::Megawealth) {
        if (low_power) add("GAPOWR", count_bld(c, "GAPOWR") + 1);
        add("GAPOWR", 1);
        add("GAYARD", 1);
        add("GAPILE", 1);
        add("GAAIRC", 1);
        if (t_sec > 95) add("GAWEAP", 1);
        if (count_bld(c, "GAPOWR") < 2 && (c.power_drain + 110 > c.power_out || t_sec > 95)) add("GAPOWR", 2);
        if (count_bld(c, "GATECH") < 1 && t_sec > 120) add("GATECH", 1);
        if (count_bld(c, "GAPOWR") < 3 && c.power_drain + 100 > c.power_out) add("GAPOWR", 3);
        if (count_bld(c, "GADEPT") < 1 && t_sec > 300) add("GADEPT", 1);
    }

    for (auto& [type, target] : needs) {
        int have = count_bld(c, type);
        if (have >= target) continue;
        if (!offered(type)) continue;
        (void)credits;
        return type;
    }
    return {};
}

// ---------------------------------------------------------------------------
// Defense production plan
// ---------------------------------------------------------------------------
std::string choose_defense(const Ctx& c) {
    if (c.full()) return {};
    auto offered = [&](const char* t) {
        return !find_prod_candidate(c.acts, "defense", t).empty();
    };
    int sec = c.frame / 45;
    bool enemy_near = false;
    for (const auto& e : c.enemies)
        if (!is_building_type(e.type) && distd(e.x, e.y, g.base_x, g.base_y) < 28) enemy_near = true;
    bool lowpower = c.power_out < c.power_drain + 30;

    int pill = count_bld(c, "GAPILL");
    int sam = count_bld(c, "NASAM");
    int prism = count_bld(c, "ATESLA");

    if (g.mode == Mode::Navalwar) {
        if (pill < 1 && sec > 40 && offered("GAPILL")) return "GAPILL";
        if (pill < 2 && sec > 75 && offered("GAPILL")) return "GAPILL";
        if (prism < 1 && sec > 100 && offered("ATESLA") && !lowpower) return "ATESLA";
        if (sam < 1 && sec > 150 && offered("NASAM") && !lowpower) return "NASAM";
        if (pill < 3 && sec > 180 && offered("GAPILL")) return "GAPILL";
        if (prism < 2 && sec > 210 && offered("ATESLA") && !lowpower) return "ATESLA";
        return {};
    }
    if (g.mode == Mode::Megawealth) {
        if (pill < 1 && sec > 60 && offered("GAPILL")) return "GAPILL";
        if (pill < 2 && sec > 110 && offered("GAPILL")) return "GAPILL";
        if (prism < 1 && sec > 130 && offered("ATESLA") && !lowpower) return "ATESLA";
        if (sam < 1 && sec > 190 && offered("NASAM") && !lowpower) return "NASAM";
        if (pill < 3 && sec > 220 && offered("GAPILL")) return "GAPILL";
        return {};
    }
    if (g.mode == Mode::Battle || g.mode == Mode::Meatgrind) {
        if (pill < 1 && (sec > 32 || enemy_near) && offered("GAPILL")) return "GAPILL";
        if (pill < 2 && sec > 60 && offered("GAPILL")) return "GAPILL";
        if (prism < 1 && sec > 82 && offered("ATESLA") && !lowpower) return "ATESLA";
        if (pill < 3 && sec > 105 && offered("GAPILL")) return "GAPILL";
        if (g.mode == Mode::Meatgrind && pill < 4 && sec > 130 && offered("GAPILL")) return "GAPILL";
        if (prism < 2 && sec > 145 && offered("ATESLA") && !lowpower) return "ATESLA";
        if (g.mode == Mode::Battle && sam < 1 && sec > 170 && offered("NASAM") && !lowpower) return "NASAM";
        if (pill < 4 && sec > 190 && offered("GAPILL")) return "GAPILL";
        if (g.mode == Mode::Meatgrind && pill < 5 && sec > 190 && offered("GAPILL")) return "GAPILL";
        if (prism < 3 && sec > 210 && offered("ATESLA") && !lowpower) return "ATESLA";
        if (g.mode == Mode::Battle && pill < 5 && sec > 250 && offered("GAPILL")) return "GAPILL";
        if (g.mode == Mode::Battle && sam < 2 && sec > 270 && offered("NASAM") && !lowpower) return "NASAM";
        if (g.mode == Mode::Meatgrind && pill < 6 && sec > 280 && offered("GAPILL")) return "GAPILL";
        if (g.mode == Mode::Battle && prism < 4 && sec > 320 && offered("ATESLA") && !lowpower) return "ATESLA";
        if (g.mode == Mode::Battle && count_bld(c, "GATECH") >= 1) {
            bool pressure = false;
            for (const auto& e : c.enemies) {
                bool bld = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
                if (!bld && distd(e.x, e.y, g.base_x, g.base_y) < 32.0) { pressure = true; break; }
            }
            int field_army = 0;
            for (const auto& u : c.units)
                if (is_combat_ground(u.type) && g.us[u.id].role != 1) ++field_army;
            if (!pressure && count_bld(c, "GASPYSAT") < 1 && sec > 540 &&
                offered("GASPYSAT") && !lowpower)
                return "GASPYSAT";
            if (!pressure && count_bld(c, "GAWEAT") < 1 && sec > 700 &&
                count_bld(c, "GAREFN") >= 5 && (field_army >= 6 || sec > 1000) &&
                offered("GAWEAT") && !lowpower)
                return "GAWEAT";
        }
        return {};
    }
    return {};
}

// ---------------------------------------------------------------------------
// Unit production selection
// ---------------------------------------------------------------------------
bool any_own_well_unowned(const Ctx& c, int only_comp = -1) {
    for (int i = 0; i < well_count(); ++i) {
        int wx = well_x(i), wy = well_y(i);
        bool owned = false;
        for (const auto& b : c.buildings)
            if (b.type == "CAOILD" && dist2(b.x, b.y, wx, wy) <= 9) { owned = true; break; }
        if (owned) continue;
        if (only_comp >= 0 && comp_at(wx, wy) != only_comp) continue;
        return true;
    }
    return false;
}

int own_wells_captured(const Ctx& c) {
    int n = 0;
    for (int i = 0; i < well_count(); ++i) {
        for (const auto& b : c.buildings)
            if (b.type == "CAOILD" && dist2(b.x, b.y, well_x(i), well_y(i)) <= 9) { ++n; break; }
    }
    return n;
}

std::string choose_infantry(const Ctx& c) {
    auto off = [&](const char* t) { return !find_prod_candidate(c.acts, "infantry", t).empty(); };
    int eng = count_unit(c, "ENGINEER");
    int ggi = count_unit(c, "GGI");
    int e1 = count_unit(c, "E1");
    int sec = c.frame / 45;
    if (g.mode == Mode::Megawealth) {
        if (eng < 6 && off("ENGINEER")) return "ENGINEER";
        if (ggi < 5 && off("GGI")) return "GGI";
        if (eng < 8 && sec > 140 && off("ENGINEER")) return "ENGINEER";
        if (ggi < 8 && sec > 150 && off("GGI")) return "GGI";
        return {};
    }
    if (g.mode == Mode::Navalwar) {
        int own_uncaptured = 0;
        for (int i = 0; i < well_count(); ++i) {
            if (comp_at(well_x(i), well_y(i)) != g.own_comp) continue;
            bool owned = false;
            for (const auto& b : c.buildings)
                if (b.type == "CAOILD" && dist2(b.x, b.y, well_x(i), well_y(i)) <= 9) { owned = true; break; }
            if (!owned) ++own_uncaptured;
        }
        if (own_uncaptured > 0 && eng < own_uncaptured && off("ENGINEER"))
            return "ENGINEER";
        if (ggi < 4 && off("GGI")) return "GGI";
        if (sec > 150 && eng < 4 && off("ENGINEER")) return "ENGINEER";
        if (ggi < 6 && sec > 180 && off("GGI")) return "GGI";
        return {};
    }
    // Battle / Meatgrind
    if (g.mode == Mode::Battle && eng < 1 && sec > 90 && off("ENGINEER"))
        return "ENGINEER";
    if (g.mode == Mode::Battle && sec > 200 && eng < 2 && c.credits > 400 && off("ENGINEER"))
        return "ENGINEER";
    if (g.mode == Mode::Meatgrind && sec > 220 && eng < 2 && c.credits > 400 && off("ENGINEER"))
        return "ENGINEER";
    int total = ggi + e1;
    if (total % 3 == 2 && off("E1")) return "E1";
    if (off("GGI")) return "GGI";
    if (off("E1")) return "E1";
    return {};
}

std::string choose_vehicle(const Ctx& c) {
    auto off = [&](const char* t) { return !find_prod_candidate(c.acts, "vehicle", t).empty(); };
    int mtnk = count_unit(c, "MTNK");
    int fv = count_unit(c, "FV");
    int sref = count_unit(c, "SREF");
    int sec = c.frame / 45;
    if (g.mode == Mode::Navalwar) {
        if (!off("FV")) return {};
        if (fv < 2 && sec > 150) return "FV";
        return {};
    }
    if (g.mode == Mode::Megawealth) {
        if (!off("MTNK") && !off("FV")) return {};
        if (count_bld(c, "GAWEAP") < 1) return {};
        if (off("MTNK") && mtnk < 6) {
            if ((mtnk + fv) % 4 == 3 && off("FV")) return "FV";
            return "MTNK";
        }
        return {};
    }
    // Battle / Meatgrind
    int mgtk = count_unit(c, "MGTK");
    {
        int refs = count_bld(c, "GAREFN");
        int cmin = count_unit(c, "CMIN");
        if (off("CMIN") && sec > 70) {
            if (cmin < refs) return "CMIN";
            if (refs >= 5 && cmin < refs + 1 && sec > 300) return "CMIN";
        }
    }
    if (g.mode == Mode::Battle && off("SREF") && sref < 12 && sref <= mtnk + 3)
        return "SREF";
    if (g.mode == Mode::Battle && off("MGTK") && mgtk < 4 && sec > 200 &&
        (sref >= 6 || !off("SREF")))
        return "MGTK";
    if (off("MTNK")) {
        if ((mtnk + fv + sref + mgtk) % 3 == 2 && off("FV")) return "FV";
        return "MTNK";
    }
    if (g.mode == Mode::Battle && off("SREF")) return "SREF";
    if (off("FV")) return "FV";
    return {};
}

std::string choose_aircraft(const Ctx& c) {
    auto off = [&](const char* t) { return !find_prod_candidate(c.acts, "aircraft", t).empty(); };
    if (!off("BEAG")) return {};
    int beag = count_unit(c, "BEAG");
    int aa = 0;
    for (const auto& s : g.aa_sites)
        if (c.frame - s.frame < 3000) ++aa;
    int target;
    if (g.mode == Mode::Megawealth || g.mode == Mode::Navalwar)
        target = 3 - std::min(1, aa);
    else
        target = (g.mode == Mode::Battle && aa == 0 && c.frame / 45 > 180) ? 2 : 1;
    if (target < 1) target = 1;
    if (beag < target) return "BEAG";
    return {};
}

std::string choose_naval(const Ctx& c) {
    auto off = [&](const char* t) { return !find_prod_candidate(c.acts, "naval", t).empty(); };
    int dest = count_unit(c, "DEST");
    int lcrf = count_unit(c, "LCRF");
    int aegis = count_unit(c, "AEGIS");
    int carrier = count_unit(c, "CARRIER");
    int sec = c.frame / 45;
    if (g.mode == Mode::Megawealth) {
        if (lcrf < 1 && off("LCRF")) return "LCRF";
        if (dest < 1 && off("DEST")) return "DEST";
        if (aegis < 1 && off("AEGIS")) return "AEGIS";
        if (carrier < 2 && off("CARRIER") && count_bld(c, "GATECH") >= 1) return "CARRIER";
        if (dest < 6 && off("DEST")) return "DEST";
        if (aegis < 2 && off("AEGIS")) return "AEGIS";
        return {};
    }
    if (g.mode == Mode::Navalwar) {
        if (dest < 1 && off("DEST")) return "DEST";
        if (lcrf < 1 && dest >= 1 && off("LCRF")) return "LCRF";
        if (aegis < 1 && off("AEGIS")) return "AEGIS";
        if (carrier < 2 && off("CARRIER") && count_bld(c, "GATECH") >= 1) return "CARRIER";
        if (dest < 8 && off("DEST")) return "DEST";
        if (aegis < 2 && off("AEGIS")) return "AEGIS";
        return {};
    }
    return {};
}

// ---------------------------------------------------------------------------
// Target scoring
// ---------------------------------------------------------------------------
int type_priority_ground(const std::string& t, bool building) {
    if (building) {
        if (t == "GACNST" || t == "NACNST" || t == "YACNST") return 190;
        if (t == "GAREFN" || t == "NAREFN" || t == "YAREFN") return 170;
        if (t == "GAWEAP" || t == "NAWEAP" || t == "YAWEAP" || t == "GAYARD" || t == "NAYARD" || t == "YAYARD") return 160;
        if (t == "GAAIRC" || t == "NARADR" || t == "NAPSIS" || t == "GATECH" || t == "NATECH" || t == "YATECH") return 155;
        if (t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR") return 140;
        if (t == "GAWEAT" || t == "GACSPH" || t == "NAMISL" || t == "NAIRON" || t == "YAPPET" || t == "YAGNTC") return 165;
        if (t == "ATESLA" || t == "TESLA" || t == "GAPILL" || t == "NALASR" || t == "NASAM" || t == "NAFLAK") return 120;
        return 100;
    }
    if (is_harvester(t)) return 170;
    if (t == "AMCV" || t == "SMCV" || t == "PCV") return 180;
    if (t == "ENGINEER") return 120;
    if (t == "V3" || t == "SREF" || t == "MGTK" || t == "DESO" || t == "SNIPE" || t == "TTNK" || t == "TNKD") return 145;
    if (t == "APOC" || t == "BFRT" || t == "ZEP" || t == "KIROV" || t == "BEAG" || t == "ORCA" || t == "SHAD") return 135;
    if (t == "DEST" || t == "SUB" || t == "DRED" || t == "BSUB" || t == "CARRIER" || t == "AEGIS" || t == "HYD" || t == "SQD") return 130;
    if (t == "MTNK" || t == "HTNK" || t == "FV" || t == "HTK" || t == "LTNK" || t == "YTNK" || t == "MIND" || t == "TERROR") return 115;
    if (t == "GGI" || t == "E1" || t == "E2" || t == "FLAKT" || t == "INIT" || t == "BRUTE" || t == "DOG") return 75;
    return 90;
}

int type_priority_beag(const std::string& t, bool building) {
    if (building) {
        if (t == "GAREFN" || t == "NAREFN" || t == "YAREFN") return 190;
        if (t == "GACNST" || t == "NACNST" || t == "YACNST") return 185;
        if (t == "GAPOWR" || t == "NAPOWR" || t == "YAPOWR") return 165;
        if (t == "GAWEAP" || t == "NAWEAP" || t == "YAWEAP" || t == "GAYARD" || t == "NAYARD" || t == "YAYARD") return 155;
        if (t == "GAAIRC" || t == "NARADR" || t == "NAPSIS") return 150;
        if (t == "GATECH" || t == "NATECH" || t == "YATECH") return 160;
        if (t == "GAWEAT" || t == "GACSPH" || t == "NAMISL" || t == "NAIRON" || t == "YAPPET" || t == "YAGNTC") return 175;
        if (t == "ATESLA" || t == "TESLA" || t == "GAPILL" || t == "NALASR" || t == "NASAM" || t == "NAFLAK") return 80;
        return 100;
    }
    if (is_harvester(t)) return 210;
    if (t == "ENGINEER") return 160;
    if (t == "V3" || t == "SREF" || t == "MGTK" || t == "DESO" || t == "SNIPE") return 155;
    if (t == "APOC" || t == "ZEP" || t == "KIROV") return 90;
    if (t == "DEST" || t == "SUB" || t == "DRED" || t == "BSUB" || t == "CARRIER" || t == "AEGIS" || t == "HYD" || t == "SQD") return 135;
    if (t == "MTNK" || t == "HTNK" || t == "FV" || t == "HTK") return 110;
    if (t == "GGI" || t == "E1" || t == "E2" || t == "FLAKT" || t == "INIT") return 70;
    return 85;
}

bool target_near_aa(const Ctx& c, int x, int y, int radius = 12) {
    for (const auto& s : g.aa_sites) {
        if (s.frame < c.frame - 2600) continue;
        if (distd(x, y, s.x, s.y) <= radius) return true;
    }
    return false;
}

void update_sightings(Ctx& c) {
    for (const auto& e : c.enemies) {
        bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
        // look for existing
        bool found = false;
        for (auto it = g.sightings.begin(); it != g.sightings.end();) {
            if (it->type == e.type && std::abs(it->x - e.x) <= 1 && std::abs(it->y - e.y) <= 1) {
                it->x = e.x; it->y = e.y; it->frame = c.frame; it->building = building;
                found = true; ++it;
            } else ++it;
        }
        if (!found) g.sightings.push_back({e.type, e.x, e.y, c.frame, building});
        g.saw_enemy_any = true;
        g.last_enemy_seen_frame = c.frame;
        g.last_any_enemy_frame = c.frame;
        if (building) {
            g.last_enemy_base_update = c.frame;
            bool bfound = false;
            for (auto& m : g.bld_memo) {
                if (m.type == e.type && std::abs(m.x - e.x) <= 1 && std::abs(m.y - e.y) <= 1) {
                    m.x = e.x; m.y = e.y; m.frame = c.frame; bfound = true; break;
                }
            }
            if (!bfound) g.bld_memo.push_back({e.type, e.x, e.y, c.frame});
        }
    }
    // drop remembered buildings that our units are standing on without seeing them
    if (!g.bld_memo.empty()) {
        g.bld_memo.erase(std::remove_if(g.bld_memo.begin(), g.bld_memo.end(), [&](const BldMemo& m) {
            if (c.frame - m.frame < 400) return false;
            bool unit_close = false;
            for (const auto& u : c.units) {
                if (!is_combat_ground(u.type)) continue;
                if (distd(u.x, u.y, m.x, m.y) < 5.5) { unit_close = true; break; }
            }
            if (!unit_close) return false;
            for (const auto& e : c.enemies) {
                bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
                if (building && distd(e.x, e.y, m.x, m.y) < 5.0) return false;
            }
            return true;
        }), g.bld_memo.end());
        if (g.bld_memo.size() > 120) {
            size_t oldest = 0;
            for (size_t i = 1; i < g.bld_memo.size(); ++i)
                if (g.bld_memo[i].frame < g.bld_memo[oldest].frame) oldest = i;
            g.bld_memo.erase(g.bld_memo.begin() + oldest);
        }
    }
    // prune old
    if (g.sightings.size() > 300) {
        g.sightings.erase(std::remove_if(g.sightings.begin(), g.sightings.end(),
            [&](const Sight& s) { return c.frame - s.frame > 6000; }), g.sightings.end());
    }
    // aa sites
    for (const auto& e : c.enemies) {
        if (!is_aa_type(e.type)) continue;
        bool found = false;
        for (auto& s : g.aa_sites)
            if (s.type == e.type && std::abs(s.x - e.x) <= 1 && std::abs(s.y - e.y) <= 1) {
                s.x = e.x; s.y = e.y; s.frame = c.frame; found = true; break;
            }
        if (!found) g.aa_sites.push_back({e.type, e.x, e.y, c.frame, false});
    }
    if (g.aa_sites.size() > 100) {
        g.aa_sites.erase(std::remove_if(g.aa_sites.begin(), g.aa_sites.end(),
            [&](const Sight& s) { return c.frame - s.frame > 4000; }), g.aa_sites.end());
    }
    // update enemy base estimate from recent building sightings
    int bx = 0, by = 0, n = 0;
    for (const auto& s : g.sightings) {
        if (!s.building) continue;
        if (c.frame - s.frame > 2500) continue;
        bx += s.x; by += s.y; ++n;
    }
    if (n > 0) {
        g.enemy_base_x = bx / n;
        g.enemy_base_y = by / n;
    } else {
        g.enemy_base_x = g.enemy_guess_x;
        g.enemy_base_y = g.enemy_guess_y;
        // if searching for enemy without sightings, rotate among spawn candidates
        if (!g.saw_enemy_any && g.map && c.frame - g.last_search_switch > 1800) {
            int idx = g.search_index++ % g.map->spawn_count;
            const auto& sp = g.map->spawns[idx];
            if (sp.waypoint != g.own_wp) {
                g.enemy_base_x = sp.x;
                g.enemy_base_y = sp.y;
                g.last_search_switch = c.frame;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Unit micro helpers
// ---------------------------------------------------------------------------
const Action* best_attack_candidate(const Ctx& c, const std::string& actor,
                                    bool beag_mode, double* out_score = nullptr,
                                    const std::string& focus_id = {}) {
    const UnitObs* self = find_unit(c, actor);
    if (!self) return nullptr;
    const Action* best = nullptr;
    double best_score = -1e18;
    for (const auto& a : c.acts) {
        if (a.kind != "attack" || a.unit != actor) continue;
        auto it = c.enemy_by_id.find(a.target);
        if (it == c.enemy_by_id.end()) continue;
        const auto& e = it->second;
        bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
        if (beag_mode && target_near_aa(c, e.x, e.y, 12)) continue;
        int pr = beag_mode ? type_priority_beag(e.type, building) : type_priority_ground(e.type, building);
        double d = distd(self->x, self->y, e.x, e.y);
        double score = pr;
        if (!beag_mode) {
            // nearby threats matter
            double base_d = distd(e.x, e.y, g.base_x, g.base_y);
            if (!building && base_d < 25) score += 60;
            score += 0.25 * (100 - e.health);
            if (building && is_defense_building(e.type) && d < 12.0) score += 38;
            if (!focus_id.empty() && e.id == focus_id) score += 45;
            score -= 0.7 * d;
        } else {
            score -= 0.15 * d;
        }
        if (score > best_score) { best_score = score; best = &a; }
    }
    if (out_score) *out_score = best_score;
    return best;
}

void issue_march_req(Ctx& c, const UnitObs& u, const std::string& kind, int tx, int ty, UState& st) {
    if (!has_cap(u, kind)) return;
    if (tx < 0 || ty < 0 || tx > 511 || ty > 511) return;
    if (g.mode == Mode::Unknown) return;
    std::string req;
    if (kind == "march") req = ra_arena::request::march(c.tick, u.id, tx, ty);
    else if (kind == "attack_march") req = ra_arena::request::attack_march(c.tick, u.id, tx, ty);
    else if (kind == "move") req = ra_arena::request::move(c.tick, u.id, tx, ty);
    else return;
    if (c.push_req(req, u.id)) {
        st.last_tick = c.tick;
        st.last_kind = kind;
        st.target_x = tx; st.target_y = ty;
    }
}

// ---------------------------------------------------------------------------
// Engineer / capture micro
// ---------------------------------------------------------------------------
bool well_owned_by_us(const Ctx& c, int wi) {
    int wx = well_x(wi), wy = well_y(wi);
    for (const auto& b : c.buildings)
        if (b.type == "CAOILD" && dist2(b.x, b.y, wx, wy) <= 9) return true;
    return false;
}
bool well_owned_by_enemy(const Ctx& c, int wi) {
    int wx = well_x(wi), wy = well_y(wi);
    for (const auto& e : c.enemies)
        if (e.type == "CAOILD" && dist2(e.x, e.y, wx, wy) <= 9) return true;
    return false;
}

int visible_neutral_well_index(const Ctx& c, const std::string& target_id) {
    auto it = c.neutral_pos.find(target_id);
    if (it == c.neutral_pos.end()) return -1;
    int px = it->second.first, py = it->second.second;
    int best = -1, bd = 25;
    for (int i = 0; i < well_count(); ++i) {
        int d = dist2(px, py, well_x(i), well_y(i));
        if (d < bd) { bd = d; best = i; }
    }
    return best;
}

void micro_engineers(Ctx& c) {
    // validate existing claims
    std::set<int> claimed;
    for (auto it = g.well_claim.begin(); it != g.well_claim.end();) {
        const UnitObs* u = find_unit(c, it->second);
        int wi = it->first;
        bool valid = u && is_engineer(u->type) && !well_owned_by_us(c, wi) &&
                     !well_owned_by_enemy(c, wi) && comp_at(u->x, u->y) == comp_at(well_x(wi), well_y(wi));
        if (!valid) {
            auto uu = g.us.find(it->second);
            if (uu != g.us.end()) uu->second.assigned_well = -1;
            it = g.well_claim.erase(it);
        } else {
            claimed.insert(wi);
            auto uu = g.us.find(it->second);
            if (uu != g.us.end()) uu->second.assigned_well = wi;
            ++it;
        }
    }

    for (const auto& u : c.units) {
        if (!is_engineer(u.type)) continue;
        if (c.used_actor.count(u.id)) continue;
        UState& st = g.us[u.id];
        int uc = comp_at(u.x, u.y);

        // Don't claim while engineer is on home island in megawealth and transport is loading it.
        bool mega_cargo = (g.mode == Mode::Megawealth && uc == g.own_comp);

        // ensure assignment
        int wi = st.assigned_well;
        if (wi >= 0 && (well_owned_by_us(c, wi) || well_owned_by_enemy(c, wi) ||
                        comp_at(well_x(wi), well_y(wi)) != uc)) {
            g.well_claim.erase(wi);
            wi = -1;
            st.assigned_well = -1;
        }
        if (wi < 0 && !mega_cargo && well_count() > 0) {
            int best = -1; double bd = 1e9;
            for (int i = 0; i < well_count(); ++i) {
                if (claimed.count(i) || well_owned_by_us(c, i) || well_owned_by_enemy(c, i)) continue;
                if (comp_at(well_x(i), well_y(i)) != uc) continue;
                double d = distd(u.x, u.y, well_x(i), well_y(i));
                if (d < bd) { bd = d; best = i; }
            }
            if (best >= 0) {
                wi = best; claimed.insert(wi); g.well_claim[wi] = u.id; st.assigned_well = wi;
            }
        }
        if (wi < 0) {
            if (!mega_cargo) {
                // capture enemy buildings if near enough / expeditionary
                const Action* ecap = nullptr;
                double bestd = 1e18;
                for (const auto& a : c.acts) {
                    if (a.kind != "capture" || a.unit != u.id) continue;
                    auto it = c.enemy_by_id.find(a.target);
                    if (it == c.enemy_by_id.end()) continue;
                    bool building = (it->second.category == "building") ||
                                    (it->second.category.empty() && is_building_type(it->second.type));
                    if (!building) continue;
                    double d = distd(u.x, u.y, it->second.x, it->second.y);
                    bool land_mode = (g.mode == Mode::Battle || g.mode == Mode::Meatgrind);
                    bool far_ok = land_mode || (comp_at(u.x, u.y) != g.own_comp) || d < 22;
                    if (!far_ok) continue;
                    double sc = type_priority_ground(it->second.type, true) - d;
                    if (sc > -bestd) { bestd = -sc; ecap = &a; }
                }
                if (ecap) {
                    bool reissue = (st.last_kind != "capture" || st.target_x != ecap->x || st.target_y != ecap->y);
                    if (!reissue && c.tick - st.last_tick > 120) reissue = true;
                    if (reissue) {
                        if (c.push_id(ecap->id, u.id)) {
                            st.last_tick = c.tick; st.last_kind = "capture";
                            st.target_x = ecap->x; st.target_y = ecap->y;
                        }
                    }
                    continue;
                }
                bool land_mode = (g.mode == Mode::Battle || g.mode == Mode::Meatgrind);
                if ((comp_at(u.x, u.y) != g.own_comp || land_mode) && has_cap(u, "march")) {
                    // walk toward enemy base / nearest known enemy building
                    int tx = g.enemy_base_x, ty = g.enemy_base_y;
                    if (land_mode) {
                        double best_sc = -1e18;
                        bool have = false;
                        for (const auto& e : c.enemies) {
                            bool building = (e.category == "building") ||
                                            (e.category.empty() && is_building_type(e.type));
                            if (!building) continue;
                            double sc = type_priority_ground(e.type, true) - 0.6 * distd(u.x, u.y, e.x, e.y);
                            if (sc > best_sc) { best_sc = sc; tx = e.x; ty = e.y; have = true; }
                        }
                        if (!have) {
                            for (const auto& m : g.bld_memo) {
                                double sc = type_priority_ground(m.type, true) - 0.6 * distd(u.x, u.y, m.x, m.y);
                                if (sc > best_sc) { best_sc = sc; tx = m.x; ty = m.y; have = true; }
                            }
                        }
                        int sec = c.frame / 45;
                        bool army_near = false;
                        for (const auto& cu : c.units) {
                            if (!is_combat_ground(cu.type)) continue;
                            if (distd(cu.x, cu.y, tx, ty) < 18.0) { army_near = true; break; }
                        }
                        bool can_go = (sec > (g.mode == Mode::Battle ? 200 : 230)) || army_near;
                        if (sec < 150 && !army_near) can_go = false;
                        if (!can_go) continue;
                    }
                    if (comp_at(tx, ty) == comp_at(u.x, u.y)) {
                        if (st.last_kind != "march" || st.target_x != tx || st.target_y != ty ||
                            c.tick - st.last_tick > 80) {
                            if (distd(u.x, u.y, tx, ty) > 2.0)
                                issue_march_req(c, u, "march", tx, ty, st);
                        }
                    }
                }
            }
            continue;
        }

        // capture candidate?
        const Action* cap = nullptr;
        for (const auto& a : c.acts) {
            if (a.kind != "capture" || a.unit != u.id) continue;
            if (visible_neutral_well_index(c, a.target) == wi) { cap = &a; break; }
        }
        if (cap) {
            bool reissue = (st.last_kind != "capture" || st.target_x != well_x(wi) || st.target_y != well_y(wi));
            if (!reissue && c.tick - st.last_tick > 120) reissue = true;
            if (reissue) {
                if (c.push_id(cap->id, u.id)) {
                    st.last_tick = c.tick; st.last_kind = "capture";
                    st.target_x = well_x(wi); st.target_y = well_y(wi);
                }
            }
            continue;
        }
        // need to walk toward well (only if same component)
        int wx = well_x(wi), wy = well_y(wi);
        bool need_move = (st.last_kind != "march" || st.target_x != wx || st.target_y != wy ||
                          c.tick - st.last_tick > 90);
        if (need_move && has_cap(u, "march")) {
            if (distd(u.x, u.y, wx, wy) > 2.0) {
                issue_march_req(c, u, "march", wx, wy, st);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Megawealth transport (LCRF) + naval assault transport
// ---------------------------------------------------------------------------
bool mega_transport_needed(const Ctx& c) {
    // any unowned well on a different component than own_comp
    for (int i = 0; i < well_count(); ++i) {
        if (well_owned_by_us(c, i) || well_owned_by_enemy(c, i)) continue;
        int wc = comp_at(well_x(i), well_y(i));
        if (wc != g.own_comp) return true;
    }
    return false;
}

void micro_transports(Ctx& c) {
    if (g.mode != Mode::Megawealth) return;
    for (const auto& u : c.units) {
        if (u.type != "LCRF") continue;
        if (c.used_actor.count(u.id)) continue;
        UState& st = g.us[u.id];
        int uc = comp_at(u.x, u.y);
        bool want_go = false;
        int tx = 0, ty = 0;
        if (g.mode == Mode::Megawealth) {
            if (!mega_transport_needed(c)) continue;
            std::map<int, std::vector<int>> by_comp;
            for (int i = 0; i < well_count(); ++i) {
                if (well_owned_by_us(c, i) || well_owned_by_enemy(c, i)) continue;
                int wc = comp_at(well_x(i), well_y(i));
                if (wc != g.own_comp) by_comp[wc].push_back(i);
            }
            if (by_comp.empty()) continue;
            int bestc = -1; size_t bestn = 0; double bestd = 1e9;
            for (auto& [wc, ws] : by_comp) {
                double d = 0;
                for (int wi : ws) d += distd(well_x(wi), well_y(wi), g.base_x, g.base_y);
                d /= double(ws.size());
                if (ws.size() > bestn || (ws.size() == bestn && d < bestd)) {
                    bestn = ws.size(); bestd = d; bestc = wc;
                }
            }
            const Action* unload = nullptr;
            for (const auto& a : c.acts)
                if (a.kind == "unload" && a.unit == u.id) { unload = &a; break; }
            int dx = 0, dy = 0;
            bool have_drop = false;
            const int cand[][2] = {{105,90},{69,93},{83,62},{63,81},{85,106},{107,84},{100,90},{80,80}};
            for (auto& cc : cand) {
                if (bestc != 0 && comp_at(cc[0], cc[1]) == bestc) { dx = cc[0]; dy = cc[1]; have_drop = true; break; }
            }
            if (!have_drop) {
                if (!mega_drop_for_wp(g.own_wp, dx, dy)) continue;
            }
            bool any_board = false;
            for (auto& [id, es] : g.us) if (es.board_ordered) { any_board = true; break; }
            if (uc != g.own_comp && !any_board) {
                // bring transport to base (land) to start loading
                tx = g.base_x; ty = g.base_y; want_go = true;
                if (want_go && has_cap(u, "march")) {
                    bool reissue = (st.last_kind != "march" || st.target_x != tx || st.target_y != ty ||
                                    c.tick - st.last_tick > 25);
                    if (distd(u.x, u.y, tx, ty) > 1.5 && reissue)
                        issue_march_req(c, u, "march", tx, ty, st);
                }
                continue;
            }
            if (uc == g.own_comp) {
                int home_eng = 0;
                for (const auto& e : c.units)
                    if (is_engineer(e.type) && comp_at(e.x, e.y) == g.own_comp) ++home_eng;
                int boarded = 0;
                for (auto& [id, es] : g.us) {
                    if (!es.board_ordered) continue;
                    if (!find_unit(c, id) && !es.boarded) es.boarded = true;
                    if (es.boarded && find_unit(c, id) == nullptr) ++boarded;
                }
                if (home_eng > 0) continue;
                if (boarded == 0) continue;
                int total_eng = int(g.seen_engineers.size());
                if (boarded < 2 && c.frame / 45 < 100) continue;
                if (total_eng < 6 && c.frame / 45 < 100 && c.credits > 500) continue;
                tx = dx; ty = dy; want_go = true;
            } else {
                tx = dx; ty = dy;
                if (unload) {
                    if (c.tick - st.last_unload_tick > 3) {
                        if (c.push_id(unload->id, u.id)) {
                            st.last_unload_tick = c.tick;
                            st.last_tick = c.tick; st.last_kind = "unload";
                        }
                    }
                    continue;
                }
                if (uc == comp_at(dx, dy)) continue;
                want_go = true;
            }
        }
        if (want_go && has_cap(u, "march")) {
            bool reissue = (st.last_kind != "march" || st.target_x != tx || st.target_y != ty ||
                            c.tick - st.last_tick > 30);
            if (distd(u.x, u.y, tx, ty) > 1.5 && reissue) {
                issue_march_req(c, u, "march", tx, ty, st);
            }
        }
    }
    // Boarding orders for engineers
    const UnitObs* lcrf = nullptr;
    for (const auto& u : c.units) if (u.type == "LCRF") { lcrf = &u; break; }
    if (!lcrf) return;
    bool lcrf_near_home = distd(lcrf->x, lcrf->y, g.base_x, g.base_y) < 16.0;
    if (!lcrf_near_home) return;
    if (!mega_transport_needed(c)) return;
    for (const auto& e : c.units) {
        if (!is_engineer(e.type)) continue;
        if (c.used_actor.count(e.id)) continue;
        if (comp_at(e.x, e.y) != g.own_comp) continue;
        UState& es = g.us[e.id];
        if (es.board_ordered && c.tick - es.board_issue_tick < 100) continue;
        const Action* board = nullptr;
        for (const auto& a : c.acts) {
            if (a.kind == "board" && a.unit == e.id && a.target == lcrf->id) { board = &a; break; }
        }
        if (!board) {
            for (const auto& a : c.acts)
                if (a.kind == "board" && a.unit == e.id) { board = &a; break; }
        }
        if (board) {
            if (c.push_id(board->id, e.id)) {
                es.board_ordered = true;
                es.board_issue_tick = c.tick;
                es.last_tick = c.tick; es.last_kind = "board";
            }
        }
    }
}

// ---------------------------------------------------------------------------
// BEAG micro
// ---------------------------------------------------------------------------
void micro_beags(Ctx& c) {
    for (const auto& u : c.units) {
        if (u.type != "BEAG" && u.type != "ORCA") continue;
        if (c.used_actor.count(u.id)) continue;
        UState& st = g.us[u.id];
        bool near_home = distd(u.x, u.y, g.base_x, g.base_y) < 12;
        // find best attack candidate
        double score = 0;
        const Action* atk = best_attack_candidate(c, u.id, true, &score);
        int since = c.tick - st.last_beag_tick;
        bool allow_attack = false;
        if (atk) {
            if (st.last_beag_kind != 1) {
                if (st.last_beag_kind == 2) allow_attack = since >= 6;
                else allow_attack = true;
            } else {
                allow_attack = since >= 52;  // after sortie + reload
            }
            // if enemy near home, allow faster defense
            if (!allow_attack && near_home && score > 150) allow_attack = since >= 20;
        }
        if (atk && allow_attack) {
            if (c.push_id(atk->id, u.id)) {
                st.last_beag_tick = c.tick; st.last_beag_kind = 1;
                st.last_tick = c.tick; st.last_kind = "attack";
                st.target_x = atk->x; st.target_y = atk->y;
            }
            continue;
        }
        // retreat if close to known enemy AA
        bool in_aa_zone = target_near_aa(c, u.x, u.y, 12);
        if (in_aa_zone && !near_home && has_cap(u, "march")) {
            if (st.last_beag_kind != 3 || since > 12) {
                issue_march_req(c, u, "march", g.base_x, g.base_y, st);
                if (st.last_tick == c.tick && st.last_kind == "march") {
                    st.last_beag_tick = c.tick; st.last_beag_kind = 3;
                }
            }
            continue;
        }
        // scout / fly toward enemy base if idle and no attack candidate
        if (!atk && has_cap(u, "march")) {
            bool idle_ok = (st.last_beag_kind == 0) || (st.last_beag_kind != 2 && since >= 45 && near_home) ||
                           (st.last_beag_kind == 2 && since >= 40);
            int tx = g.enemy_base_x, ty = g.enemy_base_y;
            if (idle_ok && !target_near_aa(c, tx, ty, 13)) {
                if (tx != u.x || ty != u.y) {
                    issue_march_req(c, u, "march", tx, ty, st);
                    if (st.last_tick == c.tick && st.last_kind == "march") {
                        st.last_beag_tick = c.tick; st.last_beag_kind = 2;
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Ground combat micro
// ---------------------------------------------------------------------------
void micro_ground(Ctx& c) {
    // detect threats near base
    bool enemy_near_base = false;
    int threat_x = g.base_x, threat_y = g.base_y;
    double threat_d = 1e9;
    int enemy_near_base_units = 0;
    for (const auto& e : c.enemies) {
        bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
        if (building) continue;
        double d = distd(e.x, e.y, g.base_x, g.base_y);
        if (d < 30) {
            enemy_near_base = true;
            ++enemy_near_base_units;
            if (d < threat_d) { threat_d = d; threat_x = e.x; threat_y = e.y; }
        }
    }
    bool water_map = (g.mode == Mode::Navalwar || g.mode == Mode::Megawealth);
    bool land_mode = (g.mode == Mode::Battle || g.mode == Mode::Meatgrind);
    int sec = c.frame / 45;

    // count mobile attack units (non-home, on home component) and army centroid
    int mobile = 0;
    int army_cx = 0, army_cy = 0, army_n = 0;
    for (const auto& u : c.units)
        if (is_combat_ground(u.type)) {
            UState& st = g.us[u.id];
            bool expeditionary = comp_at(u.x, u.y) != g.own_comp;
            if (st.role == 0 && !expeditionary) ++mobile;
            if (st.role == 0) { army_cx += u.x; army_cy += u.y; ++army_n; }
        }
    int vis_enemy_bld = 0;
    for (const auto& e : c.enemies) {
        bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
        if (building) ++vis_enemy_bld;
    }
    bool push;
    if (land_mode) {
        int threshold = 8;
        if (sec > 140) threshold = 6;
        if (sec > 200) threshold = 5;
        if (sec > 320) threshold = 4;
        if (sec > 240 && vis_enemy_bld > 0 && vis_enemy_bld <= 4) threshold = std::min(threshold, 4);
        if (sec > 300 && g.bld_memo.size() <= 3) threshold = std::min(threshold, 3);
        push = enemy_near_base || mobile >= threshold;
    } else {
        push = enemy_near_base || mobile >= 8 || (mobile >= 5 && sec > 165) ||
               (mobile >= 3 && sec > 215);
    }

    int enx = g.enemy_base_x, eny = g.enemy_base_y;
    int stx = g.base_x + (enx - g.base_x) * 30 / 100;
    int sty = g.base_y + (eny - g.base_y) * 30 / 100;

    // assign roles to first 3 GGI as home guards (all ground on water maps)
    if (!(g.mode == Mode::Megawealth)) {
        int home = 0;
        for (const auto& u : c.units) {
            if (!is_combat_ground(u.type)) continue;
            if (g.us[u.id].role == 1) ++home;
        }
        int want_home = water_map ? 6 : 3;
        if (home < want_home) {
            for (const auto& u : c.units) {
                if (!is_combat_ground(u.type)) continue;
                if (comp_at(u.x, u.y) != g.own_comp) continue;
                if (water_map && u.type != "GGI") continue;
                if (!water_map && u.type != "GGI") continue;
                if (g.us[u.id].role == 0 && g.us[u.id].last_kind.empty()) {
                    g.us[u.id].role = 1;
                    if (++home >= want_home) break;
                }
            }
        }
    }

    // shared land focus target: visible building > remembered building > nearby unit > sweep point
    std::string focus_id;
    int focus_x = enx, focus_y = eny;
    bool focus_valid = false;
    if (land_mode) {
        double acx = army_n > 0 ? double(army_cx) / army_n : double(g.base_x);
        double acy = army_n > 0 ? double(army_cy) / army_n : double(g.base_y);
        double best_sc = -1e18;
        for (const auto& e : c.enemies) {
            bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
            if (!building) continue;
            double sc = type_priority_ground(e.type, true) - 0.45 * distd(e.x, e.y, acx, acy) +
                        0.25 * (100 - e.health);
            if (is_defense_building(e.type) && distd(e.x, e.y, acx, acy) < 18.0) sc += 60;
            if (sc > best_sc) { best_sc = sc; focus_id = e.id; focus_x = e.x; focus_y = e.y; focus_valid = true; }
        }
        if (!focus_valid) {
            for (const auto& m : g.bld_memo) {
                double sc = type_priority_ground(m.type, true) - 0.45 * distd(m.x, m.y, acx, acy) -
                            0.0003 * std::max(0, c.frame - m.frame);
                if (is_defense_building(m.type) && distd(m.x, m.y, acx, acy) < 18.0) sc += 60;
                if (sc > best_sc) { best_sc = sc; focus_x = m.x; focus_y = m.y; focus_valid = true; }
            }
        }
        if (!focus_valid) {
            for (const auto& e : c.enemies) {
                bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
                if (building) continue;
                double d = distd(e.x, e.y, acx, acy);
                double bd = distd(e.x, e.y, g.base_x, g.base_y);
                if (d > 26.0 && bd > 32.0) continue;
                double sc = type_priority_ground(e.type, false) - 0.5 * d + 0.25 * (100 - e.health);
                if (bd < 30.0) sc += 30;
                if (sc > best_sc) { best_sc = sc; focus_id = e.id; focus_x = e.x; focus_y = e.y; focus_valid = true; }
            }
        }
        if (!focus_valid && push && !g.sweep_points.empty()) {
            bool army_near_sweep = g.sweep_target_x >= 0 && army_n > 0 &&
                                   distd(acx, acy, g.sweep_target_x, g.sweep_target_y) < 7.0;
            if (g.sweep_target_x < 0 || army_near_sweep || c.tick - g.last_sweep_tick > 260) {
                for (size_t tries = 0; tries < g.sweep_points.size(); ++tries) {
                    g.sweep_index = (g.sweep_index + 1) % int(g.sweep_points.size());
                    auto [px, py] = g.sweep_points[g.sweep_index];
                    if (distd(px, py, g.base_x, g.base_y) < 26.0) continue;
                    g.sweep_target_x = px; g.sweep_target_y = py; g.last_sweep_tick = c.tick;
                    break;
                }
            }
            if (g.sweep_target_x >= 0) { focus_x = g.sweep_target_x; focus_y = g.sweep_target_y; focus_valid = true; }
        }
    }

    for (const auto& u : c.units) {
        if (!is_combat_ground(u.type)) continue;
        if (c.used_actor.count(u.id)) continue;
        UState& st = g.us[u.id];
        int ucomp = comp_at(u.x, u.y);
        bool expeditionary = (ucomp != g.own_comp);
        bool home_guard = (st.role == 1) || (water_map && !expeditionary);
        if (u.x != st.last_x || u.y != st.last_y) {
            st.last_x = u.x; st.last_y = u.y; st.last_move_tick = c.tick;
        }

        bool can_am = has_cap(u, "attack_march");
        double ascore = 0;
        const Action* atk = nullptr;

        // Recall field army if base is under serious attack
        bool recall = enemy_near_base && !home_guard && !expeditionary &&
                      (distd(u.x, u.y, g.base_x, g.base_y) > 24.0) &&
                      (enemy_near_base_units >= 2 || threat_d < 16);
        if (recall) {
            int tx = threat_x, ty = threat_y;
            if (comp_at(tx, ty) == ucomp && can_am) {
                bool need = (st.last_kind != "attack_march") || st.target_x != tx || st.target_y != ty ||
                            (c.tick - st.last_tick > 35);
                if (need && distd(u.x, u.y, tx, ty) > 4.0)
                    issue_march_req(c, u, "attack_march", tx, ty, st);
                continue;
            }
        }

        const Action* cand = best_attack_candidate(c, u.id, false, &ascore,
                                                   land_mode ? focus_id : std::string());
        if (cand) {
            auto it = c.enemy_by_id.find(cand->target);
            if (it != c.enemy_by_id.end()) {
                const auto& e = it->second;
                double d = distd(u.x, u.y, e.x, e.y);
                double bd = distd(e.x, e.y, g.base_x, g.base_y);
                if (home_guard) {
                    if (land_mode) {
                        if (d < 14.0 && (bd < 32.0 || d < 8.0)) atk = cand;
                    } else if (bd < 30 || d < 10) {
                        atk = cand;
                    }
                } else if (land_mode) {
                    if (push) {
                        if (d < 12.0 || (bd < 34.0 && d < 20.0)) atk = cand;
                    } else {
                        if (d < 14.0 && (bd < 36.0 || distd(u.x, u.y, stx, sty) < 11.0)) atk = cand;
                    }
                } else if (!water_map || expeditionary) {
                    if (d < 18 || enemy_near_base || st.last_kind == "attack") atk = cand;
                    else if (push && !has_cap(u, "attack_march")) atk = cand;
                }
            }
        }
        if (atk) {
            auto it = c.enemy_by_id.find(atk->target);
            int ex = it->second.x, ey = it->second.y;
            bool same_comp = (comp_at(ex, ey) == ucomp);
            if (!same_comp && !expeditionary) { atk = nullptr; }
            else {
                bool same = (st.last_kind == "attack" && st.target_x == ex && st.target_y == ey);
                if (!same || c.tick - st.last_tick > 5) {
                    if (c.push_id(atk->id, u.id)) {
                        st.last_tick = c.tick; st.last_kind = "attack";
                        st.target_x = ex; st.target_y = ey;
                    }
                }
                continue;
            }
        }
        if (!can_am) continue;

        int tx, ty;
        if (expeditionary) {
            tx = enx; ty = eny;
            if (comp_at(tx, ty) != ucomp) {
                // stay on current island; maybe head to enemy base estimate on this comp
                tx = u.x; ty = u.y;
            }
        } else if (home_guard) {
            if (enemy_near_base) { tx = threat_x; ty = threat_y; }
            else {
                double dx = double(enx - g.base_x), dy = double(eny - g.base_y);
                double dl = std::hypot(dx, dy); if (dl < 1) dl = 1;
                tx = int(std::lround(g.base_x + dx / dl * 7));
                ty = int(std::lround(g.base_y + dy / dl * 8));
            }
        } else if (land_mode) {
            if (push) {
                tx = focus_valid ? focus_x : enx;
                ty = focus_valid ? focus_y : eny;
                if (comp_at(tx, ty) != ucomp) { tx = stx; ty = sty; }
            } else {
                tx = stx; ty = sty;
            }
        } else if (push) {
            if (comp_at(enx, eny) == ucomp) { tx = enx; ty = eny; }
            else { tx = stx; ty = sty; }
        } else {
            tx = stx; ty = sty;
        }
        if (tx < 0) tx = 0;
        if (ty < 0) ty = 0;
        double dd = distd(u.x, u.y, tx, ty);
        bool arrived = dd <= 4.0;
        bool need = false;
        if (st.target_x != tx || st.target_y != ty) need = true;
        else if (st.last_kind != "attack_march" && st.last_kind != "attack") need = true;
        else if (st.last_kind == "attack" && c.tick - st.last_tick > 18) need = true;
        else if (st.last_kind == "attack_march" && !arrived && c.tick - st.last_tick > 65) need = true;
        else if (!arrived && st.last_kind == "attack_march" && c.tick - st.last_move_tick > 60 && c.tick - st.last_tick > 30) need = true;
        if (arrived) need = false;
        if (need && dd > 1.5) {
            issue_march_req(c, u, "attack_march", tx, ty, st);
        }
    }
}

void micro_ships(Ctx& c) {
    if (!(g.mode == Mode::Navalwar || g.mode == Mode::Megawealth)) return;
    // target water anchor near enemy island
    int enemy_wp = (g.own_wp == 0) ? 1 : 0;
    int wx = g.enemy_base_x, wy = g.enemy_base_y;
    if (g.map) {
        for (int i = 0; i < g.map->landing_cell_count; ++i) {
            const auto& lc = g.map->landing_cells[i];
            if (lc.spawn_waypoint == enemy_wp) {
                if (lc.has_water_anchor) { wx = lc.water_anchor_x; wy = lc.water_anchor_y; }
                else { wx = lc.x; wy = lc.y; }
                break;
            }
        }
    }
    for (const auto& u : c.units) {
        if (u.type != "DEST" && u.type != "AEGIS" && u.type != "CARRIER") continue;
        if (c.used_actor.count(u.id)) continue;
        UState& st = g.us[u.id];
        if (u.x != st.last_x || u.y != st.last_y) {
            st.last_x = u.x; st.last_y = u.y; st.last_move_tick = c.tick;
        }
        double maxr = (u.type == "CARRIER") ? 24.0 : (u.type == "DEST" ? 13.0 : 11.0);
        const Action* best = nullptr;
        double best_sc = -1e18;
        for (const auto& a : c.acts) {
            if (a.kind != "attack" || a.unit != u.id) continue;
            auto it = c.enemy_by_id.find(a.target);
            if (it == c.enemy_by_id.end()) continue;
            const auto& e = it->second;
            double d = distd(u.x, u.y, e.x, e.y);
            if (d > maxr) continue;
            bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
            double sc = type_priority_ground(e.type, building) - 0.6 * d;
            if (u.type == "AEGIS") {
                // Aegis only really engages air/missiles; don't chase ground
                if (!(e.type == "BEAG" || e.type == "ORCA" || e.type == "ZEP" || e.type == "SHAD" ||
                      e.type == "JUMPJET" || e.type == "SCHP" || e.type == "DISK")) continue;
            }
            if (sc > best_sc) { best_sc = sc; best = &a; }
        }
        if (best) {
            auto it = c.enemy_by_id.find(best->target);
            bool same = (st.last_kind == "attack" && st.target_x == it->second.x && st.target_y == it->second.y);
            if (!same || c.tick - st.last_tick > 10) {
                if (c.push_id(best->id, u.id)) {
                    st.last_tick = c.tick; st.last_kind = "attack";
                    st.target_x = it->second.x; st.target_y = it->second.y;
                }
            }
            continue;
        }
        if (!has_cap(u, "march")) continue;
        bool need = (st.last_kind != "march" || st.target_x != wx || st.target_y != wy ||
                     c.tick - st.last_tick > 70);
        if (need && distd(u.x, u.y, wx, wy) > 4.0) {
            issue_march_req(c, u, "march", wx, wy, st);
        }
    }
}

void micro_extra(Ctx& c) { micro_ships(c); }

// ---------------------------------------------------------------------------
// Main production drivers
// ---------------------------------------------------------------------------
void do_deploy_and_mcv(Ctx& c) {
    const UnitObs* mcv = nullptr;
    for (const auto& u : c.units) if (is_mcv(u.type)) { mcv = &u; break; }
    if (!mcv) return;
    if (g.own_wp < 0) {
        int wp = spawn_waypoint_near(mcv->x, mcv->y);
        if (wp >= 0) {
            g.own_wp = wp;
            g.spawn_x = mcv->x; g.spawn_y = mcv->y;
            g.own_comp = comp_at(mcv->x, mcv->y);
            compute_enemy_guess();
            g.enemy_base_x = g.enemy_guess_x; g.enemy_base_y = g.enemy_guess_y;
        } else {
            g.spawn_x = mcv->x; g.spawn_y = mcv->y;
            g.own_comp = comp_at(mcv->x, mcv->y);
            g.enemy_base_x = mcv->x + 40; g.enemy_base_y = mcv->y;
        }
    }
    int tx = 0, ty = 0;
    bool map_reloc = need_relocate() && shore_target(g.own_wp, tx, ty);
    // Find deploy candidate for MCV
    const Action* dep = nullptr;
    for (const auto& a : c.acts)
        if (a.kind == "deploy" && a.unit == mcv->id && (is_mcv(a.type) || a.type.empty())) { dep = &a; break; }

    if (map_reloc) {
        double d = distd(mcv->x, mcv->y, tx, ty);
        if (d <= 1.15) {
            g.relocated_ready = true;
            if (dep) {
                if (c.push_id(dep->id, mcv->id)) {
                    g.last_deploy_attempt_tick = c.tick;
                }
            }
        } else {
            // march
            bool need = !g.mcv_march_sent || (c.tick - g.last_mcv_march_tick > 30 &&
                        (mcv->x == g.last_mcv_x && mcv->y == g.last_mcv_y));
            if (need && has_cap(*mcv, "march")) {
                std::string req = ra_arena::request::march(c.tick, mcv->id, tx, ty);
                if (c.push_req(req, mcv->id)) {
                    g.mcv_march_sent = true;
                    g.last_mcv_march_tick = c.tick;
                    g.last_mcv_x = mcv->x; g.last_mcv_y = mcv->y;
                }
            }
            // emergency fallback: if stuck extremely long, deploy here
            if (c.frame > 1600 && dep && c.tick - g.last_deploy_attempt_tick > 60) {
                if (c.push_id(dep->id, mcv->id)) g.last_deploy_attempt_tick = c.tick;
            }
        }
    } else {
        if (dep) {
            if (c.push_id(dep->id, mcv->id)) g.last_deploy_attempt_tick = c.tick;
        }
    }
}

void do_production(Ctx& c) {
    auto start = [&](const char* cat, const std::string& t) -> bool {
        if (t.empty()) return false;
        std::string id = find_prod_candidate(c.acts, cat, t);
        if (id.empty()) return false;
        if (c.push_id(id, {}, cat)) {
            c.step_commit += price_of(t);
            return true;
        }
        return false;
    };
    // resume paused production when power is healthy and some cash is available
    if (c.power_out >= c.power_drain && c.credits > 50) {
        for (const auto& p : c.prods) {
            if (p.state != "paused") continue;
            if (c.used_lane.count(p.category)) continue;
            const Action* res = nullptr;
            for (const auto& a : c.acts) {
                if (a.kind != "resume") continue;
                if (a.type == p.type || (a.category == p.category &&
                    (a.type.empty() || p.type.empty() || a.type == p.type))) { res = &a; break; }
            }
            if (res) c.push_id(res->id, {}, p.category);
        }
    }
    // cancel a ready building that has had no placement candidate for a long time
    for (const auto& p : c.prods) {
        if (p.state != "ready") continue;
        bool has_place = false;
        for (const auto& a : c.acts)
            if (a.kind == "place" && a.type == p.type) { has_place = true; break; }
        if (!has_place) {
            int& st = g.ready_stuck[p.type];
            ++st;
            if (st > 100) {
                for (const auto& a : c.acts) {
                    if (a.kind == "cancel" && a.type == p.type) {
                        if (c.push_id(a.id, {}, p.category)) g.ready_stuck[p.type] = 0;
                        break;
                    }
                }
                st = 0;
            }
        } else {
            g.ready_stuck[p.type] = 0;
        }
    }
    auto lane_free = [&](const char* cat) {
        return !c.used_lane.count(cat) && !lane_busy(c, cat) && !c.full();
    };
    bool blocked = false;
    auto run_lane = [&](const char* cat, const std::string& want, int pct) {
        if (blocked || !lane_free(cat)) return;
        if (want.empty()) return;
        int price = price_of(want);
        int need = price * pct / 100;
        if (available_cash(c) < need) { blocked = true; return; }
        if (!start(cat, want)) blocked = true;
    };
    { std::string w = lane_free("building") ? choose_building(c) : std::string();
      run_lane("building", w, 50); }
    if (g.mode == Mode::Navalwar || g.mode == Mode::Megawealth) {
        { std::string w = lane_free("naval") ? choose_naval(c) : std::string();
          run_lane("naval", w, 52); }
        { std::string w = lane_free("aircraft") ? choose_aircraft(c) : std::string();
          run_lane("aircraft", w, 52); }
        { std::string w = lane_free("defense") ? choose_defense(c) : std::string();
          run_lane("defense", w, 55); }
        { std::string w = lane_free("vehicle") ? choose_vehicle(c) : std::string();
          run_lane("vehicle", w, 48); }
        { std::string w = lane_free("infantry") ? choose_infantry(c) : std::string();
          run_lane("infantry", w, 42); }
    } else {
        { std::string w = lane_free("defense") ? choose_defense(c) : std::string();
          run_lane("defense", w, 50); }
        { std::string w = lane_free("aircraft") ? choose_aircraft(c) : std::string();
          run_lane("aircraft", w, 55); }
        { std::string w = lane_free("vehicle") ? choose_vehicle(c) : std::string();
          run_lane("vehicle", w, 48); }
        { std::string w = lane_free("infantry") ? choose_infantry(c) : std::string();
          run_lane("infantry", w, 42); }
    }
}

// ---------------------------------------------------------------------------
// Parse view
// ---------------------------------------------------------------------------
Ctx parse_view(const Value& view) {
    Ctx c;
    c.view = &view;
    c.tick = int(view["tick"].integer(0));
    c.frame = int(view["frame"].integer(0));
    const Value& eco = view["economy"];
    if (!eco.is_null()) {
        c.credits = int(eco["credits"].integer(0));
        c.power_out = int(eco["powerOutput"].integer(0));
        c.power_drain = int(eco["powerDrain"].integer(0));
    }
    c.cap = int(view["maxOrdersPerStep"].integer(128));
    if (c.cap < 1) c.cap = 1;
    if (c.cap > 128) c.cap = 128;
    c.has_explored = view["exploredTerrain"].is_array() && !view["exploredTerrain"].array().empty();

    auto parse_unit = [](const Value& v, UnitObs& u) {
        u.id = std::string(v["id"].string());
        u.type = std::string(v["type"].string());
        u.category = std::string(v["category"].string());
        u.x = int(v["x"].integer(0));
        u.y = int(v["y"].integer(0));
        u.health = int(v["health"].integer(100));
        u.caps.clear();
        if (v["capabilities"].is_array())
            for (const auto& cap : v["capabilities"].array())
                u.caps.emplace_back(cap.string());
    };
    for (const auto& v : view["units"].array()) {
        UnitObs u; parse_unit(v, u); c.units.push_back(std::move(u));
    }
    for (const auto& v : view["buildings"].array()) {
        UnitObs u; parse_unit(v, u); c.buildings.push_back(std::move(u));
    }
    for (const auto& v : view["neutralBuildings"].array()) {
        UnitObs u; parse_unit(v, u);
        c.neutral_pos[u.id] = {u.x, u.y};
        c.neutrals.push_back(std::move(u));
    }
    for (const auto& v : view["enemies"].array()) {
        EnemyObs e;
        e.id = std::string(v["id"].string());
        e.type = std::string(v["type"].string());
        e.category = std::string(v["category"].string());
        e.x = int(v["x"].integer(0)); e.y = int(v["y"].integer(0));
        e.health = int(v["health"].integer(100));
        c.enemies.push_back(e);
        c.enemy_by_id[e.id] = e;
        if (e.category == "building" || (e.category.empty() && is_building_type(e.type)))
            c.enemy_building_pos[e.id] = {e.x, e.y};
    }
    for (const auto& v : view["production"].array()) {
        ProdObs p;
        p.category = std::string(v["category"].string());
        p.type = std::string(v["type"].string());
        p.state = std::string(v["state"].string());
        p.progress = int(v["progress"].integer(0));
        p.queued = int(v["queued"].integer(0));
        c.prods.push_back(std::move(p));
    }
    for (const auto& v : view["superweapons"].array()) {
        c.superweapons.emplace_back(std::string(v["type"].string()), std::string(v["target"].string()));
    }
    for (const auto& v : view["actions"].array()) {
        Action a;
        a.id = std::string(v["id"].string());
        a.kind = std::string(v["kind"].string());
        if (v["unit"].is_null() == false) a.unit = std::string(v["unit"].string());
        if (v["type"].is_null() == false) a.type = std::string(v["type"].string());
        if (v["category"].is_null() == false) a.category = std::string(v["category"].string());
        if (v["target"].is_null() == false) a.target = std::string(v["target"].string());
        a.x = int(v["x"].integer(-1));
        a.y = int(v["y"].integer(-1));
        c.acts.push_back(std::move(a));
    }
    return c;
}

void update_state_pre(Ctx& c) {
    if (g.map_name.empty()) {
        // read from matchInfo directly if present
        const Value& mi = (*c.view)["matchInfo"];
        if (!mi.is_null()) {
            std::string mname = std::string(mi["map"]["name"].string());
            std::string mid = std::string(mi["mode"]["id"].string());
            if (!mname.empty() || !mid.empty()) set_map_mode(mname, mid);
        }
    }
    // update base center from construction yard / MCV
    for (const auto& b : c.buildings) {
        if (b.type == "GACNST" || b.type == "NACNST" || b.type == "YACNST") {
            g.base_x = b.x; g.base_y = b.y; g.have_base = true;
            if (g.own_wp < 0) {
                int wp = spawn_waypoint_near(g.spawn_x, g.spawn_y);
                if (wp < 0) wp = spawn_waypoint_near(b.x, b.y);
                if (wp >= 0) {
                    g.own_wp = wp;
                    compute_enemy_guess();
                }
            }
        }
    }
    if (!g.have_base) {
        for (const auto& u : c.units)
            if (is_mcv(u.type)) { g.base_x = u.x; g.base_y = u.y; }
    }
    update_sightings(c);
    for (const auto& u : c.units)
        if (is_engineer(u.type)) g.seen_engineers.insert(u.id);
}

void fire_superweapons(Ctx& c) {
    if (g.mode != Mode::Battle || c.superweapons.empty() || c.full()) return;
    int sec = c.frame / 45;
    if (sec < 150) return;
    for (const auto& [type, target] : c.superweapons) {
        if (type.find("LightningStorm") != std::string::npos ||
            type.find("Weather") != std::string::npos || type == "GAWEAT") {
            if (target != "cell") continue;
            int tx = -1, ty = -1;
            // defend base against a cluster of attackers if no better target
            int near_n = 0, near_x = 0, near_y = 0;
            for (const auto& e : c.enemies) {
                bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
                if (building) continue;
                if (distd(e.x, e.y, g.base_x, g.base_y) < 26.0) { near_x += e.x; near_y += e.y; ++near_n; }
            }
            if (near_n >= 4) { tx = near_x / near_n; ty = near_y / near_n; }
            if (tx < 0) {
                int bx = 0, by = 0, n = 0;
                for (const auto& e : c.enemies) {
                    bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
                    if (building) { bx += e.x; by += e.y; ++n; }
                }
                if (n > 0) { tx = bx / n; ty = by / n; }
            }
            if (tx < 0 && !g.bld_memo.empty()) {
                double best = -1e18;
                for (const auto& m : g.bld_memo) {
                    double sc = type_priority_ground(m.type, true) - 0.004 * std::max(0, c.frame - m.frame);
                    if (sc > best) { best = sc; tx = m.x; ty = m.y; }
                }
            }
            if (tx < 0 && g.saw_enemy_any) { tx = g.enemy_base_x; ty = g.enemy_base_y; }
            if (tx < 0 || ty < 0) continue;
            if (distd(tx, ty, g.base_x, g.base_y) < 8.0) continue;
            std::string req = ra_arena::request::superweapon(c.tick, type, tx, ty);
            if (c.push_req(req, "", "superweapon")) { g.last_superweapon_tick = c.tick; return; }
        } else if (type.find("ForceShield") != std::string::npos) {
            if (target != "cell") continue;
            // shield a damaged key building near enemy activity
            const UnitObs* best = nullptr;
            double best_sc = -1e18;
            for (const auto& b : c.buildings) {
                bool key = (b.type == "GACNST" || b.type == "GAREFN" || b.type == "GAWEAP" ||
                            b.type == "GATECH" || b.type == "GAWEAT" || b.type == "GASPYSAT");
                if (b.health > 38 && !(key && b.health <= 50)) continue;
                if (!key && b.health > 20) continue;
                double ed = 1e9;
                for (const auto& e : c.enemies) {
                    bool building = (e.category == "building") || (e.category.empty() && is_building_type(e.type));
                    if (building) continue;
                    ed = std::min(ed, distd(e.x, e.y, b.x, b.y));
                }
                if (ed > (key ? 16.0 : 12.0)) continue;
                double sc = (100 - b.health) + type_priority_ground(b.type, true) * 0.25 - std::min(ed, 20.0);
                if (sc > best_sc) { best_sc = sc; best = &b; }
            }
            if (!best) continue;
            std::string req = ra_arena::request::superweapon(c.tick, type, best->x, best->y);
            if (c.push_req(req, "", "superweapon")) { g.last_superweapon_tick = c.tick; return; }
        }
    }
}

std::vector<std::string> decide(const Value& view) {
    Ctx c = parse_view(view);
    update_state_pre(c);

    // 1) deploy / MCV relocation
    if (!c.full()) do_deploy_and_mcv(c);
    // 2) place ready buildings
    if (!c.full()) do_placements(c);
    // 3) production
    if (!c.full()) do_production(c);
    // 4) micro
    if (!c.full()) micro_engineers(c);
    if (!c.full()) micro_transports(c);
    if (!c.full()) micro_beags(c);
    if (!c.full()) micro_ground(c);
    if (!c.full()) micro_ships(c);
    if (!c.full()) fire_superweapons(c);

    // clean stale unit states (keep boarded flags for engineers)
    for (auto it = g.us.begin(); it != g.us.end();) {
        if (!find_unit(c, it->first) && c.tick - it->second.last_tick > 600 &&
            !it->second.board_ordered) {
            it = g.us.erase(it);
        } else ++it;
    }
    // reset board flags when engineer reappears
    for (const auto& u : c.units) {
        auto it = g.us.find(u.id);
        if (it != g.us.end() && it->second.boarded) {
            it->second.boarded = false;
            it->second.board_ordered = false;
            it->second.board_issue_tick = -99999;
            it->second.assigned_well = -1;
        }
    }
    return c.orders;
}

}  // namespace

int main() {
    ra_arena::MatchCache cache;
    ra_arena::Options opt;
    opt.name = "korea_bot";
    opt.version = "1.0.0";
    opt.cache = &cache;
    return ra_arena::run(decide, opt);
}
