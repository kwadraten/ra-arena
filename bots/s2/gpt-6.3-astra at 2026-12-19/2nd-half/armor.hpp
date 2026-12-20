#pragma once
#include "core.hpp"

namespace tigris {
// On a short front, structures behind sentry guns are close enough to lure
// every fresh conscript into range. Contest the ore, then attack as a group.
struct Armor {
    Turn& g;
    Memory& m;
    int tanks;
    Armor(Turn& t):g(t),m(t.mem),tanks(t.count("HTNK")){
        if(!g.armorPlan())return;
        if(m.breakthrough<0){
            if(tanks>=5 || (tanks>=3&&g.enemyTanks<2&&g.frame>10100) || g.frame>15900)m.breakthrough=g.tick;
        }else if(tanks<2&&g.enemyTanks>=3&&g.tick-m.breakthrough>90&&g.frame<14600)m.breakthrough=-1;
    }
    bool run(const Unit& u){
        if(!g.armorPlan())return false;
        auto& t=g.tr(u);
        if(u.t=="DRON"){
            double best=1e9;const Unit* target=nullptr;
            for(auto& e:g.enemies)if(!e.building&&!air(e.t)&&e.t!="DRON"&&(!e.inf||eng(e.t))){
                double score=dist(e.p,u.p)+.32*dist(e.p,g.home)-(miner(e.t)?5:0);
                if(e.t=="HTNK"&&dist(e.p,g.home)<16)score-=9;
                if(score<best){target=&e;best=score;}
            }
            if(target&&g.focus(u,*target,"attack",18))return true;
            if(!target&&g.frame<8100){g.march(u,g.spawn==0?P{43,101}:P{28,83},false);return true;}
        }
        if(m.breakthrough>=0){
            if(u.t=="HTNK"&&g.enemyInf>=4&&g.tick-t.since>12){
                P stampede;int best=1;
                for(auto& e:g.enemies)if(one(e.t,{"E2","INIT","FLAKT"})&&d2(u.p,e.p)<26){
                    int crowd=0;
                    for(auto& x:g.enemies)if(x.inf&&d2(x.p,e.p)<=3)++crowd;
                    if(crowd>best){best=crowd;stampede=e.p;}
                }
                if(stampede.valid()&&g.march(u,toward(u.p,stampede,dist(u.p,stampede)+2),false)){
                    t.since=g.tick;return true;
                }
            }
            return u.t=="HTNK"&&t.since&&g.tick-t.since<=5;
        }
        P p=toward(g.home,g.goal,6);
        if(g.spawn==1)p={36,88};
        if(g.spawn==0)p={27,76};
        if(u.t=="HTNK"&&g.spawn==0)p={27,82};
        p=p+P{t.serial%3-1,(t.serial/3)%3-1};
        if(g.spawn==0&&u.t=="HTNK"){
            // The exposed side of the shared ore patch is within rifle range
            // of the opposing turrets. Approach its western shoulder instead.
            constexpr P pickets[]={{28,82},{27,82},{27,81},{28,81},{26,82},{26,81}};
            p=pickets[(t.job-1)%6];
            if(u.p.x>=30&&u.p.y>=79&&g.enemy("NALASR")){
                g.march(u,p,false,10);return true;
            }
            if(dist(p,u.p)>3.2){g.march(u,p,false);return true;}
        }
        double range=u.t=="HTNK"?6.6:u.t=="DOG"?5:4.9;
        const Unit* target=nullptr;double best=1e9;
        for(auto& e:g.enemies){
            if(air(e.t)||(u.t=="DOG"&&!e.inf))continue;
            double d=dist(u.p,e.center());
            if(g.spawn==0&&u.t=="HTNK"&&d>5.7)continue;
            if(miner(e.t)&&u.t=="HTNK"&&dist(e.p,g.home)<19&&d<10){target=&e;break;}
            if(d>range&&(e.building||dist(e.p,g.home)>13||d>9))continue;
            double v=d+.03*e.hp-(eng(e.t)?18:miner(e.t)?4:e.inf?0:3);
            if(v<best){target=&e;best=v;}
        }
        if(target&&g.focus(u,*target,"attack",14))return true;
        if(d2(u.p,p)>(u.t=="HTNK"?1:5)||t.order=="attack")g.march(u,p,false,42);
        else if(t.order=="advance"&&u.cap("stop")&&g.push(req::stop(g.tick,u.id),u.id))t.order="stop";
        return true;
    }
};
} // namespace tigris
