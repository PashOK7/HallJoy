//! GL/ES submission for the shared, horizontal page shutter. The source is
//! the already composited pane in the active framebuffer, never a screen
//! capture. No readback, vertical downsampling or control-level ghosts.
use super::{Blur, Pass};
#[cfg(not(target_os = "android"))]
use eframe::egui_glow;
use egui_glow::{
    CallbackFn, ShaderVersion,
    glow::{self, Context, HasContext as _},
};
use std::{
    cell::RefCell,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

thread_local! {
    static CACHE:RefCell<Option<Cache>>=const{RefCell::new(None)};
}

struct Cache {
    owner: Weak<Context>,
    gpu: Option<Filter>,
}

impl Cache {
    fn same(&self, gl: &Context) -> bool {
        std::ptr::eq(self.owner.as_ptr(), gl)
    }
}

fn prepare(slot: &mut Option<Cache>, gl: &Arc<Context>) {
    if !slot.as_ref().is_some_and(|c| c.same(gl)) {
        // Context loss destroys all native objects. Never delete
        // names from the old context after an Android surface restart.
        let gpu = Filter::new(gl)
            .map_err(|why| eprintln!("HallJoy tab filter: {why}"))
            .ok();
        *slot = Some(Cache {
            owner: Arc::downgrade(gl),
            gpu,
        });
    }
}

pub(crate) fn warmup(gl: &Arc<Context>) {
    CACHE.with_borrow_mut(|slot| prepare(slot, gl));
}

pub(super) fn callback(blur: Blur) -> CallbackFn {
    CallbackFn::new(move |mut info, painter| {
        info.viewport = info.viewport.intersect(info.clip_rect);
        let v = info.viewport_in_pixels();
        let region = [v.left_px, v.from_bottom_px, v.width_px, v.height_px];
        if v.width_px <= 0 || v.height_px <= 0 {
            return;
        }
        let gl = painter.gl();
        CACHE.with_borrow_mut(|slot| {
            prepare(slot, gl);
            if let Some(cache) = slot
                && let Some(filter) = cache.gpu.as_mut()
            {
                if let Err(why) = filter.draw(gl, region, blur, painter.intermediate_fbo()) {
                    eprintln!("HallJoy tab filter: {why}");
                    filter.release(gl);
                    cache.gpu = None;
                }
            }
        });
    })
}

pub(crate) fn destroy(gl: &Context) {
    CACHE.with_borrow_mut(|slot| {
        if slot.as_ref().is_some_and(|entry| entry.same(gl))
            && let Some(mut filter) = slot.take().and_then(|c| c.gpu)
        {
            filter.release(gl);
        }
    })
}

pub(crate) fn trim(gl: &Context) {
    CACHE.with_borrow_mut(|slot| {
        if let Some(c) = slot
            && c.same(gl)
            && let Some(filter) = &mut c.gpu
            && filter.full.texture.is_some()
            && filter.used.elapsed() >= Duration::from_secs(2)
        {
            filter.full.release(gl);
            filter.small.release(gl);
        }
    })
}

#[derive(Default)]
struct Image {
    texture: Option<glow::Texture>,
    size: [u32; 2],
}

impl Image {
    fn reserve(&mut self, gl: &Context, [w, h]: [u32; 2]) -> Result<(), String> {
        if self.size[0] >= w && self.size[1] >= h {
            return Ok(());
        }
        let size = [w.next_multiple_of(64), h.next_multiple_of(64)];
        // SAFETY: this is a private single-level RGBA texture. All source
        // rectangles fit the rounded allocation. Nothing is mapped to the CPU.
        unsafe {
            if self.texture.is_none() {
                self.texture = Some(gl.create_texture()?);
                gl.bind_texture(glow::TEXTURE_2D, self.texture);
                for attr in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, attr, glow::LINEAR as i32);
                }
                for attr in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, attr, glow::CLAMP_TO_EDGE as i32);
                }
            } else {
                gl.bind_texture(glow::TEXTURE_2D, self.texture);
            }
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA as i32,
                size[0] as i32,
                size[1] as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            self.size = size;
        }
        Ok(())
    }
    fn release(&mut self, gl: &Context) {
        if let Some(id) = self.texture.take() {
            // SAFETY: only called on the owning, current GL context.
            unsafe {
                gl.delete_texture(id);
            }
        }
        self.size = [0; 2];
    }
}

