// cpp-mlp-bot：C++20 小型 MLP 决策样例（样例性质，未训练，未测增益）。
//
// 与 examples/ladder/minimal-cpp-bot 相同的游戏规则闭环：
//   deploy（开基地）→ place（放建筑）→ produce（补建筑与出战斗单位）→
//   attack（交战）。差别在于"候选打分"：本 bot 用一个小型全连接网络
//   （16 -> 24 -> 1，tanh）对每条候选动作打分，把"选择哪条 produce/
//   attack/move 候选"从硬编码建造序列换成可学习的打分函数。
//
// ⚠ 权重是 constexpr 确定性伪随机初始化（见 Weights 下的说明），
//   **从未在任何对局数据上训练，也未做对抗增益测试**。它只是一个
//   "可运行、可消融"的骨架：把 USE_MLP 置 false 可对照回退到
//   与 minimal-cpp-bot 相同的手工优先级规则（见 fallback_score）。
//
// 约束与 minimal-cpp-bot 相同：单步 <= maxOrdersPerStep、每单位/每生产
// 线每步一令、动作 id 不跨步复用。观测字段见 docs/bot-protocol.md。
//
// ra_arena_bot.hpp 来自中心 SDK（examples/cpp-sdk/，构建时经 include
// path 注入）。编译：C++20（constexpr 函数、std::string_view）。
//   cl /std:c++20 /O2 main.cpp        （MSVC）
//   g++ -std=c++20 -O2 main.cpp       （GCC/Clang）

#include "ra_arena_bot.hpp"

#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_set>
#include <vector>

namespace {

using ra_arena::Value;

// ===========================================================================
// 1) 开关：USE_MLP=false 时整网短路，打分完全走 fallback 规则（消融对照）
// ===========================================================================

constexpr bool USE_MLP = true;

// ===========================================================================
// 2) MLP：16 -> 24 -> 1，tanh。权重全部 constexpr。
//
//    生成方式（可复现）：w = ((h(...) % 1024) / 1024) - 0.5，
//    h 是 pseudo_weight/pseudo_bias 里的整数哈希；权重在编译期求值。
//    这些权重 **没有** 任何训练信号，仅保证网络是确定性的非线性函数；
//    真实使用时请用训练产物替换并删除本注释。
// ===========================================================================

constexpr std::size_t N_IN = 16;
constexpr std::size_t N_HID = 24;

// 确定性伪随机权重（非训练产物）。值域 [-0.5, 0.5)。
constexpr float pseudo_weight(std::size_t j, std::size_t i) {
    std::uint32_t h = static_cast<std::uint32_t>(j) * 2654435761u
                    + static_cast<std::uint32_t>(i) * 40503u + 0x9e3779b9u;
    h ^= h >> 15; h *= 2246822519u; h ^= h >> 13;
    return (static_cast<float>(h % 1024) / 1024.0f) - 0.5f;
}
constexpr float pseudo_bias(std::size_t j) {
    std::uint32_t h = static_cast<std::uint32_t>(j) * 668265263u + 1013904223u;
    h ^= h >> 15; h *= 2246822519u; h ^= h >> 13;
    return (static_cast<float>(h % 256) / 1024.0f) - 0.125f;
}
constexpr float out_weight(std::size_t j) { return pseudo_weight(j, N_IN); }
constexpr float out_bias() { return pseudo_bias(777); }

// hidden[i] = tanh(bias_h[i] + sum_j w[i][j] * in[j])
// out       = tanh(bias_o + sum_i wo[i] * hidden[i])   ∈ (-1, 1)
double mlp_score(const std::array<double, N_IN>& x) {
    std::array<double, N_HID> h{};
    for (std::size_t i = 0; i < N_HID; ++i) {
        double s = static_cast<double>(pseudo_bias(i));
        for (std::size_t j = 0; j < N_IN; ++j)
            s += static_cast<double>(pseudo_weight(i, j)) * x[j];
        h[i] = std::tanh(s);
    }
    double s = static_cast<double>(out_bias());
    for (std::size_t i = 0; i < N_HID; ++i)
        s += static_cast<double>(out_weight(i)) * h[i];
    return std::tanh(s);
}

// ===========================================================================
// 3) 特征向量构造（16 维）
//    [0]   kind=produce
//    [1]   kind=attack
//    [2]   kind=move / deploy / place（其他）
//    [3]   category=building（produce 时）
//    [4]   category=vehicle 或对象为载具
//    [5]   category=infantry 或对象为步兵
//    [6]   credits/20000，截断 [0,1]
//    [7]   低电标志（powerOutput < powerDrain）
//    [8]   候选 type 的组序号 hash/256（弱型别特征）
//    [9]   己方建筑数/64，截断 [0,1]
//    [10]  己方单位数/128，截断 [0,1]
//    [11]  可见敌数/64，截断 [0,1]
//    [12]  动作/对象 x 距 rally 归一化（/512）
//    [13]  动作/对象 y 距 rally 归一化（/512）
//    [14]  对象 health%/100（无则 1）
//    [15]  偏置常数 1
// ===========================================================================

float clamp01(float v) { return v < 0.f ? 0.f : (v > 1.f ? 1.f : v); }

struct Obs {
    const std::vector<Value>& buildings;
    const std::vector<Value>& units;
    const std::vector<Value>& enemies;
    const std::vector<Value>& prod;
    float credits = 0.f;
    bool low_power = false;
    float rally_x = 0.f, rally_y = 0.f;

