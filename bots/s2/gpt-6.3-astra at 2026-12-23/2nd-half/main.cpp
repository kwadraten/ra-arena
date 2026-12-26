// Undertow -- a single v2 seat, built on the season 2 minimal C++ bot.
#include "world.hpp"
#include "support.hpp"
#include "site.hpp"
#include "economy.hpp"
#include "land.hpp"
#include "naval.hpp"
#include "beachhead.hpp"
#include "coastguard.hpp"
#include "expedition.hpp"
#include "raid.hpp"
#include "islands.hpp"

namespace tide {
struct Player {
    World world;
    Support support;
    Site site;
    Economy economy;
    Land land;
    NavalPlan sea;
    Coastguard coast;
    Expedition expansion;
    Raid raid;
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
            if(w.korea()) raid.run(w);
            else if(w.country=="Russians" && !w.forwardYard()) expansion.run(w);
            coast.run(w);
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
                         {.name="Undertow",.version="2.1.0",.cache=&player.world.cache});
}