fn program(gl: &Context) -> Result<glow::Program, String> {
    let ver = ShaderVersion::get(gl);
    let mut head = String::from(ver.version_declaration());
    if ver.is_embedded() {
        head.push_str("#ifdef GL_FRAGMENT_PRECISION_HIGH\nprecision highp float;\n#else\nprecision mediump float;\n#endif\n");
    }
    let (input, varying, frag_in, output, sample, color) = if ver.is_new_shader_interface() {
        ("in", "out", "in", "out vec4 frag;", "texture", "frag")
    } else {
        (
            "attribute",
            "varying",
            "varying",
            "",
            "texture2D",
            "gl_FragColor",
        )
    };
    let vert = format!(
        "{head}{input} vec2 a; {varying} vec2 uv;\n\
        void main(){{ uv=a; gl_Position=vec4(2.0*a-1.0,0.0,1.0); }}"
    );
    let frag = format!(
        "{head}{frag_in} vec2 uv; {output}
        uniform sampler2D image0;
        uniform vec4 u[10];
        vec3 fetch_strip(vec2 p) {{
            p.x=clamp(p.x,u[0].z,u[0].w);
            return {sample}(image0,p).rgb;
        }}
        void main() {{
            vec2 p=uv*u[0].xy;
            vec3 c=fetch_strip(p)*u[1].x;
            for(int i=0;i<8;i++){{
                if(float(i)<u[1].y){{
                    vec2 offset=vec2(u[i+2].x,0.0);
                    c+=(fetch_strip(p-offset)+fetch_strip(p+offset))*u[i+2].y;
                }}
            }}
            {color}=vec4(c,1.0);
        }}"
    );
    // SAFETY: compile once on the render thread. A failed stage releases
    // both itself and all earlier stages attached to the program.
    unsafe {
        let p = gl.create_program()?;
        let link = || -> Result<(), String> {
            for (stage, source) in [(glow::VERTEX_SHADER, vert), (glow::FRAGMENT_SHADER, frag)] {
                let s = gl.create_shader(stage)?;
                gl.shader_source(s, &source);
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    let why = gl.get_shader_info_log(s);
                    gl.delete_shader(s);
                    return Err(why);
                }
                gl.attach_shader(p, s);
                gl.delete_shader(s);
            }
            gl.bind_attrib_location(p, 0, "a");
            gl.link_program(p);
            if gl.get_program_link_status(p) {
                Ok(())
            } else {
                Err(gl.get_program_info_log(p))
            }
        };
        match link() {
            Ok(()) => Ok(p),
            Err(why) => {
                gl.delete_program(p);
                Err(why)
            }
        }
    }
}

struct Filter {
    program: glow::Program,
    constants: Option<glow::UniformLocation>,
    vao: Option<glow::VertexArray>,
    vertices: Option<glow::Buffer>,
    target: Option<glow::Framebuffer>,
    full: Image,
    small: Image,
    used: Instant,
}

