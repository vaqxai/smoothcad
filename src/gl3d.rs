//! GPU renderer for the 3D view (egui paint callback over glow: WebGL2 on the web, OpenGL natively).
//! A real depth buffer replaces the painter's algorithm, so faces never draw in the wrong order.

use eframe::glow::{self, HasContext};

/// Interleaved vertex: position (3), normal (3), colour RGBA (4).
pub const STRIDE: usize = 10;

pub struct Gl3 {
    program: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
}

/// Geometry for one frame.
#[derive(Default)]
pub struct Frame3 {
    /// Opaque triangles.
    pub tris: Vec<f32>,
    /// Translucent triangles (glass), drawn after the opaque pass without depth writes.
    pub glass: Vec<f32>,
    /// Edge lines (CAD outline).
    pub lines: Vec<f32>,
    pub mvp: [f32; 16],
    pub eye: [f32; 3],
}

impl Frame3 {
    pub fn push_lines(&mut self, segs: &[[[f64; 3]; 2]]) {
        let ec = [0.08, 0.08, 0.10, 1.0];
        for s in segs {
            vert(&mut self.lines, s[0], [0.0, 0.0, 1.0], ec);
            vert(&mut self.lines, s[1], [0.0, 0.0, 1.0], ec);
        }
    }

    pub fn push_poly(&mut self, pts: &[[f64; 3]], rgba: [f32; 4], edges: bool) {
        if pts.len() < 3 {
            return;
        }
        let n = normal(pts);
        let target = if rgba[3] < 0.99 { &mut self.glass } else { &mut self.tris };
        for i in 1..pts.len() - 1 {
            for p in [pts[0], pts[i], pts[i + 1]] {
                vert(target, p, n, rgba);
            }
        }
        if edges {
            let ec = [0.08, 0.08, 0.10, 1.0];
            for i in 0..pts.len() {
                vert(&mut self.lines, pts[i], n, ec);
                vert(&mut self.lines, pts[(i + 1) % pts.len()], n, ec);
            }
        }
    }
}

fn vert(out: &mut Vec<f32>, p: [f64; 3], n: [f32; 3], c: [f32; 4]) {
    out.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32, n[0], n[1], n[2], c[0], c[1], c[2], c[3]]);
}

fn normal(p: &[[f64; 3]]) -> [f32; 3] {
    let a = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
    let b = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
    let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-12);
    [(c[0] / l) as f32, (c[1] / l) as f32, (c[2] / l) as f32]
}

const VS: &str = r#"
in vec3 a_pos;
in vec3 a_nrm;
in vec4 a_col;
uniform mat4 u_mvp;
uniform vec3 u_eye;
uniform float u_bias;
out vec3 v_nrm;
out vec4 v_col;
void main() {
    v_nrm = a_nrm;
    v_col = a_col;
    // edge lines are pulled a tiny, distance-relative step toward the eye so they win the
    // depth test against their own face without bleeding through neighbouring geometry
    gl_Position = u_mvp * vec4(a_pos + (u_eye - a_pos) * u_bias, 1.0);
}
"#;

const FS: &str = r#"
in vec3 v_nrm;
in vec4 v_col;
uniform float u_lit;
out vec4 o_col;
void main() {
    vec3 l = normalize(vec3(0.45, -0.6, 0.75));
    float d = abs(dot(normalize(v_nrm), l));           // two-sided lambert
    float sky = 0.5 + 0.5 * abs(normalize(v_nrm).z);    // hemispheric ambient
    float k = mix(1.0, 0.38 + 0.12 * sky + 0.5 * d, u_lit);
    vec3 c = v_col.rgb * k;
    o_col = vec4(c * v_col.a, v_col.a);                 // premultiplied, matches egui blending
}
"#;

