// Pure immutable graph search. No engine pointers, orders, or tactical policy.
// Edge weights and ordering come from the existing Python navigation graph.
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <memory>
#include <tuple>
#include <queue>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

#define API extern "C" __declspec(dllexport)
using Item = std::pair<double, int>;
struct Graph {
    std::vector<int> offsets, targets;
    std::vector<double> weights;
    int count;
    int64_t grid_left=0, grid_top=0;
    int grid_width=0, grid_height=0;
    std::vector<int> grid_nodes;
};
struct Field {
    const Graph* graph;
    int start;
    std::vector<int> first_targets;
    std::vector<double> first_weights;
    // Node IDs are already dense. Keep distance state in contiguous storage,
    // avoiding two hash-node allocations for each expanded map cell.
    // flags: discovered=1, settled=2, blocked=4. Counts retain the public
    // partial-search sizes, including discovered but not settled vertices.
    std::vector<unsigned char> flags;
    std::vector<double> best;
    int discovered_count=0, settled_count=0;
    std::priority_queue<Item, std::vector<Item>, std::greater<Item>> pending;
};

API int path_kernel_version() { return 21; }

API int path_graph_set_grid(Graph* graph,const int64_t* points,int count) {
    try {
        if(!graph || count!=graph->count || count<=0)return 0;
        int64_t left=points[0],right=left,top=points[1],bottom=top;
        for(int i=0;i<count;++i) {
            left=std::min(left,points[2*i]);right=std::max(right,points[2*i]);
            top=std::min(top,points[2*i+1]);bottom=std::max(bottom,points[2*i+1]);
        }
        if(left<-1000000000LL || right>1000000000LL ||
           top<-1000000000LL || bottom>1000000000LL)return 0;
        const int64_t width=right-left+1,height=bottom-top+1;
        if(width*height>16000000)return 0;
        std::vector<int> nodes(size_t(width*height),-1);
        for(int i=0;i<count;++i)
            nodes[size_t((points[2*i+1]-top)*width+points[2*i]-left)]=i;
        graph->grid_left=left;graph->grid_top=top;
        graph->grid_width=int(width);graph->grid_height=int(height);
        graph->grid_nodes=std::move(nodes);
        return 1;
    } catch(...) {return 0;}
}

// The caller supplies the original Python sample count and endpoints. Strict
// floating-point compilation preserves multiply, divide, add and truncation;
// no ray shortcut, changed corner rule or search budget is introduced.
API int path_direct_segment(const Graph* graph,const int8_t* blocked,int start,
                            const int* first,int first_count,double x,double y,
                            double end_x,double end_y,int steps) {
    if(!graph || graph->grid_nodes.empty() || start<0 || start>=graph->count ||
       steps<1 || steps>1000000 || first_count<-1 ||
       !std::isfinite(x) || !std::isfinite(y) || !std::isfinite(end_x) || !std::isfinite(end_y) ||
       std::abs(x)>100000000 || std::abs(y)>100000000 ||
       std::abs(end_x)>100000000 || std::abs(end_y)>100000000)return -1;
    auto cell=[](double value) {
        const int64_t integer=int64_t(value);
        return integer>=0?integer/256:(integer-255)/256;
    };
    int previous=start;
    for(int i=1;i<=steps;++i) {
        const int64_t gx=cell(x+(end_x-x)*i/steps)-graph->grid_left;
        const int64_t gy=cell(y+(end_y-y)*i/steps)-graph->grid_top;
        if(gx<0 || gy<0 || gx>=graph->grid_width || gy>=graph->grid_height)return 0;
        const int next=graph->grid_nodes[size_t(gy*graph->grid_width+gx)];
        if(next==previous)continue;
        if(next<0 || blocked[next])return 0;
        bool found=false;
        if(previous==start && first_count>=0) {
            for(int k=0;k<first_count;++k)if(first[k]==next) {found=true;break;}
        } else {
            for(int k=graph->offsets[previous];k<graph->offsets[previous+1];++k)
                if(graph->targets[k]==next) {found=true;break;}
        }
        if(!found)return 0;
        previous=next;
    }
    return 1;
}

// Exact four-neighbour refinery approach search. Layout is immutable; stamps
// and the queue are per call, so one layout can be read by multiple threads.
struct AccessGrid {
    int64_t left, top;
    int width, height;
    std::vector<unsigned char> walk;
    int index(int64_t x, int64_t y) const {
        const int64_t dx=x-left, dy=y-top;
        return dx>=0 && dx<width && dy>=0 && dy<height ? int(dy*width+dx) : -1;
    }
};
API AccessGrid* geometry_access_create(const int64_t* points,int count,
                                       const int64_t* blocked,int blocked_count) {
    try {
        if(count<=0 || blocked_count<0)return nullptr;
        int64_t l=points[0],r=l,t=points[1],b=t;
        for(int i=1;i<count;++i) {
            l=std::min(l,points[2*i]);r=std::max(r,points[2*i]);
            t=std::min(t,points[2*i+1]);b=std::max(b,points[2*i+1]);
        }
        // Bounded scratch memory; sparse/extreme external maps use Python.
        if(l<-1000000000LL || r>1000000000LL || t<-1000000000LL || b>1000000000LL)return nullptr;
        const int64_t w=r-l+1,h=b-t+1;
        if(w*h>16000000)return nullptr;
        auto grid=std::make_unique<AccessGrid>();
        grid->left=l;grid->top=t;grid->width=int(w);grid->height=int(h);
        grid->walk.assign(size_t(w*h),0);
        for(int i=0;i<count;++i)grid->walk[grid->index(points[2*i],points[2*i+1])]=1;
        for(int i=0;i<blocked_count;++i) {
            int k=grid->index(blocked[2*i],blocked[2*i+1]);
            if(k>=0)grid->walk[k]=0;
        }
        return grid.release();
    } catch(...) {return nullptr;}
}
API void geometry_access_destroy(AccessGrid* grid) {delete grid;}

