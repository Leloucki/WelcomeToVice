// A world of voxels around the eye that holds the light surfaces send out, kept from
// what the picture shows, and the title's rays answered by it.
#define RS "RootFlags(0), RootConstants(num32BitConstants=32, b0), UAV(u0), UAV(u1), UAV(u2), UAV(u3), UAV(u4), UAV(u5), UAV(u6), UAV(u7), " \
    "DescriptorTable(SRV(t0, space=1, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), SRV(t0, space=2, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), " \
    "SRV(t0, space=3, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), SRV(t0, space=4, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), SRV(t0, space=5, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), CBV(b0, space=1, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), " \
    "UAV(u0, space=1, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), UAV(u0, space=2, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), " \
    "UAV(u0, space=3, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), UAV(u0, space=4, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), UAV(u0, space=5, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE), UAV(u0, space=6, numDescriptors=unbounded, offset=0, flags=DESCRIPTORS_VOLATILE | DATA_VOLATILE))"

cbuffer Set : register(b0) {
    uint i_view; uint i_cam; uint i_depth; uint i_exposure;     // 0: places in the heap
    uint i_rays; uint i_heads; uint i_counts; uint i_ids;       // 4
    uint i_offsets; uint i_items; uint i_list; uint i_dist;     // 8
    uint i_out; uint i_room; uint i_aux; uint frame;            // 12
    uint width; uint height; uint z_word; uint tick;            // 16: of the half-size picture; the title's root word; counter
    float bounce; float least; float bias; uint show;           // 20
    uint level; uint probes; uint eye_at; float unseen;         // 24: where the eye is in the title's constants
    float dim; uint dumping; uint i_inst; uint i_ent;           // 28
};

// Bricks of 4x4x4 voxels: a bit a voxel (two words a brick); from SUPERS on a bit a
// brick, two words for 4x4x4 bricks; from KNOWN on the same of those seen to hold air.
RWByteAddressBuffer bits : register(u0);
// A word a voxel: the light it sends out (a logarithm of its sum, two shares), which way
// it faces, and (the top five bits) how much of it is solid, as far as the picture tells.
RWByteAddressBuffer lit : register(u1);
// What the passes hand on (see below).
RWByteAddressBuffer st : register(u2);
// A word a ray: the frame it was one the title's structures did not answer.
RWByteAddressBuffer marks : register(u3);
// The scene's depth as of this frame, half size, and the least of it in tiles.
RWByteAddressBuffer seen : register(u4);
// Counts, and where the processor reads them.
RWByteAddressBuffer stats : register(u5);
RWByteAddressBuffer told : register(u6);
// The rays of a frame, for a look at them outside (diagnostics).
RWByteAddressBuffer dump : register(u7);

Buffer<uint> tb[] : register(t0, space1);
ByteAddressBuffer rb[] : register(t0, space2);
Texture2D<float4> t2[] : register(t0, space3);
Texture2D<uint2> t2u[] : register(t0, space4);
Texture3D<float4> t3[] : register(t0, space5);
struct Cam { float4 v[214]; };
ConstantBuffer<Cam> cb[] : register(b0, space1);
RWBuffer<float> uf[] : register(u0, space1);
RWBuffer<uint> uu[] : register(u0, space2);
RWTexture2D<float3> u3[] : register(u0, space3);
RWTexture2D<uint> u2u[] : register(u0, space4);
RWTexture3D<float4> u4v[] : register(u0, space5);
RWTexture3D<float3> u3v[] : register(u0, space6);

#define N 6
#define S0 0.125
#define SUPERS (N * 32768 * 8)
#define KNOWN (SUPERS + N * 512 * 8)
// And of those where the picture last showed something outdoors (by the title's marks).
#define OUTDOORS (KNOWN + N * 512 * 8)
static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

// Of `st`: 0 + 16 c: where cascade c begins (bricks; w: SET once it is).
// 128: the eye (xyz), 144: C, W, width, height of the whole picture, 160, 176, 192: the
// rows of the directions (x, y: the picture's axes, z: the middle). 208: exposure.
#define ST_EYE 128
#define ST_LENS 144
#define ST_ROWS 160
#define ST_TURN 172
#define SET 0x564f5831
// Frames to wait yet before what the picture shows is told from where (after a jump the
// walls of a room come last), and where the eye was in the frame before.
#define ST_HOLD 96
#define ST_WAS 100
// The probes and those in rooms as of the last frame, and the share of these.
#define ST_PROBES 224
#define ST_INSIDE 232
// The title's factor of light as of the last rays; the sky by direction (16x16, equal
// area): sums this frame (three and a count), what they come to (three and whether any).
#define ST_SCALE 236
#define ST_SKY_MEAN 240
#define ST_SIZE 256
// Of the rays in rooms that found something, the share that found it outdoors or got out.
#define ST_OPEN 264
// The sky's change since the voxels' light was last brought up to it, and the steps of
// its code to shift that light by.
#define ST_DRIFT 284
#define ST_SHIFT 288
// By room (its number's low byte): the number, rays that found what is outdoors and all
// that found something in this frame, and the share of those (of the last seconds).
#define ST_ROOMS 12288
// The colour of the light rays in rooms find, its luma 1; and how bright it is.
#define ST_TINT 272
#define ST_FOUND 292
#define ST_MEANS 512
#define ST_SUMS 1024
#define ST_SKY 8192

float size_of(uint c) { return S0 * float(1u << c); }
int3 origin(uint c) { return asint(st.Load3(c * 16)); }

uint brick_at(uint c, uint3 slot) { return c * 32768 + ((slot.z << 10) | (slot.y << 5) | slot.x); }

bool bad(float3 c) { return any((asuint(c) & 0x7f800000u) == 0x7f800000u); }
uint enc(float3 c, uint face, float noise) {
    c = bad(c) ? float3(0, 0, 0) : max(c, 0.0);
    float s = c.r + c.g + c.b;
    float l = saturate((log2(max(s, 1e-9)) + 16.0) / 36.0);
    uint L = s < 1.6e-5 ? 0 : 1 + min(uint(l * 1021.0 + noise), 1022u);
    float2 shares = c.rb / max(s, 1e-9);
    return L | (uint(shares.x * 127.0 + 0.5) << 10) | (uint(shares.y * 127.0 + 0.5) << 17) | (face << 24);
}
float3 dec(uint w) {
    uint L = w & 1023;
    float s = L == 0 ? 0.0 : exp2((float(L) - 0.5) / 1021.0 * 36.0 - 16.0);
    float r = float((w >> 10) & 127) / 127.0, b = float((w >> 17) & 127) / 127.0;
    return float3(r, max(1.0 - r - b, 0.0), b) * s;
}
float3 face_of(uint w) {
    uint f = (w >> 24) & 7;
    float s = (f & 1) ? -1.0 : 1.0;
    return (f >> 1) == 0 ? float3(s, 0, 0) : (f >> 1) == 1 ? float3(0, s, 0) : float3(0, 0, s);
}
uint facing(float3 n) {
    float3 a = abs(n);
    uint f = n.z < 0 ? 5 : 4;
    if (a.x >= a.y && a.x >= a.z) f = n.x < 0 ? 1 : 0;
    else if (a.y >= a.z) f = n.y < 0 ? 3 : 2;
    return f;
}
// How much of what goes through a voxel it stops: a wall is at most half air in the
// voxels it goes through, a railing or leaves are more.
float stops(uint word) { return saturate((float(word >> 27) / 31.0 - 0.2) / 0.3); }