impl Gl3 {
    pub fn new(gl: &glow::Context) -> Option<Gl3> {
        let header = if cfg!(target_arch = "wasm32") { "#version 300 es\nprecision highp float;\n" } else { "#version 330\n" };
        unsafe {
            let program = gl.create_program().ok()?;
            let mut shaders = vec![];
            for (kind, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
                let s = gl.create_shader(kind).ok()?;
                gl.shader_source(s, &format!("{header}{src}"));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    log::error!("3D shader compile error: {}", gl.get_shader_info_log(s));
                    return None;
                }
                gl.attach_shader(program, s);
                shaders.push(s);
            }
            gl.bind_attrib_location(program, 0, "a_pos");
            gl.bind_attrib_location(program, 1, "a_nrm");
            gl.bind_attrib_location(program, 2, "a_col");
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                log::error!("3D program link error: {}", gl.get_program_info_log(program));
                return None;
            }
            for s in shaders {
                gl.detach_shader(program, s);
                gl.delete_shader(s);
            }
            let vao = gl.create_vertex_array().ok()?;
            let vbo = gl.create_buffer().ok()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let st = (STRIDE * 4) as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, st, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, st, 12);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, st, 24);
            gl.bind_vertex_array(None);
            Some(Gl3 { program, vao, vbo })
        }
    }

    pub fn paint(&self, gl: &glow::Context, f: &Frame3) {
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_matrix_4_f32_slice(gl.get_uniform_location(self.program, "u_mvp").as_ref(), false, &f.mvp);
            let lit = gl.get_uniform_location(self.program, "u_lit");
            let bias = gl.get_uniform_location(self.program, "u_bias");
            gl.uniform_3_f32(gl.get_uniform_location(self.program, "u_eye").as_ref(), f.eye[0], f.eye[1], f.eye[2]);
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));

            // depth only inside our viewport (egui has already set the scissor to it)
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.disable(glow::CULL_FACE);

            let draw = |data: &[f32], mode: u32| {
                if data.is_empty() {
                    return;
                }
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, as_bytes(data), glow::STREAM_DRAW);
                gl.draw_arrays(mode, 0, (data.len() / STRIDE) as i32);
            };
            gl.uniform_1_f32(bias.as_ref(), 0.0);
            gl.uniform_1_f32(lit.as_ref(), 1.0);
            gl.disable(glow::BLEND);
            draw(&f.tris, glow::TRIANGLES);
            gl.uniform_1_f32(bias.as_ref(), 0.00012);
            gl.uniform_1_f32(lit.as_ref(), 0.0);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            draw(&f.lines, glow::LINES);
            // glass: blended, depth-tested, no depth writes
            gl.uniform_1_f32(bias.as_ref(), 0.0);
            gl.uniform_1_f32(lit.as_ref(), 1.0);
            gl.depth_mask(false);
            draw(&f.glass, glow::TRIANGLES);

            gl.depth_mask(true);
            gl.disable(glow::DEPTH_TEST);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }
}

fn as_bytes(v: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding; the slice is reinterpreted as its raw bytes for upload.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

/// Column-major perspective × look-at (z up).
pub fn mvp(eye: [f64; 3], fwd: [f64; 3], right: [f64; 3], up: [f64; 3], fovy: f64, aspect: f64, near: f64, far: f64) -> [f32; 16] {
    let d = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // view matrix rows: right, up, -fwd
    let v = [
        [right[0], right[1], right[2], -d(right, eye)],
        [up[0], up[1], up[2], -d(up, eye)],
        [-fwd[0], -fwd[1], -fwd[2], d(fwd, eye)],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let f = 1.0 / (fovy / 2.0).tan();
    let p = [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, (far + near) / (near - far), 2.0 * far * near / (near - far)],
        [0.0, 0.0, -1.0, 0.0],
    ];
    let mut out = [0f32; 16];
    for r in 0..4 {
        for c in 0..4 {
            let s: f64 = (0..4).map(|k| p[r][k] * v[k][c]).sum();
            out[c * 4 + r] = s as f32; // column-major
        }
    }
    out
}
