#include "world.hpp"
#include <map>
#include <utility>

namespace kestrel {

struct Intel {
    Cell p;
    std::string type;
    int last_seen;
};

class Commander {
    Cell home, expected, origin, landing;
    bool forward_base = false, base_set = false, settling = false;
    Cell column, yard, last_site;
    bool urban=false, ice=false;
    int search_started=-1;
    std::unordered_set<int> tried_sites;
    int broke_ticks = 0;
    int opening_cash = 10000;
    std::unordered_map<std::string,Track> tracks;
    std::map<int,Intel> sites;
    std::vector<Cell> frontier;
    std::unordered_map<int,int> visits;
    int initial_army = 0;
    int trained_engineers = 0, trained_seals = 0, trained_rockets = 0, trained_planes = 0;
    std::string scout;
    Cell assembly;
    bool assault = false;
    int armor = 0;
    int enemy_aa_until = -1;
    bool found_yard = false;
    Cell escort_line;
    std::string fire_target;
    int group_size=0;
    int local_enemy = 0;
    int fort_seen = -1000, wave_until = -1;
    bool fortified = false, assemble_armor = false;
    std::unordered_map<std::string,int> repair_tick;
    int last_harvest = -200, last_contact = 0;
    bool cleared_spawn = false;

    static int zone(Cell c) { return (c.x/8) + 64*(c.y/8); }

    bool army_overextended(const World& w) const {
        return assault && armor<3 && !w.n("SREF") && local_enemy>=3;
    }

    void read_map(World& w) {
        if (!home.valid()) {
            for (auto& u : w.units) if (mcv(u.type)) home = u.p;
            if (!home.valid() && !w.buildings.empty()) home = w.buildings.front().p;
            if (!home.valid()) home = w.rally;
            opening_cash = w.credits;
            initial_army = int(w.units.size()) - 1;
            // Public default 1v1 starts, used as scouting destinations.
            struct Starts { Cell rally, a, b; };
            constexpr Starts starts[] = {
                {{100,100},{39,82},{146,76}}, {{84,85},{79,109},{89,61}},
                {{66,66},{41,91},{91,41}}, {{69,68},{56,81},{82,54}}
            };
            expected = {std::clamp(2*w.rally.x-home.x,0,511),
                        std::clamp(2*w.rally.y-home.y,0,511)};
            for (auto s : starts) if (s.rally == w.rally) {
                expected = distance(home,s.a) < distance(home,s.b) ? s.b : s.a;
            }
        }
        if (!origin.valid()) {
            origin=home;
            urban=w.rally==Cell{69,68};
            ice=w.rally==Cell{100,100};
            forward_base=!urban && !ice && !(initial_army>=5 && opening_cash<=5000 && distance(home,expected)>60);
            double len=std::max(1.,distance(home,expected));
            landing={int(std::lround(expected.x+(home.x-expected.x)*9.0/len)),
                     int(std::lround(expected.y+(home.y-expected.y)*9.0/len))};
        }
        for (auto& e : w.enemies) {
            if (e.type.ends_with("CNST")) { expected={e.p.x+1,e.p.y+1}; break; }
        }
        if (!base_set) {
            for (auto& u : w.units) if (mcv(u.type)) column=u.p;
            if (distance(column,landing)<4 || w.tick>=165) settling=true;
            for (auto& e : w.enemies) {
                if (e.cat=="building" && !e.type.starts_with("CA") &&
                    distance(column,e.p)<13) {
                    landing=column;
                    if (!found_yard && distance(e.p,expected)>22) expected=e.p;
                    settling=true;
                }
                if (initial_army>0 && !miner(e.type) && e.cat=="vehicle" && distance(column,e.p)<12)
                    settling=true;
            }
        }
        if (!base_set) for (auto& b : w.buildings) if (b.type=="GACNST") {
            yard=b.p;
            home={b.p.x+1,b.p.y+1};
            base_set=true;
            if (distance(home,expected)>24) forward_base=false;
        }
        assembly = {int(std::lround(home.x+(expected.x-home.x)*7.0/std::max(1.,distance(home,expected)))),
                    int(std::lround(home.y+(expected.y-home.y)*7.0/std::max(1.,distance(home,expected))))};
        local_enemy=0;
        for (auto& e : w.enemies)
            if (e.cat!="building" && !miner(e.type) && distance(e.p,home)<25) ++local_enemy;
        if (w.tick==0 && initial_army>=5) {
            for (auto& u : w.units) if (u.type=="MTNK" && scout.empty()) scout=u.id;
        }
        armor=w.n("MTNK")+w.n("MGTK")+w.n("SREF");
        int anti_air_strength=0, towers=0;
        bool cannon=false;
        for (auto& e : w.enemies) {
            if (antiair(e.type)) anti_air_strength+=e.cat=="building"?3:1;
            if (e.type=="GTGCAN" || e.type=="YAPSYT") cannon=true;
            if (e.type=="ATESLA" || e.type=="TESLA") ++towers;
            if (e.type.ends_with("CNST")) found_yard=true;
        }
        if (cannon || (towers>=2 && anti_air_strength>=2)) fort_seen=w.tick;
        fortified=(w.tick>1500 && w.tick-fort_seen<230);
        if (fortified && (armor>=6 || (w.n("SREF")>=3 && armor>=4))) wave_until=w.tick+125;
        assemble_armor=fortified && w.tick>360 && w.tick>wave_until;
        if (anti_air_strength>=4) enemy_aa_until=w.tick+95;
        if (!w.enemies.empty()) last_contact=w.tick;
        if (armor>=8 || (w.n("SREF") && armor>=4) || w.n("SREF")>=2 ||
            (w.tick>600 && armor>=4) || (w.tick>1100 && !local_enemy)) assault=true;
        if (army_overextended(w)) assault=false;
        if (initial_army>=5 && !urban && w.tick>42 && w.tick<200) assault=true;
        if (forward_base) assault=true;
        for (auto& u : w.units) {
            auto& t = tracks[std::string(u.id)];
            if (t.seen<0) {
                if (engineer(u.type)) ++trained_engineers;
                if (seal(u.type)) ++trained_seals;
                if (u.type=="JUMPJET") ++trained_rockets;
                if (u.type=="BEAG") ++trained_planes;
            }
            if (u.hp<t.hp) t.wounded=w.tick;
            t.hp=u.hp;
            if (t.entrenched && u.p!=t.foxhole) t.entrenched=false;
            if (u.p != t.last_pos || u.cargo != t.cargo || t.seen < w.tick-1) t.moved = w.tick;
            t.last_pos = u.p;
            t.seen = w.tick;
            t.cargo = u.cargo;
            if (miner(u.type)) last_harvest = w.tick;
            visits[zone(u.p)] = w.tick;
        }
        for (auto& e : w.enemies) if (e.cat == "building")
            sites.insert_or_assign(e.p.key(),Intel{e.p,std::string(e.type),w.tick});
        for (auto it=sites.begin(); it!=sites.end();) {
            auto& s = it->second;
            if (s.last_seen != w.tick && (w.visible(s.p) || w.tick-s.last_seen>400)) it=sites.erase(it);
            else ++it;
        }
        if (w.visible(expected)) cleared_spawn = true;
        if (w.tick % 50 == 0) {
            for (auto it=tracks.begin(); it!=tracks.end();) {
                if (w.tick-it->second.seen > 200) it=tracks.erase(it);
                else ++it;
            }
        }
        update_frontier(w);
        update_escort(w);
    }

