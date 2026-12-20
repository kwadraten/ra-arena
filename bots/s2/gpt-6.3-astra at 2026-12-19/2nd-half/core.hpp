#pragma once

#include "ra_arena_bot.hpp"
#include <algorithm>
#include <array>
#include <cmath>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace tigris {
using namespace std;
using ra_arena::Value;
namespace req = ra_arena::request;
using S = string_view;
using Action = const Value*;

struct P {
    int x=-1, y=-1;
    bool valid() const {return x>=0 && y>=0 && x<512 && y<512;}
    bool operator==(const P&) const = default;
    P operator+(P b) const {return {x+b.x,y+b.y};}
    P operator-(P b) const {return {x-b.x,y-b.y};}
    int key() const {return y*512+x;}
};
P pos(const Value& v) {return {int(v["x"].integer(-1)),int(v["y"].integer(-1))};}
int sq(int a){return a*a;}
int d2(P a,P b){return sq(a.x-b.x)+sq(a.y-b.y);}
double dist(P a,P b){return sqrt(double(d2(a,b)));}
P toward(P a,P b,double n) {
    double r=n/max(1.,dist(a,b));
    return {a.x+int(lround((b.x-a.x)*r)),a.y+int(lround((b.y-a.y)*r))};
}
bool one(S s,initializer_list<S> li) {return find(li.begin(),li.end(),s)!=li.end();}
bool mcv(S t){return one(t,{"SMCV","AMCV","PCV"});}
bool miner(S t){return one(t,{"HARV","CMIN","SMIN"});}
bool eng(S t){return one(t,{"SENGINEER","ENGINEER","YENGINEER"});}
bool air(S t){return one(t,{"JUMPJET","ZEP","DISK","SCHP","SHAD","ORCA","BEAG","BPLN","HORNET","ASW","DROPSHIP","DMISL","V3ROCKET","PDPLANE","SPYP"});}
bool ship(S t){return one(t,{"SUB","DRED","DEST","AEGIS","HYD","SQD","BSUB","CARRIER","DLPH","SAPC","LCRF","YHVR"});}
bool important(S t){return t.ends_with("CNST") || t.ends_with("WEAP") || t.ends_with("REFN") || t.ends_with("POWR") || one(t,{"NAHAND","GAPILE","YABRCK","NARADR","NATECH","GATECH","YATECH","GAAIRC","AMRADR","NANRCT","NAMISL","NAIRON","GAWEAT","YAPPET"});}
bool turret(S t){return one(t,{"NALASR","GAPILL","ATESLA","TESLA","GTGCAN","YAPSYT","YAGGUN","NABNKR","YABNKR"});}
bool aa(S t){return one(t,{"NAFLAK","YAGGUN","NASAM","YTNK","HTK","FLAKT","FV","GGI","AEGIS","HYD","APOC","BFRT"});}

struct Track {
    string type;
    int serial=0, born=0, moved=0, sent=-100, lastHp=100;
    P p, dest;
    string order, targetType;
    int job=0, phase=0, since=0, cargo=0, work=0, sweep=0;
};

struct Site {
    P p;
    string type;
    int seen=0, hp=100;
};

struct Unit {
    const Value* raw;
    S id,t,cat;
    P p;
    int hp,cargo,rank,idx=-1;
    bool building,inf;
    explicit Unit(const Value& v,bool b=false): raw(&v), id(v["id"].string()), t(v["type"].string()),cat(v["category"].string()),p(pos(v)),hp(v["health"].integer(100)),cargo(v["cargo"].integer()),rank(v["veterancy"].integer()), building(b || cat=="building" || cat=="defense"),inf(cat=="infantry") {}
    bool cap(S k) const {
        for(auto& a:(*raw)["capabilities"].array())if(a.string()==k)return true;
        return false;
    }
    P center() const {return building?p+P{1,1}:p;}
};

