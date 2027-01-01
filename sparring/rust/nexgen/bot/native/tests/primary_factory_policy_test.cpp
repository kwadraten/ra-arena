#include "primary_factory_policy.hpp"
#include <cassert>
#include <iostream>
using namespace nxprimary;
int main() {
    Mode mode = Mode::Default;
    assert(parseMode(" nearestEnemy ; comment", mode) && mode == Mode::NearestEnemy);
    assert(parseMode("FARTHESTENEMY", mode) && mode == Mode::FarthestEnemy);
    assert(!parseMode("far", mode) && mode == Mode::FarthestEnemy);
    assert(!parseMode(" ", mode));
    assert(parseMode("Default", mode) && mode == Mode::Default);
    assert(choose(mode, {1000, 9000}, 1, 900) == -1);
    assert(choose(Mode::NearestEnemy, {1000, 9000}, 1, 900) == 0);
    assert(choose(Mode::FarthestEnemy, {1000, 9000}, 0, 900) == 1);
    assert(choose(Mode::FarthestEnemy, {1000, Unreachable}, 0, 900) == -1);
    assert(choose(Mode::NearestEnemy, {Unreachable, Unreachable}, 0, 900) == -1);
    assert(choose(Mode::NearestEnemy, {1000, 1000}, 1, 900) == -1);
    assert(choose(Mode::NearestEnemy, {1000, 9000}, 1, 100) == -1);
    assert(choose(Mode::NearestEnemy, {8000, 9000}, 1, 900) == -1);
    assert(choose(Mode::NearestEnemy, {97000, 100000}, 1, 900) == -1);
    assert(choose(Mode::NearestEnemy, {8000, 9000}, 1, 0, true) == 0);
    assert(choose(Mode::NearestEnemy, {1000, Unreachable}, 1, 0) == 0);
    assert(choose(Mode::NearestEnemy, {1000, 9000}, -1, 0) == 0);
    assert(choose(Mode::NearestEnemy, {1000}, -1, 900) == -1);
    std::cout << "18 primary factory policy checks passed\n";
}