    explicit Obs(const Value& view)
        : buildings(view["buildings"].array()),
          units(view["units"].array()),
          enemies(view["enemies"].array()),
          prod(view["production"].array()) {
        const Value& eco = view["economy"];
        credits = static_cast<float>(eco["credits"].integer(0));
        low_power = eco["powerOutput"].integer(0) < eco["powerDrain"].integer(0);
        const Value& rally = view["rally"];
        rally_x = static_cast<float>(rally[0].integer(0));
        rally_y = static_cast<float>(rally[1].integer(0));
    }
};

// 弱型别特征：把规则 ID 哈希成一个可复现的组号。
float type_group(std::string_view t) {
    std::uint32_t h = 2166136261u;
    for (char c : t) { h ^= static_cast<std::uint8_t>(c); h *= 16777619u; }
    return static_cast<float>(h % 256) / 256.0f;
}

std::array<double, N_IN> features(const Obs& o, const Value& act) {
    std::array<double, N_IN> x{};
    std::string_view kind = act["kind"].string();
    std::string_view cat = act["category"].string();
    std::string_view type = act["type"].string();
    x[0] = (kind == "produce") ? 1.0 : 0.0;
    x[1] = (kind == "attack") ? 1.0 : 0.0;
    x[2] = (kind == "move" || kind == "deploy" || kind == "place") ? 1.0 : 0.0;
    x[3] = (cat == "building") ? 1.0 : 0.0;
    x[4] = (cat == "vehicle" || cat == "aircraft" || cat == "naval") ? 1.0 : 0.0;
    x[5] = (cat == "infantry") ? 1.0 : 0.0;
    x[6] = clamp01(o.credits / 20000.f);
    x[7] = o.low_power ? 1.0 : 0.0;
    x[8] = type_group(type);
    x[9] = clamp01(static_cast<float>(o.buildings.size()) / 64.f);
    x[10] = clamp01(static_cast<float>(o.units.size()) / 128.f);
    x[11] = clamp01(static_cast<float>(o.enemies.size()) / 64.f);
    x[12] = clamp01(std::fabs(static_cast<float>(act["x"].integer(0)) - o.rally_x) / 512.f);
    x[13] = clamp01(std::fabs(static_cast<float>(act["y"].integer(0)) - o.rally_y) / 512.f);
    x[14] = act["health"].is_null() ? 1.0 : clamp01(static_cast<float>(act["health"].integer(100)) / 100.f);
    x[15] = 1.0;
    return x;
}

// ===========================================================================
// 4) 规则闭环骨架（与 minimal-cpp-bot 相同）：deploy/place/produce/attack
// ===========================================================================

bool ends_with(std::string_view s, std::string_view suffix) {
    return s.size() >= suffix.size() && s.substr(s.size() - suffix.size()) == suffix;
}
bool is_mcv(std::string_view t) { return t == "AMCV" || t == "SMCV" || t == "PCV"; }
bool is_harvester(std::string_view t) { return t == "CMIN" || t == "HARV" || t == "SMIN"; }
bool is_noncombat_vehicle(std::string_view t) { return is_mcv(t) || is_harvester(t); }
bool is_noncombat_infantry(std::string_view t) { return t == "ENGINEER" || t == "SPY"; }
bool is_power(std::string_view t) { return ends_with(t, "POWR"); }
bool is_refinery(std::string_view t) { return ends_with(t, "REFN"); }
bool is_barracks(std::string_view t) {
    return ends_with(t, "PILE") || ends_with(t, "HAND") || t == "YABRCK";
}
bool is_war_factory(std::string_view t) { return ends_with(t, "WEAP"); }
bool is_radar(std::string_view t) {
    return ends_with(t, "AIRC") || ends_with(t, "ADR") || t == "NAPSIS";
}
using BPred = bool (*)(std::string_view);

bool any_kind(const std::vector<Value>& b, BPred p) {
    for (const Value& o : b) if (p(o["type"].string())) return true;
    return false;
}
int count_kind(const std::vector<Value>& b, BPred p) {
    int n = 0;
    for (const Value& o : b) if (p(o["type"].string())) ++n;
    return n;
}
bool queued_kind(const std::vector<Value>& prod, BPred p) {
    for (const Value& q : prod) if (p(q["type"].string())) return true;
    return false;
}
bool is_queued_or_ready(const std::vector<Value>& prod, std::string_view type) {
    for (const Value& p : prod)
        if (p["type"].string() == type) return true;
    return false;
}

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used;
    std::unordered_set<std::string> used_lane;
    long long cap = 128;
    bool push(const Value& act, const char* unit_field = "unit",
              const char* lane_field = nullptr) {
        if (static_cast<long long>(orders.size()) >= cap) return false;
        std::string unit = unit_field ? std::string(act[unit_field].string()) : std::string{};
        std::string lane = lane_field ? std::string(act[lane_field].string()) : std::string{};
        if (!unit.empty() && used.count(unit)) return false;
        if (!lane.empty() && used_lane.count(lane)) return false;
        std::string id{act["id"].string()};
        if (id.empty()) return false;
        orders.push_back(std::move(id));
        if (!unit.empty()) used.insert(unit);
        if (!lane.empty()) used_lane.insert(lane);
        return true;
    }
};

