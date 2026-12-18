#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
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

using ra_arena::Value;

constexpr int kMapSize = 512;
constexpr int kMapArea = kMapSize * kMapSize;

struct Point {
    int x = 0;
    int y = 0;
};

struct Action {
    std::string id;
    std::string kind;
    std::string unit;
    std::string type;
    std::string category;
    std::string target;
    int x = -1;
    int y = -1;
};

struct Object {
    std::string id;
    std::string category;
    std::string type;
    int x = 0;
    int y = 0;
    int health = 100;
};

int distance2(int ax, int ay, int bx, int by) {
    const int dx = ax - bx;
    const int dy = ay - by;
    return dx * dx + dy * dy;
}

double distance(int ax, int ay, int bx, int by) {
    return std::sqrt(static_cast<double>(distance2(ax, ay, bx, by)));
}

int clamp_cell(int v) {
    return std::clamp(v, 3, kMapSize - 4);
}

bool ends_with(std::string_view text, std::string_view suffix) {
    return text.size() >= suffix.size() && text.substr(text.size() - suffix.size()) == suffix;
}

bool is_mcv(std::string_view type) {
    return type == "AMCV" || type == "SMCV" || type == "PCV";
}

bool is_harvester(std::string_view type) {
    return type == "CMIN" || type == "HARV" || type == "SMIN";
}

bool is_engineer(std::string_view type) {
    return type == "ENGINEER" || type == "ENGINEER2";
}

bool is_dog(std::string_view type) {
    return type == "ADOG" || type == "DOG";
}

bool is_power(std::string_view type) {
    return ends_with(type, "POWR") || type == "NATBNR";
}

bool is_refinery(std::string_view type) {
    return ends_with(type, "REFN");
}

bool is_barracks(std::string_view type) {
    return ends_with(type, "PILE") || ends_with(type, "HAND") || type == "YABRCK";
}

bool is_factory(std::string_view type) {
    return ends_with(type, "WEAP");
}

bool is_radar(std::string_view type) {
    return ends_with(type, "AIRC") || ends_with(type, "ADR") || type == "NAPSIS";
}

bool is_tech_lab(std::string_view type) {
    return ends_with(type, "TECH");
}

bool is_depot(std::string_view type) {
    return ends_with(type, "DEPT") || ends_with(type, "YGRND");
}

bool is_construction_yard(std::string_view type) {
    return ends_with(type, "CNST");
}

bool is_anti_armor(std::string_view type) {
    return type == "GTNK" || type == "MTNK" || type == "MGTK" || type == "HTNK" ||
           type == "HTK" || type == "APOC" || type == "LTNK" || type == "YTNK";
}

bool is_anti_infantry(std::string_view type) {
    return type == "FV" || type == "MGTK" || type == "SHK" || type == "FLAKT" ||
           type == "YTNK" || type == "BRUTE";
}

bool is_aircraft(std::string_view type) {
    return type == "ORCA" || type == "ZEP" || type == "DISK" || type == "HORNET";
}

class MapMemory {
public:
    void update(const Value& view) {
        visible_.fill(0);
        for (const auto& row : view["exploredTerrain"].array()) {
            const int y = static_cast<int>(row["y"].integer(-1));
            const int x = static_cast<int>(row["x"].integer(-1));
            const auto cells = row["cells"].string();
            if (y < 0 || y >= kMapSize || x < 0 || x >= kMapSize) continue;
            for (std::size_t i = 0; i < cells.size(); ++i) {
                const int px = x + static_cast<int>(i);
                if (px >= kMapSize) break;
                const auto cell = ra_arena::decode_explored_cell(cells[i]);
                if (cell.kind < 0) continue;
                const int at = y * kMapSize + px;
                terrain_[at] = static_cast<std::uint8_t>(cell.kind);
                explored_[at] = 1;
            }
        }
        for (const auto& tile : view["terrain"].array()) {
            const int x = static_cast<int>(tile["x"].integer(-1));
            const int y = static_cast<int>(tile["y"].integer(-1));
            const int kind = static_cast<int>(tile["kind"].integer(-1));
            if (x < 0 || y < 0 || x >= kMapSize || y >= kMapSize || kind < 0) continue;
            const int at = y * kMapSize + x;
            terrain_[at] = static_cast<std::uint8_t>(kind);
            explored_[at] = 1;
            visible_[at] = 1;
        }
    }

    int kind(int x, int y) const {
        if (x < 0 || y < 0 || x >= kMapSize || y >= kMapSize) return -1;
        return terrain_[y * kMapSize + x];
    }

    bool known(int x, int y) const {
        return x >= 0 && y >= 0 && x < kMapSize && y < kMapSize && explored_[y * kMapSize + x];
    }

    bool visible(int x, int y) const {
        return x >= 0 && y >= 0 && x < kMapSize && y < kMapSize && visible_[y * kMapSize + x];
    }

    Point nearest_buildable(int x, int y, int radius = 24) const {
        Point best{x, y};
        int best_score = std::numeric_limits<int>::max();
        for (int dy = -radius; dy <= radius; ++dy) {
            for (int dx = -radius; dx <= radius; ++dx) {
                const int px = x + dx;
                const int py = y + dy;
                if (px < 2 || py < 2 || px >= kMapSize - 2 || py >= kMapSize - 2) continue;
                if (!known(px, py)) continue;
                const int k = kind(px, py);
                if (!is_buildable_kind(k)) continue;
                const int d = dx * dx + dy * dy;
                const int edge = std::min({px, py, kMapSize - 1 - px, kMapSize - 1 - py});
                const int score = d * 4 + (edge < 4 ? (4 - edge) * 30 : 0);
                if (score < best_score) {
                    best_score = score;
                    best = {px, py};
                }
            }
        }
        return best;
    }

    int clearance(int x, int y, int radius) const {
        int score = 0;
        for (int dy = -radius; dy <= radius; ++dy) {
            for (int dx = -radius; dx <= radius; ++dx) {
                if (!known(x + dx, y + dy)) continue;
                score += is_buildable_kind(kind(x + dx, y + dy)) ? 3 : -6;
            }
        }
        return score;
    }

    bool has_clearance(int x, int y, int radius) const {
        for (int dy = -radius; dy <= radius; ++dy)
            for (int dx = -radius; dx <= radius; ++dx)
                if (!known(x + dx, y + dy) || !is_buildable_kind(kind(x + dx, y + dy)))
                    return false;
        return true;
    }