// Same four-neighbour, 160-seen-cell escape-space ranking as the Python
// helicopter planner. No routes, movement commands or safety policy live here.
// Uncertain floating boundaries and possible tower coverage use its exact
// point predicate; immutable map membership is the only topology assumption.
using RoomPoint=int(*)(int64_t,int64_t);
API int geometry_air_room(const AccessGrid* grid,double px,double py,double hx,double hy,
                          const double* circles,int circle_count,const double* towers,int tower_count,
                          RoomPoint exact,int* has_exit) {
    if(!grid || !exact || !has_exit || circle_count<0 || tower_count<0 ||
       !std::isfinite(px) || !std::isfinite(py) || !std::isfinite(hx) || !std::isfinite(hy) ||
       std::abs(px)>100000000 || std::abs(py)>100000000)return -1;
    auto cell=[](double value) {
        const int64_t integer=int64_t(value);
        return integer>=0?integer/256:(integer-255)/256;
    };
    const int64_t sx=cell(px),sy=cell(py);
    const int start=grid->index(sx,sy);
    *has_exit=0;
    if(start<0 || !grid->walk[start])return 0;
    // The +/-9-cell window lies inside +/-10 cells around the truncated
    // source cell. Keep this guard explicit before every local-array access.
    std::array<unsigned char,441> seen{};
    std::array<std::pair<int64_t,int64_t>,441> queue;
    seen[220]=1;queue[0]={sx,sy};int count=1,head=0;
    const int steps[4][2]={{0,1},{1,0},{0,-1},{-1,0}};
    auto close=[](double a,double b) {return !std::isfinite(a)||!std::isfinite(b)||
        std::abs(a-b)<=1e-10*(1.+std::abs(a)+std::abs(b));};
    while(head<count && count<160) {
        const auto source=queue[head++];
        for(const auto& step:steps) {
            const int64_t x=source.first+step[0],y=source.second+step[1];
            const int map_index=grid->index(x,y);
            if(map_index<0 || !grid->walk[map_index])continue;
            const int64_t lx=x-sx+10,ly=y-sy+10;
            if(lx<0 || lx>20 || ly<0 || ly>20)continue;
            const int local=int(ly*21+lx);
            if(seen[local])continue;
            const double qx=double(x*256+128),qy=double(y*256+128);
            const double dx=(qx-px)/256.,dy=(qy-py)/256.,forward=dx*hx+dy*hy;
            bool uncertain=close(forward,-1.) || close(std::abs(dx),9.) || close(std::abs(dy),9.);
            if(!uncertain && (forward<-1. || std::abs(dx)>9. || std::abs(dy)>9.))continue;
            bool blocked=false;
            if(!uncertain)for(int i=0;i<circle_count;++i) {
                const double d=std::hypot(qx-circles[3*i],qy-circles[3*i+1])/256.;
                const double r=circles[3*i+2];
                if(close(d,r)) {uncertain=true;break;}
                if(d<r) {blocked=true;break;}
            }
            if(blocked)continue;
            if(!uncertain)for(int i=0;i<tower_count;++i) {
                const double d=std::hypot(qx-towers[3*i],qy-towers[3*i+1])/256.;
                const double r=towers[3*i+2];
                if(close(d,r) || d<r) {uncertain=true;break;}
            }
            const double reach=std::hypot(dx,dy);
            uncertain=uncertain || close(reach,8.);
            const int verdict=uncertain?exact(x,y):(reach>=8.?3:1);
            if(!(verdict&1))continue;
            seen[local]=1;queue[count++]={x,y};
            if(verdict&2)*has_exit=1;
        }
    }
    return count;
}
// -2 = fallback, -1 = unknown (original budget exhausted), 0/1 = false/true.
API int geometry_access_search(const AccessGrid* grid,const int64_t* starts,int start_count,
                               const int64_t* goals,int goal_count,const int64_t* extra,int extra_count,
                               int64_t left,int64_t top,int64_t right,int64_t bottom,int budget) {
    try {
        if(!grid || start_count<0 || goal_count<0 || extra_count<0)return -2;
        std::vector<unsigned char> marks(grid->walk.size(),0);
        for(int i=0;i<goal_count;++i) {
            int k=grid->index(goals[2*i],goals[2*i+1]);
            if(k>=0)marks[k]|=1;
        }
        for(int i=0;i<extra_count;++i) {
            int k=grid->index(extra[2*i],extra[2*i+1]);
            if(k>=0)marks[k]|=2;
        }
        std::vector<int> queue;
        auto visit=[&](int64_t x,int64_t y) {
            int k=grid->index(x,y);
            if(k<0 || !grid->walk[k] || (marks[k]&6) ||
               (left<=x && x<=right && top<=y && y<=bottom))return;
            marks[k]|=4;queue.push_back(k);
        };
        // The caller supplies the original lexicographically sorted perimeter.
        for(int i=0;i<start_count;++i)visit(starts[2*i],starts[2*i+1]);
        size_t head=0;
        while(head<queue.size() && int64_t(queue.size())<=budget) {
            int k=queue[head++];
            if(marks[k]&1)return 1;
            int64_t x=grid->left+k%grid->width,y=grid->top+k/grid->width;
            visit(x-1,y);visit(x+1,y);visit(x,y-1);visit(x,y+1);
        }
        return head<queue.size()?-1:0;
    } catch(...) {return -2;}
}
namespace ore_wire {
bool varint(const unsigned char*& p,const unsigned char* end,uint64_t& value) {
    value=0;
    for(unsigned shift=0;shift<70 && p<end;shift+=7) {
        const unsigned char byte=*p++;
        if(shift==63 && byte>1)return false;
        value|=uint64_t(byte&127)<<shift;
        if(!(byte&128))return true;
    }
    return false;
}
bool skip(const unsigned char*& p,const unsigned char* end,unsigned wire) {
    uint64_t size=0;
    if(wire==0)return varint(p,end,size);
    if(wire==1)size=8;
    else if(wire==5)size=4;
    else if(wire==2) {if(!varint(p,end,size))return false;}
    else return false;
    if(size>uint64_t(end-p))return false;
    p+=size;return true;
}
int64_t signed32(uint64_t value) {
    value &= 0xffffffffULL;
    return value<=0x7fffffffULL?int64_t(value):int64_t(value)-0x100000000LL;
}
}
// Read the exact already-published MapData protobuf, retaining repeated-cell
// order, explicit indices and signed int32 values. No live engine or policy.
// Unknown/unsupported wire data returns failure for the original Python path.
API int geometry_ore_cells(const unsigned char* data,int length,int64_t width,
                          int64_t* output,int capacity) {
    if(length<0 || width<=0 || capacity<0)return -1;
    const auto* p=data;const auto* end=data+length;int count=0;
    while(p<end) {
        uint64_t tag=0,size=0;
        if(!ore_wire::varint(p,end,tag) || !tag)return -1;
        if(tag!=26) {if(!ore_wire::skip(p,end,unsigned(tag&7)))return -1;continue;}
        if(!ore_wire::varint(p,end,size) || size>uint64_t(end-p))return -1;
        const auto* cell_end=p+size;
        int64_t index=0,value=0;
        while(p<cell_end) {
            if(!ore_wire::varint(p,cell_end,tag) || !tag)return -1;
            if(tag==48 || tag==104) {
                uint64_t number=0;
                if(!ore_wire::varint(p,cell_end,number))return -1;
                if(tag==48)value=ore_wire::signed32(number);
                else index=ore_wire::signed32(number);
            } else if(!ore_wire::skip(p,cell_end,unsigned(tag&7)))return -1;
        }
        if(value<=0)continue;
        if(count>=capacity)return -1;
        int64_t y=index/width;
        if(index%width<0)--y;  // Python floor division, including signed indices.
        output[3*count]=(index-y*width)*256;
        output[3*count+1]=y*256;output[3*count+2]=value;++count;
    }
    return count;
}
API void geometry_nearest_squared(const int64_t* points,int count,const int64_t* ore,int ore_count,int64_t* output) {
    for(int i=0;i<count;++i) {
        int64_t best=std::numeric_limits<int64_t>::max();
        for(int j=0;j<ore_count;++j) {
            const int64_t dx=points[2*i]-ore[2*j],dy=points[2*i+1]-ore[2*j+1];
            best=std::min(best,dx*dx+dy*dy);
        }
        output[i]=best;
    }
}
API int64_t geometry_rectangle_distance(const int64_t* ore,int count,int64_t left,int64_t top,int64_t right,int64_t bottom) {
    int64_t best=std::numeric_limits<int64_t>::max();
    for(int i=0;i<count;++i)
        best=std::min(best,std::max({int64_t(0),ore[2*i]-right,left-ore[2*i],ore[2*i+1]-bottom,top-ore[2*i+1]}));
    return best;
}
API Graph* path_graph_create(int count, const int* offsets, const int* targets,
                            const double* weights, int edge_count) {
    try {
        if (count < 1 || edge_count < 0 || offsets[0] != 0 || offsets[count] != edge_count) return nullptr;
        for (int i = 0; i < count; ++i)
            if (offsets[i] > offsets[i+1]) return nullptr;
        for (int i = 0; i < edge_count; ++i)
            if (targets[i] < 0 || targets[i] >= count || !std::isfinite(weights[i]) || weights[i] < 0) return nullptr;
        auto graph = std::make_unique<Graph>();
        graph->count = count;
        graph->offsets.assign(offsets, offsets + count + 1);
        graph->targets.assign(targets, targets + edge_count);
        graph->weights.assign(weights, weights + edge_count);
        return graph.release();
    } catch (...) { return nullptr; }
}
API void path_graph_destroy(Graph* graph) { delete graph; }
// Exact point-to-point geometry search, including the original settlement
// cap and checking the destination before consuming that node's budget.
// The immutable graph is shared; every search owns its heap and distances.
API int path_graph_distance_capped(const Graph* graph,int source,int target,
                                   int cap,double* result) {
    try {
        if(!graph || !result || source<0 || source>=graph->count ||
           target<0 || target>=graph->count)return -1;
        std::vector<double> distances(graph->count,std::numeric_limits<double>::infinity());
        std::priority_queue<Item,std::vector<Item>,std::greater<Item>> pending;
        distances[source]=0.;pending.push({0.,source});
        int settled=0;
        while(!pending.empty()) {
            const auto item=pending.top();pending.pop();
            if(item.first>distances[item.second])continue;
            if(item.second==target) {*result=item.first;return 1;}
            if(++settled>cap)break;
            for(int edge=graph->offsets[item.second];edge<graph->offsets[item.second+1];++edge) {
                const int next=graph->targets[edge];
                const double cost=item.first+graph->weights[edge];
                if(cost<distances[next]) {
                    distances[next]=cost;pending.push({cost,next});
                }
            }
        }
        return 0;
    } catch(...) {return -1;}
}
// Complete static distance field. Node IDs have Python tuple ordering; edge
// order and strict floating-point additions retain its Dijkstra relaxation.
// Return first-discovery order as well as distances, preserving dict iteration.
static int graph_distances(const Graph* graph,const int* sources,const double* initial,
                          int source_count,const int* blocked,int blocked_count,
                          double* distances,int* order,int capacity,
                          double limit=std::numeric_limits<double>::infinity(),int* settled=nullptr) {
    try {
        if(!graph || source_count<0 || blocked_count<0 || capacity<graph->count)return -1;
        std::vector<uint8_t> excluded;
        if(blocked_count) {
            excluded.assign(graph->count,0);
            for(int i=0;i<blocked_count;++i) {
                if(blocked[i]<0 || blocked[i]>=graph->count)return -1;
                excluded[blocked[i]]=1;
            }
        }
        const double infinity=std::numeric_limits<double>::infinity();
        std::fill(distances,distances+graph->count,infinity);
        std::vector<uint8_t> settled_seen(settled ? graph->count : 0,0);
        std::priority_queue<Item,std::vector<Item>,std::greater<Item>> pending;
        int count=0,settled_count=0;
        for(int i=0;i<source_count;++i) {
            const int node=sources[i];
            if(node<0 || node>=graph->count || !std::isfinite(initial[i]) || initial[i]<0)return -1;
            if(!std::isfinite(distances[node]))order[count++]=node;
            distances[node]=initial[i];
            pending.push({initial[i],node});
        }
        while(!pending.empty()) {
            const auto item=pending.top();pending.pop();
            if(item.first!=distances[item.second])continue;
            if(settled) {
                if(settled_seen[item.second])continue;
                settled_seen[item.second]=1;
                settled[settled_count++]=item.second;
            }
            for(int edge=graph->offsets[item.second];edge<graph->offsets[item.second+1];++edge) {
                const int target=graph->targets[edge];
                if(!excluded.empty() && excluded[target])continue;
                const double cost=item.first+graph->weights[edge];
                if(cost<=limit && cost<distances[target]) {
                    if(!std::isfinite(distances[target]))order[count++]=target;
                    distances[target]=cost;
                    pending.push({cost,target});
                }
            }
        }
        return count;
    } catch(...) {return -1;}
}
API int path_graph_distances(const Graph* graph,const int* sources,const double* initial,
                             int source_count,double* distances,int* order,int capacity) {
    return graph_distances(graph,sources,initial,source_count,nullptr,0,distances,order,capacity);
}
API int path_graph_distances_masked(const Graph* graph,const int* sources,const double* initial,
                                    int source_count,const int* blocked,int blocked_count,
                                    double* distances,int* order,int capacity) {
    return graph_distances(graph,sources,initial,source_count,blocked,blocked_count,
                          distances,order,capacity);
}
// Full bounded multi-source search. Both dictionary insertion and heap
// settlement order are returned; callers keep their original target ordering.
// The graph is immutable and all blocked/heap/distance state is call-local.
API int path_graph_distances_bounded_masked(const Graph* graph,const int* sources,const double* initial,
                                           int source_count,const int* blocked,int blocked_count,double limit,
                                           double* distances,int* order,int* settled,int capacity) {
    if(!settled || std::isnan(limit))return -1;
    return graph_distances(graph,sources,initial,source_count,blocked,blocked_count,
                          distances,order,capacity,limit,settled);
}
API Field* path_field_create(const Graph* graph, int start, const int* blocked, int blocked_count,
                            const int* targets, const double* weights, int first_count) {
    try {
        if (!graph || start < 0 || start >= graph->count || blocked_count<0 || first_count<0) return nullptr;
        for(int i=0;i<first_count;++i)
            if(targets[i]<0 || targets[i]>=graph->count || !std::isfinite(weights[i]) || weights[i]<0)return nullptr;
        auto field = std::make_unique<Field>();
        field->graph = graph;
        field->start = start;
        field->flags.assign(graph->count,0);
        field->best.resize(graph->count);
        for(int i=0;i<blocked_count;++i)
            if(blocked[i]>=0 && blocked[i]<graph->count)field->flags[blocked[i]]|=4;
        field->first_targets.assign(targets, targets + first_count);
        field->first_weights.assign(weights, weights + first_count);
        field->best[start] = 0.0;
        field->flags[start]|=1;
        field->discovered_count=1;
        field->pending.push({0.0, start});
        return field.release();
    } catch (...) { return nullptr; }
}
API void path_field_destroy(Field* field) { delete field; }
API int path_field_size(const Field* field, int part) {
    return part == 0 ? field->discovered_count : part == 1 ? int(field->pending.size()) : field->settled_count;
}
API double path_settled(const Field* field, int node) {
    return node>=0 && node<field->graph->count && (field->flags[node]&2)
        ? field->best[node] : std::numeric_limits<double>::infinity();
}
// Read only the already-settled frontier. Node IDs follow sorted Python
// coordinates, so (distance,node) preserves the original (distance,point) tie.
API int path_nearest_settled(const Field* field, const int* goals, int count) {
    if (!field || count < 0 || (count && !goals)) return -1;
    int selected = -1;
    double nearest = std::numeric_limits<double>::infinity();
    for (int i=0; i<count; ++i) {
        const int node = goals[i];
        const double cost = path_settled(field,node);
        if (std::isfinite(cost) && (cost < nearest ||
                (cost == nearest && (selected < 0 || node < selected)))) {
            nearest = cost;
            selected = node;
        }
    }
    return selected;
}
// A completed lookup must not release/reacquire Python's GIL thousands of
// times. This read-only fast path is bounded by the supplied goal count;
// actual graph expansion continues through the GIL-releasing entry point.
API double path_known_distance(const Field* field, const int* goals, int count, double limit) {
    const double inf = std::numeric_limits<double>::infinity();
    double found = inf;
    for (int i=0; i<count; ++i) found=std::min(found,path_settled(field,goals[i]));
    if (found<inf) return found<=limit ? found : inf;
    if (field->pending.empty() || field->pending.top().first>limit) return inf;
    return std::numeric_limits<double>::quiet_NaN();
}
static double distance_slice(Field* field, const int* goals, int count, double limit, int budget) {
    try {
        const double inf = std::numeric_limits<double>::infinity();
        double found = inf;
        std::unordered_set<int> requested(goals, goals + count);
        for (int goal : requested) found = std::min(found, path_settled(field, goal));
        if (found < inf) return found <= limit ? found : inf;
        while (!field->pending.empty()) {
            if (budget-- == 0) return -1.; // unfinished, with the exact heap retained
            auto item = field->pending.top();
            field->pending.pop();
            const double cost = item.first;
            const int node = item.second;
            if (cost > limit) { field->pending.push(item); return inf; }
            if (cost != field->best[node] || (field->flags[node]&2)) continue;
            field->flags[node]|=2;
            ++field->settled_count;
            auto offer = [&](int target, double weight) {
                const double total = cost + weight;
                if (!(field->flags[target]&1) || total < field->best[target]) {
                    if(!(field->flags[target]&1)) {
                        field->flags[target]|=1;
                        ++field->discovered_count;
                    }
                    field->best[target] = total;
                    field->pending.push({total, target});
                }
            };
            if (node == field->start) {
                for (size_t i = 0; i < field->first_targets.size(); ++i)
                    offer(field->first_targets[i], field->first_weights[i]);
            } else {
                auto& graph = *field->graph;
                for (int i = graph.offsets[node]; i < graph.offsets[node+1]; ++i)
                    if (!(field->flags[graph.targets[i]]&4)) offer(graph.targets[i], graph.weights[i]);
            }
            if (requested.count(node)) return cost;
        }
        return inf;
    } catch (...) { return std::numeric_limits<double>::quiet_NaN(); }
}
API double path_distance(Field* field, const int* goals, int count, double limit) {
    return distance_slice(field,goals,count,limit,std::numeric_limits<int>::max());
}
API double path_distance_slice(Field* field, const int* goals, int count, double limit) {
    return distance_slice(field,goals,count,limit,256);
}

