// rs_core.h —— redstorm 共享类型、规则表与安全订单簿。
// 俄国（side 8）专精；所有策略只依赖本席观测与跨 tick 的位置记忆，
// 绝不缓存动作 id / 对象别名跨 tick 使用。
#pragma once

#include "ra_arena_bot.hpp"

#include <array>
#include <cmath>
#include <cstdint>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace rs {

using ra_arena::Value;

// ---------------------------------------------------------------- 基础工具

struct Vec {
    int x = 0;
    int y = 0;
    constexpr Vec() = default;
    constexpr Vec(int x_, int y_) : x(x_), y(y_) {}
    bool operator==(const Vec& o) const { return x == o.x && y == o.y; }
};

constexpr int kMapSize = 512;

inline int dist2(Vec a, Vec b) {
    const int dx = a.x - b.x;
    const int dy = a.y - b.y;
    return dx * dx + dy * dy;
}
inline int manhattan(Vec a, Vec b) {
    return std::abs(a.x - b.x) + std::abs(a.y - b.y);
}
inline std::uint32_t cell_key(int x, int y) {
    return static_cast<std::uint32_t>(y) * kMapSize + static_cast<std::uint32_t>(x);
}
inline bool in_bounds(int x, int y) {
    return x >= 0 && y >= 0 && x < kMapSize && y < kMapSize;
}

// ---------------------------------------------------------------- 规则类型表

inline bool sv_eq(std::string_view a, std::string_view b) { return a == b; }

// 己方 / 通用载具分类
inline bool is_mcv(std::string_view t) {
    return t == "SMCV" || t == "AMCV" || t == "PCV";
}
inline bool is_harvester(std::string_view t) {
    return t == "HARV" || t == "CMIN" || t == "SMIN";
}
inline bool is_engineer(std::string_view t) {
    return t == "SENGINEER" || t == "ENGINEER" || t == "YENGINEER";
}
inline bool is_dog(std::string_view t) { return t == "DOG" || t == "ADOG"; }
inline bool is_terror_drone(std::string_view t) { return t == "DRON"; }

// 建筑分类（前缀兼容三阵营，重点覆盖苏联与可能遇到的敌方型号）
inline bool is_construction_yard(std::string_view t) {
    return t == "NACNST" || t == "GACNST" || t == "YACNST";
}
inline bool is_power_plant(std::string_view t) {
    return t == "NAPOWR" || t == "GAPOWR" || t == "YAPOWR";
}
inline bool is_refinery(std::string_view t) {
    return t == "NAREFN" || t == "GAREFN" || t == "YAREFN";
}
inline bool is_barracks(std::string_view t) {
    return t == "NAHAND" || t == "GAPILE" || t == "YABRCK";
}
inline bool is_war_factory(std::string_view t) {
    return t == "NAWEAP" || t == "GAWEAP" || t == "YAWEAP";
}
inline bool is_radar(std::string_view t) {
    return t == "NARADR" || t == "GAAIRC" || t == "NAPSIS" || t == "YAAIRC";
}
inline bool is_battle_lab(std::string_view t) {
    return t == "NATECH" || t == "GATECH" || t == "YATECH";
}
inline bool is_repair_depot(std::string_view t) {
    return t == "NADEPT" || t == "GADEPT" || t == "YAGRND";
}
inline bool is_naval_yard(std::string_view t) {
    return t == "NAYARD" || t == "GAYARD" || t == "YAYARD";
}
inline bool is_super_structure(std::string_view t) {
    // 苏联铁幕 / 核弹，以及盟军/尤里同类（敌方情报用）
    return t == "NAIRON" || t == "NAMISL" || t == "GACSP" || t == "GAWEAT" ||
           t == "YAPPET" || t == "YAGNTC";
}
// 防御建筑（V3/基洛夫优先拆点目标）
inline bool is_defense_building(std::string_view t) {
    return t == "GTGCAN" || t == "NASAM" || t == "NAFLAK" || t == "TESLA" ||
           t == "GAPILL" || t == "NABNKR" || t == "NALASR" || t == "GAGAP";
}
// 防空建筑 / 单位（决定基洛夫进场时机）
inline bool is_aa_defense(std::string_view t) {
    return t == "NASAM" || t == "NAFLAK" || t == "GAPILL";
}

// 防空单位（硬编码仅用于优先目标分配；合法性仍以本步候选为准）
inline bool is_aa_type(std::string_view t) {
    return t == "HTK" || t == "FLAKT" || t == "NAFLAK" || t == "APOC" ||
           t == "FV" || t == "GGI" || t == "MIG" || t == "BPLN";
}
// 攻城 / 远程单位
inline bool is_siege_type(std::string_view t) {
    return t == "V3" || t == "ZEP" || t == "DRED" || t == "SREF";
}
inline bool is_aircraft_category(std::string_view c) {
    return c == "aircraft";
}

