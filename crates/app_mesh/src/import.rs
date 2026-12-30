//! Reading models: OBJ, GLB and glTF, STL. Everything becomes triangles with Z up.

use crate::source::{Raw, Source};
use glam::{Mat4, Quat, Vec2, Vec3};
use serde_json::Value;
use std::fmt;
use std::path::Path;

/// Why a file could not be opened. The words are in the labels, by `code`.
#[derive(Debug)]
pub enum ImportError {
    Read(std::io::Error),
    UnknownKind,
    Damaged,
    /// Packed in a way that is not read here (Draco, meshopt).
    Packed,
    Empty,
}

impl ImportError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Read(_) => "import.read",
            Self::UnknownKind => "import.unknown_kind",
            Self::Damaged => "import.damaged",
            Self::Packed => "import.packed",
            Self::Empty => "import.empty",
        }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for ImportError {}

/// Files with Y up get Z up.
fn z_up(p: Vec3) -> Vec3 {
    Vec3::new(p.x, -p.z, p.y)
}

pub fn import(path: &Path) -> Result<Source, ImportError> {
    let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let read = || std::fs::read(path).map_err(ImportError::Read);
    let raw = match kind.as_str() {
        "obj" => obj(&String::from_utf8_lossy(&read()?))?,
        "stl" => stl(&read()?).ok_or(ImportError::Damaged)?,
        "glb" => {
            let bytes = read()?;
            let (json, bin) = glb_chunks(&bytes).ok_or(ImportError::Damaged)?;
            gltf(json, bin, path)?
        }
        "gltf" => gltf(&read()?, None, path)?,
        _ => return Err(ImportError::UnknownKind),
    };
    let source = Source::from_raw(&name, raw);
    if source.triangles.is_empty() { Err(ImportError::Empty) } else { Ok(source) }
}

fn obj(text: &str) -> Result<Raw, ImportError> {
    let mut raw = Raw::default();
    let (mut coords, mut normals): (Vec<Vec2>, Vec<Vec3>) = (Vec::new(), Vec::new());
    let (mut all_coords, mut all_normals) = (true, true);
    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        let kind = words.next().unwrap_or("");
        let mut numbers = || words.next().and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
        match kind {
            "v" => raw.points.push(z_up(Vec3::new(numbers(), numbers(), numbers()))),
            "vt" => coords.push(Vec2::new(numbers(), numbers())),
            "vn" => normals.push(z_up(Vec3::new(numbers(), numbers(), numbers()))),
            "o" | "g" => {
                let name = line[1..].trim().to_owned();
                raw.objects.push((name, raw.triangles.len() as u32));
            }
            "f" => {
                let index = |w: Option<&str>, count: usize| -> Option<usize> {
                    let n: i64 = w?.parse().ok()?;
                    let at = if n < 0 { count as i64 + n } else { n - 1 };
                    (0..count as i64).contains(&at).then_some(at as usize)
                };
                let mut corners = Vec::new();
                for word in words {
                    let mut parts = word.split('/');
                    let p = index(parts.next(), raw.points.len()).ok_or(ImportError::Damaged)?;
                    let t = index(parts.next(), coords.len());
                    let n = index(parts.next(), normals.len());
                    corners.push((p, t, n));
                }
                all_coords &= corners.iter().all(|c| c.1.is_some());
                all_normals &= corners.iter().all(|c| c.2.is_some());
                let around: Vec<Vec3> = corners.iter().map(|c| raw.points[c.0]).collect();
                let cut = cut_polygon(&around);
                raw.quads.extend((0..cut.len()).map(|i| corners.len() == 4 && i == 0));
                for t in cut {
                    raw.triangles.push(t.map(|i| corners[i].0 as u32));
                    raw.uvs.push(t.map(|i| corners[i].1.map_or(Vec2::ZERO, |i| coords[i])));
                    raw.normals.push(t.map(|i| corners[i].2.map_or(Vec3::ZERO, |i| normals[i])));
                }
            }
            _ => {}
        }
    }
    // Empty groups say nothing.
    raw.objects.dedup_by(|next, before| {
        let same = next.1 == before.1;
        if same {
            before.0 = std::mem::take(&mut next.0);
        }
        same
    });
    if !all_coords || coords.is_empty() {
        raw.uvs.clear();
    }
    if !all_normals || normals.is_empty() {
        raw.normals.clear();
    }
    Ok(raw)
}

