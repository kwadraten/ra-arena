#include "../miner_core.hpp"
#include <cstdlib>
#include <iostream>
#include <random>

#define CHECK(x) do { if(!(x)) { std::cerr<<"failed line "<<__LINE__<<"\n";std::exit(1); } } while(0)

int main() {
    std::mt19937 rng(20261020);
    int compared=0;
    for(int round=0;round<160;++round) {
        const int count=24;
        std::vector<std::vector<std::pair<int,int>>> ordinary(count),reverse(count);
        std::vector<bool> interior(count,false);
        for(int i=0;i<count;++i)interior[i]=(rng()%5)==0;
        for(int i=0;i<100;++i) {
            int from=rng()%count,to=rng()%count,cost=1+rng()%7000;
            if(i%17==0)cost=nxminer::Unreachable-100;
            reverse[to].push_back({from,cost});
            if(!interior[to])ordinary[from].push_back({to,cost});
        }
        auto next=[&](int from,auto emit) {
            for(auto edge:ordinary[from])emit(edge.first,edge.second);
        };
        auto previous=[&](int from,auto emit) {
            for(auto edge:reverse[from])emit(edge.first,edge.second);
        };
        auto inside=[&](int node){return interior[node];};
        for(int source=0;source<count;++source) {
            const auto full=nxminer::graph_routes(count,source,next);
            for(int target=0;target<count;++target) {
                const int expected=nxminer::terminal_distance(full,target,inside,previous);
                const auto entries=nxminer::terminal_entries(count,target,inside,previous);
                CHECK(nxminer::graph_terminal_distance(count,source,entries,next)==expected);
                ++compared;
            }
        }
    }
    // Close destination, large connected map: exact completion does not visit
    // remote nodes. This measures work avoided without adding any search cap.
    int oldVisits=0,newVisits=0;
    auto next=[&](int from,auto emit) {
        if(from>0)emit(from-1,1000);
        if(from<9999)emit(from+1,1000);
    };
    const auto full=nxminer::graph_routes(10000,5000,[&](int from,auto emit) {
        ++oldVisits;next(from,emit);
    });
    const int value=nxminer::graph_terminal_distance(10000,5000,{{5003,0}},
        [&](int from,auto emit){++newVisits;next(from,emit);});
    CHECK(value==full.distance[5003]);
    CHECK(oldVisits==10000 && newVisits<10);
    CHECK(nxminer::graph_terminal_distance(10,-1,{{3,0}},next)==nxminer::Unreachable);
    std::cout<<"PASS: "<<compared<<" exact terminal comparisons; visits "
             <<oldVisits<<" -> "<<newVisits<<"\n";
}