    // In a town the starting infantry can occupy houses. Keep the tanks
    // within supporting distance of the infantry still crossing open ground.
    void update_escort(const World& w) {
        escort_line={}; fire_target.clear(); group_size=0;
        if (!urban || initial_army<5 || w.tick>245) return;
        int fx=0,fy=0,feet=0,tx=0,ty=0;
        for (auto& u : w.units) {
            if (u.type=="E1" || u.type=="GGI") { fx+=u.p.x; fy+=u.p.y; ++feet; }
            if (u.type=="MTNK") { tx+=u.p.x; ty+=u.p.y; ++group_size; }
        }
        if (feet<2 || !group_size) return;
        Cell foot{fx/feet,fy/feet}, tanks{tx/group_size,ty/group_size};
        double d=std::max(1.,distance(foot,expected));
        escort_line={int(std::lround(foot.x+3*(expected.x-foot.x)/d)),
                     int(std::lround(foot.y+3*(expected.y-foot.y)/d))};
        double best=-1e6;
        for (auto& e : w.enemies) {
            double range=distance(tanks,e.p);
            if (range>14 || e.cat!="vehicle" || miner(e.type) || mcv(e.type)) continue;
            double value=.5*(100-e.hp)-range*2;
            if (value>best) {best=value; fire_target=e.id;}
        }
    }

    void update_frontier(const World& w) {
        if ((cleared_spawn || w.tick>120) && (frontier.empty() || w.tick % 30 == 0)) {
            std::vector<unsigned char> known(512*512);
            for (const auto& row : w.view["exploredTerrain"].array()) {
                const int y=int(row["y"].integer(-1));
                int x=int(row["x"].integer());
                if (y < 0 || y >= 512) continue;
                for (char c : row["cells"].string()) {
                    if (x>=0 && x<512 && c!='f') known[y*512+x]=1;
                    ++x;
                }
            }
            frontier.clear();
            for (const auto& row : w.view["exploredTerrain"].array()) {
                const int y=int(row["y"].integer(-1));
                if (y<3 || y>508 || y%3) continue;
                int x0=int(row["x"].integer());
                int end=std::min(509,x0+int(row["cells"].string().size()));
                for (int x=std::max(3,x0); x<end; ++x) {
                    Cell p{x,y}; int k=p.key();
                    if (x%3 || !known[k]) continue;
                    if (!known[k+3] || !known[k-3] || !known[k+1536] || !known[k-1536])
                        frontier.push_back(p);
                }
            }
        }
    }

    Cell explore(const World& w, const Object& u, const Track& t) const {
        if (!cleared_spawn) return expected;
        if (t.command == "march" && t.goal.valid() && distance(u.p,t.goal)>4 &&
            w.tick-t.changed<35 && w.tick-t.moved<13) return t.goal;
        const Cell anchor = distance(u.p,expected)>40 ? expected : u.p;
        Cell best=expected;
        double value=-1e9;
        for (Cell p : frontier) {
            if (distance(u.p,p)<4) continue;
            auto it=visits.find(zone(p));
            int age=it==visits.end() ? 1000 : w.tick-it->second;
            double score = -0.6*distance(p,anchor) - 0.35*distance(p,expected)
                -0.15*distance(u.p,p) + 0.12*std::min(500,age);
            if (score>value) { value=score; best=p; }
        }
        return best;
    }

    static double resource_distance(Cell p, const World& w) {
        double d=80;
        for (Cell c : w.gems) d=std::min(d,distance(p,c)*0.82-3);
        for (Cell c : w.ore) d=std::min(d,distance(p,c));
        return d;
    }

    double site_score(const World& w, const Action& a, Cell threat) const {
        const auto p=a.p;
        Cell center{p.x+1,p.y+1}, exit{p.x+1,p.y+3};
        double closest=30, crowd=0, obstruction=0;
        for (auto& b : w.buildings) {
            double d=distance(b.p,p);
            closest=std::min(closest,d);
            crowd+=std::max(0.,6.-d);
            if (b.type=="GAREFN" || b.type=="GAWEAP" || b.type=="GAPILE") {
                Cell door{b.p.x+1,b.p.y+3};
                obstruction+=std::max(0.,4.-distance(center,door));
            }
        }
        double safety=distance(center,expected)-distance(home,expected);
        double forward=-safety;
        double score=-crowd*0.7-obstruction*5 - std::max(0.,closest-8.)*.6;
        if (a.lane!="defense" && !forward_base) {
            score-=std::max(0.,distance(home,p)-22.)*2.7;
            for (auto& e : w.enemies) {
                if (e.cat=="building" && !turret(e.type)) continue;
                score-=std::max(0.,14.-distance(e.p,center))*(turret(e.type)?2.4:.8);
            }
        }
        if (a.type=="GAREFN") {
            if (w.n("GAREFN")<3) score-=std::max(0.,distance(p,home)-16.)*3.0;
            return score-4.8*resource_distance(exit,w) + std::min(9.,closest)*0.4;
        }
        if (a.type=="GAWEAT" || a.type=="GASPYSAT" || a.type=="GACSPH")
            return score+std::clamp(safety,-14.,14.)*1.1-distance(home,p)*.4;
        if (a.lane=="defense") {
            if (forward_base) return score*.2-2.5*distance(center,expected);
            return score-2.3*distance(p,threat)+forward*0.8;
        }
        if (a.type=="GAPILE" || a.type=="GAWEAP") return score+1.2*forward-.16*distance(p,home);
        if (forward_base && a.type=="GAPOWR" && !w.n("GAPILE")) return score+2.0*forward;
        if (a.type=="GAPOWR" && w.n("GAREFN")==0)
            return score-2.4*resource_distance(center,w)+0.35*forward;
        return score+std::clamp(safety,-10.,10.)*.45-.38*distance(home,p);
    }

