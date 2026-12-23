// the vertex half of every agsl shader, covering its rect and handing the fragment its own pixel coordinate like android's main(float2)

struct Builtins {
    // the rect being shaded, x y w h in target pixels
    dst: vec4<f32>,
    // target texture size in xy
    view: vec4<f32>,
    // shader pixel = (target pixel - dst.xy) * local.z + local.xy
    local: vec4<f32>,
};

@group(0) @binding(0) var<uniform> b: Builtins;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let s = b.dst.xy + b.dst.zw * corner;
    var out: VOut;
    out.pos = vec4<f32>(s / b.view.xy * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
    out.p = (s - b.dst.xy) * b.local.z + b.local.xy;
    return out;
}
