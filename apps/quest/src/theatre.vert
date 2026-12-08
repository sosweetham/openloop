// The hall's meshes (`hall.rs`), from the hall's frame to an eye's clip space. The screen's
// triangles are drawn with `u_lift`, how far it has risen from where it was placed.
uniform mat4 u_clip;
uniform float u_lift;
layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec3 a_info;
out vec3 v_p;
out vec3 v_n;
flat out vec3 v_info;
void main() {
    vec3 p = a_position + vec3(0.0, u_lift, 0.0);
    v_p = p;
    v_n = a_normal;
    v_info = a_info;
    gl_Position = u_clip * vec4(p, 1.0);
}
