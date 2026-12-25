//! Compile the scene and transition shaders on the build host. The GUI process
//! has no shader compiler dependency and never compiles a shader on resize.
use windows::{
    Win32::Graphics::Direct3D::{Fxc::D3DCompile, ID3DBlob},
    core::{PCSTR, s},
};

const SOURCE: &str = r#"
cbuffer Screen : register(b0) { float2 clip_scale; float2 reserved; };
struct Pixel {
    float4 position : SV_Position;
    float2 uv : TEXCOORD;
    float4 color : COLOR;
};
Pixel vertex(float2 pos : POSITION, float2 uv : TEXCOORD, float4 color : COLOR) {
    Pixel p;
    p.position = float4(pos * clip_scale + float2(-1, 1), 0, 1);
    p.uv = uv;
    p.color = color;
    return p;
}
Texture2D atlas : register(t0);
SamplerState filtering : register(s0);
float4 pixel(Pixel p) : SV_Target {
    return p.color * atlas.Sample(filtering, p.uv);
}

cbuffer Strip : register(b1) { float4 coordinates; float4 base_filter; float4 taps[8]; };
struct StripPixel { float4 pos : SV_Position; float2 uv : TEXCOORD; };
StripPixel strip_vertex(uint n : SV_VertexID) {
    StripPixel p;
    p.uv = float2((n << 1) & 2, n & 2);
    p.pos = float4(p.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return p;
}
float3 fetch_strip(float2 xy) {
    xy.x = clamp(xy.x, coordinates.z, coordinates.w);
    return atlas.SampleLevel(filtering, xy, 0).rgb;
}
float4 strip_pixel(StripPixel p) : SV_Target {
    float2 pos = p.uv * coordinates.xy;
    float3 value = fetch_strip(pos) * base_filter.x;
    [loop] for (int i = 0; i < int(base_filter.y); ++i) {
        float2 offset = float2(taps[i].x, 0);
        value += (fetch_strip(pos - offset) + fetch_strip(pos + offset)) * taps[i].y;
    }
    return float4(value, 1);
}
"#;

pub fn build() {
    println!("cargo:rerun-if-changed=build_shaders.rs");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for (name, entry, target) in [
        ("window.vs", s!("vertex"), s!("vs_4_0")),
        ("window.ps", s!("pixel"), s!("ps_4_0")),
        ("strip.vs", s!("strip_vertex"), s!("vs_4_0")),
        ("strip.ps", s!("strip_pixel"), s!("ps_4_0")),
    ] {
        let (mut code, mut diagnostic) = (None, None);
        // SAFETY: immutable source with explicit byte length, no files or
        // include handlers. Both blobs are owned until their bytes are copied.
        unsafe {
            let bytes = |b: &ID3DBlob| {
                std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())
                    .to_vec()
            };
            let result = D3DCompile(
                SOURCE.as_ptr().cast(),
                SOURCE.len(),
                PCSTR::null(),
                None,
                None,
                entry,
                target,
                0,
                0,
                &mut code,
                Some(&mut diagnostic),
            );
            if let Err(e) = result {
                let message = diagnostic.as_ref().map(bytes).unwrap_or_default();
                panic!(
                    "HallJoy shader {name}: {e} {}",
                    String::from_utf8_lossy(&message)
                );
            }
            let path = out.join(name);
            let shader = bytes(&code.expect("compiled shader"));
            if std::fs::read(&path).ok().as_ref() != Some(&shader) {
                std::fs::write(path, shader).expect("write the compiled shader");
            }
        }
    }
}