float3 unpack9(uint v) {
    return float3(v & 511, (v >> 9) & 511, (v >> 18) & 511) * exp2(float(v >> 27) - 24.0);
}
uint pack9(float3 c) {
    c = bad(c) ? float3(0, 0, 0) : clamp(c, 0.0, 65408.0);
    float top = max(c.r, max(c.g, c.b));
    int e = clamp(int(floor(log2(max(top, 1e-9)))) + 16, 0, 31);
    float scale = exp2(float(24 - e));
    if (top * scale >= 511.5) { e = min(e + 1, 31); scale = exp2(float(24 - e)); }
    uint3 m = min(uint3(c * scale + 0.5), 511u);
    return m.r | (m.g << 9) | (m.b << 18) | (uint(e) << 27);
}
uint hash(uint x) {
    x ^= x >> 16; x *= 0x7feb352du; x ^= x >> 15; x *= 0x846ca68bu; x ^= x >> 16;
    return x;
}
float rnd(uint x) { return float(hash(x) & 0xffffff) / 16777216.0; }

// The title's equal-area octahedron: two 13-bit numbers.
float3 ray_dir(uint r) {
    float u = float(r & 8191) * (2.0 / 8191.0) - 1.0;
    float v = float((r >> 13) & 8191) * (2.0 / 8191.0) - 1.0;
    float d = 1.0 - abs(u) - abs(v);
    float w = 1.0 - abs(d);
    float phi = w <= 0.0 ? 0.0 : ((abs(v) - abs(u)) / w + 1.0) * 0.785398163;
    float f = w * sqrt(max(2.0 - w * w, 0.0));
    return float3(cos(phi) * f * (u < 0 ? -1.0 : 1.0), sin(phi) * f * (v < 0 ? -1.0 : 1.0), (1.0 - w * w) * (d < 0 ? -1.0 : 1.0));
}

// Of the equal-area octahedron, the cell a direction is in.
uint sky_cell(float3 d) {
    float3 a = abs(d);
    float w = sqrt(max(1.0 - a.z, 0.0));
    float phi = atan2(min(a.x, a.y), max(a.x, a.y)) * 0.636619772;
    phi = a.y > a.x ? 1.0 - phi : phi;
    float2 uv = float2(w - phi * w, phi * w);
    if (d.z < 0.0) uv = 1.0 - uv.yx;
    uv = float2(d.x < 0.0 ? -uv.x : uv.x, d.y < 0.0 ? -uv.y : uv.y);
    uint2 c = min(uint2((uv * 0.5 + 0.5) * 16.0), 15u);
    return c.y * 16 + c.x;
}
float3 sky(float3 d) {
    float4 s = asfloat(st.Load4(ST_SKY + sky_cell(d) * 16));
    return s.w > 0.0 ? s.rgb : asfloat(st.Load3(ST_SKY_MEAN));
}

struct View { float3 a; float3 b; float3 c; float C; float W; float2 inv; };
// The title's 288 bytes of a view: depth, then what a direction is of the picture's axes.
View view_of(ByteAddressBuffer v) {
    View o;
    o.C = asfloat(v.Load(8));
    o.W = asfloat(v.Load(12));
    float3 x = asfloat(v.Load3(16)), y = asfloat(v.Load3(28)), z = asfloat(v.Load3(40));
    o.a = float3(x.x, y.x, z.x);
    o.b = float3(x.y, y.y, z.y);
    o.c = float3(x.z, y.z, z.z);
    o.inv = asfloat(v.Load2(76));
    return o;
}
float3 toward(View v, float2 pixel) {
    float2 ndc = float2(pixel.x * v.inv.x * 2.0 - 1.0, 1.0 - pixel.y * v.inv.y * 2.0);
    return v.a * ndc.x + v.b * ndc.y + v.c;
}

struct Found { float t; uint word; uint cascade; uint kind; float dark; bool outdoors; };
// kind: 0 nothing (it left the voxels), 1 a voxel, 2 out of steps. `dark`: metres it went
// through what was never seen, if asked (`ask`); and whether what it met is outdoors.
Found walk(float3 eye, float3 rel, float3 d, float t0, float far, bool ask, uint seed) {
    Found f;
    f.t = far; f.word = 0; f.cascade = 0; f.kind = 0; f.dark = 0.0; f.outdoors = false;
    float3 sd = float3(d.x < 0 ? -1.0 : 1.0, d.y < 0 ? -1.0 : 1.0, d.z < 0 ? -1.0 : 1.0);
    float3 inv = sd / max(abs(d), 1e-6);
    float3 up = step(0.0, sd);
    float t = t0;
    uint c = 0;
    float s = S0;
    int3 o = origin(0) * 4;
    float3 base = (eye / s - float3(o)) + rel / s;
    [loop] for (uint i = 0; i < 128; i++) {
        float3 p = base + d * (t / s);
        if (any(p < 0.0) || any(p >= 128.0)) {
            c++;
            if (c >= N) return f;
            s = size_of(c);
            o = origin(c) * 4;
            base = (eye / s - float3(o)) + rel / s;
            continue;
        }
        int3 wv = int3(p) + o;
        uint3 sv = uint3(wv) & 127u;
        uint3 sb = sv >> 2;
        uint3 ss = sb >> 2;
        uint super = (c * 512 + ((ss.z << 6) | (ss.y << 3) | ss.x)) * 8;
        uint2 mask = bits.Load2(SUPERS + super);
        uint bi = ((sb.z & 3) << 4) | ((sb.y & 3) << 2) | (sb.x & 3);
        uint2 known = uint2(0xffffffff, 0xffffffff);
        if (ask) known = bits.Load2(KNOWN + super);
        bool known_here = ((((bi & 32) ? known.y : known.x) >> (bi & 31)) & 1) != 0;
        int shift = 4;
        // (Some of these bricks seen, some not: one by one.)
        if ((known.x | known.y) != 0 && (known.x & known.y) != 0xffffffff) shift = 2;
        if ((mask.x | mask.y) != 0) {
            shift = 2;
            if ((((bi & 32) ? mask.y : mask.x) >> (bi & 31)) & 1) {
                shift = 0;
                known_here = true;
                uint brick = brick_at(c, sb);
                uint2 w = bits.Load2(brick * 8);
                uint vi = ((sv.z & 3) << 4) | ((sv.y & 3) << 2) | (sv.x & 3);
                if ((((vi & 32) ? w.y : w.x) >> (vi & 31)) & 1) {
                    uint word = lit.Load((brick * 64 + vi) * 4);
                    if (rnd(seed + i * 7) < stops(word)) {
                        f.t = t;
                        f.word = word;
                        f.cascade = c;
                        f.kind = 1;
                        if (ask) {
                            uint2 out2 = bits.Load2(OUTDOORS + super);
                            f.outdoors = ((((bi & 32) ? out2.y : out2.x) >> (bi & 31)) & 1) != 0;
                        }
                        return f;
                    }
                }
            }
        }
        float3 lo = float3(((wv >> shift) << shift) - o);
        float3 te = (lo + up * float(1 << shift) - p) * inv;
        float stride = (max(min(te.x, min(te.y, te.z)), 0.0) + 2e-3) * s;
        if (!known_here) f.dark += stride;
        t += stride;
        if (t >= far) return f;
    }
    f.kind = 2;
    return f;
}

