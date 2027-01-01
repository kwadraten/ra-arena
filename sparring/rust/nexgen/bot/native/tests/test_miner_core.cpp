// Standalone contract tests: no game process, engine SDK, or test framework.
#include "../miner_core.hpp"

#include <cstdlib>
#include <iostream>
#include <string>

#define CHECK(condition) do { \
    if (!(condition)) { \
        std::cerr << __func__ << ':' << __LINE__ << ": " #condition "\n"; \
        std::exit(1); \
    } \
} while (false)

struct Grid {
    int width, height;
    std::vector<uint8_t> ore;
    std::vector<bool> passable;

    Grid(int w, int h) : width(w), height(h), ore(w * h, 0), passable(w * h, true) {}
    int at(int x, int y) const { return y * width + x; }
    void field(int x, int y, int length, uint8_t kind = 1) {
        for (int n = 0; n < length; ++n) ore[at(x + n, y)] = kind;
    }
    bool step(int from, int to, int direction) const {
        if (!passable[from] || !passable[to]) return false;
        const int dx = nxminer::StepX[direction], dy = nxminer::StepY[direction];
        const int x = from % width, y = from / width;
        // This fixture rejects corner cutting. The live engine supplies its own edges.
        if (dx && dy && (!passable[at(x + dx, y)] || !passable[at(x, y + dy)]))
            return false;
        return true;
    }
    nxminer::Fields fields() const {
        return nxminer::cluster(width, height, ore,
            [this](int from, int to, int direction) { return step(from, to, direction); });
    }
    nxminer::Routes routes(int source) const {
        return nxminer::routes(width, height, source,
            [this](int from, int to, int direction) { return step(from, to, direction); });
    }
};

void ordinary_capacity_boundaries() {
    const std::pair<int, int> expected[] = {
        {0, 0}, {1, 0}, {2, 0}, {3, 1}, {4, 1}, {7, 1}, {8, 2}, {11, 2}, {12, 3},
    };
    for (auto entry : expected) CHECK(nxminer::capacity(entry.first) == entry.second);
}

void third_miner_skips_eight_cell_field_with_same_frame_reservations() {
    Grid map(12, 8);
    map.field(2, 1, 8);
    map.field(2, 5, 4);
    const auto fields = map.fields();
    const auto distance = map.routes(map.at(0, 1)).distance;
    const int near = fields.at[map.at(2, 1)], far = fields.at[map.at(2, 5)];
    CHECK(near != far);
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    int chosen[3] = {-1, -1, -1};
    for (int miner = 0; miner < 3; ++miner) {
        const auto result = nxminer::choose(fields, map.ore, distance, reservations, claimed);
        CHECK(result.field >= 0);
        chosen[miner] = result.field;
        // Commit before evaluating the next birth/unload event in the same frame.
        ++reservations[result.field];
        ++claimed[result.cell];
    }
    CHECK(chosen[0] == near);
    CHECK(chosen[1] == near);
    CHECK(chosen[2] == far);
    CHECK(reservations[near] == 2);
}

void three_cells_accept_one_and_two_cells_accept_none() {
    Grid map(10, 5);
    map.field(1, 1, 2);
    map.field(1, 3, 3);
    const auto fields = map.fields();
    const auto distance = map.routes(map.at(0, 1)).distance;
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    const auto first = nxminer::choose(fields, map.ore, distance, reservations, claimed);
    CHECK(first.field == fields.at[map.at(1, 3)]);
    ++reservations[first.field];
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).field == -1);
}

void seven_cells_do_not_round_up_to_two_miners() {
    Grid map(10, 5);
    map.field(1, 1, 7);
    map.field(1, 3, 3);
    const auto fields = map.fields();
    const auto distance = map.routes(map.at(0, 1)).distance;
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    reservations[fields.at[map.at(1, 1)]] = 1;
    const auto choice = nxminer::choose(fields, map.ore, distance, reservations, claimed);
    CHECK(choice.field == fields.at[map.at(1, 3)]);
}

void one_live_gem_is_still_gems_and_ordinary_reservation_cap_does_not_apply() {
    Grid map(8, 4);
    map.field(1, 1, 1, 2);
    map.field(4, 1, 3, 1);
    const auto fields = map.fields();
    const int gems = fields.at[map.at(1, 1)];
    CHECK(fields.list[gems].gems == 1);
    CHECK(fields.list[gems].ordinary == 0);
    const auto distance = map.routes(map.at(0, 1)).distance;
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    reservations[gems] = 20;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).field == gems);
    // The core receives kind=2 even for a tiny remainder. Engine integration
    // must derive kind from resource type, not remaining credit value.
    map.ore[map.at(1, 1)] = 0;
    const auto depleted = map.fields();
    CHECK(depleted.at[map.at(1, 1)] == -1);
    CHECK(depleted.list.size() == 1);
}

