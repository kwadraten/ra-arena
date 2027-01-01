// The original simultaneous-salvo estimator, retaining NumPy's reduction order
// and seeded random stream. No outcome/targeting policy changes.
#include <algorithm>
#include <cmath>
#include <memory>
#include <vector>
#include <limits>
#define API extern "C" __declspec(dllexport)
API int battle_kernel_version() { return 2; }

// NumPy 1.26.4 contiguous float64 addition uses eight accumulation lanes,
// 128-element leaves and splits aligned to eight elements. Match that exact
// expression tree under /fp:strict, including the reduction's initial +0.
// Algorithm reference: numpy/core/src/umath/loops_utils.h.src at v1.26.4.
static double row_pair_sum(const double* values,int count) {
    if(count<8) {
        double total=-0.;
        for(int i=0;i<count;++i) total+=values[i];
        return total;
    }
    if(count>128) {
        const int split=(count/2)/8*8;
        return row_pair_sum(values,split)+row_pair_sum(values+split,count-split);
    }
    double lane[8];
    std::copy(values,values+8,lane);
    int i=8;
    for(;i+8<=count;i+=8)
        for(int k=0;k<8;++k) lane[k]+=values[i+k];
    double total=((lane[0]+lane[1])+(lane[2]+lane[3]))+((lane[4]+lane[5])+(lane[6]+lane[7]));
    for(;i<count;++i) total+=values[i];
    return total;
}
API int battle_row_sums(const double* values,int rows,int columns,double* sums) {
    int ready=0;
    for(int row=0;row<rows;++row) {
        sums[row]=0.+row_pair_sum(values+row*columns,columns);
        ready+=sums[row]>0.;
    }
    return ready;
}
struct Army {
    int count;
    const double *damage,*delay,*splash,*control,*base,*arrivals,*aims;
    const int *regs;
    const double *screens;
    std::vector<double> hp,next,uses,pending,weights;
    std::vector<int> active,targets;
};
struct Battle { Army sides[2]; bool opening; double aim_frames; };
API Battle* battle_create(int na,int nb,const double* ha,const double* hb,
                          const int* ra,const int* rb,const double* sa,const double* sb,
                          double aim_frames,int opening) {
    try {
        auto battle=std::make_unique<Battle>();
        battle->opening=opening!=0; battle->aim_frames=aim_frames;
        for(int s=0;s<2;++s) {
            auto& a=battle->sides[s]; a.count=s ? nb : na;
            if(a.count<=0) return nullptr;
            const auto* hp=s ? hb : ha;
            a.hp.assign(hp,hp+a.count); a.next.resize(a.count,0.); a.uses.resize(a.count,0.);
            a.pending.resize(a.count,0.); a.weights.resize(na*nb);
            a.regs=s ? rb : ra; a.screens=s ? sb : sa;
        }
        return battle.release();
    } catch(...) { return nullptr; }
}
API void battle_destroy(Battle* battle) { delete battle; }
API void battle_matrix(Battle* battle,int side,const double* damage,const double* delay,
                       const double* splash,const double* control,const double* base,
                       const double* arrivals,const double* aims) {
    auto& a=battle->sides[side];
    a.damage=damage; a.delay=delay; a.splash=splash; a.control=control; a.base=base;
    a.arrivals=arrivals; a.aims=aims;
}
API int battle_prepare(Battle* battle,int side,double time) {
    try {
        auto& a=battle->sides[side]; const auto& b=battle->sides[1-side];
        a.active.clear();
        for(int i=0;i<a.count;++i) {
            if(!(a.hp[i]>0. && a.next[i]<=time+1e-8)) continue;
            const int row=int(a.active.size()); a.active.push_back(i);
            for(int j=0;j<b.count;++j) {
                const int src=i*b.count+j,dst=row*b.count+j;
                double value=b.hp[j]>0. ? a.base[src] : 0.;
                if(battle->opening) {
                    if(a.arrivals[src]>time+1e-8) value=0.;
                    if(time<battle->aim_frames) value*=a.aims[src];
                }
                value*=b.screens[j];
                if(a.control[src]>0. && a.uses[i]>=a.control[src]) value=0.;
                a.weights[dst]=value;
            }
        }
        return int(a.active.size());
    } catch(...) { return -1; }
}
API const double* battle_weights(Battle* battle,int side) { return battle->sides[side].weights.data(); }
API int battle_reduce(Battle* battle,int side,double* sums) {
    const auto& army=battle->sides[side];
    return battle_row_sums(army.weights.data(),int(army.active.size()),battle->sides[1-side].count,sums);
}
API const double* battle_hp(Battle* battle,int side) { return battle->sides[side].hp.data(); }
API int battle_fire(Battle* battle,int side,double time,const double* sums,const double* draws) {
    try {
        auto& a=battle->sides[side]; auto& b=battle->sides[1-side];
        const double inf=std::numeric_limits<double>::infinity();
        a.targets.assign(a.active.size(),-1);
        int draw=0;
        for(size_t row=0;row<a.active.size();++row) {
            const int i=a.active[row];
            if(!(sums[row]>0.)) {
                a.next[i]=inf;
                if(battle->opening) for(int j=0;j<b.count;++j) {
                    const int src=i*b.count+j;
                    if(b.hp[j]>0. && a.base[src]>0. && a.arrivals[src]>time+1e-8)
                        a.next[i]=std::min(a.next[i],a.arrivals[src]);
                }
                continue;
            }
            const double selected=draws[draw++]*sums[row];
            double cumulative=0.; int target=0;
            for(int j=0;j<b.count;++j) {
                cumulative+=a.weights[row*b.count+j];
                if(cumulative>selected) { target=j; break; }
            }
            a.targets[row]=target;
            const int src=i*b.count+target;
            b.pending[target]+=a.damage[src];
            a.next[i]=time+a.delay[src];
            a.uses[i]+=a.control[src]>0.;
        }
        // Primary hits for all shooters precede every splash hit, matching
        // the original two ordered np.add.at operations exactly.
        std::vector<int> neighbour(b.count,0),living;
        for(int j=0;j<b.count;++j) if(b.hp[j]>0.) living.push_back(j);
        for(size_t j=0;j<living.size();++j) neighbour[living[j]]=living[(j+1)%living.size()];
        for(size_t row=0;row<a.active.size();++row) {
            const int target=a.targets[row]; if(target<0) continue;
            const int extra=neighbour[target],i=a.active[row];
            const bool mask=extra!=target && b.regs[extra]==b.regs[target];
            const double amount=a.damage[i*b.count+extra]*a.splash[i*b.count+target]*double(mask);
            b.pending[extra]+=amount;
        }
        return draw;
    } catch(...) { return -1; }
}
API double battle_finish(Battle* battle) {
    const double inf=std::numeric_limits<double>::infinity();
    double next=inf; bool live[2]={false,false};
    for(int s=0;s<2;++s) {
        auto& a=battle->sides[s];
        for(int i=0;i<a.count;++i) {
            a.hp[i]=std::max(0.,a.hp[i]-a.pending[i]); a.pending[i]=0.;
            if(a.hp[i]<=0.) a.next[i]=inf; else live[s]=true;
            next=std::min(next,a.next[i]);
        }
    }
    return live[0] && live[1] ? next : -1.;
}


