namespace GTA6TechStudio.Services.World;

/// <summary>
/// The shaders of the map view. Positions go to the GPU as they are in the world, and lose the camera's there. What is drawn is light, brighter
/// than a screen shows; <see cref="Finish"/> makes the picture of it.
/// </summary>
internal static class WorldShaders
{
    private const string Common = @"
cbuffer Frame : register(b0)
{
    row_major float4x4 view;   // of what is relative to the eye
    float3 eye; float fog;
    float2 pixel; float perPixel; float time;   // two pixels of the screen in its own units; metres a pixel covers one metre away
    row_major float4x4 back;   // from the screen back to what is relative to the eye
    // the light of the time of day (SkyLight.cs), linear
    float3 sun; float night;           // the way to the sun (or the moon); 0 by day, 1 at night
    float3 sunLight; float exposure;
    float3 zenith; float lamps;        // how bright the street lights are
    float3 horizon; float indoors;     // 1: the eye is in a building
    float3 skyFill; float lampCount;   // the light from the sky above, and from the ground below
    float3 groundFill; float turn;     // changes with each picture of a camera at rest
    row_major float4x4 sunAt[4];       // from what is relative to the eye to the sun's maps, the nearest first
    float4 sunTexel;                   // metres a texel of each covers
    float4 sunInfo;                    // x: on; y: a texel in the map's own units; z: how much nearer a surface may be and still lit
    row_major float4x4 skyAt;          // the same for one way of the sky
    float3 skyWay; float skyOn;
    float3 roomFill; float skyTexel;   // the light that comes back from the walls of a room
    row_major float4x4 before;         // from what is relative to the eye to the screen of the picture before this one
    float mirrors; float3 frameSpare;  // 1: that picture is there to be mirrored
};

static const float Pi = 3.14159265;
float Bright(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }

// the haze looked through towards d: the horizon's colour, lit up towards the sun
float3 Haze(float3 d)
{
    float2 flat = d.xz / max(length(d.xz), 1e-4);
    float toward = saturate(dot(flat, normalize(sun.xz + 1e-4)));
    return horizon + sunLight * pow(toward, 6) * 0.12 * saturate(1 - abs(sun.y) * 2.5) + sunLight * pow(toward, 24) * 0.05;
}

// the sky without the sun itself
float3 Heaven(float3 d)
{
    float up = saturate(d.y);
    return d.y >= 0 ? lerp(Haze(d), zenith, pow(up, 0.5)) : Haze(d) * (0.8 + 0.2 * saturate(1 + d.y * 5));
}

float3 SkyOf(float3 d)
{
    float3 c = Heaven(d);
    float s = saturate(dot(d, sun));
    c += sunLight * (pow(s, 12) * 0.05 + pow(s, 200) * 0.6) * (1 - night * 0.8);
    // the disc: the sun's half a degree, the moon's a little less bright
    c += sunLight * smoothstep(0.99985, 0.99992, s) * (night > 0.5 ? 1.5 : 40);
    return c;
}

float Clear(float3 rel) { return exp(-pow(length(rel) * fog, 1.3)); }
float3 Misty(float3 colour, float3 rel) { return lerp(Haze(rel / max(length(rel), 1e-4)), colour, Clear(rel)); }

float2 Octahedral(float3 n)
{
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    return n.z >= 0 ? n.xy : (1 - abs(n.yx)) * (n.xy >= 0 ? 1 : -1);
}
float3 FromOctahedral(float2 e)
{
    float3 n = float3(e, 1 - abs(e.x) - abs(e.y));
    float under = saturate(-n.z);
    n.xy += n.xy >= 0 ? -under : under;
    return normalize(n);
}
// a pattern of dots without clumps, for each picture as far on as `step`: many of them fill the way from 0 to 1 evenly
float Dots(float2 at, float step) { return frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715))) + turn * step); }
float Dots(float2 at) { return Dots(at, 0.6180340); }
";

    public const string Source = Common + @"
cbuffer Draw : register(b1) { float4 tint; float cut; float3 spare; };
cbuffer Look : register(b2)
{
    float4 base; float3 glow; float rough;
    float metal, bumps; uint kind, flags;
    float4 repeat[4]; float4 tinted[4];     // of the ground's layers (openvi-formats, live.rs)
};
// colour, bumps, data, glow, the second layer's; or of the ground: colour, bumps, data of each layer, then its weights and its tint
Texture2D p0 : register(t0); Texture2D p1 : register(t1); Texture2D p2 : register(t2); Texture2D p3 : register(t3);
Texture2D p4 : register(t4); Texture2D p5 : register(t5); Texture2D p6 : register(t6); Texture2D p7 : register(t7);
Texture2D p8 : register(t8); Texture2D p9 : register(t9); Texture2D p10 : register(t10); Texture2D p11 : register(t11);
Texture2D p12 : register(t12); Texture2D p13 : register(t13);
Texture2DArray<float> sunMaps : register(t16);
Texture2D<float> skyMap : register(t17);
struct Shiner { float3 at; float range; float3 colour; float kind; float3 along; float inner; float outer; float shade; float within; float spare; };
StructuredBuffer<Shiner> shiners : register(t18);
TextureCubeArray<float> shades : register(t19);
Texture2D<float4> last : register(t20);        // the picture before this one
Texture2D<float> lastAway : register(t21);     // and how far off things in it were, at half the size
SamplerState smooth : register(s0);
SamplerComparisonState compare : register(s1);
SamplerState edge : register(s2);

struct Lit { float4 light : SV_Target0; float4 more : SV_Target1; };   // more: the way it faces, how much of the light comes from all around, 1

