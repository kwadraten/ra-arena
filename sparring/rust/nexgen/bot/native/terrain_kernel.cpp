// Exact translation of CombatTerrain.between's grid traversal.
// No engine calls, visibility decisions, orders, or reduced ray sampling.
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <limits>
#define API extern "C" __declspec(dllexport)

API int combat_terrain_trace(const int64_t* grid,int width,int height,int left,int top,
                            int ax,int ay,int bridge_a,int bx,int by,int bridge_b) {
    if(!grid || width<=0 || height<=0)return -1;
    auto cell=[&](int x,int y)->const int64_t* {
        const int64_t ix=int64_t(x)-left,iy=int64_t(y)-top;
        if(ix<0 || iy<0 || ix>=width || iy>=height)return nullptr;
        const auto* p=grid+(iy*width+ix)*5;
        return p[0] ? p : nullptr;
    };
    const auto* first=cell(ax,ay);const auto* last=cell(bx,by);
    if(!first || !last)return 0;
    const int64_t la=bridge_a && first[2] ? first[3] : first[1];
    const int64_t lb=bridge_b && last[2] ? last[3] : last[1];
    const int dx=bx-ax,dy=by-ay,sx=dx>0 ? 1 : -1,sy=dy>0 ? 1 : -1;
    double tx=dx ? .5/std::abs(dx) : std::numeric_limits<double>::infinity();
    double ty=dy ? .5/std::abs(dy) : std::numeric_limits<double>::infinity();
    const double stepx=dx ? 1./std::abs(dx) : std::numeric_limits<double>::infinity();
    const double stepy=dy ? 1./std::abs(dy) : std::numeric_limits<double>::infinity();
    auto direction=[](int x,int y) {
        if(y<0)return x<0 ? 7 : x>0 ? 1 : 0;
        if(y>0)return x<0 ? 5 : x>0 ? 3 : 4;
        return x<0 ? 6 : 2;
    };
    bool cliff=false,known=true;int x=ax,y=ay;
    while(x!=bx || y!=by) {
        const int px=x,py=y;
        if(std::abs(tx-ty)<1.e-10){x+=sx;y+=sy;tx+=stepx;ty+=stepy;}
        else if(tx<ty){x+=sx;tx+=stepx;}
        else {y+=sy;ty+=stepy;}
        const auto* c=cell(px,py);const auto* d=cell(x,y);
        if(!c || !d){known=false;continue;}
        const int dir=direction(x-px,y-py);
        if(d[1]>c[1] && d[1]>la) {
            const auto forward=c[4]&(int64_t(1)<<dir);
            const auto reverse=d[4]&(int64_t(1)<<((dir+4)%8));
            if(!(forward && reverse))cliff=true;
        }
        if(x!=px && y!=py) {
            const int xs[]{x,px},ys[]{py,y};
            for(int side=0;side<2;++side) {
                const auto* sc=cell(xs[side],ys[side]);
                if(!sc)known=false;
                else if(sc[1]>std::max(c[1],la)) {
                    const int sd=direction(xs[side]-px,ys[side]-py);
                    if(!(c[4]&(int64_t(1)<<sd)))cliff=true;
                }
            }
        }
    }
    return (cliff ? 1 : 0) | (la>lb ? 2 : 0) | (known ? 4 : 0);
}
