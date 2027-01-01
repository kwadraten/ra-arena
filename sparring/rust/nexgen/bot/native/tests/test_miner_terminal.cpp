// Standalone docking-region regression tests, with no engine or game process.
#include "../miner_core.hpp"
#include <cassert>
#include <iostream>

int main() {
    using namespace nxminer;
    const int inf = Unreachable;
    // Exterior 0 -> 1, target foundation 2 -> 3 -> dock 4. The ordinary
    // graph correctly leaves foundation and exterior beyond it unreachable.
    Routes routes{{0, 1000, inf, inf, inf, inf}, {-1, 0, -1, -1, -1, -1}};
    const auto original = routes.distance;
    auto inside = [](int node) { return node >= 2 && node <= 4; };
    auto reverse = [](int node, auto emit) {
        if (node > 0) emit(node - 1, 1000);
        if (node < 5) emit(node + 1, 1000);
    };
    assert(terminal_distance(routes, 4, inside, reverse) == 4000);
    assert(routes.distance == original); // no mining shortcut through refinery
    assert(terminal_distance(routes, 5, inside, reverse) == inf);

    // A separate static obstacle inside the target foundation remains closed.
    auto obstructed = [](int node, auto emit) {
        if (node == 4) emit(5, 1000);
        if (node == 2) emit(1, 1000);
    };
    assert(terminal_distance(routes, 4, inside, obstructed) == inf);

    // A valid approach on another side competes using the full route prefix.
    routes.distance[5] = 2000;
    assert(terminal_distance(routes, 4, inside, reverse) == 3000);

    // Directed ramp edges must be checked in their actual entrance direction.
    auto oneWayWrong = [](int node, auto emit) {
        if (node == 3) emit(4, 1000);
    };
    routes.distance[5] = inf;
    assert(terminal_distance(routes, 4, inside, oneWayWrong) == inf);

    // Already at the dock, or an ordinary external dock, needs no extension.
    routes.distance[4] = 0;
    assert(terminal_distance(routes, 4, inside, reverse) == 0);
    assert(terminal_distance(routes, 1, inside, reverse) == 1000);
    assert(terminal_distance(routes, -1, inside, reverse) == inf);
    std::cout << "8 terminal docking regressions passed\n";
}
