#version 440
// Liquid Glass lens, ported from liquidglass.dev (vendor/liquidglass):
// lib/liquid-glass.js renderLensMap() + lib/glass-webgl.js FRAG.
//
// The web version bakes a displacement map (R/G = bend, B = rim highlight,
// A = coverage) and refracts an aligned copy of the backdrop through it. Here
// the same optics are evaluated per pixel, and the backdrop is the Plasma
// wallpaper drawn exactly where Plasma draws it on screen, so the glass bends
// what really is behind the dock.
//
// Optics (see vendor/liquidglass/skill/liquid-glass-web/references/optics.md):
//   surface height h(s) = (1 - (1 - s)^k)^(1/k), s = depth into the bezel
//   a vertical ray through a surface tilted by theta refracts to
//   asin(sin(theta) / ior); the lateral offset grows with tan(theta - refracted).
//   Convex glass samples from further inside near the rim (magnifies it).

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 itemSize;      // lens size, logical px
    vec2 origin;        // lens top-left on the screen, logical px
    vec4 wallRect;      // where the wallpaper is drawn on the screen (x, y, w, h), logical px
    vec4 bgColor;       // around a fitted / padded wallpaper (premultiplied)
    float tileMode;     // 1 = the wallpaper repeats
    float radius;       // corner radius
    float dpr;          // device pixel ratio (anti-aliasing)
    float refraction;   // maximum bend at the rim, px
    float bezel;        // curved rim width, fraction of the half short side (1 = dome)
    float curvature;    // rim profile exponent (2 circular, 4 squircle)
    float ior;          // index of refraction
    float profileMax;   // normalises the bend profile to 1 at its maximum
    float chroma;       // colour fringe: blue bends (1 + chroma)x as far as red
    float blur;         // frost, px (gaussian sigma)
    float lod;          // mip level matching the frost, to prefilter it
    float specular;     // rim highlight strength
    float specularWidth;// crisp rim line width, px (a softer glow reaches 5x)
    vec2 lightDir;      // towards the light (y down)
    vec4 tint;          // body tint (premultiplied)
    vec4 borderColor;   // hairline outline (premultiplied)
};

layout(binding = 1) uniform sampler2D source;

float sdRoundBox(vec2 p, vec2 b, float r)
{
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

// Outward normal of the rounded box at p.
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

// Normalised bend m(s) for s in [0, 1): profileTable() of liquid-glass.js.
float bendProfile(float s)
{
    s = min(s, 1.0 - 1e-6);
    float a = pow(1.0 - s, curvature);
    float slope = pow(1.0 - s, curvature - 1.0) * pow(max(1.0 - a, 1e-9), 1.0 / curvature - 1.0);
    float theta = atan(slope);
    float refracted = asin(sin(theta) / ior);
    return tan(theta - refracted) / profileMax;
}

vec4 wallpaperAt(vec2 screenPos)
{
    vec2 uv = (screenPos - wallRect.xy) / wallRect.zw;
    if (tileMode > 0.5)
        uv = fract(uv);
    else if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0))))
        return bgColor;
    // The wallpaper is decoded at ~1 texel per device pixel, so a bias picks
    // about mip level `lod` (and, unlike textureLod, works on every GLSL target).
    vec4 c = texture(source, uv, lod);
    // a translucent image sits on the background colour
    return c + bgColor * (1.0 - c.a);
}

// The frosted backdrop: a gaussian-weighted golden-angle spiral over a
// mip level that already averages most of the blur away.
vec3 frosted(vec2 screenPos)
{
    if (blur < 0.25)
        return wallpaperAt(screenPos).rgb;
    const int TAPS = 16;
    vec3 acc = vec3(0.0);
    float wsum = 0.0;
    float reach = blur * 2.2;
    for (int i = 0; i < TAPS; ++i) {
        float t = (float(i) + 0.5) / float(TAPS);
        float rad = sqrt(t) * reach;
        float ang = float(i) * 2.39996323;
        vec2 o = vec2(cos(ang), sin(ang)) * rad;
        float w = exp(-(rad * rad) / (2.0 * blur * blur));
        acc += wallpaperAt(screenPos + o).rgb * w;
        wsum += w;
    }
    return acc / wsum;
}

void main()
{
    vec2 pos = qt_TexCoord0 * itemSize;
    vec2 halfSize = itemSize * 0.5;
    vec2 p = pos - halfSize;
    float r = min(radius, min(halfSize.x, halfSize.y));

    float d = sdRoundBox(p, halfSize, r); // < 0 inside
    float aa = 1.0 / max(dpr, 1.0);       // one device pixel of anti-aliasing
    float alpha = clamp(0.5 - d / aa, 0.0, 1.0);
    if (alpha <= 0.0) {
        fragColor = vec4(0.0);
        return;
    }

    vec2 n = roundBoxNormal(p, halfSize, r);
    float inset = max(0.0, -d);
    float bez = max(0.5, bezel * min(halfSize.x, halfSize.y));
    float s = inset / bez;
    float m = s >= 1.0 ? 0.0 : bendProfile(s);
    vec2 bend = -n * m * refraction; // convex: sample towards the centre

    vec2 sp = origin + pos;
    vec3 col;
    if (chroma > 0.0) {
        col.r = frosted(sp + bend).r;
        col.g = frosted(sp + bend * (1.0 + chroma * 0.5)).g;
        col.b = frosted(sp + bend * (1.0 + chroma)).b;
    } else {
        col = frosted(sp + bend);
    }

    // Body tint (premultiplied "over").
    col = tint.rgb + col * (1.0 - tint.a);

    // Rim highlight: a crisp line plus a softer inner glow, brightest where the
    // rim faces the light, with a dimmer reflection on the far side.
    float specW = max(0.5, specularWidth);
    float crisp = max(0.0, 1.0 - inset / specW);
    float glow = max(0.0, 1.0 - inset / (specW * 5.0));
    float rim = specular * (crisp * crisp + 0.3 * glow * glow);
    float facing = dot(n, lightDir);
    float shade = 0.12 + 0.88 * (facing > 0.0 ? facing : -0.4 * facing);
    col = min(vec3(1.0), col + min(1.0, rim * shade));

    // Hairline just inside the edge, so the shelf reads on any wallpaper.
    float outline = clamp(1.0 - abs(d + aa * 0.5) / aa, 0.0, 1.0) * borderColor.a;
    col = mix(col, borderColor.rgb / max(borderColor.a, 1e-4), outline);

    fragColor = vec4(col * alpha, alpha) * qt_Opacity;
}
