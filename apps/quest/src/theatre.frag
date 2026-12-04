// The theatre around the screen (docs/ARCHITECTURE.md § Media), drawn into each eye's swapchain
// as the world around the wearer: a dark cinema hall, its rows of seats stepping down to the
// screen, lit by the picture. Every pixel is a ray from the eye through it, intersected with the
// hall's planes and steps; only the seats are sphere-traced, inside each row's box. Colours are
// linear; the swapchain is sRGB and encodes them on write. `theatre.rs` puts the version, the
// precision and `glow(i)`, the picture's colour by thirds left to right, in front of this.

// Eye space to the tracking space: the columns are the eye's right, up and back.
uniform mat3 u_orient;
// The eye in the tracking space, metres, floor at y = 0.
uniform vec3 u_eye;
// The tangents of the field of view: left, right, down, up.
uniform vec4 u_tan;
// The hall's frame in the tracking space: its origin's x and z, and its forward's x and z.
uniform vec4 u_place;
// The screen: width along its curve, height, its middle's height, and its distance.
uniform vec4 u_screen;
// The screen's cylinder; 0 when flat.
uniform float u_radius;
// 1 while the screen's layer is up and covers its place; 0 while the hall fades out without it.
uniform float u_up;
// The side walls' x, the ceiling's y, the back wall's z and the front wall's z.
uniform vec4 u_room;
// The wearer's row's floor, the rise of each row ahead and of each behind, and the pit's floor.
uniform vec4 u_floor;
// The rows ahead, and how far from the middle the seats go.
uniform vec2 u_seats;
// 0..1 as the picture comes and goes; at 0 the scene is `u_rest`, the placeholder's colour.
uniform float u_fade;
uniform vec3 u_rest;
in vec2 v_pos;
out vec4 color;

const float PI = 3.14159265;
// hall.rs's PITCH_M, SEAT_TOP_M, SEAT_BACK_M and ROWS_BEHIND.
const float PITCH = 1.1;
const float SEAT_TOP = 0.95;
const float SEAT_BACK = 0.32;
const float ROWS_BEHIND = 3.0;
// From one seat to the next along a row.
const float SEAT_W = 0.56;
const float FAR = 1e4;
const float SCONCE_GAP = 3.0;

const vec3 SEAT = vec3(0.16, 0.022, 0.026);
const vec3 CARPET = vec3(0.042, 0.038, 0.046);
const vec3 WALL = vec3(0.060, 0.050, 0.048);
const vec3 DRAPE = vec3(0.10, 0.018, 0.022);
const vec3 VELVET = vec3(0.006);
const vec3 CEILING = vec3(0.022, 0.022, 0.026);
// The step lights, and the least light the hall ever has, as if its house lights were at their
// lowest.
const vec3 WARM = vec3(1.0, 0.52, 0.2);
const vec3 HOUSE = vec3(0.010, 0.008, 0.0065);

// The screen as three lights, one a third of it each: centre, facing, and area.
vec3 light_at[3];
vec3 light_facing[3];
float light_area;
// The mean of the three, for the light the hall throws back.
vec3 bounce;
// The picture's light is stronger the smaller the screen, as the eye would adapt to it.
float exposure;