    bool lean_opening() const {return opening_cash<=5000;}

    static bool one_of_land(int k) { return k==0 || k==1 || k==7 || k==8; }

    // A moving MCV may cross many legal movement cells without finding a
    // legal foundation. Keep the last cell where the host actually offered deploy.
    void deploy_mcv(World& w, Orders& o) {
        for (auto& u : w.units) if (mcv(u.type)) {
            Track& t=tracks[std::string(u.id)];
            if ((w.tick>8 && w.tick-t.moved>12) || u.hp<85 ||
                distance(u.p,expected)<16 || (ice && w.tick>82)) settling=true;
            if ((!forward_base || settling) && search_started<0) search_started=w.tick;
            bool deploy_here=!forward_base || base_set || settling;
            bool available=false;
            for (auto* a : w.by_actor[u.id]) if (a->kind=="deploy") {
                available=true;
                last_site=u.p;
                if (deploy_here) o.action(*a,1005);
            }
            if (deploy_here && !available && search_started>=0 && w.tick-search_started>15 &&
                last_site.valid() && distance(u.p,last_site)>3) {
                o.cell(u,"march",last_site,994,t,25);
            } else if (deploy_here && !available && t.command=="march" && u.cap("stop") && t.goal!=last_site) {
                auto id="r:"+std::to_string(w.tick)+":stop:"+std::string(u.id);
                o.proposals.push_back({991,std::move(id),u.id,{},"stop",{},{},&t});
            } else if (deploy_here && !available && w.tick-t.moved>=3 && w.tick-t.changed>=6) {
                const Action* step=nullptr;
                double best=-1e9;
                for (auto* a : w.by_actor[u.id]) if (a->kind=="move") {
                    double value=0;
                    for (int dx=-1;dx<=1;++dx) for (int dy=-1;dy<=1;++dy) {
                        int k=w.grid.kind_at(a->p.x+dx,a->p.y+dy);
                        value+=k==7 ? 3.5 : one_of_land(k)?1.8:-4;
                        if (!w.grid.object_at(a->p.x+dx,a->p.y+dy).empty()) value-=7;
                    }
                    for (auto& b:w.buildings) value-=std::max(0.,6.-distance(b.p,a->p));
                    for (auto& n : w.neutral) value-=std::max(0.,5.-distance(n.p,a->p))*3.0;
                    for (auto& e : w.enemies) if (e.cat=="building") value-=std::max(0.,5.-distance(e.p,a->p))*3.0;
                    if (tried_sites.count(a->p.key())) value-=30;
                    if (distance(a->p,u.p)<2) value-=8;
                    value-=0.12*distance(a->p,forward_base?landing:home);
                    value+=0.16*distance(a->p,u.p);
                    if (a->p==t.goal) value-=3;
                    if (value>best) {best=value; step=a;}
                }
                if (step) { tried_sites.insert(step->p.key()); o.action(*step,990,&t); }
            } else if (!deploy_here) advance(w,o,u,t,landing,false);
        }
    }

    void maintain(World& w, Orders& o, bool income, bool replacing_miner) {
        const Action* sale=nullptr;
        double sale_value=0.;
        for (auto& b : w.buildings) {
            double value=0;
            if (b.type.ends_with("CNST") && b.p!=yard && w.n("GACNST")+w.n("YACNST")+w.n("NACNST")>=2 &&
                (broke_ticks>=4 || (b.hp<50 && w.credits<2000)))
                value=180;
            if (broke_ticks>15 && w.buildings.size()>2) {
                if (b.type=="GAPILL" && w.n("GAPILL")>1) value=77;
                if (b.type=="GATECH" || b.type=="GAOREP" || b.type=="GASPYSAT") value=81;
                if (b.type=="GAPOWR" && w.power-w.drain>=140) value=69;
                if (b.type=="ATESLA" && w.n("ATESLA")>=2) value=78;
                if (b.type=="GAAIRC" && !w.n("BEAG")) value=84;
                if (b.type=="GAWEAP" && w.n("GAREFN")==0) value=88;
                if (b.type=="GAREFN" && w.n("GAREFN")>1) value=100;
            }
            if (value<=sale_value) continue;
            for (auto* a : w.by_actor[b.id]) if (a->kind=="sell") {sale=a; sale_value=value;}
        }
        if (sale) o.action(*sale,996);
        if (broke_ticks>=6) for (auto* a : w.by_kind["cancel"]) {
            if (a->lane=="defense" || a->lane=="aircraft" ||
                (a->lane=="infantry" && (replacing_miner || a->type!="ENGINEER")) ||
                (replacing_miner && (a->lane=="building" || (a->lane=="vehicle" && a->type!="CMIN")))) o.action(*a,988);
        }
        for (auto* a : w.by_kind["repair"]) {
            auto [it,added]=repair_tick.try_emplace(std::string(a->actor),-30);
            if ((w.credits>(income?140:1600) || (a->type.ends_with("CNST") && w.credits>350)) && w.tick-it->second>=14) {
                o.action(*a,850);
                it->second=w.tick;
            }
        }
        for (auto* a : w.by_kind["resume"]) o.action(*a,910);
    }