void routed_distance_beats_geometrically_nearer_field_behind_wall() {
    Grid map(12, 10);
    for (int y = 0; y < 9; ++y) map.passable[map.at(3, y)] = false;
    map.field(4, 1, 3);  // Close across the wall, but the opening is at y=9.
    map.field(0, 6, 3);  // Farther as the crow flies; much shorter driving route.
    const auto fields = map.fields();
    const auto distance = map.routes(map.at(1, 1)).distance;
    CHECK(distance[map.at(4, 1)] > distance[map.at(1, 6)]);
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).field ==
          fields.at[map.at(1, 6)]);
}

void unreachable_field_never_gets_straight_line_fallback() {
    Grid map(9, 7);
    for (int y = 0; y < map.height; ++y) map.passable[map.at(3, y)] = false;
    map.field(4, 1, 3);
    const auto fields = map.fields();
    const auto distance = map.routes(map.at(1, 1)).distance;
    CHECK(distance[map.at(4, 1)] == nxminer::Unreachable);
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    const auto choice = nxminer::choose(fields, map.ore, distance, reservations, claimed);
    CHECK(choice.field == -1 && choice.cell == -1);
    CHECK(choice.distance == nxminer::Unreachable);
}

void strict_eight_neighbours_and_bidirectional_edges_define_fields() {
    Grid map(5, 5);
    map.ore[map.at(0, 0)] = 1;
    map.ore[map.at(1, 1)] = 1;
    map.ore[map.at(3, 1)] = 1;  // One empty cell is not continuity.
    const auto diagonal = map.fields();
    CHECK(diagonal.list.size() == 2);
    CHECK(diagonal.at[map.at(0, 0)] == diagonal.at[map.at(1, 1)]);
    const auto oneWay = nxminer::cluster(5, 5, map.ore,
        [](int from, int to, int) { return from < to; });
    CHECK(oneWay.list.size() == 3);
}

void depleted_bridge_splits_field_and_reservations_can_be_remapped() {
    Grid map(11, 3);
    map.field(1, 1, 9);
    CHECK(map.fields().list.size() == 1);
    map.ore[map.at(5, 1)] = 0;
    const auto split = map.fields();
    CHECK(split.list.size() == 2);
    const int left = split.at[map.at(1, 1)], right = split.at[map.at(6, 1)];
    CHECK(left != right);
    CHECK(split.list[left].ordinary == 4 && split.list[right].ordinary == 4);
    CHECK(split.at[map.at(5, 1)] == -1);
    // Both existing trips remain reserved on their surviving left fragment.
    // Do not evict either during the trip when its field has shrunk.
    std::vector<int> reservations(split.list.size(), 0), claimed(map.ore.size(), 0);
    for (int anchor : {map.at(1, 1), map.at(2, 1)}) ++reservations[split.at[anchor]];
    CHECK(reservations[left] == 2);
    --reservations[left];  // Only the requesting miner releases its completed trip.
    const auto distance = map.routes(map.at(0, 1)).distance;
    CHECK(nxminer::choose(split, map.ore, distance, reservations, claimed).field == right);
}

void claimed_cell_is_not_reissued_and_equal_routes_have_stable_ties() {
    Grid map(5, 5);
    map.field(1, 1, 1, 2);
    map.field(3, 3, 1, 2);
    auto fields = map.fields();
    const auto distance = map.routes(map.at(2, 2)).distance;
    CHECK(distance[map.at(1, 1)] == 1414);
    CHECK(distance[map.at(3, 3)] == 1414);
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    std::reverse(fields.list.begin(), fields.list.end());
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(1, 1));
    claimed[map.at(1, 1)] = 1;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(3, 3));
    claimed[map.at(3, 3)] = 1;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).field == -1);
}

void bridge_deck_and_ground_do_not_connect_without_real_ramp_edge() {
    // Ground nodes 0,1,2 and deck nodes 3,4,5 share planar coordinates.
    // Being directly above the source is not a movement edge.
    std::vector<std::vector<std::pair<int, int>>> edges(6);
    const auto connect = [&](int a, int b) {
        edges[a].push_back({b, 1000});
        edges[b].push_back({a, 1000});
    };
    connect(0, 1); connect(1, 2);
    connect(3, 4); connect(4, 5);
    const auto search = [&]() {
        return nxminer::graph_routes(6, 1, [&](int from, auto emit) {
            for (auto edge : edges[from]) emit(edge.first, edge.second);
        });
    };
    auto distance = search();
    CHECK(distance.distance[1] == 0);
    CHECK(distance.distance[4] == nxminer::Unreachable);
    CHECK(distance.previous[4] == -1);
    connect(0, 3);  // Only a real ramp connects the layers.
    distance = search();
    CHECK(distance.distance[4] == 3000);
    CHECK(distance.previous[4] == 3);
    CHECK(distance.previous[3] == 0);
    CHECK(distance.previous[0] == 1);
}

