namespace GTA6TechStudio.Services.Render;

/// <summary>
/// The shaders of the rendered view of a car (<see cref="CarRenderer"/>). All of it is in the workshop's space: the floor at 0, the car in the middle.
/// What becomes of the light that is drawn is up to the map's <see cref="World.WorldShaders.Finish"/>.
/// </summary>
internal static class CarShaders
{
    public const string Source = @"
cbuffer Scene : register(b0)
{
    row_major float4x4 view;
    float3 eye; float turn;             // turn: changes with each picture of a camera at rest, 0 while it moves
    row_major float3x4 keep;            // what is on this side of three planes is drawn
    float3 roomMin; float mirrored;     // 1: the floor's mirror picture is there
    float3 roomMax; float around;       // 1: the picture of the room all around is there
    float3 from; float tubes;           // where that was taken; how bright the ceiling's tubes are drawn
    float2 pixel; float inMirror; float spare;
    float4 lampAt[4];                   // the light of the tubes, as four lamps; w: how much a texel of its shadow covers
    float4 lampColour;
    row_major float4x4 lampView[4];
    float4 spotAt[8];                   // small lights without shadows; w: how far they reach
    float4 spotColour[8];
};
cbuffer Thing : register(b1)
{
    row_major float4x4 place;
    float4 colour; float3 glow; float rough;
    float metal, coat, bumps; uint flags;
};
static const uint Picture = 1, Bumped = 2, BothSides = 4, Glass = 8, Floor = 16, Tube = 32, Unlit = 64, Laid = 128, Cut = 256, Tinted = 512, Once = 1024;
static const float Pi = 3.14159265;

Texture2D pic : register(t0);
Texture2D bump : register(t1);
TextureCube room : register(t2);        // what a mirror sees of the room, rougher from level to level
TextureCube fill : register(t3);        // the light that comes back from the room, without the tubes
Texture2D below : register(t4);         // the floor's mirror
Texture2D belowMore : register(t5);     // a: how high over the floor what it shows is, in 4 metres
Texture2DArray<float> shades : register(t6);
TextureCube raw : register(t7);
SamplerState smooth : register(s0);
SamplerComparisonState compare : register(s1);
SamplerState edge : register(s2);

float Bright(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
float2 Octahedral(float3 n)
{
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    return n.z >= 0 ? n.xy : (1 - abs(n.yx)) * (n.xy >= 0 ? 1 : -1);
}
float Dots(float2 at, float step) { return frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715))) + turn * step); }
float Hash(float2 p) { return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453); }
float Noise(float2 p)
{
    float2 i = floor(p), f = frac(p); f = f * f * (3 - 2 * f);
    return lerp(lerp(Hash(i), Hash(i + float2(1, 0)), f.x), lerp(Hash(i + float2(0, 1)), Hash(i + 1), f.x), f.y);
}

struct Corner { float3 at : POSITION; float3 normal : NORMAL; float2 uv : TEXCOORD; float4 tint : COLOR; };
struct Out { float4 at : SV_Position; float3 p : TEXCOORD0; float3 normal : NORMAL; float2 uv : TEXCOORD1; float4 tint : COLOR; float3 cut : SV_ClipDistance0; };
Out ThingV(Corner i)
{
    Out o;
    float3 p = mul(float4(i.at, 1), place).xyz;
    o.p = p;
    // as the surface turns, however the thing is stretched
    float3 a = place[0].xyz, b = place[1].xyz, c = place[2].xyz;
    float side = dot(a, cross(b, c)) < 0 ? -1 : 1;
    o.normal = (i.normal.x * cross(b, c) + i.normal.y * cross(c, a) + i.normal.z * cross(a, b)) * side;
    o.uv = i.uv;
    o.tint = float4(pow(abs(i.tint.rgb), 2.2), i.tint.a);
    o.at = mul(float4(p, 1), view);
    o.cut = mul(keep, float4(p, 1));
    return o;
}
float4 ShadeV(float3 at : POSITION) : SV_Position { return mul(mul(float4(at, 1), place), view); }

float3 Fresnel(float3 f0, float c) { float k = 1 - saturate(c), k2 = k * k; return f0 + (1 - f0) * k2 * k2 * k; }
float3 Mirrored(float3 f0, float r_, float nv)
{
    float4 r = r_ * float4(-1, -0.0275, -0.572, 0.022) + float4(1, 0.0425, 1.04, -0.04);
    float a = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a + r.zw;
    return f0 * ab.x + ab.y;
}