// ---------- the sky, behind everything ----------
struct SkyOut { float4 at : SV_Position; float2 screen : TEXCOORD; };
SkyOut SkyV(uint k : SV_VertexID)
{
    SkyOut o;
    float2 q = float2((k << 1) & 2, k & 2) * 2 - 1;
    o.at = float4(q, 0, 1);
    o.screen = q;
    return o;
}
Lit SkyP(SkyOut i)
{
    float4 p = mul(float4(i.screen, 1, 1), back);
    Lit o;
    o.light = float4(SkyOf(normalize(p.xyz / p.w)), 1);
    o.more = float4(0.5, 0.5, 0, 1);
    return o;
}

// ---------- shadows ----------
float Nine(uint map, float3 s)
{
    float2 uv = s.xy * float2(0.5, -0.5) + 0.5;
    float lit = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
            lit += sunMaps.SampleCmpLevelZero(compare, float3(uv + float2(x, y) * sunInfo.y, map), s.z - sunInfo.z);
    return lit / 9;
}

// How much of the sun reaches a point (1: all): from the finest map it is in, over into the next one towards its edge.
float Sunlit(float3 rel, float3 n)
{
    if (sunInfo.x <= 0) return 1;
    float lit = 0, left = 1;
    [loop] for (uint k = 0; k < 4 && left > 0; k++)
    {
        float3 s = mul(float4(rel + n * sunTexel[k] * 1.7, 1), sunAt[k]).xyz;
        float edge = max(abs(s.x), abs(s.y));
        if (edge >= 0.985 || s.z >= 1) continue;
        float much = left * (1 - saturate((edge - 0.88) / 0.1));
        if (much > 0) lit += much * Nine(k, s);
        left -= much;
    }
    return lit + left;
}

// ---------- how a surface answers light ----------
struct Surface { float3 at, n, v, colour, f0; float rough, nv; };

float3 Fresnel(float3 f0, float c) { float k = 1 - saturate(c), k2 = k * k; return f0 + (1 - f0) * k2 * k2 * k; }

// Of a light as strong as `sunLight` is told (over pi), from l, the cosine with it.
float3 Answer(Surface s, float3 l)
{
    float nl = saturate(dot(s.n, l));
    if (nl <= 0) return 0;
    float3 h = normalize(s.v + l);
    float a = max(s.rough * s.rough, 0.003), a2 = a * a, nh = saturate(dot(s.n, h));
    float k = nh * nh * (a2 - 1) + 1;
    float3 f = Fresnel(s.f0, dot(s.v, h));
    float seen = 0.5 / max(nl * sqrt(s.nv * s.nv * (1 - a2) + a2) + s.nv * sqrt(nl * nl * (1 - a2) + a2), 1e-4);
    return (s.colour * (1 - f) + f * min(a2 / (k * k) * seen, 60)) * nl;
}

// What a mirror as rough as this gives back of what is all around (B. Karis' fit).
float3 Mirrored(float3 f0, float rough, float nv)
{
    float4 r = rough * float4(-1, -0.0275, -0.572, 0.022) + float4(1, 0.0425, 1.04, -0.04);
    float a = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a + r.zw;
    return f0 * ab.x + ab.y;
}

// What is seen that way, as a mirror as rough as this does: the sky above, the ground below.
float3 Around(float3 d, float rough)
{
    float soft = 0.03 + rough * 0.7;
    float3 above = lerp(Heaven(normalize(float3(d.x, max(d.y, 0.02), d.z))), skyFill, rough * 0.7);
    return lerp(groundFill * 0.9, above, smoothstep(-soft, soft, d.y));
}

// What a smooth surface mirrors of the picture itself, and how sure that is. A ray that comes near nothing seen finds nothing.
float4 Seen(float3 at, float3 n, float3 r, float2 pixelAt)
{
    float z = length(at), reach = min(6 + z * 3, 60), had = 0, first = Dots(pixelAt);
    float3 from = at + n * (0.01 + z * 0.002);
    float2 size = 1 / pixel;
    const uint Many = 28;
    [loop] for (uint k = 0; k < Many; k++)
    {
        float part = (k + 0.3 + first * 0.7) / Many, t = reach * part * part;
        float4 c = mul(float4(from + r * t, 1), before);
        if (c.w < 0.05) break;
        float2 p = c.xy / c.w;
        if (max(abs(p.x), abs(p.y)) >= 1) break;
        float behind = c.w - lastAway.Load(int3((p * float2(0.5, -0.5) + 0.5) * size, 0));
        if (behind > 0.004 * c.w && behind < max((t - had) * 1.5, 0.12 + 0.01 * c.w))
        {
            // where exactly, between the last step and this one
            float a = had, b = t;
            [loop] for (uint j = 0; j < 5; j++)
            {
                float m = (a + b) / 2;
                c = mul(float4(from + r * m, 1), before); p = c.xy / c.w;
                if (c.w > lastAway.Load(int3((p * float2(0.5, -0.5) + 0.5) * size, 0))) b = m; else a = m;
            }
            float2 rim = saturate((1 - abs(p)) / 0.12);
            return float4(min(last.SampleLevel(edge, p * float2(0.5, -0.5) + 0.5, 0).rgb, 3.5 / exposure), rim.x * rim.y * saturate((reach - b) / reach * 4));
        }
        had = t;
    }
    return 0;
}

float Shade(Shiner l, float3 to, float3 n)
{
    if (l.shade < 0) return 1;
    float3 from = -to + n * 0.03, a = abs(from);
    float deep = max(a.x, max(a.y, a.z)), far = l.range;
    float near = l.spare;
    float z = far / (far - near) - far * near / (far - near) / max(deep, near) - 0.0015 - 0.004 / max(deep * deep, 1);
    float3 up = a.y > a.x && a.y > a.z ? float3(1, 0, 0) : float3(0, 1, 0), one = normalize(cross(from, up)), two = normalize(cross(from, one));
    float lit = 0, wide = 0.012 * length(from);
    [unroll] for (uint k = 0; k < 4; k++)
    {
        float angle = (k + frac(turn * 0.618)) * 1.5707963, far2 = turn > 0 ? sqrt(frac(turn * 0.7548 + k * 0.25)) * 1.6 : 1;
        lit += shades.SampleCmpLevelZero(compare, float4(from + (one * cos(angle) + two * sin(angle)) * wide * far2, l.shade), z);
    }
    return lit / 4;
}

