//! Out to other programs: the model with its textures, as files.

use crate::app::App;
use crate::work::News;
use app_engine::Channel;
use app_mesh::{Material, write_glb, write_obj};
use std::path::PathBuf;
use std::time::Duration;

fn png(bytes: &[u8], size: u32) -> std::io::Result<Vec<u8>> {
    // Without what is not used: three bytes for each pixel.
    let rgb: Vec<u8> = bytes.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut out, &rgb, size, size, image::ColorType::Rgb8, image::ImageFormat::Png)
        .map_err(std::io::Error::other)?;
    Ok(out.into_inner())
}

/// One of the three colours as grey.
fn alone(bytes: &[u8], k: usize) -> Vec<u8> {
    bytes.as_chunks::<4>().0.iter().flat_map(|p| [p[k], p[k], p[k], 255]).collect()
}

/// A name that every system takes, and that can stand in a list without quotes.
fn safe(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    if name.trim().is_empty() { "model".into() } else { name.trim().to_owned() }
}

struct Files {
    folder: PathBuf,
    name: String,
    size: u32,
}

impl Files {
    fn write(&self, what: &str, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(self.folder.join(format!("{}{what}", self.name)), bytes)
    }
}

impl App {
    pub fn export(&mut self, folder: PathBuf) {
        let (Some(project), true) = (self.project(), self.is_shaped()) else { return };
        let s = self.settings.clone();
        let wants_maps = s.export_textures || s.export_baked || s.export_glb && s.export_inside;
        if wants_maps && !self.is_baked() {
            // The textures belong to these quads, so they are made before they go out.
            let bake = self.doc.as_ref().map_or_else(|| project.bake.clone(), Self::bake_settings);
            self.engine.start_baking(&bake, true);
            while self.engine.bake_more(Duration::from_secs(1)).is_some_and(|d| d < 1.0) {}
            self.bake_again();
        }
        while wants_maps && self.engine.update(&project, None, None) {}
        let maps = if wants_maps { self.engine.read_maps() } else { None };
        let height = if s.export_textures { self.engine.read_height() } else { None };
        let baked: Vec<(&str, Vec<u8>)> = [
            (Channel::BakedNormal, "_baked_normal.png"),
            (Channel::Shade, "_ambient_occlusion.png"),
            (Channel::Edges, "_curvature.png"),
            (Channel::Thickness, "_thickness.png"),
        ]
        .into_iter()
        .filter(|_| s.export_baked)
        .filter_map(|(c, name)| Some((name, self.engine.read_baked(c)?)))
        .collect();
        let Some(d) = &self.doc else { return };
        let Some(shaped) = &d.shaped else { return };
        let surface = shaped.surface.clone();
        let names: Vec<String> = d.loaded.model.source.parts.iter().map(|p| p.name.clone()).collect();
        let files = Files { folder, name: safe(&d.name()), size: project.bake.size };
        self.busy = Some("export.working");
        self.settings.write();
        self.post.away(move |post| {
            let done = write(&files, &s, &surface, &names, maps, height, &baked);
            post.send(match done {
                Ok(()) => News::Exported(files.folder),
                Err(e) => {
                    log::warn!("export: {e}");
                    News::Failed("error.export".into())
                }
            });
        });
    }
}

fn write(
    files: &Files,
    s: &crate::settings::Settings,
    surface: &app_project::Surface,
    names: &[String],
    maps: Option<[Vec<u8>; 3]>,
    height: Option<Vec<u8>>,
    baked: &[(&str, Vec<u8>)],
) -> std::io::Result<()> {
    std::fs::create_dir_all(&files.folder)?;
    let uv = &surface.unwrap.at;
    let mut material = Material { name: files.name.clone(), color: None, normal: None, packed: None };
    if let Some([color, normal, packed]) = &maps {
        let (color_png, normal_png) = (png(color, files.size)?, png(normal, files.size)?);
        if s.export_textures {
            files.write("_base_color.png", &color_png)?;
            files.write("_normal.png", &normal_png)?;
            for (k, name) in ["_occlusion.png", "_roughness.png", "_metallic.png"].into_iter().enumerate() {
                files.write(name, &png(&alone(packed, k), files.size)?)?;
            }
        }
        if s.export_inside {
            material.color = Some(color_png);
            material.normal = Some(normal_png);
            material.packed = Some(png(packed, files.size)?);
        }
    }
    if let (Some(height), true) = (height, s.export_textures) {
        files.write("_height.png", &png(&height, files.size)?)?;
    }
    for (name, bytes) in baked {
        files.write(name, &png(bytes, files.size)?)?;
    }
    if s.export_glb {
        let tangents = tangents(surface);
        let bytes = write_glb(&surface.mesh, &surface.normals, Some(uv), Some(&tangents), names, &material);
        files.write(".glb", &bytes)?;
    }
    if s.export_obj {
        let mut obj = write_obj(&surface.mesh, &surface.normals, Some(uv), names);
        if s.export_textures && maps.is_some() {
            let mtl = format!("{}.mtl", files.name);
            obj = format!("mtllib {mtl}\n{}", obj.replacen("\nf ", "\nusemtl painted\nf ", 1));
            let name = &files.name;
            let lines = format!(
                "newmtl painted\nKd 1 1 1\nmap_Kd {name}_base_color.png\nmap_Pr {name}_roughness.png\n\
                 map_Pm {name}_metallic.png\nmap_Bump -bm 1 {name}_normal.png\nnorm {name}_normal.png\n"
            );
            std::fs::write(files.folder.join(mtl), lines)?;
        }
        files.write(".obj", obj.as_bytes())?;
    }
    Ok(())
}

/// Corner by corner of every face, from those of the triangles.
fn tangents(surface: &app_project::Surface) -> Vec<[glam::Vec4; 4]> {
    let mut out = vec![[glam::Vec4::X; 4]; surface.mesh.faces.len()];
    let (triangles, _) = surface.mesh.triangles();
    for (t, (points, face)) in triangles.iter().zip(surface.from.iter()).enumerate() {
        for (k, point) in points.iter().enumerate() {
            if let Some(c) = surface.mesh.faces[*face as usize].iter().position(|p| p == point) {
                out[*face as usize][c] = surface.corners[t * 3 + k].tangent;
            }
        }
    }
    out
}