// All floating-point costs/heuristics are supplied by the original Python
// functions. Only heap traversal moves here; tie order remains (score,cost,xy).
using Heuristic=double(*)(int);
using NodePredicate=int(*)(int);
static int circle_search(const Field* field, double* penalties, Heuristic penalty, Heuristic exact_heuristic,
                    double* remaining_values,
                    int* eligible, int* arrived, NodePredicate eligibility, NodePredicate arrival,
                    const int* reserved, int reserved_count,
                    const int* failed, int failed_count, double limit, int partial,
                    int start_eligible, int start_arrived, int urgent, int* output, int capacity) {
    try {
        using Entry = std::tuple<double,double,int>;
        std::priority_queue<Entry,std::vector<Entry>,std::greater<Entry>> pending;
        // Node IDs already index the immutable graph. Request-owned arrays
        // avoid allocating hash nodes for every visited point and also keep
        // nested callback searches independent of this search's state.
        const int count=field->graph->count;
        std::vector<unsigned char> flags(count,0);
        std::vector<double> best(count),travel(count);
        std::vector<int> parent(count,-1);
        for(int i=0;i<reserved_count;++i)
            if(reserved[i]>=0 && reserved[i]<count)flags[reserved[i]]|=4;
        for(int i=0;i<failed_count;++i)
            if(failed[i]>=0 && failed[i]<count)flags[failed[i]]|=8;
        int settled_count=0;
        auto heuristic=[&](int node) {
            if(!remaining_values)return exact_heuristic(node);
            double& value=remaining_values[node];
            if(std::isnan(value))value=exact_heuristic(node);
            return value;
        };
        const int start=field->start;
        int closest=start;
        bool reached=false;
        auto penalty_at=[&](int node) {
            double& value=penalties[node];
            if (std::isnan(value)) value=penalty(node);
            return value;
        };
        auto predicate_at=[](int* values,NodePredicate predicate,int node) {
            if (values[node]<0) values[node]=predicate(node);
            return values[node]!=0;
        };
        pending.push({heuristic(start),0.,start}); best[start]=0.; travel[start]=0.;flags[start]|=1;
        while (!pending.empty() && settled_count<3500) {
            const auto [score,cost,node]=pending.top(); pending.pop();
            if ((flags[node]&2) || cost!=best[node]) continue;
            flags[node]|=2;++settled_count;
            if (node==start ? start_eligible : predicate_at(eligible,eligibility,node)) {
                const double closest_remaining=heuristic(closest);
                if (heuristic(node)<closest_remaining) closest=node;
            }
            const bool at_goal=node==start ? start_arrived : predicate_at(arrived,arrival,node);
            if (at_goal && node!=start && !(flags[node]&12)) {
                closest=node; reached=true; break;
            }
            if (at_goal && node==start && !urgent) return 0;
            auto offer=[&](int target,double step) {
                if (step>2.) return;
                const double length=travel[node]+step;
                if (length>limit) return;
                const double first_penalty=penalty_at(node),second_penalty=penalty_at(target);
                const double added=step*(1.+(first_penalty+second_penalty)*.5)
                    +((flags[target]&4) ? .5 : 0.)+((flags[target]&8) ? 20. : 0.);
                const double total=cost+added;
                if ((flags[target]&1) && total>=best[target]) return;
                flags[target]|=1;best[target]=total; travel[target]=length; parent[target]=node;
                pending.push({total+heuristic(target),total,target});
            };
            if (node==start) {
                for (size_t i=0;i<field->first_targets.size();++i) offer(field->first_targets[i],field->first_weights[i]);
            } else {
                const auto& graph=*field->graph;
                for (int i=graph.offsets[node];i<graph.offsets[node+1];++i)
                    if (!(field->flags[graph.targets[i]]&4)) offer(graph.targets[i],graph.weights[i]);
            }
        }
        if (!reached) {
            if (!partial || closest==start) return -1;
            // Keep the established MSVC callback order for the legacy export;
            // do not let lambda inlining reorder these two external reads.
            const double closest_remaining=heuristic(closest);
            if (heuristic(start)-closest_remaining<.5) return -1;
        }
        std::vector<int> path;
        for (int node=closest;node!=start;node=parent[node]) {
            if (path.size()>=size_t(capacity)) return -2;
            path.push_back(node);
        }
        std::reverse(path.begin(),path.end());
        std::copy(path.begin(),path.end(),output);
        return int(path.size());
    } catch (...) { return -2; }
}