    void base(World& w, Orders& o) {
        int close_tanks=0,close_foot=0,air=0, oils=0;
        Cell threat=expected;
        double closest=1000;
        for (auto& e : w.enemies) {
            double d=distance(e.p,home);
            if (e.cat=="aircraft" || e.type=="JUMPJET" || e.type=="DISK" || e.type=="ZEP") {
                ++air;
            }
            if (d>32 || e.cat=="building" || miner(e.type)) continue;
            if (d<closest) { closest=d; threat=e.p; }
            if (e.cat=="vehicle") ++close_tanks;
            if (e.cat=="infantry") ++close_foot;
        }
        for (auto& n : w.neutral)
            if (n.type=="CAOILD" || (tech_neutral(n.type) && distance(n.p,home)<30)) ++oils;
        deploy_mcv(w,o);
        std::unordered_map<Text,std::pair<double,const Action*>> placement;
        for (auto* a : w.by_kind["place"]) {
            double score=site_score(w,*a,threat);
            auto& pick=placement[a->lane];
            if (!pick.second || score>pick.first) pick={score,a};
        }
        for (auto& [lane,p] : placement) o.action(*p.second,1000);
        bool income=w.n("CMIN") || w.n("HARV") || w.n("CAOILD") ||
                    (last_harvest>=0 && w.tick-last_harvest<6);
        broke_ticks=(!income && w.credits<100) ? broke_ticks+1 : 0;
        bool replacing_miner=!income && w.n("GAWEAP") && w.n("GAREFN") && w.tick-last_harvest>10;
        maintain(w,o,income,replacing_miner);
        // Production is paid in installments. Until the first miner delivers,
        // reserve the outstanding refinery cost before starting optional lanes.
        int ref_reserve=2000;
        int secondary_due=0;
        auto price=[](Text t) {
            if (t=="ADOG" || t=="E1") return 200;
            if (t=="ENGINEER" || t=="GAPILL") return 500;
            if (t=="GGI") return 400;
            return 1000;
        };
        if (!income && opening_cash<=5000) {
            for (auto& q : w.view["production"].array()) {
                int remaining=100-int(q["progress"].integer());
                if (q["type"].string()=="GAREFN") ref_reserve=20*remaining;
                if (q["category"].string()!="building") secondary_due+=price(q["type"].string())*remaining/100;
            }
        }
        auto make=[&](Text type,double priority) {
            auto it=w.products.find(type);
            if (it==w.products.end() || w.busy.count(it->second->lane)) return;
            if (replacing_miner && w.credits<1400 && type!="CMIN") return;
            if (type!="CMIN" && !income && opening_cash<=5000 && (w.n("GACNST") || w.n("NACNST") || w.n("YACNST")) && it->second->lane!="building") {
                if (w.credits<ref_reserve+secondary_due+price(type)+30) return;
                if ((w.tick%2==0)!=(it->second->lane=="infantry")) return;
            }
            o.action(*it->second,priority);
        };
        const int ref=w.n("GAREFN"), barr=w.n("GAPILE"), war=w.n("GAWEAP");
        const int pad=w.n("GAAIRC")+w.n("AMRADR"), lab=w.n("GATECH");
        const int miners=w.n("CMIN");
        const int seal_count=w.n("GHOST")+w.n("TANY");
        const int rich=w.credits;
        if (w.n("GAPOWR")==0 || w.power<w.drain) make("GAPOWR",979);
        bool need_scout=forward_base || initial_army<5 || urban;
        if (!barr && (ref || need_scout)) make("GAPILE",972);
        if (!ref) make("GAREFN",970);
        if (ref && !barr) make("GAPILE",969);
        if ((forward_base || (urban && (!lean_opening() || ref>=2))) && ref && !pad) make("GAAIRC",964);
        bool lean=opening_cash<=5000;
        if (ref==1 && lean && !war) make("GAREFN",962);
        if (ref && barr && !war && (!lean || ref>=2)) make("GAWEAP",961);
        if (!pad && ref && (!lean || ref>=2)) make("GAAIRC",958);
        if (ref==1 && (war || pad)) make("GAREFN",955);
        if (ref>=2 && w.power-w.drain<45 && (rich>200 || w.power<=w.drain)) make("GAPOWR",957);
        if (urban && pad && ref==2 && !war && opening_cash<=10000) make("GAREFN",963);
        if (ref>=2 && pad && war && !lab && (!urban || miners>=3 || rich>2200)) make("GATECH",954);
        if (ref>=2 && ref<5 && miners>=ref && miners<5 && (rich>1600 || (w.tick>525 && rich>480)))
            make("GAREFN",942);
        if (pad && w.power-w.drain<20 && rich>380) make("GAPOWR",952);
        if (war && lab && ((armor>=3 && rich>3100) || (w.tick-last_contact>100 && miners>=2 && rich>280)) && w.n("GASPYSAT")==0) make("GASPYSAT",936);
        if (lab && armor>=4 && ref>=2 && rich>3000 && w.n("GAOREP")==0) make("GAOREP",939);
        bool siege_economy=fortified && miners>=2 && w.tick>390;
        if (lab && ref>=2 && (rich>2600 || (siege_economy && rich>75)) && !w.n("GAWEAT"))
            make("GAWEAT",943);
        for (auto& q : w.view["production"].array()) {
            if (q["type"].string()=="GAWEAT" && w.power-w.drain<205 && rich>220)
                make("GAPOWR",956);
        }
        if (pad && pad<3 && w.n("BEAG")>=4*pad-1 && rich>3100) make("GAAIRC",930);
        if (war && war<3 && lab && rich>4000) make("GAWEAP",925);
        if (barr==1 && lab && rich>6500) make("GAPILE",921);

        int def=w.n("GAPILL")+w.n("ATESLA");
        if (close_foot && closest<18 && def<1 && rich>230) make("GAPILL",805);
        if (close_tanks>=2 && closest<22 && w.n("ATESLA")<2 && rich>390) make("ATESLA",813);
        if (air && w.n("NASAM")<std::min(3,(air+1)/2) && rich>440) make("NASAM",810);
        if (forward_base && barr && def<3 && (!w.enemies.empty() || def==0) && rich>110)
            make("GAPILL",858);
        if (forward_base && barr && !w.n("ATESLA") && pad && rich>600) make("ATESLA",859);
        if (forward_base && barr && !w.enemies.empty() && w.n("ENGINEER")<2 && trained_engineers<10 &&
            (rich>280 || !trained_engineers)) make("ENGINEER",865);
        bool dog_guard=false;
        for (auto& e : w.enemies) if (engineer(e.type) && distance(e.p,home)<18) dog_guard=true;
        if (barr && !w.n("ADOG") && ((w.tick<130 && !initial_army && trained_engineers<1) ||
            (dog_guard && rich>280))) make("ADOG",870);
        bool early_raid=w.tick<240 && trained_engineers<(opening_cash>=16000?2:1);
        bool oil_mission=oils>0 && trained_engineers<3+w.n("CAOILD");
        if ((early_raid || oil_mission) && !w.n("ENGINEER") && (rich>600 || (oil_mission && rich>340)))
            make("ENGINEER",840);
        if (lab && !w.n("TANY") && rich>1100) make("TANY",841);
        int rockies=w.n("JUMPJET");
        bool anti_air_seen=w.tick<enemy_aa_until;
        bool contested=close_foot>=2 || close_tanks>=2;
        int rocket_limit=2;
        if (forward_base || urban || (miners>=3 && (lab || rich>2500))) rocket_limit=12;
        if (anti_air_seen) rocket_limit=(rich>4500?4:2);
        if (pad && rockies<rocket_limit && (trained_rockets<4 || !anti_air_seen || rich>1600) &&
            (rich>1100 || (urban && (rich>350 || miners>=2)) || (lab && miners>=3 && rich>400))) make("JUMPJET",834);
        if (pad && !seal_count && (close_foot>=2 || opening_cash>=16000 || rockies>=2) &&
            (trained_seals<1 || rich>2700) && rich>600) make("GHOST",837);
        int infantry_goal=forward_base ? (rich>2100?9:4) :
            (initial_army>=5 && rich>2200 ? 8 : 4);
        if (w.n("E1")<infantry_goal && (rich>1200 || (forward_base && rich>430)) &&
            (!pad || local_enemy>2)) make("E1",827);
        if (!pad && close_tanks>=2 && w.n("GGI")<3 && rich>750) make("GGI",815);
        if (((close_foot>0 && closest<20) || (!initial_army && rich>5800)) &&
            w.n("E1")<3 && rich>520 && !pad) make("E1",800);
        int yards=w.n("GACNST")+w.n("NACNST")+w.n("YACNST");
        if (!yards) {
            if (war && ref && !w.n("AMCV")) make("AMCV",980);
            if (!war && pad) make("BEAG",870);
            if (barr && !war && !pad && rich>180) {
                make("GHOST",823);
                make("E1",820);
            }
        }
        if (war && miners==0 && w.tick-last_harvest>5) make("CMIN",905);
        if (war && (miners<2 || (miners<4 && ((ref>=2 && rich>320) || rich>1500) && !contested)) &&
            (rich>600 || miners<2 || !contested)) make("CMIN",878);
        if (air && w.n("FV")<std::min(3,air)) make("FV",871);
        if (lab && w.n("SREF")<std::max(3,w.n("MGTK")*2+1)) make("SREF",865);
        if (lab) make("MGTK",863);
        if (rich>2350 || contested || (miners>=3 && (armor<2 || rich>1100))) make("MTNK",853);
        bool fund_planes=(lab && miners>=3 && rich>1000) || rich>6500 ||
            (urban && ref>=2 && (rich>1200 || (miners>=4 && w.n("BEAG")<2)));
        if (urban && ref>=2 && !w.n("BEAG") && trained_planes<2 && rich>280) fund_planes=true;
        if (pad && w.n("BEAG")<4*pad && fund_planes && (rich>2400 || w.n("BEAG")<2))
            make("BEAG",867);
    }

