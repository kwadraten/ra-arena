#include "ra_cleanup.hpp"
#include "ra_doctrine.hpp"
#include "ra_shared.hpp"
#include "ra_deployment.hpp"
#include "macro.hpp"
#include "tactics.hpp"

int main() {
    ra_sparring::Cleanup cleanup;
    ra_sparring::Veterans veterans;
    ra_sparring::CountryDoctrines doctrines{ra_sparring::Doctrine::France, ra_sparring::Doctrine::Iraq};
    themelios::Macro macro;
    themelios::Tactics tactics;
    ra_sparring::Field field;
    ra_sparring::Deployment deployment;
    return ra_arena::run([&](const ra_arena::Value& view, const ra_arena::TerrainGrid& grid) {
        using namespace ra_sparring;
        Orders orders(view, &grid);
        veterans.plan(view, orders);
        cleanup.plan(view, orders);
        if (doctrines.plan(view, grid, orders)) return orders.take();
        field.observe(view, &grid);
        const ArmsPlan arms(view, base_position(view, opening_family(view)));
        const auto hints = tactics.prepare_hints(view, arms);
        macro.plan(view, orders, arms, field, hints);
        deployment.plan(view, orders, grid);
        if (orders.remaining()) tactics.plan(view, orders, field, &deployment);
        field.rally_producer(view, orders);
        return orders.take();
    }, {.name = "Themelios", .version = "0.1.0", .binary_map_knowledge = true});
}
