#version 300 es
// The music's visualizers (docs/ARCHITECTURE.md § Media), drawn into each eye's swapchain as the
// world around the wearer: every pixel is a ray from the eye through it, so the scene is in
// stereo and the compositor reprojects it like any other. Colours are linear; the swapchain is
// sRGB and encodes them on write.
precision highp float;

// Eye space to the tracking space: the columns are the eye's right, up and back.
uniform mat3 u_orient;
// The eye in the tracking space, metres, floor at y = 0.
uniform vec3 u_eye;
// The tangents of the field of view: left, right, down, up.
uniform vec4 u_tan;
uniform float u_time;
// Loudness by band, low to high, 0..1.
uniform float u_bands[32];
// Bass, mids, treble, and the beat, 0..1.
uniform vec4 u_levels;
uniform vec3 u_palette[3];
// 0 aurora, 1 bars, 2 nebula.
uniform int u_mode;
// 0..1 as the music starts and stops; at 0 the scene is `u_rest`, the placeholder's colour.
uniform float u_fade;
uniform vec3 u_rest;
in vec2 v_pos;
out vec4 color;

const float TAU = 6.2831853;
const float RING_M = 3.6;
const int BARS = 64;

float hash(vec3 p) {
    p = fract(p * vec3(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.x + p.y) * p.z);
}

float noise(vec3 p) {
    vec3 i = floor(p);
    vec3 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = mix(hash(i), hash(i + vec3(1, 0, 0)), f.x);
    float b = mix(hash(i + vec3(0, 1, 0)), hash(i + vec3(1, 1, 0)), f.x);
    float c = mix(hash(i + vec3(0, 0, 1)), hash(i + vec3(1, 0, 1)), f.x);
    float d = mix(hash(i + vec3(0, 1, 1)), hash(i + vec3(1, 1, 1)), f.x);
    return mix(mix(a, b, f.y), mix(c, d, f.y), f.z);
}

float fbm(vec3 p) {
    float sum = 0.0;
    float amplitude = 0.5;
    for (int i = 0; i < 3; i++) {
        sum += amplitude * noise(p);
        p = p * 2.07 + 1.7;
        amplitude *= 0.5;
    }
    return sum;
}

// A band's level at x, 0..1 from the lowest band to the highest.
float band(float x) {
    float f = clamp(x, 0.0, 1.0) * 31.0;
    int i = int(floor(f));
    return mix(u_bands[i], u_bands[min(i + 1, 31)], fract(f));
}

vec3 stars(vec3 d) {
    vec3 p = d * 260.0;
    vec3 cell = floor(p);
    float h = hash(cell);
    if (h < 0.992) {
        return vec3(0.0);
    }
    vec3 centre = cell + 0.5 + 0.3 * (vec3(hash(cell + 1.3), hash(cell + 2.7), hash(cell + 4.1)) - 0.5);
    float twinkle = 0.65 + 0.35 * sin(u_time * (1.5 + 3.0 * h) + h * 50.0);
    // smoothstep's edges go low to high: GLSL ES leaves them reversed undefined.
    float light = (1.0 - smoothstep(0.0, 0.45, length(p - centre))) * twinkle * (h - 0.992) * 125.0;
    return vec3(0.9, 0.95, 1.0) * light * (1.0 + u_levels.z);
}

vec3 night(vec3 d) {
    float up = d.y;
    vec3 sky = mix(vec3(0.002, 0.003, 0.012), vec3(0.008, 0.014, 0.045), smoothstep(-0.1, 0.9, up));
    return sky + stars(d) * smoothstep(0.0, 0.15, up);
}

// The curtains' light along `d`, which looks above the horizon.
vec3 curtains(vec3 d) {
    float azimuth = atan(d.x, -d.z);
    float around = fract(azimuth / TAU + 0.5);
    float elevation = asin(clamp(d.y, 0.0, 1.0));
    float sway = u_time * 0.1;
    float base = 0.2 + 0.06 * sin(azimuth * 2.0 + sway)
        + 0.1 * (noise(vec3(azimuth * 2.5, sway, 0.0)) - 0.5);
    float level = band(0.12 + 0.5 * abs(around * 2.0 - 1.0));
    float energy = 0.1 + 0.65 * level + 0.45 * u_levels.w;
    float rays = 0.2 + 0.8 * noise(vec3(azimuth * 22.0, u_time * 0.3, 1.0));
    float height = elevation - base;
    float fall = 5.5 - 2.5 * u_levels.y;
    float curtain = exp(-max(height, 0.0) * fall) * smoothstep(-0.05, 0.03, height);
    vec3 tint = mix(u_palette[0], u_palette[2], smoothstep(0.0, 0.3, height));
    return tint * curtain * rays * rays * energy;
}