float hash(vec2 p) {
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// The floor of row `r`: 0 the wearer's, negative ahead, positive behind; past the front row,
// the pit.
float level(float r) {
    if (r > 0.0) {
        return u_floor.x + min(r, ROWS_BEHIND) * u_floor.z;
    }
    if (-r <= u_seats.x) {
        return u_floor.x + r * u_floor.y;
    }
    return u_floor.w;
}

float row_of(float z) {
    return clamp(floor(z / PITCH + 0.5), -u_seats.x - 1.0, ROWS_BEHIND);
}

float round_box(vec3 p, vec3 half_size, float r) {
    vec3 q = abs(p) - half_size + r;
    return length(max(q, 0.0)) + min(max(q.x, max(q.y, q.z)), 0.0) - r;
}

// The seats of a row, in the row's frame: x across, y up from its floor, z from the backs'
// plane, the seats facing -z.
float seats(vec3 p, float r) {
    float last = floor(u_seats.y / SEAT_W);
    float id = clamp(floor(p.x / SEAT_W + 0.5), -last, last);
    // The wearer's own seat is where they are.
    if (r == 0.0 && id == 0.0) {
        id = p.x < 0.0 ? -1.0 : 1.0;
    }
    vec3 q = vec3(p.x - id * SEAT_W, p.y, p.z);
    // The back leans away a little from the one sitting.
    vec3 b = q - vec3(0.0, 0.68, 0.0);
    b.z -= (q.y - 0.42) * 0.14;
    float back = round_box(b, vec3(0.245, 0.27, 0.055), 0.05);
    float cushion = round_box(q - vec3(0.0, 0.42, -0.27), vec3(0.24, 0.07, 0.22), 0.05);
    vec3 a = vec3(abs(q.x) - SEAT_W * 0.5, q.y - 0.33, q.z + 0.2);
    float arm = round_box(a, vec3(0.032, 0.31, 0.25), 0.025);
    return min(min(back, cushion), arm);
}

vec3 seat_normal(vec3 p, float r) {
    const vec2 e = vec2(0.004, -0.004);
    return normalize(e.xyy * seats(p + e.xyy, r) + e.yyx * seats(p + e.yyx, r) +
                     e.yxy * seats(p + e.yxy, r) + e.xxx * seats(p + e.xxx, r));
}

// What the picture throws onto a surface at `p` facing `n`: each third as a lit rectangle,
// its form factor kept finite near it.
vec3 screen_light(vec3 p, vec3 n) {
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 3; i++) {
        vec3 v = light_at[i] - p;
        float d2 = dot(v, v);
        vec3 l = v * inversesqrt(d2);
        float towards = max(dot(n, l) * 0.95 + 0.05, 0.0);
        float from = max(dot(light_facing[i], -l), 0.0);
        sum += glow(i) * (light_area * towards * from / (PI * d2 + light_area));
    }
    return sum;
}

// The light from the step lights at the aisles' ends of the riser behind a floor at `p`.
vec3 step_glow(vec3 p, float r) {
    float riser = (r + 0.5) * PITCH;
    if (r >= ROWS_BEHIND || level(r + 1.0) <= level(r) + 0.01) {
        return vec3(0.0);
    }
    float x = u_seats.y + 0.42;
    vec3 at = vec3(p.x < 0.0 ? -x : x, level(r) + 0.07, riser - 0.03);
    vec3 v = at - p;
    float d2 = dot(v, v);
    return WARM * 0.0016 / (d2 + 0.015);
}

// What one pixel `px` wide covers of a surface facing `n`, `t` along the ray `d`.
float footprint(float px, float t, vec3 n, vec3 d) {
    return px * t / max(abs(dot(n, d)), 0.15);
}

vec3 lit(vec3 albedo, vec3 p, vec3 n) {
    return albedo * (screen_light(p, n) * exposure + bounce * 0.06 + HOUSE);
}

// The ray's first hit on the stepped floor before `far`: its distance, and its normal in `n`.
float floor_hit(vec3 o, vec3 d, float far, out vec3 n, out float hit_row) {
    float r = row_of(o.z);
    float t0 = 0.0;
    float step_dir = d.z > 0.0 ? 1.0 : -1.0;
    for (int i = 0; i < 12; i++) {
        float y = level(r);
        bool last = (step_dir > 0.0 && r >= ROWS_BEHIND) ||
                    (step_dir < 0.0 && r <= -u_seats.x - 1.0);
        float edge = (r + 0.5 * step_dir) * PITCH;
        float t1 = (last || abs(d.z) < 1e-5) ? FAR : (edge - o.z) / d.z;
        if (d.y < 0.0) {
            float th = (y - o.y) / d.y;
            if (th >= t0 && th <= t1 && th < far) {
                n = vec3(0.0, 1.0, 0.0);
                hit_row = r;
                return th;
            }
        }
        if (t1 >= far) {
            break;
        }
        float next = r + step_dir;
        if (o.y + d.y * t1 < level(next)) {
            n = vec3(0.0, 0.0, -step_dir);
            hit_row = next;
            return t1;
        }
        r = next;
        t0 = t1;
    }
    return FAR;
}

