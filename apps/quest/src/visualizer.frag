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
// Loudness by band, low to high, 0..1, and each band's held peak.
uniform float u_bands[32];
uniform float u_peaks[32];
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
const float PI = 3.1415927;
const vec3 UP = vec3(0.0, 1.0, 0.0);

float hash(vec3 p) {
    p = fract(p * vec3(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yxz + 33.33);
    return fract((p.x + p.y) * p.z);
}

float hash(vec2 p) {
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x),
        mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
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
    return sum / 0.875;
}

// The album's colours at full brightness: a dark cover still lights the scene in its own hues.
vec3 hue(int i) {
    vec3 c = max(u_palette[i], vec3(0.0));
    float m = max(max(c.r, c.g), c.b);
    return m > 1e-3 ? c / m : vec3(0.3, 0.4, 1.0);
}

// A band's level at x, 0..1 from the lowest band to the highest.
float band(float x) {
    float f = clamp(x, 0.0, 1.0) * 31.0;
    int i = int(floor(f));
    return mix(u_bands[i], u_bands[min(i + 1, 31)], fract(f));
}

// A bell of `width` around 0: pow of a negative base is undefined in GLSL ES.
float bell(float x, float width) {
    x /= width;
    return exp(-x * x);
}

// Seconds since the last beat, read back from its fall (scope.rs's BEAT_FADE_S).
float since_beat() {
    return -0.3 * log(max(u_levels.w, 0.01));
}

// The direction around the wearer, on the unit circle: noise of it has no seam behind them.
vec2 around(vec3 d) {
    return d.xz / max(length(d.xz), 1e-4);
}

// Stars on a grid of cells over the sky, `px` the angle a pixel spans. A star is never smaller
// than a pixel, and dims as it widens, so it neither shimmers nor vanishes as the head turns.
vec3 stars(vec3 d, float px) {
    const float CELLS = 180.0;
    vec3 p = d * CELLS;
    vec3 cell = floor(p);
    float h = hash(cell);
    if (h < 0.975) {
        return vec3(0.0);
    }
    float rank = (h - 0.975) / 0.025;
    vec3 centre = cell + 0.5 + 0.35 * (vec3(hash(cell + 1.3), hash(cell + 2.7), hash(cell + 4.1)) - 0.5);
    float size = 0.1;
    float blur = max(size, 0.8 * px * CELLS);
    float r = length(p - centre) / blur;
    float twinkle = 0.85 + 0.15 * sin(u_time * (0.7 + 1.3 * rank) + h * 90.0);
    float light = exp(-2.0 * r * r) * (size * size) / (blur * blur);
    vec3 tint = mix(vec3(1.0, 0.82, 0.62), vec3(0.7, 0.82, 1.0), fract(h * 37.0));
    return tint * light * twinkle * (0.05 + 1.6 * rank * rank * rank) * (1.0 + 0.6 * u_levels.z);
}

const vec3 HORIZON = vec3(0.006, 0.0075, 0.017);

vec3 night(vec3 d, float px) {
    float up = max(d.y, 0.0);
    vec3 sky = mix(HORIZON, vec3(0.0008, 0.001, 0.003), sqrt(up));
    return sky + stars(d, px) * smoothstep(0.0, 0.12, d.y);
}

// ---- Aurora --------------------------------------------------------------------------------

// The far hills' height above the horizon, radians, at `u` around.
float ridge(vec2 u) {
    return 0.012 + 0.05 * noise(u * 2.6 + 7.0) + 0.02 * noise(u * 7.3 + 3.0) + 0.006 * noise(u * 23.0);
}

