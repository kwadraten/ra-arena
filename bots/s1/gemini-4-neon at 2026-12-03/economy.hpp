#ifndef OVERMIND_ECONOMY_HPP
#define OVERMIND_ECONOMY_HPP

#include "common.hpp"
#include "world.hpp"

#include <unordered_map>
#include <vector>

namespace overmind {

class EconomyAI {
public:
    void step(const WorldState& w, OrderBook& book);

private:
    struct SminTracker {
        Pos pos{-1, -1};
        int stuck_ticks = 0;
        int last_order_tick = -100;
    };

    struct StepBudget {
        int active_lanes = 0;
        int max_lanes = 1;
        int queued_power_drain = 0;
        bool queued_harv = false;
        bool heavy_struct_busy = false;
    };

    int mcv_move_idx_ = 0;
    int last_mcv_move_tick_ = -100;
    int last_cancel_tick_ = -100;
    int initial_scouts_built_ = 0;
    Pos last_smin_deploy_pos_{-1, -1};
    int last_smin_deploy_tick_ = -500;
    std::vector<SminTracker> smin_trackers_;

    void handle_mcv(const WorldState& w, OrderBook& book);
    void handle_placements(const WorldState& w, OrderBook& book);
    void handle_sell_stolen(const WorldState& w, OrderBook& book);
    void handle_repairs(const WorldState& w, OrderBook& book);
    void handle_cancel_starved(const WorldState& w, OrderBook& book);
    void handle_building_production(const WorldState& w, OrderBook& book, StepBudget& budget);
    void handle_defense_production(const WorldState& w, OrderBook& book, StepBudget& budget);
    void handle_vehicle_production(const WorldState& w, OrderBook& book, StepBudget& budget);
    void handle_infantry_production(const WorldState& w, OrderBook& book, StepBudget& budget);
    void handle_slave_miners(const WorldState& w, OrderBook& book);

    double score_placement(const WorldState& w, const ActionInfo& act) const;
    int desired_power_margin(const WorldState& w) const;
    int projected_net_power(const WorldState& w) const;
    int target_harvester_count(const WorldState& w) const;
    int count_active_lanes(const WorldState& w) const;
    int max_concurrent_lanes(const WorldState& w) const;
    Pos choose_best_ore_patch(const WorldState& w, Pos from, const std::vector<Pos>& claimed) const;
};

}  // namespace overmind

#endif  // OVERMIND_ECONOMY_HPP