// ---------------------------------------------------------------------------
// 打分接口：MLP 或消融回退。
// produce(building)：fallback 用 minimal 的建造序列（低电电厂→矿→兵→重→雷达→
//   第二矿场），MLP 直接把候选丢给网络。
// produce(unit/infantry)：fallback 优先级 = 矿车保底 > 第一个战斗型 > 其他；
//   MLP 直接用网络分。
// attack：fallback 总是接；MLP 用网络分，阈值 0.0 才接。
// ---------------------------------------------------------------------------

// fallback 打分：与 minimal-cpp-bot 相同的手工规则。
double score_produce_building_fallback(const Obs& o, const Value& act) {
    std::string_view type = act["type"].string();
    if (o.low_power && is_power(type)) return 3.0;
    static constexpr BPred order[] = {is_refinery, is_barracks, is_war_factory, is_radar};
    for (int i = 0; i < 4; ++i)
        if (order[i](type) && !any_kind(o.buildings, order[i]) &&
            !queued_kind(o.prod, order[i]))
            return 2.0 - 0.1 * i;
    if (is_refinery(type) && count_kind(o.buildings, is_refinery) < 2 &&
        !queued_kind(o.prod, is_refinery))
        return 1.0;
    return -1.0;
}
double score_produce_unit_fallback(const Obs& o, const Value& act) {
    std::string_view type = act["type"].string();
    std::string_view cat = act["category"].string();
    if (is_mcv(type)) return -1.0;
    bool want_harv = any_kind(o.buildings, is_refinery) &&
                     [&] {
                         int h = 0;
                         for (const Value& u : o.units)
                             if (is_harvester(u["type"].string())) ++h;
                         return h < 1;
                     }();
    if (cat == "vehicle")
        return want_harv ? (is_harvester(type) ? 2.0 : -1.0)
                         : (is_noncombat_vehicle(type) ? -1.0 : 1.0);
    if (cat == "infantry")
        return is_noncombat_infantry(type) ? -1.0 : 1.0;
    return -1.0;
}

// MLP 打分（USE_MLP=true 时使用）。
double score_produce_building(const Obs& o, const Value& act) {
    std::string_view type = act["type"].string();
    // 训练前为防止网络无限爆建筑，仍加一条工程约束：同类建筑存活+排队 <= 3。
    for (BPred p : {is_power, is_refinery, is_barracks, is_war_factory, is_radar})
        if (p(type) && count_kind(o.buildings, p) + (queued_kind(o.prod, p) ? 1 : 0) >= 3)
            return -1.0;
    return mlp_score(features(o, act));
}
double score_produce_unit(const Obs& o, const Value& act) {
    if (is_mcv(act["type"].string())) return -1.0;   // 不重复展开
    return mlp_score(features(o, act));
}

