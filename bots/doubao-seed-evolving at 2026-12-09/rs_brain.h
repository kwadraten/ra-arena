// rs_brain.h —— redstorm 全局大脑：本步快照 + 跨 tick 情报记忆 + 决策接口。
#pragma once

#include "rs_core.h"

#include <map>
#include <string>
#include <unordered_map>
#include <vector>

namespace rs {

enum class MapId { Unknown, Ice, HailMary, Egypt, Dune };

inline std::string_view map_name(MapId m) {
    switch (m) {
        case MapId::Ice: return "ice";
        case MapId::HailMary: return "hail-mary";
        case MapId::Egypt: return "egypt";
        case MapId::Dune: return "dune";
        default: return "unknown";
    }
}

class Brain {
public:
    // ------------------------------------------------------------ 本步快照
    int tick = 0;
    int frame = 0;
    int max_orders = 128;
    Vec rally;
    Economy eco;
    std::vector<OwnUnit> units;
    std::vector<OwnBuilding> buildings;
    std::vector<Contact> enemies;
    std::vector<NeutralSite> neutrals;
    std::vector<ProdItem> prod;
    std::vector<Action> actions;
    struct SuperWeapon {
        std::string type;
        std::string target;  // "cell" / "none"
    };
    std::vector<SuperWeapon> superweapons;
    bool superweapons_enabled = false;

    // ------------------------------------------------------------ 持久记忆
    MapId map = MapId::Unknown;
    Vec spawn;                 // 自家出生格
    Vec enemy_spawn;           // 对手出生格（地图表）
    Vec base_center;
    bool base_center_set = false;

    // 探索底图：0 未探索，1 已探索不可见，2 当前可见
    std::vector<std::uint8_t> explored;

    // 矿石记忆 cell_key -> OreCell
    std::unordered_map<std::uint32_t, OreCell> ore;

    // 敌人 last-known（按类型+位置匹配维护）
    std::vector<EnemyMem> enemy_mem;
    Vec enemy_base;
    bool enemy_base_known = false;
    int enemy_base_tick = -10000;

    // 中立建筑记忆（油井等）
    std::vector<NeutralMem> neutral_mem;
    bool air_threat_seen = false;       // 见过敌方空军
    bool heavy_defense_seen = false;    // 见过巨炮/线圈等重防
    bool enemy_vehicles_seen = false;
    bool enemy_cy_seen = false;         // 曾目击敌方建造厂
    bool enemy_cy_gone = false;         // 敌方建造厂已被摧毁（持续压上信号）
    int last_enemy_cy_tick = -10000;

    // 侦察兵状态
    std::string scout_alias;
    int scout_wp_idx = 0;
    std::vector<Vec> scout_waypoints;

    // 矿车空闲追踪
    struct MinerState {
        Vec pos;
        int idle_since = 0;
    };
    std::unordered_map<std::string, MinerState> miner_state;
    // 满载持续时间（用于对接死锁救援）
    std::unordered_map<std::string, int> full_since;

    // 每别名最近下令 tick，避免重复刷屏式下令
    std::unordered_map<std::string, int> last_order;

    // 攻势波次
    bool attack_mode = false;
    bool ever_launched_wave = false;
    int wave_start_tick = -10000;
    int wave_launch_count = 0;           // 开波时战斗载具数
    int last_wave_end_tick = -10000;
    Vec wave_target;

    // 基洛夫固定打击目标（首次锁定后不再随可见集合抖动而改写）
    Vec zep_target;
    bool zep_target_set = false;
    int zep_target_tick = -10000;

    // MCV 寻路访问计数（cell_key -> 访问次数），前沿探索用
    std::unordered_map<std::uint32_t, int> mcv_visited;
    // 已成功下达展开令（展开动画期间禁止再挪车，否则会取消部署）
    bool mcv_deploy_ordered = false;

    // 开局计数
    int dogs_built = 0;
    int engineers_built = 0;

    // 各兵种历史累计造数（按别名首次出现统计），用于终身封顶、避免送兵磨坊
    std::unordered_map<std::string, int> ever_built;
    std::unordered_set<std::string> known_aliases;

    Brain() : explored(kMapSize * kMapSize, 0) {}

    // 主入口
    std::vector<std::string> decide(const Value& view);

    // rs_knowledge.cpp
    void observe(const Value& view);
    const OwnUnit* find_unit(const std::string& id) const;
    const OwnBuilding* find_building(const std::string& id) const;
    const Action* find_action(std::string_view kind, const std::string& unit,
                              const std::string& target = {}) const;
    std::vector<const Action*> actions_of(std::string_view kind) const;
    bool queued(std::string_view type) const;
    int count_building(std::string_view type) const;            // 现存
    int count_building_kind(bool (*pred)(std::string_view)) const;
    int count_unit(std::string_view type) const;
    Vec nearest_ore(Vec from, bool allow_gem_only = false) const;
    bool cell_explored(int x, int y) const;
    const EnemyMem* nearest_enemy_mem(Vec p, int max_d2) const;

    // rs_economy.cpp
    void order_deploy_and_place(OrderBook& book);
    void order_production(OrderBook& book);
    void order_repairs(OrderBook& book);

    // rs_military.cpp
    void order_military(OrderBook& book);
    void order_superweapons(OrderBook& book);

    // 通用：构造并提交 cell 类 r: 请求（带能力/边界校验）
    bool request_cell(OrderBook& book, const OwnUnit& u,
                      std::string_view kind, Vec cell, int cooldown);

private:
    void detect_map();
    void build_waypoints();
    void update_memories();
};

}  // namespace rs
