// ra_arena_bot.hpp —— RA Arena JSON Lines v2 单头文件 bot SDK（C++20，仅标准库）
//
// 用法：
//   #include "ra_arena_bot.hpp"
//   int main() {
//       ra_arena::MatchCache cache;
//       return ra_arena::run([](const ra_arena::Value& view) {
//           std::vector<std::string> orders;
//           for (const auto& a : view["actions"].array()) {
//               if (a["kind"].string() == "deploy")
//                   orders.push_back(std::string(a["id"].string()));
//           }
//           return orders;              // 空向量 = wait
//       }, ra_arena::Options::all(cache));
//   }
//
// 观测、握手、指令和限制见 arena.toml。run 处理收发及协议错误。
// 回调中只返回本步候选或请求。空向量表示等待。
//
// run 返回值（建议作为进程退出码）：
//   0 = 正常：等待 BOOT 前或决策循环中遇到 stdin EOF
//   2 = 失败：已回 {"type":"error","category":"protocol_error"|"runtime_error"}

#ifndef RA_ARENA_BOT_HPP
#define RA_ARENA_BOT_HPP

#include <algorithm>
#include <bit>
#include <charconv>
#include <cctype>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <iostream>
#include <optional>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <map>
#include <vector>

#ifdef _WIN32
#  include <fcntl.h>
#  include <io.h>
#endif