// ABI 21 remains compatible: the old entry point retains every callback.
// The optional extension reuses the caller's original Python doubles without
// crossing the interpreter boundary for values already in this snapshot.
API int path_circle_lazy(const Field* field,double* penalties,Heuristic penalty,Heuristic heuristic,
                    int* eligible,int* arrived,NodePredicate eligibility,NodePredicate arrival,
                    const int* reserved,int reserved_count,const int* failed,int failed_count,
                    double limit,int partial,int start_eligible,int start_arrived,int urgent,int* output,int capacity) {
    return circle_search(field,penalties,penalty,heuristic,nullptr,eligible,arrived,eligibility,arrival,
        reserved,reserved_count,failed,failed_count,limit,partial,start_eligible,start_arrived,urgent,output,capacity);
}
API int path_circle_cached(const Field* field,double* penalties,Heuristic penalty,Heuristic heuristic,
                    double* remaining_values,int* eligible,int* arrived,NodePredicate eligibility,NodePredicate arrival,
                    const int* reserved,int reserved_count,const int* failed,int failed_count,
                    double limit,int partial,int start_eligible,int start_arrived,int start_urgent,int* output,int capacity) {
    return circle_search(field,penalties,penalty,heuristic,remaining_values,eligible,arrived,eligibility,arrival,
        reserved,reserved_count,failed,failed_count,limit,partial,start_eligible,start_arrived,start_urgent,output,capacity);
}