/// Cuts ears, so that a face that is not convex comes out right too.
fn cut_polygon(points: &[Vec3]) -> Vec<[usize; 3]> {
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![[0, 1, 2]];
    }
    if n == 4
        && let Some(two) = cut_quad([points[0], points[1], points[2], points[3]])
    {
        return two.to_vec();
    }
    let normal: Vec3 = (0..n).map(|i| points[i].cross(points[(i + 1) % n])).sum();
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let turn = |a: usize, b: usize, c: usize| (points[b] - points[a]).cross(points[c] - points[a]).dot(normal);
    while left.len() > 3 {
        let m = left.len();
        let ear = |i: usize| {
            let (a, b, c) = (left[(i + m - 1) % m], left[i], left[(i + 1) % m]);
            let empty = || {
                left.iter().all(|&p| {
                    [a, b, c].iter().any(|&q| points[q] == points[p])
                        || turn(a, b, p) < 0.0
                        || turn(b, c, p) < 0.0
                        || turn(c, a, p) < 0.0
                })
            };
            turn(a, b, c) > 0.0 && empty()
        };
        // Of the ears, the one with the roundest triangle.
        let shape = |i: usize| {
            let [a, b, c] = [(i + m - 1) % m, i, (i + 1) % m].map(|k| points[left[k]]);
            let long = a.distance_squared(b) + b.distance_squared(c) + c.distance_squared(a);
            (b - a).cross(c - a).length() / long.max(1e-30)
        };
        let i = (0..m).filter(|&i| ear(i)).max_by(|a, b| shape(*a).total_cmp(&shape(*b))).unwrap_or(0);
        out.push([left[(i + m - 1) % m], left[i], left[(i + 1) % m]]);
        left.remove(i);
    }
    out.push([left[0], left[1], left[2]]);
    out
}

/// Across the way it bends the least. None: it is not convex.
fn cut_quad(p: [Vec3; 4]) -> Option<[[usize; 3]; 2]> {
    let normal = (p[2] - p[0]).cross(p[3] - p[1]);
    let n = |[a, b, c]: [usize; 3]| (p[b] - p[a]).cross(p[c] - p[a]);
    let ways = [[[0, 1, 2], [0, 2, 3]], [[1, 2, 3], [1, 3, 0]]];
    let good = |way: &[[usize; 3]; 2]| way.iter().all(|t| n(*t).dot(normal) > 0.0);
    let flat = |way: &[[usize; 3]; 2]| n(way[0]).normalize_or_zero().dot(n(way[1]).normalize_or_zero());
    ways.into_iter().filter(good).max_by(|a, b| (flat(a) + 1e-4).total_cmp(&flat(b)))
}

fn stl(bytes: &[u8]) -> Option<Raw> {
    let mut raw = Raw::default();
    let mut add = |c: [Vec3; 3]| {
        let first = raw.points.len() as u32;
        raw.points.extend(c);
        raw.triangles.push([first, first + 1, first + 2]);
    };
    let count = bytes.get(80..84).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if bytes.len() == 84 + count * 50 {
        for one in bytes[84..].as_chunks::<50>().0 {
            let n = |i: usize| f32::from_le_bytes([one[i], one[i + 1], one[i + 2], one[i + 3]]);
            add([12, 24, 36].map(|i| Vec3::new(n(i), n(i + 4), n(i + 8))));
        }
    } else {
        let text = String::from_utf8_lossy(bytes);
        let points: Vec<Vec3> = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("vertex"))
            .filter_map(|l| {
                let n: Vec<f32> = l.split_ascii_whitespace().filter_map(|w| w.parse().ok()).collect();
                (n.len() == 3).then(|| Vec3::new(n[0], n[1], n[2]))
            })
            .collect();
        points.as_chunks::<3>().0.iter().for_each(|c| add([c[0], c[1], c[2]]));
    }
    raw.points.iter().all(|p| p.is_finite()).then_some(raw)
}

fn glb_chunks(bytes: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    let number = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
    if bytes.get(..4)? != b"glTF" || number(4)? != 2 {
        return None;
    }
    let long = number(12)?;
    let json = bytes.get(20..20 + long)?;
    let next = 20 + long;
    let bin = number(next).and_then(|n| bytes.get(next + 8..next + 8 + n));
    Some((json, bin))
}

