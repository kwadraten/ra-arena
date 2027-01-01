// SPDX-License-Identifier: GPL-3.0-only
// 2027-01-01. Adapters for three unchanged engine-independent NexGen policies.
// No game object pointers or process-global state cross this interface.
#include "miner_core.hpp"
#include "primary_factory_policy.hpp"
#include "sell_prediction.hpp"

namespace {
struct Grid {
    const int width;
    const uint8_t* edges;
    template<class Emit> void each(int from, Emit emit) const {
        const int x=from%width,y=from/width;
        for(int i=0;i<8;i++) {
            if(!(edges[from] & (1u<<i))) continue;
            const int nx=x+nxminer::StepX[i], ny=y+nxminer::StepY[i];
            if(nx>=0 && nx<width && ny>=0 && ny<width)
                emit(ny*width+nx,nxminer::StepCost[i]);
        }
    }
};
}

// A compact square observation graph. Positive trip cells are reserved by peers.
// A reservation sticks to its field, even after the field shrinks.
extern "C" int arena_miner(int width,const uint8_t* edges,const uint8_t* ore,
    int origin,const int* held,int others,int trip,int per,int minimum,int bonus,
    int* route) noexcept try {
    if(width<=0 || width>512 || others<0 || others>4096 || !route || !edges || !ore) return -1;
    const int count=width*width;
    if(origin<0 || origin>=count) return -1;
    Grid g{width,edges};
    std::vector<uint8_t> bits(ore,ore+count);
    auto fields=nxminer::cluster(width,width,bits,[&](int a,int,int d){return (edges[a]>>d)&1;});
    std::vector<int> claims(count,0), occupied(fields.list.size(),0);
    for(int i=0;i<others;++i){
        const int cell=held[i];
        if(cell<0 || cell>=count) continue;
        ++claims[cell];
        if(fields.at[cell]>=0) ++occupied[fields.at[cell]];
    }
    auto neighbours=[&](int cell,auto emit){g.each(cell,emit);};
    nxminer::Choice choice;
    if(trip>=0 && trip<count && fields.at[trip]>=0){
        const auto& field=fields.list[fields.at[trip]];
        choice=nxminer::graph_choose_in_field(count,origin,field.cells,bits,claims,neighbours,bonus);
    }
    if(choice.cell<0)
        choice=nxminer::graph_choose(count,origin,fields,bits,occupied,claims,neighbours,per,minimum,bonus);
    *route=choice.distance;
    return choice.cell;
} catch (...) { return -1; }

// One multi-source search over the same graph, using unit-cost edges from a
// virtual root. The constant offset is removed before the original policy.
extern "C" int arena_primary(int width,const uint8_t* edges,const int* targets,
    int nTargets,const int* perimeters,int nPoints,int nBuildings,int current,
    int elapsed,int farthest,int force) noexcept try {
    if(width<=0||width>512||!edges||nBuildings<2||nBuildings>4096||
       nPoints<=0||nTargets<=0) return -1;
    const int count=width*width;
    Grid g{width,edges};
    auto routes=nxminer::graph_routes(count+1,count,[&](int p,auto emit){
        if(p!=count){g.each(p,emit);return;}
        for(int i=0;i<nTargets;i++) if(targets[i]>=0&&targets[i]<count) emit(targets[i],1);
    });
    std::vector<int> distances(nBuildings,nxprimary::Unreachable);
    for(int i=0;i<nPoints;i++) {
        const int index=perimeters[2*i],p=perimeters[2*i+1];
        if(index>=0&&index<nBuildings&&p>=0&&p<count&&routes.distance[p]!=nxminer::Unreachable)
            distances[index]=std::min(distances[index],routes.distance[p]-1);
    }
    return nxprimary::choose(farthest ? nxprimary::Mode::FarthestEnemy : nxprimary::Mode::NearestEnemy,
                             distances,current,elapsed,force!=0);
} catch (...) { return -1; }

// Arena exposes sampled health, not the private weapon reload queue. Keep
// NexGen's observed-net-loss branch and never fabricate an incoming salvo.
extern "C" double arena_sale(const int* samples,int n,int maxHp,int cycle,
    double buildMinutes,int fresh) noexcept try {
    if(!samples || n<2 || n>1024 || maxHp<=0 || !fresh || cycle<=0 || cycle>10000) return -1;
    nxsell::History history;
    history.retainedFrames=std::max(450,cycle*3+30);
    for(int i=0;i<n;i++) history.observe(samples[2*i],samples[2*i+1]);
    const int now=samples[2*n-2];
    nxsell::Input input;
    input.hp=samples[2*n-1];
    input.maxHP=maxHp;
    input.sellFrames=nxsell::animationFrames(0,0,buildMinutes);
    input.attackers=1;
    input.hasRecentDamage=history.lastHit>=0 && now-history.lastHit<=std::clamp(cycle*2+15,90,450);
    nxsell::applyObservedHistory(input,history,now,cycle,0.);
    const auto decision=nxsell::predict(input);
    return decision.sell ? decision.sellingDeathFrames : -1;
} catch (...) { return -1; }