// Three curtains of light, the nearest highest, each a lower rim with rays rising from it.
vec3 curtains(vec3 d, vec2 u, float px) {
    float elevation = asin(clamp(d.y, -1.0, 1.0));
    float x = abs(atan(u.x, -u.y)) / PI;
    float level = band(0.04 + 0.55 * x);
    float rising = 0.08 + 0.1 * u_levels.y + 0.05 * level;
    // The beat runs out along the curtains from straight ahead, both ways.
    float wave = bell(x * PI - since_beat() * 3.0, 0.25) * u_levels.w;
    float energy = 0.5 + 1.4 * level * level + 0.3 * u_levels.x;
    vec3 sum = vec3(0.0);
    for (int k = 0; k < 3; k++) {
        float layer = float(k);
        vec2 seed = vec2(3.1, 7.7) * (layer + 1.0);
        vec2 drift = vec2(0.018, -0.011) * u_time * (1.0 - 0.25 * layer);
        float fold = noise(u * 2.2 + seed + drift);
        float ripple = noise(u * 6.5 + seed.yx - drift * 2.0);
        float base = 0.24 - 0.07 * layer + 0.11 * (fold - 0.5) + 0.04 * (ripple - 0.5);
        float h = elevation - base;
        float presence = smoothstep(0.32, 0.72, noise(u * 1.7 + seed * 2.3 + drift * 0.6));
        // The rays bunch where the curtain folds, so the fold shows as brighter streaks.
        float twist = 1.6 * (fold - 0.5) + 0.5 * (ripple - 0.5);
        vec2 along = vec2(u.x * cos(twist) - u.y * sin(twist), u.x * sin(twist) + u.y * cos(twist));
        float rays = noise(along * 40.0 + seed + vec2(0.04 * u_time));
        float fine = noise(along * 110.0 - seed);
        float fine_fade = 1.0 - smoothstep(0.004, 0.01, px);
        // Where a pixel is wide, as in the lake's blurred mirror, the rays go to their mean.
        float coarse = smoothstep(0.004, 0.012, px);
        float streaks = 0.2 + 0.8 * mix(rays * rays, 0.36, coarse) + 0.35 * (fine - 0.5) * fine_fade;
        float below = exp(min(h, 0.0) / 0.015);
        float above = exp(-max(h, 0.0) / (rising * (1.0 - 0.2 * layer)));
        float rim = exp(-abs(h) / 0.03);
        vec3 tint = mix(hue(2), hue(0), smoothstep(0.0, 0.08, h));
        tint = mix(tint, hue(1), smoothstep(0.06, 0.28, h));
        tint = mix(tint, vec3(1.0), 0.25 * rim);
        float light = presence * streaks * below * (0.28 * above + 0.55 * rim * (1.0 + 1.5 * wave));
        sum += tint * light * (1.0 - 0.3 * layer);
    }
    return sum * energy * 1.4;
}

// The sky over the lake: night, the curtains, the hills, and the glow the curtains cast low
// over them all, so that the hills meet their own reflection at the shore.
vec3 aurora_sky(vec3 d, vec2 u, float hills, float px) {
    vec3 lights = curtains(d, u, px);
    float hill = 1.0 - smoothstep(hills - px, hills + px, d.y);
    vec3 ground = vec3(0.0015, 0.0018, 0.003) + hue(2) * 0.006 * exp(-max(hills - d.y, 0.0) * 120.0);
    vec3 col = mix(night(d, px) + lights, ground, hill);
    col += mix(hue(2), hue(0), 0.5) * 0.012 * (0.5 + u_levels.x) * exp(-max(d.y, 0.0) * 9.0);
    return col;
}