/// Bytes that were written as letters, six bits in each.
pub fn from_text(text: &str) -> Vec<u8> {
    let (mut out, mut kept, mut bits) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for b in text.bytes() {
        let n = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        kept = kept << 6 | u32::from(n);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((kept >> bits) as u8);
        }
    }
    out
}

struct Gltf<'a> {
    json: &'a Value,
    buffers: Vec<Vec<u8>>,
}

impl Gltf<'_> {
    /// The numbers of an accessor, `width` to each element.
    fn numbers(&self, accessor: u64) -> Option<(Vec<f64>, usize)> {
        let a = self.json["accessors"].get(accessor as usize)?;
        let width = match a["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => return None,
        };
        let count = a["count"].as_u64()? as usize;
        let kind = a["componentType"].as_u64()?;
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return None,
        };
        let Some(view) = a["bufferView"].as_u64() else { return Some((vec![0.0; count.min(1 << 26) * width], width)) };
        let view = self.json["bufferViews"].get(view as usize)?;
        let buffer = self.buffers.get(view["buffer"].as_u64()? as usize)?;
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let step = view["byteStride"].as_u64().map_or(size * width, |s| s as usize);
        let is_part = a["normalized"].as_bool().unwrap_or(false);
        let end = start.checked_add(step.checked_mul(count.checked_sub(1)?)?)?.checked_add(size * width)?;
        if end > buffer.len() {
            return None;
        }
        let mut out = Vec::with_capacity(count * width);
        for i in 0..count {
            for k in 0..width {
                let b = &buffer[start + i * step + k * size..];
                let (n, most) = match kind {
                    5120 => (f64::from(b[0] as i8), 127.0),
                    5121 => (f64::from(b[0]), 255.0),
                    5122 => (f64::from(i16::from_le_bytes([b[0], b[1]])), 32767.0),
                    5123 => (f64::from(u16::from_le_bytes([b[0], b[1]])), 65535.0),
                    5125 => (f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])), 1.0),
                    _ => (f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])), 1.0),
                };
                out.push(if is_part { n / most } else { n });
            }
        }
        Some((out, width))
    }

    fn matrix(node: &Value) -> Mat4 {
        let list = |key: &str| -> Option<Vec<f32>> {
            Some(node[key].as_array()?.iter().filter_map(|n| n.as_f64().map(|n| n as f32)).collect())
        };
        if let Some(m) = list("matrix").and_then(|m| <[f32; 16]>::try_from(m).ok()) {
            return Mat4::from_cols_array(&m);
        }
        let t = list("translation").and_then(|t| <[f32; 3]>::try_from(t).ok()).unwrap_or_default();
        let r = list("rotation").and_then(|t| <[f32; 4]>::try_from(t).ok()).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let s = list("scale").and_then(|t| <[f32; 3]>::try_from(t).ok()).unwrap_or([1.0; 3]);
        Mat4::from_scale_rotation_translation(s.into(), Quat::from_array(r).normalize(), t.into())
    }

    fn add_node(
        &self,
        at: u64,
        above: Mat4,
        deep: usize,
        raw: &mut Raw,
        flags: &mut [bool; 2],
    ) -> Result<(), ImportError> {
        let node = self.json["nodes"].get(at as usize).ok_or(ImportError::Damaged)?;
        let matrix = above * Self::matrix(node);
        if let Some(mesh) = node["mesh"].as_u64().and_then(|m| self.json["meshes"].get(m as usize)) {
            let name = node["name"].as_str().or(mesh["name"].as_str()).unwrap_or("").to_owned();
            raw.objects.push((name, raw.triangles.len() as u32));
            for piece in mesh["primitives"].as_array().into_iter().flatten() {
                self.add_piece(piece, matrix, raw, flags)?;
            }
        }
        if deep < 64 {
            for child in node["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
                self.add_node(child, matrix, deep + 1, raw, flags)?;
            }
        }
        Ok(())
    }

    fn add_piece(&self, piece: &Value, matrix: Mat4, raw: &mut Raw, flags: &mut [bool; 2]) -> Result<(), ImportError> {
        let kind = piece["mode"].as_u64().unwrap_or(4);
        if kind < 4 {
            return Ok(());
        }
        let has = |name: &str| piece["extensions"].get(name).is_some();
        if has("KHR_draco_mesh_compression") {
            return Err(ImportError::Packed);
        }
        let of = |name: &str| piece["attributes"][name].as_u64().and_then(|a| self.numbers(a));
        let (points, 3) = of("POSITION").ok_or(ImportError::Damaged)? else { return Err(ImportError::Damaged) };
        let first = raw.points.len() as u32;
        let count = points.len() / 3;
        let v3 = |n: &[f64], i: usize| Vec3::new(n[i * 3] as f32, n[i * 3 + 1] as f32, n[i * 3 + 2] as f32);
        raw.points.extend((0..count).map(|i| z_up(matrix.transform_point3(v3(&points, i)))));
        let index: Vec<u32> = match piece["indices"].as_u64() {
            Some(a) => self.numbers(a).ok_or(ImportError::Damaged)?.0.into_iter().map(|n| n as u32).collect(),
            None => (0..count as u32).collect(),
        };
        if index.iter().any(|&i| i as usize >= count) {
            return Err(ImportError::Damaged);
        }
        let mut triangles: Vec<[u32; 3]> = match kind {
            4 => index.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect(),
            5 => (2..index.len())
                .map(|i| {
                    if i % 2 == 0 {
                        [index[i - 2], index[i - 1], index[i]]
                    } else {
                        [index[i - 1], index[i - 2], index[i]]
                    }
                })
                .collect(),
            _ => (2..index.len()).map(|i| [index[0], index[i - 1], index[i]]).collect(),
        };
        // Mirrored in the file: the other side is out.
        if matrix.determinant() < 0.0 {
            triangles.iter_mut().for_each(|t| t.swap(1, 2));
        }
        let normals = of("NORMAL").filter(|(n, w)| *w == 3 && n.len() == count * 3);
        let coords = of("TEXCOORD_0").filter(|(n, w)| *w == 2 && n.len() == count * 2);
        *flags = [flags[0] && normals.is_some(), flags[1] && coords.is_some()];
        let turned = glam::Mat3::from_mat4(matrix).inverse().transpose();
        for t in triangles {
            raw.triangles.push(t.map(|i| i + first));
            let normal = |i: u32| {
                normals.as_ref().map_or(Vec3::ZERO, |(n, _)| z_up(turned * v3(n, i as usize)).normalize_or_zero())
            };
            raw.normals.push(t.map(normal));
            let coord = |i: u32| {
                let i = i as usize * 2;
                coords.as_ref().map_or(Vec2::ZERO, |(n, _)| Vec2::new(n[i] as f32, 1.0 - n[i + 1] as f32))
            };
            raw.uvs.push(t.map(coord));
        }
        Ok(())
    }
}