    Point nearest_deployable(int x, int y, int radius = 38) const {
        Point best{x, y};
        int best_score = std::numeric_limits<int>::max();
        for (int dy = -radius; dy <= radius; ++dy) {
            for (int dx = -radius; dx <= radius; ++dx) {
                const int px = x + dx;
                const int py = y + dy;
                if (px < 3 || py < 3 || px >= kMapSize - 3 || py >= kMapSize - 3) continue;
                if (!known(px, py) || !is_buildable_kind(kind(px, py))) continue;
                bool valid = true;
                for (int oy = -2; oy <= 2 && valid; ++oy) {
                    for (int ox = -2; ox <= 2; ++ox) {
                        if (!known(px + ox, py + oy) || !is_buildable_kind(kind(px + ox, py + oy))) {
                            valid = false;
                            break;
                        }
                    }
                }
                if (!valid) continue;
                const int d = dx * dx + dy * dy;
                if (d < best_score) {
                    best_score = d;
                    best = {px, py};
                }
            }
        }
        if (best_score == std::numeric_limits<int>::max()) return nearest_buildable(x, y, radius);
        return best;
    }

    Point nearest_resource(int x, int y, int radius = 45) const {
        Point best{x, y};
        int best_score = std::numeric_limits<int>::max();
        for (int dy = -radius; dy <= radius; ++dy) {
            for (int dx = -radius; dx <= radius; ++dx) {
                const int px = x + dx;
                const int py = y + dy;
                if (!known(px, py) || kind(px, py) != 5) continue;
                const int d = dx * dx + dy * dy;
                if (d < best_score) {
                    best_score = d;
                    best = {px, py};
                }
            }
        }
        return best;
    }

    static bool is_buildable_kind(int kind) {
        return kind == 0 || kind == 1 || kind == 8;
    }

private:
    std::array<std::uint8_t, kMapArea> terrain_{};
    std::array<std::uint8_t, kMapArea> explored_{};
    std::array<std::uint8_t, kMapArea> visible_{};
};

int base_site_quality(const MapMemory& map, int cx, int cy) {
    if (!map.has_clearance(cx, cy, 2)) return 0;
    std::vector<Point> reserved;
    int quality = 0;
    for (int by = cy - 10; by <= cy + 8; ++by) {
        for (int bx = cx - 10; bx <= cx + 8; ++bx) {
            bool clear = true;
            for (int dy = 0; dy < 3 && clear; ++dy)
                for (int dx = 0; dx < 3; ++dx)
                    if (!map.known(bx + dx, by + dy) ||
                        !MapMemory::is_buildable_kind(map.kind(bx + dx, by + dy))) {
                        clear = false;
                        break;
                    }
            if (!clear) continue;
            bool overlaps = bx + 2 >= cx - 1 && bx <= cx + 1 &&
                            by + 2 >= cy - 1 && by <= cy + 1;
            for (const auto& p : reserved)
                if (bx + 2 >= p.x && bx <= p.x + 2 && by + 2 >= p.y && by <= p.y + 2) {
                    overlaps = true;
                    break;
                }
            if (overlaps) continue;
            reserved.push_back({bx, by});
            if (++quality >= 8) return quality;
        }
    }
    return quality;
}

class TerrainPlanner {
public:
    void build(const MapMemory& map, const Point& goal) {
        if (++generation_ == 0) {
            stamp_.fill(0);
            generation_ = 1;
        }
        if (!map.known(goal.x, goal.y)) return;
        std::vector<int> queue;
        queue.reserve(4096);
        const int target = goal.y * kMapSize + goal.x;
        stamp_[target] = generation_;
        dist_[target] = 0;
        queue.push_back(target);
        for (std::size_t head = 0; head < queue.size(); ++head) {
            const int at = queue[head];
            const int x = at % kMapSize;
            const int y = at / kMapSize;
            const int next_dist = dist_[at] + 1;
            const int neighbors[4] = {
                y > 0 ? at - kMapSize : -1,
                y + 1 < kMapSize ? at + kMapSize : -1,
                x > 0 ? at - 1 : -1,
                x + 1 < kMapSize ? at + 1 : -1
            };
            for (const int next : neighbors) {
                if (next < 0 || stamp_[next] == generation_) continue;
                const int kind = map.kind(next % kMapSize, next / kMapSize);
                if (!map.known(next % kMapSize, next / kMapSize)) continue;
                if (!MapMemory::is_buildable_kind(kind) && kind != 7) continue;
                stamp_[next] = generation_;
                dist_[next] = next_dist;
                queue.push_back(next);
            }
        }
    }

    int distance(int x, int y) const {
        if (x < 0 || y < 0 || x >= kMapSize || y >= kMapSize) return -1;
        const int at = y * kMapSize + x;
        return stamp_[at] == generation_ ? dist_[at] : -1;
    }

private:
    std::array<int, kMapArea> dist_{};
    std::array<int, kMapArea> stamp_{};
    int generation_ = 0;
};

class MovementGraph {
public:
    void add(int from, int to) {
        auto& edges = edges_[from];
        if (std::find(edges.begin(), edges.end(), to) == edges.end()) edges.push_back(to);
    }

    std::unordered_map<int, int> distances(int start) const {
        std::unordered_map<int, int> result;
        std::vector<int> queue{start};
        result[start] = 0;
        for (std::size_t head = 0; head < queue.size(); ++head) {
            const int at = queue[head];
            const auto it = edges_.find(at);
            if (it == edges_.end()) continue;
            for (const int next : it->second) {
                if (result.find(next) != result.end()) continue;
                result[next] = result[at] + 1;
                queue.push_back(next);
            }
        }
        return result;
    }

    int next_step(int start, int goal) const {
        std::unordered_map<int, int> parent;
        std::vector<int> queue{start};
        parent[start] = -1;
        for (std::size_t head = 0; head < queue.size(); ++head) {
            const int at = queue[head];
            if (at == goal) break;
            const auto it = edges_.find(at);
            if (it == edges_.end()) continue;
            for (const int next : it->second) {
                if (parent.find(next) != parent.end()) continue;
                parent[next] = at;
                queue.push_back(next);
            }
        }
        if (parent.find(goal) == parent.end()) return -1;
        int at = goal;
        while (parent[at] != start && parent[at] >= 0) at = parent[at];
        return parent[at] == start ? at : -1;
    }

private:
    std::unordered_map<int, std::vector<int>> edges_;
};

class OrderBook {
public:
    std::vector<std::string> orders;
    std::unordered_set<std::string> units;
    std::unordered_set<std::string> lanes;
    std::unordered_set<std::string> weapons;
    int cap = 128;

    bool full() const {
        return static_cast<int>(orders.size()) >= cap;
    }

    bool add(const Action& action, bool production_control = false) {
        if (action.id.empty() || full()) return false;
        if (!action.unit.empty() && !units.insert(action.unit).second) return false;
        if (production_control && !action.category.empty() && !lanes.insert(action.category).second)
            return false;
        orders.push_back(action.id);
        return true;
    }

