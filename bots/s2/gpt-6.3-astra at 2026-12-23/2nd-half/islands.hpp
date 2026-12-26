#pragma once
#include "support.hpp"

namespace tide {
struct Islands {
    enum Phase { Await, Load, Cross, Landed } phase=Await;
    static constexpr Pos oil[]={{72,73},{78,72},{71,79},{96,95},{90,96},{97,90}};
    static constexpr Pos beach[]={{115,82},{76,44},{45,79},{84,116}};
    static constexpr Pos flank[]={{121,84},{78,50},{51,78},{90,120}};
    Pos dock;
    int dog=0,engineers=0,sent=0,loadStarted=0,sailTime=0,failed=-1000,lastUnload=-1000;
    int sorties=0,guardReady=-1;
    bool embarked=false, airFallback=false, replacement=false;
    int islandFactory=-1, reinforcements=0;
    int radOrdered=0,baseGuard=-1,centralTroops=0;
    bool convoy=false;
    int passengers() const {return convoy?5:6;}
    unordered_map<int,int> next;
    unordered_map<int,int> reservation;
    int airAlert=-10000, landedThreat=-10000, airships=0;

    Pos rendezvous(const World& w,Pos from) const {
        const auto* b=w.own("NAHAND");
        if(!b) return w.home;
        Pos out=w.home;
        double best=1e8;
        for(auto p:w.samples) {
            const Cell& c=w.cell(p);
            if(!(c.pass&1) || c.blocked || c.kind==5 || d2(b->p,p)>49) continue;
            int free=0;
            for(int x=-1;x<=1;x++) for(int y=-1;y<=1;y++) {
                const auto& s=w.cell(p+Pos{x,y});
                if(s.pass>=0 && (s.pass&1) && !s.blocked) free++;
            }
            double cost=dist(p,b->p+Pos{1,2})+.52*dist(from,p)-.83*free;
            if(cost<best) {out=p;best=cost;}
        }
        return out;
    }
    void navigate(World& w,const Unit& u,Pos p,int gap=8,bool attack=false) {
        if(w.tick<next[u.uid] || (u.moving && u.still<8 && (!u.dest.valid() || d2(u.dest,p)<16))) return;
        if(w.march(u,p,attack)) next[u.uid]=w.tick+gap;
    }
    bool onIsland(Pos p) const {
        return p.x>=62 && p.x<=105 && p.y>=61 && p.y<=105;
    }
    void ferry(World& w,const Unit& ship) {
        if(phase==Await) {
            dock=rendezvous(w,ship.p); phase=Load; loadStarted=w.frame;
        }
        int n=ship.occupants;
        if(phase==Load) {
            int elapsed=w.frame-loadStarted;
            bool complete=engineers>=passengers() && w.pending("SENGINEER")==0 && w.count("SENGINEER")==0 &&
                          (!convoy || (radOrdered && w.pending("DESO")==0 && w.count("DESO")==0));
            if(complete && guardReady<0) guardReady=w.frame;
            if(n>=passengers()+2 || (n>=4 && complete && w.frame-guardReady>=140) || (n>=4 && elapsed>1400) || (n>=1 && elapsed>2050)) {
                phase=Cross; sailTime=w.frame; next[ship.uid]=0; ++sorties;
            } else {
                if(!embarked && d2(ship.p,dock)>4 && elapsed<600) {
                    navigate(w,ship,dock); return;
                }
                embarked=true;
                for(auto& u:w.units) if((engineer(u.type) || u.type=="DOG" || (convoy && u.type=="DESO")) && w.tick>=next[u.uid] && !onIsland(u.p)) {
                    if(u.mission=="Enter" && u.still<12) continue;
                    if(w.board(u,ship)) next[u.uid]=w.tick+8;
                }
                return;
            }
        }
        if(phase==Cross) {
            if(n==0) {phase=Landed;return;}
            Pos dst=w.spawn<2?Pos{88,79}:Pos{84,89};
            const Cell& c=w.cell(ship.p);
            if(onIsland(ship.p) && (c.pass&1) && (dist(ship.p,dst)<4 || ship.still>=6 || w.frame-sailTime>1350)) {
                if(w.tick>=lastUnload+7 && ship.mission!="Unload" && w.act(ship,"unload")) lastUnload=w.tick;
            } else if(ship.mission!="Unload") {
                if(w.frame-sailTime>1250 && ship.still>=8) dst=w.spawn<2?Pos{99,81}:Pos{73,93};
                navigate(w,ship,dst);
            }
        }
    }
    void capture(World& w) {
        // Follow the engineers with a pair of sentries. Being first to the
        // derricks only pays if the other ferry cannot immediately retake them.
        set<SV> pursued;
        int guard=0;
        for(auto& u:w.units) if(u.type=="DOG" && onIsland(u.p)) {
            Pos hold=guard++?Pos{77,76}:Pos{93,91};
            const Unit *best=nullptr;
            double value=-1e8;
            for(auto& e:w.enemies) if(e.inf() && onIsland(e.p)) {
                double z=(engineer(e.type)?75.:40.)-dist(u.p,e.p)-(pursued.count(e.id)?15:0)+(u.target==e.id?6:0);
                if(z>value) {best=&e; value=z;}
            }
            if(best) {
                pursued.insert(best->id);
                if(best->id!=u.target && !w.attack(u,*best)) navigate(w,u,best->p,3,true);
            } else if(d2(u.p,hold)>16) navigate(w,u,hold,10,true);
        }
        set<int> occupied;
        for(auto& b:w.buildings) if(b.type=="CAOILD") occupied.insert(b.p.key());
        // First reserve destinations for passengers who have already landed.
        // The order in units[] can change each time another passenger exits.
        for(const auto& u:w.units) if(engineer(u.type) && onIsland(u.p) && reservation.count(u.uid)) {
            int i=reservation[u.uid];
            if(!occupied.insert(oil[i].key()).second) reservation.erase(u.uid);
        }
        for(auto& u:w.units) if(engineer(u.type) && onIsland(u.p)) {
            int i=reservation.count(u.uid)?reservation[u.uid]:-1;
            if(i==-1) {
                i=-1;
                for(int j=0;j<6;j++) if(!occupied.count(oil[j].key()) && (i==-1 || d2(u.p,oil[j])<d2(u.p,oil[i]))) i=j;
                if(i<0) continue;
                reservation[u.uid]=i; next[u.uid]=0;
            }
            Pos p=oil[i]; occupied.insert(p.key());
            if(next[u.uid]>w.tick || ((u.mission=="Enter" || u.mission=="Capture") && u.still<15)) continue;
            const Unit* target=nullptr;
            for(auto& n:w.neutral) if(n.type=="CAOILD" && n.p==p) target=&n;
            if(!target) for(auto& n:w.enemies) if(n.type=="CAOILD" && n.p==p) target=&n;
            if(target && w.act(u,"capture",target->id)) next[u.uid]=w.tick+8;
            else navigate(w,u,p);
        }
    }
    void sentries(World& w) {
        int assigned=0;
        for(const Unit& u:w.units) if(u.type=="DESO" && (onIsland(u.p) || phase>=Cross)) {
            bool mid=onIsland(u.p);
            bool west=(w.spawn<2);
            if(mid && (assigned++&1)) west=!west;
            Pos hold=mid?(west?Pos{75,76}:Pos{94,92}):lerp(w.home,w.firstGuess,.06);
            int near=0,friendly=0;
            const Unit* best=nullptr; double value=-1e9;
            for(auto& e:w.enemies) if((e.inf() || ferryType(e.type)) && onIsland(e.p)==mid && dist(u.p,e.p)<28) {
                double d=dist(u.p,e.p);
                if(d<8 && e.inf() && e.type!="DESO") near++;
                double s=(engineer(e.type)?30:e.inf()?20:0)-d;
                if(s>value) {value=s;best=&e;}
            }
            for(auto& e:w.units) if(engineer(e.type) && dist(u.p,e.p)<11) ++friendly;
            bool station=convoy && ((mid && d2(u.p,hold)<=10) || (!mid && d2(u.p,hold)<18));
            if(u.deployed) {
                if(((!near && !station) || friendly) && w.tick>=next[u.uid]+8 && w.act(u,"deploy")) next[u.uid]=w.tick+4;
            } else if(!friendly && (near>=3 || station) && w.tick>=next[u.uid] && w.act(u,"deploy")) next[u.uid]=w.tick+5;
            else if(best && best->inf()) {
                if(u.target!=best->id && !w.attack(u,*best)) navigate(w,u,best->p,4,true);
            } else if(d2(u.p,hold)>8) navigate(w,u,hold,5);
        }
        centralTroops=assigned;
    }
    void run(World& w) {
        if(unsigned(w.spawn)>=4) return;
        convoy=w.country=="Russians";
        if(w.own("SAPC")) ferry(w,*w.own("SAPC"));
        capture(w);
        sentries(w);
        int air=0,water=0,aa=0;
        for(auto& e:w.enemies) {
            if(e.air() && !oneOf(e.type,{"PDPLANE","SPYP","ASW"})) ++air;
            if(e.sea() && !ferryType(e.type)) ++water;
            if(oneOf(e.type,{"HTK","NAFLAK","NASAM","YAGGUN","FV","GGI","YTNK","FLAKT","AEGIS","HYD"})) ++aa;
            if((e.inf() || oneOf(e.type,{"LCRF","SAPC","YHVR"})) && onIsland(e.p)) landedThreat=w.frame;
        }
        if(air) airAlert=w.frame;
        const int income=w.count("CAOILD");
        const bool lab=w.count("NATECH"), gun=w.count("NAWEAP"), radar=w.count("NARADR"), yard=w.count("NAYARD");
        if(!sent && !yard && w.frame>2500) airFallback=true;
        // Use the build radius of the surviving derricks to hire a local
        // engineer if the first landing had to split the central fields.
        bool contest=income>0 && income<6 && w.frame>3900 && w.frame<22500 &&
                     reinforcements<6 && (w.frame-landedThreat>300 || convoy);
        const Unit* outpost=nullptr;
        for(const auto& b:w.buildings) if(b.type=="NAHAND" && onIsland(b.p)) outpost=&b;
        if(outpost && !(*outpost)["underConstruction"].boolean()) {
            if(islandFactory!=outpost->uid && outpost->cap("primary_factory")) {
                if(w.request(*outpost,"primary_factory",req::primary_factory(w.tick,outpost->id))) islandFactory=outpost->uid;
            } else if(convoy && centralTroops<2 && income && w.cash>400 && w.count("DESO")<4) w.produce("DESO");
            else if(contest && w.cash>=300 && w.count("SENGINEER")==0 && w.produce("SENGINEER")) ++reinforcements;
        }
        if(!income && w.frame>4250 && w.frame<10000 && !w.count("SENGINEER") && !replacement &&
           (phase==Landed || (phase==Cross && !w.count("SAPC")))) {
            if(w.cash<1400) for(auto& q:w.prod) if(q.type=="NAWEAP" || q.type=="NATECH") w.control("cancel",q.type);
            replacement=true;
            phase=Await; embarked=false; engineers=3;dog=1;guardReady=-1;
            if(!w.count("SAPC")) sent=0;
        }
        for(auto& u:w.units) if(u.type=="DOG" && !yard && !sent) {
            Pos p=beach[w.spawn];
            if(w.frame>1250 && (w.seen(w.coast()) || w.frame>1800)) p=flank[w.spawn];
            if(d2(u.p,p)>1) navigate(w,u,p);
        }
        if(!yard) for(auto& q:w.prod) if(q.type=="NAYARD" && q.state=="ready" && w.tick-failed>10) {
            bool any=false;
            for(auto& a:w.actions) if(a.kind=="place" && a.type=="NAYARD") any=true;
            if(!any) failed=w.tick;
        }
        if(!w.busy("building") && (airFallback || !(sorties && !income && w.cash<2100 && !lab))) {
            if(!w.power || w.spare<0) w.produce(lab?"NANRCT":"NAPOWR");
            else if(!w.count("NAHAND")) w.produce("NAHAND");
            else if(!yard && w.tick-failed>15 && !airFallback) w.produce("NAYARD");
            else if(!radar) w.produce("NARADR");
            else if(convoy && !income && w.frame<4200) { /* fund the first escort */ }
            else if(convoy && !outpost && w.count("NAHAND")==1 && income && w.frame<8000) w.produce("NAHAND");
            else if(contest && !outpost && w.count("NAHAND")==1 && w.cash>550) w.produce("NAHAND");
            else if(!gun && (!convoy || income>=4 || w.cash>1700)) w.produce("NAWEAP");
            else if(w.spare<100 && !lab && !airFallback) w.produce("NAPOWR");
            else if(!lab && (income>0 || w.cash>2150 || airFallback)) w.produce("NATECH");
            else if(lab && !w.count("NANRCT") && w.cash>2200 && income>1 && w.count("DRED")) w.produce("NANRCT");
        }
        if(airFallback && lab && gun) {
            for(auto& b:w.buildings) if(conyard(b.type) || b.type=="NARADR") w.act(b,"sell");
            if(!airships || w.cash>=2000) airships+=w.produce("ZEP");
        }
        if(!airFallback && !w.busy("infantry")) {
            if(!dog) dog+=w.produce("DOG");
            else if(convoy && radar && engineers>=4 && phase<=Load && radOrdered==0) radOrdered+=w.produce("DESO");
            else if(engineers<passengers() && phase<=Load) engineers+=w.produce("SENGINEER");
            else if(!convoy && dog<2 && phase==Load && w.cash>210) dog+=w.produce("DOG");
            else if(convoy && income && phase>=Cross && baseGuard==-1 && !outpost && w.frame>3650 && w.cash>400 && w.produce("DESO")) baseGuard=w.tick;
            else if(radar && income && w.frame-airAlert<1800 && w.count("FLAKT")<2 && w.cash>600) w.produce("FLAKT");
        }
        if(!w.busy("naval")) {
            if(sent==0 || (!w.count("SAPC") && phase==Load && sent<2)) sent+=w.produce("SAPC");
            else if(w.count("SUB")<1 || (water && w.count("SUB")<3 && w.cash>(convoy?2800:1300))) w.produce("SUB");
            else if(w.korea() && air && !w.count("HYD") && income>=2 && w.cash>650) w.produce("HYD");
            else if(lab && w.count("DRED")<3 && (income || w.cash>=2000)) w.produce("DRED");
            else if(income>=3 && w.cash>(convoy && !lab?3800:1900) && w.count("SUB")<(water?6:3)) w.produce("SUB");
        }
        if(income && (w.frame-airAlert<2000 || (!convoy && income>=3 && w.count("HTK")<2 && w.cash>1650)) && w.count("HTK")<(w.enemyCount("ZEP")?5:2) && w.cash>450)
            w.produce("HTK");
        else if(lab && w.count("DRED") && aa<=2 && w.cash>1800 && !w.count("ZEP") && airships<2)
            airships+=w.produce("ZEP");
        if(income && w.spare>=200 && lab && !w.count("NAMISL") && w.cash>2400 && (w.count("DRED") || w.frame>16500)) w.produce("NAMISL");
        if(income && w.spare>=50 && (air || (w.cash>2200 && w.count("DRED"))) && w.count("NAFLAK")<2 && w.cash>640) w.produce("NAFLAK");
        if((w.frame-landedThreat<1000 || convoy) && income && w.count("NALASR")<2 && w.cash>510) w.produce("NALASR");
        for(const Unit& u:w.units) {
            if(u.type=="ZEP") {
                const Unit* best=nullptr;
                double maxScore=-1e8;
                for(const Unit& e:w.enemies) if(significant(e) || mcv(e.type)) {
                    double s=strategic(e.type)-dist(u.p,e.p)*3+(e.id==u.target?50:0);
                    if(s>maxScore) {best=&e; maxScore=s;}
                }
                if(best && (best->id==u.target || w.attack(u,*best))) continue;
                navigate(w,u,w.goal);
            } else if(oneOf(u.type,{"HTK","FLAKT"})) {
                const Unit* best=nullptr;
                for(auto& e:w.enemies) if((e.air() || e.inf()) && d2(w.home,e.p)<30*30 &&
                    (!best || dist(u.p,e.p)<dist(u.p,best->p))) best=&e;
                if(best && u.target!=best->id) w.attack(u,*best);
                if(!best && d2(u.p,w.home)>90) navigate(w,u,w.home,15,true);
            }
        }
    }
};
}