// Curtains of light over far hills and a still lake that mirrors them, the lake's ripples
// stirred by the bass and the curtains flaring along their rim with the beat.
vec3 aurora(vec3 o, vec3 d, float px) {
    vec2 u = around(d);
    float hills = ridge(u);
    if (d.y >= 0.0) {
        return aurora_sky(d, u, hills, px);
    }
    float t = o.y / max(-d.y, 1e-4);
    vec2 q = (o + t * d).xz;
    // Ripples fade with distance before they are finer than a pixel.
    float a = (0.02 + 0.02 * u_levels.x) / (1.0 + 0.35 * t);
    vec2 slope = vec2(0.0);
    slope += vec2(0.8, 0.6) * cos(dot(q, vec2(0.8, 0.6)) * 2.1 + u_time * 0.9);
    slope += vec2(-0.5, 0.86) * cos(dot(q, vec2(-0.5, 0.86)) * 3.3 + u_time * 1.3);
    slope += vec2(0.2, -0.98) * 0.6 * cos(dot(q, vec2(0.2, -0.98)) * 5.7 + u_time * 1.7);
    slope += vec2(-0.93, -0.37) * 0.4 * cos(dot(q, vec2(-0.93, -0.37)) * 8.9 + u_time * 2.3);
    vec3 n = normalize(vec3(-a * slope.x, 1.0, -a * slope.y));
    vec3 r = reflect(d, n);
    r.y = max(r.y, 1e-3);
    float facing = clamp(-dot(d, n), 0.0, 1.0);
    float fresnel = 0.03 + 0.97 * pow(1.0 - facing, 5.0);
    vec3 deep = vec3(0.0008, 0.0011, 0.0022);
    // The ripples blur the mirror: what it shows is softened as if seen through wide pixels.
    return deep + aurora_sky(r, u, hills, px * 8.0) * (0.12 + 0.75 * fresnel);
}

// ---- Bars ----------------------------------------------------------------------------------

const float RING_M = 3.0;
const int SLOTS = 64;
const float PILL_M = 0.085;
const float CAP_M = 0.045;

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

// The slot around the ring nearest the direction of `p`, and how far past its middle.
int slot(vec2 p, out float past) {
    float s = (atan(p.x, -p.y) / TAU) * float(SLOTS);
    past = fract(s) - 0.5;
    return (int(floor(s)) + SLOTS) % SLOTS;
}

// The bands rise around the ring from the front both ways and meet behind.
int band_at(int k) {
    return k < SLOTS / 2 ? k : SLOTS - 1 - k;
}

vec3 slot_centre(int k) {
    float a = (float(k) + 0.5) / float(SLOTS) * TAU;
    return vec3(sin(a), 0.0, -cos(a)) * RING_M;
}

float pill_top(float level) {
    return PILL_M * 2.0 + 0.06 + 2.0 * pow(level, 1.35);
}

vec3 pill_tint(int b) {
    float x = float(b) / 31.0;
    vec3 c = mix(hue(0), hue(1), smoothstep(0.0, 0.55, x));
    c = mix(c, hue(2), smoothstep(0.5, 1.0, x));
    return c;
}