// Exact unweighted detour ordering/budgets. Python supplies original hypot
// heuristics and safety predicates, compiled once per immutable battlefield.
// One available scratch allocation per thread. A lease removes it from
// the slot, so recursive Python callbacks acquire independent storage. The
// destructor clears every touched flag even when a search exits exceptionally.
struct DetourScratch {
    std::vector<unsigned char> flags;
    std::vector<double> best;
    std::vector<int> parent, touched;
    void mark(int node,unsigned char bits) {
        if(!flags[node])touched.push_back(node);
        flags[node]|=bits;
    }
};
static thread_local std::unique_ptr<DetourScratch> available_detour_scratch;
struct DetourScratchLease {
    std::unique_ptr<DetourScratch> value;
    explicit DetourScratchLease(int count):value(std::move(available_detour_scratch)) {
        if(!value)value=std::make_unique<DetourScratch>();
        if(value->flags.size()<size_t(count)) {
            value->flags.resize(count,0);
            value->best.resize(count);
            value->parent.resize(count,-1);
        }
    }
    ~DetourScratchLease() {
        for(int node:value->touched)value->flags[node]=0;
        value->touched.clear();
        // Keep only one idle allocation, including after nested callbacks.
        if(!available_detour_scratch || available_detour_scratch->flags.size()<value->flags.size())
            available_detour_scratch=std::move(value);
    }
};

