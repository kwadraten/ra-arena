// Undertow -- a single v2 seat, built on the season 2 minimal C++ bot.
#include "world.hpp"
#include "support.hpp"
#include "site.hpp"
#include "economy.hpp"
#include "land.hpp"
#include "naval.hpp"
#include "beachhead.hpp"
#include "islands.hpp"

namespace tide {
struct Player {
    World world;
    Support support;
    Site site;
    Economy economy;
    Land land;
    NavalPlan sea;
    Beachhead landing;
    Islands islands;
    Fleet fleet;

    vector<string> decide(const Value& view) {
        World& w=world;
        w.update(view);
        support.deploy(w);
        site.run(w);
        support.maintain(w);
        support.specials(w);
        if(w.mode==Naval) {
            landing.run(w);
            sea.run(w);
            fleet.run(w);
        } else if(w.mode==Mega) {
            islands.run(w);
            fleet.run(w);
        } else {
            economy.run(w);
            land.run(w);
        }
        return move(w.orders);
    }
};
}

int main() {
    tide::Player player;
    return ra_arena::run([&](const ra_arena::Value& v){return player.decide(v);},
                         {.name="Undertow",.version="2.0.0",.cache=&player.world.cache});
}