// One pill of glass lit from inside and its peak's bead: premultiplied colour and cover, the
// distance along the ray in `t`, and the glow around them added to `glow`. `soft` widens the
// edges, blurring what the floor reflects. Unless `whole`, only the glow is added.
vec4 pill(vec3 o, vec3 d, int k, float px, float soft, bool whole, out float t, inout vec3 glow) {
    int b = band_at(k);
    float level = u_bands[b];
    float top = pill_top(level);
    vec3 base = slot_centre(k);
    vec3 a = base + vec3(0.0, PILL_M, 0.0);
    float span = top - 2.0 * PILL_M;
    // The nearest points of the ray and the pill's axis.
    vec3 oa = o - a;
    float bard = d.y;
    float s = clamp((oa.y - bard * dot(d, oa)) / max(1.0 - bard * bard, 1e-4), 0.0, span);
    float along = max(s * bard - dot(d, oa), 0.0);
    vec3 axis = a + vec3(0.0, s, 0.0);
    vec3 off = o + along * d - axis;
    float dist = length(off);
    // smoothstep's edges go strictly low to high: GLSL ES leaves them equal or reversed
    // undefined.
    float edge = max(px * along + soft, 1e-4);
    float cover = 1.0 - smoothstep(PILL_M - edge, PILL_M + edge, dist);
    vec3 tint = pill_tint(b);
    glow += tint * exp(-max(dist - PILL_M, 0.0) / 0.06) * (0.06 + 0.3 * level * level) * (1.0 - cover);

    float peak = max(u_peaks[b], level);
    vec3 bead = base + vec3(0.0, pill_top(peak) + 0.07, 0.0);
    vec3 ob = bead - o;
    float bead_t = max(dot(ob, d), 0.0);
    float bead_dist = length(ob - bead_t * d);
    float bead_edge = max(px * bead_t + soft, 1e-4);
    float bead_cover = (1.0 - smoothstep(CAP_M - bead_edge, CAP_M + bead_edge, bead_dist)) * smoothstep(0.0, 0.05, peak);
    glow += tint * exp(-bead_dist / 0.05) * 0.12 * peak * (1.0 - bead_cover);
    t = along;
    if (!whole) {
        return vec4(0.0);
    }

    float x = clamp(dist / PILL_M, 0.0, 1.0);
    float facing = sqrt(1.0 - x * x);
    vec3 side_axis = normalize(cross(UP, d) + vec3(1e-5));
    float side = dot(off, side_axis) / PILL_M;
    float fill = smoothstep(-0.2, 1.0, (axis.y - PILL_M) / max(top, 0.2));
    float lit = (0.08 + 0.55 * level) * (0.45 + 0.9 * fill) * (1.0 + 0.4 * u_levels.w * fill);
    vec3 body = tint * lit * (0.45 + 0.75 * facing);
    body += tint * pow(1.0 - facing, 3.0) * (0.12 + 0.6 * level);
    body += mix(tint, vec3(1.0), 0.6) * bell(side + 0.45, 0.13) * (0.06 + 0.3 * level);

    // The bead is a sphere glowing white-hot at its middle, its tint at its rim.
    float bx = clamp(bead_dist / CAP_M, 0.0, 1.0);
    float bead_facing = sqrt(1.0 - bx * bx);
    vec3 bead_tint = mix(tint, vec3(1.0), 0.25 + 0.5 * bead_facing * bead_facing) *
                     (0.25 + 1.1 * peak) * (0.35 + 0.65 * bead_facing);

    vec4 col = vec4(body * cover, cover);
    if (bead_cover > 0.0 && (cover < 0.5 || bead_t < along)) {
        col = vec4(mix(col.rgb, bead_tint, bead_cover), max(col.a, bead_cover));
        t = cover < 0.5 ? bead_t : t;
    }
    return col;
}

// The two pills either side of where the ray crosses the ring, nearer over farther, and the glow
// of the three nearest, so that it does not step where the nearer neighbour changes sides.
vec4 pills(vec3 o, vec3 d, float px, float soft, out float t, inout vec3 glow) {
    t = -1.0;
    float exit = ring(o, d);
    if (exit < 0.0) {
        return vec4(0.0);
    }
    float past;
    int k = slot((o + exit * d).xz, past);
    int other = (k + (past > 0.0 ? 1 : SLOTS - 1)) % SLOTS;
    float t0;
    float t1;
    vec4 near = pill(o, d, k, px, soft, true, t0, glow);
    vec4 far = pill(o, d, other, px, soft, true, t1, glow);
    float t2;
    int third = (k + (past > 0.0 ? SLOTS - 1 : 1)) % SLOTS;
    pill(o, d, third, px, soft, false, t2, glow);
    if (t1 < t0 && far.a > 0.0) {
        vec4 swap = near;
        near = far;
        far = swap;
        t0 = t1;
    }
    t = t0;
    return vec4(near.rgb + far.rgb * (1.0 - near.a), 1.0 - (1.0 - near.a) * (1.0 - far.a));
}

