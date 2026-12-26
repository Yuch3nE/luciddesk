// DirectWrite has already rasterized the two endpoints. Coordinates, clips
// and the animated split are in physical pixels. Instance zero clears damage.
struct Run {
    float4 bounds;
    float4 ink;     // left and right tone, split x, inverse label opacity
    float4 weights; // axis, diagonal, feather, unused
};
cbuffer Frame : register(b0) {
    float4 extent;  // width, height, DPI scale, unused
    float4 dirty;
    Run runs[128];
};
Texture2D<float4> dark : register(t0);
Texture2D<float4> light : register(t1);
SamplerState linearClamp : register(s0);
struct Vertex {
    float4 pos : SV_Position;
    nointerpolation uint id : TEXCOORD0;
};
Vertex vertex(uint v : SV_VertexID, uint id : SV_InstanceID) {
    Vertex o;
    float4 r = dirty;
    if (id != 0) {
        float4 b = runs[id - 1].bounds;
        r.xy = max(r.xy, b.xy);
        r.zw = min(r.zw, b.zw);
    }
    float2 uv = float2(v == 1 || v == 4 || v == 5, v == 2 || v == 3 || v == 5);
    float2 p = lerp(r.xy, r.zw, uv);
    o.pos = float4(p / extent.xy * float2(2,-2) + float2(-1,1), 0, 1);
    o.id = id;
    return o;
}
float coverage(float2 p, float4 bounds, float shade, float inverseAlpha) {
    // Keep a neighbouring label outside the convolution, even in dense lists.
    float2 q = clamp(p, bounds.xy + 0.5, bounds.zw - 0.5);
    float2 fade = saturate(1 - abs(p - q));
    float2 uv = q / extent.xy;
    float a = lerp(dark.SampleLevel(linearClamp,uv,0).a, light.SampleLevel(linearClamp,uv,0).a, shade);
    return saturate(a * inverseAlpha) * fade.x * fade.y;
}
float4 pixel(Vertex input) : SV_Target {
    if (input.id == 0) return 0;
    Run r = runs[input.id-1];
    float2 p = input.pos.xy;
    float tone = p.x < r.ink.z ? r.ink.x : r.ink.y;
    int3 at = int3(int2(p),0);
    float4 glyph = lerp(dark.Load(at), light.Load(at), tone);
    if (r.weights.x <= 0 || glyph.a >= 1) return glyph;
    float shade = 1 - tone;
    // Match canvas.rs downward drop-shadow bias on adaptive shadows.
    float2 sp = r.weights.z > 0 ? (p - float2(0, 0.45 * extent.z)) : p;
    float transmittance = 1;
    float2 axis = float2(1,0);
    [unroll] for (int i = 0; i < 4; ++i) {
        float2 side = float2(-axis.y, axis.x);
        transmittance *= 1 - r.weights.x * coverage(sp + extent.z*axis, r.bounds, shade, r.ink.w);
        transmittance *= 1 - r.weights.y * coverage(sp + extent.z*0.7*(axis + side), r.bounds, shade, r.ink.w);
        if (r.weights.z > 0) {
            transmittance *= 1 - r.weights.z * coverage(sp + extent.z*(1.75*axis + 0.7*side), r.bounds, shade, r.ink.w);
            transmittance *= 1 - r.weights.z * coverage(sp + extent.z*(1.75*axis - 0.7*side), r.bounds, shade, r.ink.w);
        }
        axis = side;
    }
    // Premultiplied source-over, matching the alpha swap chain.
    return glyph + float4(shade.xxx,1) * ((1-glyph.a)*(1-transmittance));
}
