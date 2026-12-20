#include "bot.hpp"

namespace citadel {
namespace {

template<class... Ts>
bool among(Text t,Ts... codes) { return ((t==codes)||...); }

enum class Class { Foot, Armor, Building, Air, Ship };
Class targetClass(const Object& u) {
    if (isBuilding(u)) return Class::Building;
    if (isAir(u)) return Class::Air;
    if (isShip(u)) return Class::Ship;
    return u.category=="infantry" ? Class::Foot : Class::Armor;
}

struct Gun {
    float foot=.7f, armor=1.f, structure=.9f, air=0.f, ship=.3f;
    float range=5.f;
    float against(Class c) const {
        if (c==Class::Foot) return foot;
        if (c==Class::Armor) return armor;
        if (c==Class::Building) return structure;
        if (c==Class::Air) return air;
        return ship;
    }
};

Gun weapon(const World& w,const Object& u) {
    const auto t=u.type;
    const bool deployed=w.memory(u).deployed || u.mode=="deployed";
    if (among(t,"ADOG","DOG")) return {2.7f,0,0,0,0,1.5f};
    if (t=="E1") return deployed ? Gun{1.9f,.35f,.58f,0,0,5.5f} : Gun{1.25f,.2f,.42f,0,0,4};
    if (t=="GGI") return deployed ? Gun{.35f,2.15f,1.1f,2.15f,.75f,8} : Gun{1.1f,.3f,.32f,0,0,3.5f};
    if (t=="FV") return {.68f,.65f,.62f,2.0f,.5f,6};
    if (t=="SREF") return {1.5f,.91f,2.6f,0,.4f,10};
    if (t=="MGTK") return {1.5f,1.55f,.72f,0,.55f,7};
    if (t=="BFRT") return {1.6f,1.f,.6f,.4f,.4f,6};
    if (t=="ROBO") return {.56f,1.2f,1.1f,0,.35f,5};
    if (among(t,"GHOST","TANY")) return {3.f,0,0,0,.2f,6};
    if (t=="ORCA" || t=="BEAG") return {.82f,1.45f,1.65f,0,1.f,6};
    if (t=="JUMPJET") return {2.15f,.63f,.92f,0,.48f,5};
    if (t=="GTGCAN") return {1.65f,2.1f,1.38f,0,1.1f,15};
    if (t=="GAPILL") return {2.05f,.4f,.32f,0,0,5.5f};
    if (t=="NASAM") return {0,0,0,3.0f,0,12};
    if (t=="ATESLA") return {1.f,1.65f,1.f,0,.65f,7};
    return {};
}

float assetValue(const Object& e) {
    const Text t=e.type;
    if (isEngineer(t)) return 2.55f;
    if (isHarvester(t)) return 2.40f;
    if (isMcv(t)) return 3.9f;
    if (among(t,"YURIPR","MIND","YURI","YTNK","YAPSYT","DESO")) return 3.05f;
    if (among(t,"GTGCAN","TESLA","ATESLA","SREF","BFRT","APOC","DRED","BSUB")) return 2.85f;
    if (isBuilding(e)) {
        if (t.ends_with("CNST") || among(t,"GAWEAT","NAMISL","NAIRON","YAPPET","YAGNTC","GACSPH")) return 4.1f;
        if (t.ends_with("WEAP") || t.ends_with("REFN") || t.ends_with("YARD")) return 2.9f;
        if (t.ends_with("POWR") || t=="NANRCT") return 2.45f;
        if (t=="CAOILD") return 1.8f;
        return 1.85f;
    }
    return isCombat(e) ? 1.85f : 1.f;
}

float eDistance(Cell a,Cell b) { return std::sqrt(float(d2(a,b))); }

const Action* actionFor(const World& w,const Object& u,Text kind) {
    const auto [a,z]=w.actorActions.equal_range(u.id);
    for (auto i=a;i!=z;++i) if (i->second->kind==kind) return i->second;
    return nullptr;
}

bool movingMission(const World& w,const Object& u,Cell desired,int age,int epsilon=4) {
    const auto& m=w.memory(u);
    return among(m.order,"march","move","attack_march","attack_move") && w.frame-m.issued<age &&
        w.frame-m.lastMoved<120 && dist(m.destination,desired)<=epsilon && dist(u.p,m.destination)>2;
}

bool walk(const World& w,Orders& o,const Object& u,Cell p,int priority,bool attack,int cooldown) {
    if (!p.valid() || p==u.p || movingMission(w,u,p,cooldown*3)) return false;
    if (w.memory(u).deployed && among(u.type,"E1","GGI")) {
        if (w.frame-w.memory(u).deployedAt<118) return false;
        if (const auto* d=actionFor(w,u,"deploy")) return o.candidate(*d,priority+6,0,112);
    }
    return o.march(u,p,priority,attack,cooldown);
}

struct Posture {
    Cell goal, defense, bridgehead, gather;
    bool push=false, sweep=false, defending=false;
    float homeForce=0, force=0;
    int fighters=0;
};

Posture posture(const World& w) {
    Posture s;
    s.goal=w.enemyBaseKnown ? w.enemyBase : w.rally;
    s.defense=w.home;
    s.sweep=w.frame>14500;
    int soon=2000;
    float hostile=0, hostileTotal=0;
    for (const auto& u : w.units) {
        if (!isCombat(u) || among(u.type,"ADOG","DOG") || domain(u)==Domain::Water ||
            (w.mode==Mode::Naval && among(u.type,"TANY","GHOST"))) continue;
        s.force+=strength(u);
        ++s.fighters;
        if (dist(w.home,u.p)<17) s.homeForce+=strength(u);
    }
    for (const auto& b : w.buildings) if (isCombat(b) && w.power>=0) s.homeForce+=strength(b)*.8f;
    const Object* chosen=nullptr;
    for (const auto& e : w.enemies) {
        const int d=dist(w.home,e.p);
        hostileTotal+=strength(e);
        if (isAir(e)) continue;
        if (d<=21 && (isCombat(e) || isEngineer(e.type)) &&
            (!isShip(e) || w.mode!=Mode::Naval) && w.map.connected(w.home,e.p,Domain::Land)) {
            const int t=d*6-(isEngineer(e.type)?30:0);
            if (t<soon) { s.defense=e.p; soon=t; }
        }
        if (w.enemyBaseKnown && dist(w.enemyBase,e.p)<=26) hostile+=strength(e);
        if (!w.enemyBaseKnown && (isHarvester(e.type) || (isBuilding(e) && (e.type!="CAOILD" || s.sweep)))) {
            if (!chosen || assetValue(e)>assetValue(*chosen)) chosen=&e;
        }
    }
    if (chosen) s.goal=chosen->p;
    if (!s.goal.valid() && w.state.enemyContact.valid()) s.goal=w.state.enemyContact;
    s.defending=(soon<130 && w.landThreat>.8f && (s.force<7.5f || w.landThreat>s.homeForce*.68f)) ||
        (w.landThreat>=3.f && s.homeForce<2.f);
    if (w.home.valid() && s.goal.valid()) {
        const Object* mine=nullptr;
        for (const auto& u : w.units)
            if (isHarvester(u.type) && (!mine || dist(u.p,w.home)<dist(mine->p,w.home))) mine=&u;
        const int d=dist(w.home,s.goal);
        const Cell direction=between(w.home,s.goal,std::min(.65,9.0/std::max(d,1)));
        const Cell cover=mine && dist(w.home,mine->p)<20 ? between(direction,mine->p,.60) : direction;
        s.bridgehead=w.map.nearby(cover,Domain::Land,7,w.home);
        const double step=std::min({.50,23.0/std::max(1,d),std::max(0.,double(d-12)/std::max(1,d))});
        const Cell here=w.map.nearby(between(w.home,s.goal,step),Domain::Land,9,w.home);
        if (here.valid() && w.threat(here,10)<3.3f) s.gather=here;
    }
    if (!s.bridgehead.valid()) s.bridgehead=w.home;
    if (!s.gather.valid()) s.gather=s.bridgehead;

    float staged=0, pressing=0;
    int bodies=0;
    for (const auto& u : w.units) {
        if ((!isCombat(u) || isShip(u) || among(u.type,"ADOG","DOG")) ||
            (w.mode==Mode::Naval && domain(u)==Domain::Amphibious)) continue;
        const float force=strength(u);
        if (dist(u.p,s.gather)<=12) { staged+=force; ++bodies; }
        if (w.enemyBaseKnown && dist(u.p,s.goal)<=21) pressing+=force;
    }
    const float baseNeed=w.mode==Mode::Wealth ? 3.0f : w.mode==Mode::Meat ? 4.5f : 4.4f;
    const float need=w.enemyBaseKnown ? std::clamp(hostile*1.14f,baseNeed,11.0f) : baseNeed;
    const bool opening=w.enemyBaseKnown && hostile<1.0f && staged>=2.0f && w.frame>4200;
    const bool drive=(w.frame>84000 && s.force>=1.15f) ||
        (s.sweep && (chosen || w.enemyBaseKnown) && s.force>=1.0f && hostileTotal<.85f);
    if (!s.defending && ((staged>=need && bodies>=4) || opening || pressing>=std::max(3.2f,need*.72f) || drive))
        w.state.landPushUntil=w.frame+1550;
    if (w.mode==Mode::Battle && !s.defending && w.frame<22600 && s.force>=4.2f &&
        (!w.enemyBaseKnown || hostile<s.force*1.4f || s.force>=10.0f))
        w.state.landPushUntil=std::max(w.state.landPushUntil,w.frame+930);
    if (s.defending && w.landThreat>=2.8f) w.state.landPushUntil=std::min(w.state.landPushUntil,w.frame);
    s.push=!s.defending && w.frame<w.state.landPushUntil && s.force>=(drive?.8f:1.5f);
    if (w.mode==Mode::Naval && w.enemyBaseKnown && !w.map.connected(w.home,s.goal,Domain::Land)) s.push=false;
    return s;
}

struct Selection { const Action* action=nullptr; const Object* target=nullptr; float score=-1e9f; };

Selection selectTarget(const World& w,const Object& actor,Gun gun,const Posture& s,
                       const std::unordered_map<Text,float>& reserved,bool stationary) {
    Selection best;
    const auto [first,last]=w.actorActions.equal_range(actor.id);
    for (auto it=first;it!=last;++it) {
        const auto* a=it->second;
        if (a->kind!="attack" || a->target.empty()) continue;
        const Object* e=w.object(a->target);
        if (!e || !e->p.valid()) continue;
        const Class cls=targetClass(*e);
        const float effectiveness=gun.against(cls);
        const float d=eDistance(actor.p,e->p);
        if (effectiveness<=0 || (actor.type=="GTGCAN" && d<2.95f)) continue;
        if (cls==Class::Ship && among(e->type,"BSUB","SUB","SQD","DLPH")) continue;
        if (stationary && d>gun.range+1.1f) continue;
        const bool heli=cls==Class::Air;
        if (!stationary && !isAir(actor) && !heli && cls!=Class::Ship &&
            !w.map.connected(actor.p,e->p,domain(actor)) && d>gun.range+1.f) continue;
        if (actor.type=="GGI" && !w.memory(actor).deployed && cls==Class::Air) continue;
        if (!s.push && !stationary && d>gun.range+3.f && !isEngineer(e->type) &&
            (dist(e->p,w.home)>23 || !s.defending)) continue;
        if (s.defending && !stationary && !isAir(actor) && !isEngineer(e->type) &&
            d>gun.range+1.8f && dist(e->p,w.home)>8) continue;
        if (actor.type=="ORCA" && w.threat(e->p,8,Domain::Air)>=2.7f && e->hp>=55) continue;
        if (actor.type=="JUMPJET" && w.threat(e->p,7,Domain::Air)>=1.8f && d>4.7f) continue;
        float score=assetValue(*e)*18.f + effectiveness*15.f - d*(stationary?2.8f:2.9f);
        if (d<=gun.range+.2f) score+=53.f;
        else score-=(d-gun.range)*3.2f;
        if (isCombat(*e) && !isBuilding(*e) && d<gun.range+2.0f) score+=32.f;
        if (s.defending && dist(w.home,e->p)<16) score+=18.f;
        if (isEngineer(e->type) && dist(e->p,w.home)<14) score+=54.f;
        if (isEngineer(e->type) && dist(e->p,w.home)<8) score+=44.f;
        if (cls==Class::Air && gun.air>=1.2f) score+=25.f;
        if (cls==Class::Building && actor.type=="SREF") score+=29.f;
        if (s.push && isHarvester(e->type) && w.threat(e->p,6)<1.5f) score+=21.f;
        if (!s.push && !stationary && cls==Class::Building && d>gun.range) score-=27.f;
        if (among(e->type,"MIND","YURIPR","YURI") && actor.category=="vehicle") score+=29.f;
        if (actor.type=="GTGCAN") {
            for (const auto& n : w.enemies)
                if (&n!=e && !isAir(n) && d2(n.p,e->p)<=5) score+=isCombat(n)?23.f:10.f;
            for (const auto& n : w.units) if (d2(n.p,e->p)<=5) score-=15.f;
        }
        score+=(100-e->hp)*.38f;
        auto booking=reserved.find(e->id);
        if (booking!=reserved.end()) {
            const float capacity=(.38f+e->hp/100.f)*(cls==Class::Building?5.5f:cls==Class::Foot?1.25f:2.4f);
            if (booking->second>=capacity) score-=std::min(72.f,27.f+booking->second*4.5f);
        }
        const auto& m=w.memory(actor);
        if (m.order=="attack" && m.targetType==e->type && dist(m.destination,e->p)<=2) score+=12.f;
        if (score>best.score) best={a,e,score};
    }
    return best;
}

Cell formation(const World& w,const Object& u,Cell goal,int radius) {
    if (!goal.valid()) return {};
    const unsigned seed=static_cast<unsigned>(u.track+1);
    const int dx=int((seed*7u)%5u)-2, dy=int((seed*11u)%5u)-2;
    const Cell slot{goal.x+dx,goal.y+dy};
    return w.map.nearby(slot,domain(u),radius,u.p);
}

Cell safePosition(const World& w,const Object& u,Cell home) {
    Cell best;
    float value=-1e9f;
    for (int dx=-7;dx<=7;dx+=2) for (int dy=-7;dy<=7;dy+=2) {
        if (dx*dx+dy*dy<10) continue;
        const Cell q{u.p.x+dx,u.p.y+dy};
        if (!w.map.passable(q,domain(u)) || w.map.blocked(q) || !w.map.connected(u.p,q,domain(u))) continue;
        const float score=-5.3f*w.threat(q,7)-.31f*dist(home,q)-.22f*dist(u.p,q);
        if (score>value) { value=score; best=q; }
    }
    return best;
}

bool deployInf(const World& w,Orders& o,const Object& u,bool want,int priority) {
    if (!among(u.type,"GGI","E1") || want==w.memory(u).deployed || w.frame-w.memory(u).deployedAt<118) return false;
    if (const auto* a=actionFor(w,u,"deploy")) return o.candidate(*a,priority,0,112);
    return false;
}

void scout(const World& w,Orders& o,const Object& u,const Posture& s,
           std::unordered_map<Text,float>& reserved) {
    const auto chosen=selectTarget(w,u,weapon(w,u),s,reserved,false);
    if (chosen.target && (isEngineer(chosen.target->type) || dist(u.p,chosen.target->p)<=7)) {
        if (o.candidate(*chosen.action,827,0,60)) reserved[chosen.target->id]+=1.8f;
        return;
    }
    const auto& m=w.memory(u);
    if (w.frame-m.issued<370 && w.frame-m.lastMoved<145 && m.destination.valid() && dist(u.p,m.destination)>3) return;
    Cell goal=s.goal;
    if (w.mode==Mode::Wealth && w.frame<6500) goal=w.rally;
    if (w.mode==Mode::Naval && !w.has("GAYARD") && w.state.portWater.valid()) {
        if (w.state.portApproach.valid() && w.map.connected(u.p,w.state.portApproach,Domain::Land) &&
            dist(u.p,w.state.portApproach)>4) {
            walk(w,o,u,w.state.portApproach,617,false,124);
            return;
        }
        goal=w.state.portWater;
    } else if (w.mode==Mode::Naval && !w.has("GAYARD") && w.home.valid()) {
        static constexpr std::array<Cell,4> fan{{{13,26},{26,-8},{-8,-26},{-25,14}}};
        const auto shift=fan[(w.frame/730)%fan.size()];
        const Cell head{w.home.x+shift.x,w.home.y+shift.y};
        if (head.valid()) goal=head;
    }
    if (w.mode==Mode::Naval && w.enemyBaseKnown && !w.map.connected(u.p,goal,Domain::Land)) goal=w.rally;
    Cell p;
    if ((w.mode==Mode::Battle || w.mode==Mode::Meat) && !w.enemyBaseKnown && w.frame>=1850) {
        if (w.frame>4200 && w.rally.valid() && w.home.valid()) {
            const Cell far{2*w.rally.x-w.home.x,2*w.rally.y-w.home.y};
            if (far.valid()) goal=far;
        }
        p=w.map.probe(u.p,goal,Domain::Land,m.destination, u.track+(w.frame/760)*7);
    }
    if (!p.valid()) p=w.map.explore(u.p,goal,Domain::Land,u.track);
    if (p.valid() && w.threat(p,7)<2.f) walk(w,o,u,p,610,false,140);
}

void guardEngineerRoute(const World& w,Orders& o,const Object& u,const Posture& s,
                        std::unordered_map<Text,float>& reserved) {
    const Object* engineer=nullptr;
    for (const auto& e : w.enemies) if (isEngineer(e.type) && dist(e.p,w.home)<=19 && w.map.connected(e.p,u.p,Domain::Land)) {
        if (!engineer || dist(e.p,w.home)<dist(engineer->p,w.home)) engineer=&e;
    }
    if (engineer) {
        if (o.attack(u,*engineer,917,68)) { reserved[engineer->id]+=2.1f; return; }
        if (w.memory(u).order=="attack" && w.memory(u).targetType==engineer->type && w.frame-w.memory(u).issued<104) return;
        const auto p=w.map.nearby(between(engineer->p,w.home,.34),Domain::Land,4,u.p);
        walk(w,o,u,p,879,true,74);
        return;
    }
    const Cell approach=between(w.home,s.defending?s.defense:s.bridgehead,.43);
    const auto p=w.map.nearby(approach,Domain::Land,5,u.p);
    if (dist(u.p,p)>3) walk(w,o,u,p,647,false,115);
}

void commando(const World& w,Orders& o,const Object& u,const Posture& s,
              std::unordered_map<Text,float>& reserved) {
    const auto chosen=selectTarget(w,u,weapon(w,u),s,reserved,false);
    if (chosen.target && dist(u.p,chosen.target->p)<=6 && w.threat(u.p,6)>0.f) {
        if (o.candidate(*chosen.action,819,0,64)) reserved[chosen.target->id]+=2.3f;
        return;
    }
    if (u.can("plant_c4")) {
        const Object* b=nullptr;
        float value=-1e9f;
        for (const auto& e : w.enemies) {
            if (!isBuilding(e)) continue;
            const float v=22.f*assetValue(e)-eDistance(u.p,e.p)-13.f*w.threat(e.p,5);
            if (v>value) { value=v; b=&e; }
        }
        if (b && buildingDistance(u.p,*b)<=2 && (b->type.ends_with("YARD") || w.map.passable(u.p,Domain::Land))) {
            const auto& m=w.memory(u);
            if (m.order=="plant_c4" && dist(m.destination,b->p)<=1 && w.frame-m.issued<165) return;
            if (o.target(u,"plant_c4",*b,860,164)) return;
        }
        if (b && walk(w,o,u,approachBuilding(w,u,*b),683,false,100)) return;
    }
    const auto& m=w.memory(u);
    if (w.frame-m.issued<480 && w.frame-m.lastMoved<150 && dist(u.p,m.destination)>3) return;
    auto p=w.map.probe(u.p,s.goal,Domain::Amphibious,m.destination,u.track+w.frame/860);
    if (!p.valid()) p=w.map.explore(u.p,s.goal,Domain::Amphibious,u.track);
    walk(w,o,u,p,590,false,122);
}

bool crush(const World& w,Orders& o,const Object& u) {
    if (u.type!="ROBO" || u.hp<40 || w.mode!=Mode::Naval) return false;
    std::array<const Object*,72> foot{};
    int n=0;
    float armor=0;
    for (const auto& e : w.enemies) {
        if (dist(u.p,e.p)>8) continue;
        if (e.category=="infantry" && !among(e.type,"GGI","BRUTE","YURI","DESO") && n<int(foot.size())) foot[n++]=&e;
        else if (e.category=="vehicle" && !isEngineer(e.type)) armor+=strength(e);
        else if (among(e.type,"GTGCAN","ATESLA","TESLA","YAPSYT")) armor+=1.6f;
    }
    if (n<3 || armor>=2.7f) return false;
    const auto& m=w.memory(u);
    if (m.order=="move" && w.frame-m.issued<75 && w.frame-m.lastMoved<60 && dist(u.p,m.destination)>1) return true;
    float best=2.7f;
    const Action* chosen=nullptr;
    const auto [first,last]=w.actorActions.equal_range(u.id);
    for (auto it=first;it!=last;++it) {
        const auto* a=it->second;
        if (a->kind!="move" || !w.map.passable(a->p,domain(u)) || w.map.blocked(a->p)) continue;
        const int x=a->p.x-u.p.x,y=a->p.y-u.p.y, length=x*x+y*y;
        if (length<9) continue;
        float score=-.17f*w.threat(a->p,5);
        for (int i=0;i<n;++i) {
            const int dx=foot[i]->p.x-u.p.x,dy=foot[i]->p.y-u.p.y;
            const int dot=dx*x+dy*y, cross=dx*y-dy*x;
            if (dot>=0 && dot<=length+2 && cross*cross<=length+4) score+=isEngineer(foot[i]->type)?2.4f:1.0f;
        }
        if (score>best) { best=score; chosen=a; }
    }
    return chosen && o.candidate(*chosen,852,0,60);
}

void fight(const World& w,Orders& o,const Object& u,const Posture& s,
           std::unordered_map<Text,float>& reserved,bool scoutSlot) {
    const auto t=u.type;
    if (among(t,"ADOG","DOG")) { scout(w,o,u,s,reserved); return; }
    if (among(t,"GHOST","TANY")) { commando(w,o,u,s,reserved); return; }
    const Gun gun=weapon(w,u);
    const bool turret=isBuilding(u);
    const bool foot=among(t,"GGI","E1"), plane=among(t,"ORCA","BEAG");
    const bool inCover=dist(u.p,w.home)<16;
    const auto& mem=w.memory(u);
    if (crush(w,o,u)) return;
    bool wantDeploy=false;
    int closeFoot=0;
    if (foot) {
        for (const auto& e : w.enemies) {
            const float d=eDistance(u.p,e.p);
            if (t=="GGI" && (targetClass(e)==Class::Armor || isAir(e) || isShip(e)) && d<=7.8f) wantDeploy=true;
            if (t=="E1" && e.category=="infantry" && d<=4.1f) ++closeFoot;
        }
        if (t=="E1" && closeFoot>=2) wantDeploy=true;
        if (wantDeploy && !mem.deployed && deployInf(w,o,u,true,842)) return;
    }

    const auto chosen=selectTarget(w,u,gun,s,reserved,turret);
    const auto* e=chosen.target;
    const float d=e ? eDistance(u.p,e->p) : 999.f;
    if (!turret && !isAir(u) && u.hp<=27 && (!e || e->hp>=37 || d>gun.range+.5f)) {
        const float threat=w.threat(u.p,7);
        if (threat>1.4f && (!inCover || w.landThreat>3.7f)) {
            const auto escape=safePosition(w,u,s.bridgehead);
            if (escape.valid() && w.threat(escape,7)+.75f<threat && walk(w,o,u,escape,852,false,68)) return;
        }
    }
    if (e && (!foot || !mem.deployed || d<=gun.range+1.15f)) {
        const bool close=d<=gun.range+1.f;
        const int priority=turret?790:close?808:isEngineer(e->type)?836:plane?765:742;
        if (o.candidate(*chosen.action,priority,0,plane?270:close?55:112))
            reserved[e->id]+=gun.against(targetClass(*e));
        if (close || turret || plane || s.push || s.defending) return;
    }
    if (foot && mem.deployed && !e && (wantDeploy || s.defending)) {
        const auto [first,last]=w.actorActions.equal_range(u.id);
        for (auto i=first;i!=last;++i) {
            const auto* a=i->second;
            if (a->kind!="force_attack") continue;
            const auto* n=w.object(a->target);
            if (n && std::any_of(w.enemies.begin(),w.enemies.end(),[&](const auto& x){return &x==n;}) &&
                gun.against(targetClass(*n))>.55f && o.candidate(*a,780,0,96)) return;
            if (!n && a->p.valid() &&
                std::none_of(w.units.begin(),w.units.end(),[&](const auto& x){return x.p==a->p;}) &&
                std::any_of(w.enemies.begin(),w.enemies.end(),[&](const auto& x){return x.p==a->p && !isAir(x);}) &&
                o.candidate(*a,773,0,112)) return;
        }
    }
    if (turret || plane) return;
    if (foot && mem.deployed && wantDeploy && (e || w.frame-mem.deployedAt<220)) return;
    if (t=="JUMPJET" && !s.defending && (w.mode==Mode::Wealth || scoutSlot) && (!w.enemyBaseKnown || s.sweep)) {
        if (!(w.frame-mem.issued<490 && w.frame-mem.lastMoved<145 && dist(u.p,mem.destination)>3)) {
            auto dest=w.map.probe(u.p,s.goal,Domain::Air,mem.destination, u.track + (w.frame/570)*11);
            if (!dest.valid()) dest=w.map.explore(u.p,s.goal,Domain::Air,u.track);
            walk(w,o,u,dest,635,true,175);
        }
        return;
    }

    Cell destination;
    if (s.defending && s.defense.valid() && dist(s.defense,w.home)<=24 &&
        (inCover || dist(u.p,s.defense)<30)) {
        const int incoming=dist(w.home,s.defense);
        Cell line=between(w.home,s.defense,std::min(.68,10.0/std::max(1,incoming)));
        for (const auto& p : w.buildings) {
            if (p.type!="GAPILL" && p.type!="GTGCAN") continue;
            if (dist(p.p,s.defense)<=10 && dist(p.p,line)<=6) { line=between(line,p.p,.65); break; }
        }
        destination=formation(w,u,line,6);
    } else if (s.push && s.goal.valid()) {
        if (w.enemyBaseKnown || !w.enemies.empty()) {
            Cell goal=s.goal;
            if (t=="SREF" && dist(u.p,goal)>11) goal=between(goal,u.p,7.5/dist(u.p,goal));
            destination=formation(w,u,goal,t=="SREF"?7:11);
        }
        if (!destination.valid() || (!w.enemyBaseKnown && dist(u.p,destination)<9)) {
            if (t=="ROBO" && w.mode==Mode::Naval) {
                if (w.frame-mem.issued<440 && w.frame-mem.lastMoved<140 && dist(u.p,mem.destination)>3) return;
                destination=w.map.probe(u.p,s.goal,Domain::Amphibious,mem.destination,u.track+(w.frame/650)*9);
            }
            if (!destination.valid()) destination=w.map.explore(u.p,s.goal,domain(u),u.track);
        }
    } else if (scoutSlot && !w.enemyBaseKnown && w.frame>2550 && w.landThreat<1.1f) {
        destination=w.map.explore(u.p,s.goal,domain(u),u.track);
    } else if (s.gather.valid()) {
        destination=formation(w,u,s.gather,7);
        if (!w.enemyBaseKnown && dist(u.p,w.home)>20 && !s.defending) return;
    }

    if (destination.valid() && dist(u.p,destination)>=3) {
        walk(w,o,u,destination,s.defending?715:s.push?651:566,true,s.push?116:144);
    } else if (foot && mem.deployed && !e && !wantDeploy &&
               (s.defending || s.push || w.threat(u.p,10)>0.9f)) {
        deployInf(w,o,u,false,714);
    }
}

} // namespace

void ground(const World& w,Orders& o) {
    const Posture s=posture(w);
    std::unordered_map<Text,float> reserved;
    const Object* guard=nullptr;
    int dogs=0;
    for (const auto& u : w.units) if (among(u.type,"ADOG","DOG")) {
        ++dogs;
        if (!guard || dist(u.p,w.home)<dist(guard->p,w.home)) guard=&u;
    }
    const bool closeEngineer=std::any_of(w.enemies.begin(),w.enemies.end(),[&](const Object& u){return isEngineer(u.type) && dist(u.p,w.home)<20;});
    if (dogs<2 && !closeEngineer) guard=nullptr;
    const bool hasScout=dogs>(guard?1:0);
    bool scouting=hasScout;
    bool airScout=false;
    Posture amphib=s;
    if (w.mode==Mode::Naval) {
        amphib.push=w.count("ROBO")>=3 || (w.count("ROBO")>=2 && w.count("GHOST")+w.count("TANY")>=2) || w.frame>14600;
        amphib.defending=false;
    }
    for (const auto& b : w.buildings) if (isCombat(b)) fight(w,o,b,s,reserved,false);
    const std::size_t limit=std::min<std::size_t>(126,w.units.size());
    const std::size_t start=limit<w.units.size()?static_cast<std::size_t>(w.tick)*83u%w.units.size():0;
    for (std::size_t i=0;i<limit;++i) {
        const auto& u=w.units[(start+i)%w.units.size()];
        if (!isCombat(u) || isShip(u) || (w.mode==Mode::Naval && among(u.type,"GHOST","TANY"))) continue;
        if (&u==guard) { guardEngineerRoute(w,o,u,s,reserved); continue; }
        const bool scoutSlot=u.type=="JUMPJET" ? !airScout : !scouting && !isAir(u) && !w.memory(u).deployed;
        if (u.type=="JUMPJET") airScout=true;
        else if (scoutSlot) scouting=true;
        fight(w,o,u,w.mode==Mode::Naval && u.type=="ROBO" ? amphib : s,reserved,scoutSlot);
    }
}

} // namespace citadel
