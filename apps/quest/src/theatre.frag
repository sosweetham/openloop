// The theatre around the screen (docs/ARCHITECTURE.md § Media): the shading of the cinema hall
// whose meshes `hall.rs` builds, drawn into each eye's swapchain as the world around the wearer
// and lit by the picture. Positions and normals are in the hall's frame: x right, y up, the screen
// down -z, the tracking space's floor at y = 0. Where the screen is the nearest thing, the hall is
// clear and the screen's layer under it shows. Colours are linear and premultiplied; the swapchain
// is sRGB and encodes them on write. `theatre.rs` puts the version, the precision, `glow(i)`, the
// picture's colour by thirds left to right, and `hall::shader_constants` in front of this.

// The eye, for the haze.
uniform vec3 u_eye;
// The screen: width along its curve, height, its middle's height, and its distance.
uniform vec4 u_screen;
// The side walls' x, the ceiling's y, the back wall's z and the front wall's z.
uniform vec4 u_room;
// The wearer's row's floor, the rise of each row ahead and of each behind, and the pit's floor.
uniform vec4 u_floor;
// The rows ahead, and how far from the middle the seats go.
uniform vec2 u_seats;
// The picture's thirds as lights (`hall::screen_lights`): each middle, with the area of each in
// w, and the way each faces.
uniform vec4 u_light_at[3];
uniform vec4 u_light_facing[3];
// The picture's light is stronger the smaller the screen, as the eye would adapt to it.
uniform float u_exposure;
// 0..1: the house lights, up while there is no picture to light the hall.
uniform float u_house;
// 0..1 as the picture comes and goes; at 0 the scene is `u_rest`, the placeholder's colour.
uniform float u_fade;
uniform vec3 u_rest;
in vec3 v_p;
in vec3 v_n;
// The material, the row, and how much light it takes: `hall::Vertex::info`.
flat in vec3 v_info;
out vec4 color;

const float PI = 3.14159265;
const float SCONCE_GAP = 3.0;

const vec3 SEAT_COLOUR = vec3(0.16, 0.022, 0.026);
const vec3 CARPET = vec3(0.042, 0.038, 0.046);
const vec3 PANEL = vec3(0.060, 0.050, 0.048);
const vec3 DRAPE_COLOUR = vec3(0.10, 0.018, 0.022);
const vec3 VELVET = vec3(0.006);
const vec3 CEILING_COLOUR = vec3(0.022, 0.022, 0.026);
// The step lights and sconces, and the least light the hall ever has, as if its house lights
// were at their lowest.
const vec3 WARM = vec3(1.0, 0.52, 0.2);
const vec3 HOUSE = vec3(0.010, 0.008, 0.0065);
// The house lights up, from above: a warm white that shows the hall before the picture does.
const vec3 HOUSE_UP = vec3(0.36, 0.31, 0.25);

vec3 film[3];
// The mean of the three, for the light the hall throws back.
vec3 bounce;

float hash(vec2 p) {
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// The floor of row `r`: 0 the wearer's, negative ahead, positive behind; past the front row,
// the pit. `hall::Hall::level`.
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

// What the picture throws onto a surface at `p` facing `n`: each third as a lit rectangle,
// its form factor kept finite near it.
vec3 screen_light(vec3 p, vec3 n) {
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 3; i++) {
        vec3 v = u_light_at[i].xyz - p;
        float d2 = dot(v, v);
        vec3 l = v * inversesqrt(d2);
        float towards = max(dot(n, l) * 0.95 + 0.05, 0.0);
        float from = max(dot(u_light_facing[i].xyz, -l), 0.0);
        float area = u_light_at[i].w;
        sum += film[i] * (area * towards * from / (PI * d2 + area));
    }
    return sum;
}

vec3 lit(vec3 albedo, vec3 p, vec3 n) {
    vec3 house = u_house * HOUSE_UP * (0.35 + 0.65 * max(n.y, 0.0) + 0.25 * max(-n.z, 0.0));
    return albedo * (screen_light(p, n) * u_exposure + bounce * 0.06 + HOUSE + house);
}

// Velvet catches the light at a grazing angle more than face on.
vec3 velvet(vec3 albedo, vec3 p, vec3 n) {
    float grazing = 1.0 - abs(dot(n, normalize(u_eye - p)));
    return lit(albedo, p, n) * (0.85 + 0.9 * grazing * grazing * grazing);
}