#include <chrono>

// 0=continue; 1=completed; 2=no effective combat; 3=time limit; negative=error.
// used[0:2] are consumed draws; used[2] is completed volleys. Stop only at a
// complete volley boundary, with both RNG buffers guaranteed large enough.
API int battle_slice(Battle* battle,double* time,double max_frames,int max_steps,
                     const double* draws0,int count0,const double* draws1,int count1,
                     double* sums0,double* sums1,int* used) {
    if(!battle || !time || !used || !draws0 || !draws1 || !sums0 || !sums1 || max_steps<=0)return -1;
    used[0]=used[1]=used[2]=0;
    const auto started=std::chrono::steady_clock::now();
    const double* draws[]{draws0,draws1};
    const int counts[]{count0,count1};
    double* sums[]{sums0,sums1};
    while(*time<=max_frames) {
        // A side cannot draw more than its original army size in one volley.
        // Refilling before a volley avoids partially executed steps.
        if(counts[0]-used[0]<battle->sides[0].count ||
           counts[1]-used[1]<battle->sides[1].count)return 0;
        bool any_attack=false;
        for(int side=0;side<2;++side) {
            const int count=battle_prepare(battle,side,*time);
            if(count<0)return -2;
            if(!count)continue;
            const int ready=battle_reduce(battle,side,sums[side]);
            const int fired=battle_fire(battle,side,*time,sums[side],draws[side]+used[side]);
            if(fired!=ready)return -3;
            used[side]+=fired;any_attack|=ready!=0;
        }
        const double when=battle_finish(battle);++used[2];
        if(when<0.)return 1;
        if(!std::isfinite(when) || (when<=*time && !any_attack))return 2;
        *time=when;
        if(used[2]>=max_steps || std::chrono::duration<double>(
                std::chrono::steady_clock::now()-started).count()>=.004)return 0;
    }
    return 3;
}
