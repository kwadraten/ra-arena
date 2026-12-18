// polaris — RA Arena C++20 bot.  Plays Russia (side 8) on all four ladder maps.
//
// The decision loop is split into four parts:
//   world.h / world.cpp  observation model, map memory, object tracking, navigation, order book
//   eco.h                MCV opening, building placement, production, rally points, repairs
//   mil.h                army roles, attack waves, base defence, scouting, harvesters
//   main.cpp             per-step orchestration
//
// Every order is either a candidate id of the current step or an r: request whose target cell
// is present in the current terrain sample, which the engine can never reject.

#include "mil.h"

#include <exception>
#include <string>
#include <vector>

namespace {

polaris::World g_world;

std::vector<std::string> decide(const ra_arena::Value& view) {
    polaris::World& w = g_world;
    polaris::OrderBook ob;
    try {
        w.begin_step(view);
        ob.cap = w.step.max_orders;
        ob.tick = w.step.tick;
        if (polaris::handle_opening(w, ob)) return ob.out;
        polaris::handle_placement(w, ob);
        polaris::handle_production(w, ob);
        polaris::handle_rally(w, ob);
        polaris::handle_military(w, ob);
        polaris::handle_harvesters(w, ob);
        polaris::handle_repairs(w, ob);
    } catch (const std::exception&) {
        return {};
    } catch (...) {
        return {};
    }
    return ob.out;
}

}  // namespace

int main() {
    return ra_arena::run(decide, {"polaris", "1.0.0"});
}
