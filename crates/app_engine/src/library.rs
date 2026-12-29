//! Materials with pictures, masks and surroundings from the library folder, and recipes made of layers.

use crate::Tex;
use crate::gpu::{Give, Gpu, Pass};
use app_project::{Decal, Preset, Tip, read_recipe};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use wgpu::TextureFormat as F;

/// The pictures of one material on the card.
pub struct Pictures {
    pub color: Tex,
    pub normal: Tex,
    /// Roughness, metal, height, shade.
    pub matter: Tex,
    /// How deep the height goes, as part of the width of one tile.
    pub depth: f32,
}

/// Something in the library.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Where it is, from the library folder. This is what the project remembers.
    pub path: String,
    pub name: String,
    pub category: String,
}

#[derive(Default)]
pub struct Library {
    root: Option<PathBuf>,
    pub materials: Vec<Entry>,
    pub masks: Vec<Entry>,
    pub around: Vec<Entry>,
    pub decals: Vec<(Entry, Decal)>,
    pub brushes: Vec<(Entry, Tip, f32)>,
    /// Recipes by the folder they lie in.
    pub recipes: Vec<(String, Entry, Preset)>,
    /// None: it could not be read, and is not tried again.
    loaded: HashMap<String, Option<Arc<Pictures>>>,
}

fn list(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    all
}

fn json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Library {
    /// Looks through the folder. The pictures themselves wait until they are used.
    pub fn open(root: &Path) -> Self {
        let from_root = |p: &Path| p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
        let entry = |at: &Path, about: &Value, category: &str| Entry {
            path: from_root(at),
            name: about["name"].as_str().map_or_else(|| stem(at), str::to_owned),
            category: about["category"].as_str().unwrap_or(category).to_owned(),
        };
        let mut out = Self { root: Some(root.to_owned()), ..Self::default() };
        for category in list(&root.join("materials")).iter().filter(|p| p.is_dir()) {
            for dir in list(category).iter().filter(|p| p.is_dir()) {
                if let Some(about) = json(&dir.join("material.json")) {
                    out.materials.push(entry(dir, &about, &stem(category)));
                }
            }
        }
        for kind in list(&root.join("masks")).iter().filter(|p| p.is_dir()) {
            for file in list(kind).iter().filter(|p| p.extension().is_some_and(|e| e == "png" || e == "jpg")) {
                let about = json(&file.with_extension("json")).unwrap_or(Value::Null);
                out.masks.push(entry(file, &about, &stem(kind)));
            }
        }
        for file in list(&root.join("environments")).iter().filter(|p| p.extension().is_some_and(|e| e == "hdr")) {
            let about = json(&file.with_extension("json")).unwrap_or(Value::Null);
            out.around.push(entry(file, &about, "environment"));
        }
        for dir in list(&root.join("decals")).iter().filter(|p| p.is_dir()) {
            let Some(about) = json(&dir.join("decal.json")) else { continue };
            let entry = entry(dir, &about, "decal");
            let aspect = about["aspect"].as_f64().unwrap_or(1.0) as f32;
            let repeats = ["x", "y"].map(|k| about["repeats"].as_str() == Some(k));
            let decal = Decal { picture: entry.path.clone(), aspect, repeats, ..Decal::default() };
            out.decals.push((entry, decal));
        }
        let is_sign = |e: &Entry| e.name.to_lowercase().contains("sign");
        out.decals.sort_by_key(|(e, _)| !is_sign(e));
        for file in list(&root.join("brushes")).iter().filter(|p| p.extension().is_some_and(|e| e == "png")) {
            let about = json(&file.with_extension("json")).unwrap_or(Value::Null);
            let of = |name: &str, otherwise: f64| about[name].as_f64().unwrap_or(otherwise) as f32;
            let entry = entry(file, &about, "brush");
            let tip = Tip {
                picture: entry.path.clone(),
                spacing: of("spacing", 0.2).max(0.02),
                jitter: [of("jitter_size", 0.0), of("jitter_angle", 0.0), of("jitter_position", 0.0)],
                follow: about["follow_path"].as_bool().unwrap_or(false),
            };
            out.brushes.push((entry, tip, of("flow", 1.0)));
        }
        let place = |c: &str| ["basic", "hard_surface", "grunge"].iter().position(|k| *k == c).unwrap_or(9);
        out.brushes.sort_by_key(|(e, ..)| place(&e.category));
        for kind in list(&root.join("recipes")).iter().filter(|p| p.is_dir()) {
            for file in list(kind).iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
                let Ok(text) = std::fs::read_to_string(file) else { continue };
                let Some((preset, unknown)) = read_recipe(&text) else {
                    log::warn!("not a recipe: {}", file.display());
                    continue;
                };
                if !unknown.is_empty() {
                    log::info!("{}: left out {}", file.display(), unknown.join(", "));
                }
                let about = json(file).unwrap_or(Value::Null);
                out.recipes.push((stem(kind), entry(file, &about, &stem(kind)), preset));
            }
        }
        out
    }

    /// Goes on with what has been read of the one before. What could not be read may be there now.
    pub(crate) fn take_over(&mut self, old: Self) -> bool {
        let before = old.loaded.len();
        self.loaded = old.loaded.into_iter().filter(|(_, p)| p.is_some()).collect();
        self.loaded.len() != before
    }

    pub fn file(&self, path: &str) -> Option<PathBuf> {
        // Only what lies in the library, whatever a project file says.
        let is_plain = Path::new(path).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        is_plain.then(|| self.root.as_ref().map(|r| r.join(path)))?
    }

    pub(crate) fn pictures(
        &mut self,
        gpu: &Gpu,
        smaller: &HashMap<F, Pass>,
        smooth: &wgpu::Sampler,
        path: &str,
    ) -> Option<Arc<Pictures>> {
        if let Some(p) = self.loaded.get(path) {
            return p.clone();
        }
        let made = self.file(path).and_then(|p| load(gpu, smaller, smooth, &p)).map(Arc::new);
        if made.is_none() {
            log::warn!("nothing to show for {path}");
        }
        self.loaded.insert(path.to_owned(), made.clone());
        made
    }
}