// What is seen from p towards d, as a surface as rough as this shows it: the room's walls stand where they are.
float3 Around(float3 p, float3 d, float r_)
{
    if (around <= 0) return 0.02;
    float3 inv = 1 / (abs(d) < 1e-5 ? 1e-5 : d), far = max((roomMax - p) * inv, (roomMin - p) * inv);
    float3 way = all(p > roomMin) && all(p < roomMax) ? p + d * min(far.x, min(far.y, far.z)) - from : d;
    // as fine as the picture has room for it: thin tubes on a curved wing would break up
    // a little finer than that: a view at rest is many pictures, each a little aside
    float level = max(r_ * 7, room.CalculateLevelOfDetailUnclamped(edge, way) - 1.6);
    return room.SampleLevel(edge, way, level).rgb;
}

// How much of one lamp reaches a point.
float Lit(uint k, float3 p, float3 n)
{
    float3 to = lampAt[k].xyz - p;
    float4 s = mul(float4(p + n * (0.006 + lampAt[k].w * length(to)), 1), lampView[k]);
    if (s.w <= 0) return 1;
    s.xyz /= s.w;
    if (max(abs(s.x), abs(s.y)) > 0.99) return 1;
    float2 uv = s.xy * float2(0.5, -0.5) + 0.5;
    const float texel = 1.0 / 1536;
    float z = s.z + 0.00025;
    // each picture of a camera at rest has its lamps elsewhere: together they make the soft shadow
    if (turn > 0) return shades.SampleCmpLevelZero(compare, float3(uv, k), z);
    float lit = 0;
    [unroll] for (int y = 0; y < 4; y++)
        [unroll] for (int x = 0; x < 4; x++) lit += shades.SampleCmpLevelZero(compare, float3(uv + (float2(x, y) - 1.5) * texel * 5.5, k), z);
    return lit / 16;
}

float3 Turned(float3 n, float3 p, float2 uv, float2 b)
{
    float3 x = ddx(p), y = ddy(p);
    float2 ux = ddx(uv), uy = ddy(uv);
    float3 yn = cross(y, n), nx = cross(n, x);
    float3 t = yn * ux.x + nx * uy.x, d = yn * ux.y + nx * uy.y;
    float most = max(dot(t, t), dot(d, d));
    if (most < 1e-24) return n;
    float side = dot(cross(x, y), n) < 0 ? -1 : 1;
    b *= side / sqrt(most);
    return normalize(t * b.x + d * b.y + n);
}

struct Drawn { float4 light : SV_Target0; float4 more : SV_Target1; };

