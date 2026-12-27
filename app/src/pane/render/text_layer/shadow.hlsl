// DirectWrite has already rasterized the two endpoints. Coordinates, clips
// and the animated split are in physical pixels. Instance zero clears damage.
struct Run {
    float4 bounds;
    float4 ink;     // left and right tone, split x, inverse label opacity
    float4 shadow;  // left opacity, right opacity, unused, unused
};
cbuffer Frame : register(b0) {
    float4 extent;  // width, height, DPI scale, shadow style (0 = Windows, 1 = Soft)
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
float coverage(float2 p, float4 bounds, float shade, float inverseAlpha, float2 invExtent) {
    // Keep a neighbouring label outside the convolution, even in dense lists.
    float2 q = clamp(p, bounds.xy + 0.5, bounds.zw - 0.5);
    float2 fade = saturate(1 - abs(p - q));
    float2 uv = q * invExtent;
    float a = lerp(dark.SampleLevel(linearClamp,uv,0).a, light.SampleLevel(linearClamp,uv,0).a, shade);
    return saturate(a * inverseAlpha) * fade.x * fade.y;
}
float4 pixel(Vertex input) : SV_Target {
    if (input.id == 0) return 0;
    Run r = runs[input.id-1];
    float2 p = input.pos.xy;
    bool leftSide = p.x < r.ink.z;
    float tone = leftSide ? r.ink.x : r.ink.y;
    int3 at = int3(int2(p),0);
    float4 glyph = lerp(dark.Load(at), light.Load(at), tone);
    float op = leftSide ? r.shadow.x : r.shadow.y;
    if (op <= 0 || glyph.a >= 1) return glyph;
    float shade = 1 - tone;
    float2 invExtent = 1.0 / extent.xy;
    float t = max(1 - saturate(op), 1e-6);
    float transmittance = 1;
    float2 axis = float2(1,0);
    if (extent.w < 0.5) {
        // Windows style: 13-tap directional drop shadow centered at (+0.5, +1.0) DIP.
        float wCore = 1 - pow(t, 1.5 / 6.5);
        float wAxis = 1 - pow(t, 1.15 / 6.5);
        float wDiag = 1 - pow(t, 0.80 / 6.5);
        float wOuter = 1 - pow(t, 0.45 / 6.5);
        float2 sp = p - extent.z * float2(0.5, 1.0);
        transmittance *= 1 - wCore * coverage(sp, r.bounds, shade, r.ink.w, invExtent);
        [unroll] for (int i = 0; i < 4; ++i) {
            float2 side = float2(-axis.y, axis.x);
            transmittance *= 1 - wAxis * coverage(sp + extent.z*axis, r.bounds, shade, r.ink.w, invExtent);
            transmittance *= 1 - wDiag * coverage(sp + extent.z*0.9*(axis + side), r.bounds, shade, r.ink.w, invExtent);
            transmittance *= 1 - wOuter * coverage(sp + extent.z*1.8*axis, r.bounds, shade, r.ink.w, invExtent);
            axis = side;
        }
    } else {
        // Soft style: 16-tap halo with gentle downward drop-shadow bias (+0.45 DIP).
        float wAxis = 1 - pow(t, 0.90 / 10.0);
        float wDiag = 1 - pow(t, 0.55 / 10.0);
        float wOuter = 1 - pow(t, 0.35 / 10.0);
        float2 sp = p - float2(0, 0.45 * extent.z);
        [unroll] for (int i = 0; i < 4; ++i) {
            float2 side = float2(-axis.y, axis.x);
            transmittance *= 1 - wAxis * coverage(sp + extent.z*axis, r.bounds, shade, r.ink.w, invExtent);
            transmittance *= 1 - wDiag * coverage(sp + extent.z*0.7*(axis + side), r.bounds, shade, r.ink.w, invExtent);
            transmittance *= 1 - wOuter * coverage(sp + extent.z*(1.75*axis + 0.7*side), r.bounds, shade, r.ink.w, invExtent);
            transmittance *= 1 - wOuter * coverage(sp + extent.z*(1.75*axis - 0.7*side), r.bounds, shade, r.ink.w, invExtent);
            axis = side;
        }
    }
    // Premultiplied source-over, matching the alpha swap chain.
    return glyph + float4(shade.xxx,1) * ((1-glyph.a)*(1-transmittance));
}
