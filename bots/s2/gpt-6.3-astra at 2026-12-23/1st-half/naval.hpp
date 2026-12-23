#pragma once
#include "support.hpp"
namespace tide {

struct NavalPlan {
    int trained=0, lastTrain=-1000, lastNavalThreat=-5000, lastAttempt=-10000, failed=0;
    int seaRaid=-10000;
    unordered_map<int,Pos> assigned;
    unordered_map<int,int> lastOrder;
    static constexpr Pos wells[4][2]={{{50,106},{51,109}},{{86,49},{84,52}},{{143,93},{145,96}},{{100,149},{83,136}}};
    void oil(World& w) {
        if(w.spawn<0 || w.spawn>3) return;
        set<int> taken;
        auto& targets=wells[w.spawn];
        for(const auto& u:w.buildings) if(u.type=="CAOILD") taken.insert(u.p.key());
        for(const auto& u:w.units) if(engineer(u.type)) {
            Pos& p=assigned[u.uid];
            if(!p.valid() || taken.count(p.key())) {
                p={};
                for(Pos q:targets) if(!taken.count(q.key()) && (!p.valid() || d2(u.p,q)<d2(u.p,p))) p=q;
            }
            if(!p.valid()) continue;
            taken.insert(p.key());
            if(lastOrder.count(u.uid) && w.tick-lastOrder[u.uid]<12 && u.still<7) continue;
            bool sent=false;
            for(const auto& n:w.neutral) if(n.type=="CAOILD" && d2(n.p,p)<=1) {
                if(w.act(u,"capture",n.id)) { sent=true; break; }
            }
            if(!sent && !u.moving && u.mission!="Enter" && u.mission!="Capture") sent=w.march(u,p);
            if(sent) lastOrder[u.uid]=w.tick;
        }
        if(w.count("CAOILD")+w.count("SENGINEER")<2 && (trained<2 || (trained<4 && w.tick-lastTrain>150))
           && w.produce("SENGINEER")) { ++trained;lastTrain=w.tick; }
    }
    void run(World& w) {
        oil(w);
        if(!w.count("NAYARD") && w.spawn>=0 && w.spawn<4) {
            if(!w.count("DOG") && trained>=2) w.produce("DOG");
            constexpr Pos landing[]={{48,88},{90,64},{124,92},{109,150}};
            constexpr Pos side[]={{44,94},{106,50},{126,106},{101,151}};
            for(const Unit& d:w.units) if(d.type=="DOG" && (!d.moving || d.still>=8)) {
                Pos p=landing[w.spawn];
                if(w.frame>2100 && w.seen(w.coast())) p=side[w.spawn];
                if(w.frame>3000 && w.frame%1400>=700) p=landing[w.spawn];
                if(w.frame>5500) {
                    constexpr Pos backup[]={{63,112},{108,48},{124,108},{96,131}};
                    p=backup[w.spawn];
                }
                if(d2(d.p,p)>1 && (!lastOrder.count(d.uid) || lastOrder[d.uid]+9<=w.tick)) {
                    if(w.march(d,p)) lastOrder[d.uid]=w.tick;
                }
            }
        }
        if(auto q=w.queue("building");q && q->type=="NAYARD" && q->state=="ready") {
            bool can=false;
            for(auto& a:w.actions) if(a.kind=="place" && a.type=="NAYARD") can=true;
            if(!can && w.frame-lastAttempt>300) {lastAttempt=w.frame; ++failed;}
        }
        int enemyFleet=0, air=0, land=0;
        for(const auto& e:w.enemies) {
            if(e.sea() && !e.building) { ++enemyFleet; lastNavalThreat=w.frame; }
            if(oneOf(e.type,{"BSUB","CARRIER","DRED","DMISL","CMISL","HORNET","BEAG"})) seaRaid=w.frame;
            if(e.air() && e.type!="SPYP") ++air;
            if(!e.air() && !e.building && !e.sea() && dist(e.p,w.home)<28) ++land;
        }
        int refs=w.count("NAREFN"), yard=w.count("NAYARD"), subs=w.count("SUB"), dreads=w.count("DRED");
        int mines=w.count("HARV"), hyd=w.count("HYD");
        bool lab=w.count("NATECH"), radar=w.count("NARADR");
        bool incoming=w.frame-seaRaid<3600;
        auto make=[&](SV t,int power=0){
            if(w.spare<power && power>0) return w.produce(lab?"NANRCT":"NAPOWR");
            return w.produce(t);
        };
        if(!w.busy("building")) {
            if(!w.power || w.spare<0) make(lab && w.offered("NANRCT")?"NANRCT":"NAPOWR");
            else if(!w.count("NAHAND")) make("NAHAND",10);
            else if(!refs) make("NAREFN",50);
            else if(!yard && w.frame-lastAttempt>400 && failed<2) make("NAYARD",20);
            else if(refs<2 && (!lab || mines<2)) make("NAREFN",50);
            else if(!radar) make("NARADR",50);
            else if(!yard && w.frame-lastAttempt>400) make("NAYARD",20);
            else if(!w.count("NAWEAP")) make("NAWEAP",25);
            else if(!lab) make("NATECH",100);
            else if(!yard && w.count("NAPOWR")<9) make("NAPOWR");
            else if(!w.count("NANRCT") && w.cash>1500) make("NANRCT");
            else if(w.cash>2200 && !w.count("NAINDP")) make("NAINDP",200);
            else if(w.cash>2900 && yard<3) make("NAYARD",20);
        }
        if(!w.busy("naval")) {
            int escorts=max(3,enemyFleet+1);
            bool hot=w.frame-lastNavalThreat<2000;
            if(subs<2 || (hot && subs<min(10,escorts))) w.produce("SUB");
            else if(lab && dreads<2) w.produce("DRED");
            else if(!hyd && (air || w.enemyCount("DEST") || w.enemyCount("CARRIER"))) w.produce("HYD");
            else if(subs<4 && (w.cash>=2000 || hot)) w.produce("SUB");
            else if(lab && subs<7 && (dreads>=3 || hot)) w.produce("SUB");
            else if(lab && dreads<(w.frame>32000?23:w.frame>20000?13:6)) w.produce("DRED");
            else if(lab && subs<12 && w.cash>1050 && (enemyFleet || w.cash>4200)) w.produce("SUB");
            else if(lab && radar && w.cash>1800 && hyd<3) w.produce("HYD");
        }
        if(mines<2 || (mines<4 && w.cash>1650 && (lab || subs>=3))) w.produce("HARV");
        if(incoming && w.count("HTK")<4 && w.cash>450) w.produce("HTK");
        if((air || incoming) && w.spare>=50 && w.count("NAFLAK")<2 && w.cash>900) w.produce("NAFLAK");
        // Flak tracks near the construction yard can acquire incoming cruise
        // missiles automatically, even when the launcher isn't visible.
        for(auto& u:w.units) if(u.type=="HTK" && !u.moving && !u.range && d2(u.p,w.home)>64 && w.tick%10==u.uid%10)
            w.march(u,lerp(w.home,w.firstGuess,.045)+Pos{u.uid%3-1,u.uid/3%3-1});
        if(land) {
            if(w.count("NALASR")<2) w.produce("NALASR");
            if(w.count("E2")<12) w.produce("E2");
            for(auto& u:w.units) if(u.type=="E2") {
                for(auto& e:w.enemies) if(!e.sea() && !e.air() && d2(e.p,w.home)<625 && w.attack(u,e)) break;
            }
        }
    }
};

struct Fleet {
    struct State {
        Pos dest;
        int moved=-100,attack=-100,phase=0;
        Pos fireFrom;
        int reassess=0;
    };
    unordered_map<int,State> states;
    struct Bombard {
        int shots=0, prevHp=101, lastHit=0, skip=0;
    };
    unordered_map<int,Bombard> targets;
    // Deep-water approach and patrol lanes. The islets and cliffs near each
    // starting plateau make a direct march to the opposing MCV unreliable.
    static constexpr Pos stations[4][10]={
        {{68,116},{60,117},{48,116},{39,114},{31,99},{39,86},{43,85},{47,76},{75,81},{84,95}},
        {{87,71},{90,77},{101,82},{118,75},{123,61},{119,50},{110,45},{107,37},{77,47},{77,61}},
        {{119,85},{125,80},{129,77},{146,75},{155,88},{158,93},{150,119},{132,120},{127,115},{116,113}},
        {{92,124},{104,116},{115,117},{127,128},{126,142},{119,154},{108,157},{104,157},{95,159},{78,152}}
    };
    static constexpr Pos channels[4][10]={
        {{116,87},{124,94},{136,89},{141,81},{137,68},{126,62},{112,62},{107,76},{107,81},{110,88}},
        {{70,47},{63,41},{71,27},{86,22},{96,28},{102,40},{100,47},{93,62},{81,58},{73,54}},
        {{45,73},{57,74},{59,77},{64,96},{54,102},{42,105},{30,101},{23,89},{24,79},{35,73}},
        {{86,111},{97,117},{96,130},{89,132},{79,141},{66,136},{64,130},{62,122},{64,111},{77,106}}
    };
    Pos station(const World& w,int i) const {
        if(unsigned(w.foe)>=4) return w.goal;
        const unsigned point=static_cast<unsigned>(i)%10u;
        if(w.mode==Mega) return channels[w.foe][point];
        return stations[w.foe][point];
    }
    static bool water(const Cell& c) { return (c.pass>=0 && (c.pass&32)) || c.kind==2; }
    Pos offShore(const World& w,Pos a,Pos b,double radius,int phase=0) {
        double theta=atan2(a.y-b.y,a.x-b.x)+phase*0.57;
        Pos best; double score=-1e9;
        for(int i=0;i<60;i++) {
            double k=theta+(i%2?1:-1)*((i+1)/2)*.105;
            for(double delta:{0.,2.,-2.,4.,-4.}) {
                Pos p=b+Pos{int(round((radius+delta)*cos(k))),int(round((radius+delta)*sin(k)))};
                if(!p.valid()) continue;
                const Cell& c=w.cell(p);
                if(c.kind>=0 && (!water(c) || c.blocked)) continue;
                double z=-i*.35-abs(delta)*.9-.07*dist(a,p)+(water(c)?2:0);
                if(z>score) {score=z;best=p;}
            }
        }
        return best.valid()?best:b;
    }
    void sail(World& w,const Unit& u,Pos p,bool combat) {
        State& s=states[u.uid];
        if(w.tick-s.moved<6) return;
        if(u.moving && u.still<7 && ((u.dest.valid() && d2(u.dest,p)<16) || (d2(s.dest,p)<12 && w.tick-s.moved<100))) return;
        if(u.still>10 && d2(u.p,p)>12) {
            ++s.phase;
            if(s.phase%2) {
                double best=-1e9;Pos q;
                for(int i=-9;i<=9;++i) for(int j=-9;j<=9;++j) {
                    Pos z=u.p+Pos{i,j};
                    if(!water(w.cell(z)) || w.cell(z).blocked || d2(z,u.p)<9) continue;
                    double sc=-dist(z,p)+.35*dist(z,u.p);
                    if(sc>best) { best=sc;q=z; }
                }
                if(q.valid()) p=q;
            } else p=station(w,u.uid+s.phase/2);
        }
        if(w.march(u,p,combat)) {s.dest=p;s.moved=w.tick;}
    }
    bool shoot(World& w,const Unit& u,const Unit& e) {
        State& s=states[u.uid];
        if(u.target==e.id && (u.moving || u.range || (u.mission=="Attack" && u.still<14))) return true;
        if(w.tick-s.attack<4 && (u.moving || u.mission=="Attack")) return true;
        if(w.attack(u,e)) {s.attack=w.tick;return true;}
        return false;
    }
    // Keep the missile launch point outside flak range. A single lane from
    // our harbour invites the defender to park all AA under the flight path.
    static double screen(Pos p,Pos goal,const vector<Pos>& aa) {
        Pos d=goal-p;
        double n=0, len=max(1,d2(p,goal));
        for(Pos q:aa) {
            Pos r=q-p;
            double t=clamp((d.x*r.x+d.y*r.y)/len,0.,1.);
            double dx=r.x-d.x*t,dy=r.y-d.y*t;
            n+=clamp(1.25-(dx*dx+dy*dy)/90.,0.,1.)*(1.2-t*.54);
        }
        return n;
    }
    bool flank(World& w,const Unit& u,const vector<Pos>& aa) {
        State& state=states[u.uid];
        if(w.frame>=state.reassess || !state.fireFrom.valid()) {
            vector<pair<double,Pos>> options;
            for(int i=0;i<10;i++) {
                Pos p=station(w,i);
                if(w.seen(p) && !water(w.cell(p))) continue;
                int close=0;
                for(Pos g:aa) close+=d2(g,p)<121;
                double v=-1e9;
                for(const auto& b:w.enemies) {
                    if(!significant(b) || shipyard(b.type)) continue;
                    double d=dist(p,b.p);
                    if(d<9 || d>25) continue;
                    v=max(v,strategic(b.type)*.4-screen(p,b.p,aa)*13.+(b.type.ends_with("REFN")?14:0));
                }
                if(v<-1e7) continue;
                options.emplace_back(v-close*27.-dist(p,u.p)*.26,p);
            }
            sort(options.begin(),options.end(),[](auto a,auto b){return a.first>b.first;});
            if(options.empty()) return false;
            size_t index=(options.size()>1 && u.uid%3==0 && options[1].first>options[0].first-28)?1:0;
            state.fireFrom=options[index].second;
            state.reassess=w.frame+clamp(35*int(dist(u.p,state.fireFrom))+850,1400,4000);
        }
        if(dist(u.p,state.fireFrom)>4 && (w.frame+550<state.reassess || !u.range)) {
            sail(w,u,state.fireFrom,false); return true;
        }
        return false;
    }
    void run(World& w) {
        const Unit *yard=nullptr,*dred=nullptr;
        vector<Pos> aa;
        for(const auto& e:w.enemies) {
            if(shipyard(e.type)) yard=&e;
            if(oneOf(e.type,{"HTK","FV","GGI","FLAKT","YTNK","NAFLAK","NASAM","YAGGUN","HYD","AEGIS"})) aa.push_back(e.p);
        }
        bool contested=w.mode==Naval && aa.size()>=6;
        for(const auto& u:w.units) if(u.type=="DRED" && (!dred || d2(u.p,w.goal)<d2(dred->p,w.goal))) dred=&u;
        // A single battery can saturate a small number of launchers. If
        // several volleys leave the same target intact switch to its flank.
        for(const auto& e:w.enemies) if(e.building) {
            Bombard& b=targets[e.p.key()];
            if(e.hp<b.prevHp) { b.shots=0; b.lastHit=w.frame; }
            b.prevHp=e.hp;
            for(const auto& u:w.units) if(u.type=="DRED" && u.target==e.id && u.range) {
                ++b.shots; break;
            }
            if(b.shots>=58 && w.frame-b.lastHit>1000) { b.skip=w.frame+1000; b.shots=0; }
        }
        for(auto& u:w.units) {
            if(!u.sea() || u.type=="SAPC" || !w.free(u)) continue;
            if(u.type=="DRED") {
                if(contested && flank(w,u,aa)) continue;
                const Unit* best=nullptr;
                double value=-1e9;
                for(auto& e:w.enemies) {
                    if(!significant(e) && !mcv(e.type) && e.type!="CAOILD") continue;
                    double d=dist(e.p,u.p);
                    double z=strategic(e.type)+.55*(100-e.hp)-.55*d;
                    if(d>=9 && d<24.5) z+=60;
                    if(e.type.ends_with("POWR")) z+=32;
                    if(oneOf(e.type,{"NAFLAK","NASAM","YAGGUN"})) z+=62;
                    if(shipyard(e.type)) z-=10;
                    if(e.type=="CAOILD") z+=contested?68:-80;
                    if(e.id==u.target) z+=28;
                    if(targets[e.p.key()].skip>w.frame) z-=180;
                    if(contested) {
                        if(d>26 || d<8) z-=110;
                        if(e.type.ends_with("REFN")) z+=24;
                        z-=min(14.,screen(u.p,e.p,aa))*11;
                    }
                    if(z>value) {value=z;best=&e;}
                }
                if(best) {
                    double d=dist(u.p,best->p);
                    if(d>8 && d<27 && shoot(w,u,*best)) continue;
                    if(d>26 && w.candidate(u,"attack",best->id) && (u.still<12 || u.moving) && shoot(w,u,*best)) continue;
                    Pos p=offShore(w,u.p,best->p,18);
                    if(d>26) {
                        double minCost=1e8;
                        for(int i=0;i<10;i++) {
                            Pos q=station(w,i);
                            double cost=dist(u.p,q)+12*max(0.,dist(q,best->p)-22.)+4*max(0.,10.-dist(q,best->p));
                            if(cost<minCost) { minCost=cost;p=q; }
                        }
                    }
                    sail(w,u,p,false);
                } else {
                    int phase=(w.frame/1100+u.uid)%10;
                    Pos p=station(w,dist(u.p,w.firstGuess)<33?phase:0);
                    sail(w,u,p,false);
                }
                continue;
            }
            const Unit* target=nullptr;
            double best=-1e8;
            for(auto& e:w.enemies) {
                if(!e.sea() && !(u.type=="HYD" && e.air())) continue;
                if(u.type=="HYD" && oneOf(e.type,{"SUB","BSUB","SQD"})) continue;
                double d=dist(u.p,e.p);
                if(d>22 && !e.building && dist(e.p,w.home)>24) continue;
                double z=e.building?20:oneOf(e.type,{"SUB","BSUB","SQD","DLPH","DEST"})?160:125;
                z+=.65*(100-e.hp)-d*3;
                if(d<7.5) z+=55;
                if(e.air()) z+=140;
                if(u.target==e.id) z+=20;
                if(z>best) { best=z;target=&e; }
            }
            if(target && shoot(w,u,*target)) continue;
            if(target) {sail(w,u,target->p,true);continue;}
            if(u.type=="HYD" && dred) { if(dist(dred->p,u.p)>5) sail(w,u,dred->p,false);continue; }
            if(yard) { sail(w,u,yard->p,true);continue; }
            State& state=states[u.uid];
            int initial=0;
            if(w.mode==Naval) {
                if(w.foe==3) initial=6;
                if(w.foe==0 && u.uid%2==1) initial=6;
                if(w.foe==2 && u.uid%2==1) initial=8;
            }
            Pos p=station(w,initial+state.phase);
            if(d2(u.p,p)<22) { state.phase++; p=station(w,initial+state.phase); }
            if(dred && u.uid%3==0 && dist(dred->p,w.home)>14) p=dred->p;
            sail(w,u,p,false);
        }
    }
};
}
