#include "ra_arena_bot.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <limits>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace {

using ra_arena::MatchCache;
using ra_arena::Value;

enum class Mode { Unknown, Battle, Meatgrind, Navalwar, Megawealth };

struct Pt {
    int x = 0;
    int y = 0;
};

constexpr bool is_mcv_type(std::string_view t) {
    return t == "AMCV" || t == "SMCV" || t == "PCV";
}

constexpr bool is_harvester_type(std::string_view t) {
    return t == "CMIN" || t == "HARV" || t == "SMIN";
}

bool starts_with(std::string_view s, std::string_view p) {
    return s.size() >= p.size() && s.substr(0, p.size()) == p;
}

bool contains_sub(std::string_view s, std::string_view p) {
    return s.find(p) != std::string_view::npos;
}

int cheb(int ax, int ay, int bx, int by) {
    return std::max(std::abs(ax - bx), std::abs(ay - by));
}

double euclid(int ax, int ay, int bx, int by) {
    double dx = static_cast<double>(ax - bx);
    double dy = static_cast<double>(ay - by);
    return std::sqrt(dx * dx + dy * dy);
}

bool is_key_building(std::string_view t) {
    return t == "GACNST" || t == "GAWEAP" || t == "GAAIRC" || t == "GAPOWR" ||
           t == "GAYARD" || t == "GATECH" || t == "GAREFN" || t == "GADEPT" ||
           t == "GAPILE";
}

bool is_defense_type(std::string_view t) {
    return t == "GAPILL" || t == "NASAM" || t == "ATESLA" || t == "GAWALL";
}

int known_price(std::string_view t) {
    static const std::unordered_map<std::string_view, int> table = {
        {"GAPOWR", 800},  {"GAPILE", 500},  {"GAREFN", 2000},
        {"GAWEAP", 2000}, {"GAAIRC", 1000}, {"GATECH", 2000},
        {"GADEPT", 800},  {"GAYARD", 1000}, {"GACNST", 3000},
        {"GAPILL", 500},  {"NASAM", 1000},  {"GAWALL", 100},
        {"GAOREP", 2500}, {"GASPYSAT", 1500}, {"ATESLA", 1500},
        {"CMIN", 1400},   {"HARV", 1400},   {"SMIN", 1400},
        {"TNKD", 900},    {"MTNK", 700},    {"FV", 600},
        {"GGI", 400},     {"E1", 200},      {"ENGINEER", 500},
        {"ADOG", 200},    {"DEST", 1000},   {"AEGIS", 1200},
        {"CARRIER", 2000}, {"AMCV", 3000},
    };
    const auto it = table.find(t);
    return it == table.end() ? 0 : it->second;
}

struct BInfo {
    std::string id;
    std::string type;
    int x = 0;
    int y = 0;
    int health = 100;
    bool under_construction = false;
    bool online = true;
    bool has_set_rally = false;
};

struct UInfo {
    std::string id;
    std::string type;
    std::string category;
    std::string mission;
    std::string target;
    int x = 0;
    int y = 0;
    int health = 100;
    int cargo = -1;
    bool has_attack_move = false;
    bool has_attack_march = false;
    bool has_march = false;
    bool has_move = false;
    bool has_scatter = false;
    bool moving = false;
    bool has_dest = false;
    int dest_x = 0;
    int dest_y = 0;
    bool target_in_range = false;
    bool can_fire = false;
    bool weapon_ready = true;
    bool has_board = false;
    int occupants = -1;
    int capacity = -1;
};

struct EInfo {
    std::string id;
    std::string type;
    std::string category;
    int x = 0;
    int y = 0;
    int health = 100;
};

struct Cand {
    std::string id;
    std::string kind;
    std::string unit;
    std::string type;
    std::string category;
    std::string target;
    int x = 0;
    int y = 0;
    bool has_x = false;
    bool has_y = false;
    const Value* raw = nullptr;
};

struct EnemyMem {
    int x = 0;
    int y = 0;
    std::string type;
    long long frame = 0;
};

struct NeutralMem {
    int x = 0;
    int y = 0;
    std::string type;
    long long frame = 0;
};

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> actors;
    std::unordered_set<std::string> lanes;
    long long cap = 128;

    bool add(const Cand& c, const char* actor_field, const char* lane_field) {
        std::string id(c.id);
        if (id.empty() || id == "wait") return false;
        std::string actor;
        if (actor_field && std::string_view(actor_field) == "unit") actor = c.unit;
        std::string lane;
        if (lane_field && std::string_view(lane_field) == "category") lane = c.category;
        return add_raw(std::move(id), actor, lane);
    }

    bool add_raw(std::string id, const std::string& actor, const std::string& lane) {
        if (id.empty() || id == "wait") return false;
        if (static_cast<long long>(orders.size()) >= cap) return false;
        if (!actor.empty() && actors.count(actor)) return false;
        if (!lane.empty() && lanes.count(lane)) return false;
        orders.push_back(std::move(id));
        if (!actor.empty()) actors.insert(actor);
        if (!lane.empty()) lanes.insert(lane);
        return true;
    }

    bool add_request(std::string req, const std::string& actor, const std::string& lane = {}) {
        if (req.empty()) return false;
        if (static_cast<long long>(orders.size()) >= cap) return false;
        if (!actor.empty() && actors.count(actor)) return false;
        if (!lane.empty() && lanes.count(lane)) return false;
        orders.push_back(std::move(req));
        if (!actor.empty()) actors.insert(actor);
        if (!lane.empty()) lanes.insert(lane);
        return true;
    }
};

bool has_cap(const Value& u, std::string_view cap) {
    for (const Value& c : u["capabilities"].array())
        if (c.string() == cap) return true;
    return false;
}

std::string mode_id_to_string(Mode m) {
    switch (m) {
        case Mode::Battle: return "battle";
        case Mode::Meatgrind: return "meatgrind";
        case Mode::Navalwar: return "navalwar";
        case Mode::Megawealth: return "megawealth";
        default: return "unknown";
    }
}

class GermanBot {
public:
    MatchCache cache;