    bool request(int tick, std::string_view kind, const std::string& actor,
                 int x, int y) {
        if (full() || actor.empty() || !units.insert(actor).second) return false;
        orders.push_back("r:" + std::to_string(tick) + ":" + std::string(kind) + ":" +
                         actor + ":" + std::to_string(x) + ":" + std::to_string(y));
        return true;
    }

    bool request_target(int tick, std::string_view kind, const std::string& actor,
                        const std::string& target) {
        if (full() || actor.empty() || target.empty() || !units.insert(actor).second) return false;
        orders.push_back("r:" + std::to_string(tick) + ":" + std::string(kind) + ":" +
                         actor + ":" + target);
        return true;
    }

    bool request_simple(int tick, std::string_view kind, const std::string& actor) {
        if (full() || actor.empty() || !units.insert(actor).second) return false;
        orders.push_back("r:" + std::to_string(tick) + ":" + std::string(kind) + ":" + actor);
        return true;
    }

    bool superweapon(int tick, const std::string& type, int x, int y) {
        if (full() || type.empty() || !weapons.insert(type).second) return false;
        orders.push_back("r:" + std::to_string(tick) + ":superweapon:" + type + ":" +
                         std::to_string(x) + ":" + std::to_string(y));
        return true;
    }
};

Object read_object(const Value& value) {
    Object object;
    object.id = std::string(value["id"].string());
    object.category = std::string(value["category"].string());
    object.type = std::string(value["type"].string());
    object.x = static_cast<int>(value["x"].integer(0));
    object.y = static_cast<int>(value["y"].integer(0));
    object.health = static_cast<int>(value["health"].integer(100));
    return object;
}

std::vector<Action> read_actions(const Value& view) {
    std::vector<Action> actions;
    for (const auto& value : view["actions"].array()) {
        if (value["kind"].string() == "wait") continue;
        Action action;
        action.id = std::string(value["id"].string());
        action.kind = std::string(value["kind"].string());
        action.unit = std::string(value["unit"].string());
        action.type = std::string(value["type"].string());
        action.category = std::string(value["category"].string());
        action.target = std::string(value["target"].string());
        action.x = static_cast<int>(value["x"].integer(-1));
        action.y = static_cast<int>(value["y"].integer(-1));
        actions.push_back(std::move(action));
    }
    return actions;
}

bool has_capability(const Value& object, std::string_view capability) {
    for (const auto& value : object["capabilities"].array())
        if (value.string() == capability) return true;
    return false;
}

bool production_has_type(const Value& view, std::string_view type) {
    for (const auto& item : view["production"].array())
        if (item["type"].string() == type) return true;
    return false;
}

bool production_has_kind(const Value& view, bool (*predicate)(std::string_view)) {
    for (const auto& item : view["production"].array())
        if (predicate(item["type"].string())) return true;
    return false;
}

bool production_lane_active(const Value& view, std::string_view category, int allowed = 1) {
    int count = 0;
    for (const auto& item : view["production"].array()) {
        if (item["category"].string() != category) continue;
        const auto state = item["state"].string();
        if (state == "building" || state == "queued" || state == "paused") {
            count += 1 + static_cast<int>(item["queued"].integer(0));
        }
    }
    return count >= allowed;
}

int count_objects(const std::vector<Object>& objects, bool (*predicate)(std::string_view)) {
    return static_cast<int>(std::count_if(objects.begin(), objects.end(),
        [&](const Object& object) { return predicate(object.type); }));
}

std::vector<Object> read_objects(const Value& view, std::string_view field) {
    std::vector<Object> objects;
    for (const auto& value : view[field].array()) objects.push_back(read_object(value));
    return objects;
}

bool is_combat_unit(const Object& unit) {
    if (unit.category != "infantry" && unit.category != "vehicle" && unit.category != "aircraft")
        return false;
    if (is_mcv(unit.type) || is_harvester(unit.type) || is_engineer(unit.type)) return false;
    if (unit.type == "SPY") return false;
    return true;
}

int approximate_cost(std::string_view type) {
    if (is_power(type)) return 800;
    if (is_refinery(type)) return 2000;
    if (is_barracks(type)) return 500;
    if (is_factory(type)) return 2000;
    if (is_radar(type)) return 500;
    if (is_tech_lab(type)) return 1000;
    if (is_depot(type)) return 800;
    if (is_harvester(type)) return 1400;
    if (is_engineer(type)) return 500;
    if (type == "GGI" || type == "E1" || type == "E2" || type == "INIT") return 200;
    if (type == "FV" || type == "FLAKT" || type == "LTNK" || type == "YTNK") return 600;
    if (type == "MGTK" || type == "APOC" || type == "V3") return 1200;
    if (type == "ORCA" || type == "ZEP" || type == "DISK") return 1600;
    return 700;
}

std::string choose_building(const Value& view, const std::vector<Object>& buildings) {
    const int powers = count_objects(buildings, is_power);
    const int refineries = count_objects(buildings, is_refinery);
    const int barracks = count_objects(buildings, is_barracks);
    const int factories = count_objects(buildings, is_factory);
    const int radars = count_objects(buildings, is_radar);
    const int labs = count_objects(buildings, is_tech_lab);
    const int depots = count_objects(buildings, is_depot);
    const auto credits = view["economy"]["credits"].integer(0);
    const int output = static_cast<int>(view["economy"]["powerOutput"].integer(0));
    const int drain = static_cast<int>(view["economy"]["powerDrain"].integer(0));
    const int tick = static_cast<int>(view["tick"].integer(0));

    if (powers == 0 && !production_has_kind(view, is_power)) return "GAPOWR";
    if (refineries == 0 && !production_has_kind(view, is_refinery)) return "GAREFN";
    if (barracks == 0 && !production_has_kind(view, is_barracks)) return "GAPILE";
    if (factories == 0 && !production_has_kind(view, is_factory)) return "GAWEAP";

    if (output < drain + 70 && !production_has_kind(view, is_power)) return "GAPOWR";
    if (radars == 0 && factories > 0 && !production_has_kind(view, is_radar) && credits >= 900)
        return "GAAIRC";
    if (labs == 0 && radars > 0 && !production_has_kind(view, is_tech_lab) && credits >= 1800)
        return "GATECH";
    if (refineries < 2 && tick > 180 && !production_has_kind(view, is_refinery) && credits >= 3200)
        return "GAREFN";
    if (output < drain + 110 && !production_has_kind(view, is_power)) return "GAPOWR";
    if (factories < 2 && tick > 520 && !production_has_kind(view, is_factory) && credits >= 5000)
        return "GAWEAP";
    if (depots == 0 && tick > 300 && !production_has_kind(view, is_depot) && credits >= 2200)
        return "GADEPT";
    if (refineries < 3 && tick > 700 && !production_has_kind(view, is_refinery) && credits >= 5000)
        return "GAREFN";
    return {};
}