float3 Shine(Surface s, float inside)
{
    float3 sum = 0;
    [loop] for (uint k = 0; k < (uint)lampCount; k++)
    {
        Shiner l = shiners[k];
        // one without a shadow of its own would shine through the walls
        if (l.shade < 0 && l.within != inside) continue;
        float3 to = l.at - s.at;
        float d2 = max(dot(to, to), 0.01);
        if (d2 > l.range * l.range) continue;
        float d = sqrt(d2);
        float3 way = to / d;
        float end = saturate(1 - pow(d / l.range, 4));
        float cone = l.kind == 1 ? smoothstep(l.outer, max(l.inner, l.outer + 1e-3), dot(-way, l.along)) : 1;
        float much = end * end * cone / d2;
        if (much * Bright(l.colour) < 1e-4 || dot(s.n, way) <= 0) continue;
        sum += Answer(s, way) * l.colour * much * Shade(l, to, s.n) / Pi;
    }
    return sum;
}

// All light on a surface; `far`: how much of it comes from all around, which corners keep out.
float3 Light(Surface s, float inside, float2 pixelAt, out float share)
{
    float direct = dot(s.n, sun) > 0 ? Sunlit(s.at, s.n) : 0;
    float3 straight = direct > 0 ? Answer(s, sun) * sunLight * direct : 0;
    if (lampCount > 0) straight += Shine(s, inside);
    float3 fromBelow = lerp(groundFill, roomFill, inside), fromAbove = lerp(skyFill, roomFill, inside);
    float up = s.n.y * 0.5 + 0.5;
    float3 around = lerp(fromBelow, fromAbove, up);
    float open = 1;
    if (skyOn > 0)
    {
        // one way of the sky with each picture: whether it is seen from here
        float3 p = mul(float4(s.at + s.n * skyTexel * 2, 1), skyAt).xyz;
        float edge = max(abs(p.x), abs(p.y));
        float seen = edge < 1 ? skyMap.SampleCmpLevelZero(compare, p.xy * float2(0.5, -0.5) + 0.5, p.z - 0.00012) : 1;
        seen = lerp(seen, 1, saturate((edge - 0.8) / 0.2));
        float towards = 2 * saturate(dot(s.n, skyWay));
        around = lerp(groundFill, roomFill, inside) * (1 - up) + towards * lerp(lerp(groundFill * 0.7 + skyFill * 0.12, roomFill, inside), skyFill, seen);
        open = seen;
    }
    float3 mirror = Mirrored(s.f0, s.rough, s.nv);
    float3 r = reflect(-s.v, s.n);
    float3 seenThere = lerp(Around(r, s.rough), roomFill * (0.32 + 0.2 * r.y), inside);
    // a mirror shows little of the sky where the sky isn't seen
    seenThere *= lerp(1, saturate(open + 0.25 + direct), saturate(s.rough * 1.4) * (1 - inside));
    [branch] if (mirrors > 0 && s.rough < 0.45)
    {
        float3 way = r;
        if (turn > 0)
        {
            // each picture of a camera at rest looks a little elsewhere, as far as the surface is rough
            float a = s.rough * s.rough, x = Dots(pixelAt + 31, 0.7548777), y = Dots(pixelAt.yx + 77, 0.5698403) * 2 * Pi, tilt = a * sqrt(x / max(1 - x, 0.12));
            float3 one = normalize(cross(s.n, abs(s.n.y) > 0.9 ? float3(1, 0, 0) : float3(0, 1, 0))), two = cross(s.n, one);
            way = reflect(-s.v, normalize(s.n + (one * cos(y) + two * sin(y)) * tilt));
        }
        if (dot(way, s.n) > 0.01)
        {
            float4 found = Seen(s.at, s.n, way, pixelAt);
            seenThere = lerp(seenThere, found.rgb, found.a * saturate((0.45 - s.rough) / 0.12));
        }
    }
    float3 all = around * s.colour * (1 - mirror) + seenThere * mirror;
    float3 sum = straight + all;
    share = saturate(Bright(all) / max(Bright(sum), 1e-5));
    return sum;
}

// ---------- models ----------
struct Corner { float3 at : POSITION; float2 normal : NORMAL; float2 uv : TEXCOORD0; float4 colour : COLOR0; float2 uv2 : TEXCOORD1; float4 weights : COLOR1;
    float4 a : PLACE0; float4 b : PLACE1; float4 c : PLACE2; float4 d : PLACE3; };
struct Out { float4 at : SV_Position; float3 normal : NORMAL; float4 uv : TEXCOORD0; float4 colour : COLOR0; float3 rel : TEXCOORD1; float4 weights : COLOR1; nointerpolation float inside : TEXCOORD2; };

Out ModelV(Corner i)
{
    Out o;
    float3 rel = i.at.x * i.a.xyz + i.at.y * i.b.xyz + i.at.z * i.c.xyz + (i.d.xyz - eye);
    o.at = mul(float4(rel, 1), view);
    o.rel = rel;
    float3 n = FromOctahedral(i.normal);
    o.normal = n.x * i.a.xyz / max(dot(i.a.xyz, i.a.xyz), 1e-9) + n.y * i.b.xyz / max(dot(i.b.xyz, i.b.xyz), 1e-9) + n.z * i.c.xyz / max(dot(i.c.xyz, i.c.xyz), 1e-9);
    o.uv = float4(i.uv, i.uv2);
    o.colour = float4(pow(abs(i.colour.rgb), 2.2), i.colour.a);
    o.weights = i.weights;
    o.inside = i.a.w;       // of a building's inside
    return o;
}

