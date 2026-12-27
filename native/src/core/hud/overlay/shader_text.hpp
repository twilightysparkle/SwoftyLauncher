#pragma once

#include <cstddef>
#include <cstdint>

// The overlay renderer's shaders as text. shader_code.hpp holds the same shaders as Microsoft's d3dcompiler_47.dll compiles
// them, and shaders.hpp refuses to build when the text has changed since. After a change here, take the new shader_code.hpp
// from the "overlay-shader-code" artifact of the Native Windows workflow, whose check fails until the two agree.
namespace hud::overlay::shader_text {

inline constexpr char HLSL[] =
    "cbuffer C:register(b0){float2 inv;}"
    "Texture2D T:register(t1);SamplerState S:register(s0);"
    "struct I{float2 p:POSITION;float2 t:TEXCOORD;float4 c:COLOR;uint m:MODE;};"
    "struct O{float4 p:SV_POSITION;float2 t:TEXCOORD;float4 c:COLOR;nointerpolation uint m:MODE;};"
    "O VS(I i){O o;o.p=float4(i.p.x*inv.x-1.0,1.0-i.p.y*inv.y,0,1);o.t=i.t;o.c=i.c;o.m=i.m;return o;}"
    "float4 PS(O i):SV_TARGET{float4 s=T.Sample(S,i.t);float w=max(fwidth(s.r),1e-5);uint k=i.m&255;"
    "float4 t=float4(1,1,1,1);if(k==1)t=s;else if(k==2){float e=0.5-float((i.m>>8)&255)/510.0;"
    "float h=w*(0.5+float((i.m>>16)&255)/16.0);float a=smoothstep(e-h,e+h,s.r);t=float4(a,a,a,a);}"
    "return float4(t.rgb*i.c.rgb*i.c.a,t.a*i.c.a);}"
    "Texture2D L:register(t0);"
    "cbuffer K:register(b1){uint mode;float white;}"
    "float4 CVS(uint id:SV_VertexID):SV_POSITION{float2 t=float2((id<<1)&2,id&2);"
    "return float4(t*float2(2,-2)+float2(-1,1),0,1);}"
    "float3 lin(float3 c){return c<=0.04045?c/12.92:pow((c+0.055)/1.055,2.4);}"
    "float3 pq(float3 n){float3 y=pow(max(n/10000.0,0),0.1593017578125);"
    "return pow((0.8359375+18.8515625*y)/(1+18.6875*y),78.84375);}"
    "float4 CPS(float4 p:SV_POSITION):SV_TARGET{float4 v=L.Load(int3(p.xy,0));if(v.a<=0.0)discard;"
    "float3 c=v.rgb/v.a;"
    "if(mode==1){float3 l=lin(c);l=float3(dot(l,float3(0.6274040,0.3292820,0.0433136)),"
    "dot(l,float3(0.0690970,0.9195400,0.0113612)),dot(l,float3(0.0163916,0.0880132,0.8955950)));c=pq(l*white);}"
    "else if(mode==2){c=lin(c)*(white/80.0);}"
    "return float4(c*v.a,v.a);}";

struct Entry {
    const char *name, *model;
};

inline constexpr Entry ENTRIES[] = {{"VS", "vs_5_0"}, {"PS", "ps_5_0"}, {"CVS", "vs_5_0"}, {"CPS", "ps_5_0"}};
inline constexpr size_t COUNT = sizeof ENTRIES / sizeof *ENTRIES;

// FNV-1a over the text and each entry point with its shader model.
constexpr uint64_t hash()
{
    uint64_t h = 0xcbf29ce484222325;
    auto take = [&](const char *s) {
        do
            h = (h ^ uint8_t(*s)) * 0x100000001b3;
        while (*s++);
    };
    take(HLSL);
    for (const Entry &e : ENTRIES)
        take(e.name), take(e.model);
    return h;
}

}
