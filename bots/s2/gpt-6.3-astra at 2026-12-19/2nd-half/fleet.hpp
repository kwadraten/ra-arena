#pragma once
#include "core.hpp"

namespace tigris {
// Sea approaches to the spawn islands. A cliff can separate a gunner from a
// perfectly visible target. Reposition to a water cell first, then fire.
inline constexpr P coast[2][4][8]={
    {
        {{43,86},{56,118},{45,82},{65,116},{40,85},{74,81},{46,115},{54,118}},
        {{87,69},{113,44},{89,73},{119,52},{83,68},{91,75},{107,40},{78,49}},
        {{121,86},{128,116},{118,87},{155,90},{123,82},{132,118},{124,114},{128,80}},
        {{106,155},{93,126},{125,144},{106,160},{117,153},{100,159},{109,118},{128,134}}
    },{
        {{115,88},{119,63},{107,80},{111,94},{125,62},{137,69},{137,90},{123,100}},
        {{74,50},{101,48},{103,41},{84,59},{70,53},{65,40},{71,26},{96,28}},
        {{57,83},{57,101},{63,87},{54,71},{44,106},{30,100},{25,91},{34,71}},
        {{88,111},{99,124},{79,106},{95,112},{92,135},{67,137},{61,126},{64,113}}
    }
};

struct Fleet {
    Turn& g;
    Memory& m;
    const Unit* dock;
    P capital;
    const P* anchor;
    unordered_map<S,int> locks;
    P formation;
    Fleet(Turn& t):g(t),m(t.mem),dock(g.first("NAYARD")),capital(starts[g.mode][m.guess]),anchor(coast[g.wealth][m.guess%4]){
        if(g.seaRace()){
            int k=0,x=0,y=0;
            for(auto& s:g.units)if(s.t=="SUB"){++k;x+=s.p.x;y+=s.p.y;}
            if(k>0)formation={x/k,y/k};
            // On a confirmed mixed robot/fleet opening, keep the first few
            // boats inside our flak cover. The ships sent to harass the yard
            // must pass this point and can be engaged together.
            bool screenFirst=g.robotDefense()&&(g.enemy("GAROBO")||g.enemy("GAWEAP"));
            if(screenFirst){
                if((k>=5&&g.count("HYD"))||g.frame>13700)m.boatsLaunched=1;
            }else if(k>=4||(k>=3&&g.frame>7420)||g.frame>10200)m.boatsLaunched=1;
        }
    }

    P meeting()const{return g.spawn==0?P{39,94}:P{98,72};}
    void convoy(const Unit& u){
        if(m.patrol==0){
            if(dist(u.p,meeting())>3 && g.tick-g.tr(u).born<55){g.march(u,meeting(),false);return;}
            m.patrol=1;m.embark=g.tick;
        }
        if(m.patrol==1){
            if(g.count("SENGINEER")+g.count("E2")>0&&g.tick-m.embark<55)return;
            m.patrol=2;m.embark=g.tick;
        }
        if(m.patrol==2){
            constexpr P offsets[]={{2,0},{2,2},{-3,3},{5,-3},{-5,3},{0,0}};
            if(g.tick-max(m.embark,g.tr(u).moved)>15){m.embark=g.tick;m.waypoint++;}
            P dest=capital+offsets[m.waypoint%6];
            P aim=capital;
            if(g.diversion()){
                aim=oils[m.guess][1];
                dest=aim+P{(m.waypoint%2)?-2:2,1};
            }
            bool launch=dist(u.p,aim)<3.3 || (dist(u.p,aim)<9&&(u.hp<(g.diversion()?22:50)||g.tick-g.tr(u).moved>12));
            if(launch&&g.self(u,"unload")){m.patrol=3;m.lastDisembark=g.tick;return;}
            g.march(u,dest,false);return;
        }
        if(g.tick-m.lastDisembark<22)return;
        if(g.self(u,"unload")){m.lastDisembark=g.tick;return;}
        scout(u);
    }
    bool marine(const Unit& u){
        if(!g.raid()||g.frame>=6250||m.patrol>=2)return false;
        if(g.frame>4100&&(!g.first("SAPC")||m.total("SAPC")>1))return false;
        if(u.t=="DOG"&&g.frame<2550)return false;
        if(!one(u.t,{"E2","DOG","SENGINEER"})||(u.t=="SENGINEER"&&g.tr(u).job<=2))return false;
        const Unit* boat=g.first("SAPC");
        if(boat&&m.patrol==1){
            if(u.t!="SENGINEER"&&g.tick-m.embark<8)return true;
            if(g.focus(u,*boat,"board",20))return true;
        }
        if(dist(u.p,meeting())>2)g.march(u,meeting(),false);
        return true;
    }
    void scout(const Unit& u){
        static constexpr P sweep[]={{0,0},{-6,-4},{6,5},{4,-4},{-7,7},{10,-3},{-2,10},{-10,1},{5,9},{1,-10},{0,0}};
        auto& r=g.tr(u);
        int n=(r.phase+3*(r.job-1))%11;
        P p=capital+sweep[n];
        if(dist(u.p,p)<3 || (g.tick-r.moved>18&&g.tick-r.since>18) || g.tick-max(r.since,r.born)>130){
            r.since=g.tick;++r.phase;
            p=capital+sweep[(n+1)%11];
        }
        g.march(u,p,false);
    }