void gems_allow_six_extra_route_cells_inclusively_and_win_equal_distance() {
    Grid map(12, 3);
    map.field(1, 1, 3);
    map.field(7, 1, 1, 2);
    const auto fields = map.fields();
    auto distance = map.routes(map.at(0, 1)).distance;
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    const int ordinary = map.at(1, 1), gems = map.at(7, 1);
    CHECK(distance[ordinary] == 1000 && distance[gems] == 7000);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == gems);
    ++distance[gems];
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == ordinary);
    distance[gems] = distance[ordinary];
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == gems);
    // A configurable budget keeps the same inclusive comparison, including zero.
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed, 4, 3, 0).cell == gems);
    ++distance[gems];
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed, 4, 3, 0).cell == ordinary);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed, 4, 3, 1).cell == gems);
}

void mixed_field_targets_the_gem_cell_instead_of_its_ordinary_edge() {
    Grid map(12, 3);
    map.field(1, 1, 10);
    map.ore[map.at(7, 1)] = map.ore[map.at(10, 1)] = 2;
    auto fields = map.fields();
    const auto distance = map.routes(map.at(0, 1)).distance;
    CHECK(fields.list.size() == 1);
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(7, 1));
    CHECK(nxminer::choose_in_field(fields.list[0].cells, map.ore, distance, claimed).cell == map.at(7, 1));
    // Replace the near gems with ore in this fixture to preserve one mixed field:
    // its remaining far gems must not promote the whole field.
    map.ore[map.at(7, 1)] = 1;
    fields = map.fields();
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(1, 1));
    CHECK(nxminer::choose_in_field(fields.list[0].cells, map.ore, distance, claimed).cell == map.at(1, 1));
}

void only_reachable_live_unclaimed_resources_enter_the_comparison() {
    Grid map(12, 3);
    map.field(1, 1, 3);
    map.field(7, 1, 1, 2);
    map.field(9, 1, 1, 2);
    const auto fields = map.fields();
    const auto original = map.routes(map.at(0, 1)).distance;
    auto distance = original;
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    const int ordinary = map.at(1, 1), nearGem = map.at(7, 1), farGem = map.at(9, 1);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == nearGem);
    claimed[nearGem] = 1;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == ordinary);
    for (int x = 1; x <= 3; ++x) claimed[map.at(x, 1)] = 1;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == farGem);
    claimed[farGem] = 1;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == -1);

    std::fill(claimed.begin(), claimed.end(), 0);
    for (int x = 1; x <= 3; ++x) distance[map.at(x, 1)] = nxminer::Unreachable;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == nearGem);
    distance[nearGem] = distance[farGem] = nxminer::Unreachable;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == -1);
    distance[ordinary] = original[ordinary];
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == ordinary);

    distance = original;
    map.ore[nearGem] = map.ore[farGem] = 0;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == ordinary);
    for (int x = 1; x <= 3; ++x) map.ore[map.at(x, 1)] = 0;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == -1);
    map.ore[farGem] = 2;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == farGem);
}

void gem_budget_counts_the_route_around_a_wall() {
    Grid map(12, 10);
    for (int y = 0; y < 9; ++y) map.passable[map.at(3, y)] = false;
    map.field(4, 1, 1, 2);
    map.field(0, 6, 3);
    const auto fields = map.fields();
    auto distance = map.routes(map.at(1, 1)).distance;
    const int gems = map.at(4, 1), ordinary = map.at(1, 6);
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    CHECK(distance[gems] > distance[ordinary] + 6000);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == ordinary);
    // The same planar locations become worthwhile only after a shorter route opens.
    map.passable[map.at(3, 5)] = true;
    distance = map.routes(map.at(1, 1)).distance;
    CHECK(distance[gems] > distance[ordinary]);
    CHECK(distance[gems] <= distance[ordinary] + 6000);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == gems);
}

void ordinary_capacity_is_filtered_before_computing_the_gem_budget() {
    Grid map(12, 6);
    map.field(1, 1, 3);
    map.field(1, 4, 3);
    map.field(9, 1, 1, 2);
    auto fields = map.fields();
    const auto distance = map.routes(map.at(0, 1)).distance;
    const int nearOre = map.at(1, 1), eligibleOre = map.at(1, 4), gems = map.at(9, 1);
    CHECK(distance[gems] > distance[nearOre] + 6000);
    CHECK(distance[gems] <= distance[eligibleOre] + 6000);
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    reservations[fields.at[nearOre]] = 1;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == gems);
    // A too-small field is likewise ineligible as the ordinary reference.
    map.ore[map.at(3, 1)] = 0;
    fields = map.fields();
    std::fill(reservations.begin(), reservations.end(), 0);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == gems);
}