impl Filter {
    fn new(gl: &Context) -> Result<Self, String> {
        let program = program(gl)?;
        let mut f = Self {
            program,
            constants: None,
            vao: None,
            vertices: None,
            target: None,
            full: Image::default(),
            small: Image::default(),
            used: Instant::now(),
        };
        // SAFETY: private framebuffer, vertex data and attribute 0 for
        // a single triangle. ES2 has no gl_VertexID and VAOs are optional.
        let mut prepare = || unsafe {
            f.constants = gl.get_uniform_location(program, "u[0]");
            if f.constants.is_none() {
                return Err(String::from("missing shutter parameters"));
            }
            let extensions = gl.supported_extensions();
            if gl.version().major >= 3
                || [
                    "GL_OES_vertex_array_object",
                    "OES_vertex_array_object",
                    "GL_ARB_vertex_array_object",
                    "ARB_vertex_array_object",
                ]
                .iter()
                .any(|e| extensions.contains(*e))
            {
                f.vao = Some(gl.create_vertex_array()?);
            }
            f.target = Some(gl.create_framebuffer()?);
            f.vertices = Some(gl.create_buffer()?);
            let xy: Vec<_> = [0f32, 0., 2., 0., 0., 2.]
                .into_iter()
                .flat_map(f32::to_ne_bytes)
                .collect();
            gl.bind_buffer(glow::ARRAY_BUFFER, f.vertices);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &xy, glow::STATIC_DRAW);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Ok(())
        };
        if let Err(why) = prepare() {
            f.release(gl);
            return Err(why);
        }
        Ok(f)
    }

    fn release(&mut self, gl: &Context) {
        // SAFETY: all names are local to the current context.
        unsafe {
            if let Some(target) = self.target.take() {
                gl.delete_framebuffer(target);
            }
            if let Some(vao) = self.vao.take() {
                gl.delete_vertex_array(vao);
            }
            if let Some(vbo) = self.vertices.take() {
                gl.delete_buffer(vbo);
            }
            gl.delete_program(self.program);
        }
        self.full.release(gl);
        self.small.release(gl);
    }

    fn draw(
        &mut self,
        gl: &Context,
        viewport: [i32; 4],
        blur: Blur,
        frame: Option<glow::Framebuffer>,
    ) -> Result<(), String> {
        let [x, y, w, h] = viewport;
        let size = [w as u32, h as u32];
        let reduced = blur.reduced_width(size[0]);
        let small = [0, 0, reduced as i32, h];
        let multi = blur.passes().len() > 1;
        self.used = Instant::now();
        // SAFETY: invoked synchronously by egui_glow for this framebuffer.
        // Source and destination never alias. The next egui mesh restores
        // GL program, VAO, viewport, scissor and blend state.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            self.full.reserve(gl, size)?;
            if multi {
                self.small.reserve(gl, [reduced, size[1]])?;
            }
            gl.bind_texture(glow::TEXTURE_2D, self.full.texture);
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, x, y, w, h);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.program));
            if self.vao.is_some() {
                gl.bind_vertex_array(self.vao);
            }
            gl.bind_buffer(glow::ARRAY_BUFFER, self.vertices);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            let mut ok = true;
            for &pass in blur.passes() {
                let (src, dst, area) = match pass {
                    Pass::Reduce => (&self.full, self.small.texture, small),
                    Pass::Filter if multi => (&self.small, self.full.texture, small),
                    _ => (&self.full, None, viewport),
                };
                if let Some(tex) = dst {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, self.target);
                    gl.framebuffer_texture_2d(
                        glow::FRAMEBUFFER,
                        glow::COLOR_ATTACHMENT0,
                        glow::TEXTURE_2D,
                        Some(tex),
                        0,
                    );
                    if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE
                    {
                        ok = false;
                        break;
                    }
                } else {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, frame);
                }
                gl.viewport(area[0], area[1], area[2], area[3]);
                let c = blur.constants(pass, size, src.size);
                gl.uniform_4_f32_slice(self.constants.as_ref(), c.as_flattened());
                gl.bind_texture(glow::TEXTURE_2D, src.texture);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
            if multi {
                // Detach the intermediate so idle texture deletion returns
                // the allocation even when the framebuffer itself is cached.
                gl.bind_framebuffer(glow::FRAMEBUFFER, self.target);
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    None,
                    0,
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, frame);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            if self.vao.is_some() {
                gl.bind_vertex_array(None);
            }
            if !ok {
                return Err(String::from("incomplete page framebuffer"));
            }
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "desktop_blur_pixels.rs"]
mod pixels;