// Turns n by the bumps b: right and down the picture, as it lies on the surface here.
float3 Turned(float3 n, float3 rel, float2 uv, float2 b)
{
    float3 x = ddx(rel), y = ddy(rel);
    float2 ux = ddx(uv), uy = ddy(uv);
    float3 yn = cross(y, n), nx = cross(n, x);
    float3 t = yn * ux.x + nx * uy.x, d = yn * ux.y + nx * uy.y;
    float most = max(dot(t, t), dot(d, d));
    if (most < 1e-24) return n;
    float side = dot(cross(x, y), n) < 0 ? -1 : 1;
    b *= side / sqrt(most);
    return normalize(t * b.x + d * b.y + n);
}
float2 Bumps(float2 map, float much)
{
    float2 b = map * 2 - 1;
    // what is flat in the picture is a little off the middle
    b = abs(b) < 0.012 ? 0 : b;
    float z = sqrt(saturate(1 - dot(b, b)));
    return b * much / max(z, 0.25);
}

float3 Tints(float3 layer, float mask, float4 how, float4 vertex, float3 picture)
{
    float m = saturate((how.x < 0 ? 1 - mask : mask) * abs(how.x));
    float3 one = layer;
    if (how.z != 0) one = lerp(layer, saturate(vertex.rgb * abs(how.z) * (how.z > 0 ? layer : Bright(layer))), m);
    float3 two = one;
    if (how.w != 0 && (flags & 1024)) two = lerp(one, saturate(picture * abs(how.w) * (how.w > 0 ? one : Bright(one))), saturate(how.y > 0 ? how.y * (how.x < 0 ? 1 - mask : mask) : -how.y));
    return lerp(two, one, vertex.a);
}

struct Read_ { float4 colour; float2 bump; float2 uv; float rough, metal; };

// The ground: up to four layers of it, each with colours, bumps and roughness of its own.
Read_ Ground(Out i)
{
    float4 w = float4(i.weights.rgb, 0);
    if (flags & 512) w.rgb = lerp(p12.Sample(smooth, i.uv.xy).rgb, w.rgb, i.weights.a);
    w.a = saturate(1 - w.r - w.g - w.b);
    w /= max(dot(w, 1), 1e-3);
    float3 picture = p13.Sample(smooth, i.uv.xy).rgb;
    float2 uv[4] = { (repeat[0].z > 0 ? i.uv.zw : i.uv.xy) * repeat[0].xy, (repeat[1].z > 0 ? i.uv.zw : i.uv.xy) * repeat[1].xy,
                     (repeat[2].z > 0 ? i.uv.zw : i.uv.xy) * repeat[2].xy, (repeat[3].z > 0 ? i.uv.zw : i.uv.xy) * repeat[3].xy };
    Read_ o;
    o.colour = float4(0, 0, 0, 1); o.bump = 0; o.rough = 0; o.metal = 0;
    #define LAYER(k, C, N, D) { float2 dx = ddx(uv[k]), dy = ddy(uv[k]); [branch] if (w[k] > 0.004) { \
        float4 d = D.SampleGrad(smooth, uv[k], dx, dy); \
        o.colour.rgb += w[k] * Tints(C.SampleGrad(smooth, uv[k], dx, dy).rgb, d.a, tinted[k], i.colour, picture); \
        o.bump += w[k] * Bumps(N.SampleGrad(smooth, uv[k], dx, dy).xy, repeat[k].w); \
        o.rough += w[k] * d.g; } }
    LAYER(0, p0, p1, p2) LAYER(1, p3, p4, p5) LAYER(2, p6, p7, p8) LAYER(3, p9, p10, p11)
    uint most = w.r >= max(w.g, max(w.b, w.a)) ? 0 : w.g >= max(w.b, w.a) ? 1 : w.b >= w.a ? 2 : 3;
    o.uv = uv[most];
    return o;
}

Read_ Plain(Out i)
{
    Read_ o;
    // sharper where many pictures become one; most of all what is painted on: thin lines would fade into what is clear beside them
    float sharp = (kind == 3 ? -1.5 : kind == 1 ? -0.7 : 0) - (turn > 0 ? 0.8 : 0);
    float4 c = p0.SampleBias(smooth, i.uv.xy, sharp), d = p2.Sample(smooth, i.uv.xy);
    float2 b = p1.Sample(smooth, i.uv.xy).xy;
    o.uv = i.uv.xy;
    bool layers = (flags & 8) != 0;
    if (layers)
    {
        float much = (flags & 16) ? 1 - i.colour.a : i.colour.a;
        c = lerp(c, p4.Sample(smooth, i.uv.zw), much);
        b = lerp(b, p5.Sample(smooth, i.uv.zw).xy, much);
        d = lerp(d, p6.Sample(smooth, i.uv.zw), much);
        if (much > 0.5) o.uv = i.uv.zw;
    }
    o.colour = c * float4(i.colour.rgb, layers ? 1 : i.colour.a) * base;
    o.bump = Bumps(b, bumps);
    if (flags & 4) o.bump.y = -o.bump.y;
    o.rough = saturate(rough * d.g);
    o.metal = saturate(metal * ((flags & 2) ? d.b : d.r));
    return o;
}

