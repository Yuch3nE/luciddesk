// Apple Regular Liquid Glass D3D11 pass (all coordinates in physical pixels).
// Pipeline: mip-assisted 5-tap strength-dependent blur across the
// entire glass surface -> circleMap convex lens with 3D radial curvature &
// 5-band corner-focused spectral dispersion -> vibrancy, Light/Dark crystal
// tint, colored dual-arc glare and Fresnel rim.
// Frame-uniform terms (blur LOD, bevel geometry, theme ramp, reciprocals) are
// precomputed once per panel on CPU in shader.rs::GlassConstants.
cbuffer Glass : register(b0) {
    float2 halfSize;
    float radius;
    float invHeight;

    float2 origin;       // panel top-left relative to the placed wallpaper
    float2 invImageSize; // 1.0 / displayed imageSize

    float3 letterbox;
    float tile;

    float bevel;
    float invBevel;
    float gradRadius;
    float refractionAmount;

    float glassBlur;
    float softLod;
    float baseLod;
    float bodySat;

    float3 themeColor;
    float themeBase;

    float themeGradSigned;
    float skySheenCurve;
    float skySheenConst;
    float satStrength;

    float opticsEnabled; // 1.0 for normal Liquid Glass, 0.0 for crisp test mode
    float invHalfArea;
    float glareFactor;
    float darkRimFactor;
};
Texture2D wallpaper : register(t0);
SamplerState linearClamp : register(s0);

float4 vertex(uint id : SV_VertexID) : SV_Position {
    return float4(id == 2 ? 3 : -1, id == 1 ? 3 : -1, 0, 1);
}

float3 sampleWallpaper(float2 pixel, float lod, bool clampEdge) {
    float2 uv = (origin + pixel) * invImageSize;
    if (tile > 0) {
        uv = frac(uv);
    } else if (clampEdge) {
        uv = saturate(uv);
    } else if (any(uv < 0) || any(uv > 1)) {
        return letterbox;
    }
    float4 c = wallpaper.SampleLevel(linearClamp, uv, lod);
    return c.rgb + (1 - c.a) * letterbox;
}

// Fast 5-tap mip-assisted quincunx Gaussian filter. Also returns the center
// tap so the bevel dispersion path avoids a redundant 10th texture fetch.
float3 sampleSoft(
    float2 pixel,
    float lod,
    bool clampEdge,
    out float3 centerSample
) {
    centerSample = sampleWallpaper(pixel, lod, clampEdge);
    if (glassBlur <= 0.35) return centerSample;
    float3 sum = centerSample * 0.28;
    static const float2 ring[4] = {
        float2( 0.7206,  0.2985),
        float2(-0.2985,  0.7206),
        float2(-0.7206, -0.2985),
        float2( 0.2985, -0.7206)
    };
    [unroll]
    for (int i = 0; i < 4; ++i) {
        sum += sampleWallpaper(pixel + ring[i] * glassBlur, lod, clampEdge) * 0.18;
    }
    return sum;
}

float3 applyVibrancy(float3 color, float saturation) {
    float luma = dot(color, float3(0.2126, 0.7152, 0.0722));
    return saturate(lerp(luma.xxx, color, saturation));
}

// Apple / Kyant0 convex meniscus curve: zero slope at interior boundary (t = 0)
// and steep curved-glass wrap toward the outer lip (t -> 1).
float circleMap(float t) {
    return 1.0 - sqrt(max(1.0 - t * t, 0.0));
}

