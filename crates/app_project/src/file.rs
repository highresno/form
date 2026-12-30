//! The project on disk: one file with the model inside, so it opens anywhere.

use crate::{Layer, Model, Project};
use app_mesh::{Part, Source};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

const SIGN: &[u8; 8] = b"APP3D\0\0\x01";

#[derive(Debug)]
pub enum FileError {
    Io(std::io::Error),
    /// Not one of ours, or cut short.
    Damaged,
    /// Made by a later version.
    Newer,
}

impl FileError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "file.io",
            Self::Damaged => "file.damaged",
            Self::Newer => "file.newer",
        }
    }
}

impl From<std::io::Error> for FileError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Serialize, Deserialize)]
struct Head {
    format: u32,
    project: Project,
    #[serde(flatten)]
    model: Packed,
}

/// About a model whose numbers lie apart.
#[derive(Serialize, Deserialize)]
pub(crate) struct Packed {
    name: String,
    parts: Vec<Part>,
    points: usize,
    triangles: usize,
    has_uv: bool,
    /// How many triangles in a row do not begin a quad of the file, then how many pairs do, and so on.
    #[serde(default)]
    quads: Vec<u32>,
}

/// 2: masks are painted with greys and lie apart from the content. 3: there is another model in it, which those from
/// before would have lost without a word. 4: a mesh he has worked on by hand.
const FORMAT: u32 = 4;

fn in_rows(quads: &[bool]) -> Vec<u32> {
    let (mut rows, mut i) = (Vec::new(), 0);
    while i < quads.len() {
        let is_quad = quads[i];
        if is_quad != (rows.len() % 2 == 1) {
            rows.push(0);
        }
        let mut n = 0;
        while i < quads.len() && quads[i] == is_quad {
            (n, i) = (n + 1, i + if is_quad { 2 } else { 1 });
        }
        rows.push(n);
    }
    rows
}

fn from_rows(rows: &[u32], triangles: usize) -> Vec<bool> {
    let mut quads = Vec::new();
    for (k, &n) in rows.iter().enumerate() {
        let n = (n as usize).min(triangles);
        if k % 2 == 1 { quads.extend([true, false].repeat(n)) } else { quads.extend(vec![false; n]) }
    }
    if quads.len() == triangles { quads } else { Vec::new() }
}

pub(crate) fn pack(s: &Source, out: &mut Vec<u8>) -> Packed {
    out.reserve(s.points.len() * 12 + s.triangles.len() * 72);
    s.points.iter().flat_map(|p| p.to_array()).for_each(|x| out.extend(x.to_le_bytes()));
    s.triangles.iter().flatten().for_each(|x| out.extend(x.to_le_bytes()));
    s.normals.iter().flatten().flat_map(|p| p.to_array()).for_each(|x| out.extend(x.to_le_bytes()));
    s.uvs.iter().flatten().flatten().flat_map(|p| p.to_array()).for_each(|x| out.extend(x.to_le_bytes()));
    Packed {
        name: s.name.clone(),
        parts: s.parts.clone(),
        points: s.points.len(),
        triangles: s.triangles.len(),
        has_uv: s.uvs.is_some(),
        quads: in_rows(&s.quads),
    }
}

/// None: it is cut short, or the numbers can not be.
pub(crate) fn unpack(about: Packed, body: &[u8]) -> Option<Source> {
    let each = 3 + 9 + if about.has_uv { 6 } else { 0 };
    let words = about.points.checked_mul(3)?.checked_add(about.triangles.checked_mul(each)?)?;
    if Some(body.len()) != words.checked_mul(4) {
        return None;
    }
    let mut words = body.as_chunks::<4>().0.iter().map(|b| [b[0], b[1], b[2], b[3]]);
    let mut number = || f32::from_le_bytes(words.next().unwrap_or_default());
    let points: Vec<Vec3> = (0..about.points).map(|_| Vec3::new(number(), number(), number())).collect();
    let mut index = || number().to_bits();
    let triangles: Vec<[u32; 3]> = (0..about.triangles).map(|_| [index(), index(), index()]).collect();
    if triangles.iter().flatten().any(|&i| i as usize >= about.points) {
        return None;
    }
    let mut v3 = || Vec3::new(number(), number(), number());
    let normals = (0..about.triangles).map(|_| [v3(), v3(), v3()]).collect();
    let mut v2 = || Vec2::new(number(), number());
    let uvs = about.has_uv.then(|| (0..about.triangles).map(|_| [v2(), v2(), v2()]).collect());
    let quads = from_rows(&about.quads, about.triangles);
    Some(Source { name: about.name, points, triangles, normals, uvs, parts: about.parts, quads })
}