enum Mode {Ice, Egypt, Sea, Wealth};
// The wire coordinate limits alone do not guarantee a legal superweapon
// destination. Stay within the playable diamond and allow for elevation.
bool interior(Mode mode,P p){
    constexpr int bounds[][3]={{119,272,74},{90,176,52},{130,262,70},{108,214,62}};
    auto& a=bounds[mode];
    return p.valid()&&p.x+p.y>=a[0]&&p.x+p.y<=a[1]&&abs(p.x-p.y)<=a[2];
}
// Published starting cells are search waypoints. Only observations confirm bases.
const array<vector<P>,4> starts{{
    {{39,82},{88,34},{151,119},{87,157},{50,121},{119,152},{146,76},{120,83}},
    {{22,72},{41,91},{62,111},{72,22},{91,41},{111,61}},
    {{56,99},{100,58},{134,98},{106,141}},
    {{125,81},{84,40},{44,87},{80,124}}
}};
const array<array<P,2>,4> oils{{
    {{{50,106},{51,109}}}, {{{86,49},{84,52}}}, {{{143,93},{145,96}}}, {{{100,149},{83,136}}}
}};

struct Memory {
    Mode mode=Ice;
    int spawn=0,guess=1, seenBase=-1,lastBase=-1, lastThreat=-10000, lastAir=-10000;
    int wave=-1, lastSpy=-10000, nextId=1, yardFail=0, noYardUntil=0;
    P home,base,capital;
    int island=-1, flights=0, lastCapital=-1;
    int lastBreak=0, remaining=-1;
    int ferry=0, lastBoard=0, unloadTime=-100;
    int relief=0, ferryNumber=1, needEngineers=6, lastSale=-100;
    int siegeStart=-1, sortieUntil=-1;
    int seaCourse=0, stuck=0, sailing=0;
    int patrol=0, embark=0, lastDisembark=-100, waypoint=0;
    int enemyNavyUntil=-1, coverBoats=0, yardThreat=-1000;
    int boatsLaunched=0, mechFrame=-10000, swimmers=-2000;
    P beach;
    int highInf=0,homeAttack=-1000, maxAir=0, fleetSeen=-1000;
    int regroup=-1, advanceUntil=0,psiSeen=-1000,lastPush=0;
    bool allied=false, soviet=false, infantryRush=false;
    bool strongpoint=false, mobilized=false, columns=false;
    bool airBase=false;
    int breakthrough=-1;
    int lastContact=-1, lastShipyard=-1000, sweepTick=-1000, lastRecon=0;
    int shelterUntil=-1, radUntil=-1;
    P hotZone;
    int noContact=0, defendAir=0, maxOils=0;
    P dockSight, shipContact;
    vector<P> sectors;
    vector<Site> sites;
    unordered_set<int> masonry;
    vector<Track> prev;
    unordered_map<string,int> built;
    unordered_map<int,int> repairs;
    unordered_map<string,int> blocked;
    array<int,8> visited{};
    string country;
    int total(S t) const {auto it=built.find(string(t));return it==built.end()?0:it->second;}
};