double score_attack(const Obs& o, const Value& act) {
    if (!USE_MLP) return 1.0;        // fallback：见敌就打
    return mlp_score(features(o, act));
}

// 生产兜底：未训练的 MLP 可能对全部候选给负分而"什么都不造"，把
// 基地晾死。约定：MLP 若无候选 > 0，则该生产线退回 fallback 打分
// （fallback 里合法候选都返回 >0 的分）。USE_MLP=false 时本函数
// 直接等价于 fallback 选择。
//
// 返回 nullopt 表示本步不下生产令；否则返回来源（0=MLP,1=fallback,2=保底）。
std::optional<std::size_t> choose_produce(
    const Obs& o, const std::vector<Value>& actions,
    std::string_view lane,
    std::string& chosen_id, std::string& chosen_type,
    double (*mlp_fn)(const Obs&, const Value&),
    double (*fb_fn)(const Obs&, const Value&)) {
    auto pick = [&](double (*fn)(const Obs&, const Value&), double thr) -> bool {
        const Value* best = nullptr;
        double best_s = thr;
        for (const Value& act : actions) {
            if (act["kind"].string() != "produce" ||
                act["category"].string() != lane)
                continue;
            std::string_view t = act["type"].string();
            if (is_queued_or_ready(o.prod, t)) continue;
            double s = fn(o, act);
            if (s > best_s) { best_s = s; best = &act; }
        }
        if (!best) return false;
        chosen_id = std::string((*best)["id"].string());
        chosen_type = std::string((*best)["type"].string());
        return true;
    };
    if constexpr (USE_MLP) {
        if (pick(mlp_fn, 0.0)) return 0;
        // 兜底一：MLP 全负时退回规则选择（避免开局难产）。
        if (pick(fb_fn, 0.0)) return 1;
        // 兜底二：规则也不给分时，只要候选里有任何可产出的非 MCV
        // 类型就产第一个（防御性保底，正常情况下不会到达）。
        for (const Value& act : actions) {
            if (act["kind"].string() != "produce" ||
                act["category"].string() != lane)
                continue;
            std::string_view t = act["type"].string();
            if (is_mcv(t) || is_queued_or_ready(o.prod, t)) continue;
            chosen_id = std::string(act["id"].string());
            chosen_type = std::string(t);
            return 2;
        }
        return std::nullopt;
    } else {
        if (pick(fb_fn, 0.0)) return 1;
        return std::nullopt;
    }
}

// ===========================================================================
// 5) 主决策：deploy -> place -> produce(building/vehicle/infantry) -> attack
// ===========================================================================

std::vector<std::string> decide(const Value& view) {
    OrderBook book;
    book.cap = view["maxOrdersPerStep"].integer(128);
    if (book.cap < 1) book.cap = 1;
    const Obs o(view);
    const std::vector<Value>& actions = view["actions"].array();

    // 1. 部署基地车
    for (const Value& act : actions)
        if (act["kind"].string() == "deploy") book.push(act);

    // 2. 放置就绪建筑
    for (const Value& act : actions)
        if (act["kind"].string() == "place") book.push(act, nullptr, nullptr);

    // 3. 建筑生产：每类生产令一令；MLP 无正分时逐级退回规则/保底。
    {
        std::string id, type;
        if (choose_produce(o, actions, "building", id, type,
                           score_produce_building, score_produce_building_fallback)) {
            // find the chosen act again to keep OrderBook dedup by category
            for (const Value& act : actions)
                if (act["id"].string() == id) { book.push(act, nullptr, "category"); break; }
        }
    }

    // 4. 单位生产：vehicle / infantry 各一条线。
    for (const char* lane : {"vehicle", "infantry"}) {
        if (book.used_lane.count(lane)) continue;
        std::string id, type;
        if (!choose_produce(o, actions, lane, id, type,
                            score_produce_unit, score_produce_unit_fallback))
            continue;
        for (const Value& act : actions)
            if (act["id"].string() == id) { book.push(act, nullptr, "category"); break; }
    }

    // 5. 交战：attack 候选按打分过滤（阈值 0），同单位去重由 OrderBook 保证。
    for (const Value& act : actions)
        if (act["kind"].string() == "attack" && score_attack(o, act) > 0.0)
            book.push(act);

    return book.orders;
}

}  // namespace

int main() {
    // run 内部完成握手与校验，协议/运行错误已回 error 行并返回 2；
    // stdin EOF 返回 0。直接用其返回值作为进程退出码。
    return ra_arena::run(decide, {"cpp-mlp-bot", "0.1.0"});
}