int footprint_radius(std::string_view type) {
    if (is_construction_yard(type) || is_factory(type) || is_tech_lab(type)) return 3;
    if (is_refinery(type)) return 3;
    if (is_depot(type)) return 3;
    return 2;
}

int placement_score(const Action& action, const std::vector<Object>& buildings,
                    const Point& center, const Point& direction, const MapMemory& map) {
    const double dx = static_cast<double>(direction.x);
    const double dy = static_cast<double>(direction.y);
    const double len = std::hypot(dx, dy);
    const double ux = len > 0.001 ? dx / len : 0.0;
    const double uy = len > 0.001 ? dy / len : 0.0;
    Point desired{center.x, center.y};
    double center_weight = 0.25;
    if (is_power(action.type)) {
        desired.x = static_cast<int>(center.x - ux * 3 + uy * 5);
        desired.y = static_cast<int>(center.y - uy * 3 - ux * 5);
        center_weight = 0.15;
    } else if (is_refinery(action.type)) {
        const Point ore = map.nearest_resource(center.x, center.y);
        desired = ore;
        center_weight = 0.08;
    } else if (is_barracks(action.type)) {
        desired.x = static_cast<int>(center.x + ux * 7 - uy * 4);
        desired.y = static_cast<int>(center.y + uy * 7 + ux * 4);
        center_weight = 0.35;
    } else if (is_factory(action.type)) {
        desired.x = static_cast<int>(center.x + ux * 7 + uy * 6);
        desired.y = static_cast<int>(center.y + uy * 7 - ux * 6);
        center_weight = 0.35;
    } else if (is_radar(action.type)) {
        desired.x = static_cast<int>(center.x + ux * 10 + uy * 3);
        desired.y = static_cast<int>(center.y + uy * 10 - ux * 3);
        center_weight = 0.25;
    } else if (is_tech_lab(action.type)) {
        desired.x = static_cast<int>(center.x - ux * 7 - uy * 4);
        desired.y = static_cast<int>(center.y - uy * 7 + ux * 4);
        center_weight = 0.25;
    } else if (is_depot(action.type)) {
        desired.x = static_cast<int>(center.x + ux * 3 + uy * 9);
        desired.y = static_cast<int>(center.y + uy * 3 - ux * 9);
        center_weight = 0.2;
    }

    const double center_distance = distance(action.x, action.y, center.x, center.y);
    double score = distance(action.x, action.y, desired.x, desired.y) + center_distance * center_weight;
    const int radius = footprint_radius(action.type);
    for (const auto& building : buildings) {
        const double d = distance(action.x, action.y, building.x, building.y);
        const int needed = radius + footprint_radius(building.type) + 1;
        if (d < needed) score += (needed - d) * 45.0;
    }
    const int edge = std::min({action.x, action.y, kMapSize - 1 - action.x, kMapSize - 1 - action.y});
    if (edge < 4) score += (4 - edge) * 20.0;
    score += ((action.x * 17 + action.y * 31 + action.x * action.y) % 11) * 0.01;
    return static_cast<int>(score * 100.0);
}

void place_buildings(OrderBook& book, const std::vector<Action>& actions,
                     const std::vector<Object>& buildings, const Point& center,
                     const Point& direction, const MapMemory& map) {
    std::vector<std::string> ready_types;
    for (const auto& action : actions)
        if (action.kind == "place" && action.x >= 0 && action.y >= 0 &&
            std::find(ready_types.begin(), ready_types.end(), action.type) == ready_types.end())
            ready_types.push_back(action.type);

    for (const auto& type : ready_types) {
        const Action* best = nullptr;
        int best_score = std::numeric_limits<int>::max();
        for (const auto& action : actions) {
            if (action.kind != "place" || action.type != type || action.x < 0 || action.y < 0) continue;
            const int score = placement_score(action, buildings, center, direction, map);
            if (score < best_score) {
                best_score = score;
                best = &action;
            }
        }
        if (best) book.add(*best);
        if (book.full() || book.orders.size() >= 6) break;
    }
}

std::string choose_vehicle(const std::vector<Object>& units,
                           const std::vector<Object>& enemies, int refineries) {
    const int harvesters = count_objects(units, is_harvester);
    const int target_harvesters = std::min(4, refineries + (refineries > 1 ? 1 : 0));
    if (harvesters < target_harvesters) return "CMIN";

    int enemy_armor = 0;
    int enemy_soft = 0;
    int enemy_air = 0;
    for (const auto& enemy : enemies) {
        if (enemy.category == "vehicle") ++enemy_armor;
        else if (enemy.category == "infantry") ++enemy_soft;
        else if (enemy.category == "aircraft") ++enemy_air;
    }
    const int combat = static_cast<int>(std::count_if(units.begin(), units.end(), is_combat_unit));
    if (enemy_air > 0 && combat < 10) return "FV";
    if (enemy_armor > enemy_soft + 2 && combat < 14) return "GTNK";
    if (combat > 0 && combat % 5 == 4) return "FV";
    if (combat > 0 && combat % 4 == 3) return "MTNK";
    return "GTNK";
}

std::string choose_infantry(const Value& view, const std::vector<Object>& units,
                            const std::vector<Object>& enemies) {
    const int engineers = count_objects(units, is_engineer);
    const int combat = static_cast<int>(std::count_if(units.begin(), units.end(), is_combat_unit));
    const int credits = static_cast<int>(view["economy"]["credits"].integer(0));
    if (engineers < 1 && credits >= 900) return "ENGINEER";
    if (!enemies.empty() && engineers < 2 && credits >= 1500) return "ENGINEER";
    if (combat < 10 || credits > 3500) return "GGI";
    return {};
}

void produce_units(OrderBook& book, const Value& view, const std::vector<Action>& actions,
                   const std::vector<Object>& units, const std::vector<Object>& buildings,
                   const std::vector<Object>& enemies) {
    const int credits = static_cast<int>(view["economy"]["credits"].integer(0));
    const int refineries = count_objects(buildings, is_refinery);
    const int barracks = count_objects(buildings, is_barracks);
    const int factories = count_objects(buildings, is_factory);
    const bool lab = count_objects(buildings, is_tech_lab) > 0;

    if (barracks > 0 && !production_lane_active(view, "infantry", 1)) {
        std::string want = choose_infantry(view, units, enemies);
        if (want.empty() || credits < approximate_cost(want) + 150) want.clear();
        if (want.empty()) {
            for (const auto& action : actions)
                if (action.kind == "produce" && action.category == "infantry" &&
                    (action.type == "GGI" || action.type == "E1")) {
                    want = action.type;
                    break;
                }
        }
        for (const auto& action : actions)
            if (action.kind == "produce" && action.category == "infantry" && action.type == want) {
                book.add(action, true);
                break;
            }
    }

    if (factories > 0 && !production_lane_active(view, "vehicle", credits > 2600 ? 2 : 1)) {
        std::string want = choose_vehicle(units, enemies, refineries);
        int combat = static_cast<int>(std::count_if(units.begin(), units.end(), is_combat_unit));
        if (lab && combat >= 7 && combat < 16 && combat % 6 == 1 && credits >= 2200) want = "MGTK";
        if (credits < approximate_cost(want) + 250) want.clear();
        if (want.empty()) {
            for (const auto& action : actions) {
                if (action.kind != "produce" || action.category != "vehicle") continue;
                if (is_mcv(action.type) || is_harvester(action.type)) continue;
                want = action.type;
                break;
            }
        }
        for (const auto& action : actions)
            if (action.kind == "produce" && action.category == "vehicle" && action.type == want) {
                book.add(action, true);
                break;
            }
    }
}