template<class Safety>
int detour_search(const Field* field,Heuristic exact_remaining,double* remaining_values,const int* goals,int goal_count,
                    const int* edge_safe,const int* first_safe,double limit,int max_nodes,
                    int* output,int capacity,Safety allowed) {
    try {
        // These values are calculated by the original Python formula. Reuse
        // its exact doubles directly; do not cross the FFI boundary again for
        // an already evaluated node. The owning request retains this buffer.
        auto remaining=[&](int node) {
            if(!remaining_values)return exact_remaining(node);
            double& value=remaining_values[node];
            if(std::isnan(value))value=exact_remaining(node);
            return value;
        };
        using Entry=std::tuple<double,double,int>;
        std::priority_queue<Entry,std::vector<Entry>,std::greater<Entry>> pending;
        // Request-owned dense scratch keeps nested callbacks and threads independent.
        // flags: discovered=1, explicit goal=2. Do not add a settled flag:
        // improved costs must retain the original revisit/budget behavior.
        const int count=field->graph->count;
        DetourScratchLease lease(count);
        auto& scratch=*lease.value;
        auto& flags=scratch.flags;auto& best=scratch.best;auto& parent=scratch.parent;
        for(int i=0;i<goal_count;++i)
            if(goals[i]>=0 && goals[i]<count)scratch.mark(goals[i],2);
        const int start=field->start;
        pending.push({remaining(start),0.,start});best[start]=0.;scratch.mark(start,1);
        int visited=0;
        while(!pending.empty() && visited<max_nodes) {
            const auto [score,cost,node]=pending.top();pending.pop();
            if(cost!=best[node])continue;
            ++visited;
            if(goal_count>=0 ? (flags[node]&2)!=0 : remaining(node)<=.5) {
                std::vector<int> path;
                for(int p=node;p!=start;p=parent[p]) {
                    if(path.size()>=size_t(capacity))return -2;
                    path.push_back(p);
                }
                std::reverse(path.begin(),path.end());std::copy(path.begin(),path.end(),output);
                return int(path.size());
            }
            auto offer=[&](int target,double added,bool safe,int edge) {
                const double total=cost+added;
                if(total>limit || (flags[target]&1) && total>=best[target] || !safe || !allowed(node,target,edge))return;
                scratch.mark(target,1);best[target]=total;parent[target]=node;
                pending.push({total+remaining(target),total,target});
            };
            if(node==start) {
                for(size_t i=0;i<field->first_targets.size();++i)
                    offer(field->first_targets[i],field->first_weights[i],!first_safe || first_safe[i],-1);
            } else {
                const auto& graph=*field->graph;
                for(int i=graph.offsets[node];i<graph.offsets[node+1];++i)
                    if(!(field->flags[graph.targets[i]]&4))
                        offer(graph.targets[i],graph.weights[i],!edge_safe || edge_safe[i],i);
            }
        }
        return -1;
    } catch(...) {return -2;}
}

API int path_detour_lazy(const Field* field,Heuristic remaining,double* remaining_values,const int* goals,int goal_count,
                    const int* edge_safe,const int* first_safe,double limit,int max_nodes,
                    int* output,int capacity) {
    return detour_search(field,remaining,remaining_values,goals,goal_count,edge_safe,first_safe,limit,max_nodes,
        output,capacity,[](int,int,int){return true;});
}