    std::vector<std::string> decide(const Value& view) {
        const long long tick = view["tick"].integer(0);
        const long long frame = view["frame"].integer(0);
        const int max_orders = static_cast<int>(view["maxOrdersPerStep"].integer(64));
        OrderBook ob;
        ob.cap = std::max(1, std::min(max_orders, 128));

        const auto& info = cache.info();
        const std::string_view mid = info["mode"]["id"].string();
        if (!mid.empty()) {
            if (mid == "battle") mode_ = Mode::Battle;
            else if (mid == "meatgrind") mode_ = Mode::Meatgrind;
            else if (mid == "navalwar") mode_ = Mode::Navalwar;
            else if (mid == "megawealth") mode_ = Mode::Megawealth;
            else mode_ = Mode::Unknown;
        }
        const bool is_mega = mode_ == Mode::Megawealth;
        const bool is_naval = mode_ == Mode::Navalwar;
        const bool is_meat = mode_ == Mode::Meatgrind;
        const int mw = static_cast<int>(info["map"]["width"].integer(0));
        const int mh = static_cast<int>(info["map"]["height"].integer(0));
        if (mw > 4 && mh > 4) {
            map_w_ = mw;
            map_h_ = mh;
            map_extent_ = std::max(mw, mh);
        }

        const long long credits = view["economy"]["credits"].integer(0);
        const int power_out = static_cast<int>(view["economy"]["powerOutput"].integer(0));
        const int power_drain = static_cast<int>(view["economy"]["powerDrain"].integer(0));

        std::vector<BInfo> buildings;
        buildings.reserve(view["buildings"].array().size());
        for (const Value& b : view["buildings"].array()) {
            BInfo bi;
            bi.id = std::string(b["id"].string());
            bi.type = std::string(b["type"].string());
            bi.x = static_cast<int>(b["x"].integer(0));
            bi.y = static_cast<int>(b["y"].integer(0));
            bi.health = static_cast<int>(b["health"].integer(100));
            bi.under_construction = b["underConstruction"].boolean(false);
            bi.online = b["online"].boolean(true);
            bi.has_set_rally = has_cap(b, "set_rally");
            buildings.push_back(std::move(bi));
        }

        std::vector<UInfo> units;
        units.reserve(view["units"].array().size());
        for (const Value& u : view["units"].array()) {
            UInfo ui;
            ui.id = std::string(u["id"].string());
            ui.type = std::string(u["type"].string());
            ui.category = std::string(u["category"].string());
            ui.mission = std::string(u["mission"].string("Unknown"));
            ui.target = std::string(u["target"].string());
            ui.x = static_cast<int>(u["x"].integer(0));
            ui.y = static_cast<int>(u["y"].integer(0));
            ui.health = static_cast<int>(u["health"].integer(100));
            ui.cargo = static_cast<int>(u["cargo"].integer(-1));
            ui.has_attack_move = has_cap(u, "attack_move");
            ui.has_attack_march = has_cap(u, "attack_march");
            ui.has_march = has_cap(u, "march");
            ui.has_move = has_cap(u, "move");
            ui.has_scatter = has_cap(u, "scatter");
            ui.moving = u["moving"].boolean(false);
            if (!u["destinationX"].is_null() && !u["destinationY"].is_null()) {
                ui.has_dest = true;
                ui.dest_x = static_cast<int>(u["destinationX"].integer(0));
                ui.dest_y = static_cast<int>(u["destinationY"].integer(0));
            }
            ui.target_in_range = u["targetInRange"].boolean(false);
            ui.can_fire = u["canFireAtTarget"].boolean(false);
            ui.weapon_ready = u["weaponReady"].boolean(true);
            ui.has_board = has_cap(u, "board");
            ui.occupants = static_cast<int>(u["occupants"].integer(-1));
            if (ui.occupants < 0 && u["passengers"].is_array())
                ui.occupants = static_cast<int>(u["passengers"].array().size());
            ui.capacity = static_cast<int>(u["capacity"].integer(-1));
            if (ui.type == "LCRF" && ui.capacity < 0) ui.capacity = 12;
            units.push_back(std::move(ui));
        }

        std::vector<EInfo> enemies;
        enemies.reserve(view["enemies"].array().size());
        for (const Value& e : view["enemies"].array()) {
            EInfo ei;
            ei.id = std::string(e["id"].string());
            ei.type = std::string(e["type"].string());
            ei.category = std::string(e["category"].string());
            ei.x = static_cast<int>(e["x"].integer(0));
            ei.y = static_cast<int>(e["y"].integer(0));
            ei.health = static_cast<int>(e["health"].integer(100));
            enemies.push_back(std::move(ei));
        }

        std::unordered_map<std::string, const EInfo*> enemy_by_id;
        enemy_by_id.reserve(enemies.size() * 2 + 1);
        for (const EInfo& e : enemies) enemy_by_id[e.id] = &e;

        std::vector<NeutralMem> visible_neutrals;
        for (const Value& n : view["neutralBuildings"].array()) {
            NeutralMem nm;
            nm.x = static_cast<int>(n["x"].integer(0));
            nm.y = static_cast<int>(n["y"].integer(0));
            nm.type = std::string(n["type"].string());
            nm.frame = frame;
            visible_neutrals.push_back(nm);
            bool found = false;
            for (NeutralMem& old : neutrals_) {
                if (cheb(old.x, old.y, nm.x, nm.y) <= 1) {
                    old = nm;
                    found = true;
                    break;
                }
            }
            if (!found) neutrals_.push_back(nm);
        }

        std::unordered_map<std::string, std::pair<int, int>> neutral_pos;
        std::unordered_map<std::string, std::string> neutral_type;
        for (const Value& n : view["neutralBuildings"].array()) {
            std::string nid(n["id"].string());
            if (nid.empty()) continue;
            neutral_pos[nid] = {static_cast<int>(n["x"].integer(0)),
                                static_cast<int>(n["y"].integer(0))};
            neutral_type[nid] = std::string(n["type"].string());
        }
        std::unordered_map<std::string, std::pair<int, int>> own_bldg_pos;
        for (const BInfo& b : buildings) own_bldg_pos[b.id] = {b.x, b.y};

        for (const EInfo& e : enemies) {
            if (e.category != "building") continue;
            bool found = false;
            for (EnemyMem& old : enemy_buildings_) {
                if (cheb(old.x, old.y, e.x, e.y) <= 2) {
                    old.x = e.x;
                    old.y = e.y;
                    old.type = e.type;
                    old.frame = frame;
                    found = true;
                    break;
                }
            }
            if (!found) enemy_buildings_.push_back({e.x, e.y, e.type, frame});
        }
        {
            std::vector<EnemyMem> kept;
            kept.reserve(enemy_buildings_.size());
            for (const EnemyMem& m : enemy_buildings_) {
                bool visible_now = false;
                for (const EInfo& e : enemies)
                    if (e.category == "building" && cheb(e.x, e.y, m.x, m.y) <= 2) {
                        visible_now = true;
                        break;
                    }
                if (!visible_now && frame - m.frame > 3600) continue;
                if (!visible_now) {
                    bool own_near = false;
                    for (const UInfo& u : units)
                        if (u.type != "CMIN" && u.type != "HARV" &&
                            cheb(u.x, u.y, m.x, m.y) <= 6) {
                            own_near = true;
                            break;
                        }
                    if (own_near && frame - m.frame > 300) continue;
                }
                kept.push_back(m);
            }
            enemy_buildings_.swap(kept);
        }
        {
            std::vector<NeutralMem> kept_n;
            kept_n.reserve(neutrals_.size());
            for (const NeutralMem& m : neutrals_) {
                bool taken = false;
                for (const BInfo& b : buildings)
                    if (b.type == "CAOILD" && cheb(b.x, b.y, m.x, m.y) <= 3) taken = true;
                for (const EInfo& e : enemies)
                    if (e.category == "building" && cheb(e.x, e.y, m.x, m.y) <= 3)
                        taken = true;
                if (frame - m.frame > 1800) taken = true;
                if (!taken) kept_n.push_back(m);
            }
            neutrals_.swap(kept_n);
        }
        if (!enemies.empty()) {
            double ex = 0, ey = 0;
            for (const EInfo& e : enemies) {
                ex += e.x;
                ey += e.y;
            }
            last_contact_ = {static_cast<int>(ex / enemies.size()),
                             static_cast<int>(ey / enemies.size())};
            last_contact_frame_ = frame;
        }

        std::vector<Cand> cands;
        cands.reserve(view["actions"].array().size());
        for (const Value& a : view["actions"].array()) {
            std::string_view k = a["kind"].string();
            if (k == "wait") continue;
            Cand c;
            c.id = std::string(a["id"].string());
            c.kind = std::string(k);
            c.unit = std::string(a["unit"].string());
            c.type = std::string(a["type"].string());
            c.category = std::string(a["category"].string());
            c.target = std::string(a["target"].string());
            c.has_x = !a["x"].is_null();
            c.has_y = !a["y"].is_null();
            c.x = static_cast<int>(a["x"].integer(0));
            c.y = static_cast<int>(a["y"].integer(0));
            c.raw = &a;
            cands.push_back(std::move(c));
        }

        std::unordered_map<std::string, int> bcount;
        std::unordered_map<std::string, int> ucount;
        for (const BInfo& b : buildings) bcount[b.type]++;
        for (const UInfo& u : units) ucount[u.type]++;

        bool has_cy = bcount.count("GACNST") > 0;
        if (has_cy) cy_seen_ = true;

        Pt base = own_start_;
        bool base_set = false;
        if (bcount.count("GACNST") > 0) {
            for (const BInfo& b : buildings)
                if (b.type == "GACNST") {
                    base = {b.x, b.y};
                    base_set = true;
                    break;
                }
        }
        if (!base_set) {
            if (!buildings.empty()) {
                double sx = 0, sy = 0;
                for (const BInfo& b : buildings) {
                    sx += b.x;
                    sy += b.y;
                }
                base = {static_cast<int>(sx / buildings.size()),
                        static_cast<int>(sy / buildings.size())};
                base_set = true;
            }
        }
        if (!base_set) {
            for (const UInfo& u : units)
                if (is_mcv_type(u.type)) {
                    base = {u.x, u.y};
                    base_set = true;
                    break;
                }
        }
        if (!base_set) {
            for (const UInfo& u : units) {
                base = {u.x, u.y};
                base_set = true;
                break;
            }
        }

        if (own_start_.x < 0) {
            bool set = false;
            for (const BInfo& b : buildings)
                if (b.type == "GACNST") {
                    own_start_ = {b.x, b.y};
                    set = true;
                    break;
                }
            if (!set)
                for (const UInfo& u : units)
                    if (is_mcv_type(u.type)) {
                        own_start_ = {u.x, u.y};
                        set = true;
                        break;
                    }
            if (set && base_set && !has_cy) base = own_start_;
        }
        if (own_start_.x < 0 && base_set) own_start_ = base;

        const int map_w = map_w_ > 4 ? map_w_ : 512;
        const int map_h = map_h_ > 4 ? map_h_ : 512;
        auto clamp_pt = [&](Pt p) -> Pt {
            p.x = std::clamp(p.x, 0, std::max(0, map_w - 1));
            p.y = std::clamp(p.y, 0, std::max(0, map_h - 1));
            return p;
        };

        for (const Value& row : view["exploredTerrain"].array()) {
            int ry = static_cast<int>(row["y"].integer(-1));
            int rx = static_cast<int>(row["x"].integer(-1));
            if (ry < 0 || ry > 511 || rx < 0 || rx > 511) continue;
            std::string_view cells = row["cells"].string();
            for (std::size_t i = 0; i < cells.size(); ++i) {
                int x = rx + static_cast<int>(i);
                if (x < 0 || x > 511) continue;
                if (cells[i] == 'f') continue;
                explored_[x * 512 + ry] = 1;
            }
        }
        for (const Value& t : view["terrain"].array()) {
            int tx = static_cast<int>(t["x"].integer(-1));
            int ty = static_cast<int>(t["y"].integer(-1));
            if (tx < 0 || ty < 0 || tx > 511 || ty > 511) continue;
            int idx = tx * 512 + ty;
            explored_[idx] = 1;
            if (t["passable"].is_null()) continue;
            int mask = static_cast<int>(t["passable"].integer(0));
            if (mask == 0) continue;
            if (passable_[idx] == 0) {
                if (mask & 3) land_cells_.push_back(idx);
                if (mask & (32 | 128)) water_cells_.push_back(idx);
            }
            passable_[idx] = static_cast<std::uint8_t>(mask);
        }

        Pt center_guess = base;
        if (map_w_ > 4 && map_h_ > 4) {
            center_guess = clamp_pt({map_w / 2, map_h / 2});
        } else if (view["rally"].array().size() >= 2) {
            center_guess = clamp_pt({static_cast<int>(view["rally"][0].integer(0)),
                                     static_cast<int>(view["rally"][1].integer(0))});
        }
        std::vector<Pt> search_points;
        std::vector<Pt> ring_points;
        if (own_start_.x >= 0) {
            static constexpr int offs[8][2] = {
                {-24, 0}, {-18, 18}, {0, 24}, {24, 0},
                {-18, -18}, {0, -24}, {18, -18}, {18, 18}};
            for (const auto& of : offs)
                ring_points.push_back(clamp_pt({own_start_.x + of[0], own_start_.y + of[1]}));
        }
        if (is_mega) {
            for (const Pt& p : ring_points) search_points.push_back(p);
            search_points.push_back(center_guess);
        } else {
            search_points.push_back(center_guess);
            for (const Pt& p : ring_points) search_points.push_back(p);
        }
        if (own_start_.x >= 0) {
            int ox = own_start_.x - center_guess.x;
            int oy = own_start_.y - center_guess.y;
            if (ox != 0 || oy != 0) {
                search_points.push_back(clamp_pt({center_guess.x - ox, center_guess.y - oy}));
            }
        }
        search_points.push_back(clamp_pt({map_w / 4, map_h / 4}));
        search_points.push_back(clamp_pt({3 * map_w / 4, map_h / 4}));
        search_points.push_back(clamp_pt({map_w / 4, 3 * map_h / 4}));
        search_points.push_back(clamp_pt({3 * map_w / 4, 3 * map_h / 4}));

        bool has_enemy_target = false;
        Pt target_point = center_guess;
        if (!enemy_buildings_.empty()) {
            double best = std::numeric_limits<double>::max();
            for (const EnemyMem& m : enemy_buildings_) {
                double d = euclid(m.x, m.y, base.x, base.y);
                if (d < best) {
                    best = d;
                    target_point = {m.x, m.y};
                }
            }
            has_enemy_target = true;
        }

        if (search_idx_ >= search_points.size()) search_idx_ = 0;
        if (search_start_tick_ < 0) search_start_tick_ = tick;
        const bool using_contact =
            !has_enemy_target && last_contact_frame_ >= 0 &&
            frame - last_contact_frame_ <= 800;
        if (using_contact) {
            search_start_tick_ = tick;
        } else {
            bool advance = false;
            const Pt sp = search_points[search_idx_];
            if (tick - search_start_tick_ > 40) {
                bool area_done = true;
                for (int dy = -6; dy <= 6 && area_done; ++dy) {
                    for (int dx = -6; dx <= 6; ++dx) {
                        int nx = sp.x + dx, ny = sp.y + dy;
                        if (nx < 0 || ny < 0 || nx >= map_w || ny >= map_h) continue;
                        if (!explored_[nx * 512 + ny]) {
                            area_done = false;
                            break;
                        }
                    }
                }
                if (area_done) advance = true;
            }
            if (tick - search_start_tick_ > 260) advance = true;
            if (advance) {
                search_idx_ = (search_idx_ + 1) % search_points.size();
                search_start_tick_ = tick;
            }
        }

        double acx = base.x;
        double acy = base.y;
        {
            double sx = 0, sy = 0;
            int n = 0;
            for (const UInfo& u : units) {
                if (u.type == "ENGINEER" || is_harvester_type(u.type) || is_mcv_type(u.type))
                    continue;
                if (u.category != "vehicle" && u.category != "infantry" &&
                    u.category != "naval" && u.category != "aircraft")
                    continue;
                sx += u.x;
                sy += u.y;
                ++n;
            }
            if (n > 0) {
                acx = sx / n;
                acy = sy / n;
            }
        }

        auto choose_goal = [&](Pt desired, bool water, bool search_mode, Pt& out) -> bool {
            const std::vector<int>& cells = water ? water_cells_ : land_cells_;
            if (cells.empty()) return false;
            bool found = false;
            double best_score = std::numeric_limits<double>::max();
            Pt best{0, 0};
            double best_fallback = std::numeric_limits<double>::max();
            Pt fallback{0, 0};
            Pt army{static_cast<int>(acx), static_cast<int>(acy)};
            for (int idx : cells) {
                int x = idx >> 9;
                int y = idx & 511;
                if (search_mode) {
                    int near_rank = 99;
                    for (int dy = -6; dy <= 6 && near_rank > 1; ++dy) {
                        for (int dx = -6; dx <= 6; ++dx) {
                            if (dx == 0 && dy == 0) continue;
                            int nx = x + dx, ny = y + dy;
                            if (nx < 0 || ny < 0 || nx >= map_w || ny >= map_h)
                                continue;
                            if (!explored_[nx * 512 + ny]) {
                                int r = (std::abs(dx) <= 1 && std::abs(dy) <= 1) ? 1 : 2;
                                if (r < near_rank) near_rank = r;
                                if (near_rank == 1) break;
                            }
                        }
                    }
                    double d = euclid(x, y, desired.x, desired.y) +
                               0.35 * euclid(x, y, army.x, army.y) +
                               (near_rank == 1 ? 0.0 : 30.0) +
                               (cheb(x, y, army.x, army.y) <= 2 ? 4.0 : 0.0);
                    if (near_rank < 99 && d < best_score) {
                        best_score = d;
                        best = {x, y};
                        found = true;
                    }
                    if (d < best_fallback) {
                        best_fallback = d;
                        fallback = {x, y};
                    }
                } else {
                    int dc = cheb(x, y, desired.x, desired.y);
                    double d;
                    if (dc <= 6)
                        d = std::abs(dc - 2.0) * 2.0 + 0.02 * euclid(x, y, base.x, base.y);
                    else
                        d = 50.0 + euclid(x, y, desired.x, desired.y) +
                            0.02 * euclid(x, y, base.x, base.y);
                    if (d < best_score) {
                        best_score = d;
                        best = {x, y};
                        found = true;
                    }
                }
            }
            if (!found) {
                if (search_mode) {
                    if (best_fallback < std::numeric_limits<double>::max() / 2) {
                        out = fallback;
                        return true;
                    }
                }
                return false;
            }
            out = best;
            return true;
        };

        bool search_mode = !has_enemy_target;
        Pt desired = search_mode ? (using_contact ? last_contact_ : search_points[search_idx_])
                                 : target_point;
        Pt goal_land{0, 0};
        Pt goal_water{0, 0};
        bool have_land_goal = choose_goal(desired, false, search_mode, goal_land);
        bool have_water_goal = choose_goal(desired, true, search_mode, goal_water);
        if (search_mode && have_land_goal) {
            last_search_goal_ = goal_land;
            last_search_goal_set_ = true;
        }
        Pt main_target = clamp_pt(desired);

        Pt oil_point{0, 0};
        bool have_oil_point = false;
        for (const NeutralMem& n : neutrals_) {
            if (!contains_sub(n.type, "OIL") && n.type != "CAOILD") continue;
            if (!have_oil_point || euclid(n.x, n.y, base.x, base.y) <
                                       euclid(oil_point.x, oil_point.y, base.x, base.y)) {
                oil_point = {n.x, n.y};
                have_oil_point = true;
            }
        }
        Pt oil_goal{0, 0};
        bool have_oil_goal = have_oil_point && choose_goal(oil_point, false, false, oil_goal);

        int land_army_score = 0;
        int ship_count = 0;
        for (const UInfo& u : units) {
            if (is_mcv_type(u.type) || is_harvester_type(u.type) || u.type == "ENGINEER" ||
                u.type == "LCRF")
                continue;
            if (u.type == "TNKD" || u.type == "MTNK" || u.type == "HTNK")
                land_army_score += 2;
            else if (u.category == "infantry" || u.category == "vehicle")
                land_army_score += 1;
            if (u.category == "naval") ship_count++;
        }
        bool land_attack_ready = land_army_score >= 8;
        bool naval_attack_ready = ship_count >= 3;

        Pt stage_center = base;
        Pt stage_pt{0, 0};
        {
            double dx = static_cast<double>(main_target.x - base.x);
            double dy = static_cast<double>(main_target.y - base.y);
            double len = std::sqrt(dx * dx + dy * dy);
            if (len > 1.0) {
                stage_pt = {base.x + static_cast<int>(dx * 11.0 / len),
                            base.y + static_cast<int>(dy * 11.0 / len)};
            } else {
                stage_pt = {base.x + 8, base.y};
            }
            stage_pt = clamp_pt(stage_pt);
        }
        Pt stage_land_goal{0, 0};
        bool have_stage_land = choose_goal(stage_pt, false, false, stage_land_goal);
        Pt stage_water_goal{0, 0};
        bool have_stage_water = choose_goal(stage_pt, true, false, stage_water_goal);

        auto price_of = [&](std::string_view t) -> long long {
            int kp = known_price(t);
            if (kp > 0) return kp;
            const Value* rule = cache.type(t);
            if (rule && (*rule)["price"].kind() == Value::Kind::Int)
                return (*rule)["price"].integer(0);
            return 0;
        };

        auto affordable = [&](std::string_view t) -> bool {
            long long p = price_of(t);
            return p <= 0 || credits >= p;
        };

        std::vector<const Cand*> deploy_c;
        std::vector<const Cand*> place_c;
        std::vector<const Cand*> produce_c;
        std::vector<const Cand*> attack_c;
        std::vector<const Cand*> harvest_c;
        std::vector<const Cand*> capture_c;
        std::vector<const Cand*> eng_repair_c;
        std::vector<const Cand*> repair_c;
        std::vector<const Cand*> unload_c;
        std::vector<const Cand*> board_c;
        for (const Cand& c : cands) {
            if (c.kind == "deploy") deploy_c.push_back(&c);
            else if (c.kind == "place") place_c.push_back(&c);
            else if (c.kind == "produce") produce_c.push_back(&c);
            else if (c.kind == "attack") attack_c.push_back(&c);
            else if (c.kind == "force_attack") {
                if (!c.target.empty() && enemy_by_id.count(c.target)) attack_c.push_back(&c);
            } else if (c.kind == "harvest") harvest_c.push_back(&c);
            else if (c.kind == "capture") capture_c.push_back(&c);
            else if (c.kind == "engineer_repair") eng_repair_c.push_back(&c);
            else if (c.kind == "repair") repair_c.push_back(&c);
            else if (c.kind == "unload") unload_c.push_back(&c);
            else if (c.kind == "board") board_c.push_back(&c);
        }

        std::unordered_map<std::string, std::vector<const Cand*>> prod_by_cat;
        std::unordered_map<std::string, const Cand*> offer_type;
        for (const Cand* c : produce_c) {
            prod_by_cat[c->category].push_back(c);
            if (!c->type.empty() && !offer_type.count(c->type))
                offer_type[c->type] = c;
        }

        std::unordered_set<std::string> active_cat;
        long long active_building_remaining = 0;
        for (const Value& p : view["production"].array()) {
            std::string cat(p["category"].string());
            if (!cat.empty()) active_cat.insert(cat);
            if (cat == "building") {
                std::string state(p["state"].string());
                if (state == "building" || state == "paused") {
                    std::string ptype(p["type"].string());
                    int prog = std::clamp(static_cast<int>(p["progress"].integer(0)), 0, 100);
                    long long rem = price_of(ptype) * (100 - prog) / 100;
                    active_building_remaining =
                        std::max(active_building_remaining, rem + 120);
                }
            }
        }

        if (!has_cy && tick - last_deploy_tick_ >= 6) {
            for (const Cand* c : deploy_c) {
                bool mcv = is_mcv_type(c->type);
                if (!mcv && !c->unit.empty()) {
                    auto it = std::find_if(units.begin(), units.end(),
                                           [&](const UInfo& u) { return u.id == c->unit; });
                    if (it != units.end() && is_mcv_type(it->type)) mcv = true;
                }
                if (!mcv) continue;
                if (ob.add(*c, "unit", nullptr)) {
                    last_deploy_tick_ = tick;
                    break;
                }
            }
        }

        {
            bool ready_unplaceable = false;
            bool ready_has_place = false;
            std::string ready_type;
            bool paused_found = false;
            std::string paused_type_now;
            for (const Value& p : view["production"].array()) {
                if (p["category"].string() != "building") continue;
                std::string state(p["state"].string());
                std::string ptype(p["type"].string());
                if (state == "ready") {
                    bool has_place = false;
                    for (const Cand* c : place_c)
                        if (c->type == ptype) {
                            has_place = true;
                            break;
                        }
                    if (has_place) ready_has_place = true;
                    else if (ready_type.empty()) {
                        ready_type = ptype;
                        ready_unplaceable = true;
                    }
                } else if (state == "paused") {
                    paused_found = true;
                    paused_type_now = ptype;
                }
            }
            if (ready_unplaceable && !ready_has_place) {
                int& cnt = ready_stall_count_[ready_type];
                ++cnt;
                if (cnt >= 10) {
                    for (const Cand& c : cands) {
                        if (c.kind != "cancel") continue;
                        if (!c.type.empty() && c.type != ready_type) continue;
                        if (!c.category.empty() && c.category != "building") continue;
                        if (ob.add(c, nullptr, "category")) {
                            if (ready_type == "GAYARD") {
                                naval_yard_blocked_ = true;
                                last_yard_cancel_tick_ = tick;
                            }
                            cnt = 0;
                        }
                        break;
                    }
                }
            } else {
                ready_stall_count_.clear();
            }
            if (paused_found) {
                if (paused_type_ != paused_type_now) {
                    paused_type_ = paused_type_now;
                    paused_since_tick_ = tick;
                }
                if (paused_since_tick_ >= 0 && tick - paused_since_tick_ > 200 &&
                    credits >= price_of(paused_type_now) &&
                    tick - last_paused_cancel_tick_ >= 60) {
                    for (const Cand& c : cands) {
                        if (c.kind != "cancel") continue;
                        if (!c.type.empty() && c.type != paused_type_now) continue;
                        if (!c.category.empty() && c.category != "building") continue;
                        if (ob.add(c, nullptr, "category")) {
                            last_paused_cancel_tick_ = tick;
                            paused_since_tick_ = tick;
                            if (paused_type_now == "GAYARD")
                                last_yard_cancel_tick_ = tick;
                        }
                        break;
                    }
                }
            } else {
                paused_type_.clear();
                paused_since_tick_ = -1;
            }
        }

        if (!place_c.empty()) {
            std::unordered_set<std::string> place_lanes;
            for (const Cand* c : place_c) {
                if (!c->category.empty()) place_lanes.insert(c->category);
                else place_lanes.insert("building");
            }
            for (const std::string& lane : place_lanes) {
                if (ob.lanes.count(lane)) continue;
                const Cand* best = nullptr;
                double best_score = std::numeric_limits<double>::max();
                for (const Cand* c : place_c) {
                    std::string clane = c->category.empty() ? std::string("building") : c->category;
                    if (clane != lane) continue;
                    double score = 0.0;
                    if (!buildings.empty()) {
                        int min_d = 10000;
                        for (const BInfo& b : buildings) {
                            int d = cheb(c->x, c->y, b.x, b.y);
                            min_d = std::min(min_d, d);
                            if ((b.type == "GAWEAP" || b.type == "GAYARD") && d < 6)
                                score += (6 - d) * 4.0;
                        }
                        score += std::abs(min_d - 4) * 1.2;
                        if (c->type == "GAWEAP" || c->type == "GAYARD")
                            if (min_d < 5) score += (5 - min_d) * 8.0;
                        for (const UInfo& u : units)
                            if (cheb(c->x, c->y, u.x, u.y) <= 1) score += 60.0;
                    } else {
                        score += euclid(c->x, c->y, base.x, base.y);
                    }
                    score += 0.2 * euclid(c->x, c->y, base.x, base.y);
                    if ((is_naval || is_mega) && bcount.count("GAYARD") == 0 &&
                        !water_cells_.empty()) {
                        int min_w = 10000;
                        for (int widx : water_cells_) {
                            int wx = widx >> 9;
                            int wy = widx & 511;
                            min_w = std::min(min_w, cheb(c->x, c->y, wx, wy));
                        }
                        score += 0.5 * min_w;
                    }
                    if (c->type == "GAREFN") {
                        for (const Value& t : view["terrain"].array()) {
                            if (t["kind"].integer(0) != 5) continue;
                            int tx = static_cast<int>(t["x"].integer(0));
                            int ty = static_cast<int>(t["y"].integer(0));
                            if (cheb(c->x, c->y, tx, ty) <= 7) {
                                score -= 2.5;
                                break;
                            }
                        }
                    }
                    if (c->type == last_place_type_ && tick - last_place_tick_ < 40 &&
                        cheb(c->x, c->y, last_place_x_, last_place_y_) <= 3)
                        score += 1000.0;
                    if (score < best_score) {
                        best_score = score;
                        best = c;
                    }
                }
                if (!best) continue;
                if (ob.add(*best, nullptr, "category")) {
                    last_place_tick_ = tick;
                    last_place_x_ = best->x;
                    last_place_y_ = best->y;
                    last_place_type_ = best->type;
                }
            }
        }

        {
            std::unordered_set<long long> present_keys;
            for (const BInfo& b : buildings)
                present_keys.insert(pos_key(b.x, b.y));
            for (auto it = repair_started_.begin(); it != repair_started_.end();) {
                if (!present_keys.count(it->first)) it = repair_started_.erase(it);
                else ++it;
            }
            for (auto it = bldg_last_health_.begin(); it != bldg_last_health_.end();) {
                if (!present_keys.count(it->first)) it = bldg_last_health_.erase(it);
                else ++it;
            }
            for (const Cand* c : repair_c) {
                if (ob.actors.count(c->unit)) continue;
                const BInfo* b = nullptr;
                for (const BInfo& x : buildings)
                    if (x.id == c->unit) {
                        b = &x;
                        break;
                    }
                if (!b) continue;
                long long key = pos_key(b->x, b->y);
                int prev = bldg_last_health_.count(key) ? bldg_last_health_[key] : b->health;
                if (prev < b->health && repair_started_[key])
                    repair_tick_[key] = tick;
                bldg_last_health_[key] = b->health;
                if (b->health >= 95) {
                    repair_started_[key] = false;
                    continue;
                }
                if (is_key_building(b->type) && b->health < 80 && credits >= 250 &&
                    (b->health <= 65 || credits >= 800)) {
                    bool started = repair_started_[key];
                    if (started && tick - repair_tick_[key] > 1200 && credits > 1000) {
                        repair_started_[key] = false;
                        started = false;
                    }
                    if (!started) {
                        if (ob.add(*c, "unit", nullptr)) {
                            repair_started_[key] = true;
                            repair_tick_[key] = tick;
                        }
                    }
                }
            }
        }

        auto has_b = [&](std::string_view t) { return bcount.count(std::string(t)) > 0; };
        auto offered = [&](std::string_view t) { return offer_type.count(std::string(t)) > 0; };
        auto count_b = [&](std::string_view t) -> int {
            auto it = bcount.find(std::string(t));
            return it == bcount.end() ? 0 : it->second;
        };
        auto count_u = [&](std::string_view t) -> int {
            auto it = ucount.find(std::string(t));
            return it == ucount.end() ? 0 : it->second;
        };

        const int power_count = count_b("GAPOWR");
        const bool power_low = !has_b("GACNST") ? false
                               : (power_count == 0 || power_out < power_drain + 30);

        long long ordered_building_price = 0;
        long long committed_this_tick = 0;
        std::string desired_building;
        auto yard_retry_ok = [&]() {
            return !naval_yard_blocked_ || tick - last_yard_cancel_tick_ >= 150;
        };
        auto pending_b = [&](std::string_view t) -> bool {
            for (const BInfo& b : buildings)
                if (b.type == t && b.under_construction) return true;
            return false;
        };
        auto land_combat_units = [&]() -> int {
            return count_u("TNKD") + count_u("MTNK") + count_u("HTNK") + count_u("FV");
        };

        if (has_b("GACNST") && !active_cat.count("building") && !ob.lanes.count("building")) {
            std::string want;
            bool essential = false;
            if (power_low && offered("GAPOWR") && !pending_b("GAPOWR")) {
                want = "GAPOWR";
                essential = true;
            } else if (is_mega) {
                const int oil_owned = count_b("CAOILD");
                const int combat = land_combat_units();
                if (!has_b("GAPILE") && offered("GAPILE")) {
                    want = "GAPILE";
                    essential = true;
                } else if (!has_b("GAYARD") && yard_retry_ok() && offered("GAYARD")) {
                    want = "GAYARD";
                    essential = true;
                } else if (!has_b("GAWEAP") && offered("GAWEAP")) {
                    want = "GAWEAP";
                    essential = true;
                } else if (!has_b("GAAIRC") && offered("GAAIRC")) {
                    want = "GAAIRC";
                    essential = true;
                } else if (oil_owned > 0 && power_count < 2 && offered("GAPOWR") &&
                           !pending_b("GAPOWR")) {
                    want = "GAPOWR";
                } else if (oil_owned > 0 && !has_b("GATECH") && offered("GATECH") &&
                           power_count >= 2 && combat >= 4) {
                    want = "GATECH";
                } else if (power_out < power_drain + 20 && power_count < 4 &&
                           offered("GAPOWR") && !pending_b("GAPOWR")) {
                    want = "GAPOWR";
                }
            } else if (is_naval) {
                if (!has_b("GAREFN") && offered("GAREFN")) {
                    want = "GAREFN";
                    essential = true;
                } else if (!has_b("GAYARD") && yard_retry_ok() && offered("GAYARD")) {
                    want = "GAYARD";
                    essential = true;
                } else if (!has_b("GAAIRC") && offered("GAAIRC")) {
                    want = "GAAIRC";
                    essential = true;
                } else if (!has_b("GAPILE") && offered("GAPILE")) {
                    want = "GAPILE";
                    essential = true;
                } else if (power_count < 2 && offered("GAPOWR") && !pending_b("GAPOWR")) {
                    want = "GAPOWR";
                    essential = true;
                } else if (!has_b("GAWEAP") && offered("GAWEAP")) {
                    want = "GAWEAP";
                    essential = true;
                } else if (power_out < power_drain + 100 && power_count < 4 &&
                           offered("GAPOWR") && !pending_b("GAPOWR")) {
                    want = "GAPOWR";
                }
            } else {
                const int combat = land_combat_units();
                if (!has_b("GAPILE") && offered("GAPILE")) {
                    want = "GAPILE";
                    essential = true;
                } else if (!has_b("GAREFN") && offered("GAREFN")) {
                    want = "GAREFN";
                    essential = true;
                } else if (!has_b("GAWEAP") && offered("GAWEAP")) {
                    want = "GAWEAP";
                    essential = true;
                } else if (!has_b("GAAIRC") && offered("GAAIRC") && combat >= 1) {
                    want = "GAAIRC";
                    essential = true;
                } else if (power_count < 2 && offered("GAPOWR") && !pending_b("GAPOWR")) {
                    want = "GAPOWR";
                    essential = true;
                } else if (count_b("GAREFN") < 2 && offered("GAREFN") &&
                           !pending_b("GAREFN") && combat >= 2) {
                    want = "GAREFN";
                } else if (count_b("GAREFN") < 3 && offered("GAREFN") &&
                           !pending_b("GAREFN") && combat >= 8 && credits >= 3500) {
                    want = "GAREFN";
                } else if (!is_meat && !has_b("GATECH") && offered("GATECH") &&
                           count_b("GAREFN") >= 2 && power_count >= 2 &&
                           combat >= 6) {
                    want = "GATECH";
                } else if (power_out < power_drain + 100 && power_count < 4 &&
                           offered("GAPOWR") && !pending_b("GAPOWR")) {
                    want = "GAPOWR";
                }
            }
            desired_building = want;
            if (!want.empty() && credits >= price_of(want)) {
                const Cand* pc = offer_type[want];
                if (ob.add(*pc, nullptr, "category")) {
                    ordered_building_price = price_of(want);
                    committed_this_tick += ordered_building_price;
                }
            }
            (void)essential;
        } else if (!has_b("GACNST") || active_cat.count("building")) {
            desired_building.clear();
        }

        bool base_threat = false;
        std::vector<const EInfo*> threats;
        for (const EInfo& e : enemies) {
            double best_d = euclid(e.x, e.y, base.x, base.y);
            for (const BInfo& b : buildings)
                best_d = std::min(best_d, euclid(e.x, e.y, b.x, b.y));
            if (best_d <= 22.0) {
                base_threat = true;
                threats.push_back(&e);
            }
        }
        bool recall_all = false;
        if (base_threat) {
            if (threats.size() >= 3) recall_all = true;
            for (const BInfo& b : buildings)
                if (is_key_building(b.type) && b.health <= 40) recall_all = true;
        }

        long long desired_building_price =
            desired_building.empty() ? 0 : price_of(desired_building);
        long long unit_reserve_need = std::min<long long>(
            std::max({active_building_remaining, ordered_building_price,
                      desired_building_price}),
            300);

        auto can_afford_unit = [&](std::string_view t) -> bool {
            long long p = price_of(t);
            if (p <= 0) return true;
            long long buffer = is_mega ? 50 : 150;
            return credits >= p + unit_reserve_need + committed_this_tick + buffer;
        };

        auto add_produce = [&](const std::string& lane, const std::string& type) -> bool {
            if (type.empty()) return false;
            if (ob.lanes.count(lane)) return false;
            auto it = offer_type.find(type);
            if (it == offer_type.end()) return false;
            if (it->second->category != lane) {
                for (const Cand* c : produce_c)
                    if (c->type == type && c->category == lane) {
                        it->second = c;
                        break;
                    }
                if (it->second->category != lane) return false;
            }
            if (!can_afford_unit(type)) return false;
            if (!ob.add(*it->second, nullptr, "category")) return false;
            committed_this_tick += std::max<long long>(0, price_of(type));
            return true;
        };

        auto pick_offered = [&](std::initializer_list<std::string_view> list) -> std::string {
            for (auto t : list)
                if (offered(t)) return std::string(t);
            return {};
        };

        if (!active_cat.count("defense") && !ob.lanes.count("defense") &&
            has_b("GAPILE") && offered("GAPILL") && can_afford_unit("GAPILL")) {
            const int defs = count_b("GAPILL") + count_b("NASAM");
            if (base_threat && defs < 4) add_produce("defense", "GAPILL");
            else if (!base_threat && defs < 2 &&
                     credits >= 1200 + unit_reserve_need)
                add_produce("defense", "GAPILL");
        }

        if (!active_cat.count("infantry") && !ob.lanes.count("infantry")) {
            std::string want;
            const int ggi = count_u("GGI");
            int eng_total = count_u("ENGINEER");
            for (const UInfo& u2 : units)
                if (u2.type == "LCRF" && u2.occupants > 0) eng_total += u2.occupants;
            const int veh = count_u("TNKD") + count_u("MTNK") + count_u("HTNK") + count_u("FV");
            int ggi_target = 8;
            if (count_b("GAREFN") >= 2)
                ggi_target = std::clamp(12 + (veh - 2) * 2, 12, 30);
            else if (veh >= 6)
                ggi_target = std::clamp(12 + (veh - 6) * 2, 12, 30);
            int eng_target = base_threat ? 2 : 1;
            if (is_mega) {
                const int oil_owned = count_b("CAOILD");
                int uncaptured = 0;
                for (const NeutralMem& n : neutrals_)
                    if (contains_sub(n.type, "OIL") || n.type == "CAOILD") ++uncaptured;
                if (oil_owned == 0)
                    eng_target = std::min(3, std::max(2, uncaptured));
                else if (uncaptured > 0)
                    eng_target = std::min(uncaptured, oil_owned >= 2 ? 1 : 2);
                else
                    eng_target = 0;
            }
            if (eng_total < eng_target && offered("ENGINEER") &&
                can_afford_unit("ENGINEER")) {
                want = "ENGINEER";
            } else if (offered("GGI") && ggi < ggi_target) {
                want = "GGI";
            }
            if (!want.empty()) add_produce("infantry", want);
        }

        auto choose_ship = [&]() -> std::string {
            const int dest = count_u("DEST");
            const int aegis = count_u("AEGIS");
            const bool radar = has_b("GAAIRC");
            auto can = [&](std::string_view t) {
                return offered(t) && can_afford_unit(t);
            };
            if (is_mega) {
                const int lcrf = count_u("LCRF");
                if (can("LCRF") && lcrf < 1) return "LCRF";
                if (can("LCRF") && lcrf < 2) return "LCRF";
            }
            if (can("DEST") && dest == 0) return "DEST";
            if (can("AEGIS") && radar && dest >= 2 && aegis < 2) return "AEGIS";
            if (can("DEST") && dest < 6) return "DEST";
            if (can("AEGIS") && radar && aegis < 4) return "AEGIS";
            if (can("DEST")) return "DEST";
            if (can("AEGIS") && radar) return "AEGIS";
            if (can("CARRIER")) return "CARRIER";
            return {};
        };

        if (!active_cat.count("naval") && !ob.lanes.count("naval")) {
            std::string want;
            if (is_naval || is_mega) want = choose_ship();
            if (!want.empty()) add_produce("naval", want);
        }

        if (!active_cat.count("vehicle") && !ob.lanes.count("vehicle")) {
            std::vector<std::string> prefs;
            const int harvesters = count_u("CMIN") + count_u("HARV") + count_u("SMIN");
            const int refineries = count_b("GAREFN");
            const int combat_now = count_u("TNKD") + count_u("MTNK") + count_u("FV");
            if (!is_mega && refineries > 0 && offered("CMIN") &&
                (harvesters == 0 || (harvesters < refineries && combat_now >= 2))) {
                prefs.push_back("CMIN");
            }
            const int tnkd = count_u("TNKD");
            const int mtnk = count_u("MTNK");
            const int fv = count_u("FV");
            if (fv == 0 && offered("FV")) prefs.push_back("FV");
            if (offered("MTNK") && tnkd > 0 && mtnk * 3 < tnkd)
                prefs.push_back("MTNK");
            if (offered("TNKD")) prefs.push_back("TNKD");
            if (offered("MTNK")) prefs.push_back("MTNK");
            if (offered("FV") && fv < 2 && !offered("TNKD") && !offered("MTNK"))
                prefs.push_back("FV");
            for (const Cand* c : prod_by_cat["vehicle"]) {
                if (is_mcv_type(c->type) || is_harvester_type(c->type)) continue;
                if (c->type == "DEST" || c->type == "AEGIS" ||
                    c->type == "LCRF" || c->type == "CARRIER")
                    continue;
                if (std::find(prefs.begin(), prefs.end(), c->type) != prefs.end())
                    continue;
                prefs.push_back(c->type);
            }
            for (const std::string& t : prefs) {
                if (!offered(t)) continue;
                if (add_produce("vehicle", t)) break;
            }
        }

        if (!is_meat && !is_naval && !active_cat.count("aircraft") &&
            !ob.lanes.count("aircraft")) {
            const int tanks = count_u("TNKD") + count_u("MTNK") + count_u("HTNK");
            const int orca = count_u("ORCA");
            const int orca_cap = is_mega ? 6 : 4;
            if (tanks >= 2 && orca < orca_cap && offered("ORCA"))
                add_produce("aircraft", "ORCA");
        }

        std::unordered_map<std::string, std::vector<const Cand*>> attack_by_unit;
        for (const Cand* c : attack_c) attack_by_unit[c->unit].push_back(c);

        auto attack_cand_for = [&](const UInfo& u, const std::string& enemy_id) -> const Cand* {
            auto it = attack_by_unit.find(u.id);
            if (it == attack_by_unit.end()) return nullptr;
            const Cand* fallback = nullptr;
            for (const Cand* c : it->second) {
                if (c->target != enemy_id) continue;
                if (c->kind == "attack") return c;
                if (!fallback) fallback = c;
            }
            return fallback;
        };

        auto nearest_offer_attack = [&](const UInfo& u, const std::unordered_set<std::string>* allowed) -> const Cand* {
            auto it = attack_by_unit.find(u.id);
            if (it == attack_by_unit.end()) return nullptr;
            const Cand* best = nullptr;
            double best_d = std::numeric_limits<double>::max();
            for (const Cand* c : it->second) {
                if (allowed && !allowed->count(c->target)) continue;
                auto eit = enemy_by_id.find(c->target);
                if (eit == enemy_by_id.end()) continue;
                double d = euclid(u.x, u.y, eit->second->x, eit->second->y);
                if (d < best_d) {
                    best_d = d;
                    best = c;
                }
            }
            return best;
        };

        auto choose_target = [&](const UInfo& u, const std::unordered_set<std::string>& allowed) -> const EInfo* {
            const EInfo* best = nullptr;
            double best_score = std::numeric_limits<double>::max();
            auto it = attack_by_unit.find(u.id);
            if (it == attack_by_unit.end()) return nullptr;
            for (const Cand* c : it->second) {
                if (!allowed.count(c->target)) continue;
                auto eit = enemy_by_id.find(c->target);
                if (eit == enemy_by_id.end()) continue;
                const EInfo* e = eit->second;
                double d = euclid(u.x, u.y, e->x, e->y);
                double score = d;
                if (e->category != "building") {
                    if (d <= 14.0) score -= 8.0;
                } else {
                    score += (e->health <= 60 ? -4.0 : 4.0);
                    if (is_key_building(e->type)) score -= 3.0;
                }
                if (is_defense_type(e->type)) score -= 3.0;
                score -= (100 - std::clamp(e->health, 0, 100)) * 0.08;
                if (e->type == "GACNST" || e->type == "GAWEAP" || e->type == "GAYARD")
                    score -= 2.0;
                if (score < best_score) {
                    best_score = score;
                    best = e;
                }
            }
            return best;
        };

        auto issue_attack = [&](const UInfo& u, const Cand* ac) -> bool {
            if (!ac) return false;
            const std::string& tid = ac->target;
            if (u.target == tid) {
                if (u.target_in_range || u.can_fire ||
                    (u.mission == "Attack" && u.moving))
                    return false;
                auto it = last_attack_order_.find(u.id);
                if (it != last_attack_order_.end() && it->second.first == tid &&
                    tick - it->second.second < 12)
                    return false;
            }
            if (ob.actors.count(u.id)) return false;
            if (!ob.add(*ac, "unit", nullptr)) return false;
            last_attack_order_[u.id] = {tid, tick};
            return true;
        };

        auto move_toward = [&](const UInfo& u, Pt goal, long long idx) -> bool {
            goal = clamp_pt(goal);
            if (u.has_dest && u.moving && cheb(u.dest_x, u.dest_y, goal.x, goal.y) <= 4)
                return false;
            if (!u.moving && !u.has_dest && cheb(u.x, u.y, goal.x, goal.y) <= 1)
                return false;
            if (u.has_dest && !u.moving && cheb(u.dest_x, u.dest_y, goal.x, goal.y) <= 2 &&
                cheb(u.x, u.y, goal.x, goal.y) <= 2)
                return false;
            if (u.moving && (tick + idx) % 16 != 0) return false;
            if (!u.moving && (tick + idx) % 3 != 0) return false;
            if (u.has_attack_march) {
                return ob.add_request(ra_arena::request::attack_march(
                                          static_cast<int>(tick), u.id, goal.x, goal.y),
                                      u.id);
            }
            if (u.has_march) {
                return ob.add_request(ra_arena::request::march(
                                          static_cast<int>(tick), u.id, goal.x, goal.y),
                                      u.id);
            }
            if (u.has_attack_move && cheb(u.x, u.y, goal.x, goal.y) <= 8) {
                return ob.add_request(ra_arena::request::attack_move(
                                          static_cast<int>(tick), u.id, goal.x, goal.y),
                                      u.id);
            }
            if (u.has_move && cheb(u.x, u.y, goal.x, goal.y) <= 8) {
                return ob.add_request(ra_arena::request::move(
                                          static_cast<int>(tick), u.id, goal.x, goal.y),
                                      u.id);
            }
            return false;
        };

        auto best_threat = [&](const UInfo& u) -> const EInfo* {
            const EInfo* best = nullptr;
            double best_score = std::numeric_limits<double>::max();
            for (const EInfo* e : threats) {
                double db = euclid(e->x, e->y, base.x, base.y);
                double du = euclid(u.x, u.y, e->x, e->y);
                double score = db + du * 0.15;
                if (e->category == "building" && e->health <= 50) score -= 2.0;
                if (score < best_score) {
                    best_score = score;
                    best = e;
                }
            }
            return best;
        };

        std::vector<const UInfo*> lcrf_units;
        std::vector<const UInfo*> eng_units;
        for (const UInfo& u : units) {
            if (u.type == "LCRF") lcrf_units.push_back(&u);
            else if (u.type == "ENGINEER") eng_units.push_back(&u);
        }
        auto nearest_uncaptured_oil = [&](int fx, int fy, Pt& out) -> bool {
            bool found = false;
            double best = std::numeric_limits<double>::max();
            for (const NeutralMem& n : neutrals_) {
                if (!contains_sub(n.type, "OIL") && n.type != "CAOILD") continue;
                double d = euclid(fx, fy, n.x, n.y);
                if (d < best) {
                    best = d;
                    out = {n.x, n.y};
                    found = true;
                }
            }
            return found;
        };
        auto engineer_oil_target = [&](const UInfo& eng, Pt& out) -> bool {
            bool found = false;
            double best = std::numeric_limits<double>::max();
            for (const NeutralMem& n : neutrals_) {
                if (!contains_sub(n.type, "OIL") && n.type != "CAOILD") continue;
                double penalty = 0.0;
                for (const UInfo* e : eng_units)
                    if (e->id != eng.id && cheb(e->x, e->y, n.x, n.y) <= 6)
                        penalty += 18.0;
                double d = euclid(eng.x, eng.y, n.x, n.y) + penalty;
                if (d < best) {
                    best = d;
                    out = {n.x, n.y};
                    found = true;
                }
            }
            return found;
        };
        auto try_board = [&](const UInfo& eng, const UInfo& ship) -> bool {
            if (!eng.has_board) return false;
            if (ship.capacity >= 0 && ship.occupants >= ship.capacity) return false;
            if (ob.actors.count(eng.id)) return false;
            auto bit = last_board_tick_.find(eng.id);
            if (bit != last_board_tick_.end() && tick - bit->second < 12) return false;
            for (const Cand* c : board_c) {
                if (c->unit == eng.id && c->target == ship.id) {
                    if (!ob.add(*c, "unit", nullptr)) return false;
                    last_board_tick_[eng.id] = tick;
                    return true;
                }
            }
            return false;
        };
        auto nearest_enemy_building = [&](int fx, int fy, Pt& out) -> bool {
            bool found = false;
            double best = std::numeric_limits<double>::max();
            for (const EInfo& e : enemies) {
                if (e.category != "building") continue;
                double d = euclid(fx, fy, e.x, e.y);
                if (d < best) {
                    best = d;
                    out = {e.x, e.y};
                    found = true;
                }
            }
            if (!found) {
                for (const EnemyMem& m : enemy_buildings_) {
                    double d = euclid(fx, fy, m.x, m.y);
                    if (d < best) {
                        best = d;
                        out = {m.x, m.y};
                        found = true;
                    }
                }
            }
            return found;
        };

        auto unit_index = 0;
        for (const UInfo& u : units) {
            const long long idx = unit_index++;
            if (is_mcv_type(u.type)) continue;

            if (u.type == "LCRF") {
                const bool occupied = u.occupants > 0;
                Pt oil_pt{0, 0};
                const bool have_oil = nearest_uncaptured_oil(u.x, u.y, oil_pt);
                Pt ebuild_pt{0, 0};
                const bool have_ebuild = nearest_enemy_building(u.x, u.y, ebuild_pt);
                bool beached = false;
                for (int dy = -3; dy <= 3 && !beached; ++dy) {
                    for (int dx = -3; dx <= 3; ++dx) {
                        int nx = u.x + dx, ny = u.y + dy;
                        if (nx < 0 || ny < 0 || nx > 511 || ny > 511) continue;
                        if (passable_[nx * 512 + ny] & 3) {
                            beached = true;
                            break;
                        }
                    }
                }
                const int ship_cap = u.capacity > 0 ? u.capacity : 12;
                const int ship_load = std::max(0, u.occupants);
                bool near_board_eng = false;
                if (!occupied && ship_load < ship_cap) {
                    for (const UInfo* e : eng_units)
                        if (e->has_board && cheb(u.x, u.y, e->x, e->y) <= 6) {
                            near_board_eng = true;
                            break;
                        }
                }
                const bool near_oil_land = have_oil && cheb(u.x, u.y, oil_pt.x, oil_pt.y) <= 8;
                const bool near_enemy_land = have_ebuild && cheb(u.x, u.y, ebuild_pt.x, ebuild_pt.y) <= 8;
                const bool unload_ready = occupied && beached && u.mission != "Unload" &&
                                          (near_oil_land || near_enemy_land);
                if (unload_ready) {
                    const Cand* uc = nullptr;
                    for (const Cand* c : unload_c)
                        if (c->unit == u.id) {
                            uc = c;
                            break;
                        }
                    if (uc && ob.add(*uc, "unit", nullptr)) continue;
                }
                Pt goal{0, 0};
                bool have_goal = false;
                if (occupied) {
                    int best_e = 100000;
                    const UInfo* near_e = nullptr;
                    for (const UInfo* e : eng_units) {
                        if (!e->has_board) continue;
                        int d = cheb(u.x, u.y, e->x, e->y);
                        if (d < best_e) {
                            best_e = d;
                            near_e = e;
                        }
                    }
                    if (!unload_ready && near_e && best_e <= 14 &&
                        ship_load < std::min(ship_cap, 3)) {
                        bool board_issued = false;
                        if (best_e <= 5) {
                            for (const UInfo* e : eng_units) {
                                if (ship_load >= std::min(ship_cap, 3)) break;
                                if (cheb(u.x, u.y, e->x, e->y) <= 5 &&
                                    try_board(*e, u))
                                    board_issued = true;
                            }
                        }
                        if (board_issued || (best_e <= 5 && near_e->has_board))
                            continue;
                        if (choose_goal({near_e->x, near_e->y}, false, false, goal))
                            have_goal = true;
                        if (best_e > 1 && have_goal) {
                            move_toward(u, goal, idx);
                            continue;
                        }
                    }
                    if (have_oil) {
                        if (choose_goal(oil_pt, false, false, goal)) have_goal = true;
                        else if (choose_goal(oil_pt, true, false, goal)) have_goal = true;
                    } else if (have_ebuild && cheb(u.x, u.y, ebuild_pt.x, ebuild_pt.y) <= 16) {
                        if (choose_goal(ebuild_pt, false, false, goal)) have_goal = true;
                        else if (choose_goal(ebuild_pt, true, false, goal)) have_goal = true;
                    } else {
                        static constexpr int pdirs[12][2] = {
                            {36, 0},   {31, 18},  {18, 31},  {0, 36},
                            {-18, 31}, {-31, 18}, {-36, 0},  {-31, -18},
                            {-18, -31}, {0, -36}, {18, -31}, {31, -18}};
                        Pt org = own_start_.x >= 0 ? own_start_ : base;
                        int k0 = static_cast<int>((tick / 45) % 12);
                        for (int a = 0; a < 12 && !have_goal; ++a) {
                            int k = (k0 + a) % 12;
                            Pt want = clamp_pt({org.x + pdirs[k][0], org.y + pdirs[k][1]});
                            Pt pg{0, 0};
                            if (choose_goal(want, true, false, pg) &&
                                cheb(pg.x, pg.y, u.x, u.y) > 3) {
                                goal = pg;
                                have_goal = true;
                            }
                        }
                        if (!have_goal && choose_goal(search_points[search_idx_], true, true, goal))
                            have_goal = true;
                        else if (!have_goal && have_water_goal) {
                            goal = goal_water;
                            have_goal = true;
                        } else if (!have_goal && have_land_goal) {
                            goal = goal_land;
                            have_goal = true;
                        }
                    }
                } else {
                    if (near_board_eng) continue;
                    bool engineers_at_oil = false;
                    if (have_oil && cheb(u.x, u.y, oil_pt.x, oil_pt.y) <= 12) {
                        for (const UInfo* e : eng_units)
                            if (cheb(e->x, e->y, oil_pt.x, oil_pt.y) <= 10) {
                                engineers_at_oil = true;
                                break;
                            }
                    }
                    if (!engineers_at_oil && have_ebuild &&
                        cheb(u.x, u.y, ebuild_pt.x, ebuild_pt.y) <= 12) {
                        for (const UInfo* e : eng_units)
                            if (cheb(e->x, e->y, ebuild_pt.x, ebuild_pt.y) <= 10) {
                                engineers_at_oil = true;
                                break;
                            }
                    }
                    if (engineers_at_oil) {
                        Pt wait_goal{0, 0};
                        if (choose_goal({u.x, u.y}, true, false, wait_goal)) {
                            if (cheb(u.x, u.y, wait_goal.x, wait_goal.y) > 4)
                                move_toward(u, wait_goal, idx);
                        }
                        continue;
                    }
                    const UInfo* near_eng = nullptr;
                    int best_d = 100000;
                    for (const UInfo* e : eng_units) {
                        if (!e->has_board) continue;
                        if (ob.actors.count(e->id)) continue;
                        int d = cheb(u.x, u.y, e->x, e->y);
                        if (d < best_d) {
                            best_d = d;
                            near_eng = e;
                        }
                    }
                    if (near_eng) {
                        if (best_d <= 4) {
                            int boarded = 0;
                            int cap = u.capacity > 0 ? u.capacity : 12;
                            int load = std::max(0, u.occupants);
                            for (const UInfo* e : eng_units) {
                                if (load + boarded >= cap) break;
                                if (cheb(u.x, u.y, e->x, e->y) <= 5 &&
                                    try_board(*e, u))
                                    ++boarded;
                            }
                        }
                        if (choose_goal({near_eng->x, near_eng->y}, false, false, goal))
                            have_goal = true;
                    }
                }
                if (have_goal) move_toward(u, goal, idx);
                continue;
            }

            if (is_harvester_type(u.type)) {
                if (u.mission != "Harvest" && u.mission != "Unload") {
                    const Cand* best_h = nullptr;
                    int best_d = 100000;
                    for (const Cand* c : harvest_c) {
                        if (c->unit != u.id) continue;
                        int d = cheb(u.x, u.y, c->x, c->y);
                        if (d < best_d) {
                            best_d = d;
                            best_h = c;
                        }
                    }
                    if (best_h) {
                        if (!u.moving || u.mission == "Guard" || u.mission == "None" ||
                            u.mission.empty())
                            ob.add(*best_h, "unit", nullptr);
                    } else if (!u.moving && (u.mission == "Guard" || u.mission == "None" ||
                                             u.mission == "Area_Guard" || u.mission.empty())) {
                        Pt ore_goal = {-1, -1};
                        int best_ore_d = 100000;
                        for (const Value& t : view["terrain"].array()) {
                            if (t["kind"].integer(0) != 5) continue;
                            if (t["passable"].is_null()) continue;
                            if ((t["passable"].integer(0) & 3) == 0) continue;
                            if (!t["ore"].is_null() && t["ore"].integer(0) <= 0) continue;
                            int tx = static_cast<int>(t["x"].integer(0));
                            int ty = static_cast<int>(t["y"].integer(0));
                            int d = cheb(u.x, u.y, tx, ty);
                            if (d > 8) continue;
                            if (d < best_ore_d) {
                                best_ore_d = d;
                                ore_goal = {tx, ty};
                            }
                        }
                        if (ore_goal.x >= 0 && best_ore_d > 0 && u.has_move) {
                            if (!(u.has_dest && cheb(u.dest_x, u.dest_y, ore_goal.x, ore_goal.y) <= 2))
                                ob.add_request(ra_arena::request::move(
                                                   static_cast<int>(tick), u.id, ore_goal.x, ore_goal.y),
                                               u.id);
                        }
                    }
                }
                continue;
            }

            if (u.type == "ENGINEER") {
                if (u.mission == "Capture") continue;
                const Cand* best_cap = nullptr;
                int best_cap_score = 1000;
                for (const Cand* c : capture_c) {
                    if (c->unit != u.id) continue;
                    int tx = 0, ty = 0;
                    int score = 5;
                    bool oil_target = false;
                    auto eit = enemy_by_id.find(c->target);
                    if (eit != enemy_by_id.end()) {
                        tx = eit->second->x;
                        ty = eit->second->y;
                        score = is_defense_type(eit->second->type) ? 3 : 2;
                        oil_target = eit->second->type == "CAOILD";
                    } else {
                        auto nit = neutral_pos.find(c->target);
                        if (nit == neutral_pos.end()) continue;
                        tx = nit->second.first;
                        ty = nit->second.second;
                        auto tit = neutral_type.find(c->target);
                        if (tit != neutral_type.end() &&
                            (contains_sub(tit->second, "OIL") || tit->second == "CAOILD")) {
                            oil_target = true;
                            score = 0;
                        } else {
                            score = 2;
                        }
                    }
                    if (cheb(u.x, u.y, tx, ty) > 4) continue;
                    if (is_mega && !oil_target && score > 0) score += 1;
                    if (score < best_cap_score) {
                        best_cap_score = score;
                        best_cap = c;
                    }
                }
                if (best_cap && ob.add(*best_cap, "unit", nullptr)) continue;
                const Cand* best_er = nullptr;
                for (const Cand* c : eng_repair_c) {
                    if (c->unit != u.id) continue;
                    auto bit = own_bldg_pos.find(c->target);
                    if (bit == own_bldg_pos.end()) continue;
                    if (cheb(u.x, u.y, bit->second.first, bit->second.second) > 6) continue;
                    best_er = c;
                    break;
                }
                if (best_er && ob.add(*best_er, "unit", nullptr)) continue;
                if (is_mega) {
                    Pt local_oil{0, 0};
                    const bool have_local_oil = engineer_oil_target(u, local_oil);
                    if (have_local_oil && cheb(u.x, u.y, local_oil.x, local_oil.y) <= 14) {
                        Pt og{0, 0};
                        if (choose_goal(local_oil, false, false, og))
                            move_toward(u, og, idx);
                        continue;
                    }
                    Pt ebuild_pt{0, 0};
                    if (nearest_enemy_building(u.x, u.y, ebuild_pt) &&
                        cheb(u.x, u.y, ebuild_pt.x, ebuild_pt.y) <= 12) {
                        Pt og{0, 0};
                        if (choose_goal(ebuild_pt, false, false, og))
                            move_toward(u, og, idx);
                        continue;
                    }
                    if (!lcrf_units.empty()) {
                        const UInfo* lc = nullptr;
                        int best_d = 100000;
                        for (const UInfo* l : lcrf_units) {
                            int d = cheb(u.x, u.y, l->x, l->y);
                            if (d < best_d) {
                                best_d = d;
                                lc = l;
                            }
                        }
                        if (lc) {
                            if (best_d <= 4) {
                                try_board(u, *lc);
                                continue;
                            }
                            Pt lgoal{0, 0};
                            if (choose_goal({lc->x, lc->y}, false, false, lgoal))
                                move_toward(u, lgoal, idx);
                        }
                        continue;
                    }
                    if (have_local_oil) {
                        Pt og{0, 0};
                        if (choose_goal(local_oil, false, false, og)) {
                            move_toward(u, og, idx);
                            continue;
                        }
                    }
                }
                Pt goal = have_land_goal ? goal_land : main_target;
                bool go = true;
                if (is_mega) {
                    if (have_oil_goal) goal = oil_goal;
                    else if (has_enemy_target) goal = have_land_goal ? goal_land : main_target;
                } else {
                    int combat_count = count_u("TNKD") + count_u("MTNK") + count_u("FV") +
                                       count_u("GGI");
                    if (combat_count < 4) {
                        go = false;
                    } else {
                        Pt follow{static_cast<int>(acx), static_cast<int>(acy)};
                        Pt fgoal{0, 0};
                        if (choose_goal(follow, false, false, fgoal)) goal = fgoal;
                        else if (have_land_goal) goal = goal_land;
                    }
                }
                if (go) move_toward(u, goal, idx);
                continue;
            }

            bool combat = u.category == "vehicle" || u.category == "infantry" ||
                          u.category == "naval" || u.category == "aircraft";
            if (!combat) continue;

            if (base_threat && (recall_all || euclid(u.x, u.y, base.x, base.y) <= 40.0)) {
                const EInfo* th = best_threat(u);
                if (th) {
                    const Cand* ac = attack_cand_for(u, th->id);
                    if (ac) {
                        issue_attack(u, ac);
                    } else {
                        std::unordered_set<std::string> allowed;
                        for (const EInfo* t : threats) allowed.insert(t->id);
                        const Cand* alt = nearest_offer_attack(u, &allowed);
                        if (alt) {
                            issue_attack(u, alt);
                        } else {
                            Pt tgoal = have_land_goal ? goal_land : Pt{th->x, th->y};
                            if (u.category == "naval" && have_water_goal) tgoal = goal_water;
                            move_toward(u, tgoal, idx);
                        }
                    }
                    continue;
                }
            }

            if (!u.target.empty() && enemy_by_id.count(u.target)) {
                if (u.target_in_range || u.can_fire || u.mission == "Attack")
                    continue;
            }

            const auto ait = attack_by_unit.find(u.id);
            if (ait != attack_by_unit.end() && !ait->second.empty()) {
                std::unordered_set<std::string> allowed;
                for (const Cand* c : ait->second) {
                    auto eit = enemy_by_id.find(c->target);
                    if (eit == enemy_by_id.end()) continue;
                    double d = euclid(u.x, u.y, eit->second->x, eit->second->y);
                    double radius = eit->second->category == "building" ? 30.0 : 24.0;
                    if (d <= radius) allowed.insert(c->target);
                }
                const EInfo* chosen = nullptr;
                if (!allowed.empty()) chosen = choose_target(u, allowed);
                if (chosen) {
                    const Cand* ac = attack_cand_for(u, chosen->id);
                    if (ac) {
                        issue_attack(u, ac);
                        continue;
                    }
                }
            }

            if (u.has_attack_march || u.has_march || u.has_attack_move || u.has_move) {
                Pt goal = main_target;
                if (u.category == "naval") {
                    if (!naval_attack_ready) {
                        if (have_stage_water) goal = stage_water_goal;
                        else if (have_water_goal) goal = goal_water;
                    } else if (have_water_goal) {
                        goal = goal_water;
                    } else if (have_land_goal) {
                        goal = goal_land;
                    }
                } else if (!land_attack_ready) {
                    if (have_stage_land) goal = stage_land_goal;
                    else if (have_land_goal) goal = goal_land;
                } else if (have_land_goal) {
                    goal = goal_land;
                }
                move_toward(u, goal, idx);
            }
        }

        {
            std::unordered_set<std::string> present_ids;
            for (const BInfo& b : buildings) present_ids.insert(b.id);
            for (auto it = rally_sent_.begin(); it != rally_sent_.end();) {
                if (!present_ids.count(it->first))
                    it = rally_sent_.erase(it);
                else
                    ++it;
            }
            Pt rally_desired = base;
            double dx = static_cast<double>(main_target.x - base.x);
            double dy = static_cast<double>(main_target.y - base.y);
            double len = std::sqrt(dx * dx + dy * dy);
            if (len > 1.0) {
                rally_desired.x = base.x + static_cast<int>(dx * 9.0 / len);
                rally_desired.y = base.y + static_cast<int>(dy * 9.0 / len);
            } else {
                rally_desired.x = base.x + 6;
                rally_desired.y = base.y;
            }
            rally_desired = clamp_pt(rally_desired);
            for (const BInfo& b : buildings) {
                if (!b.has_set_rally || b.under_construction) continue;
                if (b.type != "GAPILE" && b.type != "GAWEAP" &&
                    b.type != "GAYARD" && b.type != "GAAIRC")
                    continue;
                Pt goal{0, 0};
                bool have_goal = false;
                if (b.type == "GAYARD")
                    have_goal = choose_goal(rally_desired, true, false, goal);
                if (!have_goal)
                    have_goal = choose_goal(rally_desired, false, false, goal);
                if (!have_goal) goal = clamp_pt(rally_desired);
                auto it = rally_sent_.find(b.id);
                bool need = (it == rally_sent_.end());
                if (!need && tick - it->second.second >= 180 &&
                    cheb(it->second.first.x, it->second.first.y, goal.x, goal.y) > 4)
                    need = true;
                if (need) {
                    std::string req = ra_arena::request::set_rally(
                        static_cast<int>(tick), b.id, goal.x, goal.y);
                    if (ob.add_request(req, b.id)) {
                        rally_sent_[b.id] = {goal, tick};
                        last_rally_tick_ = tick;
                    }
                }
            }
        }

        if (view["superweapons"].is_array() && !view["superweapons"].array().empty() &&
            tick - last_super_tick_ >= 200) {
            Pt sw_goal = main_target;
            if (!enemies.empty()) {
                double sx = 0, sy = 0;
                int n = 0;
                for (const EInfo& e : enemies) {
                    sx += e.x;
                    sy += e.y;
                    ++n;
                }
                if (n > 0) sw_goal = clamp_pt({static_cast<int>(sx / n), static_cast<int>(sy / n)});
            } else if (!enemy_buildings_.empty()) {
                sw_goal = clamp_pt({enemy_buildings_.front().x, enemy_buildings_.front().y});
            }
            bool have_target = !enemies.empty() || !enemy_buildings_.empty();
            if (have_target) {
                for (const Value& sw : view["superweapons"].array()) {
                    std::string type(sw["type"].string());
                    std::string target(sw["target"].string());
                    if (target != "cell") continue;
                    if (!(contains_sub(type, "Para") || contains_sub(type, "Weather") ||
                          contains_sub(type, "Nuke") || contains_sub(type, "Lightning") ||
                          contains_sub(type, "Chrono") || contains_sub(type, "Mutant") ||
                          contains_sub(type, "Bomb") || contains_sub(type, "Artillery")))
                        continue;
                    std::string req = ra_arena::request::superweapon(
                        static_cast<int>(tick), type, sw_goal.x, sw_goal.y);
                    if (ob.add_request(req, std::string(), std::string())) {
                        last_super_tick_ = tick;
                        break;
                    }
                }
            }
        }

        return ob.orders;
    }

private:
    static long long pos_key(int x, int y) {
        return (static_cast<long long>(x) << 20) ^ static_cast<long long>(y);
    }