    Cell objective(const World& w,const Object& u,const Track& t) const {
        Cell dest;
        double best=-1e9;
        for (const auto& [key,s] : sites) {
            double v=building_value(s.type)-distance(s.p,u.p)*1.05-(w.tick-s.last_seen)*.15;
            if (v>best) { best=v; dest=s.p; }
        }
        return dest.valid() ? dest : explore(w,u,t);
    }

    void advance(World& w, Orders& o, const Object& u, Track& t, Cell dest, bool fight) {
        if (!dest.valid()) return;
        const Text cmd=fight && u.cap("attack_march") ? "attack_march" : "march";
        int age=w.tick-t.changed;
        if (distance(u.p,dest)<1.5 && t.moved>=w.tick-7) return;
        if (w.tick-t.moved>=11 && age>=10 && (t.command=="march" || t.command=="attack_march")) {
            const Action* best=nullptr;
            double score=-1e9;
            for (auto* a : w.by_actor[u.id]) {
                if (a->kind!="move") continue;
                double stride=distance(a->p,u.p);
                if (stride<2.5) continue;
                double dx=dest.x-u.p.x,dy=dest.y-u.p.y;
                double side=(dx*(a->p.y-u.p.y)-dy*(a->p.x-u.p.x))/(1+distance(dest,u.p));
                double v=-distance(a->p,dest)+stride*.7+((w.tick/39)%2?side:-side)*.7;
                if (v>score) { score=v; best=a; }
            }
            if (best) { o.action(*best,405,&t); return; }
        }
        if (t.command=="move" && age<5) return;
        o.cell(u,cmd,dest,400,t,45);
    }

