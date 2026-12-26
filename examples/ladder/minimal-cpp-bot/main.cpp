// minimal-cpp-bot：RA Arena C++ 选手 bot 最小可运行示例。
//
// 示例策略
//   1. 开局展开基地车（deploy）
//   2. 放置就绪建筑（place）
//   3. 按建造序列补建筑（电厂→矿场→兵营→重工→雷达；低电时优先电厂）
//   4. 持续生产战斗单位（vehicle / infantry 各一条生产线）
//   5. 攻击视野内可见敌军（attack）
//
// 从 arena.toml 的 observation、actions 和 messages 查阅字段、动作和限制。
// ra_arena_bot.hpp 提供 Value 访问器和 run 主循环。
// 候选和对象别名只在当前步使用。返回前检查订单总数、执行者和生产类别。

#include "ra_arena_bot.hpp"

#include <string>
#include <string_view>
#include <unordered_set>
#include <vector>

namespace {

using ra_arena::Value;

// ---------------------------------------------------------------------------
// 小工具
// ---------------------------------------------------------------------------

bool ends_with(std::string_view s, std::string_view suffix) {
    return s.size() >= suffix.size() && s.substr(s.size() - suffix.size()) == suffix;
}

// 该类型是否已在生产队列（building/paused/ready/queued 均算）。
bool is_queued_or_ready(const std::vector<Value>& prod, std::string_view type) {
    for (const Value& p : prod)
        if (p["type"].string() == type) return true;
    return false;
}

// 矿车类型（盟军 CMIN / 苏联 HARV / 尤里 SMIN 奴隶矿场）。
bool is_harvester(std::string_view type) {
    return type == "CMIN" || type == "HARV" || type == "SMIN";
}
// 基地车类型。
bool is_mcv(std::string_view type) {
    return type == "AMCV" || type == "SMCV" || type == "PCV";
}
// 不在"战斗单位"候补里的类型：基地车、矿车（IFV/防空履带车等防空载具
// 仍然视作可出战单位）。
bool is_noncombat_vehicle(std::string_view type) {
    return is_mcv(type) || is_harvester(type);
}
bool is_noncombat_infantry(std::string_view type) {
    return type == "ENGINEER" || type == "SPY";
}

// ---------------------------------------------------------------------------
// 本步指令收集器：去重单位 / 生产线 / 步数上限
// ---------------------------------------------------------------------------

struct OrderBook {
    std::vector<std::string> orders;
    std::unordered_set<std::string> used;        // 已收令的本方对象别名
    std::unordered_set<std::string> used_lane;   // 已收生产控制令的类别
    long long cap = 128;

    bool push(const Value& act, const char* unit_field = "unit", const char* lane_field = nullptr) {
        std::string unit;
        if (unit_field) unit = std::string(act[unit_field].string());
        std::string lane;
        if (lane_field) lane = std::string(act[lane_field].string());
        return push_id(std::string(act["id"].string()), unit, lane);
    }