void repair_buildings(OrderBook& book, const std::vector<Action>& actions,
                      const std::vector<Object>& buildings, int credits) {
    if (credits < 700) return;
    for (const auto& action : actions) {
        if (action.kind != "repair" || book.full()) continue;
        for (const auto& building : buildings) {
            if (building.id == action.unit && building.health < 65 &&
                (is_refinery(building.type) || is_factory(building.type) ||
                 is_construction_yard(building.type) || is_power(building.type))) {
                book.add(action);
                break;
            }
        }
        if (book.orders.size() >= 3) break;
    }
}

struct EnemyMemory {
    Point base{-1, -1};
    Point last{-1, -1};
    int last_tick = -100000;
    bool saw_base = false;
};

void update_enemy_memory(EnemyMemory& memory, const std::vector<Object>& enemies, int tick) {
    for (const auto& enemy : enemies) {
        if (enemy.category == "building") {
            if (!memory.saw_base || is_construction_yard(enemy.type)) {
                memory.base = {enemy.x, enemy.y};
                memory.saw_base = true;
            }
        } else {
            memory.last = {enemy.x, enemy.y};
            memory.last_tick = tick;
        }
    }
}

Point normalized_direction(const Point& delta) {
    const double length = std::hypot(delta.x, delta.y);
    if (length < 0.001) return {1, 0};
    return {static_cast<int>(std::lround(delta.x / length * 100.0)),
            static_cast<int>(std::lround(delta.y / length * 100.0))};
}

Point offset_from_direction(const Point& center, const Point& direction, double amount) {
    const double length = std::hypot(direction.x, direction.y);
    if (length < 0.001) return center;
    return {clamp_cell(static_cast<int>(std::lround(center.x + direction.x / length * amount))),
            clamp_cell(static_cast<int>(std::lround(center.y + direction.y / length * amount)))};
}

int target_score(const Object& unit, const Object& enemy, int base_x, int base_y) {
    double score = 25.0 - distance(unit.x, unit.y, enemy.x, enemy.y) * 0.45;
    if (is_engineer(enemy.type)) score += 75.0;
    else if (is_harvester(enemy.type)) score += 55.0;
    else if (is_refinery(enemy.type) || is_construction_yard(enemy.type)) score += 42.0;
    else if (is_factory(enemy.type) || is_radar(enemy.type)) score += 32.0;
    else if (enemy.category == "building") score += 20.0;
    else if (enemy.category == "vehicle") score += 30.0;
    else if (enemy.category == "infantry") score += 26.0;
    else if (enemy.category == "aircraft") score += 34.0;

    if (is_anti_armor(unit.type) && enemy.category == "vehicle") score += 22.0;
    if (is_anti_infantry(unit.type) && (enemy.category == "infantry" || enemy.category == "aircraft"))
        score += 20.0;
    if (unit.category == "infantry" && enemy.category == "vehicle") score -= 8.0;
    if (distance(base_x, base_y, enemy.x, enemy.y) < 24 * 24) score += 35.0;
    if (enemy.health <= 5) score += 18.0;
    return static_cast<int>(score * 10.0);
}

void command_combat(OrderBook& book, const Value& view, const std::vector<Action>& actions,
                    const std::vector<Object>& units, const std::vector<Object>& buildings,
                    const std::vector<Object>& enemies, const Point& base,
                    const Point& direction, EnemyMemory& memory,
                    std::unordered_map<std::string, int>& last_movement) {
    const int tick = static_cast<int>(view["tick"].integer(0));
    const int credits = static_cast<int>(view["economy"]["credits"].integer(0));
    (void)credits;
    std::vector<Object> combat;
    for (const auto& unit : units) if (is_combat_unit(unit)) combat.push_back(unit);

    int enemy_near_base = 0;
    for (const auto& enemy : enemies)
        if (distance2(base.x, base.y, enemy.x, enemy.y) < 30 * 30) ++enemy_near_base;

    const Point staging = offset_from_direction(base, direction, 13.0);
    Point objective = offset_from_direction(base, direction, 125.0);
    if (memory.saw_base) objective = memory.base;
    else if (memory.last_tick >= 0 && tick - memory.last_tick < 45 * 45)
        objective = memory.last;
    const Point scout_objective = offset_from_direction(base, direction, 72.0);

    bool attacking = enemy_near_base > 0;
    if (memory.saw_base && combat.size() >= 5) attacking = true;
    if (tick > 600 && combat.size() >= 3) attacking = true;
    if (!memory.saw_base && combat.size() >= 5) attacking = true;

    std::unordered_map<std::string, const Object*> target_by_id;
    for (const auto& enemy : enemies) target_by_id[enemy.id] = &enemy;

    std::vector<const Action*> chosen_attacks;
    for (const auto& action : actions) {
        if (action.kind != "attack" || action.target.empty()) continue;
        const auto target_it = target_by_id.find(action.target);
        if (target_it == target_by_id.end() || !target_it->second) continue;
        const auto unit_it = std::find_if(combat.begin(), combat.end(),
            [&](const Object& unit) { return unit.id == action.unit; });
        if (unit_it == combat.end()) continue;
        int best_score = std::numeric_limits<int>::min();
        const Action* best = nullptr;
        for (const auto& candidate : actions) {
            if (candidate.kind != "attack" || candidate.unit != action.unit) continue;
            const auto it = target_by_id.find(candidate.target);
            if (it == target_by_id.end() || !it->second) continue;
            const int score = target_score(*unit_it, *it->second, base.x, base.y);
            if (score > best_score) {
                best_score = score;
                best = &candidate;
            }
        }
        if (best && std::find(chosen_attacks.begin(), chosen_attacks.end(), best) == chosen_attacks.end())
            chosen_attacks.push_back(best);
    }

    std::unordered_set<std::string> attacked;
    for (const auto* action : chosen_attacks) {
        if (book.add(*action)) attacked.insert(action->unit);
    }

    const auto goal_in_sample = [&](int x, int y) {
        for (const auto& tile : view["terrain"].array())
            if (static_cast<int>(tile["x"].integer(-1)) == x &&
                static_cast<int>(tile["y"].integer(-1)) == y) return true;
        return false;
    };

    int scout_index = 0;
    for (const auto& unit : combat) {
        if (book.full()) break;
        if (attacked.count(unit.id)) continue;

        const auto value_it = std::find_if(view["units"].array().begin(), view["units"].array().end(),
            [&](const Value& value) { return value["id"].string() == unit.id; });
        const bool can_march = value_it != view["units"].array().end() &&
                               has_capability(*value_it, "attack_march");

        const bool wounded = unit.health <= 22;
        if (wounded && !enemies.empty()) {
            Point retreat = base;
            if (std::any_of(buildings.begin(), buildings.end(),
                            [](const Object& building) { return is_depot(building.type); })) {
                for (const auto& building : buildings)
                    if (is_depot(building.type)) retreat = {building.x, building.y};
            }
            auto& last = last_movement[unit.id];
            if (tick - last > 25 && can_march && goal_in_sample(retreat.x, retreat.y)) {
                if (book.request(tick, "attack_march", unit.id, retreat.x, retreat.y)) last = tick;
                continue;
            }
            if (wounded && !enemies.empty()) {
                const Action* best = nullptr;
                int best_distance = std::numeric_limits<int>::max();
                for (const auto& action : actions) {
                    if (action.unit != unit.id) continue;
                    if (action.kind != "attack_move" && action.kind != "move") continue;
                    const int d = distance2(action.x, action.y, retreat.x, retreat.y);
                    if (d < best_distance) {
                        best_distance = d;
                        best = &action;
                    }
                }
                if (best && book.add(*best)) last = tick;
                continue;
            }
        }

        Point goal = attacking ? objective : staging;
        bool scout = false;
        if (!memory.saw_base && combat.size() <= 3 && scout_index == 0) {
            goal = scout_objective;
            scout = true;
        }
        ++scout_index;

        const int goal_distance = distance2(unit.x, unit.y, goal.x, goal.y);
        if (goal_distance < 5 * 5 && !attacking) continue;

        auto& last = last_movement[unit.id];
        const int interval = scout ? 35 : 70;
        if (tick - last <= interval) continue;
        if (can_march && goal_in_sample(goal.x, goal.y)) {
            if (book.request(tick, "attack_march", unit.id, goal.x, goal.y)) last = tick;
        } else {
            const Action* best = nullptr;
            int best_distance = std::numeric_limits<int>::max();
            for (const auto& action : actions) {
                if (action.kind != "attack_move" || action.unit != unit.id) continue;
                const int d = distance2(action.x, action.y, goal.x, goal.y);
                if (d < best_distance) {
                    best_distance = d;
                    best = &action;
                }
            }
            if (best && book.add(*best)) last = tick;
        }
    }
}

