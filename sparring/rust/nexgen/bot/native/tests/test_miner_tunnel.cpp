// Standalone tunnel length/direction/route selection regressions.
#include "../miner_core.hpp"
#include <cassert>
#include <iostream>

int main() {
    using namespace nxminer;
    for (int facing = 0; facing < 8; ++facing)
        for (int direction = 0; direction < 8; ++direction) {
            const int turn = (direction - facing + 8) % 8;
            assert(tunnel_mouth_allows(direction, facing) ==
                   (turn == 0 || turn == 1 || turn == 2 || turn == 6 || turn == 7));
        }
    assert(!tunnel_mouth_allows(8, 0));
    assert(!tunnel_mouth_allows(0, -1));

    // Installed blitz_minden_2v2.map, tube 0. Native A* charges 18 cells;
    // actual movement follows these 33 segments, including four diagonals.
    const int faces[] = {0,0,0,7,7,7,7,6,6,6,6,6,6,6,6,6,
                         0,0,0,0,0,0,0,0,0,0,0,2,2,2,2,2,2,-1};
    assert(tunnel_distance(48, 64, 41, 46, faces, 33, 34) == 34656);
    assert(tunnel_distance(48, 64, 40, 46, faces, 33, 34) == Unreachable);
    assert(tunnel_distance(48, 64, 41, 46, faces, 0, 34) == Unreachable);
    assert(tunnel_distance(48, 64, 41, 46, faces, 34, 34) == Unreachable);
    const int malformed[] = {8, -1};
    assert(tunnel_distance(0, 0, 1, 0, malformed, 1, 2) == Unreachable);
    const int missingTerminator[] = {2, 2};
    assert(tunnel_distance(0, 0, 1, 0, missingTerminator, 1, 2) == Unreachable);

    // A winding tunnel must not outrank a shorter ordinary overground route.
    auto routes = graph_routes(4, 0, [](int from, auto emit) {
        if (from == 0) { emit(1, 1000); emit(2, 30000); }
        if (from == 1) emit(3, 34656);
        if (from == 2) emit(3, 1000);
    });
    assert(routes.distance[3] == 31000 && routes.previous[3] == 2);
    // A tunnel-only destination remains reachable through its explicit edge.
    assert(routes.distance[1] == 1000);
    auto tunnelOnly = graph_routes(3, 0, [](int from, auto emit) {
        if (from == 0) emit(1, 1000);
        if (from == 1) emit(2, 34656);
    });
    assert(tunnelOnly.distance[2] == 35656);
    std::cout << "75 tunnel geometry and routing regressions passed\n";
}