pub fn save(path: &Path, project: &Project, model: &Model) -> Result<(), FileError> {
    let mut body = Vec::new();
    let format = match (&project.retopo.hand, project.others.is_empty()) {
        (Some(_), _) => FORMAT,
        (None, false) => 3,
        (None, true) => 2,
    };
    let head = Head { format, project: project.clone(), model: pack(&model.source, &mut body) };
    let head = serde_json::to_vec(&head).map_err(|e| FileError::Io(e.into()))?;
    let mut out = Vec::with_capacity(head.len() + body.len() + 16);
    out.extend_from_slice(SIGN);
    out.extend((head.len() as u64).to_le_bytes());
    out.extend(head);
    out.extend(body);
    // Beside it first: when something goes wrong the old file is still whole.
    let beside = path.with_extension("part");
    let mut file = std::fs::File::create(&beside)?;
    file.write_all(&out)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&beside, path)?;
    Ok(())
}

pub fn open(path: &Path) -> Result<(Project, Model), FileError> {
    #[derive(Deserialize)]
    struct Format {
        format: u32,
    }
    let bytes = std::fs::read(path)?;
    let rest = bytes.strip_prefix(SIGN).ok_or(FileError::Damaged)?;
    let (long, rest) = rest.split_first_chunk::<8>().ok_or(FileError::Damaged)?;
    let long = u64::from_le_bytes(*long) as usize;
    let head = rest.get(..long).ok_or(FileError::Damaged)?;
    let is_newer = |h: Format| h.format > FORMAT;
    if serde_json::from_slice(head).map_err(|_| FileError::Damaged).map(is_newer)? {
        return Err(FileError::Newer);
    }
    let mut head: Head = serde_json::from_slice(head).map_err(|_| FileError::Damaged)?;
    if head.format < 2 {
        head.project.layers.iter_mut().for_each(Layer::renew);
    }
    head.project.number();
    head.project.tidy();
    let source = unpack(head.model, &rest[long..]).ok_or(FileError::Damaged)?;
    Ok((head.project, Model::new(source)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_with_nothing_in_it_opens_again() {
        let path = std::env::temp_dir().join("form_nothing.form");
        save(&path, &Project { name: "Untitled".into(), ..Project::default() }, &Model::new(Source::default()))
            .unwrap();
        let (project, model) = open(&path).unwrap();
        assert_eq!((project.name.as_str(), model.source.points.len(), model.size), ("Untitled", 0, 2.0));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_shape_opens_as_it_was_saved() {
        let form = crate::Form { turn: 12.0, ..Default::default() };
        let project = Project { forms: vec![form], ..Project::default() };
        let path = std::env::temp_dir().join("form_text.form");
        save(&path, &project, &Model::new(Source::default())).unwrap();
        assert_eq!(open(&path).unwrap().0.forms, project.forms);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_mask_from_the_first_format_becomes_the_master() {
        let old = r#"{"id":4,"kind":"paint","hidden_first":true,"strokes":[
            {"to":"content","color":[1,0,0]},{"to":"mask","erase":false},{"to":"mask","erase":true}]}"#;
        let mut layer: Layer = serde_json::from_str(old).unwrap();
        layer.renew();
        let greys: Vec<f32> = layer.master.strokes.iter().map(|s| s.color[0]).collect();
        assert_eq!((layer.strokes.len(), greys, layer.master.black), (1, vec![1.0, 0.0], true));
        assert!(layer.master.strokes.iter().all(|s| !s.erase));
        let again: Layer = serde_json::from_slice(&serde_json::to_vec(&layer).unwrap()).unwrap();
        assert_eq!(again, layer);
    }
}