    bool push_id(std::string id, const std::string& unit, const std::string& lane) {
        if (static_cast<long long>(orders.size()) >= cap) return false;
        if (!unit.empty() && used.count(unit)) return false;
        if (!lane.empty() && used_lane.count(lane)) return false;
        if (id.empty()) return false;
        orders.push_back(std::move(id));
        if (!unit.empty()) used.insert(unit);
        if (!lane.empty()) used_lane.insert(lane);
        return true;
    }
};

// ---------------------------------------------------------------------------
// 建造序列：按建筑"类别后缀"解析，阵营无关。
// 前缀：盟军 GA* / 苏联 NA* / 尤里 YA*。
// 建造序列：电厂→矿场→兵营→重工→雷达。
// 尤里雷达是 NAPSIS（例外表）；盟军 GAAIRC、苏联 NARADR 匹配 "*AIRC"/"*ADR"。
bool is_radar_type(std::string_view t) {
    return ends_with(t, "AIRC") || ends_with(t, "ADR") || t == "NAPSIS";
}
bool is_power(std::string_view t)  { return ends_with(t, "POWR"); }
bool is_refinery(std::string_view t) { return ends_with(t, "REFN"); }
bool is_barracks(std::string_view t) { return ends_with(t, "PILE") || ends_with(t, "HAND") || t == "YABRCK"; }
bool is_war_factory(std::string_view t) { return ends_with(t, "WEAP"); }

// 该类建筑是否已存在（按建筑类别名判定，跨阵营）。
int count_kind(const std::vector<Value>& buildings,
               bool (*pred)(std::string_view)) {
    int n = 0;
    for (const Value& b : buildings)
        if (pred(b["type"].string())) ++n;
    return n;
}
bool any_kind(const std::vector<Value>& buildings, bool (*pred)(std::string_view)) {
    return count_kind(buildings, pred) > 0;
}
bool queued_kind(const std::vector<Value>& prod, bool (*pred)(std::string_view)) {
    for (const Value& p : prod)
        if (pred(p["type"].string())) return true;
    return false;
}

// 决定本步想要的建筑：低电→电厂；否则按 矿场→兵营→重工→雷达 序列；
// 全有则补第二个矿场（地块图经济优先）。
using BPred = bool (*)(std::string_view);

std::pair<std::string_view, BPred> choose_building(
    const std::vector<Value>& buildings, const std::vector<Value>& prod, const Value& eco) {
    long long out = eco["powerOutput"].integer(0);
    long long drain = eco["powerDrain"].integer(0);
    bool low_power = !eco.is_null() && out < drain + 50;
    if (low_power && !queued_kind(prod, is_power))
        return {"power", is_power};
    static constexpr BPred order[] = {is_refinery, is_barracks, is_war_factory, is_radar_type};
    for (BPred pred : order)
        if (!any_kind(buildings, pred) && !queued_kind(prod, pred)) return {"seq", pred};
    // 序列齐全后再补一座矿场提高经济吞吐。
    if (count_kind(buildings, is_refinery) < 2 && !queued_kind(prod, is_refinery))
        return {"refn2", is_refinery};
    return {{}, nullptr};
}

// ---------------------------------------------------------------------------
// 决策主函数：最小规则闭环
// ---------------------------------------------------------------------------

std::vector<std::string> decide(const Value& view) {
    OrderBook book;
    book.cap = view["maxOrdersPerStep"].integer(128);
    if (book.cap < 1) book.cap = 1;

    const std::vector<Value>& actions = view["actions"].array();
    const std::vector<Value>& buildings = view["buildings"].array();
    const std::vector<Value>& units = view["units"].array();
    const std::vector<Value>& prod = view["production"].array();
    const Value& eco = view["economy"];

    // 1. 部署基地车（MCV）。
    for (const Value& act : actions)
        if (act["kind"].string() == "deploy") book.push(act);

    // 2. 放置已就绪建筑（place 候选自带校验过的 type/x/y）。
    for (const Value& act : actions)
        if (act["kind"].string() == "place") book.push(act, nullptr, "category");

    // 候选预算用尽时，再查就绪产品的补充格。以地图中心为圆心覆盖整个 512 × 512 范围。
    for (const Value& q : prod) {
        if (q["state"].string() != "ready") continue;
        std::string lane(q["category"].string());
        if ((lane != "building" && lane != "defense") || book.used_lane.count(lane)) continue;
        auto page = ra_arena::find_placeable(view, q["type"].string(), 256, 256, 363 * 256, 0, 1);
        if (!page.cells.empty()) book.push_id(page.cells.front().id, {}, lane);
    }

    // 3. 建筑生产：低电补电厂，否则按建造序列。
    //    building 生产线每步至多一令。
    if (auto [tag, pred] = choose_building(buildings, prod, eco); pred) {
        (void)tag;   // tag 仅用于阅读与调试
        for (const Value& act : actions) {
            if (act["kind"].string() != "produce") continue;
            if (act["category"].string() != "building") continue;
            if (pred(act["type"].string())) {
                book.push(act, nullptr, "category");
                break;
            }
        }
    }

    // 4. 战斗单位持续生产：vehicle 与 infantry 各一条生产线。
    //    先保矿车数量 >= 1（避免矿车被打光后经济停摆），再按顺序出
    //    第一个非支援载具 / 第一个非支援步兵。若该型号已排队则跳步
    //    （queued>0 时不再叠加），靠 is_queued_or_ready 防重。
    const bool have_refinery = any_kind(buildings, is_refinery);
    const int harvesters = [&] {
        int n = 0;
        for (const Value& u : units)
            if (is_harvester(u["type"].string())) ++n;
        return n;
    }();

    for (const char* lane : {"vehicle", "infantry"}) {
        if (book.used_lane.count(lane)) continue;   // 本步已下过该类生产令
        std::string want;
        for (const Value& act : actions) {
            if (act["kind"].string() != "produce") continue;
            if (act["category"].string() != lane) continue;
            std::string_view type = act["type"].string();
            if (is_mcv(type)) continue;
            if (std::string_view(lane) == "vehicle") {
                if (have_refinery && harvesters < 1) {
                    if (is_harvester(type)) { want = std::string(type); break; }
                } else if (!is_noncombat_vehicle(type)) {
                    want = std::string(type);
                    break;
                }
            } else {
                if (!is_noncombat_infantry(type)) {
                    want = std::string(type);
                    break;
                }
            }
        }
        if (want.empty() || is_queued_or_ready(prod, want)) continue;
        for (const Value& act : actions) {
            if (act["kind"].string() == "produce" &&
                act["type"].string() == want) {
                book.push(act, nullptr, "category");
                break;
            }
        }
    }

    // 5. 交战：对所有 attack 候选下令（同单位已收令自动跳过）。
    for (const Value& act : actions)
        if (act["kind"].string() == "attack") book.push(act);

    return book.orders;
}

}  // namespace

int main() {
    // run 内部完成握手与校验，协议/运行错误已回 error 行并返回 2；
    // stdin EOF 返回 0。直接用其返回值作为进程退出码。
    ra_arena::MatchCache cache;
    return ra_arena::run(decide, ra_arena::Options::all(cache, "minimal-cpp-bot", "0.1.0"));
}