    Mode mode_ = Mode::Unknown;
    int map_w_ = 0;
    int map_h_ = 0;
    int map_extent_ = 0;
    std::vector<std::uint8_t> explored_ = std::vector<std::uint8_t>(512 * 512, 0);
    std::vector<std::uint8_t> passable_ = std::vector<std::uint8_t>(512 * 512, 0);
    std::vector<int> land_cells_;
    std::vector<int> water_cells_;
    int search_idx_ = 0;
    long long search_start_tick_ = -1;
    bool naval_yard_blocked_ = false;
    int naval_yard_stall_ = 0;
    long long last_yard_cancel_tick_ = -10000;
    std::unordered_map<std::string, int> ready_stall_count_;
    std::string paused_type_;
    long long paused_since_tick_ = -1;
    long long last_paused_cancel_tick_ = -10000;
    std::unordered_map<std::string, long long> last_board_tick_;
    std::unordered_map<std::string, std::pair<std::string, long long>> last_attack_order_;
    std::unordered_map<std::string, std::pair<Pt, long long>> rally_sent_;
    Pt last_contact_{0, 0};
    long long last_contact_frame_ = -10000;
    Pt last_search_goal_{0, 0};
    bool last_search_goal_set_ = false;
    Pt own_start_{-1, -1};
    bool cy_seen_ = false;
    long long last_deploy_tick_ = -1000;
    long long last_place_tick_ = -10000;
    int last_place_x_ = -1;
    int last_place_y_ = -1;
    std::string last_place_type_;
    long long last_rally_tick_ = -10000;
    long long last_super_tick_ = -10000;
    std::vector<EnemyMem> enemy_buildings_;
    std::vector<NeutralMem> neutrals_;
    std::unordered_map<long long, int> bldg_last_health_;
    std::unordered_map<long long, bool> repair_started_;
    std::unordered_map<long long, long long> repair_tick_;
};

}  // namespace

int main() {
    GermanBot bot;
    return ra_arena::run(
        [&](const Value& view) { return bot.decide(view); },
        {.name = "german-arena", .version = "1.0.0", .cache = &bot.cache});
}
