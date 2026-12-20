#pragma once
#include "core.hpp"

namespace tigris {
// When the last contact disappears, divide the search among small teams.
// Refresh on a slow clock so that units have time to reach the assigned area.
struct Recon {
    Turn& g;
    Memory& m;
    bool sweeping;
    Recon(Turn& turn):g(turn),m(g.mem){
        sweeping=!g.mainTarget && (m.lastBase<0?g.frame>=2224:g.tick-m.lastBase>=35);
        if(!sweeping){m.sectors.clear();return;}
        if(m.sectors.empty()||g.tick-m.sweepTick>92)plan();
    }
    void plan(){
        m.sweepTick=g.tick;
        m.sectors.clear();
        P origin=m.capital.valid()?m.capital:m.base.valid()?m.base:starts[g.mode][m.guess];
        for(auto& s:m.sites)if(g.tick-s.seen<360&&s.hp>10&&m.sectors.size()<3)m.sectors.push_back(s.p);
        if(m.lastBase<0||g.land){
            if(g.mode==Ice&&g.spawn==0&&!g.explored(starts[Ice][6]))m.sectors.push_back(starts[Ice][6]);
            if(g.mode==Egypt&&g.spawn==1&&!g.explored(starts[Egypt][4]))m.sectors.push_back(starts[Egypt][4]);
            for(auto p:starts[g.mode])if(!g.explored(p)&&dist(p,g.home)>8)m.sectors.push_back(p);
        }
        vector<unsigned char> known(512*512);
        for(auto& r:g.v["exploredTerrain"].array()){
            int y=int(r["y"].integer()),x=int(r["x"].integer());
            for(char c:r["cells"].string()){
                auto cell=ra_arena::decode_explored_cell(c);
                if(P{x,y}.valid()&&cell.kind>=0)known[y*512+x]=(cell.kind==2||cell.kind==3)?2:1;
                ++x;
            }
        }
        vector<pair<double,P>> choices;
        int radius=g.land?62:26;
        for(int y=origin.y-radius;y<=origin.y+radius;y+=4)for(int x=origin.x-radius;x<=origin.x+radius;x+=4){
            P p{x,y};if(!interior(g.mode,p)||known[p.key()]==2)continue;
            int unseen=0,land=0;
            for(int j=-4;j<=4;j+=2)for(int i=-4;i<=4;i+=2){
                P q{x+i,y+j};if(!interior(g.mode,q))continue;
                unseen+=known[q.key()]==0;land+=known[q.key()]==1;
            }
            double v=unseen*.82+min(6,land)*1.4-.7*dist(p,origin);
            if(!unseen)v-=45;
            choices.push_back({v,p});
        }
        sort(choices.begin(),choices.end(),[](auto& a,auto& b){return a.first>b.first;});
        for(auto& [_,p]:choices){
            bool ok=true;
            for(auto q:m.sectors)if(d2(p,q)<90){ok=false;break;}
            if(ok)m.sectors.push_back(p);
            if(m.sectors.size()>=21)break;
        }
        if(m.sectors.empty())m.sectors.push_back(origin);
    }
    P destination(const Unit& u){
        if(!sweeping||m.sectors.empty())return g.goal;
        for(auto& e:g.enemies)if(mcv(e.t))return e.p;
        auto& t=g.tr(u);
        if(g.land&&m.lastBase<0&&t.serial%3&&u.t!="DOG")return g.goal;
        int group=u.t=="ZEP"?0:u.t=="DOG"?t.job-1:t.serial/2;
        auto pick=[&](){return m.sectors[(group+t.sweep)%m.sectors.size()];};
        if(d2(u.p,pick())<18||(g.tick-t.moved>26&&g.tick-t.sent>=7))++t.sweep;
        return pick();
    }
};
} // namespace tigris
