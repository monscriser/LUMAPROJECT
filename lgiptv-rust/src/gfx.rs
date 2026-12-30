//! OpenGL ES 2: um só programa desenha retângulos arredondados, texto e imagens em poucos lotes.
use crate::dl::{Dl, V};
use crate::font::ATLAS;
use crate::images::Images;
use std::collections::HashMap;
use std::ffi::{CString, c_void};

const VS: &str = "attribute vec2 p,uv;attribute vec4 c,b;attribute vec2 m;uniform vec2 s;varying vec2 vuv;varying vec4 vc,vb;varying vec2 vm;
void main(){vuv=uv;vc=c;vb=b;vm=m;gl_Position=vec4(p.x/s.x*2.0-1.0,1.0-p.y/s.y*2.0,0.0,1.0);}";
const FS: &str = "#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
uniform sampler2D img,atlas;varying vec2 vuv;varying vec4 vc,vb;varying vec2 vm;
void main(){vec4 o=vc;
if(vm.y>1.5){vec4 t=texture2D(img,vuv);o*=vec4(t.rgb*t.a,t.a);}
else if(vm.y>0.5)o*=texture2D(atlas,vuv).a;
if(vm.x>=0.0){vec2 q=abs(vb.xy)-vb.zw+vm.x;o*=clamp(0.5-(length(max(q,0.0))+min(max(q.x,q.y),0.0)-vm.x),0.0,1.0);}
gl_FragColor=o;}";
const QUADS: usize = 16_000;