// The light from the step lights at the aisles' ends of the riser behind a floor at `p`.
vec3 step_glow(vec3 p, float r) {
    if (r >= ROWS_BEHIND || level(r + 1.0) <= level(r) + 0.01) {
        return vec3(0.0);
    }
    float x = u_seats.y + 0.42;
    vec3 at = vec3(p.x < 0.0 ? -x : x, level(r) + 0.07, (r + 0.5) * PITCH - 0.03);
    vec3 v = at - p;
    return WARM * 0.0016 / (dot(v, v) + 0.015);
}

// The side walls' sconces, dimmed for the film and brighter with the house lights: each washes
// the wall above it with a little warm light.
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
    return WARM * (albedo * wash * 0.9 + fixture * 0.035) * (1.0 + 3.0 * u_house);
}

// Seams between the walls' fabric panels, `along` the wall, smoothed over a pixel's `foot`.
float panel(float along, float foot) {
    float seam = abs(fract(along / 1.6 + 0.5) - 0.5) * 1.6;
    return mix(0.55, 1.0, smoothstep(0.0, 0.012 + max(foot, 0.004), seam));
}

// `foot` is how much of the surface one pixel covers, in metres; what is finer is smoothed away.
vec3 shade_room(vec3 p, vec3 n, int material, float foot) {
    float corner = smoothstep(0.0, 0.6, p.y - level(row_of(p.z)));
    if (material == WALL) {
        vec3 albedo = PANEL * panel(p.z, foot);
        return lit(albedo, p, n) * mix(0.35, 1.0, corner) + sconce(p, albedo, foot);
    }
    if (material == DRAPE) {
        return velvet(DRAPE_COLOUR, p, n) * mix(0.35, 1.0, corner);
    }
    if (material == CEILING) {
        return lit(CEILING_COLOUR, p, n);
    }
    if (material == BACK_WALL) {
        // The projection booth's port, a dim warm window high in the back wall.
        vec2 q = abs(vec2(p.x, p.y - (u_room.y - 0.9))) - vec2(0.32, 0.18);
        float w = max(foot, 0.002);
        float port = 1.0 - smoothstep(-w, w, max(q.x, q.y));
        return lit(PANEL * panel(p.x, foot), p, n) * mix(0.35, 1.0, corner) +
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
        // A riser, `r` the row above it: its step lights at the aisles' ends.
        float x = abs(p.x) - (u_seats.y + 0.42);
        float y = p.y - (level(r - 1.0) + 0.07);
        float w = max(foot, 0.002);
        float lamp = (1.0 - smoothstep(0.07 - w, 0.07 + w, abs(x))) *
                     (1.0 - smoothstep(0.018 - w, 0.018 + w, abs(y)));
        col += WARM * lamp * 1.2;
    }
    return col;
}

void main() {
    int material = int(v_info.x + 0.5);
    if (material == SCREEN) {
        color = vec4(0.0);
        return;
    }
    for (int i = 0; i < 3; i++) {
        film[i] = glow(i);
    }
    bounce = (film[0] + film[1] + film[2]) / 3.0;
    vec3 p = v_p;
    vec3 n = normalize(v_n);
    float foot = length(fwidth(p));
    vec3 col;
    if (material == SEAT) {
        float shade = v_info.z * mix(0.45, 1.0, smoothstep(0.0, 0.5, p.y - level(v_info.y)));
        col = velvet(SEAT_COLOUR * shade, p, n);
    } else if (material == FLOOR || material == RISER) {
        col = shade_floor(p, n, v_info.y, foot);
    } else {
        col = shade_room(p, n, material, foot);
    }
    // A little haze between the eyes and what they see, lit by the picture.
    col += bounce * 0.0025 * min(distance(p, u_eye), 12.0);

    // Dithered by half an sRGB step, so that the dark gradients do not band.
    vec3 srgb = pow(max(col, 0.0), vec3(1.0 / 2.2));
    srgb += (hash(gl_FragCoord.xy) - 0.5) / 255.0;
    col = pow(max(srgb, 0.0), vec3(2.2));
    color = vec4(mix(u_rest, col, u_fade), 1.0);
}
