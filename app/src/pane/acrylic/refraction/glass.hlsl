// All positions and distances are in physical desktop pixels.
cbuffer Glass : register(b0) {
    float2 size;
    float radius;
    float dpi;
    float2 origin;       // panel top-left relative to the placed wallpaper
    float2 imageSize;    // displayed size, after fit/fill/stretch
    float3 letterbox;
    float tile;
    float blurLevel;
    float3 padding;
};
Texture2D wallpaper : register(t0);
SamplerState linearClamp : register(s0);

float4 vertex(uint id : SV_VertexID) : SV_Position {
    return float4(id == 2 ? 3 : -1, id == 1 ? 3 : -1, 0, 1);
}

float3 sampleWallpaper(float2 pixel, float lod) {
    float2 uv = (origin + pixel) / imageSize;
    if (tile > 0) uv = frac(uv);
    else if (any(uv < 0) || any(uv > 1)) return letterbox;
    float4 c = wallpaper.SampleLevel(linearClamp, uv, lod);
    return c.rgb + (1 - c.a) * letterbox;
}

// Snell's law for a normally viewed, curved air/glass interface. Return
// lateral travel per unit height to the plane behind the glass.
float slope(float2 normal, float eta) {
    float2 ray = refract(float2(0, -1), normal, eta);
    return -ray.x / max(-ray.y, 0.1);
}

float4 pixel(float4 position : SV_Position) : SV_Target {
    float2 p = position.xy - size * 0.5;
    float2 q = abs(p) - size * 0.5 + radius;
    float2 corner = max(q, 0);
    float len = length(corner);
    float depth = radius - len - min(max(q.x, q.y), 0);
    // Use the actual radius on round corners. Square panes still need a
    // small roll along straight edges, so soften their diagonals below.
    float bevel = min(clamp(radius, 12 * dpi, 21 * dpi), min(size.x, size.y) * 0.4);
    float t = saturate(1 - depth / max(bevel, 1));
    float clear = smoothstep(0.06, 0.93, t);
    // Preserve the wallpaper's luminance and detail. Only the curved
    // perimeter needs extra samples for RGB dispersion and reflections.
    float lod = max(0, blurLevel - 0.6 * clear);
    if (t <= 0) return float4(sampleWallpaper(position.xy, lod), 1);

    // Keep the normal continuous where the side and corner meet. At small
    // radii, ease the transition across the interior diagonal too.
    float blend = smoothstep(-bevel, bevel, q.x - q.y);
    float2 curved = corner / max(len, 0.001);
    // Retain the shorter vector at the diagonal. Renormalizing it makes
    // neighboring rays cross when the radius is smaller than the bevel.
    float2 axis = sign(p) * lerp(float2(blend, 1 - blend), curved, smoothstep(0, bevel, len));

    // A small base thickness gives the rim optical depth even on a
    // perfectly clear face. Ease the path to zero toward the flat center.
    float sine = 0.86 * t;
    float2 normal = float2(sine, sqrt(1 - sine * sine));
    float2 travel = axis * ((0.7 * bevel + 4.0 * max(depth, 0)) * t);
    float3 ray;
    ray.r = sampleWallpaper(position.xy - travel * slope(normal, 1.0 / 1.46), lod).r;
    ray.g = sampleWallpaper(position.xy - travel * slope(normal, 1.0 / 1.52), lod).g;
    ray.b = sampleWallpaper(position.xy - travel * slope(normal, 1.0 / 1.58), lod).b;

    // Only a soft trace of the surroundings reaches the lip. The compositor
    // supplies the single directional highlight for both live and still glass.
    float2 mirror = position.xy + axis * (2 * depth);
    if (tile == 0) mirror = clamp(mirror, -origin, imageSize - origin);
    float3 environment = sampleWallpaper(mirror, max(0, blurLevel - 0.5));
    float fresnel = 0.025 + 0.24 * (1 - normal.y) * (1 - normal.y);
    return float4(lerp(ray, environment, clear * fresnel), 1);
}