// The hall's walls and ceiling: the distance to the first, its normal in `n`, which in `wall`:
// 0 a side, 1 the ceiling, 2 the back, 3 the front.
float room_hit(vec3 o, vec3 d, out vec3 n, out int wall) {
    float t = FAR;
    if (abs(d.x) > 1e-5) {
        float side = d.x > 0.0 ? u_room.x : -u_room.x;
        t = (side - o.x) / d.x;
        n = vec3(-sign(d.x), 0.0, 0.0);
        wall = 0;
    }
    if (d.y > 1e-5) {
        float tc = (u_room.y - o.y) / d.y;
        if (tc < t) {
            t = tc;
            n = vec3(0.0, -1.0, 0.0);
            wall = 1;
        }
    }
    if (abs(d.z) > 1e-5) {
        float tz = ((d.z > 0.0 ? u_room.z : u_room.w) - o.z) / d.z;
        if (tz < t) {
            t = tz;
            n = vec3(0.0, 0.0, -sign(d.z));
            wall = d.z > 0.0 ? 2 : 3;
        }
    }
    return t;
}

// Where the ray meets the picture, as 0..1 across it, or -1.
float screen_hit(vec3 o, vec3 d, out float t) {
    vec4 s = u_screen;
    vec3 p;
    float across;
    if (u_radius <= 0.0) {
        if (d.z >= -1e-5) {
            return -1.0;
        }
        t = (-s.w - o.z) / d.z;
        p = o + d * t;
        across = p.x / s.x + 0.5;
    } else {
        vec2 c = vec2(0.0, -s.w + u_radius);
        vec2 oc = o.xz - c;
        float a = dot(d.xz, d.xz);
        float b = dot(oc, d.xz);
        float k = dot(oc, oc) - u_radius * u_radius;
        float disc = b * b - a * k;
        if (disc < 0.0 || a < 1e-6) {
            return -1.0;
        }
        t = (-b + sqrt(disc)) / a;
        p = o + d * t;
        across = atan(p.x - c.x, -(p.z - c.y)) * u_radius / s.x + 0.5;
    }
    if (t <= 0.0 || abs(p.y - s.z) > s.y * 0.5 || across < 0.0 || across > 1.0) {
        return -1.0;
    }
    return across;
}

// The side walls' sconces, dimmed for the film: each washes the wall above it with a little
// warm light.
vec3 sconce(vec3 p, vec3 albedo, float foot) {
    // The first is on the panels just past the drapes.
    float first = u_room.w + 3.8;
    float last = floor((u_room.z - 1.2 - first) / SCONCE_GAP);
    float k = clamp(floor((p.z - first) / SCONCE_GAP + 0.5), 0.0, last);
    float dz = p.z - (first + k * SCONCE_GAP);
    float dy = p.y - (u_floor.x + 2.1);
    float spread = 0.03 + 0.12 * max(dy, 0.0);
    float wash = exp(-dz * dz / spread) * (dy > 0.0 ? exp(-dy * 0.9) : exp(dy * 9.0));
    float w = max(foot, 0.002);
    vec2 q = abs(vec2(dz, dy + 0.06)) - vec2(0.07, 0.06);
    float fixture = 1.0 - smoothstep(-w, w, max(q.x, q.y));
    return WARM * (albedo * wash * 0.9 + fixture * 0.035);
}