Lit ModelP(Out i, out uint covered : SV_Coverage, uint drawn : SV_Coverage)
{
    Read_ m;
    [branch] if (flags & 256) m = Ground(i); else m = Plain(i);
    covered = drawn;
    if (kind == 1)
    {
        // the edge of a leaf in as many steps as the picture has samples
        float a = saturate((m.colour.a - 0.45) / max(fwidth(m.colour.a), 1e-3) + 0.5);
        clip(a - 0.1);
        uint keep = (uint)round(a * SAMPLES);
        covered = drawn & (SAMPLES == 4 ? (keep >= 4 ? 15 : keep == 3 ? 7 : keep == 2 ? 9 : 1) : (keep >= 2 ? 3 : 1));
    }
    float away = length(i.rel);
    Surface s;
    s.at = i.rel;
    s.v = -i.rel / max(away, 1e-5);
    float3 n = normalize(i.normal + 1e-6);
    if (dot(n, i.rel) > 0) n = -n;
    s.n = n;
    // the finer the bumps are for a pixel, the rougher they look
    if (dot(m.bump, m.bump) > 0) s.n = Turned(n, i.rel, m.uv, m.bump);
    float facing = dot(s.n, s.v);
    if (facing < 0.02) s.n = normalize(s.n + s.v * (0.02 - facing));
    float3 nx = ddx(s.n), ny = ddy(s.n);
    s.rough = sqrt(sqrt(saturate(pow(max(m.rough, 0.045), 4) + min(0.5 * (dot(nx, nx) + dot(ny, ny)), 0.18))));
    s.nv = max(dot(s.n, s.v), 1e-3);
    s.colour = m.colour.rgb * (1 - m.metal);
    // leaves shine less than the sky behind them would have it
    s.f0 = lerp(kind == 1 ? 0.02 : 0.04, m.colour.rgb, m.metal);
    float cover = saturate(m.colour.a);
    float share;
    if (kind == 2)
    {
        // glass: what it mirrors, and a little of its own colour
        s.rough = min(s.rough, 0.25);
        s.colour *= saturate(cover * 0.3);
        float3 sum = Light(s, i.inside, i.at.xy, share);
        float mirror = Fresnel(0.04, s.nv).x;
        cover = saturate(cover * 0.3 + 0.03 + mirror);
        Lit g;
        g.light = float4(sum * Clear(i.rel) + (Misty(0, i.rel)) * cover, cover);
        g.more = 0;
        return g;
    }
    float3 light = Light(s, i.inside, i.at.xy, share);
    // leaves let light through
    if (kind == 1 && m.metal < 0.1) { float behind = saturate(-dot(s.n, sun)); if (behind > 0) light += s.colour * sunLight * behind * 0.4 * Sunlit(i.rel, -s.n); }
    if (any(glow > 0))
    {
        float3 g = glow * ((flags & 32) ? m.colour.rgb : (flags & 256) ? 0 : p3.Sample(smooth, i.uv.xy).rgb);
        g *= 0.02 * lerp(1, 0.5, night);
        light += g;
        share *= saturate(1 - Bright(g) / max(Bright(light), 1e-5));
    }
    Lit o;
    o.light = float4(Misty(light, i.rel) * (kind == 3 ? cover : 1), kind == 3 ? cover : 1);
    o.more = float4(Octahedral(n) * 0.5 + 0.5, share * Clear(i.rel), 1);
    return o;
}

// the sun's map: how far from the sun the nearest surface is; what a cut-out leaves out lets the light through
struct ShadowOut { float4 at : SV_Position; float2 uv : TEXCOORD0; float alpha : TEXCOORD1; };
cbuffer Cast : register(b3) { row_major float4x4 onto; float3 castEye; float castSpare; };
ShadowOut ShadowV(Corner i)
{
    ShadowOut o;
    float3 rel = i.at.x * i.a.xyz + i.at.y * i.b.xyz + i.at.z * i.c.xyz + (i.d.xyz - castEye);
    o.at = mul(float4(rel, 1), onto);
    o.uv = i.uv;
    o.alpha = i.colour.a;
    return o;
}
void ShadowP(ShadowOut i) { clip(p0.Sample(smooth, i.uv).a * i.alpha - 0.45); }

// what is selected, laid over itself
float4 PickedP(Out i) : SV_Target { return tint; }

// ---------- the sea ----------
struct SeaOut { float4 at : SV_Position; float3 rel : TEXCOORD; };
SeaOut SeaV(uint k : SV_VertexID)
{
    static const float2 Corners[6] = { float2(-1, -1), float2(1, -1), float2(1, 1), float2(-1, -1), float2(1, 1), float2(-1, 1) };
    SeaOut o;
    o.rel = float3(Corners[k].x * 40000, -eye.y, Corners[k].y * 40000);
    o.at = mul(float4(o.rel, 1), view);
    return o;
}
Lit SeaP(SeaOut i)
{
    float away = length(i.rel);
    float3 look = i.rel / away;
    float2 at = i.rel.xz + eye.xz;
    // waves of eight sizes, each as long as it is wider than a few pixels
    float2 g = 0;
    float wave = 0.16, tall = 0.075, across = away * perPixel / max(abs(look.y), 0.02), lost = 0;
    [unroll] for (uint k = 0; k < 8; k++)
    {
        float2 way; sincos(k * 2.39996 + 0.4, way.y, way.x);
        float keep = saturate(1.6 - across * wave * 0.5);
        g += tall * keep * cos(dot(at, way) * wave + k * 1.7 + 0.8 * sin(dot(at, way.yx) * wave * 0.37)) * way;
        lost += tall * tall * (1 - keep);
        wave *= 1.83; tall *= 0.86;
    }
    Surface s;
    s.at = i.rel; s.v = -look;
    s.n = normalize(float3(-g.x, 1, -g.y));
    s.rough = sqrt(sqrt(saturate(0.004 + lost * 0.6)));
    s.nv = max(dot(s.n, s.v), 1e-3);
    s.f0 = 0.02; s.colour = 0;
    float f = 0.02 + 0.98 * pow(1 - s.nv, 5) * (1 - s.rough * 0.7);
    float3 r = reflect(look, s.n);
    float lit = Sunlit(i.rel, float3(0, 1, 0));
    float3 deep = float3(0.012, 0.075, 0.09) * (skyFill + sunLight * saturate(sun.y) * lit);
    float3 c = lerp(deep, Heaven(normalize(float3(r.x, abs(r.y) + 0.02, r.z))), f) + Answer(s, sun) * sunLight * lit;
    Lit o;
    o.light = float4(Misty(c, i.rel) * 0.95, 0.95);
    o.more = float4(Octahedral(float3(0, 1, 0)) * 0.5 + 0.5, 0, 1);
    return o;
}