    void technician(World& w, Orders& o, const Object& u, Track& t,
                    std::unordered_map<int,int>& assigned) {
        const Object* best=nullptr;
        const Action* order=nullptr;
        double score=-1e9;
        auto consider=[&](const Object& dst,const Action* a,bool neutral) {
            if (neutral && !tech_neutral(dst.type)) return;
            double v=neutral ? (dst.type=="CAOILD"?116:dst.type=="CAAIRP"?91:70) :
                building_value(dst.type)+20;
            double d=distance(u.p,dst.p);
            v-=d*(neutral?1.4:1.12);
            v-=assigned[dst.p.key()]*75.;
            if (dst.p==t.goal) v+=6;
            if (a) v+=6;
            if (v>score) { score=v; best=&dst; order=a; }
        };
        for (auto& e : w.enemies) if (e.cat=="building" && !turret(e.type)) consider(e,nullptr,false);
        for (auto& n : w.neutral) if (tech_neutral(n.type)) consider(n,nullptr,true);
        for (auto* a : w.by_actor[u.id]) if (a->kind=="capture") {
            if (auto* dst=w.target(a->target)) consider(*dst,a,dst->id.starts_with("n"));
        }
        if (best) {
            ++assigned[best->p.key()];
            if (order) { o.action(*order,747,&t,32); return; }
            advance(w,o,u,t,best->p,false);
        } else advance(w,o,u,t,objective(w,u,t),false);
    }

    void harvesting(World& w, Orders& o,const Object& u,Track& t) {
        if (u.hp<75 && (w.tick%8==0 || t.command=="march")) {
            const Object* raider=nullptr;
            for (auto& e : w.enemies) {
                if (miner(e.type) || (e.cat=="building" && !turret(e.type))) continue;
                if (distance(e.p,u.p)<9 && (!raider || distance(e.p,u.p)<distance(raider->p,u.p))) raider=&e;
            }
            if (raider) {
                Cell safe;
                double best=1000;
                auto field=[&](Cell p) {
                    if (distance(p,raider->p)<16) return;
                    double v=distance(u.p,p)+.35*distance(home,p);
                    if (v<best) {best=v; safe=p;}
                };
                for (Cell p : w.gems) field(p);
                for (Cell p : w.ore) field(p);
                if (safe.valid()) {o.cell(u,"march",safe,650,t,20); return;}
            }
        }
        if (u.cargo>0 && w.tick-t.moved<55) return;
        if (u.cargo==0 && !w.gems.empty() && (t.command!="march" || w.tick-t.changed>32)) {
            double best_ore=60;
            for (Cell p : w.ore) best_ore=std::min(best_ore,distance(u.p,p));
            Cell gem;
            double best=1e6;
            for (Cell p : w.gems) {
                double d=distance(u.p,p);
                if (d<best) {best=d; gem=p;}
            }
            if (best>6 && best<std::min(34.,best_ore*1.8+16.) &&
                (t.command!="harvest" || w.tick-t.changed>25)) {
                bool danger=false;
                for (auto& e : w.enemies)
                    if (!miner(e.type) && (e.cat!="building" || turret(e.type)) &&
                        distance(e.p,gem)<12) danger=true;
                if (!danger) { o.cell(u,"march",gem,480,t,40); return; }
            }
        }
        if (w.tick-t.moved<15 && t.command=="harvest") return;
        if (t.command=="harvest" && w.tick-t.changed<30) return;
        const Action* best=nullptr;
        double score=-1e9;
        for (auto* a : w.by_actor[u.id]) if (a->kind=="harvest") {
            bool gem=w.grid.gems_at(a->p.x,a->p.y)==1;
            double d=distance(u.p,a->p);
            double v=(gem?7.:0.)-d;
            if (v>score) {score=v; best=a;}
        }
        if (best && (w.tick-t.moved>=20 || (u.cargo<=0 && w.grid.gems_at(best->p.x,best->p.y)==1)))
            o.action(*best,470,&t,40);
    }

    static double air_risk(const World& w, Cell from, Cell target) {
        double severity=0.;
        double dx=target.x-from.x, dy=target.y-from.y;
        double length=dx*dx+dy*dy;
        for (auto& e : w.enemies) {
            if (!antiair(e.type)) continue;
            bool tower=e.cat=="building";
            double f=std::clamp(((e.p.x-from.x)*dx+(e.p.y-from.y)*dy)/std::max(1.,length),0.,1.);
            double lateral=std::hypot(e.p.x-from.x-f*dx,e.p.y-from.y-f*dy);
            double radius=tower?10.:6.5;
            if (lateral<radius)
                severity+=std::min(1.,(radius-lateral)/4.)*(tower?1.:.45);
        }
        return severity;
    }

    double fight_score(const World& w,const Object& u,const Object& dst) const {
        double d=distance(u.p,dst.p);
        bool plane=u.type=="BEAG";
        bool foot=u.cat=="infantry";
        double s;
        if (dst.cat=="building") {
            s=building_value(dst.type);
            if (u.type=="ADOG") return -1e8;
            if (seal(u.type)) s+=38;
            if (u.type=="SREF") s+=23;
            if (fortified && dst.type.ends_with("POWR") && (plane || u.type=="JUMPJET" || seal(u.type))) s+=44;
            if (u.type=="JUMPJET" && dst.type.ends_with("CNST") && w.n("JUMPJET")>=3) s+=18;
            if (u.type=="JUMPJET" && antiair(dst.type) && w.n("JUMPJET")>=5) s+=38;
            if (plane) {
                if (turret(dst.type) || dst.type=="NANRCT") s+=25;
                if (dst.type.ends_with("POWR")) s+=15;
            }
        } else {
            s=62;
            if (miner(dst.type)) s=plane ? 126 : 90;
            if (mcv(dst.type)) s=145;
            if (dst.cat=="vehicle" && !miner(dst.type)) s=82;
            if (dst.cat=="infantry") {
                s=foot?67:53;
                if (engineer(dst.type) && distance(dst.p,home)<18) s=146;
                if (one_of(dst.type,{"TANY","GHOST","BORIS","YURIPR","YURI","CLEG","DESO"})) s=112;
                if (u.type=="ADOG" || seal(u.type)) s+=23;
                if (plane && s<105) s-=48;
            }
            if (one_of(dst.type,{"SREF","APOC","MIND","V3","BFRT","MGTK"})) s+=26;
            if (u.type=="JUMPJET" && antiair(dst.type)) s+=62;
            if (seal(u.type) && dst.cat=="infantry" && d<10) s+=104;
            if (dst.type=="ZEP" || dst.type=="DISK" || dst.type=="JUMPJET") s+=24;
            if (plane && dst.cat=="vehicle" && !miner(dst.type)) s+=26;
            if ((plane || u.type=="JUMPJET") && one_of(dst.type,{"SREF","V3","DESO","MIND"}) &&
                distance(dst.p,home)<24) s+=55;
            if (!plane && d<9 && dst.cat=="vehicle" && !miner(dst.type)) s+=31;
            if (distance(dst.p,home)<15 && (distance(u.p,home)<32 || plane)) s+=32;
            if (u.type=="ADOG" && dst.cat!="infantry") return -1e8;
        }
        if (u.type=="JUMPJET" || plane) {
            double risk=air_risk(w,u.p,dst.p);
            s-=risk*(plane?29.:w.n("JUMPJET")>=5?22.:64.);
        }
        if (u.type=="SREF" && dst.cat=="infantry" && d<11) s+=45;
        if (u.type=="JUMPJET" && engineer(dst.type) && d<12) s+=45;
        double range=u.type=="SREF"?11:plane?80:5.5;
        s-=(plane?.30:1.25)*d;
        if (!plane && d<=range+2) s+=20;
        s+=(100-dst.hp)*(plane?.30:.27);
        return s;
    }