void command_engineers(OrderBook& book, int tick, const std::vector<Action>& actions,
                       const std::vector<Object>& units, const std::vector<Object>& buildings,
                       const std::vector<Object>& enemies, const std::vector<Object>& neutrals,
                       const Point& base) {
    std::vector<Object> engineers;
    for (const auto& unit : units) if (is_engineer(unit.type)) engineers.push_back(unit);
    for (const auto& engineer : engineers) {
        if (book.full()) break;
        bool did = false;
        for (const auto& action : actions) {
            if (action.kind == "capture" && action.unit == engineer.id && !action.target.empty()) {
                const Object* target = nullptr;
                for (const auto& neutral : neutrals)
                    if (neutral.id == action.target) target = &neutral;
                for (const auto& enemy : enemies)
                    if (enemy.id == action.target) target = &enemy;
                if (!target) continue;
                const bool enemy_target = target->category == "building" &&
                    std::any_of(enemies.begin(), enemies.end(),
                        [&](const Object& enemy) { return enemy.id == target->id; });
                if (enemy_target) {
                    int guards = 0;
                    for (const auto& enemy : enemies)
                        if (enemy.category != "building" &&
                            distance2(enemy.x, enemy.y, target->x, target->y) < 8 * 8) ++guards;
                    if (target->health > 35 || guards > 0) continue;
                }
                did = book.add(action);
                break;
            }
        }
        if (did) continue;

        const Object* goal = nullptr;
        int best_distance = std::numeric_limits<int>::max();
        for (const auto& neutral : neutrals) {
            const int d = distance2(engineer.x, engineer.y, neutral.x, neutral.y);
            if (d < best_distance) {
                best_distance = d;
                goal = &neutral;
            }
        }
        if (goal && best_distance > 3 * 3) {
            book.request(tick, "march", engineer.id, goal->x, goal->y);
            continue;
        }

        for (const auto& action : actions) {
            if (action.kind != "engineer_repair" || action.unit != engineer.id) continue;
            for (const auto& building : buildings)
                if (building.id == action.target && building.health < 70) {
                    did = book.add(action);
                    break;
                }
            if (did) break;
        }
        if (did) continue;

        if (distance2(engineer.x, engineer.y, base.x, base.y) > 10 * 10)
            book.request(tick, "march", engineer.id, base.x, base.y);
    }
}

void command_harvesters(OrderBook& book, const std::vector<Action>& actions,
                        const std::vector<Object>& units, const std::vector<Object>& enemies,
                        const MapMemory& map, const Point& base) {
    for (const auto& unit : units) {
        if (!is_harvester(unit.type) || book.full()) continue;
        bool threatened = false;
        for (const auto& enemy : enemies)
            if (distance2(unit.x, unit.y, enemy.x, enemy.y) < 10 * 10 &&
                enemy.category != "building") threatened = true;
        if (!threatened) continue;
        const Point ore = map.nearest_resource(base.x, base.y);
        const Point safe = distance2(ore.x, ore.y, base.x, base.y) <
                                   distance2(unit.x, unit.y, base.x, base.y)
                               ? ore : base;
        const Action* best = nullptr;
        int best_distance = std::numeric_limits<int>::max();
        for (const auto& action : actions) {
            if (action.kind != "move" || action.unit != unit.id) continue;
            const int d = distance2(action.x, action.y, safe.x, safe.y);
            if (d < best_distance) {
                best_distance = d;
                best = &action;
            }
        }
        if (best) book.add(*best);
    }
}