// The finest cascade that holds a point that far from the eye (with room to spare).
uint cascade_of(float3 rel) {
    float far = max(abs(rel.x), max(abs(rel.y), abs(rel.z)));
    uint c = 0;
    [loop] while (c < N && far > 58.0 * size_of(c)) c++;
    return c;
}

// What a ray that left the voxels brings to a place in a room: the sky as rays outdoors
// get it; by what was never seen (`dark` metres of it) a part of it, the more the room is
// known to open to the outside. (A room's windows are in its sides, over it is a ceiling,
// under it a floor; half of what comes of it has the colour of what was seen of the room.)
float3 beyond(float3 d, float dark, float open) {
    float3 light = sky(d);
    if (dark > unseen) {
        float3 tint = asfloat(st.Load3(ST_TINT));
        light = any(tint > 0.0) ? lerp(light, dot(light, LUMA) * tint, 0.5) : light;
        light *= least * lerp(0.3, 1.0, saturate(open * 15.0)) * (1.0 - 0.85 * smoothstep(0.1, 0.6, d.z) - 0.6 * smoothstep(0.1, 0.6, -d.z));
        // (And it is more of the same room: half of what its rays find on the whole, by night;
        // by day that came of the sky's light too, most of it.)
        float found = asfloat(st.Load(ST_FOUND)), day = 0.3 * dot(asfloat(st.Load3(ST_SKY_MEAN)), LUMA);
        light += tint * (0.5 * found * saturate(found / max(day, 1e-6)));
    }
    return light;
}
// The title's marks (its stencil) of what the picture shows there, as of the frame before
// (0: nothing), and how far it is along the view. `at`: of the half-size picture.
uint marks_of(uint2 at) {
    uint2 size = st.Load2(ST_SIZE);
    at = min(at, max(size, 1u) - 1);
    uint word = seen.Load((size.x * size.y * 2 + at.y * size.x + at.x) * 4);
    return size.x > 0 ? word >> 24 : 0;
}
float depth_of(uint2 at) {
    uint2 size = st.Load2(ST_SIZE);
    at = min(at, max(size, 1u) - 1);
    uint word = seen.Load((at.y * size.x + at.x) * 4);
    return size.x > 0 ? asfloat(word) : 1e7;
}

// Whether a ray and a voxel's word meet from its front.
bool front(float3 d, uint word) { return dot(d, face_of(word)) < 0.35; }

#ifdef KEEP
// After the title's program that resolves the diffuse light: the depth, as metres along
// the view, of one of each four pixels, which way the surface there faces, and the view.
float metres(View v, float d) {
    float den = v.W + 1.0 - d;
    float z = abs(den) < 1e-9 ? 1e7 : v.C / den;
    // (What is as far as the picture goes is the sky.)
    return z > 0.0 && z < 0.98 * abs(v.C / (v.W + 1.0)) ? z : 1e7;
}
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void keep(uint3 at : SV_DispatchThreadID) {
    View v = view_of(rb[i_view]);
    if (all(at == 0)) {
        st.Store4(ST_EYE, asuint(cb[i_cam].v[eye_at]));
        st.Store4(ST_LENS, uint4(asuint(v.C), asuint(v.W), asuint(v.inv.x), asuint(v.inv.y)));
        st.Store3(ST_ROWS, asuint(v.a));
        st.Store3(ST_ROWS + 16, asuint(v.b));
        st.Store3(ST_ROWS + 32, asuint(v.c));
        st.Store(ST_TURN, frame & 3);
        st.Store2(ST_SIZE, uint2(width, height));
    }
    if (at.x >= width || at.y >= height) return;
    int2 p = int2(at.xy) * 2 + int2(frame & 1, (frame >> 1) & 1);
    Texture2D<float4> depth = t2[i_depth];
    float z = metres(v, depth.Load(int3(p, 0)).x);
    uint i = at.y * width + at.x;
    seen.Store(i * 4, asuint(z));
    if (z > 1e6) { seen.Store((width * height * 2 + i) * 4, 0); return; }
    float3 c = toward(v, float2(p) + 0.5) * z;
    int2 last = int2(width, height) * 2 - 1;
    float zl = metres(v, depth.Load(int3(clamp(p + int2(-1, 0), 0, last), 0)).x), zr = metres(v, depth.Load(int3(clamp(p + int2(1, 0), 0, last), 0)).x);
    float zu = metres(v, depth.Load(int3(clamp(p + int2(0, -1), 0, last), 0)).x), zd = metres(v, depth.Load(int3(clamp(p + int2(0, 1), 0, last), 0)).x);
    float3 dx = abs(zl - z) < abs(zr - z) ? c - toward(v, float2(p) + float2(-0.5, 0.5)) * zl : toward(v, float2(p) + float2(1.5, 0.5)) * zr - c;
    float3 dy = abs(zu - z) < abs(zd - z) ? c - toward(v, float2(p) + float2(0.5, -0.5)) * zu : toward(v, float2(p) + float2(0.5, 1.5)) * zd - c;
    float3 n = cross(dx, dy);
    float len = length(n);
    n = len > 1e-12 ? n / len : -normalize(c);
    if (dot(n, c) > 0.0) n = -n;
    // 8 bits each, from -1 to 1 (never all 0); the top byte: the title's marks of what is
    // there (its stencil).
    uint3 q = uint3(round(n * 127.0 + 127.0));
    uint2 marks_there = t2u[i_aux].Load(int3(p, 0));
    seen.Store((width * height * 2 + i) * 4, q.x | (q.y << 8) | (q.z << 16) | (((marks_there.x | marks_there.y) & 255) << 24));
}
#endif

#if defined(TILES) || defined(WORLD)
// The least depth in tiles of 2, 4, .. 32 of the half-size picture, behind the depth.
uint2 tile_size(uint l) { return uint2((width + (1u << l) - 1) >> l, (height + (1u << l) - 1) >> l); }
uint tile_from(uint l) {
    uint at = 0;
    for (uint i = 0; i < l; i++) { uint2 s = tile_size(i); at += s.x * s.y; }
    return at;
}
#endif

#ifdef TILES
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void tiles(uint3 at : SV_DispatchThreadID) {
    uint2 s = tile_size(level), f = tile_size(level - 1);
    if (any(at.xy >= s)) return;
    uint from = tile_from(level - 1);
    float least = 1e7;
    for (uint k = 0; k < 4; k++) {
        uint2 q = min(at.xy * 2 + uint2(k & 1, k >> 1), f - 1);
        least = min(least, asfloat(seen.Load((from + q.y * f.x + q.x) * 4)));
    }
    seen.Store((tile_from(level) + at.y * s.x + at.x) * 4, asuint(least));
}
#endif

