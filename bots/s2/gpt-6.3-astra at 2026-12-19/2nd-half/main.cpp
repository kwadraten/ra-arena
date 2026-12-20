#include "industry.hpp"
#include "tactics.hpp"

int main(){
    tigris::Memory memory;
    return ra_arena::run([&](const ra_arena::Value& view){
        tigris::Turn turn(memory,view);
        tigris::Industry(turn).run();
        tigris::Tactics(turn).run();
        return turn.finish();
    },{.name="Tigris",.version="2.0.0",.match_info=true,.binary_visuals=true});
}
