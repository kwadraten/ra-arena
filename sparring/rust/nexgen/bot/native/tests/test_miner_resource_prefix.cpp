#include "../miner_core.hpp"
#include <cstdlib>
#include <iostream>
#include <random>
#define CHECK(x) do {if(!(x)){std::cerr<<"failed "<<__LINE__<<"\n";std::exit(1);}} while(0)

int main() {
    std::mt19937 rng(20261021);
    int compared=0,assignmentsCompared=0;
    for(int round=0;round<500;++round) {
        const int count=64;
        std::vector<std::vector<std::pair<int,int>>> edges(count);
        for(int i=0;i<180;++i) {
            const int weight=i%23==0?nxminer::Unreachable-100:int(1+rng()%5000);
            edges[rng()%count].push_back({int(rng()%count),weight});
        }
        // Only the ground layer can have resources. Directed bridge/tunnel
        // edges may cross either layer and may leave targets unreachable.
        std::vector<uint8_t> kind(32);
        std::vector<int> cells,claimed(32);
        for(int i=0;i<32;++i) {
            kind[i]=rng()%3;claimed[i]=rng()%4==0;
            if(rng()%4)cells.push_back(i);
        }
        nxminer::Fields fields;
        fields.at.assign(32,-1);
        for(int id=0;id<4;++id) {
            fields.list.push_back(nxminer::Field{});
            fields.list.back().id=id;
        }
        for(int cell=0;cell<32;++cell)if(kind[cell]) {
            const int id=cell%4;
            auto& field=fields.list[id];
            field.cells.push_back(cell);fields.at[cell]=id;
            field.ordinary+=kind[cell]==1;field.gems+=kind[cell]==2;
        }
        const std::vector<int> reservations{int(rng()%5),int(rng()%5),
                                            int(rng()%5),int(rng()%5)};
        auto next=[&](int from,auto emit) {
            for(auto edge:edges[from])emit(edge.first,edge.second);
        };
        for(int source=-1;source<count;source+=3) {
            const auto full=nxminer::graph_routes(count,source,next);
            for(int extra:{-1,0,1000,7000,64000}) {
                const auto expected=nxminer::choose_in_field(cells,kind,full.distance,claimed,extra);
                const auto actual=nxminer::graph_choose_in_field(count,source,cells,kind,claimed,next,extra);
                CHECK(actual.field==expected.field && actual.cell==expected.cell &&
                      actual.distance==expected.distance);
                ++compared;
                for(int perMiner:{0,1,4,8}) {
                    const int minimum=round%7;
                    const auto expectedAssignment=nxminer::choose(fields,kind,full.distance,
                        reservations,claimed,perMiner,minimum,extra);
                    nxminer::Routes selected;
                    const auto actualAssignment=nxminer::graph_choose(count,source,fields,kind,
                        reservations,claimed,next,perMiner,minimum,extra,&selected);
                    CHECK(actualAssignment.field==expectedAssignment.field &&
                          actualAssignment.cell==expectedAssignment.cell &&
                          actualAssignment.distance==expectedAssignment.distance);
                    int steps=0;
                    for(int node=actualAssignment.cell;node>=0;node=selected.previous[node]) {
                        CHECK(++steps<=count);
                        CHECK(selected.distance[node]==full.distance[node]);
                        CHECK(selected.previous[node]==full.previous[node]);
                    }
                    ++assignmentsCompared;
                }
            }
        }
    }
    int oldVisits=0,newVisits=0;
    auto next=[](int from,auto emit) {
        if(from>0)emit(from-1,1000);
        if(from<9999)emit(from+1,1000);
    };
    std::vector<uint8_t> kind(10000);kind[4998]=1;kind[5002]=1;kind[5006]=2;
    const std::vector<int> cells{4998,5002,5006},claimed(10000);
    const auto full=nxminer::graph_routes(10000,5000,[&](int from,auto emit){
        ++oldVisits;next(from,emit);
    });
    for(int extra:{0,4000,5000}) {
        newVisits=0;
        const auto result=nxminer::graph_choose_in_field(10000,5000,cells,kind,claimed,
            [&](int from,auto emit){++newVisits;next(from,emit);},extra);
        const auto expected=nxminer::choose_in_field(cells,kind,full.distance,claimed,extra);
        CHECK(result.cell==expected.cell && result.distance==expected.distance);
        CHECK(newVisits<20);
    }
    CHECK(oldVisits==10000);
    nxminer::Fields fields;
    fields.list.push_back(nxminer::Field{0,2,1,cells});
    nxminer::Routes selected;
    newVisits=0;
    const auto assigned=nxminer::graph_choose(10000,5000,fields,kind,{30},claimed,
        [&](int from,auto emit){++newVisits;next(from,emit);},4,3,5000,&selected);
    const auto expectedAssignment=nxminer::choose(fields,kind,full.distance,{30},claimed,4,3,5000);
    CHECK(assigned.field==expectedAssignment.field && assigned.cell==expectedAssignment.cell &&
          assigned.distance==expectedAssignment.distance);
    CHECK(newVisits<20);
    std::cout<<compared<<" exact in-field choices and "<<assignmentsCompared
             <<" field assignments/paths matched; visits "<<oldVisits<<" -> "<<newVisits<<"\n";
}