#ifdef WORLD
float3 eye_now() { return asfloat(st.Load3(ST_EYE)); }
int3 begins(float3 eye, uint c) { return int3(floor(eye / (size_of(c) * 4.0))) - 16; }

// Bricks the windows no longer hold where they held them are emptied.
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void scroll(uint3 at : SV_DispatchThreadID) {
    uint c = at.x >> 15;
    uint4 was = st.Load4(c * 16);
    int3 slot = int3(at.x & 31, (at.x >> 5) & 31, (at.x >> 10) & 31);
    int3 now = begins(eye_now(), c);
    bool keep_it = was.w == SET;
    if (keep_it) {
        int3 a = now + ((slot - now) & 31), b = asint(was.xyz) + ((slot - asint(was.xyz)) & 31);
        keep_it = all(a == b);
    }
    int shift = asint(st.Load(ST_SHIFT));
    if (keep_it && shift != 0) {
        uint2 w = bits.Load2(at.x * 8);
        for (uint k = 0; k < 2; k++) {
            uint left = k == 0 ? w.x : w.y;
            [loop] while (left != 0) {
                uint i = firstbitlow(left);
                left &= left - 1;
                uint addr = (at.x * 64 + k * 32 + i) * 4;
                uint word = lit.Load(addr);
                uint L = word & 1023;
                if (L != 0) lit.Store(addr, (word & ~1023u) | uint(clamp(int(L) + shift, 1, 1023)));
            }
        }
    }
    bool jumped = distance(eye_now(), asfloat(st.Load3(ST_WAS))) > 12.0;
    if (!keep_it || jumped) {
        uint3 sb = uint3(slot);
        uint bi = ((sb.z & 3) << 4) | ((sb.y & 3) << 2) | (sb.x & 3), ignored;
        bits.InterlockedAnd(OUTDOORS + (c * 512 + (((sb.z >> 2) << 6) | ((sb.y >> 2) << 3) | (sb.x >> 2))) * 8 + (bi >> 5) * 4, ~(1u << (bi & 31)), ignored);
    }
    if (!keep_it) {
        bits.Store2(at.x * 8, uint2(0, 0));
        uint3 sb = uint3(slot);
        uint bi = ((sb.z & 3) << 4) | ((sb.y & 3) << 2) | (sb.x & 3), ignored;
        bits.InterlockedAnd(KNOWN + (c * 512 + (((sb.z >> 2) << 6) | ((sb.y >> 2) << 3) | (sb.x >> 2))) * 8 + (bi >> 5) * 4, ~(1u << (bi & 31)), ignored);
    }
}
[RootSignature(RS)]
[numthreads(1, 1, 1)]
void settle() {
    float3 eye = eye_now();
    for (uint c = 0; c < N; c++) st.Store4(c * 16, uint4(asuint(begins(eye, c)), SET));
    st.Store(ST_SHIFT, 0);
    uint hold = min(st.Load(ST_HOLD), 240u);
    st.Store(ST_HOLD, distance(eye, asfloat(st.Load3(ST_WAS))) > 12.0 ? 240 : hold > 0 ? hold - 1 : 0);
    st.Store3(ST_WAS, asuint(eye));
}

// Voxels the picture shows to be air are emptied.
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void carve(uint3 at : SV_DispatchThreadID) {
    // (A quarter of the bricks a frame.)
    if (((at.x ^ (at.x >> 5) ^ (at.x >> 10)) & 3) != (frame & 3)) return;
    uint2 w = bits.Load2(at.x * 8);
    uint c = at.x >> 15;
    float s = size_of(c);
    int3 slot = int3(at.x & 31, (at.x >> 5) & 31, (at.x >> 10) & 31);
    int3 o = origin(c);
    int3 brick = o + ((slot - o) & 31);
    float3 eye = eye_now();
    float4 lens = asfloat(st.Load4(ST_LENS));
    float3 a = asfloat(st.Load3(ST_ROWS)), b = asfloat(st.Load3(ST_ROWS + 16)), m = asfloat(st.Load3(ST_ROWS + 32));
    // A point as so much of each axis: the inverse of (a b m).
    float3 ra = cross(b, m), rb_ = cross(m, a), rm = cross(a, b);
    float det = dot(a, ra);
    if (abs(det) < 1e-12) return;
    ra /= det; rb_ /= det; rm /= det;
    float2 half_size = float2(width, height);
    float lenb = length(b);
    uint2 gone = 0;
    float3 from = (float3(brick * 4) - eye / s) * s;
    // A point of it, another each time, seen to be air.
    {
        uint h = hash(at.x + frame * 163841);
        float3 p = from + float3(h & 255, (h >> 8) & 255, (h >> 16) & 255) * (4.0 / 256.0) * s;
        float z = dot(p, rm);
        float2 ndc = float2(dot(p, ra), dot(p, rb_)) / max(z, 1e-4);
        float2 px = float2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * half_size;
        // (Read inside the picture whatever `px` is: both sides of a && are worked out, and
        // nothing bounds a root view.)
        uint2 in_it = uint2(clamp(px, 0.0, half_size - 1.0));
        float there = asfloat(seen.Load((in_it.y * width + in_it.x) * 4));
        if (z > 0.05 && all(px >= 0.0) && all(px < half_size) && there > z + 0.25 * s) {
            uint3 sb = uint3(slot);
            uint bi = ((sb.z & 3) << 4) | ((sb.y & 3) << 2) | (sb.x & 3), had;
            bits.InterlockedOr(KNOWN + (c * 512 + (((sb.z >> 2) << 6) | ((sb.y >> 2) << 3) | (sb.x >> 2))) * 8 + (bi >> 5) * 4, 1u << (bi & 31), had);
        }
    }
    if ((w.x | w.y) == 0) return;
    for (uint k = 0; k < 2; k++) {
        uint left = k == 0 ? w.x : w.y;
        [loop] while (left != 0) {
            uint i = firstbitlow(left);
            left &= left - 1;
            uint v = i + k * 32;
            float3 p = from + (float3(v & 3, (v >> 2) & 3, v >> 4) + 0.5) * s;
            float z = dot(p, rm);
            if (z < s) continue;
            // A point of it, another each time: air, or at or behind a surface in it.
            uint h = hash(at.x * 64 + v + frame * 10485767);
            float3 p1 = p + (float3(h & 255, (h >> 8) & 255, (h >> 16) & 255) / 255.0 - 0.5) * s;
            float z1 = dot(p1, rm);
            float2 px1 = float2(dot(p1, ra) / z1 * 0.5 + 0.5, 0.5 - dot(p1, rb_) / z1 * 0.5) * half_size;
            uint2 in1 = uint2(clamp(px1, 0.0, half_size - 1.0));
            float there1 = asfloat(seen.Load((in1.y * width + in1.x) * 4));
            if (z1 > 0.05 && all(px1 >= 0.0) && all(px1 < half_size) && there1 > z - 0.9 * s) {
                uint addr = (at.x * 64 + v) * 4;
                uint word = lit.Load(addr);
                float share = float(word >> 27);
                share += ((there1 > z1 + 0.03 * s ? 0.0 : 31.0) - share) * 0.125;
                uint solid = min(uint(share + float(h >> 24) / 256.0), 31u);
                if (solid < 2) {
                    if (k == 0) gone.x |= 1u << i; else gone.y |= 1u << i;
                }
                lit.Store(addr, (word & 0x07ffffffu) | (solid << 27));
            }
            float2 ndc = float2(dot(p, ra), dot(p, rb_)) / z;
            float2 uv = float2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
            // How many half-size pixels the voxel covers.
            float px = 0.9 * s / (z * lenb) * half_size.y;
            // (One that fills more of the picture than the tiles tell waits.)
            if (px > 60.0 || any(uv * half_size < px) || any(uv * half_size > half_size - px)) continue;
            uint l = clamp(uint(ceil(log2(max(px, 1.0)))), 0u, 5u);
            uint2 ts = tile_size(l);
            uint at0 = tile_from(l);
            float2 g = uv * half_size / float(1u << l) - 0.5;
            float least = 1e7;
            for (uint q = 0; q < 4; q++) {
                uint2 at1 = uint2(clamp(int2(floor(g)) + int2(q & 1, q >> 1), int2(0, 0), int2(ts) - 1));
                least = min(least, asfloat(seen.Load((at0 + at1.y * ts.x + at1.x) * 4)));
            }
            if (least > z + 1.25 * s) {
                if (k == 0) gone.x |= 1u << i; else gone.y |= 1u << i;
            }
        }
    }
    if ((gone.x | gone.y) != 0) {
        uint ignored;
        if (gone.x) bits.InterlockedAnd(at.x * 8, ~gone.x, ignored);
        if (gone.y) bits.InterlockedAnd(at.x * 8 + 4, ~gone.y, ignored);
    }
}