    void screen(const Unit& u){
        auto& t=g.tr(u);
        if(g.sea&&!g.outerPort()&&u.t=="HYD"&&g.tick-m.swimmers<450){
            const Unit* target=nullptr;
            double best=28;
            for(auto& e:g.enemies)if(one(e.t,{"GHOST","TANY"})){
                double d=dist(u.p,e.p);
                if(d<best){best=d;target=&e;}
            }
            if(target&&g.focus(u,*target,"attack",6))return;
            if(dock){
                const Unit* guard=nullptr;
                for(auto& h:g.units)if(h.t=="HYD"&&(!guard||d2(h.p,dock->center())<d2(guard->p,dock->center())))guard=&h;
                if(guard==&u){
                    if(dist(u.p,dock->center())>5)g.march(u,toward(dock->center(),u.p,3.5),true);
                    return;
                }
            }
        }
        if(g.seaRace()&&dock){
            if(u.t=="HYD"&&formation.valid()){
                if(dist(u.p,formation)>3)g.march(u,formation,false);
                return;
            }
            if(!m.boatsLaunched&&!g.shipsNearDock){
                P rally=g.spawn==0?P{47,76}:P{83,72};
                if(dist(u.p,rally)>3)g.march(u,rally,true);
                return;
            }
        }
        const Unit* choice=nullptr;
        double best=1e9;
        for(auto& e:g.enemies){
            bool isYard=e.t.ends_with("YARD");
            if(!ship(e.t)&&!isYard)continue;
            if(u.t=="HYD"&&(e.t=="SUB"||e.t=="BSUB"))continue;
            double d=dist(u.p,e.p);
            double v=d*1.3+min(25.,d)*.55+e.hp*.11;
            if(isYard)v+=11;
            if(one(e.t,{"BSUB","CARRIER","DRED","SQD"}))v-=11;
            if(one(e.t,{"SAPC","YHVR","LCRF"})&&dist(g.home,e.p)<32)v-=15;
            if(d<7.4)v-=13;
            if(dock&&dist(dock->p,e.p)<11)v-=12;
            if(locks[e.id]>=max(2,e.hp/12))v+=9;
            if(g.seaRace()&&formation.valid()){
                v=0.34*d+dist(formation,e.p)+e.hp*.082;
                if(d<7.5)v-=17;
                if(isYard)v+=16;
                if(one(e.t,{"SUB","DEST","DRED","BSUB","CARRIER"}))v-=10;
                if(dock&&dist(dock->p,e.p)<16)v-=11;
                if(locks[e.id]>=max(1,(e.hp+15)/16))v+=7;
            }
            if(v<best){best=v;choice=&e;}
        }
        if(choice){
            if(g.focus(u,*choice,"attack",15)){locks[choice->id]++;return;}
            if(g.march(u,choice->p,true))return;
        }
        if(u.t=="HYD"){
            const Unit* front=nullptr;
            for(auto& b:g.units)if(b.t=="DRED"&&(!front||d2(capital,b.p)<d2(capital,front->p)))front=&b;
            if(front){if(dist(u.p,front->p)>5)g.march(u,front->p,true);return;}
        }
        if(g.tick-m.fleetSeen<54 && d2(u.p,m.shipContact)>16){g.march(u,m.shipContact,true);return;}
        if(g.sea&&u.t=="SUB"&&g.frame>=24000&&g.tick-m.lastBase>120&&m.lastBase>=0){
            // Re-check all anchorages, including the sea behind the start, in
            // parallel instead of taking the entire fleet to one waypoint.
            P p=anchor[(t.job+g.tick/135)%8];
            if(dist(p,u.p)>3)g.march(u,p,true);
            return;
        }
        if(g.seaRace()&&u.t=="SUB"&&m.boatsLaunched){
            P p=anchor[0];
            if(g.tick-m.lastShipyard<270)p=m.dockSight;
            else if(m.guess==1)p=g.frame<12000?P{111,44}:anchor[(g.tick/200)%8];
            else if(m.guess==0)p=g.frame<12000?P{60,117}:anchor[(g.tick/200)%8];
            if(dist(p,u.p)>3)g.march(u,p,true);
            return;
        }
        bool patrol=dock && (g.wealth||t.job%4==0 || (g.enemy("BSUB")&&g.count("SUB")<3));
        if(patrol&&t.job%3!=0){
            if(dist(u.p,dock->center())>9)g.march(u,toward(dock->center(),u.p,6),true);
            return;
        }
        int lane=0;
        if(t.job==2)lane=1;
        if(t.job>2)lane=(t.job+g.tick/230)%8;
        if(g.tick-t.moved>100)lane=(lane+2+g.tick/120)%8;
        if(d2(u.p,anchor[lane])>6)g.march(u,anchor[lane],true);
    }