// Glowing mist lying on the floor, integrated along the ray to `t_end`.
vec3 mist(vec3 o, vec3 d, float t_end) {
    const float HEIGHT = 0.35;
    t_end = min(t_end, 40.0);
    float y_end = o.y + d.y * t_end;
    float thick = abs(d.y) < 1e-3
        ? t_end * exp(-o.y / HEIGHT)
        : HEIGHT * (exp(-o.y / HEIGHT) - exp(-y_end / HEIGHT)) / d.y;
    // Seen edge on, the layer would glow as a hard line along the horizon.
    return mix(hue(0), hue(1), 0.4) * min(thick, 1.5) * 0.02 * (0.35 + 0.8 * u_levels.x);
}

// A ring of glass pills around the wearer, one per band, each with its peak floating over it,
// standing in low mist on a black mirror floor.
vec3 bars(vec3 o, vec3 d, float px) {
    vec3 haze = mix(hue(0), hue(1), 0.5) * 0.02;
    vec3 col = night(d, px) + haze * exp(-max(d.y, 0.0) * 7.0);
    float end = 1e4;
    if (d.y < 0.0) {
        float t = o.y / -d.y;
        end = t;
        vec3 p = o + t * d;
        float past;
        int k = slot(p.xz, past);
        float level = u_bands[band_at(k)];
        float from_pill = length(p.xz - slot_centre(k).xz);
        float spill = exp(-from_pill * 2.2) * (0.05 + 0.6 * level * level);
        float halo = bell(length(p.xz) - RING_M, 0.9);
        col = vec3(0.0025, 0.0028, 0.004);
        col += pill_tint(band_at(k)) * (spill * 0.25 + halo * 0.012 * (0.4 + u_levels.x));
        vec3 r = vec3(d.x, -d.y, d.z);
        float facing = -d.y;
        float fresnel = 0.04 + 0.96 * pow(1.0 - facing, 5.0);
        if (length(p.xz) < RING_M) {
            float seen;
            vec3 glow = vec3(0.0);
            vec4 mirrored = pills(p, r, px, 0.01 + 0.03 * t, seen, glow);
            float fade = exp(-max(seen, 0.0) * r.y * 0.9);
            col += (mirrored.rgb + glow * 0.6) * fade * (0.18 + 0.5 * fresnel);
        }
        col = mix(col, HORIZON + haze, 1.0 - exp(-t * 0.15));
    }
    float hit;
    vec3 glow = vec3(0.0);
    vec4 front = pills(o, d, px, 0.0, hit, glow);
    if (hit > 0.0 && front.a > 0.0 && hit < end) {
        end = hit;
    }
    col = front.rgb + col * (1.0 - front.a) + glow;
    return col + mist(o, d, end);
}

// ---- Nebula --------------------------------------------------------------------------------

// Bright dust drifting on a sphere of `radius` around the wearer, near enough to stand out in
// stereo.
vec3 motes(vec3 o, vec3 d, float radius, float cells, float px) {
    vec3 oc = o - vec3(0.0, 1.5, 0.0);
    float b = dot(oc, d);
    float t = -b + sqrt(max(b * b - dot(oc, oc) + radius * radius, 0.0));
    vec3 s = (oc + t * d) / radius;
    float spin = u_time * 0.012 * (4.0 / radius);
    s.xz = vec2(s.x * cos(spin) - s.z * sin(spin), s.x * sin(spin) + s.z * cos(spin));
    vec3 p = s * cells;
    vec3 cell = floor(p);
    float h = hash(cell + radius);
    if (h < 0.9) {
        return vec3(0.0);
    }
    vec3 centre = cell + 0.5 + 0.5 * (vec3(hash(cell + 2.1), hash(cell + 5.3), hash(cell + 8.9)) - 0.5);
    float size = 0.08;
    float blur = max(size, 0.8 * px * t * cells / radius);
    float r = length(p - centre) / blur;
    float light = exp(-2.0 * r * r) * (size * size) / (blur * blur);
    vec3 tint = mix(hue(int(h * 300.0) % 3), vec3(1.0), 0.6);
    return tint * light * (0.6 + 0.4 * sin(u_time * 0.5 + h * 60.0)) * (0.15 + 0.9 * u_levels.z);
}

