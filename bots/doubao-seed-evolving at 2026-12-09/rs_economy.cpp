// rs_economy.cpp —— 展开、放置、建造序列、生产线编排与建筑维修。
#include "rs_brain.h"

#include <algorithm>
#include <limits>

namespace rs {
namespace {

// 现存 + 队列中的同类建筑数量
bool exists_or_queued(const Brain& br, std::string_view type) {
    if (br.count_building(type) > 0) return true;
    return br.queued(type);
}

// 从本步候选里找一条 produce（lane 去重由 OrderBook 保证）。
const Action* find_produce(const Brain& br, std::string_view lane,
                           std::string_view type) {
    for (const Action& a : br.actions) {
        if (a.kind != "produce" || a.category != lane) continue;
        if (a.type == type) return &a;
    }
    return nullptr;
}

// 资金门槛：造价表为近似值，保留 0.55 倍余量，避免下出引擎无法启动的单。
bool affordable(const Brain& br, std::string_view type, double factor = 0.45) {
    if (!br.eco.present) return true;  // 无经济字段时交给引擎校验
    return br.eco.credits >=
           static_cast<int>(soviet_cost(type) * factor);
}

}  // namespace

// ---------------------------------------------------------------- 展开与放置

void Brain::order_deploy_and_place(OrderBook& book) {
    // 1. 基地车展开（最高优先）
    for (const Action& a : actions) {
        if (a.kind == "deploy") {
            if (book.push_action(a)) mcv_deploy_ordered = true;
            break;
        }
    }

    // 1b. 出生格不满足 3×3 展开边界时（如冰图）引擎永不提供 deploy，
    //     指挥 MCV 朝公开集结点（可玩区域）逐步挪车，直到出现合法展开格。
    bool has_cy = false;
    for (const OwnBuilding& b : buildings)
        if (is_construction_yard(b.type)) has_cy = true;
    if (!has_cy) {
        const OwnUnit* mcv = nullptr;
        for (const OwnUnit& u : units)
            if (is_mcv(u.type)) {
                mcv = &u;
                break;
            }
        // 已下过展开令就静候动画完成，绝不再挪车（会取消部署）
        if (mcv != nullptr && !mcv_deploy_ordered &&
            find_action("deploy", mcv->id) == nullptr) {
            auto last = last_order.find(mcv->id);
            if (last == last_order.end() || tick - last->second >= 2) {
                // 前沿探索：访问次数越少的格优先级越高，把 MCV 推向未探索
                // 区域以找到离岛通路；同次数下朝集结点方向取 tie-break。
                auto& visits = mcv_visited;
                visits[cell_key(mcv->pos.x, mcv->pos.y)]++;
                const Action* best = nullptr;
                int best_score = INT32_MAX;
                for (const Action& a : actions) {
                    if (a.kind != "move" || a.unit != mcv->id ||
                        !a.has_xy)
                        continue;
                    const int n = visits[cell_key(a.pos.x, a.pos.y)];
                    const int score = n * 100000 + dist2(a.pos, rally);
                    if (score < best_score) {
                        best_score = score;
                        best = &a;
                    }
                }
                if (best != nullptr && book.push_action(*best))
                    last_order[mcv->id] = tick;
            }
        }
    }

    // 2. 放置就绪建筑：候选均为引擎校验过的合法格，按战略锚点择优，每步只放一个。
    std::vector<const Action*> places;
    for (const Action& a : actions)
        if (a.kind == "place") places.push_back(&a);
    if (places.empty()) return;

    Vec anchor = base_center_set ? base_center : spawn;
    if (!places.empty() && is_refinery(places.front()->type) && !ore.empty()) {
        // 首座矿场贴最近矿点；后续矿场优先覆盖远离已有矿场的矿点，分散矿车流
        const Vec from = base_center_set ? base_center : spawn;
        bool has_ref = false;
        for (const OwnBuilding& b : buildings)
            if (is_refinery(b.type)) has_ref = true;
        if (!has_ref) {
            anchor = nearest_ore(from);
        } else {
            int best_metric = INT32_MIN;
            for (const auto& [key, cell] : ore) {
                if (dist2(cell.pos, from) > 45 * 45) continue;
                int gap = INT32_MAX;
                for (const OwnBuilding& b : buildings) {
                    if (!is_refinery(b.type)) continue;
                    gap = std::min(gap, dist2(cell.pos, b.pos));
                }
                // 远离敌方出生点方向，避免把矿场开到对手脸上被拆
                int metric = gap - dist2(cell.pos, from) / 4;
                if (enemy_spawn != Vec{})
                    metric -= dist2(cell.pos, enemy_spawn) / 8;
                if (metric > best_metric) {
                    best_metric = metric;
                    anchor = cell.pos;
                }
            }
        }
    }
    const bool placing_refinery = is_refinery(places.front()->type);
    const Action* best = nullptr;
    int best_score = std::numeric_limits<int>::max();
    for (const Action* a : places) {
        if (!a->has_xy) continue;
        int score = dist2(a->pos, anchor);
        // 局部建筑密度：偏好开阔格，避免把基地堆成死胡同
        int density = 0;
        for (const OwnBuilding& b : buildings)
            if (dist2(a->pos, b.pos) <= 3 * 3) ++density;
        score += density * 30;
        // 离建造厂过远的格子降权，保持基地紧凑
        if (base_center_set && dist2(a->pos, base_center) > 30 * 30)
            score += 100000;
        if (placing_refinery) {
            // 矿场必须与建造厂保持距离且四周开阔，否则矿车对接坪会被封死
            for (const OwnBuilding& b : buildings) {
                if (is_construction_yard(b.type) &&
                    dist2(a->pos, b.pos) < 5 * 5)
                    score += 150000;
                if (dist2(a->pos, b.pos) <= 3 * 3) score += 80000;
            }
        } else {
            // 非矿场建筑硬隔离矿场 4 格对接区
            for (const OwnBuilding& b : buildings) {
                if (is_refinery(b.type) && dist2(a->pos, b.pos) <= 4 * 4) {
                    score += 200000;
                    break;
                }
            }
        }
        if (score < best_score) {
            best_score = score;
            best = a;
        }
    }
    if (best == nullptr) best = places.front();
    book.push_place(*best);
}

// ---------------------------------------------------------------- 建筑线

namespace {

std::string choose_building(Brain& br) {
    const bool power_low =
        br.eco.present &&
        br.eco.power_out < br.eco.power_drain + 60;

    const int n_pow = br.count_building("NAPOWR") + (br.queued("NAPOWR") ? 1 : 0);
    const int n_ref = br.count_building_kind(is_refinery) +
                      (br.queued("NAREFN") ? 1 : 0);
    const int n_bar = br.count_building_kind(is_barracks) +
                      (br.queued("NAHAND") ? 1 : 0);
    const int n_wf = br.count_building_kind(is_war_factory) +
                     (br.queued("NAWEAP") ? 1 : 0);
    const int n_radar = br.count_building_kind(is_radar) +
                        (br.queued("NARADR") ? 1 : 0);
    const int n_lab = br.count_building_kind(is_battle_lab) +
                      (br.queued("NATECH") ? 1 : 0);
    const int n_dept = br.count_building_kind(is_repair_depot) +
                       (br.queued("NADEPT") ? 1 : 0);

    // 缺电且没有在建电厂 → 立刻补电
    if (power_low && n_pow == 0) return "NAPOWR";

    // 主干序列：电厂 → 兵营 → 矿场 → 重工 → 二矿 → 雷达
    // 兵营紧随电厂：先出军犬/地堡挡住工程师 Rush，再开经济
    if (n_pow == 0) return "NAPOWR";
    if (n_bar == 0) return "NAHAND";
    if (n_ref == 0) return "NAREFN";
    if (n_wf == 0) return "NAWEAP";
    // 矿场被拆到不足两座 → 重工落地后最高优先重建，防止经济断流
    if (n_ref < 2) return "NAREFN";
    if (n_radar == 0) return "NARADR";

    // 主干成型后的运营补全
    if (power_low && n_pow < 5) return "NAPOWR";

    const int tanks = br.count_unit("HTNK") + br.count_unit("TTNK") +
                      br.count_unit("APOC");
    // 第三矿场：3 辆坦克稳住前线后再开，平衡前线产能与经济扩张
    // （矿车保持 1:1 防对接死锁）
    if (n_ref < 3 && tanks >= 3 && affordable(br, "NAREFN", 0.5))
        return "NAREFN";
    // 作战实验室：3 辆坦克稳住前线、进入中期即升，解锁基洛夫破局
    if (n_lab == 0 && tanks >= 3 && br.tick > 700) return "NATECH";

    if (n_lab >= 1) {
        // 超武开关开启时，经济允许就上铁幕/核弹
        if (br.superweapons_enabled &&
            !exists_or_queued(br, "NAIRON") &&
            affordable(br, "NAIRON", 0.8))
            return "NAIRON";
        if (br.superweapons_enabled &&
            br.count_building("NAIRON") > 0 &&
            !exists_or_queued(br, "NAMISL") &&
            affordable(br, "NAMISL", 0.8))
            return "NAMISL";

        if (n_ref < 3 && affordable(br, "NAREFN", 0.8)) return "NAREFN";
        // 维修厂仅在余钱充足时补一辆，不挤占前线产能
        if (n_dept == 0 && br.eco.credits > 2500) return "NADEPT";
    }

    // 持续缺电兜底
    if (power_low) return "NAPOWR";
    return {};
}

std::string choose_defense(const Brain& br) {
    const bool has_bar = br.count_building_kind(is_barracks) > 0;
    const bool has_radar = br.count_building_kind(is_radar) > 0;
    const int n_bunker = br.count_building("NABNKR") +
                         (br.queued("NABNKR") ? 1 : 0);
    const int n_sentry = br.count_building("NALASR") +
                         (br.queued("NALASR") ? 1 : 0);
    const int n_flak = br.count_building("NAFLAK") +
                       (br.queued("NAFLAK") ? 1 : 0);
    const int n_tesla = br.count_building("TESLA") +
                        (br.queued("TESLA") ? 1 : 0);

    // 基地附近是否有敌情压力
    bool inf_pressure = false;
    bool veh_pressure = false;
    for (const Contact& e : br.enemies) {
        if (dist2(e.pos, br.base_center) > 22 * 22) continue;
        if (e.category == "infantry") inf_pressure = true;
        if (e.category == "vehicle" && !is_harvester(e.type))
            veh_pressure = true;
    }

    if (br.air_threat_seen && has_radar && n_flak < 2 &&
        affordable(br, "NAFLAK", 0.7))
        return "NAFLAK";
    // 雷达后主动立线圈保底，遇载具压力补到三座，撑过后期高科技冲锋
    if (has_radar && (veh_pressure || n_tesla < 1) && n_tesla < 3 &&
        affordable(br, "TESLA", 0.7))
        return "TESLA";
    // 兵营落地即前置一座战斗地堡（反工程师/步兵 Rush 的核心保险）
    if (has_bar && n_bunker < 1 && affordable(br, "NABNKR", 0.7))
        return "NABNKR";
    if (inf_pressure && has_bar && n_sentry < 1 &&
        affordable(br, "NALASR", 0.7))
        return "NALASR";
    if ((veh_pressure || inf_pressure) && has_bar && n_bunker < 1 &&
        affordable(br, "NABNKR", 0.7))
        return "NABNKR";
    return {};
}

std::string choose_infantry(const Brain& br) {
    auto ever = [&](std::string_view t) {
        auto it = br.ever_built.find(std::string(t));
        int n = it == br.ever_built.end() ? 0 : it->second;
        return n + (br.queued(t) ? 1 : 0);
    };
    const bool has_wf = br.count_building_kind(is_war_factory) > 0;
    const int owned_derricks = br.count_building("CAOILD");

    // 军犬终身最多 2 条：侦察 + 替补，战损不续，避免送兵磨坊
    if (ever("DOG") < 2) return "DOG";

    // 发现未被占领的油井且在合理航程内 → 一名工程师（仅一次）
    if (ever("SENGINEER") < 1 && owned_derricks == 0) {
        for (const NeutralMem& m : br.neutral_mem) {
            if (m.type != "CAOILD" || m.captured_by_enemy) continue;
            if (dist2(m.pos, br.base_center) <= 45 * 45)
                return "SENGINEER";
        }
    }

    // 重工落地前只保留军犬/工程师，省现金给建筑线
    if (!has_wf) return {};

    // 防空步兵终身封顶（见空军再扩编）
    const int flak_cap = br.air_threat_seen ? 4 : 2;
    if (ever("FLAKT") < flak_cap) return "FLAKT";

    // 动员兵仅配合地堡，终身一队（6 名），不无限补
    if (br.count_building("NABNKR") > 0 && ever("E2") < 6) return "E2";

    // 实验室后补磁爆步兵
    if (br.count_building_kind(is_battle_lab) > 0 && ever("SHK") < 2 &&
        affordable(br, "SHK", 0.6))
        return "SHK";
    return {};
}

std::string choose_vehicle(const Brain& br) {
    const int n_ref = br.count_building_kind(is_refinery);
    const int n_harv = br.count_unit("HARV") + (br.queued("HARV") ? 1 : 0);
    const int n_htk = br.count_unit("HTK") + (br.queued("HTK") ? 1 : 0);
    const int n_dron = br.count_unit("DRON") + (br.queued("DRON") ? 1 : 0);
    const int n_v3 = br.count_unit("V3") + (br.queued("V3") ? 1 : 0);
    const int n_ttnk = br.count_unit("TTNK") + (br.queued("TTNK") ? 1 : 0);
    const int n_htnk = br.count_unit("HTNK");
    const bool has_radar = br.count_building_kind(is_radar) > 0;
    const bool has_lab = br.count_building_kind(is_battle_lab) > 0;

    // 矿车与矿场严格 1:1（首矿自带一辆），从结构上消除多车对接死锁
    const int harv_target = std::min(std::max(1, n_ref), 4);
    if (n_harv < harv_target) return "HARV";

    // 敌方空军在场时优先补防空履带车
    bool air_now = false;
    for (const Contact& e : br.enemies)
        if (e.category == "aircraft") air_now = true;
    if (air_now && n_htk < 2) return "HTK";

    // 先攒出两辆犀牛的装甲核心，再出辅助兵种
    if (n_htnk < 2) return "HTNK";

    // 恐怖机器人：终身只造 1 个（战损不补，省钱给坦克）
    int dron_ever = n_dron;
    if (auto it = br.ever_built.find("DRON"); it != br.ever_built.end())
        dron_ever = it->second + (br.queued("DRON") ? 1 : 0);
    if (dron_ever < 1) return "DRON";

    // 基础防空：终身限 2 辆，战损不无限补
    int htk_ever = n_htk;
    if (auto it = br.ever_built.find("HTK"); it != br.ever_built.end())
        htk_ever = it->second + (br.queued("HTK") ? 1 : 0);
    if (htk_ever < (br.air_threat_seen ? 2 : 1)) return "HTK";

    // V3 火箭车：3 辆犀牛护卫后即可出，远程拆防/拆家
    if (has_radar && n_htnk >= 3) {
        const int v3_target = br.heavy_defense_seen ? 3 : 2;
        if (n_v3 < v3_target) return "V3";
    }

    // 磁能坦克（俄国特色）：主力成军后小规模混编
    if (has_radar && n_ttnk < 2 && n_htnk >= 4) return "TTNK";

    // 基洛夫空艇在本引擎走 vehicle 线：实验室 + 3 犀牛护卫后速出两架，
    // 免疫巨炮/幻影等地面火力，是拆除龟缩基地的决定性武器。
    // 终身封顶 2 架：被击落说明对面防空成型，续造只会烧钱。
    if (has_lab && n_htnk >= 3) {
        int zep_ever = 0;
        if (auto it = br.ever_built.find("ZEP");
            it != br.ever_built.end())
            zep_ever = it->second + (br.queued("ZEP") ? 1 : 0);
        if (zep_ever < 2) return "ZEP";
    }

    // 主力：犀牛坦克海
    return "HTNK";
}

std::string choose_aircraft(const Brain& br) {
    if (br.count_building_kind(is_battle_lab) == 0) return {};
    const int n_zep = br.count_unit("ZEP") + (br.queued("ZEP") ? 1 : 0);
    // 实验室落成即速出基洛夫：免疫地面火力，是拆龟缩基地的核心 win condition
    if (n_zep < 2 && affordable(br, "ZEP", 0.6))
        return "ZEP";
    return {};
}

void emit_produce(Brain& br, OrderBook& book, std::string_view lane,
                  const std::string& type) {
    if (type.empty() || br.queued(type)) return;
    if (!affordable(br, type)) return;
    const Action* a = find_produce(br, lane, type);
    if (a != nullptr) {
        book.push_action(*a, nullptr, "category");
        return;
    }
    // 目标型号当前不可生产（前置建筑被毁等）→ 回退到该线可造型号，
    // 避免整条生产线因追逐不存在的候选而静默停摆。
    if (lane == "vehicle") {
        static constexpr std::string_view kFallback[] = {"HTNK", "HARV",
                                                          "HTK"};
        for (auto t : kFallback) {
            if (br.queued(t) || !affordable(br, t)) continue;
            const Action* f = find_produce(br, lane, t);
            if (f != nullptr && book.push_action(*f, nullptr, "category"))
                return;
        }
    }
}

}  // namespace

void Brain::order_production(OrderBook& book) {
    // 六条生产线各自每步至多一令（naval 有意放弃，专注陆地决战）
    emit_produce(*this, book, "building", choose_building(*this));
    emit_produce(*this, book, "defense", choose_defense(*this));
    emit_produce(*this, book, "infantry", choose_infantry(*this));
    emit_produce(*this, book, "vehicle", choose_vehicle(*this));
    emit_produce(*this, book, "aircraft", choose_aircraft(*this));
}

// ---------------------------------------------------------------- 建筑维修

void Brain::order_repairs(OrderBook& book) {
    bool enemy_near = false;
    for (const Contact& e : enemies)
        if (dist2(e.pos, base_center) <= 22 * 22) {
            enemy_near = true;
            break;
        }
    for (const OwnBuilding& b : buildings) {
        const bool need = b.health < 55 || (enemy_near && b.health < 80);
        if (!need) continue;
        const Action* a = find_action("repair", b.id);
        if (a != nullptr) book.push_action(*a);
    }
}

}  // namespace rs
