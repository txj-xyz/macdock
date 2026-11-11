#version 440
// "Liquid Glass" panel: a rounded rectangle rendered from a signed distance
// field with a tinted body, a directional specular rim (light from the top
// left, with a weaker counter-highlight bottom right), a lensing band along
// the inner edge, a hairline outline and a soft drop shadow. The actual
// frosting (blur + saturation) is done by KWin behind the surface.

// All colour uniforms arrive premultiplied (Qt converts QColor that way).
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 itemSize;      // item size in logical pixels
    float radius;       // corner radius of the glass shape
    float margin;       // space reserved around the shape for the shadow
    float rimWidth;     // width of the specular rim
    float dpr;          // device pixel ratio (for crisp anti-aliasing)
    float lensAmount;   // 0..1: painted lensing band (off when KWin refracts for real)
    vec4 tint;          // body colour
    vec4 rimColor;      // specular highlight colour
    vec4 borderColor;   // hairline outline colour
    vec4 shadowColor;   // drop shadow colour
};

float sdRoundBox(vec2 p, vec2 b, float r)
{
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

vec2 roundBoxNormal(vec2 p, vec2 b, float r)
{
    vec2 q = abs(p) - b + r;
    vec2 n;
    if (q.x > 0.0 && q.y > 0.0)
        n = normalize(q);
    else if (q.x > q.y)
        n = vec2(1.0, 0.0);
    else
        n = vec2(0.0, 1.0);
    return n * sign(p + 1e-6);
}

vec4 over(vec4 top, vec4 bottom)
{
    // premultiplied "source over"
    return top + bottom * (1.0 - top.a);
}

void main()
{
    vec2 pos = qt_TexCoord0 * itemSize;
    vec2 center = itemSize * 0.5;
    vec2 halfSize = max(itemSize * 0.5 - vec2(margin), vec2(1.0));
    float r = min(radius, min(halfSize.x, halfSize.y));
    vec2 p = pos - center;

    float d = sdRoundBox(p, halfSize, r);
    float px = 1.0 / max(dpr, 1.0);
    float inside = clamp(0.5 - d / px, 0.0, 1.0);

    // --- soft drop shadow (only visible outside the body)
    float shadowSpread = max(margin, 1.0);
    float ds = sdRoundBox(p - vec2(0.0, shadowSpread * 0.22), halfSize, r);
    float sigma = shadowSpread * 0.45;
    float sh = exp(-pow(max(ds, 0.0), 2.0) / (2.0 * sigma * sigma)) * (1.0 - inside);
    vec4 shadow = shadowColor * sh;

    // --- glass body
    // a gentle vertical sheen: brighter near the top
    float yIn = clamp((p.y + halfSize.y) / (2.0 * halfSize.y), 0.0, 1.0);
    vec4 col = (tint + vec4(vec3(0.06) * (1.0 - yIn) * rimColor.a * tint.a, 0.0)) * inside;

    // --- lensing band: light bends at the rim of a thick glass slab
    float lensWidth = max(rimWidth * 5.0, 4.0);
    float lens = (1.0 - smoothstep(0.0, lensWidth, -d)) * inside;
    col = over(rimColor * 0.10 * lensAmount * lens, col);

    // --- directional specular rim
    vec2 n = roundBoxNormal(p, halfSize, r);
    vec2 L = normalize(vec2(-0.55, -1.0));
    float key = pow(max(dot(n, L), 0.0), 1.6);
    float fill = pow(max(dot(n, -L), 0.0), 2.5) * 0.55;
    float rimBand = (1.0 - smoothstep(rimWidth * 0.35, rimWidth + px, -d)) * inside;
    float rimA = rimBand * clamp(0.22 + 0.78 * key + fill, 0.0, 1.0);
    col = over(rimColor * rimA, col);

    // --- hairline outline just outside the body
    float outline = clamp(0.5 - abs(d - px * 0.5) / px, 0.0, 1.0);
    col = over(col, borderColor * outline);

    fragColor = over(col, shadow) * qt_Opacity;
}
