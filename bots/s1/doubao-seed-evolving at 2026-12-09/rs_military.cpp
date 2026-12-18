// rs_military.cpp —— 侦察、矿车调度、焦点火力、攻防波次与超武。
#include "rs_brain.h"

#include <algorithm>
#include <unordered_map>

namespace rs {
namespace {

// 单位是否属于可指挥战斗单位（排除基地车/矿车/工程师）。
bool is_combat(const OwnUnit& u) {
    if (is_mcv(u.type) || is_harvester(u.type) || is_engineer(u.type))
        return false;
    return true;
}

// 集结点：优先线圈旁（接敌时有防御建筑火力支援），否则基地中心。
Vec gather_point(const Brain& br) {
    for (const OwnBuilding& b : br.buildings)
        if (b.type == "TESLA") return b.pos;
    return br.base_center;
}

bool is_armor(const OwnUnit& u) {
    return u.type == "HTNK" || u.type == "TTNK" || u.type == "APOC";
}

// 威胁到我方基地 / 矿车的敌方战斗单位
bool threatens_base(const Brain& br, const Contact& e) {
    if (e.category == "building") return false;
    return dist2(e.pos, br.base_center) <= 15 * 15;
}
bool threatens_miner(const Brain& br, const Contact& e) {
    if (e.category == "building") return false;
    for (const OwnUnit& u : br.units) {
        if (!is_harvester(u.type)) continue;
        if (dist2(e.pos, u.pos) <= 8 * 8) return true;
    }
    return false;
}

// 目标优先级评分（越大越优先）。
int target_score(const Brain& br, const OwnUnit& u, const Contact& e) {
    int s = 20;
    // 工程师能秒占建筑，任何情况下最高优先击杀
    if (is_engineer(e.type)) s = 140;
    else if (is_terror_drone(e.type)) s = 130;
    else if (is_mcv(e.type)) s = 115;
    else if (is_construction_yard(e.type)) s = 105;
    else if (is_war_factory(e.type) || is_refinery(e.type)) s = 88;
    else if (is_radar(e.type) || is_battle_lab(e.type) ||
             is_super_structure(e.type))
        s = 78;
    else if (is_siege_type(e.type)) s = 82;
    else if (is_dog(e.type)) s = (u.category == "infantry") ? 95 : 38;
    else if (e.category == "aircraft") s = 78;
    else if (e.category == "vehicle") s = is_aa_type(e.type) ? 62 : 68;
    else if (e.category == "infantry") s = 36;
    else if (e.category == "building") s = 32;

    // 攻城单位（V3）优先点名防御建筑，其次任意建筑（射程外安全输出）
    if (is_siege_type(u.type) && e.category == "building") {
        s = is_defense_building(e.type) ? 125
            : is_construction_yard(e.type) ? 110
            : is_war_factory(e.type) || is_refinery(e.type) ? 100
            : 80;
    }

    if (is_harvester(e.type)) s = 48;

    if (threatens_base(br, e)) s += 45;
    if (threatens_miner(br, e)) s += 35;

    // 距离与残血微调
    s -= static_cast<int>(std::sqrt(dist2(u.pos, e.pos))) / 2;
    s += (100 - e.health) / 12;
    return s;
}

// 在本步枚举候选里找距目标最近的 cell 类动作。
const Action* nearest_enum(Brain& br, const OwnUnit& u,
                           std::string_view kind, Vec goal) {
    const Action* best = nullptr;
    int best_d2 = INT32_MAX;
    for (const Action& a : br.actions) {
        if (a.kind != kind || a.unit != u.id || !a.has_xy) continue;
        const int d2 = dist2(a.pos, goal);
        if (d2 < best_d2) {
            best_d2 = d2;
            best = &a;
        }
    }
    return best;
}

// 统一移动接口：
//  长距离 / 迷雾目标用 r: march|attack_march（mapKnowledge 允许迷雾格）；
//  近距离用引擎采样的枚举动作；绝不向迷雾发 r: move/attack_move。
bool move_towards(Brain& br, OrderBook& book, const OwnUnit& u, Vec goal,
                  bool aggressive, int cooldown) {
    auto it = br.last_order.find(u.id);
    if (it != br.last_order.end() && br.tick - it->second < cooldown)
        return false;

    const char* rkind = aggressive ? "attack_march" : "march";
    if (u.has_cap(rkind) && in_bounds(goal.x, goal.y)) {
        if (book.push_request(r_cell(br.tick, rkind, u.id, goal.x, goal.y),
                              u.id, {})) {
            br.last_order[u.id] = br.tick;
            return true;
        }
    }
    // 枚举兜底：优先同类战略移动，再退普通 attack_move/move
    const Action* a = nearest_enum(br, u, aggressive ? "attack_move" : "move",
                                   goal);
    if (a == nullptr)
        a = nearest_enum(br, u, aggressive ? "move" : "attack_move", goal);
    if (a != nullptr && book.push_action(*a)) {
        br.last_order[u.id] = br.tick;
        return true;
    }
    return false;
}

// 波次开关
void update_wave_state(Brain& br) {
    int armor = 0;
    for (const OwnUnit& u : br.units)
        if (is_armor(u)) ++armor;

    if (!br.attack_mode) {
        const bool cooled = br.tick - br.last_wave_end_tick > 200;
        int siege = 0;
        for (const OwnUnit& u : br.units)
            if (is_siege_type(u.type)) ++siege;
        // 首波不问重防、4 辆即冲：趁对手巨炮/棱镜未成规模打经济建筑；
        // 之后遇重防攒 5 辆并带攻城，中期（>900 tick）不再死等。
        int need;
        bool siege_ok;
        if (br.enemy_cy_gone) {
            // 对手已无建造厂：2 辆装甲就持续压上拆完剩余建筑，终结比赛
            need = 2;
            siege_ok = true;
        } else if (!br.ever_launched_wave) {
            need = 3;
            siege_ok = true;
        } else {
            need = br.heavy_defense_seen ? 5 : 4;
            siege_ok =
                !br.heavy_defense_seen || siege > 0 || br.tick > 900;
        }
        // 基洛夫逼近敌基地（18 格内）→ 装甲同步总攻，吸引火力并跟进清扫
        bool zep_strike = false;
        for (const OwnUnit& u : br.units) {
            if (u.type != "ZEP" || !br.zep_target_set) continue;
            if (dist2(u.pos, br.zep_target) <= 18 * 18) {
                zep_strike = true;
                break;
            }
        }
        const bool enough =
            (zep_strike && armor >= 2) || armor >= need || armor >= 10;
        // 防御姿态单位已在集结点 3 格内抱团，数量够即整建制出击，
        // 不再用参照系不稳定的 staged 计数卡死波次。
        if (cooled && enough && (zep_strike || siege_ok)) {
            br.attack_mode = true;
            br.ever_launched_wave = true;
            br.wave_start_tick = br.tick;
            br.wave_launch_count = armor;
            br.wave_target =
                (br.enemy_base_known && br.tick - br.enemy_base_tick < 1500)
                    ? br.enemy_base
                    : br.enemy_spawn;
        }
        return;
    }
    // 敌军装甲压到基地门口 → 立即中止攻势回防，避免家被偷
    bool raid = false;
    for (const Contact& e : br.enemies) {
        if (e.category != "vehicle" && e.category != "aircraft") continue;
        if (is_harvester(e.type)) continue;
        if (dist2(e.pos, br.base_center) <= 12 * 12) {
            raid = true;
            break;
        }
    }
    if (raid) {
        if (br.attack_mode) {
            br.attack_mode = false;
            br.last_wave_end_tick = br.tick - 120;  // 短冷却，退敌即可再打
        }
        return;
    }
    // 攻势受挫（只剩 1 辆装甲）或超时 → 收兵重整
    if (armor <= 1 || br.tick - br.wave_start_tick > 1800) {
        br.attack_mode = false;
        br.last_wave_end_tick = br.tick;
    }
}

// 侦察兵只用军犬：第一条军犬在重工落成前留守基地反工程师，
// 第二条军犬才外出侦察；军犬战损后不拿装甲单位去送死。
const OwnUnit* pick_scout(Brain& br) {
    const bool wf_ready = br.count_building_kind(is_war_factory) > 0;
    auto dog_count = [&] {
        int n = 0;
        for (const OwnUnit& u : br.units)
            if (is_dog(u.type)) ++n;
        return n;
    };
    if (!wf_ready && dog_count() < 2) {
        br.scout_alias.clear();
        return nullptr;
    }
    if (const OwnUnit* s = br.find_unit(br.scout_alias);
        s != nullptr && is_dog(s->type))
        return s;
    for (const OwnUnit& u : br.units)
        if (is_dog(u.type)) {
            br.scout_alias = u.id;
            return &u;
        }
    br.scout_alias.clear();
    return nullptr;
}

}  // namespace

// ---------------------------------------------------------------- 超武（先处理，独立通道）

void Brain::order_superweapons(OrderBook& book) {
    if (superweapons.empty()) return;
    for (const SuperWeapon& w : superweapons) {
        // 白名单制：只打完全掌握用法与目标合法性的超武。
        // 力场护盾/间谍机等支援能力语义不明，误发会触发引擎硬校验，
        // 一次拒绝将导致整批订单作废并判弃权，故一律不碰。
        const bool iron = w.type.find("Iron") != std::string::npos;
        const bool nuke = w.type.find("Nuke") != std::string::npos;
        if (!iron && !nuke) continue;

        Vec target{};
        bool have_target = false;

        if (iron) {
            // 铁幕罩住抵近敌方的我方装甲集群（目标永远是己方可见单位）
            if (!attack_mode) continue;
            int best_n = 0;
            Vec best = wave_target;
            for (const OwnUnit& u : units) {
                if (!is_armor(u)) continue;
                int n = 0;
                for (const OwnUnit& v : units)
                    if (is_armor(v) && dist2(v.pos, u.pos) <= 5 * 5) ++n;
                if (n > best_n) {
                    best_n = n;
                    best = u.pos;
                }
            }
            if (best_n >= 3) {
                target = best;
                have_target = true;
            }
        } else {
            // 核弹只砸当前可见（explored==2）的敌方建筑/密集单位格，
            // last-known 迷雾格可能校验失败，绝不冒险。
            for (const Contact& e : enemies) {
                if (!in_bounds(e.pos.x, e.pos.y)) continue;
                if (explored[cell_key(e.pos.x, e.pos.y)] != 2) continue;
                if (e.category == "building") {
                    target = e.pos;
                    have_target = true;
                    break;
                }
            }
            if (!have_target) {
                int best_n = 0;
                for (const Contact& e : enemies) {
                    if (!in_bounds(e.pos.x, e.pos.y) ||
                        explored[cell_key(e.pos.x, e.pos.y)] != 2)
                        continue;
                    int n = 0;
                    for (const Contact& o : enemies)
                        if (dist2(o.pos, e.pos) <= 6 * 6) ++n;
                    if (n > best_n) {
                        best_n = n;
                        target = e.pos;
                        have_target = n >= 2;
                    }
                }
            }
        }
        if (!have_target) continue;

        std::string req;
        if (w.target == "none") {
            req = "r:" + std::to_string(tick) + ":superweapon:" + w.type;
        } else {
            req = "r:" + std::to_string(tick) + ":superweapon:" + w.type +
                  ":" + std::to_string(target.x) + ":" +
                  std::to_string(target.y);
        }
        if (book.push_request(std::move(req), "__sw__" + w.type,
                              "__superweapon__"))
            break;  // 每步至多一条超武令
    }
}

// ---------------------------------------------------------------- 矿车

static void order_miners(Brain& br, OrderBook& book) {
    // 对照实验开关：true=启用 stop 救援，false=纯自动采矿
    constexpr bool kStopRescue = false;
    if (!kStopRescue) return;
    // 基础原则：不向矿车下移动类指令（会取代内部采矿任务导致永不卸矿）。
    // 多车在同一矿场对接点互锁时，用 stop 清空当前指令，让采矿 AI 重新
    // 选路/选厂；enter 矿场会被引擎硬校验拒绝，移动指令会破坏采矿循环。
    for (const OwnUnit& u : br.units) {
        if (!is_harvester(u.type) || u.cargo < 39) continue;

        const OwnBuilding* nearest_ref = nullptr;
        int near_d2 = INT32_MAX;
        for (const OwnBuilding& b : br.buildings) {
            if (!is_refinery(b.type)) continue;
            const int d2 = dist2(u.pos, b.pos);
            if (d2 < near_d2) {
                near_d2 = d2;
                nearest_ref = &b;
            }
        }
        if (nearest_ref == nullptr || near_d2 > 10 * 10) continue;

        auto fs = br.full_since.find(u.id);
        if (fs == br.full_since.end() ||
            br.tick - fs->second < 15)
            continue;  // 满载未满 15 tick，容忍正常排队

        auto last = br.last_order.find(u.id);
        const int since_order =
            last == br.last_order.end() ? 100000 : br.tick - last->second;
        if (since_order < 25) continue;

        // 只用 stop 重置：enter 远端矿场会触发引擎硬校验拒绝并整批弃权，
        // 移动类指令又会破坏采矿任务，stop 是唯一安全的救援手段。
        if (u.has_cap("stop")) {
            if (book.push_request(r_actor(br.tick, "stop", u.id),
                                  u.id, {}))
                br.last_order[u.id] = br.tick;
        }
    }
}

// ---------------------------------------------------------------- 工程师

static void order_engineers(Brain& br, OrderBook& book) {
    for (const OwnUnit& u : br.units) {
        if (!is_engineer(u.type)) continue;
        // 本步提供 capture 候选 → 立刻占领
        const Action* cap = br.find_action("capture", u.id);
        if (cap != nullptr) {
            if (book.push_action(*cap)) {
                br.last_order[u.id] = br.tick;
                continue;
            }
        }
        // 朝最近的未占领油井行军
        const NeutralMem* goal = nullptr;
        int best_d2 = INT32_MAX;
        for (const NeutralMem& m : br.neutral_mem) {
            if (m.type != "CAOILD" || m.captured_by_enemy) continue;
            const int d2 = dist2(m.pos, u.pos);
            if (d2 < best_d2) {
                best_d2 = d2;
                goal = &m;
            }
        }
        if (goal != nullptr && best_d2 > 6 * 6)
            move_towards(br, book, u, goal->pos, false, 5);
    }
}

// ---------------------------------------------------------------- 侦察

static void order_scout(Brain& br, OrderBook& book) {
    const OwnUnit* s = pick_scout(br);
    if (s == nullptr || br.scout_waypoints.empty()) return;

    // 重伤且贴敌 → 撤退
    bool nearby_enemy = false;
    for (const Contact& e : br.enemies)
        if (dist2(e.pos, s->pos) <= 8 * 8) {
            nearby_enemy = true;
            break;
        }
    if (s->health < 30 && nearby_enemy) {
        move_towards(br, book, *s, br.base_center, false, 4);
        return;
    }

    Vec wp = br.scout_waypoints[br.scout_wp_idx %
                                br.scout_waypoints.size()];
    if (dist2(s->pos, wp) <= 25)
        br.scout_wp_idx = (br.scout_wp_idx + 1) %
                          br.scout_waypoints.size();
    wp = br.scout_waypoints[br.scout_wp_idx %
                            br.scout_waypoints.size()];
    move_towards(br, book, *s, wp, false, 4);
}

// ---------------------------------------------------------------- 战斗单位

// 姿态/单位相关的目标过滤器：返回该目标当前是否允许打。
bool target_allowed(const Brain& br, const OwnUnit& u, const Contact& tgt) {
    if (is_engineer(tgt.type)) return true;   // 工程师无条件拦截
    if (u.type == "ZEP") return true;         // 空艇候选必在投弹射程内
    if (!br.attack_mode) {
        // 防御姿态：只在集结点火力圈内接敌，正在打我方建筑/矿车者除外
        const Vec g = gather_point(br);
        bool shooting_ours = threatens_miner(br, tgt);
        if (!shooting_ours) {
            for (const OwnBuilding& b : br.buildings)
                if (dist2(tgt.pos, b.pos) <= 10 * 10) {
                    shooting_ours = true;
                    break;
                }
        }
        // 接敌半径压在线圈射程（约 8 格）内，不脱离防御火力追击
        return shooting_ours || dist2(tgt.pos, g) <= 7 * 7;
    }
    // 攻势姿态：载具/空军必打；步兵只打贴身；建筑只打波次目标区
    const bool mobile_threat =
        tgt.category == "vehicle" || tgt.category == "aircraft";
    const bool close_infantry =
        tgt.category == "infantry" && dist2(tgt.pos, u.pos) <= 6 * 6;
    const bool base_razing =
        tgt.category == "building" &&
        dist2(tgt.pos, br.wave_target) <= 9 * 9;
    return mobile_threat || close_infantry || base_razing;
}

static void order_combat(Brain& br, OrderBook& book) {
    // 索引本步所有 attack 候选：unit -> 候选列表
    std::unordered_map<std::string, std::vector<const Action*>> attacks;
    for (const Action& a : br.actions)
        if (a.kind == "attack") attacks[a.unit].push_back(&a);

    // 全局集火目标：本步所有可见敌人里优先级最高、同优先级残血优先，
    // 让全部单位的火力汇聚到同一目标，快速减员对方。
    const OwnUnit* ref_unit = nullptr;
    for (const OwnUnit& u : br.units)
        if (is_combat(u)) {
            ref_unit = &u;
            break;
        }
    std::string focus_id;
    if (ref_unit != nullptr && !br.enemies.empty()) {
        const Contact* focus = nullptr;
        int focus_score = INT32_MIN;
        // 防御姿态集火对象排除建筑：绝不能在对方坦克开火时去拆房子；
        // 攻势姿态下若有任何机动/步兵目标，建筑也降到次选。
        bool mobile_present = false;
        for (const Contact& e : br.enemies)
            if (e.category != "building") mobile_present = true;
        for (const Contact& e : br.enemies) {
            if (e.category == "building") {
                if (!br.attack_mode) continue;
                if (mobile_present) continue;
            }
            int sc = target_score(br, *ref_unit, e) * 100 - e.health;
            if (sc > focus_score) {
                focus_score = sc;
                focus = &e;
            }
        }
        if (focus != nullptr) focus_id = focus->id;
    }

    for (const OwnUnit& u : br.units) {
        if (!is_combat(u)) continue;

        // 0) 残血装甲（<=35%）撤回集结点保命，基洛夫与步兵不撤退
        if (is_armor(u) && u.health <= 35) {
            const Vec g = gather_point(br);
            if (dist2(u.pos, g) > 4 * 4) {
                if (move_towards(br, book, u, g, false, 6)) continue;
            }
        }

        // 1) 可见敌人焦点火力（只走本步合法候选，天然防弃权）
        auto it = attacks.find(u.id);
        if (it != attacks.end()) {
            const Action* chosen = nullptr;
            // 第一轮：全局集火目标
            if (!focus_id.empty()) {
                for (const Action* a : it->second) {
                    if (a->target != focus_id) continue;
                    const Contact* tgt = nullptr;
                    for (const Contact& e : br.enemies)
                        if (e.id == a->target) {
                            tgt = &e;
                            break;
                        }
                    if (tgt != nullptr && target_allowed(br, u, *tgt)) {
                        chosen = a;
                        break;
                    }
                }
            }
            // 第二轮：本单位自身最优
            if (chosen == nullptr) {
                bool mobile_present = false;
                if (!br.attack_mode)
                    for (const Contact& e : br.enemies)
                        if (e.category != "building") mobile_present = true;
                int best_score = INT32_MIN;
                for (const Action* a : it->second) {
                    const Contact* tgt = nullptr;
                    for (const Contact& e : br.enemies)
                        if (e.id == a->target) {
                            tgt = &e;
                            break;
                        }
                    if (tgt == nullptr || !target_allowed(br, u, *tgt))
                        continue;
                    // 防御时有机动敌人在场就不打建筑
                    if (mobile_present && tgt->category == "building")
                        continue;
                    const int sc = target_score(br, u, *tgt);
                    if (sc > best_score) {
                        best_score = sc;
                        chosen = a;
                    }
                }
            }
            if (chosen != nullptr && book.push_action(*chosen)) {
                br.last_order[u.id] = br.tick;
                continue;
            }
        }

        // 2) 无火可开 → 按姿态机动
        // 基洛夫不受波次开关约束：锁定固定打击点后持续压境。
        // 目标带迟滞：可见集合每步变化会让质心跳动，导致空艇反复改道，
        // 因此首次锁定后长期保持，仅在长期失去敌方建筑情报时刷新。
        if (u.type == "ZEP") {
            const bool stale =
                !br.zep_target_set || br.tick - br.zep_target_tick > 2500;
            if (stale) {
                Vec picked{};
                bool have = false;
                auto pick = [&](bool (*pred)(std::string_view)) {
                    const Contact* best = nullptr;
                    int bd2 = INT32_MAX;
                    for (const Contact& e : br.enemies) {
                        if (e.category != "building" || !pred(e.type))
                            continue;
                        const int d2 = dist2(e.pos, u.pos);
                        if (d2 < bd2) {
                            bd2 = d2;
                            best = &e;
                        }
                    }
                    if (best != nullptr) {
                        picked = best->pos;
                        have = true;
                    }
                };
                pick(is_construction_yard);
                if (!have) pick(is_war_factory);
                if (!have) pick(is_refinery);
                if (!have) pick(is_defense_building);
                if (have) {
                    br.zep_target = picked;
                    br.zep_target_set = true;
                    br.zep_target_tick = br.tick;
                } else if (!br.zep_target_set) {
                    br.zep_target = br.enemy_spawn;
                    br.zep_target_set = true;
                    br.zep_target_tick = br.tick;
                }
            }
            move_towards(br, book, u, br.zep_target, true, 8);
            continue;
        }
        if (br.attack_mode) {
            Vec goal = br.wave_target;
            // 攻城单位保持射程外站位
            if (is_siege_type(u.type)) {
                int dx = br.base_center.x - goal.x;
                int dy = br.base_center.y - goal.y;
                const int len = std::max(1, static_cast<int>(
                    std::sqrt(dx * dx + dy * dy)));
                goal.x += dx * 5 / len;
                goal.y += dy * 5 / len;
            }
            move_towards(br, book, u, goal, true, 5);
        } else {
            // 防御姿态：向集结点紧密收拢（3 格内），保持整建制，
            // 在线圈火力圈内抱团接敌，避免被分割逐个吃掉
            const Vec g = gather_point(br);
            if (dist2(u.pos, g) > 3 * 3)
                move_towards(br, book, u, g, true, 5);
        }
    }
}

// ---------------------------------------------------------------- 步兵进驻

static void order_garrison(Brain& br, OrderBook& book) {
    for (const OwnUnit& u : br.units) {
        if (u.category != "infantry" || is_engineer(u.type) ||
            is_dog(u.type))
            continue;
        for (const Action& a : br.actions) {
            if (a.unit != u.id) continue;
            if (a.kind != "garrison" && a.kind != "enter") continue;
            const OwnBuilding* b = br.find_building(a.target);
            if (b == nullptr) continue;  // 只进己方建筑
            const bool full =
                b->capacity > 0 && b->occupants >= 0 &&
                b->occupants >= b->capacity;
            if (full) continue;
            if (book.push_action(a)) {
                br.last_order[u.id] = br.tick;
                break;
            }
        }
    }
}

// ---------------------------------------------------------------- 军事总入口

void Brain::order_military(OrderBook& book) {
    update_wave_state(*this);
    order_superweapons(book);
    order_miners(*this, book);
    order_engineers(*this, book);
    order_garrison(*this, book);
    order_scout(*this, book);
    order_combat(*this, book);
}

}  // namespace rs