void command_superweapons(OrderBook& book, const Value& view, const std::vector<Object>& units,
                          const std::vector<Object>& enemies, const Point& base,
                          EnemyMemory& memory, int& chrono_pending) {
    const int tick = static_cast<int>(view["tick"].integer(0));
    std::vector<Object> combat;
    for (const auto& unit : units) if (is_combat_unit(unit)) combat.push_back(unit);
    if (combat.empty()) return;

    Point army{base.x, base.y};
    for (const auto& unit : combat) {
        army.x += unit.x;
        army.y += unit.y;
    }
    army.x /= static_cast<int>(combat.size() + 1);
    army.y /= static_cast<int>(combat.size() + 1);

    Point enemy_target{-1, -1};
    if (memory.saw_base) enemy_target = memory.base;
    if (!enemies.empty()) {
        int best = std::numeric_limits<int>::max();
        for (const auto& enemy : enemies) {
            const int d = distance2(base.x, base.y, enemy.x, enemy.y);
            if (d < best && (enemy.category == "building" || enemy.category == "vehicle")) {
                best = d;
                enemy_target = {enemy.x, enemy.y};
            }
        }
    }

    for (const auto& weapon : view["superweapons"].array()) {
        const auto type = weapon["type"].string();
        const auto target_mode = weapon["target"].string();
        if (target_mode != "cell") continue;
        if (type == "ChronoSphereSpecial") {
            if (memory.saw_base && combat.size() >= 4 && chrono_pending == 0) {
                if (book.superweapon(tick, std::string(type), army.x, army.y)) chrono_pending = tick + 1;
            }
        } else if (type == "ChronoWarpSpecial") {
            if (chrono_pending > 0 && enemy_target.x >= 0) {
                if (book.superweapon(tick, std::string(type), enemy_target.x, enemy_target.y))
                    chrono_pending = 0;
            }
        } else if (type == "IronCurtainSpecial") {
            book.superweapon(tick, std::string(type), army.x, army.y);
        } else if (enemy_target.x >= 0 &&
                   distance2(army.x, army.y, enemy_target.x, enemy_target.y) > 18 * 18) {
            book.superweapon(tick, std::string(type), enemy_target.x, enemy_target.y);
        }
        if (!book.orders.empty() && !book.weapons.empty()) break;
    }
}

