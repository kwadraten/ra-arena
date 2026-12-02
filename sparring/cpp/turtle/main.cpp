#include "ra_cleanup.hpp"
#include "ra_deployment.hpp"
#include "ra_field.hpp"
#include "ra_shared.hpp"
#include "turtle_macro.hpp"
#include "turtle_model.hpp"
#include "turtle_tactics.hpp"

int main() {
    ra_sparring::Cleanup cleanup;
    ra_sparring::Veterans veterans;
    ra_sparring::Field field;
    ra_sparring::Deployment deployment;
    ra_turtle::TurtleIntel intel;
    ra_turtle::TurtleMacro macro;
    ra_turtle::Perimeter perimeter;
    ra_turtle::TurtleTactics tactics;

    return ra_arena::run(
        [&](const ra_arena::Value& view, const ra_arena::TerrainGrid& grid) {
            ra_sparring::Orders orders(view, &grid);
            veterans.plan(view, orders);
            cleanup.plan(view, orders);
            field.observe(view, &grid);
            intel.update(view, grid, field);

            // 1. Emergency starting MCV deploy before macro/tactics when we have 0 ConYards
            if (intel.conyards.empty() && !intel.actions.deployMcv.empty() && orders.remaining()) {
                orders.offer(*intel.actions.deployMcv.front());
            }

            // 2. Macro: ready building placements, repairs, Sorian-budgeted eco/tech/defense/army
            if (orders.remaining()) {
                perimeter.plan(view, intel, field, orders);
                macro.plan(view, intel, field, perimeter, orders);
            }

            // 3. Shared Deployment (GGI / E1 deploy & undeploy state machine)
            if (orders.remaining()) {
                deployment.plan(view, orders, grid);
            }

            // 4. Tactics: expansion MCV, backdoor, engineers, garrison, GGIs, QRF/Rear Guard, Advance push
            if (orders.remaining()) {
                tactics.execute(view, grid, intel, field, deployment, orders);
            }

            perimeter.clear_step_views();
            intel.clear_step_views();
            return orders.take();
        },
        {.name = "Turtle", .version = "0.1.0", .binary_map_knowledge = true});
}