// What the picture shows goes into the voxels.
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void inject(uint3 at : SV_DispatchThreadID) {
    if (at.x >= width || at.y >= height) return;
    uint i = at.y * width + at.x;
    float z = asfloat(seen.Load(i * 4));
    uint nw = seen.Load((width * height * 2 + i) * 4);
    float unscale = asfloat(rb[i_exposure].Load(0));
    float3 c = u3[i_out][at.xy] * unscale;
    if (z > 1e6 && all((at.xy & 7) == 0)) {
        // (How bright the picture's sky is, to set beside what the title's rays get of it.)
        uint had;
        stats.InterlockedAdd(144, 1, had);
        stats.InterlockedAdd(148, uint(clamp(dot(c, LUMA), 0.0, 1e6)), had);
    }
    if (z > 1e6 || nw == 0) return;
    if (bad(c)) return;
    if (all((at.xy & 7) == 0)) {
        uint had;
        stats.InterlockedAdd(176, 1, had);
        stats.InterlockedAdd(180, uint(clamp(dot(c, LUMA) * 4.0, 0.0, 1e6)), had);
        stats.InterlockedAdd(184, uint(clamp(log2(max(dot(c, LUMA), 1e-3)) * 256.0 + 4096.0, 0.0, 1e5)), had);
    }
    float3 n = (float3(nw & 255, (nw >> 8) & 255, (nw >> 16) & 255) - 127.0) / 127.0;
    float3 a = asfloat(st.Load3(ST_ROWS)), b = asfloat(st.Load3(ST_ROWS + 16)), m = asfloat(st.Load3(ST_ROWS + 32));
    uint turn = st.Load(ST_TURN);
    float2 p = float2(at.xy) * 2.0 + float2(turn & 1, (turn >> 1) & 1) + 0.5;
    float2 ndc = float2(p.x / (2.0 * width) * 2.0 - 1.0, 1.0 - p.y / (2.0 * height) * 2.0);
    float3 rel = (a * ndc.x + b * ndc.y + m) * z;
    float3 eye = eye_now();
    uint first = cascade_of(rel);
    uint noise = hash(i * 31 + frame * 7919);
    uint face = facing(n);
    bool telling = st.Load(ST_HOLD) == 0;
    for (uint k = first; k < N; k++) {
        // (Coarser cascades: fewer points do.)
        uint thin = 2 * (k - first);
        if ((noise & ((1u << thin) - 1)) != 0) continue;
        float s = size_of(k);
        int3 o = origin(k) * 4;
        float3 q = (eye / s - float3(o)) + rel / s - n * 0.5;
        if (any(q < 0.0) || any(q >= 128.0)) continue;
        uint3 sv = uint3(int3(q) + o) & 127u;
        uint brick = brick_at(k, sv >> 2);
        uint vi = ((sv.z & 3) << 4) | ((sv.y & 3) << 2) | (sv.x & 3);
        // (A few points tell whether it is outdoors.)
        if (telling && ((noise >> 13) & 7) == 0) {
            uint3 sb = sv >> 2;
            uint bi = ((sb.z & 3) << 4) | ((sb.y & 3) << 2) | (sb.x & 3), had;
            uint of = OUTDOORS + (k * 512 + (((sb.z >> 2) << 6) | ((sb.y >> 2) << 3) | (sb.x >> 2))) * 8 + (bi >> 5) * 4;
            if (((nw >> 24) & 8) == 0) bits.InterlockedOr(of, 1u << (bi & 31), had);
            else bits.InterlockedAnd(of, ~(1u << (bi & 31)), had);
        }
        uint was;
        bits.InterlockedOr(brick * 8 + (vi >> 5) * 4, 1u << (vi & 31), was);
        uint addr = (brick * 64 + vi) * 4;
        float3 put = c;
        uint solid = 24;
        if ((was >> (vi & 31)) & 1) {
            uint old = lit.Load(addr);
            solid = old >> 27;
            // A light's own glint does not take the voxel over.
            float3 held = dec(old);
            float cap = 8.0 * dot(held, LUMA) + 1e-3;
            float y = dot(put, LUMA);
            if (y > cap) put *= cap / y;
            put = lerp(held, put, 0.2);
        }
        lit.Store(addr, enc(put, face, rnd(noise + k)) | (solid << 27));
    }
}