// All aliases, request strings and pointers to SDK objects live for one decision only.
struct Turn {
    Memory& mem;
    const Value& v;
    int tick,frame,cash,power,cap,spawn=0;
    Mode mode;
    bool land,sea,wealth;
    P home,goal;
    vector<Unit> units,buildings,enemies,neutral;
    vector<Track> tracks;
    vector<P> ore,gems;
    unordered_map<S,int> mine,theirs;
    unordered_map<S,Action> offers,lanes;
    unordered_map<S,vector<Action>> byKind, targeted;
    unordered_map<S,const Unit*> objects;
    unordered_set<S> actors,products;
    vector<string> orders;
    int threats=0,enemyInf=0,enemyTanks=0,enemyAir=0,enemyBoats=0,localAir=0,localGround=0;
    int dangerBoats=0,localBoats=0,shipsNearDock=0;
    bool fortified=false;
    const Unit* alarm=nullptr;
    const Unit* mainTarget=nullptr;
    Turn(Memory& m,const Value& view) : mem(m),v(view) {
        tick=v["tick"].integer();frame=v["frame"].integer();
        cash=v["economy"]["credits"].integer();power=v["economy"]["powerOutput"].integer()-v["economy"]["powerDrain"].integer();
        cap=clamp<int>(v["maxOrdersPerStep"].integer(1),1,128);
        for(auto& x:v["units"].array())units.emplace_back(x);
        for(auto& x:v["buildings"].array())buildings.emplace_back(x,true);
        for(auto& x:v["enemies"].array())enemies.emplace_back(x);
        for(auto& x:v["neutralBuildings"].array())neutral.emplace_back(x,true);
        for(auto* list:{&units,&buildings,&enemies,&neutral})for(auto& u:*list){
            objects[u.id]=&u;
            if(list==&enemies)++theirs[u.t];
            else if(list!=&neutral)++mine[u.t];
        }
        for(auto& a:v["actions"].array()){
            S k=a["kind"].string();
            if(k=="force_attack" || k=="move" || k=="attack_move" || k=="wait")continue;
            if(k=="produce")offers[a["type"].string()]=&a;
            if(k=="attack" || k=="capture" || k=="board") targeted[a["unit"].string()].push_back(&a);
            else byKind[k].push_back(&a);
        }
        for(auto& p:v["production"].array())if(p["state"].string()!="queued")lanes[p["category"].string()]=&p;
        for(auto& x:v["terrain"].array()){
            if(x["kind"].integer()==5){ore.push_back(pos(x));if(x["gems"].boolean())gems.push_back(pos(x));}
            if(one(x["overlay"].string(),{"GAWALL","NAWALL","GAFWLL"}))mem.masonry.insert(pos(x).key());
            else if(!mem.masonry.empty())mem.masonry.erase(pos(x).key());
        }
        startup();
        matchUnits();
        intelligence();
    }
    int count(S t) const {auto it=mine.find(t);return it==mine.end()?0:it->second;}
    int enemy(S t) const {auto it=theirs.find(t);return it==theirs.end()?0:it->second;}
    const Unit* object(S id) const {auto it=objects.find(id);return it==objects.end()?nullptr:it->second;}
    const Unit* first(S t) const {for(auto& b:buildings)if(b.t==t)return &b;for(auto& u:units)if(u.t==t)return &u;return nullptr;}
    bool busy(S c) const {return lanes.contains(c)||products.contains(c);}
    bool raid() const {return sea&&mem.country=="YuriCountry"&&spawn<=1;}
    bool diversion() const {return raid()&&spawn==1;}
    bool bridgehead() const {return mem.beach.valid();}
    bool blockade() const {return wealth && mem.siegeStart>=0;}
    bool armorPlan() const {return mode==Egypt&&mem.strongpoint;}
    bool seaRace() const {return sea&&spawn<2&&(mem.soviet||mem.country=="French"||(mem.country=="Germans"&&spawn==1));}
    bool surfaceFight() const {return seaRace()&&(dangerBoats||tick<mem.enemyNavyUntil||tick-mem.lastShipyard<124);}
    // The north-west harbour opens away from the central channel. A longer
    // crossing gives the shore batteries time to engage the first robot wave;
    // here we can commit the fleet early instead of delaying our lab.
    bool outerPort() const {return sea&&spawn==0&&mem.mechFrame>=0;}
    bool robotDefense() const {return sea&&!outerPort()&&frame-mem.mechFrame<2600;}
    bool convoyRisk() const {return wealth&&spawn==0&&mem.country=="Alliance";}
    bool ferryLanded() const {
        if(!wealth||mem.ferry<2)return false;
        for(auto& u:units)if(eng(u.t)&&d2(u.p,{84,84})<sq(22))return true;
        return false;
    }
    Track& tr(const Unit& u){return tracks[u.idx];}
    bool explored(P p) const {return p.valid()&&ra_arena::explored_cell_at(v,p.x,p.y).kind>=0;}
    bool screened(const Unit& e) const {
        if(!land||!e.t.ends_with("CNST")||mem.masonry.size()<8)return false;
        int walls=0;
        for(int i=-1;i<=4;i++)for(int j=-1;j<=4;j++)if(i==-1||j==-1||i==4||j==4)
            walls+=mem.masonry.contains((e.p+P{i,j}).key());
        return walls>=8;
    }
    void startup(){
        if(!mem.home.valid()){
            S md=v["matchInfo"]["mode"]["id"].string();
            S map=v["matchInfo"]["map"]["name"].string();
            if(md=="meatgrind" || map=="TOUROFEGYPT.MAP")mem.mode=Egypt;
            if(md=="megawealth" || map=="XMP10S4.MAP")mem.mode=Wealth;
            if(md=="navalwar" || map=="XTsunami.MAP")mem.mode=Sea;
            mem.home=units.empty()?(buildings.empty()?P{40,82}:buildings[0].center()):units[0].p;
            int best=999999;
            for(int j=0;j<4;++j)if(md.empty()||j==int(mem.mode))for(int i=0;i<int(starts[j].size());i++){
                int dst=d2(mem.home,starts[j][i]);if(dst<best){best=dst;mem.spawn=i;mem.mode=Mode(j);}
            }
            mem.guess=mem.spawn^1;
            if(mem.mode==Ice&&mem.spawn==6)mem.guess=0;
            if(mem.mode==Egypt&&mem.spawn==4)mem.guess=1;
            mem.visited[mem.spawn]=1000000;
        }
        for(auto& x:v["players"].array())if(!x["own"].boolean()&&!x["country"].string().empty())mem.country=x["country"].string();
        mem.allied=one(mem.country,{"Americans","Alliance","British","Germans","French"});
        mem.soviet=one(mem.country,{"Arabs","Africans","Russians","Confederation"});
        mode=mem.mode;spawn=mem.spawn;home=mem.home;
        sea=mode==Sea;wealth=mode==Wealth;land=!sea&&!wealth;
    }
    void matchUnits(){
        vector<char> used(mem.prev.size());
        tracks.reserve(units.size());
        for(auto& u:units){
            int idx=-1,best=200;
            for(size_t i=0;i<mem.prev.size();++i){
                auto& r=mem.prev[i];if(used[i]||r.type!=u.t)continue;
                int score=d2(u.p,r.p)*4+abs(u.hp-r.lastHp)/5;
                if(score<best){best=score;idx=int(i);if(!score)break;}
            }
            Track t;
            if(idx>=0){used[idx]=1;t=std::move(mem.prev[idx]);}
            else {t.type=u.t;t.serial=mem.nextId++;t.born=tick;t.job=++mem.built[t.type];}
            if(u.p!=t.p)t.moved=tick;
            if(u.cargo!=t.cargo||u.p!=t.p)t.work=tick;
            t.cargo=u.cargo;
            t.p=u.p;t.lastHp=u.hp;u.idx=int(tracks.size());tracks.push_back(std::move(t));
        }
    }
    void intelligence(){
        auto& pts=starts[mode];
        double best=1e9, urgency=1e9;
        int attackers=0,dogs=0;
        auto* y=first("NAYARD");
        mem.maxOils=max(mem.maxOils,count("CAOILD"));
        if(wealth&&frame>=24000&&mem.siegeStart<0&&count("CAOILD")>=3&&
             mem.total("ZEP")>=3&&count("NACNST")&&count("NATECH"))mem.siegeStart=frame;
        for(auto& e:enemies){
            double d=dist(home,e.p);
            if(one(e.t,{"YURI","YURIPR","YAPSYT","MIND","VIRUS"}))mem.psiSeen=tick;
            if(e.t!="SPYP"&&e.t!="CAOILD")mem.lastContact=tick;
            if(e.t.ends_with("CNST")){mem.capital=e.center();mem.lastCapital=tick;}
            if(e.building&&e.t!="CAOILD"&&!e.t.ends_with("WALL")){
                if(e.t.ends_with("YARD")){mem.dockSight=e.center();mem.lastShipyard=tick;}
                auto it=find_if(mem.sites.begin(),mem.sites.end(),[&](const Site& s){return s.p==e.center();});
                if(it==mem.sites.end()){
                    if(mem.sites.size()<120)mem.sites.push_back({e.center(),string(e.t),tick,e.hp});
                }else{it->seen=tick;it->hp=e.hp;if(it->type!=e.t)it->type=e.t;}
                double value=d-(important(e.t)?100:0)-(e.t.ends_with("CNST")?120:0);
                if(value<best){best=value;mainTarget=&e;}
            }
            if(!e.building){
                if(e.inf&&e.t!="SLAV"&&!air(e.t))enemyInf++;
                if(e.inf&&d<38&&one(e.t,{"E2","E1","INIT","SHK","GGI"}))attackers++;
                if(one(e.t,{"DOG","ADOG"})&&d<36)dogs++;
                if(air(e.t)&&e.t!="SPYP"){enemyAir++;if(d<27){localAir++;mem.lastAir=tick;}}
                if(ship(e.t)){
                    enemyBoats++;mem.fleetSeen=tick;mem.shipContact=e.p;
                    if(!one(e.t,{"SAPC","YHVR","LCRF","HYD","AEGIS"}))dangerBoats++;
                    if(d<32)++localBoats;
                    if(y&&dist(e.p,y->p)<18)++shipsNearDock;
                }
                if(!e.inf&&!air(e.t)&&!miner(e.t)&&!ship(e.t))enemyTanks++;
            }
            if(!e.building&&!miner(e.t)&&e.t!="SPYP"&&d<20){
                ++threats;mem.lastThreat=tick;
                if(!air(e.t)&&!ship(e.t)){localGround++;if(d<13)mem.homeAttack=tick;}
                double value=d-(eng(e.t)?15:0);if(value<urgency){urgency=value;alarm=&e;}
            }
        }
        mem.highInf=max(mem.highInf,enemyInf);
        if(mode==Egypt&&frame>=900&&frame<=1920){
            int guns=enemy("NALASR")+enemy("YAGGUN");
            if(guns>=2||(guns==1&&enemyInf>=5))mem.strongpoint=true;
            if(enemy("GAPILL")>=2&&enemyInf>=2&&frame<1800)mem.strongpoint=true;
        }
        if(armorPlan()&&frame<3060&&enemyInf>=13)mem.mobilized=true;
        if(mode==Ice&&frame<4050&&mem.infantryRush&&attackers>=11)mem.columns=true;
        if(mode==Ice&&frame<=6100&&mem.allied&&(enemy("GAPILL")>=2||enemy("JUMPJET")||enemy("GAAIRC")||enemy("AMRADR")))mem.airBase=true;
        if(land&&frame<2680&&(attackers>=8||(mem.soviet&&dogs>=2&&frame<=1800)))mem.infantryRush=true;
        if(sea){
            int buildingsSeen=0;
            for(auto& e:enemies)if(e.building&&e.t!="CAOILD"&&!e.t.ends_with("WALL"))++buildingsSeen;
            if(buildingsSeen!=mem.remaining){mem.lastBreak=tick;mem.remaining=buildingsSeen;}
            if(enemy("ROBO")||enemy("GAROBO"))mem.mechFrame=frame;
            if(enemy("GHOST")||enemy("TANY"))mem.swimmers=tick;
            if(dangerBoats){
                mem.enemyNavyUntil=tick+145;
                mem.coverBoats=max(mem.coverBoats,min(13,2+dangerBoats+enemy("BSUB")));
            }else if(tick>mem.enemyNavyUntil)mem.coverBoats=0;
            if(shipsNearDock)mem.yardThreat=tick;
            mem.beach={};
            for(auto& b:buildings)if(!b.t.ends_with("YARD") && d2(b.p,home)>sq(30)){
                if(!mem.beach.valid()||b.t=="CAOILD")mem.beach=b.center();
            }
        }
        mem.maxAir=max(mem.maxAir,localAir);
        if(localAir)mem.defendAir=max(mem.defendAir,min(6,localAir+1));
        if(tick-mem.lastAir>240)mem.defendAir=0;
        if(tick%8==0){
            erase_if(mem.sites,[&](const Site& s){
                if(s.seen==tick)return false;
                if(tick-s.seen>1500||s.hp<=10)return true;
                for(auto& u:units)if(d2(u.p,s.p)<26)return true;
                for(auto& u:buildings)if(d2(u.p,s.p)<24)return true;
                return false;
            });
        }
        mem.noContact=tick-mem.lastContact;
        if(mainTarget){
            fortified=screened(*mainTarget);
            if(mem.seenBase<0)mem.seenBase=tick;
            mem.base=mainTarget->center();mem.lastBase=tick;
            int near=100000;
            for(int i=0;i<int(pts.size());i++)if(i!=spawn&&d2(pts[i],mem.base)<near){near=d2(pts[i],mem.base);mem.guess=i;}
            if(!land && important(mainTarget->t))mem.island=mem.guess;
        }
        if(!land && mem.island>=0)mem.guess=mem.island;
        if(!mainTarget && (tick%8==0)&&(land||mem.island<0)){
            for(int i=0;i<int(pts.size());i++)if(i!=spawn&&explored(pts[i]))mem.visited[i]=max(1,mem.visited[i]);
            if((land&&mem.visited[mem.guess]&&(mem.visited[mem.guess]==1||tick-mem.lastRecon>144))||(!land&&tick-mem.lastSpy>110&&tick-mem.lastSpy<=118&&mem.lastSpy>0)){
                mem.visited[mem.guess]=tick;
                mem.lastRecon=tick;
                int next=mem.guess;
                for(int i=0;i<int(pts.size());i++)if(i!=spawn&&mem.visited[i]<mem.visited[next])next=i;
                mem.guess=next;
            }
        }
        goal=mainTarget?mainTarget->center():((tick-mem.lastBase<160&&mem.lastBase>=0)?mem.base:pts[mem.guess]);
    }
    bool push(string s,S a={},S c={}){
        if(s.empty()||s=="wait"||s.size()>96||int(orders.size())>=cap||(!a.empty()&&actors.contains(a))||(!c.empty()&&products.contains(c)))return false;
        if(!a.empty())actors.insert(a);
        if(!c.empty())products.insert(c);
        orders.push_back(std::move(s));return true;
    }
    bool act(Action a){
        if(!a)return false;
        bool prod=one((*a)["kind"].string(),{"produce","place","cancel","hold","resume"});
        S c=(*a)["category"].string();
        if(prod&&c.empty())return false;
        return push(string((*a)["id"].string()),(*a)["unit"].string(),prod?c:S{});
    }
    bool produce(S t){
        auto it=offers.find(t);if(it==offers.end())return false;
        S c=(*it->second)["category"].string();
        if(busy(c))return false;
        return act(it->second);
    }
    // A single advance ticket removes the idle frames at the end of short jobs.
    bool queueOne(S t){
        if(!offers.contains(t))return false;
        auto a=offers.at(t);S c=(*a)["category"].string();
        if(!busy(c))return act(a);
        if(!lanes.contains(c)||products.contains(c))return false;
        auto& p=*lanes.at(c);
        if(p["type"].string()!=t||p["queued"].integer()||p["state"].string()!="building")return false;
        for(auto& row:v["production"].array())if(row["category"].string()==c&&row["state"].string()=="queued")return false;
        return act(a);
    }
    bool self(const Unit& u,S k){for(auto a:byKind[k])if((*a)["unit"].string()==u.id)return act(a);return false;}
    bool march(const Unit& u,P to,bool attack=true,int refresh=44){
        if(!to.valid()||actors.contains(u.id)||to==u.p)return false;
        if(!v["exploredTerrain"].is_array())return false;
        bool ag=attack&&u.cap("attack_march");
        if(!ag&&!u.cap("march"))return false;
        Track& t=tr(u);
        S k=ag?"advance":"move";
        if(t.order==k&&d2(t.dest,to)<=2&&tick-t.sent<refresh&&(tick-t.moved<5||tick-t.sent<9||(d2(u.p,to)<9&&tick-t.sent<32)))return true;
        if(push(ag?req::attack_march(tick,u.id,to.x,to.y):req::march(tick,u.id,to.x,to.y),u.id)){
            t.order=k;t.sent=tick;t.dest=to;return true;
        }
        return false;
    }
    bool focus(const Unit& u,const Unit& e,S k="attack",int refresh=24){
        if(actors.contains(u.id))return false;
        auto& t=tr(u);
        if(t.order==k&&t.targetType==e.t&&d2(t.dest,e.p)<=2&&tick-t.sent<refresh)return true;
        for(auto a:targeted[u.id])if((*a)["kind"].string()==k && (*a)["target"].string()==e.id && act(a)){
            t.sent=tick;t.order=k;t.targetType=e.t;t.dest=e.p;return true;
        }
        return false;
    }
    vector<string> finish(){mem.prev=std::move(tracks);return std::move(orders);}
};
} // namespace tigris