    void warrior(World& w, Orders& o, const Object& u, Track& t) {
        bool commando=seal(u.type), plane=u.type=="BEAG";
        bool home_guard = (u.type=="E1" || u.type=="GGI" || u.type=="MTNK" || u.type=="SREF" || u.type=="MGTK") &&
            !assault && u.id!=scout;
        bool reserve=assemble_armor && one_of(u.type,{"SREF","MGTK","MTNK"});
        if (reserve) {
            bool engage=false;
            for (auto& e : w.enemies) {
                if (distance(u.p,e.p)<(u.type=="SREF"?11.:7.5) || distance(home,e.p)<13) engage=true;
            }
            if (!engage) {
                if (distance(u.p,home)>5) advance(w,o,u,t,home,false);
                return;
            }
        }
        if (escort_line.valid() && u.type=="MTNK" && u.id!=scout) {
            bool under_fire=false;
            int hostile_tanks=0, infantry=0;
            const Object* bodies=nullptr;
            for (auto& e : w.enemies) {
                double range=distance(u.p,e.p);
                if (range<10 && e.cat=="vehicle" && !miner(e.type)) ++hostile_tanks;
                if (range<8 && (e.cat!="building" || turret(e.type))) under_fire=true;
                if (range<5.6 && one_of(e.type,{"E1","E2","INIT","SHK","FLAKT"})) {
                    ++infantry;
                    if (!bodies || range<distance(u.p,bodies->p)) bodies=&e;
                }
            }
            if (u.hp<50 && w.tick-t.wounded<=4 && hostile_tanks && group_size>=3) {
                advance(w,o,u,t,assembly,false);
                return;
            }
            if (bodies && infantry>=2 && hostile_tanks<=1 && u.hp>=55) {
                double d=std::max(1.,distance(u.p,bodies->p));
                Cell through{int(std::lround(bodies->p.x+2*(bodies->p.x-u.p.x)/d)),
                             int(std::lround(bodies->p.y+2*(bodies->p.y-u.p.y)/d))};
                advance(w,o,u,t,through,false);
                return;
            }
            if (!under_fire || (hostile_tanks>0 && distance(u.p,escort_line)>9)) {
                if (distance(u.p,escort_line)>3 && w.tick-t.changed>=5)
                    advance(w,o,u,t,escort_line,false);
                return;
            }
        }
        if (urban && u.cat=="infantry" && u.type=="E1" && !assault && w.tick<400) {
            const Object* house=nullptr;
            double best=0.;
            for (auto& b : w.neutral) {
                if ((*b.raw)["capacity"].integer()==0 || b.hp<65 || distance(u.p,b.p)>14) continue;
                double v=35.-distance(u.p,b.p)-.55*distance(assembly,b.p);
                if (v>best) {best=v; house=&b;}
            }
            if (house) {
                for (auto* a : w.by_actor[u.id]) if (a->kind=="garrison" && a->target==house->id) {
                    o.action(*a,765,&t,24);
                    return;
                }
                // Only intact neutral city houses are safe to enter. Damaged
                // houses can expose capacity immediately after ejecting their garrison.
                if (w.tick<85 && house->hp==100 && (*house->raw)["owner"].string()=="Neutral" &&
                    house->type.starts_with("CAMORR") && w.grid.present(house->p.x,house->p.y) &&
                    distance(u.p,house->p)<10 && u.cap("garrison")) {
                    if (!t.same("garrison",house->id,house->p) || w.tick-t.changed>=28) {
                        std::string id="r:"+std::to_string(w.tick)+":garrison:"+std::string(u.id)+":"+std::string(house->id);
                        o.proposals.push_back({760,std::move(id),u.id,house->id,"garrison",house->id,house->p,&t});
                    }
                    return;
                }
                if (distance(u.p,house->p)>3 && w.tick-t.moved<14) {
                    advance(w,o,u,t,house->p,false);
                    return;
                }
            }
        }
        if (initial_army>0 && !base_set && u.id!=scout && distance(column,expected)>14) {
            bool engaged=false;
            for (auto& e : w.enemies) if (distance(e.p,u.p)<8 || distance(e.p,column)<10) engaged=true;
            if (!engaged) {
                double d=std::max(1.,distance(column,expected));
                Cell lead{int(std::lround(column.x+(expected.x-column.x)*6./d)),
                          int(std::lround(column.y+(expected.y-column.y)*6./d))};
                if (distance(u.p,lead)>4 && (t.changed<0 || w.tick-t.changed>7)) advance(w,o,u,t,lead,true);
                return;
            }
        }
        if ((u.type=="ADOG" || (u.type=="JUMPJET" && trained_rockets<=2)) &&
            !found_yard && !local_enemy && !w.visible(expected) && distance(u.p,expected)>5) {
            advance(w,o,u,t,expected,false);
            return;
        }
        if (u.type=="E1" || u.type=="GGI") {
            bool contact=false;
            for (auto& e : w.enemies) {
                double deploy_range=6.3;
                if (urban && initial_army>=5) deploy_range=t.entrenched?8.0:6.9;
                if (distance(u.p,e.p)<(e.cat=="building"?5.2:deploy_range)) contact=true;
            }
            if (home_guard) for (auto* a : w.by_actor[u.id]) if (a->kind=="garrison") {
                auto* n=w.target(a->target);
                if (n && distance(n->p,assembly)<11 && distance(n->p,u.p)<12) {
                    o.action(*a,760,&t,20);
                    return;
                }
            }
            bool hold=contact || (home_guard && distance(u.p,assembly)<4);
            bool can_toggle=urban && initial_army>=5 ? w.tick-t.last_toggle>10 :
                (t.command!="deploy" || w.tick-t.changed>9);
            if (hold!=t.entrenched && can_toggle) {
                for (auto* a : w.by_actor[u.id]) if (a->kind=="deploy") {
                    o.action(*a,735,&t);
                    return;
                }
            }
            if (u.hp<t.hp) t.wounded=w.tick;
            t.hp=u.hp;
            if (t.entrenched && !contact) return;
        }
        // Allow the sortie, return flight, and rearm animation to finish before retasking.
        if (plane) {
            double dock=1e6;
            for (auto& b : w.buildings) if (b.type=="GAAIRC" || b.type=="AMRADR")
                dock=std::min(dock,distance(u.p,{b.p.x+1,b.p.y+1}));
            if (dock>4.5) { t.airborne=true; return; }
            if (t.airborne) { t.landed=w.tick; t.airborne=false; }
            if (t.landed>=0 && w.tick-t.landed<36) return;
        }
        const Object* chosen=nullptr;
        const Action* best_action=nullptr;
        double score=-1e7;
        for (auto* a : w.by_actor[u.id]) {
            if (a->kind!="attack" && a->kind!="plant_c4") continue;
            const Object* dst=w.target(a->target);
            if (!dst) continue;
            if (reserve && distance(u.p,dst->p)>(u.type=="SREF"?11.5:8.5) && distance(home,dst->p)>14) continue;
            if (u.hp<t.hp) t.wounded=w.tick;
            t.hp=u.hp;
            if (t.entrenched && distance(u.p,dst->p)>6.4) continue;
            if (home_guard && distance(dst->p,home)>22 && distance(dst->p,u.p)>8) continue;
            if (u.id==scout && !assault && dst->cat=="vehicle" && distance(u.p,home)>16 &&
                distance(u.p,dst->p)<11) {
                advance(w,o,u,t,assembly,false);
                return;
            }
            double v=fight_score(w,u,*dst);
            if (u.type=="MTNK" && dst->id==fire_target && distance(u.p,dst->p)<10) v+=35;
            if (a->kind=="plant_c4") v+=26;
            if (t.target==dst->id) v+=6;
            if (v>score) { score=v; best_action=a; chosen=dst; }
        }
        if (chosen && u.type=="JUMPJET" && score<30 &&
            (air_risk(w,u.p,chosen->p)>.55)) {
            advance(w,o,u,t,assembly,false);
            return;
        }
        if (chosen) {
            o.action(*best_action,plane?719:670,&t,plane?20:35);
            return;
        }
        if (plane || t.entrenched) return;
        Cell dest=home_guard ? assembly : objective(w,u,t);
        if (home_guard && distance(u.p,assembly)<=4 && !local_enemy) return;
        const Object* near_enemy=nullptr;
        double local=std::numeric_limits<double>::lowest();
        for (auto& e : w.enemies) {
            if (e.cat=="building") continue;
            if (distance(e.p,u.p)>13 && (distance(e.p,home)>18 || distance(u.p,home)>30)) continue;
            double s=fight_score(w,u,e);
            if (s>local && s>52) { local=s; near_enemy=&e; }
        }
        if (near_enemy && !commando && (!home_guard || distance(near_enemy->p,home)<21)) dest=near_enemy->p;
        advance(w,o,u,t,dest,!commando && u.type!="ADOG");
    }

