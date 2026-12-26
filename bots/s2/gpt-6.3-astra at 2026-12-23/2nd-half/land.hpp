#pragma once
#include "support.hpp"

namespace tide {

struct Land {
    struct Task {
        Pos goal;
        int last=-500, attackAt=-500;
        int radiate=-500;
        bool wave=false;
        int runUntil=-1;
    };
    unordered_map<int,Task> orders;
    int firstWave=0,lastWave=0, noBaseSince=-1;
    int core=0,joinDeadline=0,swarmUntil=0;
    Pos rally, lastBase, approach;
    bool active=false;

    static bool armored(SV t) { return oneOf(t,{"HTNK","APOC","MTNK","LTNK","MGTK","TNKD","SREF","BFRT","TTNK","MIND","ROBO"}); }
    static bool hardGun(SV t) { return oneOf(t,{"TESLA","YAPSYT","GTGCAN","YABUNK","GAGUN","ATESLA","GAPRIS"}); }
    static bool gun(SV t) { return hardGun(t) || oneOf(t,{"NALASR","GAPILL","NABNKR","YAGGUN"}); }
    static bool combat(const Unit& u) {
        return !miner(u.type) && !mcv(u.type) && !engineer(u.type) && !u.sea() &&
               !oneOf(u.type,{"SPYP","PDPLANE","DMISL","V3ROCKET","HORNET","ASW"});
    }
    static int strength(const Unit& u) {
        if(u.inf()) return u.type.ends_with("DOG")?3:u.type=="SHK"?6:2;
        if(u.type=="APOC") return 17;
        return armored(u.type)?10:6;
    }
    Pos staging(const World& w) {
        Pos r=toward(w.home,w.goal,13);
        Pos best=r;
        int bs=9999;
        for(Pos p:w.samples) {
            if(d2(r,p)>90) continue;
            auto& c=w.cell(p);
            if(c.blocked || !(c.pass&2)) continue;
            int s=d2(r,p)+(c.kind==5?45:0);
            if(s<bs) {bs=s;best=p;}
        }
        return best;
    }
    void moveTo(World& w,const Unit& u,Pos p,bool attack) {
        if(!p.valid() || p==u.p) return;
        auto& task=orders[u.uid];
        int age=w.tick-task.last;
        if(u.dest.valid() && d2(u.dest,p)<10 && u.still<8 && (u.moving || age<8)) return;
        if(age<3 || (age<55 && d2(p,task.goal)<9 && u.still<7 && (u.moving || u.mission=="Move" || u.mission=="Attack"))) return;
        if(u.still>=12 && u.still%8<5 && dist(u.p,p)>5) {
            int dx=((u.uid+u.still/8)%3)-1,dy=((u.uid/3+u.still/8)%3)-1;
            p=toward(u.p,p,5)+Pos{dx*5,dy*5};
        }
        if(w.march(u,p,attack)) { task.goal=p; task.last=w.tick; }
    }
    // A tank firing AP at conscripts trades poorly. Find a short pass through
    // several of them; do not break the firing line in an armour engagement.
    bool overrun(World& w,const Unit& u,Task& task,int mob) {
        if(u.type!="HTNK" || u["parasite"].boolean()) return false;
        if(w.tick<task.runUntil && u.moving) return true;
        if(mob<3 || w.tick-task.last<2) return false;
        array<Pos,32> soft;
        int n=0;
        for(const auto& e:w.enemies) {
            int r=d2(e.p,u.p);
            if(r>64) continue;
            if(armored(e.type) || hardGun(e.type) || e.type=="DRON" || e.type=="DESO") return false;
            if(r>32 || !r || n==32 || !e.inf()) continue;
            if(oneOf(e.type,{"E1","E2","INIT","SNIPE","FLAKT","YURI","VIRUS","ENGINEER","SENGINEER","YENGINEER"})) soft[n++]=e.p;
        }
        if(n<2) return false;
        double best=1.0;Pos dst;
        for(int i=0;i<n;++i) {
            Pos q=soft[i];
            double len=dist(u.p,q);
            Pos end=toward(u.p,q,len+1.75);
            if(w.cell(end).blocked || !(w.cell(end).pass&2)) end=q;
            double value=0;
            for(int j=0;j<n;++j) {
                Pos a=soft[j]-u.p,b=q-u.p;
                if(a.x*b.x+a.y*b.y<0) continue;
                double perp=abs(a.x*b.y-a.y*b.x)/len;
                if(perp<.72) value+=1.-.09*dist(soft[j],u.p);
            }
            value+=.15*len;
            if(value>best) {best=value;dst=end;}
        }
        if(dst.valid() && w.march(u,dst)) {
            task.goal=dst; task.last=w.tick; task.runUntil=w.tick+4; return true;
        }
        return false;
    }
    // Keep desolators apart across the entrance to the mining district. A
    // drone waits under the field until there is armour in jumping distance.
    bool cordon(World& w,const Unit& u,int slot) {
        if(!oneOf(u.type,{"DRON","DESO"})) return false;
        bool reserve=!w.besieged();
        if(reserve && (u.type!="DESO" || slot>=2 || w.frame>31000 || w.count("HTNK")>=8)) return false;
        const bool drone=u.type=="DRON";
        const Unit* prey=nullptr;
        double best=-1e6;
        int hostile=0;
        for(const auto& e:w.enemies) {
            if(e.building || e.air() || e.sea() || miner(e.type)) continue;
            double d=dist(u.p,e.p);
            if(d<9 && e.type!="DESO" && e.type!="DRON") hostile++;
            if(dist(w.home,e.p)>24 || d>(drone?13:14)) continue;
            if(drone && (e.type=="DRON" || (e.inf() && !engineer(e.type)))) continue;
            double s=(engineer(e.type)?27:armored(e.type)?20:0)-d-.3*dist(w.home,e.p);
            if(s>best) {best=s;prey=&e;}
        }
        auto& task=orders[u.uid];
        Pos heading=toward(w.home,w.goal,drone?6:(reserve?18:14));
        Pos delta=heading-w.home;
        int flank=slot%3==0?-4:slot%3==1?3:0;
        heading=heading+Pos{-flank*delta.y/9,flank*delta.x/9};
        if(!drone) {
            bool armorNear=false;
            for(const auto& v:w.units) if(armored(v.type) && d2(u.p,v.p)<81) armorNear=true;
            if(u.deployed) {
                if((armorNear || (!hostile && (reserve || dist(u.p,heading)>6))) && w.tick-task.radiate>10 && w.act(u,"deploy")) task.radiate=w.tick;
                return true;
            }
            if(!armorNear && (hostile>=2 || (prey && dist(u.p,prey->p)<6)) && w.tick-task.radiate>5) {
                if(w.act(u,"deploy")) {task.radiate=w.tick;return true;}
            }
            if(prey && d2(u.p,prey->p)<130) {
                if(armorNear && prey->inf() && w.attack(u,*prey)) return true;
                moveTo(w,u,prey->p,false);return true;
            }
        } else if(prey) {
            if(u.target!=prey->id && !w.attack(u,*prey)) moveTo(w,u,prey->p,true);
            return true;
        }
        Pos p=heading;
        int cost=1000;
        for(Pos q:w.samples) {
            if(d2(heading,q)>49 || w.cell(q).blocked || !(w.cell(q).pass&3)) continue;
            if(abs(w.cell(w.home).height-w.cell(q).height)>2) continue;
            int c=d2(heading,q)+(w.cell(q).kind==5?5:0);
            if(c<cost) {cost=c;p=q;}
        }
        if(d2(u.p,p)>6) moveTo(w,u,p,false);
        else if(!reserve && !drone && w.count("HTNK")==0 && w.tick-task.radiate>16 && w.act(u,"deploy")) task.radiate=w.tick;
        return true;
    }
    static int hits(const Unit& e,const Unit& u) {
        int n=5;
        if(e.building) n=20;
        else if(miner(e.type) || mcv(e.type)) n=12;
        else if(e.type=="APOC") n=9;
        else if(e.inf()) n=5;
        else if(oneOf(e.type,{"HTK","FV","DRON","YTNK"})) n=3;
        else if(e.type!="HTNK") n=4;
        if(u.inf() && !e.inf()) n*=4;
        if(u.type=="DESO" && e.inf()) n=1;
        return max(1,(n*e.hp+99)/100);
    }
    static double priority(const Unit& u,const Unit& e,double d) {
        SV t=e.type;
        if(e.air()) return oneOf(u.type,{"HTK","FLAKT","APOC"})?265:-1000;
        if(u.type=="FLAKT" || u.type=="HTK") return e.inf()?188:e.building?65:55;
        if(u.type=="DRON") return e.building || t=="DRON"?-1000:miner(t)?270:e.inf()?135:armored(t)?223:170;
        if(u.type=="DESO") return e.inf()?270:e.building?-1000:miner(t)?0:85;
        if(u.type=="ZEP" || u.type=="V3") {
            if(e.building) return (gun(t)?140:68)+strategic(t);
            if(mcv(t)) return 155;
            return -1000;
        }
        if(e.building) {
            if(gun(t)) return hardGun(t)?238:(u.inf()?216:166);
            if(!significant(e)) return -80;
            if(conyard(t)) return 208;
            if(t.ends_with("WEAP")) return 161;
            return 46+strategic(t);
        }
        if(mcv(t)) return 197;
        if(miner(t)) return (u.inf()?104:151)+(d<5?12:0);
        if(e.inf()) {
            if(engineer(t)) return 190;
            if(oneOf(t,{"YURI","YURIPR","TANY","BORIS","GHOST","CLEG","DESO","IVAN","TERROR"})) return 264;
            if(t.ends_with("DOG")) return u.inf()?248:24;
            if(oneOf(t,{"SHK","GGI","INIT","SNIPE"})) return u.inf()?209:148;
            return u.inf()?168:57;
        }
        if(t=="DRON") return 260;
        if(oneOf(t,{"MIND","SREF","TNKD","TELE","DTRUCK"})) return 265;
        if(armored(t)) return u.inf()?137:278;
        if(oneOf(t,{"HTK","FV","V3","YTNK","SREF"})) return u.inf()?223:177;
        return 125;
    }
    void run(World& w) {
        if(!w.goal.valid()) return;
        if(!rally.valid() || (w.tick%96==8 && !firstWave)) rally=staging(w);
        int waiting=0, moving=0, tanks=0, infantry=0, joined=0, heavy=0, hostiles=0;
        int danger=0, mob=0;
        const Unit* threat=nullptr;
        const Unit* base=nullptr;
        double val=-1e8;
        for(const auto& e:w.enemies) {
            double dh=dist(w.home,e.p);
            if(armored(e.type)) ++hostiles;
            if(e.inf() && !e.type.ends_with("DOG")) ++mob;
            if(significant(e) || mcv(e.type)) {
                double cost=strategic(e.type)-dist(w.goal,e.p)*1.7-e.hp*.12;
                if(cost>val) {base=&e; val=cost;}
            }
            if(dh<25 && !e.air() && !e.sea() && !e.building && !miner(e.type)) {
                danger+=engineer(e.type)?20:strength(e);
                if(!threat || dh<dist(threat->p,w.home)) threat=&e;
            }
        }
        if(mob>16 && w.frame<10500) swarmUntil=w.frame+1800;
        if(base) {lastBase=base->p; noBaseSince=-1;}
        else if(noBaseSince<0) noBaseSince=w.frame;
        for(const auto& u:w.units) {
            if(!combat(u)) continue;
            if(u.type=="DOG") {
                double d=dist(u.p,w.goal);
                if(d>21 && d<27 && (!approach.valid() || abs(d-23)<abs(dist(approach,w.goal)-23))) approach=u.p;
                continue;
            }
            Task& task=orders[u.uid];
            if(task.wave) {
                moving+=strength(u);
                if(armored(u.type)) {
                    ++heavy;
                    if(approach.valid() && d2(u.p,approach)<85) ++joined;
                }
            }
            else {waiting+=strength(u); tanks+=armored(u.type); infantry+=u.inf();}
        }
        bool late=w.frame>70000 || (!w.count("NAWEAP") && !w.count("NACNST"));
        if(!heavy) active=false;
        if(joined>=core-1 || joined>=6 || danger>=20) joinDeadline=0;
        int waveSize=firstWave?clamp(6+hostiles/3,6,12):7;
        if(w.found && !w.enemyCount("GACNST") && !w.enemyCount("NACNST") && !w.enemyCount("YACNST") && firstWave) waveSize=3;
        bool send=waiting>0 && (tanks>=waveSize || infantry>=18 || waiting>=waveSize*11+10 || late || (active && heavy>=3 && waiting>=17) ||
                                  (w.frame>13500 && w.frame-lastWave>4750) || (firstWave && base && w.found && w.enemies.size()<5 && moving>0));
        if(send) {
            if(!active && tanks>=5 && approach.valid() && dist(approach,w.goal)<34) {
                core=tanks;
                joinDeadline=w.frame+int(18*dist(w.home,approach))+400;
            }
            if(!firstWave) firstWave=w.frame;
            lastWave=w.frame; active=true;
        }
        vector<const Unit*> army;
        for(const auto& u:w.units) if(combat(u)) army.push_back(&u);
        Pos goal=base?base->p:w.goal;
        if(!base && lastBase.valid() && w.frame>noBaseSince+400) {
            static const Pos sweep[]={{7,0},{-7,0},{0,8},{0,-8},{8,8},{-8,-8},{8,-8},{-8,8}};
            goal=lastBase+sweep[((w.frame-noBaseSince)/350)%8];
        }
        sort(army.begin(),army.end(),[goal](const Unit* a,const Unit* b){ return d2(a->p,goal)<d2(b->p,goal); });
        unordered_map<SV,int> allocated;
        int homeDeso=0,airguard=0;
        for(auto& u:w.units) {
            if(u.type=="DESO" && (!homeDeso || u.uid>homeDeso)) homeDeso=u.uid;
            if(u.type=="HTK" && (!airguard || u.uid>airguard)) airguard=u.uid;
        }
        Pos focus;
        double closest=1e9;
        for(const auto& e:w.enemies) if(armored(e.type)) {
            double s=0;
            for(const auto* a:army) if(armored(a->type) && d2(a->p,e.p)<=58) s-=1;
            s+=.016*e.hp;
            if(s<closest) {closest=s;focus=e.p;}
        }
        int line=0;
        vector<pair<const Unit*,int>> posts;
        for(const auto& b:w.buildings) if(b.type=="NABNKR" && !b["underConstruction"].boolean())
            posts.emplace_back(&b,5-max(0,b.occupants));
        for(const Unit* unit:army) {
            const Unit& u=*unit;
            if(!w.free(u)) continue;
            Task& task=orders[u.uid];
            if(u.type=="E2" && !posts.empty() && u.cap("garrison")) {
                const Unit* post=nullptr;
                for(auto& [b,room]:posts) if(room>0 && d2(u.p,b->p)<22*22) {post=b;--room;break;}
                if(post) {
                    if(u.mission!="Enter" && w.tick-task.last>=7 &&
                       w.request(u,"garrison",req::garrison(w.tick,u.id,post->id))) task.last=w.tick;
                    continue;
                }
            }
            if(w.siegeUntil && cordon(w,u,u.type=="DESO"?line++:u.uid)) continue;
            if(u.type=="DESO" && w.frame<w.rushUntil && !w.besieged()) {
                Pos p=toward(w.home,w.goal,line++%2?4:9);
                int close=0;
                for(auto& e:w.enemies) if(e.inf() && d2(u.p,e.p)<93) ++close;
                if(u.deployed) {
                    if(!close && w.tick-task.radiate>16 && d2(u.p,p)>64 && w.act(u,"deploy")) task.radiate=w.tick;
                } else if(close>=2 || d2(u.p,p)<10 || (u.still>7 && dist(u.p,w.home)<13)) {
                    if(w.tick-task.radiate>5 && w.act(u,"deploy")) task.radiate=w.tick;
                } else moveTo(w,u,p,false);
                continue;
            }
            if(u.type=="DOG") {
                const Unit* bite=nullptr;
                for(const Unit& e:w.enemies) if(e.inf() && (d2(e.p,u.p)<100 || (engineer(e.type) && d2(e.p,w.home)<32*32 && d2(u.p,w.home)<36*36)) &&
                    (!bite || (engineer(e.type) && !engineer(bite->type)) || (engineer(e.type)==engineer(bite->type) && d2(e.p,u.p)<d2(bite->p,u.p)))) bite=&e;
                if(bite && (u.target==bite->id || w.attack(u,*bite))) continue;
                Pos p=bite?bite->p:w.goal;
                if(w.found && d2(p,u.p)<180) p=p+Pos{(u.uid%2?1:-1)*7,(u.uid%3?1:-1)*6};
                moveTo(w,u,p,false);
                continue;
            }
            if(u.type=="DESO") {
                int count=0,close=0,friends=0,alliedTanks=0;
                for(const auto& e:w.enemies) if((e.inf() || armored(e.type)) && e.type!="DESO" && d2(e.p,u.p)<100) {
                    count+=e.inf()?1:2;
                    if(d2(e.p,u.p)<50) close+=e.inf()?1:2;
                }
                for(auto* v:army) if(v->type!="DESO" && v->type!="DRON" && d2(v->p,u.p)<13*13) {
                    if(v->inf()) ++friends;
                    else if(!v->air()) ++alliedTanks;
                }
                if(u.deployed) {
                    if((!count || alliedTanks) && w.tick-task.radiate>5 && (w.act(u,"deploy") || w.act(u,"undeploy"))) task.radiate=w.tick;
                    continue;
                }
                if(close>=2 && count>=3 && !alliedTanks && friends<count && w.tick-task.radiate>12 && w.act(u,"deploy")) {
                    task.radiate=w.tick; continue;
                }
            }
            task.wave|=send || u.type=="DRON" || u.type=="ZEP" || u.type=="DESO" || u.type=="V3";
            if(u.uid==homeDeso && swarmUntil>w.frame && !threat && !u.deployed) {
                if(d2(u.p,rally)>8) moveTo(w,u,rally,false);
                continue;
            }
            if(u.uid==airguard && !threat && (w.enemyCount("GAAIRC") || w.enemyCount("AMRADR") || w.enemyCount("ZEP"))) {
                const Unit* plane=nullptr;
                for(auto& e:w.enemies) if(e.air() && d2(e.p,w.home)<1024 && (!plane || d2(e.p,w.home)<d2(plane->p,w.home))) plane=&e;
                if(plane) {
                    if(u.target!=plane->id && !w.attack(u,*plane)) moveTo(w,u,plane->p,true);
                } else if(d2(u.p,w.home)>100) moveTo(w,u,lerp(w.home,rally,.4),false);
                continue;
            }
            bool defend=threat && (danger>=5 || !task.wave) && (d2(u.p,w.home)<35*35 || (danger>36 && d2(u.p,goal)>25*25));
            if(w.besieged() && armored(u.type)) {
                const Unit* pest=nullptr;
                for(const auto& e:w.enemies) if(e.type=="DRON" && d2(e.p,u.p)<108 && (!pest || d2(e.p,u.p)<d2(pest->p,u.p))) pest=&e;
                if(pest && (pest->id==u.target || w.attack(u,*pest))) continue;
                if(!threat || d2(w.home,threat->p)>19*19) {
                    Pos cover=toward(w.home,w.goal,1)+Pos{(u.uid%4)-2,(u.uid/4)%4-2};
                    if(d2(u.p,cover)>10) moveTo(w,u,cover,false);
                    continue;
                }
            }
            bool attack=task.wave && !defend;
            bool siege=u.type=="V3" || u.type=="ZEP";
            if(overrun(w,u,task,mob)) continue;
            const Unit* best=nullptr;
            double score=-1e6;
            double range=u.type=="V3"?18:u.type=="DESO"?6:u.inf()?4:5.75;
            double limit=siege?24:u.type=="DRON"?19:u.inf()?8.5:11.5;
            for(const Unit& e:w.enemies) {
                double d=dist(e.p,u.p);
                if(e.building) d=max(0.,d-1.0);
                if(d>limit && !(siege && e.building)) continue;
                if(u.type=="V3" && d<4) continue;
                double z=priority(u,e,d);
                if(z<0) continue;
                if(engineer(e.type) && d2(e.p,w.home)<18*18) z+=180;
                z-=d*4;
                if(d<=range+.35) z+=48;
                else z-=min(75.,(d-range)*14);
                if(!e.building && d<3 && !e.air()) z+=20;
                z+=.55*(100-e.hp);
                if(e.id==u.target) z+=u.range?28:10;
                if(focus.valid() && armored(e.type) && d2(e.p,focus)<2) z+=43;
                if(!e.building && allocated[e.id]>=hits(e,u)) z-=68;
                if(z>score) { best=&e; score=z; }
            }
            if(best && score>0) {
                if(u.ready && dist(u.p,best->p)<range+1) ++allocated[best->id];
                if(u.target==best->id && (u.range || u.moving || u.mission=="Attack") && !(u.still>10 && !u.range && u.ready)) continue;
                if(w.attack(u,*best)) {task.attackAt=w.tick;continue;}
                if(u.range && !u.target.empty()) continue;
                if(u.still<6 && (u.moving || u.mission=="Attack") && w.tick-task.attackAt<=3) continue;
                moveTo(w,u,best->p,true);
                continue;
            }
            if(defend) {moveTo(w,u,threat->p,true); continue;}
            if(!attack) {
                if(d2(u.p,rally)>16) moveTo(w,u,rally+Pos{(u.uid%5)-2,(u.uid/5)%5-2},false);
                continue;
            }
            if(w.frame<joinDeadline && armored(u.type) && approach.valid()) {
                if(d2(u.p,approach)>20) moveTo(w,u,approach+Pos{u.uid%5-2,u.uid/5%5-2},true);
                continue;
            }
            Pos p=goal;
            if(!base && w.found && noBaseSince>0 && w.frame-noBaseSince>4000 && !w.starts.empty())
                p=w.starts[(u.uid+(w.frame-noBaseSince)/2000)%w.starts.size()];
            if(base && u.type!="DRON" && u.type!="DESO" && dist(u.p,base->p)<18 && w.attack(u,*base)) continue;
            if(!siege && dist(u.p,p)>16) p=p+Pos{u.uid%5-2,(u.uid/5)%5-2};
            moveTo(w,u,p,true);
        }
    }
};
}