// ---------- roads: one lane line each, as a band on the ground ----------
struct Road { float3 from : POSITION0; float3 to : POSITION1; uint kind : KIND; uint k : SV_VertexID; };
struct Flat { float4 at : SV_Position; float4 colour : COLOR; float2 across : TEXCOORD; };
Flat RoadV(Road i)
{
    float3 a = float3(i.from.x, i.from.z, -i.from.y) - eye, b = float3(i.to.x, i.to.z, -i.to.y) - eye;
    a.y += 0.35; b.y += 0.35;
    static const float2 Corners[6] = { float2(0, -1), float2(1, -1), float2(1, 1), float2(0, -1), float2(1, 1), float2(0, 1) };
    float2 q = Corners[i.k];
    float3 at = lerp(a, b, q.x);
    float3 along = b - a;
    float3 side = normalize(float3(-along.z, 0, along.x) + 1e-6);
    uint kindOf = i.kind & 255, lanes = (i.kind >> 8 & 255) + (i.kind >> 16 & 255);
    bool boat = (i.kind >> 24 & 1) != 0;
    float half = max(1.2 * max(lanes, 1), length(at) * perPixel * 1.2);
    Flat o;
    o.at = mul(float4(at + side * q.y * half, 1), view);
    o.at.z += 0.0004 * o.at.z;
    float3 c = boat ? float3(0.1, 0.45, 1) : lanes >= 6 ? float3(1, 0.35, 0.1) : lanes >= 4 ? float3(1, 0.62, 0.1) : lanes >= 2 ? float3(1, 0.9, 0.35) : float3(0.85, 0.85, 0.85);
    o.colour = float4(c, 0.62);
    o.across = q;
    return o;
}
float4 FlatP(Flat i) : SV_Target { return i.colour; }

// ---------- lights ----------
struct Lamp { float3 at : POSITION; uint colour : KIND; uint k : SV_VertexID; };
Flat LampV(Lamp i)
{
    static const float2 Corners[6] = { float2(-1, -1), float2(1, -1), float2(1, 1), float2(-1, -1), float2(1, 1), float2(-1, 1) };
    float3 rel = float3(i.at.x, i.at.z, -i.at.y) - eye;
    Flat o;
    o.at = mul(float4(rel, 1), view);
    float away = o.at.w;
    float size = max(1.1, away * perPixel * 2.2);
    o.across = Corners[i.k];
    o.at.xy += o.across * size / perPixel * pixel * 0.5;
    float3 c = float3(i.colour >> 16 & 255, i.colour >> 8 & 255, i.colour & 255) / 255;
    o.colour = float4(pow(c, 2.2) * 2.2, 1) * (away > 3000 ? saturate(1.5 - away / 6000) : 1) * lamps;
    return o;
}
float4 LampP(Flat i) : SV_Target
{
    float r = dot(i.across, i.across);
    return float4(i.colour.rgb * (0.12 * pow(saturate(1 - r), 6) + 5 * pow(saturate(1 - r * 10), 2)), 0);
}

// ---------- collision and navigation ----------
struct Piece { float3 at : POSITION; float4 colour : COLOR; };
struct PieceOut { float4 at : SV_Position; float4 colour : COLOR; float3 rel : TEXCOORD; };
PieceOut PieceV(Piece i)
{
    PieceOut o;
    o.rel = float3(i.at.x, i.at.z, -i.at.y) - eye;
    o.at = mul(float4(o.rel, 1), view);
    o.at.z += 0.002 * o.at.z;
    o.colour = i.colour;
    return o;
}
float4 PieceP(PieceOut i) : SV_Target
{
    float3 n = normalize(cross(ddx(i.rel), ddy(i.rel)));
    return float4(i.colour.rgb * i.colour.rgb * (0.55 + 0.45 * abs(dot(n, normalize(float3(0.45, 0.8, 0.35))))), 1) * float4(tint.rgb, tint.a);
}

// ---------- lines and solids of the tools, over everything ----------
struct Line { float3 from : POSITION0; float width : WIDTH; float3 to : POSITION1; float4 colour : COLOR; uint k : SV_VertexID; };
Flat LineV(Line i)
{
    static const float2 Corners[6] = { float2(0, -1), float2(1, -1), float2(1, 1), float2(0, -1), float2(1, 1), float2(0, 1) };
    float2 q = Corners[i.k];
    float4 a = mul(float4(i.from - eye, 1), view), b = mul(float4(i.to - eye, 1), view);
    const float near = 0.05;
    if (a.w < near && b.w >= near) a = lerp(a, b, (near - a.w) / (b.w - a.w));
    else if (b.w < near && a.w >= near) b = lerp(b, a, (near - b.w) / (a.w - b.w));
    float2 along = (b.xy / b.w - a.xy / a.w) / pixel;
    float l = length(along);
    along = l < 1e-5 ? float2(1, 0) : along / l;
    float4 at = q.x < 0.5 ? a : b;
    if (a.w < near && b.w < near) at = float4(5, 5, 0, 1);
    Flat o;
    at.xy += float2(-along.y, along.x) * q.y * i.width * 0.5 * pixel * at.w;
    o.at = at;
    o.colour = float4(pow(abs(i.colour.rgb), 2.2), i.colour.a);
    o.across = q;
    return o;
}
struct Solid { float3 at : POSITION; float4 colour : COLOR; };
Flat SolidV(Solid i)
{
    Flat o;
    o.at = mul(float4(i.at - eye, 1), view);
    o.colour = float4(pow(abs(i.colour.rgb), 2.2), i.colour.a);
    o.across = 0;
    return o;
}
";

    /// <summary>What becomes of the light that was drawn: corners darkened, the picture of a resting camera gathered, bright light spilling over, and all of it as a screen shows it.</summary>
    public const string Finish = Common + @"