void bound_trip_stays_in_its_field_even_after_ordinary_capacity_shrinks() {
    Grid map(12, 6);
    map.field(1, 1, 2);
    map.field(5, 1, 1, 2);
    map.field(1, 4, 3);
    const auto fields = map.fields();
    const auto distance = map.routes(map.at(0, 1)).distance;
    const auto& bound = fields.list[fields.at[map.at(1, 1)]];
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    CHECK(nxminer::capacity(bound.ordinary) == 0);
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(5, 1));
    CHECK(nxminer::choose_in_field(bound.cells, map.ore, distance, claimed).cell == map.at(1, 1));
    claimed[map.at(1, 1)] = 1;
    CHECK(nxminer::choose_in_field(bound.cells, map.ore, distance, claimed).cell == map.at(2, 1));
    claimed[map.at(2, 1)] = 1;
    CHECK(nxminer::choose_in_field(bound.cells, map.ore, distance, claimed).cell == -1);
    std::fill(claimed.begin(), claimed.end(), 0);
    auto blocked = distance;
    for (int cell : bound.cells) blocked[cell] = nxminer::Unreachable;
    CHECK(nxminer::choose_in_field(bound.cells, map.ore, blocked, claimed).cell == -1);
}

void gem_comparison_is_stable_for_every_candidate_field_order() {
    Grid map(18, 3);
    map.field(1, 1, 3);
    for (int x : {7, 10, 13}) map.field(x, 1, 1, 2);
    auto fields = map.fields();
    auto distance = map.routes(map.at(0, 1)).distance;
    // Equal gems use the lower cell id. A second +6 hop must not extend the budget.
    distance[map.at(10, 1)] = 7000;
    distance[map.at(13, 1)] = 13000;
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    int permutations = 0;
    do {
        CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(7, 1));
        std::vector<int> cells;
        for (auto& field : fields.list) {
            std::reverse(field.cells.begin(), field.cells.end());
            cells.insert(cells.end(), field.cells.begin(), field.cells.end());
        }
        CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(7, 1));
        CHECK(nxminer::choose_in_field(cells, map.ore, distance, claimed).cell == map.at(7, 1));
        std::reverse(cells.begin(), cells.end());
        CHECK(nxminer::choose_in_field(cells, map.ore, distance, claimed).cell == map.at(7, 1));
        ++permutations;
    } while (std::next_permutation(fields.list.begin(), fields.list.end(),
        [](const nxminer::Field& a, const nxminer::Field& b) { return a.id < b.id; }));
    CHECK(permutations == 24);
}

void gem_budget_does_not_overflow_large_reachable_distances() {
    Grid map(10, 3);
    map.field(1, 1, 3);
    map.field(7, 1, 1, 2);
    const auto fields = map.fields();
    std::vector<int> distance(map.ore.size(), nxminer::Unreachable);
    std::vector<int> reservations(fields.list.size(), 0), claimed(map.ore.size(), 0);
    distance[map.at(1, 1)] = nxminer::Unreachable - 3000;
    distance[map.at(7, 1)] = nxminer::Unreachable - 1000;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(7, 1));
    distance[map.at(7, 1)] = nxminer::Unreachable;
    CHECK(nxminer::choose(fields, map.ore, distance, reservations, claimed).cell == map.at(1, 1));
}

int main() {
    ordinary_capacity_boundaries();
    third_miner_skips_eight_cell_field_with_same_frame_reservations();
    three_cells_accept_one_and_two_cells_accept_none();
    seven_cells_do_not_round_up_to_two_miners();
    one_live_gem_is_still_gems_and_ordinary_reservation_cap_does_not_apply();
    routed_distance_beats_geometrically_nearer_field_behind_wall();
    unreachable_field_never_gets_straight_line_fallback();
    strict_eight_neighbours_and_bidirectional_edges_define_fields();
    depleted_bridge_splits_field_and_reservations_can_be_remapped();
    claimed_cell_is_not_reissued_and_equal_routes_have_stable_ties();
    bridge_deck_and_ground_do_not_connect_without_real_ramp_edge();
    gems_allow_six_extra_route_cells_inclusively_and_win_equal_distance();
    mixed_field_targets_the_gem_cell_instead_of_its_ordinary_edge();
    only_reachable_live_unclaimed_resources_enter_the_comparison();
    gem_budget_counts_the_route_around_a_wall();
    ordinary_capacity_is_filtered_before_computing_the_gem_budget();
    bound_trip_stays_in_its_field_even_after_ordinary_capacity_shrinks();
    gem_comparison_is_stable_for_every_candidate_field_order();
    gem_budget_does_not_overflow_large_reachable_distances();
    std::cout << "PASS: 19 miner core contract tests\n";
}
