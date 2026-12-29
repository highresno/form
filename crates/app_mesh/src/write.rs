//! Writing the finished model: GLB with its textures inside, or OBJ with quads.

use crate::quads::{NONE, QuadMesh};
use glam::{Vec2, Vec3, Vec4};
use serde_json::json;
use std::collections::HashMap;
use std::fmt::Write as _;

/// Finished PNG files for a material.
#[derive(Default)]
pub struct Material {
    pub name: String,
    pub color: Option<Vec<u8>>,
    pub normal: Option<Vec<u8>>,
    /// Shade in red, roughness in green, metal in blue.
    pub packed: Option<Vec<u8>>,
}

fn y_up(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.z, -p.y)
}

/// `uv` is corner by corner, as the faces are; V goes up.
pub fn write_obj(mesh: &QuadMesh, normals: &[[Vec3; 4]], uv: Option<&[[Vec2; 4]]>, names: &[String]) -> String {
    let mut out = String::with_capacity(mesh.points.len() * 64);
    for p in &mesh.points {
        let p = y_up(*p);
        let _ = writeln!(out, "v {} {} {}", p.x, p.y, p.z);
    }
    let mut coords: HashMap<[u32; 2], usize> = HashMap::new();
    let mut directions: HashMap<[i32; 3], usize> = HashMap::new();
    let mut now = NONE;
    for (f, face) in mesh.faces.iter().enumerate() {
        let part = mesh.part.get(f).copied().unwrap_or(0);
        if part != now {
            now = part;
            let _ = writeln!(out, "o {}", names.get(part as usize).map_or("Part", String::as_str));
        }
        let mut line = String::from("f");
        let mut more = String::new();
        for (k, &p) in QuadMesh::corners(face).iter().enumerate() {
            let n = y_up(normals[f][k]);
            let next = directions.len() + 1;
            let n_at = *directions.entry(n.to_array().map(|x| (x * 1e4).round() as i32)).or_insert_with(|| {
                let _ = writeln!(more, "vn {:.4} {:.4} {:.4}", n.x, n.y, n.z);
                next
            });
            if let Some(uv) = uv {
                let t = uv[f][k];
                let next = coords.len() + 1;
                let t_at = *coords.entry(t.to_array().map(f32::to_bits)).or_insert_with(|| {
                    let _ = writeln!(more, "vt {} {}", t.x, t.y);
                    next
                });
                let _ = write!(line, " {}/{t_at}/{n_at}", p + 1);
            } else {
                let _ = write!(line, " {}//{n_at}", p + 1);
            }
        }
        out.push_str(&more);
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// `corners`: for every face its normals, tangents and UV, corner by corner.
pub fn write_glb(
    mesh: &QuadMesh,
    normals: &[[Vec3; 4]],
    uv: Option<&[[Vec2; 4]]>,
    tangents: Option<&[[Vec4; 4]]>,
    names: &[String],
    material: &Material,
) -> Vec<u8> {
    let (triangles, from) = mesh.triangles();
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut meshes, mut nodes) = (vec![], vec![], vec![], vec![]);
    let mut view = |bin: &mut Vec<u8>, bytes: &[u8], target: Option<u32>| {
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let mut v = json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        bin.extend_from_slice(bytes);
        views.push(v);
        views.len() - 1
    };
    let mut parts: Vec<u32> = mesh.part.clone();
    parts.sort_unstable();
    parts.dedup();
    if parts.is_empty() {
        parts.push(0);
    }
    let has_material = material.color.is_some() || material.normal.is_some() || material.packed.is_some();
    for part in parts {
        let mut seen: HashMap<(u32, [i32; 3], [u32; 2]), u32> = HashMap::new();
        let (mut p_out, mut n_out, mut t_out, mut g_out) = (vec![], vec![], vec![], vec![]);
        let mut index: Vec<u8> = Vec::new();
        let (mut low, mut high, mut count) = (Vec3::INFINITY, Vec3::NEG_INFINITY, 0u32);
        for (t, &f) in triangles.iter().zip(&from) {
            let f = f as usize;
            if mesh.part.get(f).copied().unwrap_or(part) != part {
                continue;
            }
            for &i in t {
                let k = mesh.faces[f].iter().position(|&c| c == i).unwrap_or(0);
                let (n, t) = (normals[f][k], uv.map_or(Vec2::ZERO, |uv| uv[f][k]));
                let key = (i, n.to_array().map(|x| (x * 1e4).round() as i32), t.to_array().map(f32::to_bits));
                let next = seen.len() as u32;
                let at = *seen.entry(key).or_insert_with(|| {
                    let p = y_up(mesh.points[i as usize]);
                    (low, high) = (low.min(p), high.max(p));
                    p.to_array().iter().for_each(|x| p_out.extend(x.to_le_bytes()));
                    y_up(n).to_array().iter().for_each(|x| n_out.extend(x.to_le_bytes()));
                    [t.x, 1.0 - t.y].iter().for_each(|x| t_out.extend(x.to_le_bytes()));
                    if let Some(tangents) = tangents {
                        let g = tangents[f][k];
                        let d = y_up(g.truncate());
                        [d.x, d.y, d.z, g.w].iter().for_each(|x| g_out.extend(x.to_le_bytes()));
                    }
                    next
                });
                index.extend(at.to_le_bytes());
                count += 1;
            }
        }
        if count == 0 {
            continue;
        }
        let points = seen.len();
        let mut accessor = |view: usize, kind: u32, count: usize, shape: &str| {
            accessors.push(json!({"bufferView": view, "componentType": kind, "count": count, "type": shape}));
            accessors.len() - 1
        };
        let p = accessor(view(&mut bin, &p_out, Some(34962)), 5126, points, "VEC3");
        let mut attributes = json!({"POSITION": p});
        attributes["NORMAL"] = json!(accessor(view(&mut bin, &n_out, Some(34962)), 5126, points, "VEC3"));
        if uv.is_some() {
            attributes["TEXCOORD_0"] = json!(accessor(view(&mut bin, &t_out, Some(34962)), 5126, points, "VEC2"));
        }
        if tangents.is_some() {
            attributes["TANGENT"] = json!(accessor(view(&mut bin, &g_out, Some(34962)), 5126, points, "VEC4"));
        }
        let i = accessor(view(&mut bin, &index, Some(34963)), 5125, count as usize, "SCALAR");
        accessors[p]["min"] = json!(low.to_array());
        accessors[p]["max"] = json!(high.to_array());
        let mut piece = json!({"attributes": attributes, "indices": i});
        if has_material {
            piece["material"] = json!(0);
        }
        let name = names.get(part as usize).map_or("Part", String::as_str);
        meshes.push(json!({"name": name, "primitives": [piece]}));
        nodes.push(json!({"name": name, "mesh": meshes.len() - 1}));
    }
    let list: Vec<usize> = (0..nodes.len()).collect();
    let mut out = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": list}], "nodes": nodes, "meshes": meshes,
    });
    if has_material {
        let mut images = vec![];
        let mut picture = |bin: &mut Vec<u8>, name: &str, bytes: &Option<Vec<u8>>| {
            let bytes = bytes.as_ref()?;
            let v = view(bin, bytes, None);
            images.push(json!({"name": name, "mimeType": "image/png", "bufferView": v}));
            Some(json!({"index": images.len() - 1}))
        };
        let mut base = json!({});
        let mut m = json!({"name": material.name});
        if let Some(t) = picture(&mut bin, "color", &material.color) {
            base["baseColorTexture"] = t;
        }
        if let Some(t) = picture(&mut bin, "occlusion_roughness_metallic", &material.packed) {
            base["metallicRoughnessTexture"] = t.clone();
            m["occlusionTexture"] = t;
        }
        if let Some(t) = picture(&mut bin, "normal", &material.normal) {
            m["normalTexture"] = t;
        }
        m["pbrMetallicRoughness"] = base;
        out["materials"] = json!([m]);
        out["textures"] = (0..images.len()).map(|i| json!({"source": i, "sampler": 0})).collect();
        out["samplers"] = json!([{"magFilter": 9729, "minFilter": 9987}]);
        out["images"] = json!(images);
    }
    out["accessors"] = json!(accessors);
    out["bufferViews"] = json!(views);
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    out["buffers"] = json!([{"byteLength": bin.len()}]);
    let mut text = out.to_string().into_bytes();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 28 + text.len() + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend(b"glTF");
    [2, total as u32, text.len() as u32].iter().for_each(|n| glb.extend(n.to_le_bytes()));
    glb.extend(b"JSON");
    glb.extend(text);
    glb.extend((bin.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend(bin);
    glb
}