using EdgeFallback=int(*)(int,int);
struct TowerSafety {
    const Field* field;
    const double* xy;
    const double* circles;
    int count;
    double source_x,source_y;
    int8_t* cached;
    EdgeFallback exact;
    bool operator()(int node,int target,int edge) const {
        if(cached && edge>=0 && cached[edge]>=0)return cached[edge]!=0;
        bool outside=count>=0;
        const double ax=node==field->start?source_x:xy[2*node];
        const double ay=node==field->start?source_y:xy[2*node+1];
        const double bx=xy[2*target],by=xy[2*target+1];
        const double dx=bx-ax,dy=by-ay,denominator=dx*dx+dy*dy;
        for(int i=0;outside && i<count;++i) {
            const double x=circles[3*i],y=circles[3*i+1],r=circles[3*i+2];
            const double t=denominator?std::max(0.,std::min(1.,((x-ax)*dx+(y-ay)*dy)/denominator)):0.;
            const double nearest=std::hypot(ax+t*dx-x,ay+t*dy-y)/256.;
            // Only certify the original broad-phase rejection well away from
            // its boundary. Every possible tower intersection still invokes
            // Python's unchanged terrain, weapon and exposure predicates.
            outside=std::isfinite(nearest) && std::isfinite(r) &&
                nearest-r>1e-10*(1.+std::abs(nearest)+std::abs(r));
        }
        const bool result=outside || exact(node,target)!=0;
        if(cached && edge>=0)cached[edge]=result;
        return result;
    }
};
API int path_detour_threats(const Field* field,Heuristic remaining,double* remaining_values,const int* goals,int goal_count,
                    const double* xy,const double* circles,int circle_count,
                    const double* towers,int tower_count,double source_x,double source_y,
                    int8_t* cached,EdgeFallback safety,EdgeFallback exact,double limit,int max_nodes,int* output,int capacity) {
    const TowerSafety safe{field,xy,towers,tower_count,source_x,source_y,cached,safety};
    auto close=[](double a,double b) {return !std::isfinite(a)||!std::isfinite(b)||
        std::abs(a-b)<=1e-10*(1.+std::abs(a)+std::abs(b));};
    auto allowed=[&](int node,int target,int edge) {
        const double px=xy[2*node],py=xy[2*node+1],qx=xy[2*target],qy=xy[2*target+1];
        for(int i=0;i<circle_count;++i) {
            const double x=circles[3*i],y=circles[3*i+1],r=circles[3*i+2];
            const double end=std::hypot(qx-x,qy-y)/256.;
            if(close(end,r))return exact(node,target)!=0;
            if(end>=r)continue;
            const double prior=std::hypot(px-x,py-y)/256.;
            if(close(end,prior+.01))return exact(node,target)!=0;
            if(end<prior+.01)return false;
        }
        return safe(node,target,edge);
    };
    return detour_search(field,remaining,remaining_values,goals,goal_count,nullptr,nullptr,limit,max_nodes,output,capacity,allowed);
}
API int path_detour_checked(const Field* field,Heuristic remaining,double* remaining_values,const int* goals,int goal_count,
                    EdgeFallback allowed,double limit,int max_nodes,int* output,int capacity) {
    return detour_search(field,remaining,remaining_values,goals,goal_count,nullptr,nullptr,limit,max_nodes,
        output,capacity,[&](int node,int target,int){return allowed(node,target)!=0;});
}
API int path_detour_masked(const Field* field,Heuristic remaining,double* remaining_values,const int* goals,int goal_count,
                    const double* xy,const double* towers,int tower_count,double source_x,double source_y,
                    int8_t* cached,EdgeFallback exact,double limit,int max_nodes,int* output,int capacity) {
    const TowerSafety allowed{field,xy,towers,tower_count,source_x,source_y,cached,exact};
    return detour_search(field,remaining,remaining_values,goals,goal_count,nullptr,nullptr,limit,max_nodes,output,capacity,allowed);
}
// Special-task threat circles keep both original tests: destination must not
// close inside a threat, and the whole segment must satisfy the escape rule.
// Numerical boundary cases call the original Python predicates, retaining its
// correctly rounded hypot and comparison behavior rather than guessing a side.
API int path_detour_circles(const Field* field,Heuristic remaining,double* remaining_values,const int* goals,int goal_count,
                    const double* xy,const double* circles,int circle_count,double source_x,double source_y,
                    EdgeFallback fallback,double limit,int max_nodes,int* output,int capacity) {
    auto close=[](double a,double b) {return !std::isfinite(a)||!std::isfinite(b)||
        std::abs(a-b)<=1e-10*(1.+std::abs(a)+std::abs(b));};
    auto allowed=[&](int node,int target,int) {
        const double px=xy[2*node],py=xy[2*node+1],bx=xy[2*target],by=xy[2*target+1];
        const double ax=node==field->start?source_x:px,ay=node==field->start?source_y:py;
        const double dx=bx-ax,dy=by-ay,denominator=dx*dx+dy*dy;
        for(int i=0;i<circle_count;++i) {
            const double x=circles[3*i],y=circles[3*i+1],r=circles[3*i+2];
            const double end=std::hypot(bx-x,by-y)/256.,prior=std::hypot(px-x,py-y)/256.;
            if(close(end,r)||close(end,prior+.01))return fallback(node,target)!=0;
            if(end<r && end<prior+.01)return false;
            const double start=std::hypot(ax-x,ay-y)/256.;
            const double t=denominator?std::max(0.,std::min(1.,((x-ax)*dx+(y-ay)*dy)/denominator)):0.;
            const double nearest=std::hypot(ax+t*dx-x,ay+t*dy-y)/256.;
            if(close(nearest,r))return fallback(node,target)!=0;
            if(nearest<r) {
                const double projection=(ax-x)*dx+(ay-y)*dy;
                if(close(start,r)||close(projection,0.)||close(end,start))return fallback(node,target)!=0;
                if(start>=r || projection<0 || end<=start)return false;
            }
        }
        return true;
    };
    return detour_search(field,remaining,remaining_values,goals,goal_count,nullptr,nullptr,limit,max_nodes,output,capacity,allowed);
}