// `foot` is how much of the surface one pixel covers, in metres; what is finer is smoothed away.
vec3 shade_room(vec3 p, vec3 n, int wall, float foot) {
    float above = p.y - level(row_of(p.z));
    float corner = smoothstep(0.0, 0.6, above);
    if (wall == 0) {
        // Drapes along the walls by the screen, fabric panels behind them.
        float drape = 1.0 - smoothstep(u_room.w + 2.6, u_room.w + 3.2, p.z);
        float fold = sin(p.z * 2.0 * PI / 0.42);
        float blur = clamp(1.0 - foot * 6.0, 0.0, 1.0);
        vec3 fn = normalize(n + vec3(0.0, 0.0, fold * 0.55 * blur * drape));
        float seam = abs(fract(p.z / 1.6 + 0.5) - 0.5) * 1.6;
        float seam_w = max(foot, 0.004);
        float panel = mix(0.55, 1.0, smoothstep(0.0, 0.012 + seam_w, seam));
        vec3 albedo = mix(WALL * mix(1.0, panel, 1.0 - drape), DRAPE, drape);
        return lit(albedo, p, fn) * mix(0.35, 1.0, corner) + sconce(p, albedo, foot);
    }
    if (wall == 1) {
        return lit(CEILING, p, n);
    }
    if (wall == 2) {
        // The projection booth's port, a dim warm window high in the back wall.
        vec2 q = abs(vec2(p.x, p.y - (u_room.y - 0.9))) - vec2(0.32, 0.18);
        float w = max(foot, 0.002);
        float port = 1.0 - smoothstep(-w, w, max(q.x, q.y));
        float seam = abs(fract(p.x / 1.6 + 0.5) - 0.5) * 1.6;
        float panel = mix(0.55, 1.0, smoothstep(0.0, 0.012 + max(foot, 0.004), seam));
        return lit(WALL * panel, p, n) * mix(0.35, 1.0, corner) +
               port * (WARM * 0.015 + bounce * 0.35);
    }
    // The front wall: the picture's spill about the screen ties it to the hall.
    vec2 q = abs(vec2(p.x, p.y - u_screen.z)) - u_screen.xy * 0.5;
    float e = length(max(q, 0.0));
    return lit(VELVET, p, n) + bounce * 0.04 * exp(-e / 0.35);
}

vec3 shade_floor(vec3 p, vec3 n, float r, float foot) {
    vec3 col = lit(CARPET, p, n);
    if (n.y > 0.5) {
        // Under the seats, and by the walls, the floor sees less of the screen.
        float aisle = smoothstep(u_seats.y + 0.1, u_seats.y + 0.4, abs(p.x));
        float seated = r == 0.0 && abs(p.x) < SEAT_W * 0.5 ? 0.0 : 1.0;
        float has_seats = (-r <= u_seats.x && r <= ROWS_BEHIND) ? seated : 0.0;
        float under = 1.0 - has_seats * (1.0 - aisle) *
                                (1.0 - smoothstep(0.45, 0.85, (r * PITCH + SEAT_BACK) - p.z));
        float wall = smoothstep(0.0, 0.5, u_room.x - abs(p.x));
        col *= mix(0.25, 1.0, under) * mix(0.4, 1.0, wall);
        col += CARPET * step_glow(p, r) * 60.0;
    } else {
        // A riser: its step lights at the aisles' ends.
        float x = abs(p.x) - (u_seats.y + 0.42);
        float y = p.y - (min(level(r), level(r + n.z)) + 0.07);
        float w = max(foot, 0.002);
        float h = w;
        float lamp = (1.0 - smoothstep(0.07 - w, 0.07 + w, abs(x))) *
                     (1.0 - smoothstep(0.018 - h, 0.018 + h, abs(y)));
        col += WARM * lamp * 1.2;
    }
    return col;
}