// 苏联造价表（YR 标准价，用于资金感知的排队决策；扣款按建造进度进行）
int soviet_cost(std::string_view type);

// ---------------------------------------------------------------- 本步快照

struct OwnUnit {
    std::string id;
    std::string type;
    std::string category;
    std::string mode;
    Vec pos;
    int health = 100;       // 量化百分比（5% 步进）
    int cargo = -1;         // 矿车装载，缺省 -1
    int veterancy = 0;
    std::vector<std::string> caps;
    bool has_cap(std::string_view k) const {
        for (const auto& c : caps)
            if (c == k) return true;
        return false;
    }
};

struct OwnBuilding {
    std::string id;
    std::string type;
    std::string mode;
    Vec pos;
    int health = 100;
    int occupants = -1;
    int capacity = -1;
    std::vector<std::string> caps;
};

struct Contact {
    std::string id;
    std::string type;
    std::string category;
    std::string owner;
    Vec pos;
    int health = 100;
};

struct NeutralSite {
    std::string id;
    std::string type;
    Vec pos;
    int health = 100;
    int capacity = -1;
};

struct ProdItem {
    std::string category;
    std::string type;
    std::string state;
    int progress = 0;
    int queued = 0;
};

struct Action {
    std::string id;
    std::string kind;
    std::string unit;
    std::string type;
    std::string category;
    std::string target;
    Vec pos;
    bool has_xy = false;
};

struct Economy {
    bool present = false;
    int credits = 0;
    int power_out = 0;
    int power_drain = 0;
};

// 跨 tick 记忆条目
struct EnemyMem {
    std::string type;
    std::string category;
    Vec pos;
    int last_tick = 0;
};
struct OreCell {
    Vec pos;
    bool gem = false;
    int last_tick = 0;
};
struct NeutralMem {
    std::string type;
    Vec pos;
    int last_tick = 0;
    bool captured_by_enemy = false;
};

// ---------------------------------------------------------------- 订单簿

// 不变量（违反即整批拒收 → 弃权）：
//  * 每对象每步至多一令；每生产类别每步至多一条生产控制令；
//  * 总条数 <= maxOrdersPerStep；只收本步 id 或合法 r: 请求。
class OrderBook {
public:
    explicit OrderBook(int cap) : cap_(cap) {}

    bool can_take() const { return static_cast<int>(orders_.size()) < cap_; }

    // 用候选动作下单；actor_field/lane_field 为空表示不做该维度去重。
    bool push_action(const Action& a, const char* actor_field = "unit",
                     const char* lane_field = nullptr) {
        if (!can_take() || a.id.empty() || a.id == "wait") return false;
        std::string actor;
        if (actor_field) actor = field_of(a, actor_field);
        std::string lane;
        if (lane_field) lane = field_of(a, lane_field);
        if (!actor.empty() && actors_.count(actor)) return false;
        if (!lane.empty() && lanes_.count(lane)) return false;
        commit(a.id, std::move(actor), std::move(lane));
        return true;
    }

    // 直接提交 r: 参数化请求（调用方负责合法性与能力校验）。
    bool push_request(std::string order, std::string actor, std::string lane) {
        if (!can_take() || order.empty()) return false;
        if (!actor.empty() && actors_.count(actor)) return false;
        if (!lane.empty() && lanes_.count(lane)) return false;
        commit(std::move(order), std::move(actor), std::move(lane));
        return true;
    }

    // 放置建筑共享同一个隐含执行者（建造厂），全局只放一次。
    bool push_place(const Action& a) {
        static const std::string kPlaceActor = "__place__";
        if (actors_.count(kPlaceActor)) return false;
        if (!can_take() || a.id.empty()) return false;
        commit(a.id, kPlaceActor, {});
        return true;
    }

    const std::vector<std::string>& orders() const { return orders_; }

private:
    static std::string field_of(const Action& a, const char* field) {
        if (sv_eq(field, "unit")) return a.unit;
        if (sv_eq(field, "category")) return a.category;
        if (sv_eq(field, "target")) return a.target;
        if (sv_eq(field, "type")) return a.type;
        return {};
    }
    void commit(std::string order, std::string actor, std::string lane) {
        orders_.push_back(std::move(order));
        if (!actor.empty()) actors_.insert(std::move(actor));
        if (!lane.empty()) lanes_.insert(std::move(lane));
    }

    int cap_;
    std::vector<std::string> orders_;
    std::unordered_set<std::string> actors_;
    std::unordered_set<std::string> lanes_;
};

// 拼 r: 参数化请求串。坐标由调用方保证 0..511。
std::string r_cell(int tick, std::string_view kind, std::string_view actor,
                   int x, int y);
std::string r_target(int tick, std::string_view kind, std::string_view actor,
                     std::string_view target);
std::string r_actor(int tick, std::string_view kind, std::string_view actor);

}  // namespace rs