Drawn ThingP(Out i, bool front : SV_IsFrontFace)
{
    float3 v = eye - i.p;
    float away = length(v);
    v /= max(away, 1e-5);
    float4 c = (flags & Tinted) ? i.tint : colour;
    if (flags & Picture) c *= pic.SampleBias(smooth, i.uv, turn > 0 ? -0.7 : 0);
    if ((flags & Once) && any(i.uv != saturate(i.uv))) c.a = 0;
    if (flags & Cut) clip(c.a - 0.4);
    Drawn o;
    float3 n = normalize(i.normal + 1e-7);
    float over = saturate(i.p.y / 4);
    if (flags & (Unlit | Tube))
    {
        float3 l = (flags & Tube) ? glow * tubes : c.rgb * glow;
        // a flame's picture is made to be laid over what a screen shows: here light is laid over light
        float a = (flags & Laid) ? pow(saturate(c.a), 2.2) : 1;
        o.light = float4(l * a, a);
        o.more = float4(Octahedral(n) * 0.5 + 0.5, 0, inMirror > 0 ? over : 1);
        return o;
    }
    if ((flags & BothSides) && dot(n, v) < 0) n = -n;
    float3 smoothN = n;
    float r = rough;
    float3 base = c.rgb;
    if (flags & Bumped)
    {
        float2 b = bump.Sample(smooth, i.uv).xy * 2 - 1;
        b = abs(b) < 0.012 ? 0 : b;
        b.y = -b.y;
        if (dot(b, b) > 0) n = Turned(n, i.p, i.uv, b * bumps / max(sqrt(saturate(1 - dot(b, b))), 0.25));
    }
    if (flags & Floor)
    {
        // a polished floor that has been walked on
        float wear = Noise(i.p.xz * 0.9) * 0.6 + Noise(i.p.xz * 3.7 + 9) * 0.3 + Noise(i.p.xz * 17) * 0.1;
        base *= 0.75 + 0.5 * wear;
        r = lerp(0.05, 0.15, wear * wear);
    }
    float facing = dot(n, v);
    if (facing < 0.02) n = normalize(n + v * (0.02 - facing));
    float3 nx = ddx(n), ny = ddy(n);
    float spread = min(0.5 * (dot(nx, nx) + dot(ny, ny)), 0.18);
    r = sqrt(sqrt(saturate(pow(max(r, 0.045), 4) + spread)));
    float nv = max(dot(n, v), 1e-3);
    // under a coat of lacquer the paint itself hardly mirrors
    float3 f0 = lerp(0.04 * (1 - coat * 0.85), base, metal), body = base * (1 - metal);

    // straight light: the tubes', spread over four places, and the small lamps'
    float3 light = 0;
    float open = 0;
    [unroll] for (uint k = 0; k < 4; k++)
    {
        float3 to = lampAt[k].xyz - i.p;
        float d2 = max(dot(to, to), 0.3);
        float3 way = to / sqrt(d2);
        float nl = dot(n, way), lit = Lit(k, i.p, smoothN);
        open += lit * 0.25;
        if (nl > 0) light += lampColour.rgb * nl * saturate(way.y * 1.3) * lit / d2;
    }
    [loop] for (uint j = 0; j < 8; j++)
    {
        if (spotAt[j].w <= 0) break;
        float3 to = spotAt[j].xyz - i.p;
        float d2 = max(dot(to, to), 0.02), d = sqrt(d2);
        if (d > spotAt[j].w) continue;
        float end = saturate(1 - pow(d / spotAt[j].w, 4));
        light += spotColour[j].rgb * saturate(dot(n, to / d) * 0.85 + 0.15) * end * end / d2;
    }
    // where the lamps don't reach, as in the car, little of the room's own light does
    float shut = lerp(0.3, 1, saturate(open * 1.4 + saturate(-n.y) * 0.3));
    float3 back = around > 0 ? fill.SampleLevel(edge, n, 0).rgb : 0.05;
    float3 soft = back * body * shut;

    float3 mirror = Mirrored(f0, r, nv), way = reflect(-v, n);
    // nor does a mirror in there show the ceiling
    float shows = lerp(lerp(0.12, 1, saturate(open * 1.5)), 1, saturate(-way.y * 2));
    float3 seen = Around(i.p + n * 0.01, way, r) * shows;
    if ((flags & Floor) && mirrored > 0)
    {
        float2 uv = i.at.xy * pixel;
        float high = belowMore.SampleLevel(edge, uv, 1).a * 4;
        float wide = saturate(r * 4) * (0.35 + high * 0.6) * saturate(6 / away);
        float2 off = (float2(Noise(i.p.xz * 23), Noise(i.p.xz * 23 + 40)) - 0.5) * 0.002;
        float3 sum = 0;
        float angle = Dots(i.at.xy, 0.618) * 2 * Pi;
        [unroll] for (uint q = 0; q < 6; q++)
        {
            float2 at; sincos(angle + q * 2.39996, at.y, at.x);
            sum += min(below.SampleLevel(edge, uv + off + at * sqrt((q + 0.5) / 6) * wide * float2(pixel.x / pixel.y, 1.7) * 0.006, wide * 1.3).rgb, 30);
        }
        seen = sum / 6;
        // resin has a skin that mirrors more than the stone in it
        mirror = max(mirror, 0.07 + 0.93 * pow(1 - nv, 5) * (1 - r));
    }
    float3 all_ = soft + seen * mirror, sum2 = light * body + all_;
    if (metal > 0 || r < 0.6)
    {
        // the small lamps' glints; the tubes are in the room's picture
        [loop] for (uint g = 0; g < 8; g++)
        {
            if (spotAt[g].w <= 0) break;
            float3 to = spotAt[g].xyz - i.p; float d = length(to);
            if (d > spotAt[g].w) continue;
            float3 h = normalize(v + to / d);
            float a2 = pow(max(r, 0.4), 4), nh = saturate(dot(n, h)), q = nh * nh * (a2 - 1) + 1;
            sum2 += Fresnel(f0, dot(v, h)) * min(a2 / (q * q) * 0.25, 20) * spotColour[g].rgb * saturate(dot(n, to / d)) / (d * d) * saturate(1 - d / spotAt[g].w);
        }
    }
    if (coat > 0)
    {
        float cv = max(dot(smoothN, v), 1e-3);
        float f = coat * Fresnel(0.06, cv).x;
        float3 way2 = reflect(-v, smoothN);
        float3 cx = ddx(smoothN), cy = ddy(smoothN);
        float r2 = sqrt(sqrt(saturate(0.000002 + min(0.04 * (dot(cx, cx) + dot(cy, cy)), 0.1))));
        float3 top = Around(i.p + smoothN * 0.01, way2, min(r2, 0.5)) * lerp(lerp(0.12, 1, saturate(open * 1.5)), 1, saturate(-way2.y * 2));
        sum2 = sum2 * (1 - f) + top * f;
        all_ = all_ * (1 - f) + top * f;
    }
    sum2 += glow;
    float a = 1;
    if (flags & Glass)
    {
        float f = Fresnel(0.045, nv).x;
        a = saturate(c.a + f);
        // what the pane has of its own, and what it mirrors
        sum2 = (light * body * 0.5 + soft * 0.5) * c.a + seen * f + glow;
    }
    else if (flags & Laid) { a = saturate(c.a); sum2 *= a; }
    float share = saturate(Bright(all_) / max(Bright(sum2), 1e-5));
    o.light = float4(sum2, a);
    o.more = float4(Octahedral(smoothN) * 0.5 + 0.5, (flags & (Glass | Laid)) ? 0 : share * ((flags & Floor) ? 0.7 : 1), inMirror > 0 ? over : 1);
    return o;
}