void main() {
    vec2 tangent = vec2(mix(u_tan.x, u_tan.y, v_pos.x), mix(u_tan.z, u_tan.w, v_pos.y));
    vec3 world = normalize(u_orient * vec3(tangent, -1.0));
    // Into the hall's frame: x right, y up, the screen down -z.
    vec2 fwd = u_place.zw;
    vec2 right = vec2(-fwd.y, fwd.x);
    vec3 o = vec3(dot(u_eye.xz - u_place.xy, right), u_eye.y, -dot(u_eye.xz - u_place.xy, fwd));
    vec3 d = vec3(dot(world.xz, right), world.y, -dot(world.xz, fwd));
    // The angle a pixel spans, for smoothing what is smaller than one.
    float px = length(fwidth(d));

    float third = u_screen.x / 3.0;
    light_area = third * u_screen.y;
    for (int i = 0; i < 3; i++) {
        float k = float(i - 1);
        if (u_radius <= 0.0) {
            light_at[i] = vec3(k * third, u_screen.z, -u_screen.w);
            light_facing[i] = vec3(0.0, 0.0, 1.0);
        } else {
            float a = k * third / u_radius;
            vec3 c = vec3(0.0, u_screen.z, -u_screen.w + u_radius);
            light_at[i] = c + u_radius * vec3(sin(a), 0.0, -cos(a));
            light_facing[i] = vec3(-sin(a), 0.0, cos(a));
        }
    }
    bounce = (glow(0) + glow(1) + glow(2)) / 3.0;
    exposure = 4.0 * sqrt(max(1.0, 6.0 / (u_screen.x * u_screen.y)));

    vec3 col;
    float ts;
    float across = u_up > 0.5 ? screen_hit(o, d, ts) : -1.0;
    if (across >= 0.0) {
        float x = across * 3.0 - 0.5;
        col = mix(mix(glow(0), glow(1), clamp(x, 0.0, 1.0)), glow(2), clamp(x - 1.0, 0.0, 1.0));
    } else {
        vec3 rn;
        int wall;
        float t = room_hit(o, d, rn, wall);
        vec3 fn;
        float fr;
        float tf = floor_hit(o, d, t, fn, fr);
        vec3 back;
        float tend;
        if (tf < t) {
            back = shade_floor(o + d * tf, fn, fr, footprint(px, tf, fn, d));
            tend = tf;
        } else {
            back = shade_room(o + d * t, rn, wall, footprint(px, t, rn, d));
            tend = t;
        }

        // The rows, nearest first, each traced inside its box; a near miss covers a share of the
        // pixel, so that the seats' edges are smooth.
        vec3 acc = vec3(0.0);
        float clear = 1.0;
        float toward = d.z < 0.0 ? -1.0 : 1.0;
        float rows = toward < 0.0 ? u_seats.x : ROWS_BEHIND;
        for (int i = 0; i < 8; i++) {
            float r = toward * float(i);
            if (float(i) > rows || clear < 0.02) {
                break;
            }
            float f = level(r);
            float zb = r * PITCH + SEAT_BACK;
            vec3 lo = vec3(-u_seats.y - 0.1, f, zb - 0.56);
            vec3 hi = vec3(u_seats.y + 0.1, f + SEAT_TOP + 0.02, zb + 0.12);
            vec3 inv = 1.0 / d;
            vec3 ta = (lo - o) * inv;
            vec3 tb = (hi - o) * inv;
            vec3 tmin = min(ta, tb);
            vec3 tmax = max(ta, tb);
            float enter = max(max(tmin.x, tmin.y), max(tmin.z, 0.0));
            float leave = min(min(tmax.x, tmax.y), min(tmax.z, tend));
            if (enter >= leave) {
                continue;
            }
            vec3 base = vec3(0.0, f, zb);
            float t = enter;
            float nearest = 1e9;
            float at = enter;
            bool hit = false;
            for (int j = 0; j < 28; j++) {
                float dist = seats(o + d * t - base, r);
                float ratio = dist / (px * t);
                if (ratio < nearest) {
                    nearest = ratio;
                    at = t;
                }
                if (ratio < 0.05) {
                    hit = true;
                    break;
                }
                t += dist;
                if (t > leave) {
                    break;
                }
            }
            float cover = hit ? 1.0 : clamp(1.0 - nearest, 0.0, 1.0);
            if (cover > 0.0) {
                vec3 p = o + d * at;
                vec3 n = seat_normal(p - base, r);
                vec3 seat = lit(SEAT, p, n);
                acc += clear * cover * seat;
                clear *= 1.0 - cover;
            }
        }
        col = acc + clear * back;
        // A little haze between the eyes and what they see, lit by the picture.
        col += bounce * 0.0025 * min(tend, 12.0);
    }

    // Dithered by half an sRGB step, so that the dark gradients do not band.
    vec3 srgb = pow(max(col, 0.0), vec3(1.0 / 2.2));
    srgb += (hash(gl_FragCoord.xy) - 0.5) / 255.0;
    col = pow(max(srgb, 0.0), vec3(2.2));
    color = vec4(mix(u_rest, col, u_fade), 1.0);
}
