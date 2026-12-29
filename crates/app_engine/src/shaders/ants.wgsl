// The line around what he has chosen, from a picture of where it is on the screen.
@group(0) @binding(0) var<uniform> u: vec4f;   // pixels per point
@group(0) @binding(1) var on: texture_2d<f32>;
fn there(p: vec2i) -> bool { return textureLoad(on, clamp(p, vec2i(0), vec2i(textureDimensions(on)) - 1), 0).r > .5; }
@fragment fn ants(s: Screen) -> @location(0) vec4f {
    let p = vec2i(s.at.xy);
    if (!there(p)) { discard; }
    let r = max(i32(round(u.x * 1.25)), 1);
    let edge = !(there(p + vec2i(r, 0)) && there(p - vec2i(r, 0)) && there(p + vec2i(0, r)) && there(p - vec2i(0, r)));
    if (!edge) { discard; }
    let dash = fract((s.at.x + s.at.y) / (8. * u.x)) < .5;
    return vec4f(select(vec3f(.05), vec3f(1.), dash), 1.);
}