// Clouds of the album's colours, lit from within and crossed by dark dust, slowly folding; the
// bass swells them and each beat runs out through them from straight ahead.
vec3 nebula(vec3 o, vec3 d, float px) {
    vec3 p = d * 1.6 + vec3(0.0, u_time * 0.01, u_time * 0.017);
    vec2 q = vec2(fbm(p), fbm(p + vec3(5.2, 1.3, 2.8)));
    // fbm of three octaves rarely strays far from its middle: stretch it.
    q = smoothstep(0.2, 0.8, q);
    float raw = fbm(p * 2.3 + 1.4 * vec3(q, q.y) + 0.1 * u_levels.y);
    float n = smoothstep(0.22, 0.78, raw);
    float body = smoothstep(0.35, 0.95, 0.6 * q.x + 0.4 * n);
    // The gas's filaments are broad ridges of the unstretched detail field: taken after the
    // stretch they narrow into hard contour lines.
    float filament = pow(1.0 - abs(2.0 * raw - 1.0), 3.0) * body * 0.6;
    float core = smoothstep(0.5, 1.0, n) * body * body;
    float dust = smoothstep(0.45, 0.95, q.y) * (1.0 - core) * 0.6;
    vec3 tint = mix(hue(0), hue(1), smoothstep(0.3, 0.75, q.y));
    vec3 strand = mix(tint, hue(2), 0.5 * smoothstep(0.5, 0.9, q.x));
    float ahead = acos(clamp(-d.z, -1.0, 1.0));
    float wave = bell(ahead - since_beat() * 2.6, 0.3) * u_levels.w;
    float swell = (0.3 + 0.9 * u_levels.x + 0.5 * u_levels.y) * (1.0 + 0.7 * wave);
    vec3 light = tint * body * body * 0.03;
    light += strand * filament * (0.16 + 0.24 * u_levels.y);
    light += mix(strand, hue(1), 0.3) * core * core * 0.7;
    light *= swell * (1.0 - 0.85 * dust);
    vec3 col = night(d, px) * (1.0 - 0.9 * body) + light;
    col += motes(o, d, 3.0, 30.0, px) + motes(o, d, 6.0, 50.0, px);
    return col;
}

// Ordered noise of a triangular spread across about two steps of the 8-bit swapchain, so dark
// gradients do not band.
vec3 dither(vec3 col) {
    vec2 f = gl_FragCoord.xy;
    float a = fract(52.9829189 * fract(dot(f, vec2(0.06711056, 0.00583715))));
    float b = fract(52.9829189 * fract(dot(f + vec2(47.0, 17.0), vec2(0.06711056, 0.00583715))));
    vec3 encoded = pow(max(col, vec3(0.0)), vec3(1.0 / 2.2)) + (a + b - 1.0) / 255.0;
    return pow(max(encoded, vec3(0.0)), vec3(2.2));
}

void main() {
    vec2 tangent = vec2(mix(u_tan.x, u_tan.y, v_pos.x), mix(u_tan.z, u_tan.w, v_pos.y));
    vec3 d = normalize(u_orient * vec3(tangent, -1.0));
    // Measured where every pixel is still in step: fwidth is undefined inside a branch that
    // pixels take or not by their own direction.
    float px = length(fwidth(d));
    vec3 col;
    if (u_mode == 0) {
        col = aurora(u_eye, d, px);
    } else if (u_mode == 1) {
        col = bars(u_eye, d, px);
    } else {
        col = nebula(u_eye, d, px);
    }
    // A soft shoulder, so the brightest light rolls off instead of clipping to a flat colour.
    col = col / (1.0 + max(max(col.r, col.g), col.b) * 0.35);
    color = vec4(dither(mix(u_rest, col, u_fade)), 1.0);
}