    void specials(World& w, Orders& o) {
        if (w.view["superweapons"].array().empty()) return;
        double best=-1;
        Cell hit;
        for (auto& e : w.enemies) {
            if (e.cat!="building" || !w.grid.present(e.p.x,e.p.y)) continue;
            double sum=building_value(e.type);
            for (auto& n : w.enemies) {
                if (e.id!=n.id && distance(n.p,e.p)<8)
                    sum+=(n.cat=="building"?building_value(n.type):20)*.5;
            }
            for (auto& b : w.buildings) {
                if (distance(e.p,b.p)<7) sum-=building_value(b.type);
            }
            if (sum>best) {best=sum; hit=e.p;}
        }
        if (!hit.valid()) return;
        for (auto& sw : w.view["superweapons"].array()) {
            auto type=sw["type"].string();
            if (sw["target"].string()!="cell" ||
                !one_of(type,{"LightningStormSpecial","NukeSpecial","PsychicDominatorSpecial","ParaDropSpecial","AmericanParaDropSpecial"})) continue;
            std::string id="r:"+std::to_string(w.tick)+":superweapon:"+std::string(type)+":"+
                std::to_string(hit.x)+":"+std::to_string(hit.y);
            o.proposals.push_back({999,std::move(id),{},"superweapon",{}, {},hit,nullptr});
        }
    }

public:
    std::vector<std::string> operator()(const Value& view,const ra_arena::TerrainGrid& grid) {
        World w(view,grid);
        read_map(w);
        Orders o(w);
        base(w,o);
        specials(w,o);
        std::unordered_map<int,int> assigned;
        for (auto& u : w.units) {
            auto& t=tracks[std::string(u.id)];
            if (mcv(u.type)) continue;
            if (miner(u.type)) harvesting(w,o,u,t);
            else if (engineer(u.type)) technician(w,o,u,t,assigned);
            else warrior(w,o,u,t);
        }
        return o.finish();
    }
};
} // namespace kestrel

int main() {
    kestrel::Commander commander;
    return ra_arena::run(commander, {"Kestrel","1.0.0"});
}