// The routed tank retreat uses three independent predicates: endpoint pursuer
// clearance, tower terrain/exposure, and non-deepening radiation segments.
// Keep the same search, exact first subcell edge and original fallback for
// numerical boundaries or any segment potentially intersecting tower fire.
API int path_detour_withdrawal(const Field* field,Heuristic remaining,double* remaining_values,const int* goals,int goal_count,
                    const double* xy,const double* clearances,int clearance_count,
                    const double* radiation,int radiation_count,const double* towers,int tower_count,
                    double source_x,double source_y,EdgeFallback exact,
                    double limit,int max_nodes,int* output,int capacity) {
    const TowerSafety tower_safe{field,xy,towers,tower_count,source_x,source_y,nullptr,exact};
    auto close=[](double a,double b) {return !std::isfinite(a)||!std::isfinite(b)||
        std::abs(a-b)<=1e-10*(1.+std::abs(a)+std::abs(b));};
    auto allowed=[&](int node,int target,int edge) {
        const double ax=node==field->start?source_x:xy[2*node];
        const double ay=node==field->start?source_y:xy[2*node+1];
        const double bx=xy[2*target],by=xy[2*target+1];
        for(int i=0;i<clearance_count;++i) {
            const double x=clearances[3*i],y=clearances[3*i+1],r=clearances[3*i+2];
            const double end=std::hypot(bx-x,by-y)/256.;
            if(close(end,r))return exact(node,target)!=0;
            if(end<r)return false;
        }
        const double dx=bx-ax,dy=by-ay,denominator=dx*dx+dy*dy;
        for(int i=0;i<radiation_count;++i) {
            const double x=radiation[3*i],y=radiation[3*i+1],r=radiation[3*i+2];
            const double start=std::hypot(ax-x,ay-y)/256.;
            if(close(start,r))return exact(node,target)!=0;
            const double t=denominator?std::max(0.,std::min(1.,((x-ax)*dx+(y-ay)*dy)/denominator)):0.;
            const double nearest=std::hypot(ax+t*dx-x,ay+t*dy-y)/256.;
            const double threshold=start>=r?r-.001:start-.01;
            if(close(nearest,threshold))return exact(node,target)!=0;
            if(nearest<threshold)return false;
        }
        return tower_safe(node,target,edge);
    };
    return detour_search(field,remaining,remaining_values,goals,goal_count,nullptr,nullptr,limit,max_nodes,output,capacity,allowed);
}

API int path_detour_withdrawal_cached(const Field* field,Heuristic remaining,double* remaining_values,const int* goals,int goal_count,
                    const double* xy,const double* clearances,int clearance_count,
                    const double* radiation,int radiation_count,const double* towers,int tower_count,
                    double source_x,double source_y,int8_t* cached,EdgeFallback exact,
                    double limit,int max_nodes,int* output,int capacity) {
    auto close=[](double a,double b) {return !std::isfinite(a)||!std::isfinite(b)||
        std::abs(a-b)<=1e-10*(1.+std::abs(a)+std::abs(b));};
    // 0 rejects, 1 certifies geometry, 2 must call the original predicate.
    // Only geometry is memoized; mutable Python decisions stay fresh.
    auto classify=[&](int node,int target) {
        const double ax=node==field->start?source_x:xy[2*node];
        const double ay=node==field->start?source_y:xy[2*node+1];
        const double bx=xy[2*target],by=xy[2*target+1];
        for(int i=0;i<clearance_count;++i) {
            const double x=clearances[3*i],y=clearances[3*i+1],r=clearances[3*i+2];
            const double end=std::hypot(bx-x,by-y)/256.;
            if(close(end,r))return 2;
            if(end<r)return 0;
        }
        const double dx=bx-ax,dy=by-ay,denominator=dx*dx+dy*dy;
        for(int i=0;i<radiation_count;++i) {
            const double x=radiation[3*i],y=radiation[3*i+1],r=radiation[3*i+2];
            const double start=std::hypot(ax-x,ay-y)/256.;
            if(close(start,r))return 2;
            const double t=denominator?std::max(0.,std::min(1.,((x-ax)*dx+(y-ay)*dy)/denominator)):0.;
            const double nearest=std::hypot(ax+t*dx-x,ay+t*dy-y)/256.;
            const double threshold=start>=r?r-.001:start-.01;
            if(close(nearest,threshold))return 2;
            if(nearest<threshold)return 0;
        }
        bool outside=tower_count>=0;
        for(int i=0;outside && i<tower_count;++i) {
            const double x=towers[3*i],y=towers[3*i+1],r=towers[3*i+2];
            const double t=denominator?std::max(0.,std::min(1.,((x-ax)*dx+(y-ay)*dy)/denominator)):0.;
            const double nearest=std::hypot(ax+t*dx-x,ay+t*dy-y)/256.;
            outside=std::isfinite(nearest) && std::isfinite(r) &&
                nearest-r>1e-10*(1.+std::abs(nearest)+std::abs(r));
        }
        return outside?1:2;
    };
    auto allowed=[&](int node,int target,int edge) {
        int kind=cached && edge>=0 ? cached[edge] : -1;
        if(kind<0) {
            kind=classify(node,target);
            if(cached && edge>=0)cached[edge]=int8_t(kind);
        }
        return kind==2 ? exact(node,target)!=0 : kind==1;
    };
    return detour_search(field,remaining,remaining_values,goals,goal_count,nullptr,nullptr,limit,max_nodes,output,capacity,allowed);
}