// The counts, for the processor.
[RootSignature(RS)]
[numthreads(1, 1, 1)]
void tell() {
    // How open each room is: over the last seconds.
    float open_sum = 0.0, open_of = 0.0;
    bool held = st.Load(ST_HOLD) != 0;
    for (uint r = 0; r < 256; r++) {
        uint4 e = st.Load4(ST_ROOMS + r * 16);
        if (e.z == 0) continue;
        float open = saturate(asfloat(e.w));
        if (!held) open = lerp(open, float(e.y) / float(e.z), clamp(float(e.z) / 1e6, 0.0005, 0.03));
        st.Store4(ST_ROOMS + r * 16, uint4(e.x, 0, 0, asuint(open)));
        open_sum += open * float(e.z);
        open_of += float(e.z);
    }
    if (open_of > 0.0) st.Store(ST_OPEN, asuint(lerp(saturate(asfloat(st.Load(ST_OPEN))), open_sum / open_of, 0.1)));
    // Each count is one frame's: its mean over the last ones is told, and it begins again.
    uint2 now = uint2(stats.Load(192), stats.Load(40));
    // What rays in rooms that met a voxel's front found: its colour and how bright it is.
    float3 found = float3(stats.Load3(208));
    float all_found = dot(found, LUMA), met = float(stats.Load(56)) - float(stats.Load(220)), eye_scale = asfloat(st.Load(ST_SCALE));
    if (met > 500.0 && all_found > 500.0 && eye_scale > 0.0) {
        float3 tint = clamp(found / all_found, 0.5, 1.5), was = asfloat(st.Load3(ST_TINT));
        st.Store3(ST_TINT, asuint(any(was > 0.0) ? lerp(was, tint, 0.05) : tint));
        float bright = all_found / met / 256.0 / eye_scale, was_bright = asfloat(st.Load(ST_FOUND));
        st.Store(ST_FOUND, asuint(was_bright > 0.0 ? lerp(was_bright, bright, 0.05) : bright));
    }
    told.Store(224, st.Load(ST_FOUND));
    told.Store3(228, st.Load3(ST_TINT));
    told.Store(240, st.Load(ST_OPEN));
    for (uint i = 0; i < 224; i += 4) {
        float seen_now = lerp(asfloat(st.Load(ST_MEANS + i)), float(stats.Load(i)), 0.05);
        st.Store(ST_MEANS + i, asuint(seen_now));
        told.Store(i, asuint(seen_now));
        stats.Store(i, 0);
    }
    float scale = asfloat(st.Load(ST_SCALE));
    float3 mean = 0;
    float of = 0.0, before = 0.0, after = 0.0;
    for (uint c = 0; c < 256; c++) {
        uint4 sum = st.Load4(ST_SUMS + c * 16);
        float4 held = asfloat(st.Load4(ST_SKY + c * 16));
        if (sum.w > 0 && scale > 0.0) {
            float3 l = float3(sum.xyz) / float(sum.w) / 1024.0 / scale;
            bool had = held.w > 0.0;
            if (had) before += dot(held.rgb, LUMA);
            held = float4(had ? lerp(held.rgb, l, 0.1) : l, 1.0);
            if (had) after += dot(held.rgb, LUMA);
            st.Store4(ST_SKY + c * 16, asuint(held));
            st.Store4(ST_SUMS + c * 16, uint4(0, 0, 0, 0));
        }
        else if (held.w > 0.0) {
            before += dot(held.rgb, LUMA);
            after += dot(held.rgb, LUMA);
        }
        if (held.w > 0.0) { mean += held.rgb; of += 1.0; }
    }
    if (of > 0.0) st.Store3(ST_SKY_MEAN, asuint(mean / of));
    // The sky's change goes to what the voxels hold (what is in sight is seen anew anyway;
    // the rest would keep the light of the hour it was last seen in).
    if (before > 0.0 && after > 0.0) {
        float drift = asfloat(st.Load(ST_DRIFT)) + log2(clamp(after / before, 0.25, 4.0));
        int steps = int(drift * (1021.0 / 36.0));
        if (abs(steps) < 3) steps = 0;
        st.Store(ST_SHIFT, asuint(steps));
        st.Store(ST_DRIFT, asuint(drift - float(steps) * (36.0 / 1021.0)));
    }
    if (now.x > 0) st.Store(ST_INSIDE, asuint(lerp(saturate(asfloat(st.Load(ST_INSIDE))), saturate(float(now.y) / float(now.x)), 0.2)));
}

// Which bricks hold a voxel, by 4x4x4 bricks.
[RootSignature(RS)]
[numthreads(8, 8, 8)]
void supers(uint3 at : SV_GroupThreadID, uint3 g : SV_GroupID) {
    uint c = g.x;
    uint2 mask = 0;
    for (uint i = 0; i < 64; i++) {
        uint3 sb = at * 4 + uint3(i & 3, (i >> 2) & 3, i >> 4);
        uint2 w = bits.Load2(brick_at(c, sb) * 8);
        if ((w.x | w.y) != 0) {
            if (i < 32) mask.x |= 1u << i; else mask.y |= 1u << (i - 32);
        }
    }
    bits.Store2(SUPERS + (c * 512 + ((at.z << 6) | (at.y << 3) | at.x)) * 8, mask);
}
#endif

#ifdef MARK
// The rays of the title's list of those its structures did not answer, dispatched as
// its own program for them is.
[RootSignature(RS)]
[numthreads(32, 1, 1)]
void mark(uint3 g : SV_GroupID, uint t : SV_GroupIndex) {
    uint bin = tb[i_ids][asuint(cb[i_list].v[4].w) * z_word + g.y];
    uint at = g.x * 32 + t;
    if (at >= tb[i_counts][bin]) return;
    uint item = tb[i_items][tb[i_offsets][bin] + at];
    uint ray = ((item & 0xffff) << 7) + (item >> 16);
    if (ray < probes * 128) marks.Store(ray * 4, tick);
}
#endif