Texture2DMS<float4> light : register(t0);
Texture2DMS<float4> more : register(t1);
Texture2DMS<float> deep : register(t2);
Texture2D<float> away : register(t3);
Texture2D<float4> faced : register(t4);
Texture2D<float> shaded : register(t5);
Texture2D<float4> one : register(t6);
Texture2D<float4> two : register(t7);
Texture2D<float4> spill : register(t8);
Texture2D<float4> over : register(t9);
Texture2D<float> meter : register(t10);
SamplerState edge : register(s2);
cbuffer Step : register(b1) { float2 texel; float amount; float mix_; float4 plain; };

struct Whole { float4 at : SV_Position; float2 uv : TEXCOORD; };
Whole WholeV(uint k : SV_VertexID)
{
    Whole o;
    float2 q = float2((k << 1) & 2, k & 2);
    o.at = float4(q * 2 - 1, 0, 1);
    o.uv = float2(q.x, 1 - q.y);
    return o;
}

// ---------- corners, where less light comes from all around: at half the size ----------
struct Halves { float away : SV_Target0; float4 faced : SV_Target1; };
Halves HalfP(Whole i)
{
    int2 p = int2(i.at.xy) * 2;
    float d = deep.Load(p, 0);
    Halves o;
    o.away = d > 0 ? 0.08 / d : 1e6;
    o.faced = float4(more.Load(p, 0).xy, 0, 0);
    return o;
}
float3 Spot(float2 uv, float z)
{
    // relative to the eye, from how deep it is
    float4 p = mul(float4(uv * float2(2, -2) + float2(-1, 1), 0.08 / z, 1), back);
    return p.xyz / p.w;
}
float CornerP(Whole i) : SV_Target
{
    float z = away.SampleLevel(edge, i.uv, 0);
    if (z > 900) return 1;
    float3 at = Spot(i.uv, z), n = FromOctahedral(faced.SampleLevel(edge, i.uv, 0).xy * 2 - 1);
    float reach = lerp(1.1, 0.7, indoors) + z * 0.012;
    float2 wide = min(reach / (z * perPixel) * texel * 0.5, 0.18);
    float angle = Dots(i.at.xy) * 2 * Pi, sum = 0, first = Dots(i.at.yx + 17, 0.7548777);
    const uint Many = 14;
    [loop] for (uint k = 0; k < Many; k++)
    {
        float far = (k + first) / Many;
        float2 way; sincos(angle + k * 2.39996, way.y, way.x);
        float2 uv = i.uv + way * far * wide;
        float there = away.SampleLevel(edge, uv, 0);
        float3 v = Spot(uv, there) - at;
        float d2 = dot(v, v), up = dot(v, n) - 0.004 * z - 0.01;
        float f = saturate(1 - d2 / (reach * reach));
        sum += f * f * saturate(up / sqrt(d2 + 1e-5));
    }
    return pow(saturate(1 - 2.6 * sum / Many), 1.15);
}
float SoftP(Whole i) : SV_Target
{
    float z = away.SampleLevel(edge, i.uv, 0), sum = 0, all = 0;
    [unroll] for (int k = -3; k <= 3; k++)
    {
        float2 uv = i.uv + k * texel;
        float w = exp(-abs(away.SampleLevel(edge, uv, 0) - z) / (0.02 * z + 0.02)) * exp(-k * k * 0.16);
        sum += w * shaded.SampleLevel(edge, uv, 0);
        all += w;
    }
    return sum / max(all, 1e-4);
}

// ---------- the samples of each pixel into one ----------
float4 JoinP(Whole i) : SV_Target
{
    int2 p = int2(i.at.xy);
    float z = deep.Load(p, 0);
    z = z > 0 ? 0.08 / z : 1e6;
    float dark = 1;
    if (amount > 0)
    {
        float2 at = i.uv / texel - 0.5, f = frac(at), first = (floor(at) + 0.5) * texel;
        float sum = 0, all = 0;
        [unroll] for (uint k = 0; k < 4; k++)
        {
            float2 step_ = float2(k & 1, k >> 1), uv = first + step_ * texel;
            float w = lerp(1 - f.x, f.x, step_.x) * lerp(1 - f.y, f.y, step_.y) * exp(-abs(away.SampleLevel(edge, uv, 0) - z) / (0.03 * z + 0.02)) + 1e-5;
            sum += w * shaded.SampleLevel(edge, uv, 0);
            all += w;
        }
        dark = lerp(1, sum / all, amount);
    }
    float3 c = 0; float weight = 0, there = 0;
    [unroll] for (uint s = 0; s < SAMPLES; s++)
    {
        float3 one_ = light.Load(p, s).rgb;
        float4 m = more.Load(p, s);
        one_ *= lerp(1, dark, m.z);
        // by how bright it will look: a glint beside a dark edge would leave steps
        float w = 1 / (1 + Bright(one_) * exposure);
        c += one_ * w; weight += w; there += m.w;
    }
    return float4(c / weight, there / SAMPLES);
}

