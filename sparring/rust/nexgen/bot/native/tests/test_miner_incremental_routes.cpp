#include "../miner_core.hpp"
#include <cstdlib>
#include <iostream>
#include <random>
#define CHECK(x) do {if(!(x)){std::cerr<<"failed "<<__LINE__<<"\n";std::exit(1);}} while(0)

int reference(const nxminer::Routes& full,const std::map<int,int>& entries,int limit) {
    int best=nxminer::Unreachable;
    for(const auto& entry:entries) {
        const int node=entry.first,tail=entry.second;
        if(node<0 || node>=int(full.distance.size()) || tail<0 ||
           full.distance[node]==nxminer::Unreachable ||
           full.distance[node]>nxminer::Unreachable-tail)continue;
        best=std::min(best,full.distance[node]+tail);
    }
    return best<=limit?best:nxminer::Unreachable;
}

int main() {
    std::mt19937 rng(20331020);
    int checked=0;
    for(int trial=0;trial<1000;++trial) {
        const int count=16+int(rng()%97);
        std::vector<std::vector<std::pair<int,int>>> edges(count);
        for(int i=0;i<count*4;++i) {
            int from=rng()%count,to=rng()%count;
            if(trial%3==0 && (from<count/2)!=(to<count/2))continue;
            // Directed layers/tunnels, ties, ignored invalid edges and sums
            // near the unreachable sentinel all retain the full-search result.
            int cost=(i%29==0)?nxminer::Unreachable-int(rng()%5000):
                     (i%17==0)?0:1000+int(rng()%4)*414;
            edges[from].push_back({to,cost});
        }
        auto next=[&](int from,auto emit) {
            for(const auto& edge:edges[from])emit(edge.first,edge.second);
        };
        for(int source=-1;source<count;source+=7) {
            const auto full=nxminer::graph_routes(count,source,next);
            nxminer::RouteSearch search(count,source);
            for(int turn=0;turn<35;++turn) {
                std::map<int,int> entries;
                for(int k=0;k<turn%7;++k)
                    entries[int(rng()%(count+2))-1]=(k%4)?int(rng()%8000):0;
                const int limit=(turn%4==0)?0:(turn%4==1)?int(rng()%10000):
                                (turn%4==2)?3000:nxminer::Unreachable;
                CHECK(search.terminal(entries,next,limit)==reference(full,entries,limit));
                const int node=int(rng()%(count+2))-1;
                CHECK(search.cell(node,next)==(node<0 || node>=count?
                    nxminer::Unreachable:full.distance[node]));
                checked+=2;
            }
            // An early bounded rejection must leave the frontier intact for
            // subsequent larger queries and arbitrary target ordering.
            for(int node=count-1;node>=0;--node)
                CHECK(search.cell(node,next)==full.distance[node]);
        }
    }
    int expanded=0;
    auto line=[&](int from,auto emit) {
        ++expanded;
        if(from>0)emit(from-1,1000);
        if(from<9999)emit(from+1,1000);
    };
    nxminer::RouteSearch search(10000,5000);
    CHECK(search.terminal({{5002,1000},{5004,0}},line)==3000);
    CHECK(expanded<8);
    const int first=expanded;
    CHECK(search.terminal({{9000,0}},line,3000)==nxminer::Unreachable);
    CHECK(expanded<12);
    CHECK(search.cell(4998,line)==2000);
    CHECK(search.cell(5006,line)==6000);
    CHECK(expanded<16 && expanded>=first);
    CHECK(search.cell(9999,line)==4999000);
    CHECK(search.cell(0,line)==5000000);
    CHECK(expanded<=10000);
    std::cout<<checked<<" exact incremental terminal/cell comparisons; prefix and resumed frontier passed\n";
}
