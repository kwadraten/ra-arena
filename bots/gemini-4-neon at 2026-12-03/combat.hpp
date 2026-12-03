#ifndef OVERMIND_COMBAT_HPP
#define OVERMIND_COMBAT_HPP

#include "common.hpp"
#include "world.hpp"

#include <unordered_map>

namespace overmind {

class CombatAI {
public:
    void step(const WorldState& w, OrderBook& book);

private:
    bool attack_mode_ = false;
    bool disc_strike_active_ = false;
    int last_wave_switch_tick_ = -100;
    int sweep_cursor_ = 0;

    void handle_superweapons(const WorldState& w, OrderBook& book);
    void handle_engineers(const WorldState& w, OrderBook& book);
    void handle_garrison(const WorldState& w, OrderBook& book);
    void handle_scouts(const WorldState& w, OrderBook& book);
    void handle_discs(const WorldState& w, OrderBook& book);
    void handle_ground_combat(const WorldState& w, OrderBook& book);

    double score_enemy_target(const WorldState& w, const UnitInfo& u, const EnemyInfo& e) const;
    Pos pick_attack_objective(const WorldState& w, Pos from, bool is_disc, int unit_ord) const;
    Pos pick_staging_point(const WorldState& w) const;
    Pos pick_best_sw_cluster(const WorldState& w, bool infantry_only) const;
    bool issue_attack_or_move(const WorldState& w, const UnitInfo& u, const EnemyInfo& target,
                              OrderBook& book) const;
};

}  // namespace overmind

#endif  // OVERMIND_COMBAT_HPP
