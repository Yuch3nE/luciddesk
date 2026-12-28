// DirectWrite has already rasterized the two endpoints. Coordinates, clips
// and the animated split are in physical pixels. Instance zero clears damage.
struct Run {
    float4 bounds;
    float4 ink;     // left and right tone, split x, inverse label opacity
    float4 shadow;  // left opacity, right opacity, glyph opacity scale, mask top padding
    float4 baseline; // signed offsets from snapped baselines, line boundary, enabled
    float4 backing;  // optional contrast backing rectangle in physical pixels
    float4 fill;     // premultiplied backing color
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
float coverage(float2 p, Run r, float shade, float2 invExtent) {
    float4 bounds = r.bounds;
    bounds.y -= r.shadow.w;
    float inverseAlpha = r.ink.w;
    if (r.baseline.w > 0) {
        // Snap each shifted baseline as DirectWrite does. A tap can leave a
        // gap between lines or bring their two adjacent rows onto one pixel.
        float2 rows = ceil(p.y - r.baseline.xy) - 0.5;
        bool first = rows.x < r.baseline.z;
        bool second = rows.y >= r.baseline.z;
        if (!first && !second) return 0;
        p.y = first ? rows.x : rows.y;
        if (first && second) {
            p.y = (rows.x + rows.y) * 0.5;
            inverseAlpha *= 2;
        }
    }
    // Keep a neighbouring label outside the convolution, even in dense lists.
    float2 q = clamp(p, bounds.xy + 0.5, bounds.zw - 0.5);
    float2 fade = saturate(1 - abs(p - q));
    float2 uv = q * invExtent;
    float darkAlpha = dark.SampleLevel(linearClamp, uv, 0).a;
    float lightAlpha = light.SampleLevel(linearClamp, uv, 0).a;
    float a = saturate(lerp(darkAlpha, lightAlpha, shade) * inverseAlpha);
    if (r.baseline.w > 0) {
        // Linear filtering averages an already antialiased edge a second time.
        // Recover edge contrast between texel centers, easing toward the mean
        // coverage of the two DirectWrite masks. Whole-pixel taps stay exact.
        float f = frac(p.x - 0.5);
        float mean = saturate((darkAlpha + lightAlpha) * 0.5 * inverseAlpha);
        float edge = smoothstep(0, 1, a) + 0.25 * (mean - a);
        a = lerp(a, edge, 4 * f * (1 - f));
    }
    return saturate(a) * fade.x * fade.y;
}
float4 pixel(Vertex input) : SV_Target {
    if (input.id == 0) return 0;
    Run r = runs[input.id-1];
    float2 p = input.pos.xy;
    bool leftSide = p.x < r.ink.z;
    float tone = leftSide ? r.ink.x : r.ink.y;
    int3 at = int3(int2(p),0);
    float4 glyph = lerp(dark.Load(at), light.Load(at), tone);
    // Both cached masks contain the original text opacity. Scale premultiplied
    // color with alpha, preserving opaque color glyphs and the shadow coverage.
    if (r.shadow.z > 1) glyph *= min(r.shadow.z, rcp(max(glyph.a, 0.0001)));
    // Match the immediate D2D rounded fill without invalidating the masks.
    // Dark labels with an automatic backing have no shadow.
    if (r.fill.a > 0) {
        float2 halfSize = (r.backing.zw - r.backing.xy) * 0.5;
        float radius = min(3 * extent.z, min(halfSize.x, halfSize.y));
        float2 delta = abs(p - (r.backing.xy + halfSize)) - halfSize + radius;
        float distance = length(max(delta, 0)) + min(max(delta.x, delta.y), 0) - radius;
        return glyph + r.fill * ((1 - glyph.a) * saturate(0.5 - distance));
    }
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
        transmittance *= 1 - wCore * coverage(sp, r, shade, invExtent);
        [unroll] for (int i = 0; i < 4; ++i) {
            float2 side = float2(-axis.y, axis.x);
            transmittance *= 1 - wAxis * coverage(sp + extent.z*axis, r, shade, invExtent);
            transmittance *= 1 - wDiag * coverage(sp + extent.z*0.9*(axis + side), r, shade, invExtent);
            transmittance *= 1 - wOuter * coverage(sp + extent.z*1.8*axis, r, shade, invExtent);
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
            transmittance *= 1 - wAxis * coverage(sp + extent.z*axis, r, shade, invExtent);
            transmittance *= 1 - wDiag * coverage(sp + extent.z*0.7*(axis + side), r, shade, invExtent);
            transmittance *= 1 - wOuter * coverage(sp + extent.z*(1.75*axis + 0.7*side), r, shade, invExtent);
            transmittance *= 1 - wOuter * coverage(sp + extent.z*(1.75*axis - 0.7*side), r, shade, invExtent);
            axis = side;
        }
    }
    // Premultiplied source-over, matching the alpha swap chain.
    return glyph + float4(shade.xxx,1) * ((1-glyph.a)*(1-transmittance));
}