fn picture(dir: &Path, name: &str) -> Option<image::DynamicImage> {
    ["png", "jpg"]
        .iter()
        .map(|e| dir.join(format!("{name}.{e}")))
        .find(|p| p.exists())
        .and_then(|p| image::open(p).ok())
}

fn load(gpu: &Gpu, smaller: &HashMap<F, Pass>, smooth: &wgpu::Sampler, path: &Path) -> Option<Pictures> {
    let make = |w: u32, h: u32, bytes: &[u8]| {
        let t = gpu.tex(w, h, F::Rgba8Unorm, w.max(h).ilog2() + 1, 1);
        gpu.write(&t, 0, bytes, 4);
        let mut e = gpu.begin();
        levels(gpu, &mut e, smaller, smooth, &t);
        gpu.end(e);
        t
    };
    let dot = |c: [u8; 4]| make(1, 1, &c);
    if path.is_file() {
        let mask = image::open(path).ok()?.to_rgba8();
        return Some(Pictures {
            color: make(mask.width(), mask.height(), &mask),
            normal: dot([128, 128, 255, 255]),
            matter: dot([128, 0, 128, 255]),
            depth: 0.0,
        });
    }
    let color = picture(path, "color")?.to_rgba8();
    let (w, h) = color.dimensions();
    let one = |name: &str| {
        let p = picture(path, name)?.to_luma8();
        Some(if p.dimensions() == (w, h) {
            p
        } else {
            image::imageops::resize(&p, w, h, image::imageops::FilterType::Triangle)
        })
    };
    let [rough, metal, height, shade] = ["roughness", "metallic", "height", "ao"].map(one);
    let decal = json(&path.join("decal.json"));
    let is_decal = decal.is_some();
    let about = decal.or_else(|| json(&path.join("material.json"))).unwrap_or(Value::Null);
    let all = |name: &str, otherwise: f64| about[name].as_f64().unwrap_or(otherwise);
    let (rough_all, metal_all) = (all("roughness", 0.5), all("metallic", 0.0));
    let depth = (all("height_m", if is_decal { 0.0 } else { 0.005 }) / all("size_m", 1.0).max(0.001)) as f32;
    let mut matter = vec![0u8; (w * h * 4) as usize];
    for (i, p) in matter.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let of = |t: &Option<image::GrayImage>, otherwise: u8| t.as_ref().map_or(otherwise, |t| t.as_raw()[i]);
        p.copy_from_slice(&[
            of(&rough, (rough_all * 255.0) as u8),
            of(&metal, (metal_all * 255.0) as u8),
            of(&height, 128),
            of(&shade, 255),
        ]);
    }
    let normal = match picture(path, "normal") {
        Some(n) => {
            let n = n.to_rgba8();
            make(n.width(), n.height(), &n)
        }
        // What lies under a decal still shows through one that has no shape of its own.
        None => dot([128, 128, 255, if is_decal { 0 } else { 255 }]),
    };
    Some(Pictures { color: make(w, h, &color), normal, matter: make(w, h, &matter), depth })
}

/// Fills the smaller versions of a picture from the largest.
pub(crate) fn levels(
    gpu: &Gpu,
    e: &mut wgpu::CommandEncoder,
    smaller: &HashMap<F, Pass>,
    smooth: &wgpu::Sampler,
    t: &Tex,
) {
    let Some(pass) = smaller.get(&t.texture.format()) else { return };
    for level in 1..t.texture.mip_level_count() {
        let (from, to) = (t.level(level - 1), t.level(level));
        gpu.run(
            e,
            pass,
            &[&to],
            &[Give::Nothing, Give::Nothing, Give::Nothing, Give::Sampler(smooth), Give::Picture(&from)],
        );
    }
}
