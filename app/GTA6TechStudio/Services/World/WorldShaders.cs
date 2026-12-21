namespace GTA6TechStudio.Services.World;

/// <summary>The shaders of the map view. Positions go to the GPU as they are in the world, and lose the camera's there.</summary>
internal static class WorldShaders
{
    public const string Source = @"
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
    float3 horizon; float spare1;
    float3 skyFill; float spare2;      // the light from the sky above, and from the ground below
    float3 groundFill; float spare3;
    row_major float4x4 shadow;         // from what is relative to the eye to the sun's map
    float4 shadowInfo;                 // x: on; y: a texel of the map; z: how much nearer a surface may be and still lit
};
cbuffer Draw : register(b1) { float4 tint; float cut; float lit; float2 spare; };
Texture2D picture : register(t0);
Texture2D<float> sunMap : register(t1);
SamplerState smooth : register(s0);
SamplerComparisonState compare : register(s1);

// how much of the sun reaches a point (1: all), from the sun's map: nine looks, softened, and faded out towards its edge
float Sunlit(float3 rel, float3 n)
{
    if (shadowInfo.x <= 0) return 1;
    float4 s = mul(float4(rel + n * (0.04 + length(rel) * 0.0004), 1), shadow);
    float edge = max(abs(s.x), abs(s.y));
    if (edge >= 1 || s.z >= 1) return 1;
    float2 uv = s.xy * float2(0.5, -0.5) + 0.5;
    float lit = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
            lit += sunMap.SampleCmpLevelZero(compare, uv + float2(x, y) * shadowInfo.y, s.z - shadowInfo.z);
    return lerp(lit / 9, 1, saturate((edge - 0.85) / 0.15));
}

// a film's response (ACES, fitted by K. Narkowicz): what is bright keeps its colour, highlights roll off
float3 Film(float3 c) { c *= exposure; return saturate(c * (2.51 * c + 0.03) / (c * (2.43 * c + 0.59) + 0.14)); }

// the haze looked through towards d: the horizon's colour, lit up towards the sun
float3 Haze(float3 d)
{
    float2 flat = d.xz / max(length(d.xz), 1e-4);
    float toward = saturate(dot(flat, normalize(sun.xz + 1e-4)));
    return horizon + sunLight * pow(toward, 6) * 0.12 * saturate(1 - abs(sun.y) * 2.5) + sunLight * pow(toward, 24) * 0.05;
}

float3 SkyOf(float3 d)
{
    float up = saturate(d.y);
    float3 c = d.y >= 0 ? lerp(Haze(d), zenith, pow(up, 0.5)) : Haze(d) * (0.8 + 0.2 * saturate(1 + d.y * 5));
    float s = saturate(dot(d, sun));
    c += sunLight * (pow(s, 12) * 0.05 + pow(s, 200) * 0.6) * (1 - night * 0.8);
    // the disc: the sun's half a degree, the moon's a little less bright
    c += sunLight * smoothstep(0.99985, 0.99992, s) * (night > 0.5 ? 1.5 : 20);
    return c;
}

float3 Misty(float3 colour, float3 rel)
{
    float away = length(rel);
    return lerp(Haze(rel / max(away, 1e-4)), colour, exp(-pow(away * fog, 1.3)));
}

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
float4 SkyP(SkyOut i) : SV_Target
{
    float4 p = mul(float4(i.screen, 1, 1), back);
    return float4(Film(SkyOf(normalize(p.xyz / p.w))), 1);
}

// ---------- models ----------
struct Corner { float3 at : POSITION; float4 normal : NORMAL; float2 uv : TEXCOORD; float4 colour : COLOR;
    float4 a : PLACE0; float4 b : PLACE1; float4 c : PLACE2; float4 d : PLACE3; };
struct Out { float4 at : SV_Position; float3 normal : NORMAL; float2 uv : TEXCOORD0; float4 colour : COLOR; float3 rel : TEXCOORD1; };

Out ModelV(Corner i)
{
    Out o;
    float3 rel = i.at.x * i.a.xyz + i.at.y * i.b.xyz + i.at.z * i.c.xyz + (i.d.xyz - eye);
    o.at = mul(float4(rel, 1), view);
    o.rel = rel;
    float3 n = i.normal.xyz;
    o.normal = n.x * i.a.xyz / max(dot(i.a.xyz, i.a.xyz), 1e-9) + n.y * i.b.xyz / max(dot(i.b.xyz, i.b.xyz), 1e-9) + n.z * i.c.xyz / max(dot(i.c.xyz, i.c.xyz), 1e-9);
    o.uv = i.uv;
    o.colour = float4(pow(abs(i.colour.rgb), 2.2), i.colour.a);
    return o;
}

float4 ModelP(Out i, bool front : SV_IsFrontFace) : SV_Target
{
    float4 c = picture.Sample(smooth, i.uv) * i.colour * float4(tint.rgb, 1);
    if (cut > 0) clip(c.a - cut);
    float3 n = normalize(i.normal + 1e-6);
    if (dot(n, i.rel) > 0) n = -n;
    float3 around = lerp(groundFill, skyFill, n.y * 0.5 + 0.5);
    float direct = saturate(dot(n, sun));
    float3 light = around + sunLight * direct * (direct > 0 ? Sunlit(i.rel, n) : 1);
    return float4(Film(Misty(c.rgb * light, i.rel)), cut < 0 ? saturate(c.a * 0.6 + 0.1) : 1);
}

// the sun's map: how far from the sun the nearest surface is; what a cut-out leaves out lets the light through
struct ShadowOut { float4 at : SV_Position; float2 uv : TEXCOORD0; float alpha : TEXCOORD1; };
ShadowOut ShadowV(Corner i)
{
    ShadowOut o;
    float3 rel = i.at.x * i.a.xyz + i.at.y * i.b.xyz + i.at.z * i.c.xyz + (i.d.xyz - eye);
    o.at = mul(float4(rel, 1), shadow);
    o.uv = i.uv;
    o.alpha = i.colour.a;
    return o;
}
void ShadowP(ShadowOut i)
{
    if (cut > 0) clip(picture.Sample(smooth, i.uv).a * i.alpha - cut);
}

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
float4 SeaP(SeaOut i) : SV_Target
{
    float away = length(i.rel);
    float3 look = i.rel / away;
    float2 at = i.rel.xz + eye.xz;
    float fade = 1 / (1 + away * away / 40000);
    float2 g = 0.05 * fade * (cos(dot(at, float2(0.18, 0.06))) * float2(1, 0.3) + cos(dot(at, float2(0.21, -0.35))) * float2(0.6, -1) + cos(dot(at, float2(-0.2, 0.7))) * float2(-0.4, 1));
    float3 n = normalize(float3(-g.x, 1, -g.y));
    float f = 0.03 + 0.97 * pow(1 - saturate(abs(dot(n, look))), 5);
    float3 r = reflect(look, n);
    float3 c = lerp(float3(0.02, 0.10, 0.13) * (skyFill + sunLight * saturate(sun.y)), SkyOf(float3(r.x, abs(r.y), r.z)), f) + sunLight * pow(saturate(dot(r, sun)), 200) * 0.8;
    return float4(Film(Misty(c, i.rel)), 0.9);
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
    o.colour = float4(pow(c, 2.2), 1) * (away > 3000 ? saturate(1.5 - away / 6000) : 1) * lamps;
    return o;
}
float4 LampP(Flat i) : SV_Target
{
    float r = dot(i.across, i.across);
    return float4(i.colour.rgb * (pow(saturate(1 - r), 3) + 2 * saturate(1 - r * 12)), 0);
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
}