#ifdef TRACE
groupshared float4 got[128];
groupshared float4 sums[8];
groupshared uint tally[8];
// A probe of the title's a group, a ray a thread.
[RootSignature(RS)]
[numthreads(128, 1, 1)]
void trace(uint3 g : SV_GroupID, uint t : SV_GroupIndex) {
    uint probe = g.x;
    uint ray = probe * 128 + t;
    uint3 head = rb[i_heads].Load3(probe * 12);
    float z = asfloat(head.y);
    uint word = tb[i_rays][ray];
    // (kind: 0 not ours and not known, 1 a voxel's front, 2 its back, 3 nothing, 4 known.)
    uint kind = 0;
    float3 light = 0;
    float dist = 0;
    float scale = asfloat(rb[i_exposure].Load(4));
    // (The title's picture says which instance a point is of, 65535: none; its tables, which
    // thing that is of, and that which room it stands in.)
    uint2 pixel = uint2(head.x & 8191, (head.x >> 13) & 8191);
    float2 mark_there = t2[i_room].Load(int3(pixel, 0)).zw;
    uint instance = uint(mark_there.x * 255.0 + 0.5) | (uint(mark_there.y * 255.0 + 0.5) << 8);
    uint room = 0;
    bool moving = false;
    if (z >= 0.0 && instance != 65535) {
        uint entry = (rb[i_inst].Load(instance * 48 + 12) >> 16) * 32;
        uint thing = rb[i_ent].Load(entry + 8);
        moving = ((rb[i_ent].Load(entry + 24) >> 18) & 1) != 0;
        uint portal = thing >> 21;
        room = (thing >> 8) & 8191;
        if (portal != 2047) {
            // What stands in a door or window is of the room on this side of it.
            uint3 at3 = rb[i_aux].Load3(portal * 20);
            uint2 more = rb[i_aux].Load2(portal * 20 + 12);
            float2 o2 = float2(more.y & 0xffff, more.y >> 16) * (2.0 / 65535.0) - 1.0;
            float3 pn = float3(o2, 1.0 - abs(o2.x) - abs(o2.y));
            float under = saturate(-pn.z);
            pn.x += pn.x >= 0.0 ? -under : under;
            pn.y += pn.y >= 0.0 ? -under : under;
            View pv = view_of(rb[i_view]);
            float3 here = toward(pv, float2(pixel) + 0.5) * z;
            here -= normalize(here) * (0.05 * saturate(length(here) / 32.0));
            if (dot(asfloat(at3) - here, pn) < 0.0) room = more.x & 8191;
        }
    }
    // (Whether the eye is in one: most of what it sees is. What moves is where the eye is.)
    bool eye_inside = asfloat(st.Load(ST_INSIDE)) > 0.5;
    uint marks_there = z >= 0.0 ? marks_of(pixel / 2) : 0;
    bool inside = (marks_there & 8) != 0;
    float3 title = 0;
    float dark = 0.0;
    bool outdoors = false;
    if (z >= 0.0 && int(word) >= 0) {
        title = unpack9(uu[i_out][ray]) / max(scale, 1e-9);
        if (marks.Load(ray * 4) == tick) {
            View v = view_of(rb[i_view]);
            float3 rel = toward(v, float2(pixel) + 0.5) * z;
            float3 n = float3(head.z & 255, (head.z >> 8) & 255, (head.z >> 16) & 255) * (2.0 / 254.0) - 1.0;
            n = normalize(n + 1e-5);
            float3 d = ray_dir(word);
            uint c = cascade_of(rel);
            kind = 3;
            if (c < N) {
                float s = size_of(c);
                uint seed = hash(ray + frame * 471041);
                float3 off = (float3(seed & 255, (seed >> 8) & 255, (seed >> 16) & 255) / 255.0 - 0.5) * (0.5 * s);
                Found f = walk(cb[i_cam].v[eye_at].xyz, rel + n * (bias * s) + off, d, 0.25 * s, 600.0, inside, seed);
                if (f.kind == 1) {
                    kind = front(d, f.word) ? 1 : 2;
                    light = dec(f.word);
                    if (kind == 2 && !(inside && eye_inside)) {
                        // Outdoors a thing lit on one side is not dark on the other.
                        kind = 1;
                        light *= dim;
                    }
                    dist = f.t + bias * s;
                    outdoors = inside && f.outdoors;
                }
                dark = f.dark;
            }
        } else {
            kind = 4;
            light = title;
        }
    }
    uint unused_count;
    bool through = false;
    // (What moves has no room of its own: as the rooms in sight.)
    uint room_at = ST_ROOMS + (room & 255) * 16;
    bool has_room = inside && !moving && room != 0 && room < 8189;
    float open = asfloat(st.Load(ST_OPEN));
    if (has_room) open = st.Load(room_at) == room ? asfloat(st.Load(room_at + 12)) : 0.02;
    if (kind == 3 && inside) {
        light = beyond(ray_dir(word), dark, open);
        through = dark > unseen;
        dist = 100.0;
    }
    if (kind == 3 && !inside && !moving) {
        uint had;
        uint at = ST_SUMS + sky_cell(ray_dir(word)) * 16;
        uint3 q = uint3(clamp(title * scale * 1024.0, 0.0, 65000.0));
        st.InterlockedAdd(at, q.x, had);
        st.InterlockedAdd(at + 4, q.y, had);
        st.InterlockedAdd(at + 8, q.z, had);
        st.InterlockedAdd(at + 12, 1, had);
    }
    if (ray == 0) st.Store(ST_SCALE, asuint(scale));
    bool holds = kind == 1 || kind == 4 || (kind == 3 && inside);
    if (inside && kind == 3 && !through) stats.InterlockedAdd(200, 1, unused_count);
    if (inside && kind == 3 && through) stats.InterlockedAdd(204, 1, unused_count);
    if (outdoors) stats.InterlockedAdd(220, 1, unused_count);
    got[t] = float4(holds ? light : 0, holds ? 1.0 : 0.0);
    if (t < 8) sums[t] = 0;
    if (t < 8) tally[t] = 0;
    GroupMemoryBarrierWithGroupSync();
    if (t < 8) {
        float4 sum = 0;
        for (uint k = 0; k < 16; k++) sum += got[t * 16 + k];
        sums[t] = sum;
    }
    if (kind >= 1 && kind <= 3) InterlockedAdd(tally[kind], 1);
    if (kind == 4) InterlockedAdd(tally[0], 1);
    if (kind != 0) InterlockedAdd(tally[5], 1);
    if ((kind == 3 && !through) || outdoors) InterlockedAdd(tally[4], 1);
    if (kind == 1 || kind == 2 || (kind == 3 && !through)) InterlockedAdd(tally[6], 1);
    GroupMemoryBarrierWithGroupSync();
    if (kind == 2) {
        // A surface from behind: what its other side sends out is not known, so what
        // this probe's other rays found, dimmed.
        float4 all = 0;
        for (uint k = 0; k < 8; k++) all += sums[k];
        light = all.w > 0.0 ? all.rgb / all.w * dim : 0.0;
    }
    if (kind == 1 || kind == 2 || (kind == 3 && inside)) {
        uu[i_out][ray] = pack9(light * bounce * scale);
        uf[i_dist][ray] = dist;
    }
    if (dumping != 0 && ray < 2048) {
        uint all_of, at = 3680 * 128 * 24 + ray * 24;
        rb[i_aux].GetDimensions(all_of);
        uint4 a0 = 0;
        uint a1 = 0;
        if (ray * 20 + 20 <= all_of) { a0 = rb[i_aux].Load4(ray * 20); a1 = rb[i_aux].Load(ray * 20 + 16); }
        dump.Store4(at, a0);
        dump.Store2(at + 16, uint2(a1, all_of));
    }
    if (dumping != 0) {
        uint at = ray * 24;
        dump.Store4(at, uint4(pixel.x | (pixel.y << 16), head.y, head.z, word));
        dump.Store2(at + 16, uint2(kind | (inside ? 16 : 0) | (moving ? 32 : 0) | (room << 8) | (marks_there << 24), asuint(dist)));
    }
    uint ignored;
    if (kind == 1 || kind == 2) {
        uint bin = dist < 0.6 ? 0 : dist < 1.0 ? 1 : dist < 2.0 ? 2 : dist < 4.0 ? 3 : dist < 16.0 ? 4 : 5;
        stats.InterlockedAdd((kind == 1 ? 80 : 112) + bin * 4, 1, ignored);
    }
    if (kind == 3 && ray_dir(word).z > 0.2) {
        stats.InterlockedAdd(152, 1, ignored);
        stats.InterlockedAdd(156, uint(clamp(dot(title, LUMA), 0.0, 1e6)), ignored);
    }
    if (kind == 1) {
        stats.InterlockedAdd(160, 1, ignored);
        stats.InterlockedAdd(164, uint(clamp(dot(light, LUMA) * 4.0, 0.0, 1e6)), ignored);
    }
    if (inside) {
        // What the title gives rays that find nothing in a room, and what the voxels
        // give those that find one.
        uint which = kind == 3 ? 48 : kind == 1 ? 56 : kind == 4 ? 64 : 0;
        if (kind == 1 && !outdoors) {
            // (As the title's eye has it: by night the light itself is far under 1.)
            uint3 q = uint3(clamp(light * scale * 256.0, 0.0, 2e4));
            stats.InterlockedAdd(208, q.x, ignored);
            stats.InterlockedAdd(212, q.y, ignored);
            stats.InterlockedAdd(216, q.z, ignored);
        }
        if (which != 0) {
            stats.InterlockedAdd(which, 1, ignored);
            stats.InterlockedAdd(which + 4, uint(min(dot(kind == 1 ? light : title, LUMA) * 4.0, 1e6)), ignored);
        }
    }
    if (t == 0 && has_room && tally[5] != 0) {
        if (st.Load(room_at) != room) {
            st.Store(room_at, room);
            st.Store(room_at + 12, asuint(0.02));
        }
        st.InterlockedAdd(room_at + 4, tally[4], ignored);
        st.InterlockedAdd(room_at + 8, tally[6], ignored);
    }
    if (t == 0) {
        // (Of the places for probes many are empty.)
        if (z >= 0.0) stats.InterlockedAdd(192, 1, ignored);
        if (inside && z >= 0.0) stats.InterlockedAdd(40, 1, ignored);
        stats.InterlockedAdd(0, 1, ignored);
        stats.InterlockedAdd(4, tally[0], ignored);
        stats.InterlockedAdd(8, tally[1], ignored);
        stats.InterlockedAdd(12, tally[2], ignored);
        stats.InterlockedAdd(16, tally[3], ignored);
    }
}
#endif

