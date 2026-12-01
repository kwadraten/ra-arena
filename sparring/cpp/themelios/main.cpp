#include "ra_shared.hpp"
#include "macro.hpp"
#include "tactics.hpp"

int main() {
    themelios::Macro macro;
    themelios::Tactics tactics;
    return ra_arena::run([&](const ra_arena::Value& view) {
        ra_sparring::Orders orders(view);
        macro.plan(view, orders);
        if (orders.remaining()) tactics.plan(view, orders);
        return orders.take();
    }, {"Themelios", "0.1.0"});
}
