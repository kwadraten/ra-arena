// rs_knowledge.cpp —— 观测解析、地图识别与跨 tick 情报记忆。
#include "rs_brain.h"

#include <algorithm>
#include <charconv>

namespace rs {

// ---------------------------------------------------------------- r: 请求串

std::string r_cell(int tick, std::string_view kind, std::string_view actor,
                   int x, int y) {
    std::string s = "r:";
    s += std::to_string(tick);
    s.push_back(':');
    s += kind;
    s.push_back(':');
    s += actor;
    s.push_back(':');
    s += std::to_string(x);
    s.push_back(':');
    s += std::to_string(y);
    return s;
}

std::string r_target(int tick, std::string_view kind, std::string_view actor,
                     std::string_view target) {
    std::string s = "r:";
    s += std::to_string(tick);
    s.push_back(':');
    s += kind;
    s.push_back(':');
    s += actor;
    s.push_back(':');
    s += target;
    return s;
}

std::string r_actor(int tick, std::string_view kind, std::string_view actor) {
    std::string s = "r:";
    s += std::to_string(tick);
    s.push_back(':');
    s += kind;
    s.push_back(':');
    s += actor;
    return s;
}

// ---------------------------------------------------------------- 造价表

int soviet_cost(std::string_view t) {
    // 建筑
    if (t == "NAPOWR") return 600;
    if (t == "NAREFN") return 2000;
    if (t == "NAHAND") return 500;
    if (t == "NAWEAP") return 2000;
    if (t == "NARADR") return 1000;
    if (t == "NATECH") return 2000;
    if (t == "NADEPT") return 800;
    if (t == "NAYARD") return 1000;
    if (t == "NABNKR") return 400;
    if (t == "NALASR") return 500;
    if (t == "NAFLAK") return 1000;
    if (t == "TESLA") return 1500;
    if (t == "NAWALL") return 100;
    if (t == "NAIRON") return 2800;
    if (t == "NAMISL") return 5000;
    // 步兵
    if (t == "E2") return 100;
    if (t == "DOG") return 200;
    if (t == "FLAKT") return 300;
    if (t == "SENGINEER") return 500;
    if (t == "IVAN") return 600;
    if (t == "SHK") return 500;
    if (t == "BORIS") return 1500;
    // 载具 / 空军
    if (t == "HARV") return 1400;
    if (t == "HTNK") return 900;
    if (t == "HTK") return 500;
    if (t == "DRON") return 500;
    if (t == "TTNK") return 1200;
    if (t == "V3") return 800;
    if (t == "APOC") return 1750;
    if (t == "SMCV") return 3000;
    if (t == "ZEP") return 2000;
    return 1000;
}

// ---------------------------------------------------------------- 小工具

namespace {

Action parse_action(const Value& a) {
    Action out;
    out.id = std::string(a["id"].string());
    out.kind = std::string(a["kind"].string());
    out.unit = std::string(a["unit"].string());
    out.type = std::string(a["type"].string());
    out.category = std::string(a["category"].string());
    out.target = std::string(a["target"].string());
    if (a["x"].is_number() && a["y"].is_number()) {
        out.pos = Vec{static_cast<int>(a["x"].integer()),
                      static_cast<int>(a["y"].integer())};
        out.has_xy = in_bounds(out.pos.x, out.pos.y);
    }
    return out;
}

}  // namespace

// ---------------------------------------------------------------- 地图识别

void Brain::detect_map() {
    // 出生点表（docs/evaluation.md）
    static constexpr struct {
        MapId id;
        Vec a;
        Vec b;
    } kSpawns[] = {
        {MapId::Ice, {39, 82}, {146, 76}},
        {MapId::HailMary, {79, 109}, {89, 61}},
        {MapId::Egypt, {41, 91}, {91, 41}},
        {MapId::Dune, {56, 81}, {82, 54}},
    };
    Vec mcv = spawn;
    for (const auto& m : kSpawns) {
        if (dist2(mcv, m.a) <= 36) {
            map = m.id;
            enemy_spawn = m.b;
            return;
        }
        if (dist2(mcv, m.b) <= 36) {
            map = m.id;
            enemy_spawn = m.a;
            return;
        }
    }
    map = MapId::Unknown;
    enemy_spawn = rally;  // 兜底：公开集结点
}

void Brain::build_waypoints() {
    scout_waypoints.clear();
    const Vec mid{(spawn.x + enemy_spawn.x) / 2,
                  (spawn.y + enemy_spawn.y) / 2};
    scout_waypoints.push_back(enemy_spawn);   // 首要目标：找到对手基地
    scout_waypoints.push_back(mid);
    scout_waypoints.push_back(rally);
    // 围绕中点的清扫点（clamp 到地图内）
    const Vec sweep[4] = {
        {mid.x + 18, mid.y}, {mid.x - 18, mid.y},
        {mid.x, mid.y + 18}, {mid.x, mid.y - 18},
    };
    for (Vec v : sweep) {
        v.x = std::clamp(v.x, 2, kMapSize - 3);
        v.y = std::clamp(v.y, 2, kMapSize - 3);
        scout_waypoints.push_back(v);
    }
    scout_waypoints.push_back(enemy_spawn);
}

// ---------------------------------------------------------------- 观测解析

void Brain::observe(const Value& view) {
    tick = static_cast<int>(view["tick"].integer());
    frame = static_cast<int>(view["frame"].integer());
    max_orders = static_cast<int>(view["maxOrdersPerStep"].integer(128));
    if (max_orders < 1) max_orders = 1;
    if (max_orders > 128) max_orders = 128;
    rally = Vec{static_cast<int>(view["rally"][0].integer(0)),
                static_cast<int>(view["rally"][1].integer(0))};

    // 经济
    const Value& ev = view["economy"];
    eco.present = ev.is_object();
    if (eco.present) {
        eco.credits = static_cast<int>(ev["credits"].integer());
        eco.power_out = static_cast<int>(ev["powerOutput"].integer());
        eco.power_drain = static_cast<int>(ev["powerDrain"].integer());
    }

    // 本方单位
    units.clear();
    for (const Value& u : view["units"].array()) {
        OwnUnit o;
        o.id = std::string(u["id"].string());
        o.type = std::string(u["type"].string());
        o.category = std::string(u["category"].string());
        o.mode = std::string(u["mode"].string());
        o.pos = Vec{static_cast<int>(u["x"].integer()),
                    static_cast<int>(u["y"].integer())};
        o.health = static_cast<int>(u["health"].integer(100));
        if (u["cargo"].is_number()) o.cargo = static_cast<int>(u["cargo"].integer());
        if (u["veterancy"].is_number())
            o.veterancy = static_cast<int>(u["veterancy"].integer());
        for (const Value& c : u["capabilities"].array())
            o.caps.emplace_back(c.string());
        units.push_back(std::move(o));
    }

    // 本方建筑
    buildings.clear();
    for (const Value& b : view["buildings"].array()) {
        OwnBuilding o;
        o.id = std::string(b["id"].string());
        o.type = std::string(b["type"].string());
        o.mode = std::string(b["mode"].string());
        o.pos = Vec{static_cast<int>(b["x"].integer()),
                    static_cast<int>(b["y"].integer())};
        o.health = static_cast<int>(b["health"].integer(100));
        if (b["occupants"].is_number())
            o.occupants = static_cast<int>(b["occupants"].integer());
        if (b["capacity"].is_number())
            o.capacity = static_cast<int>(b["capacity"].integer());
        for (const Value& c : b["capabilities"].array())
            o.caps.emplace_back(c.string());
        buildings.push_back(std::move(o));
    }

    // 敌方联系人
    enemies.clear();
    for (const Value& e : view["enemies"].array()) {
        Contact c;
        c.id = std::string(e["id"].string());
        c.type = std::string(e["type"].string());
        c.category = std::string(e["category"].string());
        c.owner = std::string(e["owner"].string());
        c.pos = Vec{static_cast<int>(e["x"].integer()),
                    static_cast<int>(e["y"].integer())};
        c.health = static_cast<int>(e["health"].integer(100));
        enemies.push_back(std::move(c));
    }

    // 中立建筑
    neutrals.clear();
    for (const Value& n : view["neutralBuildings"].array()) {
        NeutralSite s;
        s.id = std::string(n["id"].string());
        s.type = std::string(n["type"].string());
        s.pos = Vec{static_cast<int>(n["x"].integer()),
                    static_cast<int>(n["y"].integer())};
        s.health = static_cast<int>(n["health"].integer(100));
        if (n["capacity"].is_number())
            s.capacity = static_cast<int>(n["capacity"].integer());
        neutrals.push_back(std::move(s));
    }

    // 生产队列
    prod.clear();
    for (const Value& p : view["production"].array()) {
        ProdItem item;
        item.category = std::string(p["category"].string());
        item.type = std::string(p["type"].string());
        item.state = std::string(p["state"].string());
        item.progress = static_cast<int>(p["progress"].integer());
        item.queued = static_cast<int>(p["queued"].integer());
        prod.push_back(std::move(item));
    }

    // 动作候选
    actions.clear();
    for (const Value& a : view["actions"].array())
        actions.push_back(parse_action(a));

    // 超武
    superweapons.clear();
    const Value& sw = view["superweapons"];
    superweapons_enabled = sw.is_array();
    if (sw.is_array()) {
        for (const Value& s : sw.array()) {
            SuperWeapon w;
            w.type = std::string(s["type"].string());
            w.target = std::string(s["target"].string());
            superweapons.push_back(std::move(w));
        }
    }

    // 玩家状态
    for (const Value& p : view["players"].array()) {
        if (p["own"].boolean() && p["defeated"].boolean()) {
            // 理论上不会再收到观测；保守处理
        }
    }

    // 探索底图（压缩行编码，见 SDK decode_explored_cell）
    for (const Value& row : view["exploredTerrain"].array()) {
        const int y = static_cast<int>(row["y"].integer());
        const int x0 = static_cast<int>(row["x"].integer());
        const std::string_view cells = row["cells"].string();
        for (size_t i = 0; i < cells.size(); ++i) {
            const char ch = cells[i];
            int kind = -1;
            bool visible = false;
            if (ch >= '0' && ch <= '9') kind = ch - '0';
            else if (ch >= 'a' && ch <= 'b') kind = ch - 'a' + 10;
            else if (ch >= 'g' && ch <= 'r') {
                kind = ch - 'g';
                visible = true;
            }
            if (kind < 0) continue;
            const int x = x0 + static_cast<int>(i);
            if (!in_bounds(x, y)) continue;
            explored[cell_key(x, y)] = visible ? 2 : 1;
        }
    }

    // 实时地形：记录矿石（kind==5），gems 标示彩矿
    for (const Value& t : view["terrain"].array()) {
        const int kind = static_cast<int>(t["kind"].integer());
        if (kind != 5) continue;
        const int x = static_cast<int>(t["x"].integer());
        const int y = static_cast<int>(t["y"].integer());
        if (!in_bounds(x, y)) continue;
        const bool gem = t["gems"].boolean(false);
        ore[cell_key(x, y)] = OreCell{Vec{x, y}, gem, tick};
    }

    // 首帧记录出生点并识别地图
    if (tick == 0) {
        for (const OwnUnit& u : units) {
            if (is_mcv(u.type)) {
                spawn = u.pos;
                break;
            }
        }
        detect_map();
        build_waypoints();
    }
    if (!base_center_set) {
        for (const OwnBuilding& b : buildings) {
            if (is_construction_yard(b.type)) {
                base_center = b.pos;
                base_center_set = true;
                break;
            }
        }
        if (!base_center_set && !units.empty()) {
            base_center = spawn;
            base_center_set = true;
        }
    }

    update_memories();
}

// ---------------------------------------------------------------- 记忆更新

void Brain::update_memories() {
    // 基地中心：建筑质心（平滑跟随）
    if (!buildings.empty()) {
        long long sx = 0, sy = 0;
        for (const OwnBuilding& b : buildings) {
            sx += b.pos.x;
            sy += b.pos.y;
        }
        Vec c{static_cast<int>(sx / static_cast<long long>(buildings.size())),
              static_cast<int>(sy / static_cast<long long>(buildings.size()))};
        // 建造厂锚定优先，避免新建筑把中心拉偏
        for (const OwnBuilding& b : buildings) {
            if (is_construction_yard(b.type)) {
                c = b.pos;
                break;
            }
        }
        base_center = c;
        base_center_set = true;
    }

    // 矿石记忆
    // （terrain 在 decide() 里直接遍历，此处只做敌人/中立记忆）

    // 敌人 last-known：同类型就近匹配
    for (const Contact& e : enemies) {
        if (e.category == "building") {
            // 只认真正的重型防御建筑；空指部/雷达不算重防
            heavy_defense_seen = heavy_defense_seen ||
                                 e.type == "GTGCAN" || e.type == "TESLA";
        }
        if (e.category == "aircraft") air_threat_seen = true;
        if (e.category == "vehicle" && !is_harvester(e.type))
            enemy_vehicles_seen = true;

        int best = -1;
        int best_d2 = 64;  // 7 格内视为同一对象
        for (size_t i = 0; i < enemy_mem.size(); ++i) {
            const EnemyMem& m = enemy_mem[i];
            if (m.type != e.type) continue;
            const int d2 = dist2(m.pos, e.pos);
            if (d2 < best_d2) {
                best_d2 = d2;
                best = static_cast<int>(i);
            }
        }
        if (best >= 0) {
            enemy_mem[best].pos = e.pos;
            enemy_mem[best].last_tick = tick;
        } else {
            enemy_mem.push_back(EnemyMem{e.type, e.category, e.pos, tick});
        }
    }
    // 清理过期条目
    enemy_mem.erase(std::remove_if(enemy_mem.begin(), enemy_mem.end(),
                                   [&](const EnemyMem& m) {
                                       return tick - m.last_tick > 2400;
                                   }),
                    enemy_mem.end());

    // 敌方基地：可见敌方建筑质心
    Vec acc{0, 0};
    int n = 0;
    bool cy_visible = false;
    for (const Contact& e : enemies) {
        if (e.category != "building") continue;
        if (is_construction_yard(e.type)) {
            cy_visible = true;
            enemy_cy_seen = true;
            enemy_cy_gone = false;  // 对手可能用 MCV 重新展开
            last_enemy_cy_tick = tick;
        }
        acc.x += e.pos.x;
        acc.y += e.pos.y;
        ++n;
    }
    // 目击过建造厂、且超过 400 tick 再未见到 → 判定已被摧毁
    if (enemy_cy_seen && !enemy_cy_gone && !cy_visible &&
        tick - last_enemy_cy_tick > 400)
        enemy_cy_gone = true;
    if (n > 0) {
        enemy_base = Vec{acc.x / n, acc.y / n};
        enemy_base_known = true;
        enemy_base_tick = tick;
    }

    // 中立建筑记忆
    for (const NeutralSite& s : neutrals) {
        const auto key = cell_key(s.pos.x, s.pos.y);
        auto it = std::find_if(neutral_mem.begin(), neutral_mem.end(),
                               [&](const NeutralMem& m) {
                                   return cell_key(m.pos.x, m.pos.y) == key;
                               });
        if (it == neutral_mem.end()) {
            neutral_mem.push_back(NeutralMem{s.type, s.pos, tick, false});
        } else {
            it->last_tick = tick;
            it->type = s.type;
        }
    }
    // 被敌人占领的油井会出现在 enemies
    for (const Contact& e : enemies) {
        if (e.type != "CAOILD") continue;
        auto it = std::find_if(neutral_mem.begin(), neutral_mem.end(),
                               [&](const NeutralMem& m) {
                                   return dist2(m.pos, e.pos) <= 4;
                               });
        if (it != neutral_mem.end()) it->captured_by_enemy = true;
    }

    // 矿车空闲追踪 + 满载计时
    std::unordered_map<std::string, MinerState> next_miner;
    std::unordered_map<std::string, int> next_full;
    for (const OwnUnit& u : units) {
        if (!is_harvester(u.type)) continue;
        auto old = miner_state.find(u.id);
        MinerState st;
        st.pos = u.pos;
        if (old != miner_state.end() && old->second.pos == u.pos &&
            (u.cargo == 0 || u.cargo == -1)) {
            st.idle_since = old->second.idle_since;
        } else {
            st.idle_since = tick;
        }
        next_miner.emplace(u.id, st);
        if (u.cargo >= 39) {
            auto fo = full_since.find(u.id);
            next_full.emplace(u.id, fo == full_since.end() ? tick : fo->second);
        }
    }
    miner_state.swap(next_miner);
    full_since.swap(next_full);

    // 历史累计造数（新别名首次出现）
    for (const OwnUnit& u : units) {
        if (known_aliases.insert(u.id).second)
            ++ever_built[u.type];
    }
}

// ---------------------------------------------------------------- 查询接口

const OwnUnit* Brain::find_unit(const std::string& id) const {
    for (const OwnUnit& u : units)
        if (u.id == id) return &u;
    return nullptr;
}

const OwnBuilding* Brain::find_building(const std::string& id) const {
    for (const OwnBuilding& b : buildings)
        if (b.id == id) return &b;
    return nullptr;
}

const Action* Brain::find_action(std::string_view kind,
                                 const std::string& unit,
                                 const std::string& target) const {
    for (const Action& a : actions) {
        if (a.kind != kind) continue;
        if (!unit.empty() && a.unit != unit) continue;
        if (!target.empty() && a.target != target) continue;
        return &a;
    }
    return nullptr;
}

std::vector<const Action*> Brain::actions_of(std::string_view kind) const {
    std::vector<const Action*> out;
    for (const Action& a : actions)
        if (a.kind == kind) out.push_back(&a);
    return out;
}

bool Brain::queued(std::string_view type) const {
    for (const ProdItem& p : prod)
        if (p.type == type) return true;
    return false;
}

int Brain::count_building(std::string_view type) const {
    int n = 0;
    for (const OwnBuilding& b : buildings)
        if (b.type == type) ++n;
    return n;
}

int Brain::count_building_kind(bool (*pred)(std::string_view)) const {
    int n = 0;
    for (const OwnBuilding& b : buildings)
        if (pred(b.type)) ++n;
    return n;
}

int Brain::count_unit(std::string_view type) const {
    int n = 0;
    for (const OwnUnit& u : units)
        if (u.type == type) ++n;
    return n;
}

Vec Brain::nearest_ore(Vec from, bool /*allow_gem_only*/) const {
    Vec best = from;
    int best_d2 = INT32_MAX;
    for (const auto& [key, cell] : ore) {
        // 太久没见到的矿点权重变低但仍可用
        const int d2 = dist2(from, cell.pos);
        if (d2 < best_d2) {
            best_d2 = d2;
            best = cell.pos;
        }
    }
    return best;
}

bool Brain::cell_explored(int x, int y) const {
    if (!in_bounds(x, y)) return false;
    return explored[cell_key(x, y)] != 0;
}

const EnemyMem* Brain::nearest_enemy_mem(Vec p, int max_d2) const {
    const EnemyMem* best = nullptr;
    int best_d2 = max_d2;
    for (const EnemyMem& m : enemy_mem) {
        const int d2 = dist2(m.pos, p);
        if (d2 <= best_d2) {
            best_d2 = d2;
            best = &m;
        }
    }
    return best;
}

// 带能力 / 边界 / 冷却校验的 cell 类 r: 请求。
bool Brain::request_cell(OrderBook& book, const OwnUnit& u,
                         std::string_view kind, Vec cell, int cooldown) {
    if (!in_bounds(cell.x, cell.y)) return false;
    if (!u.has_cap(std::string(kind))) return false;
    auto it = last_order.find(u.id);
    if (it != last_order.end() && tick - it->second < cooldown) return false;
    if (book.push_request(r_cell(tick, kind, u.id, cell.x, cell.y),
                          u.id, {})) {
        last_order[u.id] = tick;
        return true;
    }
    return false;
}

}  // namespace rs