// ---------- a moving view kept steady: most of each picture is the one before, as it is seen from here ----------
float4 Evened(float4 c) { return float4(c.rgb / (1 + Bright(c.rgb) * exposure), c.a); }
float4 SteadyP(Whole i) : SV_Target
{
    int2 p = int2(i.at.xy);
    float4 now = one.Load(int3(p, 0));
    // of what is in front: an edge moves with it
    float d = 0;
    [unroll] for (int k = 0; k < 5; k++) d = max(d, deep.Load(p + int2(k == 1 ? 1 : k == 2 ? -1 : 0, k == 3 ? 1 : k == 4 ? -1 : 0), 0));
    if (d <= 0) return now;
    float4 was = mul(float4(Spot(i.uv, 0.08 / d), 1), before);
    if (was.w <= 0) return now;
    float2 uv = was.xy / was.w * float2(0.5, -0.5) + 0.5;
    if (any(uv < 0) || any(uv > 1)) return now;
    float3 c = Evened(now).rgb, sum = 0, square = 0, lo = 1e6, hi = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
        {
            float3 n = Evened(one.Load(int3(clamp(p + int2(x, y), 0, int2(1 / texel) - 1), 0))).rgb;
            sum += n; square += n * n; lo = min(lo, n); hi = max(hi, n);
        }
    // what isn't like anything around here now has gone, and would leave a trail
    float3 mean = sum / 9, wide = sqrt(max(square / 9 - mean * mean, 0)) * 1.5;
    float3 had = clamp(Evened(two.SampleLevel(edge, uv, 0)).rgb, max(lo, mean - wide), min(hi, mean + wide));
    c = lerp(had, c, amount);
    return float4(c / max(1 - Bright(c) * exposure, 1e-3), now.a);
}

float4 CopyP(Whole i) : SV_Target { return one.SampleLevel(edge, i.uv, 0); }

// ---------- bright light spills over ----------
float4 DownP(Whole i) : SV_Target
{
    float3 c = one.SampleLevel(edge, i.uv, 0).rgb * 0.25;
    [unroll] for (uint k = 0; k < 4; k++) c += one.SampleLevel(edge, i.uv + (float2(k & 1, k >> 1) * 2 - 1) * texel, 0).rgb * 0.1875;
    // a single pixel as bright as the sun would flicker
    if (amount > 0) c = lerp(two.SampleLevel(edge, i.uv, 0).rgb, one.SampleLevel(edge, i.uv, 0).rgb, mix_);
    return float4(min(c, 200), 1);
}
float4 UpP(Whole i) : SV_Target
{
    float3 c = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
            c += one.SampleLevel(edge, i.uv + float2(x, y) * texel, 0).rgb * (2 - abs(x)) * (2 - abs(y)) / 16;
    return float4(c, 1);
}

// ---------- how bright a room is: the eye gets used to it ----------
float MeterP(Whole i) : SV_Target
{
    float sum = 0;
    [unroll] for (uint k = 0; k < 64; k++) sum += log(max(Bright(one.SampleLevel(edge, (float2(k % 8, k / 8) + 0.5) / 8, 0).rgb), 1e-4));
    float want = indoors > 0 ? clamp(0.75 * pow(0.17 / exp(sum / 64), 0.75), 0.4, 9) : exposure;
    float had = meter.Load(int3(0, 0, 0));
    return had > 0 && amount < 1 ? had * pow(want / had, amount) : want;
}

// ---------- as a screen shows it: AgX (T. Sobotka), as Blender does, by the fit of B. Wrensch ----------
float3 Film(float3 c)
{
    c = mul(float3x3(0.842479062253094, 0.0784335999999992, 0.0792237451477643, 0.0423282422610123, 0.878468636469772, 0.0791661274605434, 0.0423756549057051, 0.0784336, 0.879142973793104), max(c, 0));
    c = saturate((log2(max(c, 1e-10)) + 12.47393) / (12.47393 + 4.026069));
    float3 c2 = c * c, c4 = c2 * c2;
    c = 15.5 * c4 * c2 - 40.14 * c4 * c + 31.96 * c4 - 6.868 * c2 * c + 0.4298 * c2 + 0.1191 * c - 0.00232;
    // a little more contrast and colour than plain: the look Blender calls medium high contrast
    c = pow(max(c, 0), 1.42);
    float grey = Bright(c);
    c = max(grey + (c - grey) * 1.4, 0);
    c = mul(float3x3(1.19687900512017, -0.0980208811401368, -0.0990297440797205, -0.0528968517574562, 1.15190312990417, -0.0989611768448433, -0.0529716355144438, -0.0980434501171241, 1.15107367264116), c);
    return saturate(c);
}
float3 Screen(float3 c) { return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(abs(c), 1 / 2.4) - 0.055; }
float4 ShowP(Whole i) : SV_Target
{
    float4 c = lerp(one.SampleLevel(edge, i.uv, 0), two.SampleLevel(edge, i.uv, 0), mix_);
    if (amount > 0) c.rgb = lerp(c.rgb, spill.SampleLevel(edge, i.uv, 0).rgb, amount);
    float used = meter.Load(int3(0, 0, 0));
    float3 seen = Film(c.rgb * (used > 0 ? used : exposure) * 1.45);
    seen = lerp(plain.rgb, seen, plain.a > 0 ? saturate(c.a) : 1);
    float4 tools = over.SampleLevel(edge, i.uv, 0);
    // the tools' colours were laid over each other as much as they cover
    if (tools.a > 0) seen = lerp(seen, Screen(saturate(tools.rgb / tools.a)), tools.a);
    // so that the sky has no steps
    return float4(seen + (Dots(i.at.xy) - 0.5) / 255, 1);
}
";
}