// Curtains of light over a still lake, swaying with the mids and flaring with the beat.
vec3 aurora(vec3 d) {
    float up = d.y;
    float horizon = exp(-abs(up) * 18.0) * (0.03 + 0.1 * u_levels.x);
    if (up >= 0.0) {
        return night(d) + curtains(d) + u_palette[1] * horizon;
    }
    vec3 mirrored = vec3(d.x, -up, d.z);
    return (night(mirrored) + curtains(mirrored)) * 0.3 + u_palette[1] * horizon;
}

// Where `o + t d` leaves the ring's cylinder, or -1.
float ring(vec3 o, vec3 d) {
    float a = dot(d.xz, d.xz);
    float b = dot(o.xz, d.xz);
    float c = dot(o.xz, o.xz) - RING_M * RING_M;
    float disc = b * b - a * c;
    if (a < 1e-6 || disc < 0.0) {
        return -1.0;
    }
    return (-b + sqrt(disc)) / a;
}

// A bar's colour where the ray meets the ring at `p`, or its glow above it; alpha is how much of
// the bar itself is there.
vec4 bar(vec3 p) {
    float around = fract(atan(p.x, -p.z) / TAU + 0.5) * float(BARS);
    int k = int(floor(around));
    // The bands rise around the ring and come back down, so its two halves mirror.
    int half_k = k < BARS / 2 ? k : BARS - 1 - k;
    float level = band(float(half_k) / float(BARS / 2 - 1));
    float top = 0.06 + 2.4 * level * level;
    float across = abs(fract(around) - 0.5);
    float inside = 1.0 - smoothstep(0.26, 0.32, across);
    vec3 tint = mix(u_palette[0], u_palette[1], smoothstep(0.0, 1.8, p.y));
    tint = mix(tint, u_palette[2], smoothstep(1.4, 2.5, p.y));
    float lit = 0.8 + 1.2 * u_levels.w;
    if (p.y >= 0.0 && p.y <= top) {
        return vec4(tint * lit * (0.35 + 0.65 * p.y / max(top, 0.01)), inside);
    }
    float glow = exp(-max(p.y - top, 0.0) * 3.0) * inside * 0.1 * level;
    return vec4(tint * glow * lit, 0.0);
}

// A ring of bars around the wearer, one per band, standing on a dark floor that reflects them.
vec3 bars(vec3 o, vec3 d) {
    vec3 col = night(d);
    // The floor's rings, measured where every pixel is still in step: fwidth is undefined inside
    // a branch that pixels take or not by their own direction. A ray that never meets the floor
    // is taken to meet it far off, and does not use them.
    float floor_t = -o.y / min(d.y, -1e-4);
    float f = length((o + floor_t * d).xz) * 1.2;
    float edge = max(1.5 * fwidth(f), 1e-5);
    float t = ring(o, d);
    if (t > 0.0) {
        vec4 hit = bar(o + t * d);
        col = mix(col + hit.rgb, hit.rgb, hit.a);
    }
    if (d.y < 0.0) {
        if (floor_t > 0.0 && (t < 0.0 || floor_t < t)) {
            vec3 p = o + floor_t * d;
            vec3 floor_col = vec3(0.002, 0.0025, 0.005);
            float rings = 1.0 - smoothstep(0.0, edge, abs(fract(f + 0.5) - 0.5));
            floor_col += u_palette[1] * rings * 0.04 * (0.3 + u_levels.x);
            vec3 bounced = vec3(d.x, -d.y, d.z);
            float back = ring(p, bounced);
            if (back > 0.0) {
                vec4 seen = bar(p + back * bounced);
                floor_col += seen.rgb * seen.a * 0.22 * exp(-back * 0.35);
            }
            col = floor_col;
        }
    }
    return col;
}

// Clouds of the album's colours in the dark, slowly folding, brightening with the music.
vec3 nebula(vec3 d) {
    vec3 p = d * 2.4 + vec3(0.0, u_time * 0.02, u_time * 0.035);
    vec2 q = vec2(fbm(p), fbm(p + vec3(5.2, 1.3, 2.8)));
    float n = fbm(p + 2.4 * vec3(q, q.x) + u_levels.x * 0.5);
    vec3 col = mix(u_palette[0], u_palette[1], smoothstep(0.35, 0.65, q.x));
    col = mix(col, u_palette[2], smoothstep(0.55, 0.75, n));
    float cloud = smoothstep(0.3, 0.75, n);
    float light = cloud * cloud * cloud * (0.35 + 0.9 * u_levels.y + 0.7 * u_levels.w);
    return col * light + night(d);
}

void main() {
    vec2 tangent = vec2(mix(u_tan.x, u_tan.y, v_pos.x), mix(u_tan.z, u_tan.w, v_pos.y));
    vec3 d = normalize(u_orient * vec3(tangent, -1.0));
    vec3 col;
    if (u_mode == 0) {
        col = aurora(d);
    } else if (u_mode == 1) {
        col = bars(u_eye, d);
    } else {
        col = nebula(d);
    }
    color = vec4(mix(u_rest, col, u_fade), 1.0);
}
