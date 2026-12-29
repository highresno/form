struct Screen { @builtin(position) at: vec4f, @location(0) uv: vec2f }
@vertex fn screen(@builtin(vertex_index) i: u32) -> Screen {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Screen(vec4f(p.x * 2. - 1., 1. - p.y * 2., 0., 1.), p);
}