    void battery(const Unit& u){
        auto& r=g.tr(u);
        const bool stalled=g.sea&&g.frame>22000&&g.tick-m.lastBreak>215;
        const bool heavy=g.sea && (m.country=="YuriCountry" || g.enemy("YTNK") || g.enemy("GTGCAN") || g.enemy("SREF") || g.enemy("TTNK")||(m.country=="Germans"&&g.spawn==1));
        if(heavy){
            // A shore full of gattling tanks can hit ships that stop to fire at
            // the *first* shoreline target. Cross their arc before opening up.
            static constexpr P deep[4][4]={
                {{42,80},{41,81},{43,80},{42,81}},
                {{84,73},{83,72},{83,73},{84,74}},
                {{118,83},{117,84},{116,85},{119,82}},
                {{108,163},{107,163},{109,163},{110,162}}
            };
            P post=deep[m.guess][(r.job-1)%4];
            bool flank=m.guess==0 && r.job>=3 && (r.job%4==0||r.job%4==3);
            if(flank)post={61+r.job%4,120};
            if(g.tick-r.born<240&&(!stalled||!r.sweep)){
                if(flank&&u.p.y<113&&u.p.x>66){g.march(u,{83,116},false);return;}
                if(m.guess==0 && !flank&&u.p.x>54 && u.p.y<96 && g.spawn==1){
                    g.march(u,{52,64},false);return;
                }
                if(dist(u.p,post)>1.4&&g.tick-r.born<185){
                    g.march(u,post,false);return;
                }
                r.sweep=1;
            }
        }
        const Unit *inRange=nullptr,*near=nullptr;
        double fire=-1e9,walk=-1e9;
        for(auto& e:g.enemies){
            if(!e.building||e.t.ends_with("WALL"))continue;
            if(e.t=="CAOILD"&&g.mainTarget)continue;
            double d=dist(u.p,e.center());
            double a=e.t.ends_with("CNST")?83:e.t.ends_with("YARD")?60:e.t.ends_with("WEAP")?48:
                     e.t.ends_with("POWR")||e.t=="NANRCT"?42:e.t.ends_with("REFN")?40:aa(e.t)?45:
                     important(e.t)?36:e.t=="CAOILD"?4:28;
            if(heavy&&e.t.ends_with("WEAP")&&g.frame<14500)a=104;
            if(heavy&&e.t.ends_with("POWR"))a=72;
            if(g.sea&&!g.outerPort()&&e.t=="GAROBO"&&g.enemy("ROBO"))a=97;
            if(stalled){
                if(e.t.ends_with("POWR")||e.t=="NANRCT")a+=46;
                if(aa(e.t))a+=39;
                if(e.t.ends_with("WEAP"))a+=34;
            }
            if(e.t.ends_with("YARD") && g.dangerBoats==0 && g.tick<760)a-=15;
            a+=(100-e.hp)*.14;
            if(r.order=="attack"&&d2(r.dest,e.p)<3)a+=9;
            if(d>=8 && d<=24.3 && a-.5*d>fire){fire=a-.5*d;inRange=&e;}
            if(a-.38*d>walk){walk=a-.38*d;near=&e;}
        }
        if(inRange&&(heavy||dist(u.p,capital)<=21.5||inRange->t.ends_with("YARD")||g.tick-r.born>165||g.wealth)
             &&g.focus(u,*inRange,"attack",34))return;
        if(r.order=="attack"&&g.tick-r.sent<17)return;
        if(near&&near->t.ends_with("YARD")&&dist(u.p,near->p)>24&&g.focus(u,*near,"attack",36))return;
        P aim=near?near->center():capital;
        // Only split the battery once it can put a lethal salvo in the air.
        int lane=0;
        if(r.job>=5&&r.job%4==1&&!heavy)lane=1;
        if(g.tick-r.moved>65 && g.tick-r.since>65 && near){r.phase=(r.phase+1)%8;r.since=g.tick;}
        double best=-1e9;P station;
        for(int i=0;i<8;i++){
            P p=anchor[i];double d=dist(aim,p);
            if(d<8.4)continue;
            double score=-.16*dist(u.p,p)-abs(d-18)*.68-22*max(0.,d-22);
            if(i==lane)score+=10;
            if(r.phase>0&&i==r.phase)score+=16;
            if(d2(r.dest,p)<=4&&r.order=="move")score+=3;
            if(score>best){best=score;station=p;}
        }
        if(near&&(!station.valid()||dist(aim,station)>24.2||dist(u.p,station)<2.1)){
            if(g.focus(u,*near,"attack",34))return;
        }
        if(!station.valid())station=anchor[0];
        if(dist(u.p,station)>2.5)g.march(u,station,false);
    }
};
} // namespace tigris
