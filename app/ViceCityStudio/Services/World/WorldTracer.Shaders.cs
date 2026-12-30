namespace GTA6TechStudio.Services.World;

public sealed unsafe partial class WorldTracer
{
    /// <summary>
    /// The ray tracer: paths of light from the eye, a few turns long. Metal, roughness, bumps, glow and glass as the game's
    /// materials say them; lamps and glowing surfaces are asked directly, chosen by a grid of what shines where.
    /// </summary>
    private const string Code = """
struct Pair { float3 lo0; uint first0; float3 hi0; uint count0; float3 lo1; uint first1; float3 hi1; uint count1; };
struct Three { float3 at; uint material; float3 e1; uint spare1; float3 e2; uint spare2; };
struct Instance { float4 w0, w1, w2; float4 o0, o1, o2; uint node, triangles, corners, materials; };
struct Material { uint4 t0; uint4 t1; float4 base; float3 glow; float rough; float metal, bumps; uint kind, flags; };
struct Lamp { float3 at; float range; float3 colour; uint kind; float3 along; float inner; float3 side; float outer; float2 size; float2 spare; };
struct Emitter { uint kind, first, count; float power; };      // kind 0: a lamp (first), 1: glowing triangles
struct Glow { uint instance, triangle_; float sum, area; };
struct Chance { uint emitter; float sum; };

cbuffer Frame : register(b0)
{
    float3 Eye; uint Sample;
    float3 Ahead; uint Width;
    float3 Across; uint Height;
    float3 Up; uint Flags;             // 1: a floor, 2: sun, 4: filter, 8: straight (no perspective), 16: cut, 32: fixed brightness, 64: sky is one colour
    uint2 Tile; uint Root; uint Rects;
    float3 Sun; float SunSize;
    float3 SunLight; float Bright;
    float3 Zenith; float FloorY;
    float3 Horizon; float FloorReach;
    float3 Ground; float Cut;
    float3 Middle; float Step;
    float3 GridLo; float GridCell;
    uint3 GridSize; uint Turns;
    float3 FloorColour; float FloorRough;
};

StructuredBuffer<Pair> Pairs : register(t0);
ByteAddressBuffer Corners : register(t1);
StructuredBuffer<uint4> Triangles : register(t2);
StructuredBuffer<Instance> Instances : register(t3);
StructuredBuffer<Material> Materials : register(t4);
StructuredBuffer<Lamp> Lamps : register(t5);
StructuredBuffer<Emitter> Emitters : register(t6);
StructuredBuffer<Glow> Glows : register(t7);
StructuredBuffer<uint2> Cells : register(t8);
StructuredBuffer<Chance> Chances : register(t9);
StructuredBuffer<Three> Threes : register(t28);
Texture2DArray<float4> S0 : register(t10); Texture2DArray<float4> S1 : register(t11); Texture2DArray<float4> S2 : register(t12);
Texture2DArray<float4> S3 : register(t13); Texture2DArray<float4> S4 : register(t14); Texture2DArray<float4> S5 : register(t15);
Texture2DArray<float4> S6 : register(t16); Texture2DArray<float4> S7 : register(t17); Texture2DArray<float4> S8 : register(t18);
Texture2DArray<float4> S9 : register(t19); Texture2DArray<float4> S10 : register(t20); Texture2DArray<float4> S11 : register(t21);
Texture2DArray<float4> S12 : register(t22); Texture2DArray<float4> S13 : register(t23); Texture2DArray<float4> S14 : register(t24);
Texture2DArray<float4> S15 : register(t25); Texture2DArray<float4> S16 : register(t26); Texture2DArray<float4> S17 : register(t27);
SamplerState Smooth : register(s0);

RWStructuredBuffer<float4> Sum : register(u0);        // light over the surface's colour, and how many samples
RWStructuredBuffer<float4> Colour : register(u1);     // the surface's colour, and how far it is
RWStructuredBuffer<float4> Facing : register(u2);     // the way it faces, and the brightness squared
RWStructuredBuffer<float4> Calm : register(u3);
RWStructuredBuffer<float4> Calmer : register(u4);
RWStructuredBuffer<float> Meter : register(u5);
RWStructuredBuffer<uint2> Which : register(u6);
RWTexture2D<unorm float4> Shown : register(u7);

static const float Pi = 3.14159265;
static uint3 Seed;

float Random()
{
    Seed = Seed * 1664525u + 1013904223u;
    Seed.x += Seed.y * Seed.z; Seed.y += Seed.z * Seed.x; Seed.z += Seed.x * Seed.y;
    Seed ^= Seed >> 16u;
    Seed.x += Seed.y * Seed.z; Seed.y += Seed.z * Seed.x; Seed.z += Seed.x * Seed.y;
    return (Seed.x >> 8) * (1.0 / 16777216.0);
}

float2 Random2() { float a = Random(); return float2(a, (Seed.y >> 8) * (1.0 / 16777216.0)); }
float Light(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
float3 Linear(float3 c) { return c <= 0.04045 ? c / 12.92 : pow(abs(c + 0.055) / 1.055, 2.4); }

float4 Texel(uint which, float2 uv)
{
    float3 at = float3(uv, which & 0xFFFF);
    [forcecase] switch ((which >> 16) & 31)
    {
        case 0: return S0.SampleLevel(Smooth, at, 0);
        case 1: return S1.SampleLevel(Smooth, at, 0);
        case 2: return S2.SampleLevel(Smooth, at, 0);
        case 3: return S3.SampleLevel(Smooth, at, 0);
        case 4: return S4.SampleLevel(Smooth, at, 0);
        case 5: return S5.SampleLevel(Smooth, at, 0);
        case 6: return S6.SampleLevel(Smooth, at, 0);
        case 7: return S7.SampleLevel(Smooth, at, 0);
        case 8: return S8.SampleLevel(Smooth, at, 0);
        case 9: return S9.SampleLevel(Smooth, at, 0);
        case 10: return S10.SampleLevel(Smooth, at, 0);
        case 11: return S11.SampleLevel(Smooth, at, 0);
        case 12: return S12.SampleLevel(Smooth, at, 0);
        case 13: return S13.SampleLevel(Smooth, at, 0);
        case 14: return S14.SampleLevel(Smooth, at, 0);
        case 15: return S15.SampleLevel(Smooth, at, 0);
        case 16: return S16.SampleLevel(Smooth, at, 0);
        default: return S17.SampleLevel(Smooth, at, 0);
    }
}

float3 Place(uint corner) { return asfloat(Corners.Load3(corner * 40)); }
float4 Uvs(uint corner) { return asfloat(Corners.Load4(corner * 40 + 16)); }
float4 Tint(uint corner) { uint c = Corners.Load(corner * 40 + 32); return float4(c & 255, (c >> 8) & 255, (c >> 16) & 255, c >> 24) / 255.0; }
float4 Weights(uint corner) { uint c = Corners.Load(corner * 40 + 36); return float4(c & 255, (c >> 8) & 255, (c >> 16) & 255, c >> 24) / 255.0; }
float3 Normal(uint corner)
{
    int c = asint(Corners.Load(corner * 40 + 12));
    float2 e = float2((c << 16) >> 16, c >> 16) / 32767.0;
    float3 n = float3(e, 1 - abs(e.x) - abs(e.y));
    float under = saturate(-n.z);
    n.x += n.x >= 0 ? -under : under;
    n.y += n.y >= 0 ? -under : under;
    return normalize(n);
}

float3 ToWorld(Instance i, float3 p, float w) { float4 q = float4(p, w); return float3(dot(q, i.w0), dot(q, i.w1), dot(q, i.w2)); }
float3 ToObject(Instance i, float3 p, float w) { float4 q = float4(p, w); return float3(dot(q, i.o0), dot(q, i.o1), dot(q, i.o2)); }
float3 NormalToWorld(Instance i, float3 n) { return normalize(n.x * i.o0.xyz + n.y * i.o1.xyz + n.z * i.o2.xyz); }

struct Hit { float t; uint instance, triangle_; float2 uv; };

float Box(float3 from_, float3 to, float3 from, float3 over, float most)
{
    float3 a = (from_ - from) * over, b = (to - from) * over;
    float3 lo = min(a, b), hi = max(a, b);
    float near = max(max(lo.x, lo.y), max(lo.z, 0)), far = min(min(hi.x, hi.y), min(hi.z, most));
    return near <= far ? near : 1e30;
}

float2 At(uint3 c, float2 uv, uniform bool second)
{
    float4 a = Uvs(c.x), b = Uvs(c.y), d = Uvs(c.z);
    float4 q = a * (1 - uv.x - uv.y) + b * uv.x + d * uv.y;
    return second ? q.zw : q.xy;
}

// How much of a surface is there: 1 for what is solid.
float Cover(Material m, uint3 c, float2 uv)
{
    float a = m.base.a;
    if (m.t0.x != 0) a *= Texel(m.t0.x, At(c, uv, false)).a;
    return m.kind == 1 ? (a >= 0.5 ? 1 : 0) : a;
}

// The nearest surface, or for `shade` whether anything is in the way (`through`: what comes past glass and the like).
bool Trace(float3 from, float3 along, float least, float most, uniform bool shade, out Hit hit, inout float3 through)
{
    hit = (Hit)0; hit.t = most;
    // what is still to be looked at: the number of a pair of boxes, or (from bit 27 on: how many) of triangles or an object
    uint stack[64]; int top = 0;
    uint at = Root; uint which = 0xFFFFFFFF; uint firstTriangle = 0, firstCorner = 0, firstMaterial = 0;
    float3 o = from, d = along;
    float3 over = 1 / (abs(d) < 1e-9 ? (d < 0 ? -1e-9 : 1e-9) : d);
    int turns = 0;
    [loop] while (turns++ < 4096)
    {
        // one way on, by this: with a `continue` in each branch the compiler (fxc) loses what was found
        bool go = false;
        uint many = at >> 27, first = at & 0x7FFFFFF;
        if (many == 0)
        {
            Pair p = Pairs[first >> 1];
            float ta = Box(p.lo0, p.hi0, o, over, hit.t), tb = Box(p.lo1, p.hi1, o, over, hit.t);
            uint a = p.first0 | p.count0 << 27, b = p.first1 | p.count1 << 27;
            bool swap = tb < ta;
            float close = swap ? tb : ta, other = swap ? ta : tb;
            if (close < 1e30)
            {
                if (other < 1e30 && top < 63) stack[top++] = swap ? a : b;
                at = swap ? b : a;
                go = true;
            }
        }
        else if (which == 0xFFFFFFFF)
        {
            // an object: on in its own space, and back to the world's when its boxes are done
            Instance i = Instances[first];
            which = first; firstTriangle = i.triangles; firstCorner = i.corners; firstMaterial = i.materials;
            o = ToObject(i, from, 1); d = ToObject(i, along, 0);
            over = 1 / (abs(d) < 1e-9 ? (d < 0 ? -1e-9 : 1e-9) : d);
            if (top < 63) stack[top++] = 0xFFFFFFFF;
            at = i.node;
            go = true;
        }
        else
        {
            [loop] for (uint k = 0; k < many; k++)
            {
                uint t = firstTriangle + first + k;
                Three e = Threes[t];
                float3 q = cross(d, e.e2);
                float det = dot(e.e1, q);
                if (abs(det) < 1e-20) continue;
                float one = 1 / det;
                float3 s = o - e.at;
                float u = dot(s, q) * one;
                if (u < 0 || u > 1) continue;
                float3 r = cross(s, e.e1);
                float v = dot(d, r) * one;
                if (v < 0 || u + v > 1) continue;
                float away = dot(e.e2, r) * one;
                // the kind of the material is with it; what lies on a wall is in front of it
                uint kind = e.material >> 30;
                if (kind == 3) away -= 0.004;
                if (away <= least || away >= hit.t) continue;
                if (shade)
                {
                    if (kind == 0) { through = 0; return true; }
                    Material m = Materials[firstMaterial + (e.material & 0x3FFFFFFF)];
                    if (kind == 2) { through *= lerp(0.92, 0.92 * m.base.rgb, 0.8); continue; }
                    through *= 1 - Cover(m, Triangles[t].xyz + firstCorner, float2(u, v));
                    if (Light(through) < 0.01) { through = 0; return true; }
                    continue;
                }
                if (kind == 1 || kind == 3)
                    if (Cover(Materials[firstMaterial + (e.material & 0x3FFFFFFF)], Triangles[t].xyz + firstCorner, float2(u, v)) <= (kind == 1 ? 0.5 : Random())) continue;
                hit.t = away; hit.instance = which; hit.triangle_ = t; hit.uv = float2(u, v);
            }
        }
        if (go) continue;
        bool done = true;
        [loop] while (top > 0)
        {
            at = stack[--top];
            if (at != 0xFFFFFFFF) { done = false; break; }
            which = 0xFFFFFFFF; o = from; d = along;
            over = 1 / (abs(d) < 1e-9 ? (d < 0 ? -1e-9 : 1e-9) : d);
        }
        if (done) break;
    }
    return hit.t < most;
}

float3 Sky(float3 d, bool sun)
{
    if (Flags & 64) return Horizon;
    float up = d.y;
    float3 c = up >= 0 ? lerp(Horizon, Zenith, pow(saturate(up), 0.45)) : lerp(Horizon, Ground, saturate(-up * 6));
    if (sun && (Flags & 2)) c += SunLight * 60 * smoothstep(cos(SunSize * 1.4), cos(SunSize), dot(d, Sun));
    return c;
}

// The tints of the ground, as the quick view has them (Tints in WorldShaders.cs).
float3 Tints(float3 layer, float mask, float4 how, float4 corner, float3 picture, bool pictured)
{
    float left = how.x < 0 ? 1 - mask : mask;
    float3 one = layer;
    if (how.z != 0) one = lerp(layer, saturate(corner.rgb * abs(how.z) * (how.z > 0 ? layer : Light(layer))), saturate(left * abs(how.x)));
    float3 two = one;
    if (how.w != 0 && pictured) two = lerp(one, saturate(picture * abs(how.w) * (how.w > 0 ? one : Light(one))), saturate(how.y > 0 ? how.y * left : -how.y));
    return lerp(two, one, corner.a);
}

struct Surface { float3 at, face, normal; float3 colour, glow, through; float rough, metal, cover; uint kind; };

Surface Look(Hit h, float3 along)
{
    Surface s = (Surface)0;
    Instance i = Instances[h.instance];
    uint4 three = Triangles[h.triangle_];
    uint3 c = three.xyz + i.corners;
    Material m = Materials[i.materials + three.w];
    float3 weigh = float3(1 - h.uv.x - h.uv.y, h.uv);
    float3 p0 = Place(c.x), p1 = Place(c.y), p2 = Place(c.z);
    float4 q0 = Uvs(c.x), q1 = Uvs(c.y), q2 = Uvs(c.z);
    float4 uv = q0 * weigh.x + q1 * weigh.y + q2 * weigh.z;
    float4 tint = Tint(c.x) * weigh.x + Tint(c.y) * weigh.y + Tint(c.z) * weigh.z;
    float3 e1 = p1 - p0, e2 = p2 - p0;
    s.at = ToWorld(i, p0 * weigh.x + p1 * weigh.y + p2 * weigh.z, 1);
    s.face = NormalToWorld(i, cross(e1, e2));
    float3 n = NormalToWorld(i, Normal(c.x) * weigh.x + Normal(c.y) * weigh.y + Normal(c.z) * weigh.z);
    if (dot(s.face, n) < 0) s.face = -s.face;
    if (dot(s.face, along) > 0) { s.face = -s.face; n = -n; }

    // the ground: up to four layers of it, each with colours, bumps and roughness of its own
    bool ground = (m.flags & 256) != 0;
    float3 earth = 0; float2 slope = 0; float rough = 0;
    [branch] if (ground)
    {
        float4 w = Weights(c.x) * weigh.x + Weights(c.y) * weigh.y + Weights(c.z) * weigh.z;
        if (m.flags & 512) w.rgb = lerp(m.t1.x ? Texel(m.t1.x, uv.xy).rgb : 0, w.rgb, w.a);
        w.a = saturate(1 - w.r - w.g - w.b);
        w /= max(dot(w, 1), 1e-3);
        bool pictured = (m.flags & 1024) && m.t1.y;
        float3 picture = pictured ? Linear(Texel(m.t1.y, uv.xy).rgb) : 1;
        float4 corner = float4(pow(abs(tint.rgb), 2.2), tint.a);
        float most = 0; float4 along_ = float4(1, 1, 0, 1);
        [loop] for (uint k = 0; k < 4; k++)
        {
            float much = w[k];
            [branch] if (much > 0.004)
            {
                Material l = Materials[i.materials + (m.flags >> 16) + k];
                float2 at = (l.base.z > 0 ? uv.zw : uv.xy) * l.base.xy;
                float4 d = l.t0.z ? Texel(l.t0.z, at) : 1;
                float3 one = l.t0.x ? Linear(Texel(l.t0.x, at).rgb) : 1;
                earth += much * Tints(one, d.a, float4(l.glow, l.rough), corner, picture, pictured);
                float2 b = l.t0.y ? Texel(l.t0.y, at).xy * 2 - 1 : 0;
                b = abs(b) < 0.012 ? 0 : b;
                slope += much * b * l.base.w / max(sqrt(saturate(1 - dot(b, b))), 0.25);
                rough += much * d.g;
                if (much > most) { most = much; along_ = l.base; }
            }
        }
        if (along_.z > 0) { q0.xy = q0.zw; q1.xy = q1.zw; q2.xy = q2.zw; }
        q0.xy *= along_.xy; q1.xy *= along_.xy; q2.xy *= along_.xy;
    }

    float layer = (m.flags & 8) ? ((m.flags & 16) ? 1 - tint.a : tint.a) : 0;
    float4 base = m.t0.x && !ground ? Texel(m.t0.x, uv.xy) : 1;
    float4 data = m.t0.z ? Texel(m.t0.z, uv.xy) : float4(1, 1, 1, 1);
    float3 bump = m.t0.y ? Texel(m.t0.y, uv.xy).xyz : float3(0.5, 0.5, 1);
    float2 where = uv.xy;
    if (layer > 0.003)
    {
        base = lerp(base, m.t1.x ? Texel(m.t1.x, uv.zw) : base, layer);
        data = lerp(data, m.t1.z ? Texel(m.t1.z, uv.zw) : data, layer);
        bump = lerp(bump, m.t1.y ? Texel(m.t1.y, uv.zw).xyz : float3(0.5, 0.5, 1), layer);
        if (layer > 0.5) { q0.xy = q0.zw; q1.xy = q1.zw; q2.xy = q2.zw; }
    }
    s.colour = Linear(base.rgb) * Linear(tint.rgb) * m.base.rgb;
    s.cover = base.a * m.base.a;
    s.metal = saturate(m.metal * ((m.flags & 2) ? data.b : m.t0.z ? data.r : 1));
    s.rough = saturate(m.rough * data.g);
    s.kind = m.kind;
    if (any(m.glow > 0)) s.glow = m.glow * (m.t0.w ? Linear(Texel(m.t0.w, uv.xy).rgb) : (m.flags & 32) ? s.colour : 1);
    s.through = m.base.rgb * lerp(1, Linear(base.rgb) * Linear(tint.rgb), saturate(base.a));

    float2 b = (bump.xy * 2 - 1) * m.bumps;
    if (length(b) < 0.02) b = 0;
    if (m.flags & 4) b.y = -b.y;
    if (ground)
    {
        s.colour = earth; s.cover = 1; s.metal = 0; s.rough = saturate(rough);
        b = slope / sqrt(1 + dot(slope, slope));
    }
    // the bumps lie along the picture's own directions
    if (any(b != 0))
    {
        float2 d1 = q1.xy - q0.xy, d2 = q2.xy - q0.xy;
        float det = d1.x * d2.y - d1.y * d2.x;
        if (abs(det) > 1e-14)
        {
            float3 tu = ToWorld(i, (e1 * d2.y - e2 * d1.y) / det, 0), tv = ToWorld(i, (e2 * d1.x - e1 * d2.x) / det, 0);
            tu = normalize(tu - n * dot(n, tu) + 1e-9); tv = normalize(tv - n * dot(n, tv) + 1e-9);
            float z = sqrt(saturate(1 - dot(b, b)));
            float3 turned = normalize(tu * b.x + tv * b.y + n * max(z, 0.1));
            n = turned;
        }
    }
    // never facing away from the eye
    float facing = dot(n, along);
    if (facing > -0.02) n = normalize(n - along * (facing + 0.02));
    s.normal = n;
    return s;
}

void Frame_(float3 n, out float3 a, out float3 b)
{
    float sign_ = n.z >= 0 ? 1 : -1, k = -1 / (sign_ + n.z), l = n.x * n.y * k;
    a = float3(1 + sign_ * n.x * n.x * k, sign_ * l, -sign_ * n.x);
    b = float3(l, sign_ + n.y * n.y * k, -n.y);
}

float3 Fresnel(float3 f0, float c) { float k = 1 - saturate(c), k2 = k * k; return f0 + (1 - f0) * k2 * k2 * k; }
float Lambda(float c, float a2) { float c2 = c * c; return 0.5 * (sqrt(1 + a2 * (1 - c2) / max(c2, 1e-6)) - 1); }

// What a surface sends towards `v` of light from `l`, the cosine with it; `sharp`: without what mirrors, which finds lamps itself.
float3 Reflect(Surface s, float3 v, float3 l, bool sharp)
{
    float nl = dot(s.normal, l), nv = max(dot(s.normal, v), 1e-3);
    if (nl <= 0 || dot(s.face, l) <= 0) return 0;
    float3 f0 = lerp(0.04, s.colour, s.metal);
    float3 h = normalize(v + l);
    float3 f = Fresnel(f0, dot(v, h));
    float3 c = (1 - f) * (1 - s.metal) * s.colour / Pi;
    if (!sharp)
    {
        float a = max(s.rough * s.rough, 0.002), a2 = a * a, nh = saturate(dot(s.normal, h));
        float k = nh * nh * (a2 - 1) + 1;
        c += f * (a2 / (Pi * k * k)) / (4 * nl * nv * (1 + Lambda(nl, a2) + Lambda(nv, a2)));
    }
    return c * nl;
}

struct Shine { float3 light, way; float far; };

// Light of one emitter at a random place of it, over the chance of that place; no shadow yet.
Shine Ask(uint which, float3 at)
{
    Shine s = (Shine)0;
    Emitter e = Emitters[which];
    if (e.kind == 0)
    {
        Lamp l = Lamps[e.first];
        float3 to = l.at - at;
        if (l.kind == 6)
        {
            float3 up = cross(l.along, l.side);
            float2 r = Random2() * 2 - 1;
            to += l.side * r.x * l.size.x + up * r.y * l.size.y;
            float d2 = dot(to, to); s.far = sqrt(d2); s.way = to / s.far;
            s.light = l.colour * saturate(-dot(s.way, l.along)) * (4 * l.size.x * l.size.y) / d2;
            return s;
        }
        if (l.kind == 4) to += l.along * (Random() * 2 - 1) * l.size.x;
        // a small ball, for soft edges
        float z = Random() * 2 - 1, turn = Random() * 2 * Pi, flat = sqrt(1 - z * z);
        to += float3(flat * cos(turn), flat * sin(turn), z) * l.size.y;
        float d2 = max(dot(to, to), 0.0025); s.far = sqrt(d2); s.way = to / s.far;
        float end = saturate(1 - pow(s.far / max(l.range, 0.1), 4));
        float cone = l.kind == 2 ? smoothstep(l.outer, max(l.inner, l.outer + 1e-3), dot(-s.way, l.along)) : 1;
        s.light = l.colour * end * end * cone / d2;
        return s;
    }
    // one triangle of the glowing ones, the larger the likelier
    float pick = Random() * Glows[e.first + e.count - 1].sum;
    uint lo = 0, hi = e.count - 1;
    [loop] while (lo < hi) { uint mid = (lo + hi) / 2; if (Glows[e.first + mid].sum < pick) lo = mid + 1; else hi = mid; }
    Glow g = Glows[e.first + lo];
    Instance i = Instances[g.instance];
    uint4 three = Triangles[g.triangle_];
    uint3 c = three.xyz + i.corners;
    float2 r = Random2();
    if (r.x + r.y > 1) r = 1 - r;
    float3 p0 = ToWorld(i, Place(c.x), 1), p1 = ToWorld(i, Place(c.y), 1), p2 = ToWorld(i, Place(c.z), 1);
    float3 to2 = p0 + (p1 - p0) * r.x + (p2 - p0) * r.y - at;
    float3 n = cross(p1 - p0, p2 - p0); float size = length(n);
    float far2 = max(dot(to2, to2), 1e-5); s.far = sqrt(far2); s.way = to2 / s.far;
    Material m = Materials[i.materials + three.w];
    float3 glow = m.glow;
    if (m.t0.w) glow *= Linear(Texel(m.t0.w, At(c, r, false)).rgb);
    s.light = glow * abs(dot(n / max(size, 1e-12), s.way)) * Glows[e.first + e.count - 1].sum / far2;
    return s;
}

float3 Direct(Surface s, float3 v, bool sharp, uint turn)
{
    float3 sum = 0, from = s.at + s.face * (0.0005 + 0.0002 * length(s.at - Eye) * 0.01);
    if (Flags & 2)
    {
        float3 a, b; Frame_(Sun, a, b);
        float2 r = Random2(); float turn = r.x * 2 * Pi, k = sqrt(r.y) * SunSize;
        float3 way = normalize(Sun + (a * cos(turn) + b * sin(turn)) * k);
        float3 f = Reflect(s, v, way, sharp);
        if (any(f > 0))
        {
            float3 past = 1; Hit none;
            Trace(from, way, 0, 1e5, true, none, past);
            sum += f * past * SunLight * Pi;
        }
    }
    if (GridSize.x == 0) return sum;
    int3 cell = clamp(int3((s.at - GridLo) / GridCell), 0, int3(GridSize) - 1);
    uint2 list = Cells[cell.x + GridSize.x * (cell.y + GridSize.y * cell.z)];
    if (list.y == 0) return sum;
    float all = Chances[list.x + list.y - 1].sum;
    // of a few, the one that gives the most is the likeliest
    Shine best = (Shine)0; float3 bestLight = 0; float total = 0;
    uint Tries = turn == 0 ? 6 : 3;
    [loop] for (uint k = 0; k < Tries; k++)
    {
        float pick = Random() * all;
        uint lo = 0, hi = list.y - 1;
        [loop] while (lo < hi) { uint mid = (lo + hi) / 2; if (Chances[list.x + mid].sum < pick) lo = mid + 1; else hi = mid; }
        Chance chance = Chances[list.x + lo];
        float p = (chance.sum - (lo > 0 ? Chances[list.x + lo - 1].sum : 0)) / all;
        Shine one = Ask(chance.emitter, from);
        float3 light = one.light * Reflect(s, v, one.way, sharp);
        float w = Light(light);
        if (!(w > 0) || p <= 0) continue;
        total += w / p;
        if (Random() * total <= w / p) { best = one; bestLight = light / w; }
    }
    if (total > 0)
    {
        float3 past = 1; Hit none;
        Trace(from, best.way, 0, best.far * 0.999 - 0.002, true, none, past);
        sum += bestLight * past * total / Tries;
    }
    return sum;
}

// The large lamps of the studio as a mirror sees them.
float3 Panels(float3 from, float3 along, float most)
{
    float3 sum = 0;
    [loop] for (uint k = 0; k < Rects; k++)
    {
        Lamp l = Lamps[k];
        float c = -dot(along, l.along);
        if (c <= 1e-4) continue;
        float t = -dot(l.at - from, l.along) / c;
        if (t <= 0 || t >= most) continue;
        float3 p = from + along * t - l.at;
        if (abs(dot(p, l.side)) < l.size.x && abs(dot(p, cross(l.along, l.side))) < l.size.y) sum += l.colour;
    }
    return sum;
}

float3 Toward(float3 n, float2 r)
{
    float3 a, b; Frame_(n, a, b);
    float turn = r.x * 2 * Pi, k = sqrt(r.y);
    return normalize(a * cos(turn) * k + b * sin(turn) * k + n * sqrt(1 - r.y));
}

[numthreads(8, 8, 1)]
void TraceC(uint3 id : SV_DispatchThreadID)
{
    uint2 pixel = id.xy + Tile;
    if (pixel.x >= Width || pixel.y >= Height) return;
    uint slot = pixel.x + pixel.y * Width;
    Seed = uint3(pixel, Sample * 7919 + 17); Random(); Random();
    float2 r = Random2();
    float2 at = (float2(pixel) + r) / float2(Width, Height) * 2 - 1;
    float3 from = Eye, along = normalize(Ahead + Across * at.x - Up * at.y);
    float least = 0;
    if (Flags & 8) { from = Eye + Across * at.x - Up * at.y; along = normalize(Ahead); }
    if ((Flags & 16) && from.y > Cut && along.y < 0) least = (from.y - Cut) / -along.y;

    float3 carry = 1, sum = 0, albedo = 1, facing = 0; float far = 0; bool told = false; uint2 which = 0xFFFFFFFF;
    bool mirrored = true;     // the last turn was too sharp to ask the lamps: what glows counts where it is met
    float limit = Meter[0] > 0 ? 12 / Meter[0] : 1e9;
    uint turns = Turns, clear = 0;
    [loop] for (uint turn = 0; turn < turns; turn++)
    {
        Hit h; float3 unused = 1;
        bool found = Trace(from, along, least, 1e6, false, h, unused);
        least = 0;
        // the studio's floor
        bool floor_ = false;
        if ((Flags & 1) && along.y < 0 && from.y > FloorY)
        {
            float t = (from.y - FloorY) / -along.y;
            if (t < h.t)
            {
                float3 p = from + along * t;
                float away = length(p.xz - Middle.xz) / FloorReach;
                if (Random() < 1 - smoothstep(0.35, 1, away)) { floor_ = true; found = true; h.t = t; }
            }
        }
        float3 lights = mirrored && turn > 0 ? Panels(from, along, h.t) : 0;
        if (!found)
        {
            float3 sky = Sky(along, mirrored && turn > 0) + lights;
            sum += carry * (turn > 0 ? min(sky, limit) : sky);
            if (!told) { told = true; facing = -along; far = 1e5; }
            break;
        }
        sum += carry * min(lights, limit);
        Surface s;
        if (floor_)
        {
            s = (Surface)0;
            s.at = from + along * h.t; s.face = s.normal = float3(0, 1, 0); s.colour = FloorColour; s.rough = FloorRough;
        }
        else s = Look(h, along);
        if (turn == 0 && !floor_) which = uint2(h.instance, Triangles[h.triangle_].w);
        if (mirrored) sum += carry * (turn > 0 ? min(s.glow, limit) : s.glow);

        if (s.kind == 2)
        {
            // glass: some goes back, the rest straight on, coloured
            float milk = saturate(s.cover * 2 - 1);
            float f = Fresnel(0.04, abs(dot(s.normal, along))).x;
            float pick = Random();
            if (pick < f)
            {
                if (!told && turn == 0) { facing = s.normal; far = h.t; }
                along = reflect(along, normalize(s.normal + (s.rough > 0.05 ? (Toward(s.normal, Random2()) - s.normal) * s.rough * s.rough : 0)));
                from = s.at + s.face * 0.0008; mirrored = true;
                if (dot(along, s.face) <= 0) break;
                continue;
            }
            if (Random() >= milk)
            {
                carry *= s.through;
                from = s.at - s.face * 0.0008; mirrored = true;
                if (clear++ < 12) turns++;
                continue;
            }
            s.metal = 0; s.kind = 0;
        }
        if (s.kind == 3) s.kind = 0;
        bool mirror = s.rough < 0.12 && s.metal > 0.5;
        if (!told)
        {
            // what is seen in a mirror tells the filter more than the mirror does
            if (!mirror || turn >= 2) { told = true; albedo = s.metal > 0.5 ? max(s.colour, 0.05) : max(s.colour, 0.02); facing = s.normal; far += h.t; }
            else far += h.t;
        }
        bool sharp = s.rough < 0.25;
        float3 direct = Direct(s, -along, sharp, turn);
        sum += carry * (turn > 0 ? min(direct, limit) : direct);

        // on by one of the two ways light leaves a surface
        float3 v = -along;
        float3 f0 = lerp(0.04, s.colour, s.metal);
        float3 seen = Fresnel(f0, dot(s.normal, v));
        float shine = Light(seen), dull = Light(s.colour) * (1 - s.metal);
        float chance = s.metal > 0.95 ? 1 : clamp(shine / max(shine + dull, 1e-4), 0.08, 0.92);
        if (Random() < chance)
        {
            float a = max(s.rough * s.rough, 0.0004);
            float3 x, y; Frame_(s.normal, x, y);
            float3 local = float3(dot(v, x), dot(v, y), max(dot(v, s.normal), 1e-3));
            float3 vh = normalize(float3(a * local.xy, local.z));
            float2 q = Random2();
            float turn2 = 2 * Pi * q.x, z = (1 - q.y) * (1 + vh.z) - vh.z, flat = sqrt(saturate(1 - z * z));
            float3 hh = float3(flat * cos(turn2), flat * sin(turn2), z) + vh;
            hh = normalize(float3(a * hh.xy, max(hh.z, 1e-6)));
            float3 half_ = x * hh.x + y * hh.y + s.normal * hh.z;
            along = reflect(-v, half_);
            float nl = dot(s.normal, along);
            if (nl <= 0 || dot(along, s.face) <= 0) break;
            float a2 = a * a, lv = Lambda(local.z, a2);
            carry *= Fresnel(f0, dot(v, half_)) * (1 + lv) / (1 + lv + Lambda(nl, a2)) / chance;
            // told apart from what the lamps already gave
            mirrored = sharp;
        }
        else
        {
            along = Toward(s.normal, Random2());
            if (dot(along, s.face) <= 0) break;
            carry *= s.colour * (1 - s.metal) * (1 - Fresnel(f0, dot(s.normal, along))) / (1 - chance);
            mirrored = false;
        }
        from = s.at + s.face * 0.0008;
        if (turn >= 2)
        {
            float keep = min(max(carry.x, max(carry.y, carry.z)), 0.95);
            if (Random() >= keep) break;
            carry /= keep;
        }
    }
    if (any(isnan(sum)) || any(isinf(sum))) sum = 0;
    float bright = Light(sum);
    if (Sample == 0) { Sum[slot] = float4(sum, 1); Colour[slot] = float4(albedo, far); Facing[slot] = float4(facing, bright * bright); Which[slot] = which; }
    else { Sum[slot] += float4(sum, 1); Colour[slot] += float4(albedo, far); Facing[slot] += float4(facing, bright * bright); }
}

// How bright the picture is: from a few thousand places of it.
[numthreads(1, 1, 1)]
void MeterC(uint3 id : SV_DispatchThreadID)
{
    float sum = 0, many = 0;
    for (uint y = 0; y < 64; y++)
        for (uint x = 0; x < 64; x++)
        {
            uint slot = (x * 2 + 1) * Width / 128 + ((y * 2 + 1) * Height / 128) * Width;
            float3 c = Sum[slot].rgb / max(Sum[slot].w, 1);
            // the sky counts little: it is what stands before it that is to be seen
            float w = Which[slot].x == 0xFFFFFFFF ? 0.1 : 1;
            sum += log(clamp(Light(c), 1e-4, 1e4)) * w; many += w;
        }
    float open = 0.17 / max(exp(sum / many), 1e-4);
    // a floor under a lamp isn't burnt out: darker until little of the picture is all white
    for (uint k = 0; k < 9; k++)
    {
        float white = 0;
        for (uint i = 0; i < 1024; i++)
        {
            uint slot = ((i % 32) * 2 + 1) * Width / 64 + (((i / 32) * 2 + 1) * Height / 64) * Width;
            if (Which[slot].x != 0xFFFFFFFF && Light(Sum[slot].rgb / max(Sum[slot].w, 1)) * open > 1.6) white++;
        }
        if (white < 50) break;
        open *= 0.85;
    }
    Meter[0] = (Flags & 32) ? 1 : open;
}

[numthreads(8, 8, 1)]
void StartC(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= Width || id.y >= Height) return;
    uint slot = id.x + id.y * Width;
    float n = max(Sum[slot].w, 1);
    // the light without the surface's own colour, which stays sharp: by the averages, or an edge between two colours gets it wrong
    float3 own = max(Colour[slot].rgb / n, 0.02), c = Sum[slot].rgb / n;
    float bright = Light(c), spread = max(Facing[slot].w / n - bright * bright, 0) / n;
    c /= own; spread /= Light(own) * Light(own);
    // a lone bright dot is luck, not light: no brighter than the brightest around it
    float most = 0;
    for (int b2 = -1; b2 <= 1; b2++) for (int a2 = -1; a2 <= 1; a2++)
    {
        int2 p2 = clamp(int2(id.xy) + int2(a2, b2), 0, int2(Width, Height) - 1);
        uint q2 = p2.x + p2.y * Width;
        if (q2 != slot) most = max(most, Light(Sum[q2].rgb / max(Colour[q2].rgb, 0.02 * n)));
    }
    float lone = Light(c);
    if (lone > most * 1.2) c *= most * 1.2 / lone;
    // with few samples a pixel can't know its own spread: its neighbours do
    if (n < 12)
    {
        float s1 = 0, s2 = 0, k = 0;
        for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++)
        {
            int2 p = clamp(int2(id.xy) + int2(x, y), 0, int2(Width, Height) - 1);
            uint q = p.x + p.y * Width; float b = Light(Sum[q].rgb / max(Colour[q].rgb, 0.02 * n)); s1 += b; s2 += b * b; k++;
        }
        spread = max(spread, max(s2 / k - s1 * s1 / (k * k), 0) * (12 - n) / 12);
    }
    Calm[slot] = float4(c, spread);
}

// Smooths what is still uncertain along surfaces, a step wider each time.
[numthreads(8, 8, 1)]
void CalmC(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= Width || id.y >= Height) return;
    uint slot = id.x + id.y * Width;
    float n = max(Sum[slot].w, 1);
    float4 mid = Calm[slot];
    float3 facing = Facing[slot].xyz / n, albedo = Colour[slot].rgb / n; float far = Colour[slot].w / n;
    float around = 0, weigh = 0;
    for (int b = -1; b <= 1; b++) for (int a = -1; a <= 1; a++)
    {
        int2 p = clamp(int2(id.xy) + int2(a, b), 0, int2(Width, Height) - 1);
        float w = (a == 0 ? 2 : 1) * (b == 0 ? 2 : 1); around += Calm[p.x + p.y * Width].w * w; weigh += w;
    }
    float bright = Light(mid.rgb), allow = 3 * sqrt(max(around / weigh, 0)) + 1e-4 + bright * 0.004;
    static const float K[3] = { 0.375, 0.25, 0.0625 };
    float4 sum = float4(mid.rgb, mid.w) * float4(1, 1, 1, 1) * K[0] * K[0]; sum.w = mid.w * K[0] * K[0] * K[0] * K[0];
    float all = K[0] * K[0];
    for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++)
    {
        if (x == 0 && y == 0) continue;
        int2 p = int2(id.xy) + int2(x, y) * int(Step);
        if (any(p < 0) || p.x >= int(Width) || p.y >= int(Height)) continue;
        uint q = p.x + p.y * Width;
        float4 c = Calm[q];
        float3 f = Facing[q].xyz / n, al = Colour[q].rgb / n; float fr = Colour[q].w / n;
        float w = K[abs(x)] * K[abs(y)];
        w *= pow(saturate(dot(normalize(f + 1e-6), normalize(facing + 1e-6))), 48);
        w *= exp(-abs(fr - far) / (0.012 * far * Step + 0.002));
        w *= exp(-dot(abs(al - albedo), 1) * 6);
        w *= exp(-abs(Light(c.rgb) - bright) / allow);
        sum += float4(c.rgb * w, c.w * w * w); all += w;
    }
    Calmer[slot] = float4(sum.rgb / all, sum.w / (all * all));
}

float3 Curve(float3 x)
{
    float3 x2 = x * x, x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
}

// Light to the screen as film takes it: bright colours fade to white, not to a flat colour (AgX).
float3 Film(float3 c)
{
    c = mul(float3x3(0.842479062253094, 0.0784335999999992, 0.0792237451477643, 0.0423282422610123, 0.878468636469772, 0.0791661274605434, 0.0423756549057051, 0.0784336, 0.879142973793104), max(c, 0));
    c = saturate((log2(max(c, 1e-10)) + 12.47393) / (4.026069 + 12.47393));
    c = Curve(c);
    // a little more contrast and colour than the plain curve
    float l = Light(c); c = pow(saturate(c), 1.18); c = max(l + (c - Light(c)) * 1.18 + (Light(c) - l), 0);
    c = mul(float3x3(1.19687900512017, -0.0980208811401368, -0.0990297440797205, -0.0528968517574562, 1.15190312990417, -0.0989611768448433, -0.0529716355144438, -0.0980434501171241, 1.15107367264116), c);
    return saturate(c);
}

[numthreads(8, 8, 1)]
void ShowC(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= Width || id.y >= Height) return;
    uint slot = id.x + id.y * Width;
    float n = max(Sum[slot].w, 1);
    float3 c = (Flags & 4) ? Calm[slot].rgb * max(Colour[slot].rgb / n, 0.02) : Sum[slot].rgb / n;
    c = Film(c * Bright * Meter[0]);
    Shown[id.xy] = float4(c.bgr, 1);
}
""";
}