#ifdef REFLECT
// The rays of the title's reflections its structures did not answer.
float3 oct12(uint w) {
    float x = float(w & 4095) * (2.0 / 4095.0) - 1.0, y = float((w >> 12) & 4095) * (2.0 / 4095.0) - 1.0;
    float z = 1.0 - abs(x) - abs(y);
    float t = saturate(-z);
    x += x >= 0.0 ? -t : t;
    y += y >= 0.0 ? -t : t;
    return normalize(float3(x, y, z));
}
[RootSignature(RS)]
[numthreads(32, 1, 1)]
void reflect_miss(uint3 g : SV_GroupID, uint t : SV_GroupIndex) {
    uint bin = tb[i_ids][asuint(cb[i_list].v[4].w) * z_word + g.y];
    uint at = g.x * 32 + t;
    if (at >= tb[i_counts][bin]) return;
    uint item = tb[i_items][tb[i_offsets][bin] + at];
    uint2 p = uint2(item & 0xffff, item >> 16);
    uint word = t2u[i_aux][p].x;
    if ((word >> 30) == 1) return;
    float z = t2[i_depth][p].x;
    View v = view_of(rb[i_view]);
    uint w, h;
    t2[i_depth].GetDimensions(w, h);
    float2 ndc = (float2(p) + 0.5) / float2(w, h) * 2.0 - 1.0;
    float3 dir = v.a * ndc.x - v.b * ndc.y + v.c;
    float3 rel = dir * z;
    float3 n = oct12(word);
    float3 d = reflect(normalize(dir), n);
    uint c = cascade_of(rel);
    uint ignored;
    stats.InterlockedAdd(32, 1, ignored);
    if (c >= N) return;
    float s = size_of(c);
    // (Another point each frame: the voxels' steps do not stand in the mirror.)
    uint seed = hash(item + frame * 7919);
    float3 off = (float3(seed & 255, (seed >> 8) & 255, (seed >> 16) & 255) / 255.0 - 0.5) * s;
    bool inside = (marks_of(p) & 8) != 0;
    Found f = walk(cb[i_cam].v[eye_at].xyz, rel + n * (bias * s) + off, d, 0.25 * s, 600.0, inside, seed);
    if (f.kind != 1 && !inside) return;
    float3 light = 0;
    if (f.kind == 1) {
        light = dec(f.word) * (front(d, f.word) ? 1.0 : dim);
        stats.InterlockedAdd(36, 1, ignored);
    } else {
        light = beyond(d, f.dark, asfloat(st.Load(ST_OPEN)));
    }
    u3[i_out][p] = light * asfloat(rb[i_exposure].Load(4));
}
#endif

#ifdef AIR
// The volume before the eye transparent things and particles are lit from: a ray a cell
// (the way it went, 0 to 1 for -1 to 1, and marks; the light it found).
[RootSignature(RS)]
[numthreads(4, 4, 4)]
void air(uint3 at : SV_DispatchThreadID) {
    ByteAddressBuffer common = rb[i_heads];
    uint3 size = common.Load3(1004);
    if (any(at >= size)) return;
    float4 way = u4v[i_aux][at];
    if ((uint(way.w * 255.0 + 0.5) & 1) != 0) return;
    float3 d = way.xyz * 2.0 - 1.0;
    float len = length(d);
    if (len < 0.2) return;
    d /= len;
    float z = asfloat(common.Load(1016)) * (exp2(asfloat(common.Load(1020)) * (float(at.z) + 0.5)) - 1.0);
    View v = view_of(rb[i_view]);
    float2 ndc = float2((float(at.x) + 0.5) / float(size.x) * 2.0 - 1.0, 1.0 - (float(at.y) + 0.5) / float(size.y) * 2.0);
    float3 rel = (v.a * ndc.x + v.b * ndc.y + v.c) * z;
    if (cascade_of(rel) >= N) return;
    uint ignored;
    stats.InterlockedAdd(168, 1, ignored);
    // (In a room: before something in one, as seen from within.)
    uint2 half_at = uint2((float2(at.xy) + 0.5) / float2(size.xy) * float2(st.Load2(ST_SIZE)));
    bool inside = asfloat(st.Load(ST_INSIDE)) > 0.5 && (marks_of(half_at) & 8) != 0 && z < depth_of(half_at) + 0.5;
    Found f = walk(cb[i_cam].v[eye_at].xyz, rel, d, 0.0, 600.0, inside, hash(at.x + at.y * 64 + at.z * 4096 + frame * 262147));
    if (f.kind != 1 && !inside) return;
    float3 light = 0;
    if (f.kind == 1) {
        light = dec(f.word) * (front(d, f.word) ? 1.0 : dim);
        stats.InterlockedAdd(172, 1, ignored);
    } else {
        light = beyond(d, f.dark, asfloat(st.Load(ST_OPEN)));
    }
    u3v[i_out][at] = light * asfloat(rb[i_exposure].Load(4));
}
#endif

#ifdef SHOW
// What the voxels hold, seen from the eye, as the diffuse light (a check for the eye).
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void look(uint3 at : SV_DispatchThreadID) {
    if (at.x >= width * 2 || at.y >= height * 2) return;
    View v = view_of(rb[i_view]);
    float3 dir = toward(v, float2(at.xy) + 0.5);
    float len = length(dir);
    Found f = walk(cb[i_cam].v[eye_at].xyz, float3(0, 0, 0), dir / len, 0.3, 600.0, false, hash(at.x + at.y * 1280 + frame * 921601));
    float3 c = f.kind == 1 ? dec(f.word) : f.kind == 2 ? float3(0, 0, 0) : float3(0.2, 0.0, 0.4);
    if (show == 2 && f.kind == 1) c = float3(f.cascade == 0, f.cascade == 1, f.cascade >= 2) * (0.2 + 0.8 * frac(f.t)) * 20.0;
    if (show == 3 && f.kind == 1) c = (face_of(f.word) * 0.5 + 0.5) * (front(dir / len, f.word) ? 1.0 : 0.2) * 20.0;
    if (f.kind == 1 && show == 1) c *= asfloat(rb[i_exposure].Load(4));
    u2u[i_out][at.xy] = pack9(c);
}
#endif