// ---------- the room's pictures: one face of a cube at a time ----------
cbuffer Face : register(b2) { float3 ahead; float roughness; float3 right; float levels; float3 up; float size; };
struct Whole { float4 at : SV_Position; float2 q : TEXCOORD; };
Whole FaceV(uint k : SV_VertexID)
{
    Whole o;
    o.q = float2((k << 1) & 2, k & 2) * 2 - 1;
    o.at = float4(o.q, 0, 1);
    return o;
}
float Reversed(uint b)
{
    b = (b << 16) | (b >> 16); b = ((b & 0x55555555) << 1) | ((b & 0xAAAAAAAA) >> 1); b = ((b & 0x33333333) << 2) | ((b & 0xCCCCCCCC) >> 2);
    b = ((b & 0x0F0F0F0F) << 4) | ((b & 0xF0F0F0F0) >> 4); b = ((b & 0x00FF00FF) << 8) | ((b & 0xFF00FF00) >> 8);
    return b * 2.3283064365386963e-10;
}
float4 RougherP(Whole i) : SV_Target
{
    float3 n = normalize(ahead + right * i.q.x + up * i.q.y);
    if (roughness <= 0) return float4(min(raw.SampleLevel(edge, n, 1).rgb, 60), 1);
    float3 one = normalize(cross(abs(n.y) > 0.9 ? float3(1, 0, 0) : float3(0, 1, 0), n)), two = cross(n, one), sum = 0;
    float a = roughness * roughness, a2 = a * a, weight = 0;
    const uint Many = 96;
    [loop] for (uint k = 0; k < Many; k++)
    {
        float x = (k + 0.5) / Many, turned = Reversed(k) * 2 * Pi, ct = sqrt((1 - x) / (1 + (a2 - 1) * x)), st = sqrt(1 - ct * ct);
        float3 h = (one * cos(turned) + two * sin(turned)) * st + n * ct, l = 2 * dot(n, h) * h - n;
        float nl = dot(n, l);
        if (nl <= 0) continue;
        float q = ct * ct * (a2 - 1) + 1, much = a2 / (Pi * q * q) / 4;
        float level = 0.5 * log2(6 * size * size / (4 * Pi) / (Many * much + 1e-4)) + 1;
        sum += min(raw.SampleLevel(edge, l, max(level, 1)).rgb, 60) * nl;
        weight += nl;
    }
    return float4(sum / max(weight, 1e-4), 1);
}
float4 FillP(Whole i) : SV_Target
{
    float3 n = normalize(ahead + right * i.q.x + up * i.q.y);
    float3 one = normalize(cross(abs(n.y) > 0.9 ? float3(1, 0, 0) : float3(0, 1, 0), n)), two = cross(n, one), sum = 0;
    const uint Many = 256;
    [loop] for (uint k = 0; k < Many; k++)
    {
        float x = (k + 0.5) / Many, turned = Reversed(k) * 2 * Pi, st = sqrt(x);
        sum += raw.SampleLevel(edge, (one * cos(turned) + two * sin(turned)) * st + n * sqrt(1 - x), 5).rgb;
    }
    return float4(sum / Many, 1);
}

// ---------- sparks ----------
struct Spark { float3 a : POSITION0; float width : WIDTH; float3 b : POSITION1; float4 colour : COLOR; uint k : SV_VertexID; };
struct SparkOut { float4 at : SV_Position; float4 colour : COLOR; };
SparkOut SparkV(Spark i)
{
    static const float2 Corners[6] = { float2(0, -1), float2(1, -1), float2(1, 1), float2(0, -1), float2(1, 1), float2(0, 1) };
    float2 q = Corners[i.k];
    float4 a = mul(float4(i.a, 1), view), b = mul(float4(i.b, 1), view);
    float2 along = (b.xy / b.w - a.xy / a.w) / pixel;
    float l = length(along);
    along = l < 1e-5 ? float2(1, 0) : along / l;
    float4 at = q.x < 0.5 ? a : b;
    at.xy += float2(-along.y, along.x) * q.y * i.width * pixel * at.w;
    SparkOut o;
    o.at = a.w < 0.05 || b.w < 0.05 ? float4(5, 5, 0, 1) : at;
    o.colour = i.colour;
    return o;
}
Drawn SparkP(SparkOut i) { Drawn o; o.light = float4(pow(abs(i.colour.rgb), 2.2) * 14, 1); o.more = float4(0.5, 0.5, 0, 1); return o; }
";
}