float4 pixel(float4 position : SV_Position) : SV_Target {
    float2 p = position.xy - halfSize;
    float2 q = abs(p) - halfSize + radius;
    float2 corner = max(q, 0);
    float len = length(corner);
    float depth = radius - len - min(max(q.x, q.y), 0);

    // Check whether the unrefracted pixel sits inside the wallpaper image so
    // refracted rays clamp smoothly at monitor edges instead of pulling black.
    float2 baseUv = (origin + position.xy) * invImageSize;
    bool insideImage = (tile > 0) || (all(baseUv >= 0) && all(baseUv <= 1));

    float t = saturate(1.0 - depth * invBevel);
    float vy = saturate(position.y * invHeight);
    float themeAlpha = saturate(themeBase + themeGradSigned * (vy * 2.0 - 1.0));
    float invVy = 1.0 - vy;
    float skySheen = skySheenCurve * invVy * invVy + skySheenConst;

    if (t <= 0) {
        float3 unusedCenter;
        float3 body = sampleSoft(position.xy, softLod, insideImage, unusedCenter);
        if (opticsEnabled > 0.5) {
            body = applyVibrancy(body, bodySat);
            body = lerp(body, themeColor, themeAlpha);
            body = lerp(body, float3(1, 1, 1), skySheen);
        }
        return float4(body, 1);
    }

    float clear = smoothstep(0.02, 0.96, t);

    // Continuous outward SDF gradient with 3D radial depthEffect curvature
    // (inspired by Kyant0/AndroidLiquidGlass), smooth across all corner radii.
    float2 qg = abs(p) - halfSize + gradRadius;
    float2 cg = max(qg, 0);
    float lg = length(cg);
    float blend = smoothstep(-bevel, bevel, qg.x - qg.y);
    float2 curved = cg / max(lg, 0.001);
    float2 sdfGrad = sign(p) * lerp(float2(blend, 1.0 - blend), curved, smoothstep(0, gradRadius, lg));
    float2 radial = p / max(length(p), 1.0);
    float2 grad = normalize(sdfGrad + 0.22 * radial);

    // Outward convex lens sampling (coord + d * grad) pulls external scenery
    // smoothly around the curved glass lip and is strictly fold-free at any strength.
    float d = circleMap(t) * refractionAmount;
    float2 refractedPos = position.xy + grad * d;

    // Uniformly blurred base sample + 5-band chromatic dispersion delta reusing
    // sampleSoft's center tap (9 taps total in bevel, zero redundant fetches).
    float3 center;
    float3 base = sampleSoft(refractedPos, softLod, insideImage, center);

    float quadrant = abs(p.x * p.y) * invHalfArea;
    float dispersionScale = (0.14 + 0.34 * quadrant) * satStrength;
    float2 dispersed = grad * (d * dispersionScale);

    float3 cRed    = sampleWallpaper(refractedPos + dispersed,        softLod, insideImage);
    float3 cYellow = sampleWallpaper(refractedPos + dispersed * 0.45, softLod, insideImage);
    float3 cCyan   = sampleWallpaper(refractedPos - dispersed * 0.45, softLod, insideImage);
    float3 cBlue   = sampleWallpaper(refractedPos - dispersed,        softLod, insideImage);

    float3 spectral = float3(
        0.60 * cRed.r + 0.40 * cYellow.r,
        0.22 * cYellow.g + 0.56 * center.g + 0.22 * cCyan.g,
        0.40 * cCyan.b + 0.60 * cBlue.b
    );
    float3 ray = saturate(base + (spectral - center));

    // Apply vibrancy (continuous with interior body at t -> 0, subtle jewel lift at rim).
    ray = applyVibrancy(ray, bodySat + 0.18 * clear * satStrength);

    // Reuse integer/cheap powers of t instead of multiple transcendental pow() calls.
    float t2 = t * t;
    float t3 = t2 * t;
    float t4 = t2 * t2;
    float t6 = t4 * t2;
    float t8 = t4 * t4;

    // Curved-lip Fresnel environment reflection (tight edge concentration).
    float fresnelGeo = t4 * sqrt(t);
    float2 mirror = position.xy + grad * (bevel * 0.65 * t);
    float envLod = max(0, baseLod + 1.25 * (1.0 - 0.3 * t));
    float3 environment = sampleWallpaper(mirror, envLod, insideImage);
    float fresnel = (0.03 + 0.32 * fresnelGeo) * satStrength;
    float3 color = lerp(ray, environment, clear * fresnel);

    if (opticsEnabled > 0.5) {
        // Keep the crystal tint seamless from interior into the bevel, easing
        // gently only at the outer lip (t^3) so no inner frame seam appears.
        color = lerp(color, themeColor, saturate(themeAlpha * (1.0 - 0.16 * t3)));

        // Crisp colored dual-arc specular glare hugging the outer 3-4 DIP lip.
        float lightDot = dot(grad, normalize(float2(-0.64, -0.77)));
        float posDot = saturate(lightDot);
        float negDot = saturate(-lightDot);
        float keyArc = posDot * posDot * posDot;
        float negDot2 = negDot * negDot;
        float backArc = negDot2 * negDot2 * 0.58;
        float glareGeo = t6 * sqrt(t);
        float glareWeight = (keyArc + backArc) * glareGeo * glareFactor;
        float3 coloredGlare = saturate(lerp(applyVibrancy(ray, 1.35) * 1.60 + 0.26, float3(1, 1, 1), 0.48));
        color = lerp(color, coloredGlare, glareWeight);

        // Whisper-thin dark silhouette contour along neutral edges (crisper in
        // Light mode so glass panes separate cleanly over bright wallpapers).
        float darkRim = (1.0 - abs(lightDot)) * t8 * darkRimFactor;
        color *= 1.0 - darkRim;

        // Smooth top-down translucent glass sheen matching the interior body.
        color = lerp(color, float3(1, 1, 1), skySheen * (1.0 - 0.30 * t3));
    }

    return float4(color, 1);
}