namespace ra_arena {

// BEGIN generated parameterized requests
// Generated from protocol/actions.toml. Do not edit.
// Generated from protocol/messages.toml by tools/protocol-codegen/generate.py. Do not edit.
inline constexpr std::size_t kMaxObservationBytes = 1048576;
inline constexpr std::size_t kMaxReplyBytes = 16384;
inline constexpr int kMaxOrders = 128;
inline constexpr int kMaxJsonDepth = 64;
inline constexpr int kProtocolVersion = 2;
inline constexpr std::string_view kBoot = "BOOT";
inline constexpr std::string_view kStockTypes[] = {"ADOG", "CARRIER", "DEST", "DOG", "E1", "E2", "GGI", "HTNK", "INIT", "LTNK", "MTNK", "ORCA"};
inline constexpr std::size_t kMaxPublicTypes = 1024;
inline constexpr std::string_view kMatchCapability = "match-info-v1";
inline constexpr std::string_view kChunkCapability = "match-info-chunks-v1";
inline constexpr std::size_t kObservationPartBytes = 2048;
inline constexpr std::string_view kObservationPrefix = "OBS1 ";
inline constexpr std::string_view kPartPrefix = "PART1 ";
inline constexpr std::string_view kBinaryNames[] = {"grid-v1", "view-v1", "view-v2", "view-v3", "view-v4", "view-v5", "view-v6", "view-v7"};
inline constexpr std::string_view kBinaryPrefixes[] = {"GRID1 ", "VIEW1 ", "VIEW2 ", "VIEW3 ", "VIEW4 ", "VIEW5 ", "VIEW6 ", "VIEW7 "};
inline constexpr int binary_format(const auto& options) {
    if (options.binary_identity) return 7;
    if (options.binary_unit_state) return 6;
    if (options.binary_visuals) return 5;
    if (options.binary_superweapon_timers) return 4;
    if (options.binary_map_knowledge) return 3;
    if (options.binary_veterancy) return 2;
    if (options.binary_view) return 1;
    if (options.binary_grid) return 0;
    return -1;
}

// Generated from protocol/types.toml by tools/protocol-codegen/generate.py. Do not edit.
namespace model {
struct BotUnit {
    std::string id{};
    std::int32_t x{};
    std::int32_t y{};
    std::optional<std::string> category{};
    std::optional<std::string> type_{};
    std::optional<std::int32_t> health{};
    std::optional<std::string> mode{};
    std::optional<std::vector<std::string>> capabilities{};
    std::optional<std::int32_t> cargo{};
    std::optional<std::int32_t> occupants{};
    std::optional<std::int32_t> capacity{};
    std::optional<std::string> owner{};
    std::optional<std::int32_t> veterancy{};
    std::optional<std::int32_t> passenger_size_used{};
    std::optional<std::string> mission{};
    std::optional<bool> moving{};
    std::optional<std::int32_t> destination_x{};
    std::optional<std::int32_t> destination_y{};
    std::optional<std::int32_t> ammo{};
    std::optional<std::int32_t> max_ammo{};
    std::optional<bool> reloading{};
    std::optional<std::vector<std::string>> passengers{};
    std::optional<bool> weapon_ready{};
    std::optional<std::string> target{};
    std::optional<std::int32_t> target_x{};
    std::optional<std::int32_t> target_y{};
    std::optional<bool> target_in_range{};
    std::optional<bool> can_fire_at_target{};
    std::optional<bool> online{};
    std::optional<bool> under_construction{};
    std::optional<bool> deployed{};
    std::optional<bool> cloaked{};
    std::optional<bool> parasite{};
    std::optional<std::int32_t> facing{};
    std::optional<std::int32_t> turret_facing{};
    std::optional<std::int32_t> experience{};
    std::optional<std::int32_t> experience_bits{};
};

struct Economy {
    std::int32_t credits{};
    std::int32_t power_output{};
    std::int32_t power_drain{};
};

struct TerrainCell {
    std::int32_t x{};
    std::int32_t y{};
    std::int32_t kind{};
    std::optional<bool> gems{};
    std::optional<std::string> object_{};
    std::optional<std::string> overlay{};
    std::optional<std::int32_t> height{};
    std::optional<std::int32_t> bridge_deck{};
    std::optional<bool> obstructed{};
    std::optional<std::int32_t> passable{};
    std::optional<std::vector<std::int32_t>> zones{};
    std::optional<std::int32_t> ore{};
    std::optional<std::int32_t> site_flags{};
    std::optional<std::int32_t> deck_zone{};
};

struct BotAction {
    std::string id{};
    std::string kind{};
    std::optional<std::string> unit{};
    std::optional<std::int32_t> x{};
    std::optional<std::int32_t> y{};
    std::optional<std::string> type_{};
    std::optional<std::string> category{};
    std::optional<std::string> target{};
};

struct Production {
    std::string category{};
    std::string type_{};
    std::int32_t progress{};
    std::string state{};
    std::int32_t queued{};
};

struct BotSuperWeapon {
    std::string type_{};
    std::string target{};
};

struct BotPlayer {
    std::string name{};
    std::optional<std::string> country{};
    bool human{};
    bool defeated{};
    bool own{};
};

struct ExploredRow {
    std::int32_t y{};
    std::int32_t x{};
    std::string cells{};
};

struct BotSuperWeaponTimer {
    std::string type_{};
    std::string state{};
    std::int32_t frames_remaining{};
};

struct MapInfo {
    std::string name{};
    std::int32_t width{};
    std::int32_t height{};
    std::string coordinates{};
    std::string theater{};
};

struct GameModeInfo {
    std::string domain{};
    std::string id{};
    std::string mode_class{};
    std::optional<std::int32_t> original_row{};
};

struct GameOptions {
    std::int32_t starting_credits{};
    std::int32_t unit_count{};
    bool bases{};
    std::int32_t tech_level{};
    bool short_game{};
    bool super_weapons{};
    bool mcv_redeploy{};
    bool ally_change_allowed{};
    bool build_off_ally{};
    bool shroud{};
    bool fog_of_war{};
};

struct PublicTypeRule {
    std::string code{};
    std::string access{};
    std::optional<std::int32_t> price{};
    std::optional<std::int32_t> build_frames{};
    std::optional<std::vector<std::string>> prerequisites{};
    std::optional<std::vector<std::string>> factories{};
    std::optional<std::int32_t> power{};
    std::optional<std::int32_t> tech_level{};
    std::optional<bool> starting_unit{};
    std::optional<std::int32_t> build_limit{};
    std::optional<std::vector<std::string>> capabilities{};
    std::optional<std::int32_t> speed{};
    std::optional<std::int32_t> sight{};
    std::optional<std::int32_t> primary_damage{};
    std::optional<std::int32_t> primary_range{};
    std::optional<std::int32_t> primary_rof{};
    std::optional<std::int32_t> secondary_damage{};
    std::optional<std::int32_t> secondary_range{};
    std::optional<std::int32_t> secondary_rof{};
    std::optional<std::int32_t> speed_type{};
    std::optional<std::int32_t> movement_zone{};
    std::optional<std::int32_t> adjacent{};
    std::optional<bool> base_provider{};
    std::optional<std::vector<std::int32_t>> foundation{};
    std::optional<std::vector<std::int32_t>> land_costs{};
};

struct Objective {
    std::string id{};
    std::string kind{};
    std::int32_t stage{};
    std::string status{};
    std::string source{};
    std::optional<std::string> public_target{};
    std::optional<std::int32_t> deadline_frame{};
};

struct MatchInfo {
    std::int32_t revision{};
    std::int32_t effective_frame{};
    MapInfo map{};
    GameModeInfo mode{};
    std::int32_t competitor_seats{};
    std::string role{};
    GameOptions initial_options{};
    GameOptions current_options{};
    std::string rules_state{};
    std::vector<PublicTypeRule> type_rules{};
    std::string objective_state{};
    std::vector<Objective> objectives{};
    std::optional<std::vector<std::string>> stock_prerequisites_met{};
    std::optional<std::int32_t> base_revision{};
};

struct PublicTimer {
    std::string player{};
    std::string type_{};
    std::int32_t display_seconds_remaining{};
};

struct VisibleProjectile {
    std::int32_t x{};
    std::int32_t y{};
    std::int32_t z{};
};

struct OrderResult {
    std::int32_t tick{};
    std::int32_t index{};
    std::string status{};
    std::optional<std::string> reason{};
    std::optional<std::string> event{};
    std::optional<std::string> event_reason{};
};

struct PlacementIndex {
    std::string type_{};
    std::string category{};
    std::vector<std::int32_t> keys{};
};

struct IdentityEvent {
    std::string kind{};
    std::int32_t frame{};
    std::optional<std::string> from_id{};
    std::optional<std::string> to_id{};
    std::optional<std::string> cause{};
};

struct ProductionJob {
    std::string job_id{};
    std::string category{};
    std::string type_{};
    std::int32_t start_frame{};
    std::string state{};
    std::vector<std::string> products{};
    std::optional<std::int32_t> tick{};
    std::optional<std::int32_t> index{};
};

struct BotView {
    std::int32_t tick{};
    std::int32_t frame{};
    std::vector<std::int32_t> rally{};
    std::vector<BotUnit> units{};
    std::optional<Economy> economy{};
    std::vector<BotUnit> buildings{};
    std::vector<TerrainCell> terrain{};
    std::vector<BotUnit> enemies{};
    std::vector<BotAction> actions{};
    std::vector<Production> production{};
    std::vector<BotUnit> neutral_buildings{};
    std::int32_t max_orders_per_step{1};
    std::optional<std::vector<BotSuperWeapon>> superweapons{};
    std::optional<std::vector<BotPlayer>> players{};
    std::optional<std::vector<BotUnit>> allies{};
    std::optional<std::vector<ExploredRow>> explored_terrain{};
    std::optional<std::vector<BotSuperWeaponTimer>> superweapon_timers{};
    std::optional<MatchInfo> match_info{};
    std::optional<std::vector<PublicTimer>> enemy_superweapon_timers{};
    std::optional<std::vector<VisibleProjectile>> enemy_projectiles{};
    std::optional<std::vector<OrderResult>> order_results{};
    std::optional<std::vector<PlacementIndex>> placeable{};
    std::optional<std::int32_t> terrain_status{};
    std::optional<std::vector<std::int32_t>> obstacles{};
    std::optional<std::vector<IdentityEvent>> identity_events{};
    std::optional<std::vector<ProductionJob>> production_jobs{};
};

}  // namespace model

namespace request {
inline std::string stop(int tick, std::string_view actor) {
    return "r:" + std::to_string(tick) + ":stop:" + std::string(actor);
}
inline std::string scatter(int tick, std::string_view actor) {
    return "r:" + std::to_string(tick) + ":scatter:" + std::string(actor);
}
inline std::string guard(int tick, std::string_view actor) {
    return "r:" + std::to_string(tick) + ":guard:" + std::string(actor);
}
inline std::string guard_cell(int tick, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":guard_cell:" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string guard_target(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":guard_target:" + std::string(actor) + ":" + std::string(target);
}
inline std::string move(int tick, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":move:" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string attack_move(int tick, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":attack_move:" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string march(int tick, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":march:" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string attack_march(int tick, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":attack_march:" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string march_path(int tick, std::string_view actor, const std::vector<std::pair<int, int>>& points) {
    std::string out = "r:" + std::to_string(tick) + ":march_path:" + std::string(actor);
    for (auto [x, y] : points) out += ":" + std::to_string(x) + ":" + std::to_string(y);
    return out;
}
inline std::string attack_march_path(int tick, std::string_view actor, const std::vector<std::pair<int, int>>& points) {
    std::string out = "r:" + std::to_string(tick) + ":attack_march_path:" + std::string(actor);
    for (auto [x, y] : points) out += ":" + std::to_string(x) + ":" + std::to_string(y);
    return out;
}
inline std::string board(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":board:" + std::string(actor) + ":" + std::string(target);
}
inline std::string move_target(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":move_target:" + std::string(actor) + ":" + std::string(target);
}
inline std::string attack_move_target(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":attack_move_target:" + std::string(actor) + ":" + std::string(target);
}
inline std::string fire_ground(int tick, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":fire_ground:" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string turret_fire(int tick, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":turret_fire:" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string set_rally(int tick, std::string_view actor, int x, int y) {
    return "r:" + std::to_string(tick) + ":set_rally:" + std::string(actor) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
inline std::string primary_factory(int tick, std::string_view actor) {
    return "r:" + std::to_string(tick) + ":primary_factory:" + std::string(actor);
}
inline std::string enter(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":enter:" + std::string(actor) + ":" + std::string(target);
}
inline std::string garrison(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":garrison:" + std::string(actor) + ":" + std::string(target);
}
inline std::string plant_c4(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":plant_c4:" + std::string(actor) + ":" + std::string(target);
}
inline std::string recycle(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":recycle:" + std::string(actor) + ":" + std::string(target);
}
inline std::string power_toggle(int tick, std::string_view actor) {
    return "r:" + std::to_string(tick) + ":power_toggle:" + std::string(actor);
}
inline std::string set_archive(int tick, std::string_view actor, std::string_view target) {
    return "r:" + std::to_string(tick) + ":set_archive:" + std::string(actor) + ":" + std::string(target);
}
inline std::string superweapon(int tick, std::string_view type) {
    return "r:" + std::to_string(tick) + ":superweapon:" + std::string(type);
}
inline std::string superweapon(int tick, std::string_view type, int x, int y) {
    return "r:" + std::to_string(tick) + ":superweapon:" + std::string(type) + ":" + std::to_string(x) + ":" + std::to_string(y);
}
}  // namespace request
// END generated parameterized requests

namespace detail { class parser; struct grid_decoder; class view_decoder; }

// ---------------------------------------------------------------------------
// Value：一棵最小的 JSON 值树。所有访问器都带兜底值，缺失/类型不符不抛异常。
// string() 返回的 string_view 指向 Value 内部存储，仅在 view 存活期有效
// （决策回调作用域内安全；跨步保存请复制成 std::string——己方别名可作记忆，指令仍需本步授权）。
// ---------------------------------------------------------------------------
class Value {
public:
    enum class Kind { Null, Bool, Int, Real, String, Array, Object };

    Value() = default;  // 空值（Null）

    // 对象成员查找；非对象或缺失键返回共享空值（Null）。
    const Value& operator[](std::string_view key) const {
        if (kind_ == Kind::Object) {
            for (const auto& kv : obj_)
                if (kv.first == key) return kv.second;
        }
        return empty();
    }
    // 数组下标；非数组或越界返回共享空值。
    const Value& operator[](std::size_t index) const {
        if (kind_ == Kind::Array && index < arr_.size()) return arr_[index];
        return empty();
    }

    std::string_view string(std::string_view fallback = {}) const {
        return kind_ == Kind::String ? std::string_view(str_) : fallback;
    }
    std::int64_t integer(std::int64_t fallback = 0) const {
        if (kind_ == Kind::Int)  return int_;
        if (kind_ == Kind::Real) return static_cast<std::int64_t>(real_);
        return fallback;
    }
    bool boolean(bool fallback = false) const {
        return kind_ == Kind::Bool ? bool_ : fallback;
    }
    double number(double fallback = 0.0) const {
        if (kind_ == Kind::Int)  return static_cast<double>(int_);
        if (kind_ == Kind::Real) return real_;
        return fallback;
    }
    const std::vector<Value>& array() const {
        return kind_ == Kind::Array ? arr_ : empty_array();
    }

    // 数组元素数 / 对象成员数；其他类型为 0。
    std::size_t size() const {
        if (kind_ == Kind::Array)  return arr_.size();
        if (kind_ == Kind::Object) return obj_.size();
        return 0;
    }

    bool is_null()    const { return kind_ == Kind::Null; }
    bool is_boolean() const { return kind_ == Kind::Bool; }
    bool is_number()  const { return kind_ == Kind::Int || kind_ == Kind::Real; }
    bool is_string()  const { return kind_ == Kind::String; }
    bool is_array()   const { return kind_ == Kind::Array; }
    bool is_object()  const { return kind_ == Kind::Object; }
    Kind kind()       const { return kind_; }

private:
    friend class detail::parser;
    friend struct detail::grid_decoder;
    friend class detail::view_decoder;

    static const Value& empty() {
        static const Value v;
        return v;
    }
    static const std::vector<Value>& empty_array() {
        static const std::vector<Value> a;
        return a;
    }

    Kind kind_ = Kind::Null;
    bool bool_ = false;
    std::int64_t int_ = 0;
    double real_ = 0.0;
    std::string str_;
    std::vector<Value> arr_;
    std::vector<std::pair<std::string, Value>> obj_;  // 保留字段顺序；键可为 UTF-8
};

// A placement id is valid only for the view that returned it.
struct Placement { int x, y; std::string id; };
struct PlacementPage {
    std::vector<Placement> cells;
    int next = 0;
    bool indexed = false;  // false for legacy, budget-limited actions
};

// Radius is in leptons (256 per cell). Continue with next until zero.
inline PlacementPage find_placeable(const Value& view, std::string_view type,
                                    int x, int y, int radius, int after = 0, int limit = 64) {
    PlacementPage page;
    if (type.empty() || x < 0 || x > 511 || y < 0 || y > 511 ||
        radius < 0 || after < 0 || limit <= 0) return page;
    bool ready = false;
    for (const auto& q : view["production"].array())
        if (q["type"].string() == type && q["state"].string() == "ready") ready = true;
    const auto append = [&](int key, std::string_view id) {
        if (key < after || key >= 512 * 512) return true;
        const int px = key % 512, py = key / 512;
        const std::int64_t dx = px - x, dy = py - y;
        if ((dx * dx + dy * dy) * 65536 > std::int64_t(radius) * radius) return true;
        if (page.cells.size() >= static_cast<std::size_t>(limit)) {
            page.next = key;
            return false;
        }
        page.cells.push_back({px, py, id.empty() && ready
            ? "r:" + std::to_string(view["tick"].integer()) + ":place:" + std::string(type)
                + ":" + std::to_string(px) + ":" + std::to_string(py)
            : std::string(id)});
        return true;
    };
    std::map<int, std::string_view> legacy;
    for (const auto& a : view["actions"].array()) {
        if (a["kind"].string() != "place" || a["type"].string() != type) continue;
        auto px = a["x"].integer(-1), py = a["y"].integer(-1);
        if (px >= 0 && px < 512 && py >= 0 && py < 512 && !a["id"].string().empty())
            legacy.emplace(int(py * 512 + px), a["id"].string());
    }
    auto it = legacy.lower_bound(after);
    for (const auto& row : view["placeable"].array()) {
        if (row["type"].string() != type) continue;
        page.indexed = true;
        const auto& keys = row["keys"].array();
        auto extra = std::lower_bound(keys.begin(), keys.end(), after,
            [](const Value& v, int k) { return v.integer() < k; });
        for (; extra != keys.end(); ++extra) {
            const int key = int(extra->integer());
            while (it != legacy.end() && it->first < key) {
                if (!append(it->first, it->second)) return page;
                ++it;
            }
            if ((it == legacy.end() || it->first != key) && !append(key, {})) return page;
        }
        break;
    }
    for (; it != legacy.end(); ++it) if (!append(it->first, it->second)) break;
    return page;
}

// The transmitted terrain samples. A hole or a coordinate outside this step's
// rectangle returns -1. The bot owns any longer-lived map memory.
// One tracker per actor. Pass the receipt for the requested cell on each
// sample. A warning is local evidence only, never a pathfinding verdict.
struct MoveProgress {
    std::string actor;
    int x = -1, y = -1, goal_x = -1, goal_y = -1, repeats = 0;
    std::int64_t tick = -1;
    bool stalled(const Value& unit, int gx, int gy, const Value& receipt, int threshold = 3) {
        const auto id = unit["id"].string();
        const auto t = receipt["tick"].integer(-1);
        const auto px = unit["x"].integer(-1), py = unit["y"].integer(-1);
        if (id.empty() || px < 0 || py < 0 || t < 0 || (px == gx && py == gy) ||
            receipt["status"].string() != "admitted" || receipt["event"].string() == "OrderRefused" ||
            unit["moving"].boolean(true) || unit["mission"].string() != "Move" ||
            unit["destinationX"].integer(-1) != gx || unit["destinationY"].integer(-1) != gy) {
            *this = {};
            return false;
        }
        if (actor != id || goal_x != gx || goal_y != gy || px != x || py != y || t - 1 != tick)
            repeats = 0;
        actor = id; x = int(px); y = int(py); goal_x = gx; goal_y = gy; tick = t;
        if (repeats < 1000000) ++repeats;
        return repeats >= std::max(2, threshold);
    }
};

enum class LandSite { Unknown, Terrain, Resource, Object, OwnUnit, Occupied, OutOfRange, NoKnownBlock };

struct GroundSample {
    std::optional<int> height, bridge_deck, passable, ore, site_flags, deck_zone;
    std::optional<bool> obstructed;
    std::vector<int> zones;
    std::optional<int> slope() const {
        if (!site_flags) return {};
        return *site_flags & 255;
    }
    std::optional<bool> flag(int bit) const {
        if (!site_flags || bit < 8 || bit > 25) return {};
        return (*site_flags & (1 << bit)) != 0;
    }
    std::optional<bool> land_buildable() const { return flag(8); }
    std::optional<bool> water_set() const { return flag(9); }
    std::optional<bool> object_blocks_build() const { return flag(10); }
    std::optional<bool> occupied() const { return flag(18); }
    std::optional<bool> base_provider() const { return flag(19); }
    std::optional<bool> wall_owned() const { return flag(13); }
    std::optional<bool> wall_damaged() const { return flag(14); }
    std::optional<bool> object_blocks_move() const { return flag(23); }
    std::optional<bool> overlay_blocks_move() const { return flag(24); }
    // Ordinary land foundations only. Supply range only when established
    // from the complete footprint and known providers for this building.
    LandSite land_site(const Value& view, int x, int y, std::optional<bool> in_range = {}) const {
        if (!site_flags) return LandSite::Unknown;
        if (!*land_buildable() || *slope() != 0 || *flag(16)) return LandSite::Terrain;
        if (*object_blocks_build() || *flag(17)) return LandSite::Object;
        if (*flag(11)) return ore.value_or(0) > 0 ? LandSite::Resource : LandSite::Object;
        if (*occupied()) {
            for (const auto& u : view["units"].array())
                if (u["x"].integer(-1) == x && u["y"].integer(-1) == y && u["category"].string() != "aircraft")
                    return LandSite::OwnUnit;
            return LandSite::Occupied;
        }
        if (!in_range) return LandSite::Unknown;
        return *in_range ? LandSite::NoKnownBlock : LandSite::OutOfRange;
    }
    std::optional<bool> build_blocked() const {
        if (!site_flags) return {};
        return (*site_flags & 0x30cff) != 0 || (*site_flags & 256) == 0;
    }
};

inline GroundSample ground_sample(const Value& t) {
    GroundSample s;
    auto read = [&](const char* key, std::optional<int>& field) {
        if (t[key].is_number()) field = static_cast<int>(t[key].integer());
    };
    read("height", s.height); read("bridgeDeck", s.bridge_deck);
    read("passable", s.passable); read("ore", s.ore);
    read("siteFlags", s.site_flags); read("deckZone", s.deck_zone);
    if (t["obstructed"].is_boolean()) s.obstructed = t["obstructed"].boolean();
    for (const auto& n : t["zones"].array()) s.zones.push_back(static_cast<int>(n.integer()));
    return s;
}

class TerrainGrid {
public:
    const GroundSample* ground_at(int x, int y) const {
        const auto pos = slot(x, y);
        if (pos < 0) return nullptr;
        const auto it = ground_.find(static_cast<std::size_t>(pos));
        return it == ground_.end() ? nullptr : &it->second;
    }
    int kind_at(int x, int y) const {
        const auto at = slot(x, y);
        return at < 0 ? -1 : kinds_[at];
    }
    bool present(int x, int y) const { return kind_at(x, y) >= 0; }
    // -1: no sample or no gems field; 0/1: reported resource flavor.
    int gems_at(int x, int y) const {
        const auto at = slot(x, y);
        return at < 0 || gems_.empty() || !gems_[at] ? -1 : gems_[at] - 1;
    }
    std::string_view object_at(int x, int y) const { return token(object_, slot(x, y)); }
    std::string_view overlay_at(int x, int y) const { return token(overlay_, slot(x, y)); }
    // Sampled cells of this step as y * 512 + x, in transmission order.
    const std::vector<std::uint32_t>& samples() const { return samples_; }
    int left() const { return left_; }
    int top() const { return top_; }
    int width() const { return width_; }
    int height() const { return height_; }

private:
    friend struct detail::grid_decoder;
    int left_{}, top_{}, width_{}, height_{};
    std::map<std::size_t, GroundSample> ground_;
    std::vector<std::uint8_t> kinds_;
    std::vector<std::uint8_t> gems_;
    std::vector<std::uint16_t> object_, overlay_;
    std::vector<std::string> tokens_;
    std::vector<std::uint32_t> samples_;

    std::ptrdiff_t slot(int x, int y) const {
        if (x < left_ || y < top_ || x >= left_ + width_ || y >= top_ + height_) return -1;
        const auto at = static_cast<std::ptrdiff_t>(y - top_) * width_ + (x - left_);
        return kinds_[at] == 255 ? -1 : at;
    }
    std::string_view token(const std::vector<std::uint16_t>& lane, std::ptrdiff_t at) const {
        return at < 0 || lane.empty() || !lane[at] ? std::string_view{} : std::string_view(tokens_[lane[at] - 1]);
    }
    std::uint16_t intern(std::string_view text) {
        for (std::size_t i = 0; i < tokens_.size(); ++i)
            if (tokens_[i] == text) return static_cast<std::uint16_t>(i + 1);
        tokens_.emplace_back(text);
        return static_cast<std::uint16_t>(tokens_.size());
    }
    void store(std::size_t at, int kind, int gems, std::string_view object, std::string_view overlay) {
        kinds_[at] = static_cast<std::uint8_t>(kind);
        if (gems >= 0) {
            if (gems_.empty()) gems_.assign(kinds_.size(), 0);
            gems_[at] = gems ? 2 : 1;
        } else if (!gems_.empty()) gems_[at] = 0;
        for (auto [lane, name] : {std::pair{&object_, object}, std::pair{&overlay_, overlay}}) {
            if (name.empty() && lane->empty()) continue;
            if (lane->empty()) lane->assign(kinds_.size(), 0);
            (*lane)[at] = name.empty() ? 0 : intern(name);
        }
    }
};

namespace detail {

struct parse_error {};  // 观测 JSON 非法（含超深、截断、尾随垃圾）

// --- UTF-8 / 转义 -----------------------------------------------------------

inline void append_utf8(std::string& out, char32_t cp) {
    if (cp <= 0x7F) {
        out += static_cast<char>(cp);
    } else if (cp <= 0x7FF) {
        out += static_cast<char>(0xC0 | (cp >> 6));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    } else if (cp <= 0xFFFF) {
        out += static_cast<char>(0xE0 | (cp >> 12));
        out += static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    } else {
        out += static_cast<char>(0xF0 | (cp >> 18));
        out += static_cast<char>(0x80 | ((cp >> 12) & 0x3F));
        out += static_cast<char>(0x80 | ((cp >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (cp & 0x3F));
    }
}

// 把任意字符串序列化为 JSON 字符串字面量。ASCII 控制字符用 \uXXXX；
// 0x20 以上字节（含 UTF-8 多字节序列）原样透传——协议要求 UTF-8。
inline void append_json_string(std::string& out, std::string_view s) {
    static const char kHex[] = "0123456789abcdef";
    out += '"';
    for (const unsigned char c : s) {
        switch (c) {
        case '"':  out += "\\\""; break;
        case '\\': out += "\\\\"; break;
        case '\b': out += "\\b";  break;
        case '\f': out += "\\f";  break;
        case '\n': out += "\\n";  break;
        case '\r': out += "\\r";  break;
        case '\t': out += "\\t";  break;
        default:
            if (c < 0x20) {
                out += "\\u00";
                out += kHex[c >> 4];
                out += kHex[c & 0x0F];
            } else {
                out += static_cast<char>(c);
            }
        }
    }
    out += '"';
}

// --- JSON 解析器（递归下降，带深度限制）-------------------------------------

class parser {
public:
    explicit parser(std::string_view text)
        : cur_(text.data()), end_(text.data() + text.size()) {}

    Value run() {
        skip_ws();
        Value v = value(0);
        skip_ws();
        if (cur_ != end_) throw parse_error{};  // 行内尾随垃圾
        return v;
    }

private:
    const char* cur_;
    const char* end_;

    void skip_ws() {
        while (cur_ != end_ &&
               (*cur_ == ' ' || *cur_ == '\t' || *cur_ == '\r' || *cur_ == '\n'))
            ++cur_;
    }

    void expect(std::string_view lit) {
        for (const char c : lit) {
            if (cur_ == end_ || *cur_ != c) throw parse_error{};
            ++cur_;
        }
    }

    Value value(int depth) {
        if (depth > kMaxJsonDepth) throw parse_error{};  // 深度限制
        if (cur_ == end_) throw parse_error{};
        switch (*cur_) {
        case '{': return object(depth);
        case '[': return array_value(depth);
        case '"': return string_value();
        case 't': expect("true");  { Value v; v.kind_ = Value::Kind::Bool; v.bool_ = true;  return v; }
        case 'f': expect("false"); { Value v; v.kind_ = Value::Kind::Bool; v.bool_ = false; return v; }
        case 'n': expect("null");  return Value{};
        default:  return number_value();
        }
    }

    Value object(int depth) {
        ++cur_;  // '{'
        Value v; v.kind_ = Value::Kind::Object;
        skip_ws();
        if (cur_ != end_ && *cur_ == '}') { ++cur_; return v; }
        for (;;) {
            skip_ws();
            if (cur_ == end_ || *cur_ != '"') throw parse_error{};
            std::string key = string_raw();
            skip_ws();
            if (cur_ == end_ || *cur_ != ':') throw parse_error{};
            ++cur_;
            skip_ws();
            v.obj_.emplace_back(std::move(key), value(depth + 1));
            skip_ws();
            if (cur_ == end_) throw parse_error{};
            if (*cur_ == ',') { ++cur_; continue; }
            if (*cur_ == '}') { ++cur_; return v; }
            throw parse_error{};
        }
    }

    Value array_value(int depth) {
        ++cur_;  // '['
        Value v; v.kind_ = Value::Kind::Array;
        skip_ws();
        if (cur_ != end_ && *cur_ == ']') { ++cur_; return v; }
        for (;;) {
            skip_ws();
            v.arr_.push_back(value(depth + 1));
            skip_ws();
            if (cur_ == end_) throw parse_error{};
            if (*cur_ == ',') { ++cur_; continue; }
            if (*cur_ == ']') { ++cur_; return v; }
            throw parse_error{};
        }
    }

    char32_t hex4() {
        if (end_ - cur_ < 4) throw parse_error{};
        char32_t v = 0;
        for (int i = 0; i < 4; ++i) {
            const unsigned char c = static_cast<unsigned char>(*cur_++);
            v <<= 4;
            if      (c >= '0' && c <= '9') v |= c - '0';
            else if (c >= 'a' && c <= 'f') v |= c - 'a' + 10;
            else if (c >= 'A' && c <= 'F') v |= c - 'A' + 10;
            else throw parse_error{};
        }
        return v;
    }

    // cur_ 位于开引号；返回解析出的 UTF-8 字符串。
    std::string string_raw() {
        ++cur_;  // '"'
        std::string out;
        for (;;) {
            if (cur_ == end_) throw parse_error{};
            const unsigned char c = static_cast<unsigned char>(*cur_++);
            if (c == '"') return out;
            if (c == '\\') {
                if (cur_ == end_) throw parse_error{};
                const char e = *cur_++;
                switch (e) {
                case '"':  out += '"';  break;
                case '\\': out += '\\'; break;
                case '/':  out += '/';  break;
                case 'b':  out += '\b'; break;
                case 'f':  out += '\f'; break;
                case 'n':  out += '\n'; break;
                case 'r':  out += '\r'; break;
                case 't':  out += '\t'; break;
                case 'u': {
                    char32_t cp = hex4();
                    if (cp >= 0xD800 && cp <= 0xDBFF) {
                        // 高代理项：尝试吸收 \uXXXX 低代理项，拼成单个码点
                        if (end_ - cur_ >= 2 && cur_[0] == '\\' && cur_[1] == 'u') {
                            cur_ += 2;
                            const char32_t lo = hex4();
                            cp = (lo >= 0xDC00 && lo <= 0xDFFF)
                                   ? 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00)
                                   : 0xFFFD;
                        } else {
                            cp = 0xFFFD;
                        }
                    } else if (cp >= 0xDC00 && cp <= 0xDFFF) {
                        cp = 0xFFFD;  // 孤立低代理项
                    }
                    append_utf8(out, cp);
                    break;
                }
                default: throw parse_error{};
                }
            } else if (c < 0x20) {
                throw parse_error{};  // JSON 字符串不允许未转义控制字符
            } else {
                out += static_cast<char>(c);  // 含 UTF-8 续字节，原样保留
            }
        }
    }

    Value string_value() {
        Value v;
        v.kind_ = Value::Kind::String;
        v.str_ = string_raw();
        return v;
    }

    Value number_value() {
        const char* start = cur_;
        if (cur_ != end_ && *cur_ == '-') ++cur_;
        while (cur_ != end_ &&
               std::isdigit(static_cast<unsigned char>(*cur_)))
            ++cur_;
        bool real = false;
        if (cur_ != end_ && *cur_ == '.') {
            real = true;
            ++cur_;
            while (cur_ != end_ &&
                   std::isdigit(static_cast<unsigned char>(*cur_)))
                ++cur_;
        }
        if (cur_ != end_ && (*cur_ == 'e' || *cur_ == 'E')) {
            real = true;
            ++cur_;
            if (cur_ != end_ && (*cur_ == '+' || *cur_ == '-')) ++cur_;
            while (cur_ != end_ &&
                   std::isdigit(static_cast<unsigned char>(*cur_)))
                ++cur_;
        }

        const std::string_view tok(start, static_cast<std::size_t>(cur_ - start));
        if (!real) {
            std::int64_t v = 0;
            const auto [ptr, ec] =
                std::from_chars(tok.data(), tok.data() + tok.size(), v);
            if (ec == std::errc{} && ptr == tok.data() + tok.size()) {
                Value r;
                r.kind_ = Value::Kind::Int;
                r.int_ = v;
                return r;
            }
            real = true;  // int64 溢出 → 按实数处理
        }
        if (real) {
            const std::string copy(tok);
            char* tail = nullptr;
            const double d = std::strtod(copy.c_str(), &tail);
            if (tail != copy.c_str() + copy.size()) throw parse_error{};
            Value r;
            r.kind_ = Value::Kind::Real;
            r.real_ = d;
            return r;
        }
        throw parse_error{};
    }
};

// --- 行 I/O -----------------------------------------------------------------

enum class line_status { ok, eof, truncated, too_long };

// 读一行（不含 LF；剥掉可选的尾随 CR）。EOF 语义明确：
//   eof       —— 在行边界读到 EOF：正常结束
//   truncated —— 行内（'\n' 之前）遇到 EOF：不完整尾行，属协议异常，由调用方报错
//   ok        —— 读到完整的一行（以 '\n' 结束）
//   too_long  —— 超过 max_bytes（此时行余量仍留在流中，调用方应退出）
inline line_status read_line(std::istream& in, std::string& out,
                             std::size_t max_bytes) {
    out.clear();
    for (;;) {
        const int ch = in.get();
        if (ch == std::char_traits<char>::eof())
            return out.empty() ? line_status::eof : line_status::truncated;
        if (ch == '\n') {
            if (!out.empty() && out.back() == '\r') out.pop_back();
            return line_status::ok;
        }
        if (out.size() >= max_bytes) return line_status::too_long;
        out += static_cast<char>(ch);
    }
}

// SHA-256 of the original JSON bytes (no LF). Keep the single-header
// package independent of platform crypto libraries and linker options.
inline std::string observation_digest(std::string_view bytes) {
    using word = std::uint32_t;
    constexpr word k[] = {
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
        0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
        0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
        0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
        0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2
    };
    word state[] = {0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19};
    const std::uint64_t bits = bytes.size() * 8;
    const std::size_t padded = ((bytes.size() + 72) / 64) * 64;
    for (std::size_t base = 0; base < padded; base += 64) {
        word w[64]{};
        for (std::size_t i = 0; i < 64; ++i) {
            const auto pos = base + i;
            const word byte = pos < bytes.size() ? static_cast<unsigned char>(bytes[pos])
                : pos == bytes.size() ? 128u
                : pos < padded - 8 ? 0u : static_cast<word>((bits >> (8 * (padded - 1 - pos))) & 255);
            w[i / 4] = (w[i / 4] << 8) | byte;
        }
        for (int i = 16; i < 64; ++i) {
            const word x = w[i-15], y = w[i-2];
            w[i] = w[i-16] + (std::rotr(x,7) ^ std::rotr(x,18) ^ (x >> 3))
                 + w[i-7] + (std::rotr(y,17) ^ std::rotr(y,19) ^ (y >> 10));
        }
        auto [a,b,c,d,e,f,g,h] = state;
        for (int i = 0; i < 64; ++i) {
            const word t = h + (std::rotr(e,6) ^ std::rotr(e,11) ^ std::rotr(e,25))
                         + ((e & f) ^ (~e & g)) + k[i] + w[i];
            const word u = (std::rotr(a,2) ^ std::rotr(a,13) ^ std::rotr(a,22))
                         + ((a & b) ^ (a & c) ^ (b & c));
            h=g; g=f; f=e; e=d+t; d=c; c=b; b=a; a=t+u;
        }
        state[0]+=a; state[1]+=b; state[2]+=c; state[3]+=d;
        state[4]+=e; state[5]+=f; state[6]+=g; state[7]+=h;
    }
    std::string digest;
    for (word n : state)
        for (int shift = 28; shift >= 0; shift -= 4)
            digest += "0123456789abcdef"[(n >> shift) & 15];
    return digest;
}

inline bool read_parts(std::istream& in, std::string& line) {
    if (line.size() > 96 || !line.starts_with(kObservationPrefix)) return false;
    std::size_t size = 0;
    const auto result = std::from_chars(line.data()+kObservationPrefix.size(), line.data()+line.size(), size);
    if (result.ec != std::errc{} || size <= kObservationPartBytes || size > kMaxObservationBytes) return false;
    const auto count = (size + kObservationPartBytes - 1) / kObservationPartBytes;
    const auto header = std::string(kObservationPrefix) + std::to_string(size) + " " + std::to_string(count) + " ";
    if (!line.starts_with(header) || line.size() != header.size()+64) return false;
    std::string body, part;
    body.reserve(size);
    for (std::size_t i = 0; i < count; ++i) {
        const auto prefix = std::string(kPartPrefix) + std::to_string(i) + " ";
        const auto length = i+1 == count ? size-body.size() : kObservationPartBytes;
        const auto limit = prefix.size() + length;
        if (read_line(in, part, limit+1) != line_status::ok ||
            part.size() != limit || !part.starts_with(prefix)) return false;
        body.append(part, prefix.size(), length);
    }
    if (observation_digest(body) != line.substr(header.size())) return false;
    line.swap(body);
    return true;
}

inline void write_line(std::string_view s) {
    std::cout.write(s.data(), static_cast<std::streamsize>(s.size()));
    std::cout.put('\n');
    std::cout.flush();
}

// 写 {"type":"error",...} 并返回建议退出码。stdout 只写协议行。
// BEGIN generated error message
// Generated from protocol/messages.toml by tools/protocol-codegen/generate.py. Do not edit.
inline int fail(std::string_view category, std::string_view message = {}) {
    std::string out = "{\"type\":\"error\",\"category\":";
    append_json_string(out, category);
    if (!message.empty()) {
        out += ",\"message\":";
        append_json_string(out, message);
    }
    out += '}';
    write_line(out);
    return 2;
}
// END generated error message

inline void platform_binary_stdio() {
#ifdef _WIN32
    // 避免 Windows 文本模式把 '\n' 翻译成 CRLF / 把 stdin 的 CRLF 打乱计数
    ::_setmode(::_fileno(stdin), _O_BINARY);
    ::_setmode(::_fileno(stdout), _O_BINARY);
#endif
}

}  // namespace detail

// ---------------------------------------------------------------------------
// act 回复构造：空 orders → {"type":"act","tick":N,"actionId":"wait"}；
// 否则 actionIds 数组，**全量序列化、不静默截断**——订单数/字节超限由 run
// 在校验阶段显式报 runtime_error，而不是让 bot 自以为下达了实际未提交的指令。
// ---------------------------------------------------------------------------
namespace detail {

// BEGIN generated act message
// Generated from protocol/messages.toml by tools/protocol-codegen/generate.py. Do not edit.
inline std::string build_act(const Value& view,
                             const std::vector<std::string>& orders) {
    std::string out = "{\"type\":\"act\",\"tick\":";
    out += std::to_string(view["tick"].integer());
    if (orders.empty()) {
        out += ",\"actionId\":\"wait\"}";
        return out;
    }
    out += ",\"actionIds\":[";
    bool first = true;
    for (const std::string& id : orders) {
        std::string esc;
        append_json_string(esc, id);
        if (!first) out += ',';
        out += esc;
        first = false;
    }
    out += "]}";
    return out;
}
// END generated act message

struct grid_decoder {
    // BEGIN generated GRID constants
    // Generated from protocol/transport/{view,grid}.toml and protocol/types.toml. Do not edit.
    static constexpr int Side = 512;
    static constexpr int MaxSamples = 4096;
    static constexpr int TokenMax = 23;
    static constexpr int MaxKind = 11;
    static constexpr int Kind = 15;
    static constexpr int HasGems = 16;
    static constexpr int Gems = 32;
    static constexpr int Object = 64;
    static constexpr int Overlay = 128;
    // END generated GRID constants
    static void from_json(const Value& view, TerrainGrid& grid) {
        grid.ground_.clear();
        grid.samples_.clear();
        grid.left_ = grid.top_ = 0;
        grid.width_ = grid.height_ = Side;
        grid.kinds_.assign(Side * Side, 255);
        for (const auto& tile : view["terrain"].array()) {
            const auto x = tile["x"].integer(-1), y = tile["y"].integer(-1), kind = tile["kind"].integer(-1);
            if (x < 0 || x >= Side || y < 0 || y >= Side || kind < 0 || kind > MaxKind) throw parse_error{};
            const auto at = static_cast<std::size_t>(y * Side + x);
            if (grid.kinds_[at] == 255) grid.samples_.push_back(static_cast<std::uint32_t>(at));
            const auto& gems = tile["gems"];
            if (!tile["height"].is_null() || !tile["siteFlags"].is_null())
                grid.ground_[at] = ground_sample(tile);
            grid.store(at, static_cast<int>(kind), gems.is_boolean() ? gems.boolean() : -1,
                       tile["object"].string(), tile["overlay"].string());
        }
    }

    static Value read(std::istream& in, std::string_view header, TerrainGrid* grid) {
        const auto space = header.find(' ');
        if (space == std::string_view::npos) throw parse_error{};
        const auto json_size = size(header.substr(0, space)), grid_size = size(header.substr(space + 1));
        if (!json_size || grid_size < 8 || json_size + grid_size + header.size() + 6 > kMaxObservationBytes)
            throw parse_error{};
        std::string json(json_size, '\0'), payload(grid_size, '\0');
        if (!in.read(json.data(), json.size()) || !in.read(payload.data(), payload.size())) throw parse_error{};
        Value view = parser(json).run();
        if (!view.is_object() || !view["terrain"].is_null()) throw parse_error{};
        unpack(view, payload, grid);
        return view;
    }

private:
    friend class view_decoder;
    static std::size_t size(std::string_view field) {
        std::size_t n{};
        const auto end = field.data() + field.size();
        const auto [ptr, ec] = std::from_chars(field.data(), end, n);
        if (ptr != end || ec != std::errc{} || n > kMaxObservationBytes) throw parse_error{};
        return n;
    }

    static Value integer(int n) {
        Value value;
        value.kind_ = Value::Kind::Int;
        value.int_ = n;
        return value;
    }

    static void unpack(Value& view, std::string_view payload, TerrainGrid* grid) {
        const auto byte = [&](std::size_t n) { return static_cast<unsigned char>(payload[n]); };
        const auto u16 = [&](std::size_t n) { return byte(n) | (byte(n + 1) << 8); };
        const int left = u16(0), top = u16(2), width = u16(4), height = u16(6);
        if (left >= Side || top >= Side || left + width > Side || top + height > Side ||
            ((width == 0 || height == 0) && (left != 0 || top != 0 || width != 0 || height != 0)))
            throw parse_error{};
        const int area = width * height;
        std::size_t pos = 8 + (area + 7) / 8;
        if (pos > payload.size() || (area % 8 && byte(pos - 1) >> (area % 8))) throw parse_error{};
        if (grid) {
            grid->left_ = left;
            grid->top_ = top;
            grid->width_ = width;
            grid->height_ = height;
            grid->kinds_.assign(area, 255);
            grid->samples_.reserve(MaxSamples);
        }
        Value terrain;
        terrain.kind_ = Value::Kind::Array;
        for (int i = 0; i < area; ++i) {
            if (!(byte(8 + i / 8) & (1u << (i % 8)))) continue;
            if (pos == payload.size() || terrain.arr_.size() >= MaxSamples) throw parse_error{};
            const unsigned flags = byte(pos++);
            const int kind = flags & Kind;
            if (kind > MaxKind || ((flags & Gems) && !(flags & HasGems))) throw parse_error{};
            std::string_view object, overlay;
            Value tile;
            tile.kind_ = Value::Kind::Object;
            tile.obj_.reserve(3 + !!(flags & HasGems) + !!(flags & Object) + !!(flags & Overlay));
            tile.obj_.emplace_back("x", integer(left + i % width));
            tile.obj_.emplace_back("y", integer(top + i / width));
            tile.obj_.emplace_back("kind", integer(kind));
            if (flags & HasGems) {
                Value gems;
                gems.kind_ = Value::Kind::Bool;
                gems.bool_ = (flags & Gems) != 0;
                tile.obj_.emplace_back("gems", std::move(gems));
            }
            const auto read_token = [&](const char* key) {
                if (pos == payload.size()) throw parse_error{};
                const auto n = byte(pos++);
                if (n == 0 || n > TokenMax || pos + n > payload.size()) throw parse_error{};
                auto token = payload.substr(pos, n);
                for (unsigned char c : token) if (c < '!' || c > '~') throw parse_error{};
                pos += n;
                Value value;
                value.kind_ = Value::Kind::String;
                value.str_ = token;
                tile.obj_.emplace_back(key, std::move(value));
                return token;
            };
            if (flags & Object) object = read_token("object");
            if (flags & Overlay) overlay = read_token("overlay");
            if (grid) {
                grid->store(i, kind, (flags & HasGems) ? (flags & Gems) != 0 : -1, object, overlay);
                grid->samples_.push_back(static_cast<std::uint32_t>((top + i / width) * Side + left + i % width));
            }
            terrain.arr_.push_back(std::move(tile));
        }
        if (pos != payload.size()) throw parse_error{};
        view.obj_.emplace_back("terrain", std::move(terrain));
    }
};

class view_decoder {
public:
    static Value read(std::istream& in, std::string_view header, TerrainGrid* grid, int version) {
        const auto size = grid_decoder::size(header);
        if (!size || size + header.size() + 6 > kMaxObservationBytes) throw parse_error{};
        std::string payload(size, '\0');
        if (!in.read(payload.data(), payload.size())) throw parse_error{};
        return view_decoder(payload).decode(grid, version);
    }

private:
    std::string_view remaining_;
    std::vector<std::string_view> symbols_;

    explicit view_decoder(std::string_view data) : remaining_(data) {}
    std::string_view take(std::size_t count) {
        if (count > remaining_.size()) throw parse_error{};
        auto part = remaining_.substr(0, count);
        remaining_.remove_prefix(count);
        return part;
    }
    std::uint32_t little(int count) {
        std::uint32_t result = 0;
        int shift = 0;
        for (unsigned char b : take(count)) {
            result |= static_cast<std::uint32_t>(b) << shift;
            shift += 8;
        }
        return result;
    }
    static Value value(Value::Kind kind) {
        Value v;
        v.kind_ = kind;
        return v;
    }
    static void set(Value& obj, const char* key, Value v) {
        if (!v.is_null()) obj.obj_.emplace_back(key, std::move(v));
    }
    Value optional_bool() {
        const auto tag = little(1);
        if (tag == 2) return {};
        if (tag > 1) throw parse_error{};
        auto v = value(Value::Kind::Bool);
        v.bool_ = tag == 1;
        return v;
    }
    Value integer(bool optional = false) {
        const auto n = std::bit_cast<std::int32_t>(little(4));
        return optional && n == INT32_MIN ? Value{} : grid_decoder::integer(n);
    }
    Value symbol() {
        const auto id = little(2);
        if (id == 0) return {};
        if (id > symbols_.size()) throw parse_error{};
        auto v = value(Value::Kind::String);
        v.str_ = symbols_[id - 1];
        return v;
    }
    template <class Read>
    Value rows(Read read) {
        const auto count = little(2);
        if (count == 65535) return {};
        if (count > max_rows || count > remaining_.size()) throw parse_error{};
        auto v = value(Value::Kind::Array);
        v.arr_.reserve(count);
        for (std::uint32_t i = 0; i < count; ++i) v.arr_.push_back(read());
        return v;
    }
    // BEGIN generated VIEW layout
    // Generated from protocol/transport/{view,grid}.toml and protocol/types.toml. Do not edit.
    Value read_production_job() {
        auto row = value(Value::Kind::Object);
        set(row, "jobId", symbol());
        set(row, "category", symbol());
        set(row, "type", symbol());
        set(row, "startFrame", integer());
        set(row, "state", symbol());
        set(row, "products", rows([&] { return symbol(); }));
        set(row, "tick", integer(true));
        set(row, "index", integer(true));
        return row;
    }
    Value read_identity_event() {
        auto row = value(Value::Kind::Object);
        set(row, "kind", symbol());
        set(row, "frame", integer());
        set(row, "fromId", symbol());
        set(row, "toId", symbol());
        set(row, "cause", symbol());
        return row;
    }
    Value read_public_timer() {
        auto row = value(Value::Kind::Object);
        set(row, "player", symbol());
        set(row, "type", symbol());
        set(row, "displaySecondsRemaining", integer());
        return row;
    }
    Value read_visible_projectile() {
        auto row = value(Value::Kind::Object);
        set(row, "x", integer());
        set(row, "y", integer());
        set(row, "z", integer());
        return row;
    }
    Value read_economy() {
        auto row = value(Value::Kind::Object);
        set(row, "credits", integer());
        set(row, "powerOutput", integer());
        set(row, "powerDrain", integer());
        return row;
    }
    Value read_bot_unit(bool veterancy, bool unitState) {
        auto row = value(Value::Kind::Object);
        set(row, "id", symbol());
        set(row, "category", symbol());
        set(row, "type", symbol());
        set(row, "mode", symbol());
        set(row, "owner", symbol());
        set(row, "x", integer());
        set(row, "y", integer());
        set(row, "health", integer(true));
        set(row, "cargo", integer(true));
        set(row, "occupants", integer(true));
        set(row, "capacity", integer(true));
        set(row, "capabilities", rows([&] { return symbol(); }));
        if (veterancy) set(row, "veterancy", integer(true));
        if (unitState) set(row, "passengerSizeUsed", integer(true));
        if (unitState) set(row, "mission", symbol());
        if (unitState) set(row, "moving", optional_bool());
        if (unitState) set(row, "destinationX", integer(true));
        if (unitState) set(row, "destinationY", integer(true));
        if (unitState) set(row, "ammo", integer(true));
        if (unitState) set(row, "maxAmmo", integer(true));
        if (unitState) set(row, "reloading", optional_bool());
        if (unitState) set(row, "passengers", rows([&] { return symbol(); }));
        return row;
    }
    Value read_bot_action() {
        auto row = value(Value::Kind::Object);
        set(row, "id", symbol());
        set(row, "kind", symbol());
        set(row, "unit", symbol());
        set(row, "type", symbol());
        set(row, "category", symbol());
        set(row, "target", symbol());
        set(row, "x", integer(true));
        set(row, "y", integer(true));
        return row;
    }
    Value read_production() {
        auto row = value(Value::Kind::Object);
        set(row, "category", symbol());
        set(row, "type", symbol());
        set(row, "state", symbol());
        set(row, "progress", integer());
        set(row, "queued", integer());
        return row;
    }
    Value read_bot_super_weapon() {
        auto row = value(Value::Kind::Object);
        set(row, "type", symbol());
        set(row, "target", symbol());
        return row;
    }
    Value read_bot_player() {
        auto row = value(Value::Kind::Object);
        set(row, "name", symbol());
        set(row, "country", symbol());
        const auto flags = little(1);
        if (flags & ~7u) throw parse_error{};
        auto human = value(Value::Kind::Bool);
        human.bool_ = (flags & 1) != 0;
        set(row, "human", std::move(human));
        auto defeated = value(Value::Kind::Bool);
        defeated.bool_ = (flags & 2) != 0;
        set(row, "defeated", std::move(defeated));
        auto own = value(Value::Kind::Bool);
        own.bool_ = (flags & 4) != 0;
        set(row, "own", std::move(own));
        return row;
    }
    Value read_explored_row() {
        auto row = value(Value::Kind::Object);
        set(row, "y", integer());
        set(row, "x", integer());
        set(row, "cells", symbol());
        return row;
    }
    Value read_bot_super_weapon_timer() {
        auto row = value(Value::Kind::Object);
        set(row, "type", symbol());
        set(row, "state", symbol());
        set(row, "framesRemaining", integer());
        return row;
    }
    Value decode(TerrainGrid* grid, int version) {
        const auto count = little(2);
        if (count > remaining_.size() / 2) throw parse_error{};
        symbols_.reserve(count);
        for (std::uint32_t i = 0; i < count; ++i) symbols_.push_back(take(little(2)));
        auto view = value(Value::Kind::Object);
        set(view, "tick", integer());
        set(view, "frame", integer());
        set(view, "maxOrdersPerStep", integer());
        auto rally = value(Value::Kind::Array);
        rally.arr_.push_back(integer());
        rally.arr_.push_back(integer());
        set(view, "rally", std::move(rally));
        const auto economy = little(1);
        if (economy > 1) throw parse_error{};
        if (economy) set(view, "economy", read_economy());
        set(view, "units", rows([&] { return read_bot_unit(version >= 2, version >= 6); }));
        set(view, "buildings", rows([&] { return read_bot_unit(false, version >= 7); }));
        set(view, "enemies", rows([&] { return read_bot_unit(false, false); }));
        set(view, "neutralBuildings", rows([&] { return read_bot_unit(false, false); }));
        set(view, "actions", rows([&] { return read_bot_action(); }));
        set(view, "production", rows([&] { return read_production(); }));
        set(view, "superweapons", rows([&] { return read_bot_super_weapon(); }));
        set(view, "players", rows([&] { return read_bot_player(); }));
        if (version >= 3) set(view, "allies", rows([&] { return read_bot_unit(version >= 3, false); }));
        if (version >= 3) set(view, "exploredTerrain", rows([&] { return read_explored_row(); }));
        if (version >= 4) set(view, "superweaponTimers", rows([&] { return read_bot_super_weapon_timer(); }));
        if (version >= 5) set(view, "enemySuperweaponTimers", rows([&] { return read_public_timer(); }));
        if (version >= 5) set(view, "enemyProjectiles", rows([&] { return read_visible_projectile(); }));
        if (version >= 7) set(view, "identityEvents", rows([&] { return read_identity_event(); }));
        if (version >= 7) set(view, "productionJobs", rows([&] { return read_production_job(); }));
        const auto bytes = little(4);
        if (bytes < 8 || remaining_.size() != bytes) throw parse_error{};
        grid_decoder::unpack(view, remaining_, grid);
        return view;
    }
    static constexpr unsigned max_rows = 8192;
    // END generated VIEW layout
};

}  // namespace detail

// ---------------------------------------------------------------------------
// run：完整握手 + 决策循环。decide(const Value& view) 必须返回
// std::vector<std::string>（action id 或 "r:..." 请求串；空 = wait）。
// ---------------------------------------------------------------------------
struct ExploredCell {
    int kind = -1;
    bool visible = false;
};

// Compact map rows expose base terrain and current cell sight independently
// from the terrain samples used as proof for actions and live objects.
inline ExploredCell decode_explored_cell(char cell) {
    if (cell >= '0' && cell <= '9') return {cell - '0', false};
    if (cell >= 'a' && cell <= 'b') return {cell - 'a' + 10, false};
    if (cell >= 'g' && cell <= 'r') return {cell - 'g', true};
    return {};
}

inline ExploredCell explored_cell_at(const Value& view, int x, int y) {
    for (const auto& row : view["exploredTerrain"].array()) {
        if (row["y"].integer(-1) != y) continue;
        const auto offset = static_cast<std::int64_t>(x) - row["x"].integer(512);
        const auto cells = row["cells"].string();
        if (offset >= 0 && static_cast<std::size_t>(offset) < cells.size())
            return decode_explored_cell(cells[static_cast<std::size_t>(offset)]);
    }
    return {};
}

// Like the MoonBit query, distinguish sight from the availability of a live sample.
// Names borrow the current view and expire when the decision callback returns.
struct CellSample {
    std::optional<bool> visible;
    std::optional<int> live_kind;
    bool gems_marked = false;
    std::optional<std::string_view> object_name;
    std::optional<std::string_view> overlay_name;
    GroundSample ground{};
};

inline std::optional<CellSample> cell_sample(const Value& view, int x, int y) {
    if (x < 0 || y < 0 || x >= 512 || y >= 512) return std::nullopt;
    CellSample result;
    const auto explored = explored_cell_at(view, x, y);
    if (explored.kind >= 0) {
        result.visible = explored.visible;
        if (!explored.visible) return result;
    }
    for (const auto& tile : view["terrain"].array()) {
        if (tile["x"].integer(-1) != x || tile["y"].integer(-1) != y) continue;
        const auto kind = tile["kind"].integer(-1);
        if (kind < 0 || kind > 11) return std::nullopt;
        result.ground = ground_sample(tile);
        result.live_kind = static_cast<int>(kind);
        result.gems_marked = tile["gems"].boolean();
        if (!tile["object"].string().empty()) result.object_name = tile["object"].string();
        if (!tile["overlay"].string().empty()) result.overlay_name = tile["overlay"].string();
        return result;
    }
    if (!result.visible.has_value()) return std::nullopt;
    return result;
}

// Four-neighbour connectivity within a bounded rectangle, independent of
// dynamic blockers or unit movement. Coordinates of endpoints are absolute.
struct WaterSurvey {
    int sampled = 0;
    int water = 0;
    std::optional<bool> connected;
};

inline std::optional<WaterSurvey> survey_water(const Value& view, int x, int y, int width, int height,
                                               int ax, int ay, int bx, int by) {
    if (!view["exploredTerrain"].is_array() || x < 0 || y < 0 || x >= 512 || y >= 512 ||
        width <= 0 || height <= 0 || width > 512 - x || height > 512 - y || width * height > 4096)
        return std::nullopt;
    const auto inside = [&](int px, int py) {
        return px >= x && px < x + width && py >= y && py < y + height;
    };
    if (!inside(ax, ay) || !inside(bx, by)) return std::nullopt;
    const int size = width * height;
    std::vector<int> cells(size, -1);
    WaterSurvey result;
    for (const auto& row : view["exploredTerrain"].array()) {
        const auto ry = row["y"].integer(-1), rx = row["x"].integer(-1);
        if (ry < y || ry >= y + height || rx < 0 || rx >= x + width) continue;
        const auto symbols = row["cells"].string();
        for (std::size_t i = 0; i < symbols.size() && i < 512; ++i) {
            const auto px = static_cast<int>(rx + i);
            if (inside(px, static_cast<int>(ry)))
                cells[(ry - y) * width + px - x] = decode_explored_cell(symbols[i]).kind;
        }
    }
    for (int kind : cells) {
        result.sampled += kind >= 0;
        result.water += kind == 2;
    }
    const int start = (ay - y) * width + ax - x, goal = (by - y) * width + bx - x;
    const auto route = [&](bool unknown) {
        std::vector<unsigned char> seen(size);
        std::vector<int> queue;
        const auto add = [&](int i) {
            if (seen[i] || !(cells[i] == 2 || (unknown && cells[i] < 0))) return;
            seen[i] = 1;
            queue.push_back(i);
        };
        add(start);
        for (std::size_t n = 0; n < queue.size(); ++n) {
            const int i = queue[n];
            if (i == goal) return true;
            if (i % width) add(i - 1);
            if (i % width + 1 < width) add(i + 1);
            if (i >= width) add(i - width);
            if (i + width < size) add(i + width);
        }
        return false;
    };
    if (route(false)) result.connected = true;
    else if (!route(true)) result.connected = false;
    return result;
}

// BEGIN generated match cache
// Generated from protocol/messages.toml and protocol/types.toml. Do not edit.
// Each run starts empty. A new complete snapshot replaces the whole cache.
// Missing rules have unknown access. Current legality still comes from actions.
class MatchCache {
    std::map<std::string, Value, std::less<>> types_;
    Value info_;
    std::int64_t revision_ = 0;
public:
    std::int64_t revision() const { return revision_; }
    const Value& info() const { return info_; }
    const Value& options() const { return info_["currentOptions"]; }
    const Value& objectives() const { return info_["objectives"]; }
    const Value* type(std::string_view code) const {
        const auto it = types_.find(code);
        return it == types_.end() ? nullptr : &it->second;
    }
    std::optional<bool> tech_allowed(std::string_view code) const {
        const auto* rule = type(code);
        if (!rule) return std::nullopt;
        const auto access = (*rule)["access"].string();
        if (access == "allowed") return true;
        if (access == "banned") return false;
        return std::nullopt;
    }
    std::optional<bool> prerequisites_met(std::string_view code) const {
        const auto& met = info_["stockPrerequisitesMet"];
        if (!met.is_array() || !type(code)) return std::nullopt;
        for (auto stock : kStockTypes) {
            if (stock != code) continue;
            for (const auto& name : met.array()) if (name.string() == code) return true;
            return false;
        }
        return std::nullopt;
    }
    std::optional<bool> covers_base_price(const Value& view, std::string_view code) const {
        const auto* rule = type(code);
        const auto& credits = view["economy"]["credits"];
        if (!rule || (*rule)["price"].kind() != Value::Kind::Int || credits.kind() != Value::Kind::Int)
            return std::nullopt;
        return credits.integer() >= (*rule)["price"].integer();
    }
    bool apply(const Value& view) {
        const auto& update = view["matchInfo"];
        if (update.is_null()) return true;
        const auto& base = update["baseRevision"];
        const auto& rev = update["revision"];
        const auto& rows = update["typeRules"];
        if (!rows.is_array() || rev.kind() != Value::Kind::Int || rev.integer() < 1 ||
            rev.integer() > INT32_MAX || view["frame"].kind() != Value::Kind::Int ||
            view["frame"].integer() < 0 || view["frame"].integer() > INT32_MAX ||
            update["effectiveFrame"].kind() != Value::Kind::Int ||
            update["effectiveFrame"].integer() != view["frame"].integer(-1)) return false;
        if (!base.is_null() && (base.kind() != Value::Kind::Int || revision_ == 0 ||
            base.integer() != revision_ || rev.integer() - 1 != revision_)) return false;
        if ((base.is_null() ? 0 : types_.size()) + rows.array().size() > kMaxPublicTypes) return false;
        std::map<std::string, Value, std::less<>> next;
        for (const auto& row : rows.array()) {
            const auto code = row["code"].string();
            if (code.empty() || (!base.is_null() && type(code)) ||
                !next.emplace(std::string(code), row).second) return false;
        }
        if (base.is_null()) types_.clear();
        types_.merge(next);
        info_ = update;
        revision_ = rev.integer();
        return true;
    }
};
// END generated match cache

struct Options {
    std::string_view name;     // 可选：写入 ready.name（[A-Za-z0-9_-]{1,32}）
    std::string_view version;  // 可选：写入 ready.version
    bool binary_grid = false;  // 接受 GRID1，要求支持该扩展的新版 Arena
    bool binary_view = false;  // 接受 VIEW1，仍可读取 JSON 观测
    bool binary_veterancy = false;  // 接受 VIEW2，包含己方单位星级
    bool binary_map_knowledge = false;  // VIEW3 includes allies and explored terrain
    bool binary_superweapon_timers = false;  // VIEW4 includes own superweapon timers
    MatchCache* cache = nullptr;  // Optional, maintained before each callback.
    bool match_info = false;  // Request the optional matchInfo snapshot on the first decision.
    bool match_chunks = false;  // Opt in to bounded JSON parts for match metadata.
    bool binary_visuals = false;  // VIEW5: public HUD and visible projectile samples
    bool binary_unit_state = false;  // VIEW6: own mobile state and passenger aliases
    bool placeable = false;  // Extra sites and construction previews.
    bool command_events = false;  // Engine outcomes on orderResults.
    bool binary_identity = false;  // VIEW7 and identity-v1
    bool identity = false;  // identity-v1 with the selected transport

    // Template preset. Keep aggregate defaults stable for existing bot sources.
    static Options all(MatchCache& cache, std::string_view name = {}, std::string_view version = {}) {
        return {.name = name, .version = version, .cache = &cache, .match_chunks = true,
                .placeable = true, .command_events = true, .binary_identity = true};
    }
};

template <typename F>
int run(F&& decide, Options options = {.binary_identity = true}) {
    constexpr bool with_grid = std::is_invocable_r_v<std::vector<std::string>, F&, const Value&, const TerrainGrid&>;
    static_assert(with_grid || std::is_invocable_r_v<std::vector<std::string>, F&, const Value&>,
        "ra_arena::run: callback must return std::vector<std::string>");

    detail::platform_binary_stdio();
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);

    std::string line;

    // 1) 握手：等待 BOOT。行边界 EOF → 直接 0 退出（没有可服务的对局）。
    for (;;) {
        const detail::line_status st =
            detail::read_line(std::cin, line, kMaxObservationBytes);
        if (st == detail::line_status::eof) return 0;
        if (st == detail::line_status::truncated)
            return detail::fail("protocol_error", "incomplete final line");
        if (st == detail::line_status::too_long)
            return detail::fail("protocol_error", "oversized line before BOOT");
        if (line.empty()) continue;          // 容忍多余空行
        if (line == kBoot) break;
        return detail::fail("protocol_error", "expected BOOT");
    }

    // 2) ready
    // BEGIN generated ready message
    // Generated from protocol/messages.toml by tools/protocol-codegen/generate.py. Do not edit.
    const int format = binary_format(options);
    {
        std::string ready = "{\"type\":\"ready\",\"protocolVersion\":" + std::to_string(kProtocolVersion);
        if (!options.name.empty()) {
            ready += ",\"name\":";
            detail::append_json_string(ready, options.name);
        }
        if (!options.version.empty()) {
            ready += ",\"version\":";
            detail::append_json_string(ready, options.version);
        }
        if (options.cache) *options.cache = MatchCache{};
        if (options.cache || options.match_info || options.match_chunks) {
            ready += ",\"capability\":";
            detail::append_json_string(ready, options.match_chunks ? kChunkCapability : kMatchCapability);
        }
        if (options.placeable || options.command_events || options.identity || options.binary_identity) {
            ready += ",\"extensions\":";
            std::string extensions;
            if (options.placeable) extensions = "placeable-v1";
            if (options.command_events) extensions += extensions.empty() ? "command-events-v1" : ",command-events-v1";
            if (options.identity || options.binary_identity) extensions += extensions.empty() ? "identity-v1" : ",identity-v1";
            detail::append_json_string(ready, extensions);
        }
        if (format >= 0) {
            ready += ",\"observationFormat\":";
            detail::append_json_string(ready, kBinaryNames[format]);
        }
        ready += '}';
        detail::write_line(ready);
    }
    // END generated ready message

    // 3) 决策循环：一行 BotView → 一行 act。行边界 EOF = 对局结束，正常 0 退出。
    for (;;) {
        const detail::line_status st =
            detail::read_line(std::cin, line, kMaxObservationBytes);
        if (st == detail::line_status::eof) return 0;
        if (st == detail::line_status::truncated)
            return detail::fail("protocol_error", "incomplete final line");
        if (st == detail::line_status::too_long)
            return detail::fail("protocol_error", "observation exceeds 1 MiB");
        if (line.empty()) continue;          // 空行无 tick 可回，跳过

        if (line.starts_with(kObservationPrefix) && (!options.match_chunks ||
                !detail::read_parts(std::cin, line) || line.front() != '{'))
            return detail::fail("protocol_error", "invalid observation parts");
        Value view;
        TerrainGrid grid;
        try {
            int version = format;
            while (version >= 0 && !line.starts_with(kBinaryPrefixes[version])) --version;
            if (version > 0) {
                view = detail::view_decoder::read(std::cin, std::string_view(line).substr(kBinaryPrefixes[version].size()),
                    with_grid ? &grid : nullptr, version);
            } else if (version == 0) {
                view = detail::grid_decoder::read(std::cin, std::string_view(line).substr(kBinaryPrefixes[0].size()),
                    with_grid ? &grid : nullptr);
            } else {
                view = detail::parser(line).run();
                if constexpr (with_grid) detail::grid_decoder::from_json(view, grid);
            }
        } catch (const detail::parse_error&) {
            return detail::fail("protocol_error", "invalid observation");
        }

        // BEGIN generated input message
        // Generated from protocol/messages.toml by tools/protocol-codegen/generate.py. Do not edit.
        const Value& tick_v = view["tick"];
        if (tick_v.kind() != Value::Kind::Int || tick_v.integer() < 0)
            return detail::fail("protocol_error", "tick is not a non-negative integer");
        const std::int64_t max_orders = view["maxOrdersPerStep"].integer(-1);
        if (max_orders < 1 || max_orders > kMaxOrders)
            return detail::fail("protocol_error",
                                "maxOrdersPerStep out of range 1..128");
        // END generated input message

        if (options.cache && !options.cache->apply(view))
            return detail::fail("protocol_error", "invalid match metadata revision");
        std::vector<std::string> orders;
        try {
            if constexpr (with_grid) orders = decide(view, grid);
            else orders = decide(view);
        } catch (...) {
            return detail::fail("runtime_error", "decide() threw");
        }

        // BEGIN generated output message
        // Generated from protocol/messages.toml by tools/protocol-codegen/generate.py. Do not edit.
        const std::string act = detail::build_act(view, orders);
        if (act.size() > kMaxReplyBytes)
            return detail::fail("runtime_error", "act reply exceeds 16 KiB");
        detail::write_line(act);
        // END generated output message
    }
}

}  // namespace ra_arena

#endif  // RA_ARENA_BOT_HPP