fn gltf(text: &[u8], bin: Option<&[u8]>, path: &Path) -> Result<Raw, ImportError> {
    let json: Value = serde_json::from_slice(text).map_err(|_| ImportError::Damaged)?;
    let mut buffers = Vec::new();
    for buffer in json["buffers"].as_array().into_iter().flatten() {
        buffers.push(match buffer["uri"].as_str() {
            None => bin.ok_or(ImportError::Damaged)?.to_vec(),
            Some(uri) if uri.starts_with("data:") => from_text(uri.split_once(',').map_or("", |(_, d)| d)),
            Some(uri) => {
                // Only a file beside this one.
                let file = Path::new(uri).file_name().ok_or(ImportError::Damaged)?;
                std::fs::read(path.with_file_name(file)).map_err(ImportError::Read)?
            }
        });
    }
    let all = Gltf { json: &json, buffers };
    let mut raw = Raw::default();
    let mut flags = [true; 2];
    let scene = json["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<u64> = match json["scenes"].get(scene).and_then(|s| s["nodes"].as_array()) {
        Some(nodes) => nodes.iter().filter_map(Value::as_u64).collect(),
        None => (0..json["nodes"].as_array().map_or(0, Vec::len) as u64).collect(),
    };
    for root in roots {
        all.add_node(root, Mat4::IDENTITY, 0, &mut raw, &mut flags)?;
    }
    if !flags[0] {
        raw.normals.clear();
    }
    if !flags[1] {
        raw.uvs.clear();
    }
    Ok(raw)
}