pub struct Gfx {
    prog: u32,
    vbo: u32,
    ibo: u32,
    atlas: u32,
    size: i32,
    tex: HashMap<u32, u32>,
    max_tex: i32,
}
unsafe fn shader(kind: u32, src: &str) -> Result<u32, String> {
    unsafe {
        let s = gl::CreateShader(kind);
        let c = CString::new(src).unwrap();
        gl::ShaderSource(s, 1, &c.as_ptr(), std::ptr::null());
        gl::CompileShader(s);
        let mut ok = 0;
        gl::GetShaderiv(s, gl::COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut b = vec![0u8; 1024];
            let mut n = 0;
            gl::GetShaderInfoLog(s, 1024, &mut n, b.as_mut_ptr().cast());
            return Err(String::from_utf8_lossy(&b[..n as usize]).into());
        }
        Ok(s)
    }
}
unsafe fn params(filter: u32) {
    unsafe {
        gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, filter as i32);
        gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, filter as i32);
        gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE as i32);
        gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE as i32);
    }
}
impl Gfx {
    /// Precisa de um contexto GLES2 ativo e das funções já carregadas.
    pub fn new() -> Result<Gfx, String> {
        // SAFETY: contexto ativo nesta thread; ponteiros valem durante cada chamada.
        unsafe {
            let (v, f) = (shader(gl::VERTEX_SHADER, VS)?, shader(gl::FRAGMENT_SHADER, FS)?);
            let prog = gl::CreateProgram();
            gl::AttachShader(prog, v);
            gl::AttachShader(prog, f);
            for (i, n) in [c"p", c"uv", c"c", c"b", c"m"].iter().enumerate() {
                gl::BindAttribLocation(prog, i as u32, n.as_ptr())
            }
            gl::LinkProgram(prog);
            let mut ok = 0;
            gl::GetProgramiv(prog, gl::LINK_STATUS, &mut ok);
            if ok == 0 {
                return Err("O programa de desenho não foi aceito pela placa de vídeo.".into());
            }
            gl::UseProgram(prog);
            gl::Uniform1i(gl::GetUniformLocation(prog, c"img".as_ptr()), 0);
            gl::Uniform1i(gl::GetUniformLocation(prog, c"atlas".as_ptr()), 1);
            let mut b = [0; 2];
            gl::GenBuffers(2, b.as_mut_ptr());
            let ix: Vec<u16> = (0..QUADS as u32).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| (q * 4 + i) as u16)).collect();
            gl::BindBuffer(gl::ELEMENT_ARRAY_BUFFER, b[1]);
            gl::BufferData(gl::ELEMENT_ARRAY_BUFFER, (ix.len() * 2) as isize, ix.as_ptr().cast(), gl::STATIC_DRAW);
            let mut atlas = 0;
            gl::GenTextures(1, &mut atlas);
            gl::ActiveTexture(gl::TEXTURE1);
            gl::BindTexture(gl::TEXTURE_2D, atlas);
            params(gl::NEAREST);
            gl::PixelStorei(gl::UNPACK_ALIGNMENT, 1);
            let zero = vec![0u8; ATLAS * ATLAS];
            gl::TexImage2D(gl::TEXTURE_2D, 0, gl::ALPHA as i32, ATLAS as i32, ATLAS as i32, 0, gl::ALPHA, gl::UNSIGNED_BYTE, zero.as_ptr().cast());
            gl::ActiveTexture(gl::TEXTURE0);
            let mut size = 0;
            gl::GetIntegerv(gl::MAX_TEXTURE_SIZE, &mut size);
            Ok(Gfx { prog, vbo: b[0], ibo: b[1], atlas, size: ATLAS as i32, tex: HashMap::new(), max_tex: size })
        }
    }
    /// Envia no máximo `max` bytes de imagens por quadro. true = sobrou.
    pub fn upload(&mut self, im: &mut Images, max: usize) -> bool {
        let (tex, lim) = (&mut self.tex, self.max_tex);
        let more = im.upload(max, |p| {
            if p.w as i32 > lim || p.h as i32 > lim {
                return;
            }
            // SAFETY: `data` tem w*h*4 bytes.
            unsafe {
                let mut t = 0;
                gl::GenTextures(1, &mut t);
                gl::BindTexture(gl::TEXTURE_2D, t);
                params(gl::LINEAR);
                gl::TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA as i32, p.w as i32, p.h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, p.data.as_ptr().cast());
                tex.insert(p.id, t);
            }
        });
        for id in im.drop.drain(..) {
            if let Some(t) = self.tex.remove(&id) {
                unsafe { gl::DeleteTextures(1, &t) }
            }
        }
        more
    }
    pub fn draw(&mut self, d: &mut Dl, w: i32, h: i32) {
        // SAFETY: os vértices são repr(C) e o buffer é reenviado inteiro a cada quadro.
        unsafe {
            if let Some((y0, y1)) = d.f.dirty.take() {
                let y1 = y1.min(ATLAS);
                gl::ActiveTexture(gl::TEXTURE1);
                gl::BindTexture(gl::TEXTURE_2D, self.atlas);
                gl::TexSubImage2D(gl::TEXTURE_2D, 0, 0, y0 as i32, self.size, (y1 - y0) as i32, gl::ALPHA, gl::UNSIGNED_BYTE, d.f.pix[y0 * ATLAS..].as_ptr().cast());
                gl::ActiveTexture(gl::TEXTURE0)
            }
            gl::Viewport(0, 0, w, h);
            gl::Disable(gl::SCISSOR_TEST);
            gl::ClearColor(0.0, 0.0, 0.0, 0.0);
            gl::Clear(gl::COLOR_BUFFER_BIT);
            gl::UseProgram(self.prog);
            gl::Uniform2f(gl::GetUniformLocation(self.prog, c"s".as_ptr()), w as f32, h as f32);
            gl::Enable(gl::BLEND);
            gl::BindBuffer(gl::ARRAY_BUFFER, self.vbo);
            gl::BindBuffer(gl::ELEMENT_ARRAY_BUFFER, self.ibo);
            let st = std::mem::size_of::<V>() as i32;
            gl::BufferData(gl::ARRAY_BUFFER, (d.v.len() * st as usize) as isize, d.v.as_ptr().cast(), gl::STREAM_DRAW);
            for i in 0..5 {
                gl::EnableVertexAttribArray(i)
            }
            for b in &d.b {
                if let Some(c) = b.clip {
                    gl::Enable(gl::SCISSOR_TEST);
                    gl::Scissor(c[0], h - c[1] - c[3], c[2].max(0), c[3].max(0))
                } else {
                    gl::Disable(gl::SCISSOR_TEST)
                }
                if b.hole { gl::BlendFunc(gl::ZERO, gl::ONE_MINUS_SRC_ALPHA) } else { gl::BlendFunc(gl::ONE, gl::ONE_MINUS_SRC_ALPHA) }
                gl::BindTexture(gl::TEXTURE_2D, self.tex.get(&b.tex).copied().unwrap_or(0));
                // Índices de 16 bits: lotes grandes vão em partes, deslocando o começo.
                let (mut a, mut n) = (b.start, b.n);
                while n > 0 {
                    let k = n.min(QUADS * 4);
                    let o = |x: usize| (a * st as usize + x) as *const c_void;
                    gl::VertexAttribPointer(0, 2, gl::FLOAT, 0, st, o(0));
                    gl::VertexAttribPointer(1, 2, gl::FLOAT, 0, st, o(8));
                    gl::VertexAttribPointer(2, 4, gl::UNSIGNED_BYTE, 1, st, o(16));
                    gl::VertexAttribPointer(3, 4, gl::FLOAT, 0, st, o(20));
                    gl::VertexAttribPointer(4, 2, gl::FLOAT, 0, st, o(36));
                    gl::DrawElements(gl::TRIANGLES, (k / 4 * 6) as i32, gl::UNSIGNED_SHORT, std::ptr::null());
                    a += k;
                    n -= k
                }
            }
        }
    }
    /// Lê a tela, de cima para baixo.
    pub fn shot(&self, w: i32, h: i32) -> image::RgbaImage {
        let mut b = vec![0u8; (w * h * 4) as usize];
        unsafe { gl::ReadPixels(0, 0, w, h, gl::RGBA, gl::UNSIGNED_BYTE, b.as_mut_ptr().cast()) }
        for p in b.chunks_mut(4) {
            p[3] = 255
        }
        let mut i = image::RgbaImage::from_raw(w as u32, h as u32, b).unwrap();
        image::imageops::flip_vertical_in_place(&mut i);
        i
    }
}