std::vector<std::string> decide(const Value& view) {
    static MapMemory map;
    static TerrainPlanner terrain_planner;
    static MovementGraph movement_graph;
    static EnemyMemory enemy_memory;
    static std::unordered_map<std::string, int> last_movement;
    static Point mcv_goal;
    static Point mcv_step_target;
    static int mcv_commit_tick = -100;
    static int mcv_last_position_index = -1;
    static int mcv_previous_index = -1;
    static std::unordered_map<int, int> mcv_visits;
    static std::unordered_set<int> mcv_seen;
    static int chrono_pending = 0;
    map.update(view);

    const int tick = static_cast<int>(view["tick"].integer(0));
    const int cap = static_cast<int>(view["maxOrdersPerStep"].integer(128));
    const int credits = static_cast<int>(view["economy"]["credits"].integer(0));
    const auto actions = read_actions(view);
    const auto units = read_objects(view, "units");
    const auto buildings = read_objects(view, "buildings");
    const auto enemies = read_objects(view, "enemies");
    const auto neutrals = read_objects(view, "neutralBuildings");

    update_enemy_memory(enemy_memory, enemies, tick);

    OrderBook book;
    book.cap = std::clamp(cap, 1, 128);

    Point base{static_cast<int>(view["rally"][0].integer(0)),
               static_cast<int>(view["rally"][1].integer(0))};
    Point direction{1, 0};
    for (const auto& building : buildings) {
        if (is_construction_yard(building.type)) {
            base = {building.x, building.y};
            break;
        }
    }
    bool deployed = std::any_of(buildings.begin(), buildings.end(),
        [](const Object& building) { return is_construction_yard(building.type); });
    if (!deployed) {
        for (const auto& unit : units) {
            if (is_mcv(unit.type)) {
                base = {unit.x, unit.y};
                break;
            }
        }
    }
    const int rally_x = static_cast<int>(view["rally"][0].integer(base.x));
    const int rally_y = static_cast<int>(view["rally"][1].integer(base.y));
    direction = normalized_direction({rally_x - base.x, rally_y - base.y});
    if (!deployed) {
        Point mcv_position{-1, -1};
        for (const auto& unit : units) {
            if (!is_mcv(unit.type) || book.full()) continue;
            mcv_position = {unit.x, unit.y};
            const int current_index = unit.y * kMapSize + unit.x;
            if (mcv_last_position_index >= 0 && mcv_last_position_index != current_index)
                mcv_previous_index = mcv_last_position_index;
            mcv_last_position_index = current_index;
            ++mcv_visits[current_index];
            for (int dy = -2; dy <= 2; ++dy)
                for (int dx = -2; dx <= 2; ++dx)
                    mcv_seen.insert((unit.y + dy) * kMapSize + unit.x + dx);
            bool deploy_offered = false;
            for (const auto& action : actions)
                if (action.kind == "deploy" && action.unit == unit.id) {
                    book.add(action);
                    deploy_offered = true;
                    break;
                }
            if (deploy_offered) {
                const bool icy_area = distance2(unit.x, unit.y, rally_x, rally_y) > 45 * 45;
                bool good_site = !icy_area || tick >= 18 ||
                                 base_site_quality(map, unit.x, unit.y) >= 4;
                if (!good_site) {
                    for (int dy = -8; dy <= 8 && !good_site; ++dy)
                        for (int dx = -8; dx <= 8; ++dx) {
                            if (dx * dx + dy * dy > 25) continue;
                            if (base_site_quality(map, unit.x + dx, unit.y + dy) >= 6) {
                                good_site = true;
                                break;
                            }
                        }
                }
                if (good_site) continue;
                book.orders.clear();
                book.units.erase(unit.id);
            }

            const int start_index = unit.y * kMapSize + unit.x;
            for (const auto& action : actions) {
                if (action.kind != "move" || action.unit != unit.id ||
                    action.x < 0 || action.y < 0 || !map.known(action.x, action.y))
                    continue;
                const int kind = map.kind(action.x, action.y);
                if (!MapMemory::is_buildable_kind(kind) && kind != 7) continue;
                movement_graph.add(start_index, action.y * kMapSize + action.x);
            }

            const bool at_step_target = mcv_commit_tick >= 0 &&
                unit.x == mcv_step_target.x && unit.y == mcv_step_target.y;
            if (mcv_commit_tick >= 0 && !at_step_target && tick - mcv_commit_tick < 12)
                continue;
            if (at_step_target || tick - mcv_commit_tick >= 12) mcv_commit_tick = -100;

            const auto distances = movement_graph.distances(start_index);
            Point best_goal{unit.x, unit.y};
            bool has_goal = false;
            int best_score = std::numeric_limits<int>::max();
            for (const auto& [index, depth] : distances) {
                const int px = index % kMapSize;
                const int py = index / kMapSize;
                if (!map.known(px, py) || !MapMemory::is_buildable_kind(map.kind(px, py)))
                    continue;
                const int quality = base_site_quality(map, px, py);
                if (quality < 4) continue;
                const int score = distance2(unit.x, unit.y, px, py) - quality * 120 -
                                  map.clearance(px, py, 3) * 8 - depth;
                if (score < best_score) {
                    best_score = score;
                    best_goal = {px, py};
                    has_goal = true;
                }
            }

            Point known_site{unit.x, unit.y};
            bool has_known_site = false;
            if (!has_goal) {
                int known_score = std::numeric_limits<int>::max();
                for (int dy = -48; dy <= 48; ++dy) {
                    for (int dx = -48; dx <= 48; ++dx) {
                        const int px = unit.x + dx;
                        const int py = unit.y + dy;
                        if (!map.known(px, py) ||
                            !MapMemory::is_buildable_kind(map.kind(px, py))) continue;
                        const int quality = base_site_quality(map, px, py);
                        if (quality < 2) continue;
                        const int score = dx * dx + dy * dy - quality * 120 -
                                          map.clearance(px, py, 3) * 8;
                        if (score < known_score) {
                            known_score = score;
                            known_site = {px, py};
                            has_known_site = true;
                        }
                    }
                }
            }

            if (!has_goal && !has_known_site) {
                int explore_score = std::numeric_limits<int>::min();
                for (const auto& [index, depth] : distances) {
                    const int px = index % kMapSize;
                    const int py = index / kMapSize;
                    if (!map.known(px, py)) continue;
                    const int kind = map.kind(px, py);
                    if (!MapMemory::is_buildable_kind(kind) && kind != 7) continue;
                    if (mcv_seen.count(index)) continue;
                    int unknown = 0;
                    for (int ny = py - 1; ny <= py + 1; ++ny)
                        for (int nx = px - 1; nx <= px + 1; ++nx)
                            if (!map.known(nx, ny)) ++unknown;
                    if (unknown == 0) continue;
                    int score = unknown * 100 + map.clearance(px, py, 2) * 8 +
                                map.clearance(px, py, 3) * 3 - depth * 20;
                    if (score > explore_score) {
                        explore_score = score;
                        best_goal = {px, py};
                        has_goal = true;
                    }
                }
            }

            if (!has_goal && !has_known_site) {
                int detour_score = std::numeric_limits<int>::max();
                for (const auto& [index, depth] : distances) {
                    if (mcv_visits[index] > 0) continue;
                    const int px = index % kMapSize;
                    const int py = index / kMapSize;
                    if (!map.known(px, py)) continue;
                    const int kind = map.kind(px, py);
                    if (!MapMemory::is_buildable_kind(kind) && kind != 7) continue;
                    int score = depth * 30 + distance2(px, py, known_site.x, known_site.y) / 20;
                    if (score < detour_score) {
                        detour_score = score;
                        best_goal = {px, py};
                        has_goal = true;
                    }
                }
            }

            if (!has_goal) {
                int fallback_score = std::numeric_limits<int>::max();
                const Point fallback_goal = has_known_site ? known_site :
                    (distance2(unit.x, unit.y, rally_x, rally_y) < 10 * 10
                        ? offset_from_direction(Point{unit.x, unit.y}, direction, 24)
                        : Point{rally_x, rally_y});
                if (has_known_site) terrain_planner.build(map, known_site);
                for (const auto& action : actions) {
                    if (action.kind != "move" || action.unit != unit.id ||
                        action.x < 0 || action.y < 0 || !map.known(action.x, action.y))
                        continue;
                    const int kind = map.kind(action.x, action.y);
                    if (!MapMemory::is_buildable_kind(kind) && kind != 7) continue;
                    const int path_distance = has_known_site
                        ? terrain_planner.distance(action.x, action.y) : -1;
                    int score = path_distance >= 0
                        ? path_distance * 1000
                        : distance2(action.x, action.y, fallback_goal.x, fallback_goal.y) * 10;
                    score += distance2(action.x, action.y, unit.x, unit.y) +
                             mcv_visits[action.y * kMapSize + action.x] * 5;
                    if (action.y * kMapSize + action.x == mcv_previous_index) score += 500;
                    if (score < fallback_score) {
                        fallback_score = score;
                        best_goal = {action.x, action.y};
                        has_goal = true;
                    }
                }
            }

            if (!has_goal) {
                best_goal = distance2(unit.x, unit.y, rally_x, rally_y) < 10 * 10
                    ? offset_from_direction(Point{unit.x, unit.y}, direction, 24)
                    : Point{rally_x, rally_y};
            }
            mcv_goal = best_goal;
            const int next_index = movement_graph.next_step(
                start_index, mcv_goal.y * kMapSize + mcv_goal.x);
            if (next_index < 0) continue;
            for (const auto& action : actions) {
                if (action.kind != "move" || action.unit != unit.id ||
                    action.y * kMapSize + action.x != next_index)
                    continue;
                book.add(action);
                mcv_step_target = {action.x, action.y};
                mcv_commit_tick = tick;
                break;
            }
        }
        if (mcv_position.x >= 0) {
            for (const auto& unit : units) {
                if (book.full()) break;
                if (is_mcv(unit.type) || unit.health <= 0) continue;
                if (distance2(unit.x, unit.y, mcv_position.x, mcv_position.y) > 10 * 10) continue;
                auto& last = last_movement[unit.id];
                if (tick - last <= 25) continue;
                const Action* best = nullptr;
                int best_score = std::numeric_limits<int>::min();
                for (const auto& action : actions) {
                    if (action.unit != unit.id) continue;
                    if (action.kind != "move" && action.kind != "attack_move") continue;
                    int score = distance2(action.x, action.y, mcv_position.x, mcv_position.y) * 100 -
                                distance2(action.x, action.y, rally_x, rally_y);
                    if (score > best_score) {
                        best_score = score;
                        best = &action;
                    }
                }
                if (best && book.add(*best)) last = tick;
            }
        }
    }

    if (deployed) {
        place_buildings(book, actions, buildings, base, direction, map);

        if (!production_lane_active(view, "building", 1)) {
            const std::string want = choose_building(view, buildings);
            if (!want.empty()) {
                for (const auto& action : actions)
                    if (action.kind == "produce" && action.category == "building" && action.type == want) {
                        book.add(action, true);
                        break;
                    }
            }
        }

        produce_units(book, view, actions, units, buildings, enemies);
        repair_buildings(book, actions, buildings, credits);
        command_engineers(book, tick, actions, units, buildings, enemies, neutrals, base);
        command_harvesters(book, actions, units, enemies, map, base);
        command_superweapons(book, view, units, enemies, base, enemy_memory, chrono_pending);
        command_combat(book, view, actions, units, buildings, enemies, base, direction,
                       enemy_memory, last_movement);
    }

    return book.orders;
}

}  // namespace

int main() {
    ra_arena::Options options;
    options.name = "panther-ai";
    options.version = "1.0.0";
    options.binary_map_knowledge = true;
    return ra_arena::run(decide, options);
}
