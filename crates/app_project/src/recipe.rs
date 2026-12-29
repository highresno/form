//! Reads recipes from the library: files that describe layers, masks and filters. What is not known is left out.

use crate::{Blend, Filter, FilterKind, Layer, LayerKind, Mask, MaskKind, MaskMode, MorePattern, PatternKind, Preset};
use serde_json::Value;

/// None when it is not a recipe. The list says what was not known.
pub fn read_recipe(text: &str) -> Option<(Preset, Vec<String>)> {
    let json: Value = serde_json::from_str(text).ok()?;
    let mut unknown = Vec::new();
    let layers: Vec<Layer> = json["layers"].as_array()?.iter().map(|l| layer(l, &mut unknown)).collect();
    let code = json["name"].as_str()?.to_owned();
    (!layers.is_empty()).then_some((Preset { code, layers }, unknown))
}

fn number(v: &Value, name: &str, otherwise: f32) -> f32 {
    v[name].as_f64().map_or(otherwise, |n| n as f32)
}

fn color(v: &Value) -> Option<[f32; 3]> {
    let n = u32::from_str_radix(v.as_str()?.trim_start_matches('#'), 16).ok()?;
    Some([n >> 16 & 255, n >> 8 & 255, n & 255].map(|x| x as f32 / 255.0))
}

/// The kind of a pattern and how many there are across: what the recipe wanted if we have it, else its second choice.
fn pattern(v: &Value) -> Option<(PatternKind, f32)> {
    let find = |code: &str| match code {
        "noise" | "perlin" => Some(PatternKind::Grain),
        "droplets" => Some(PatternKind::Splatter),
        "halftone_dots" => Some(PatternKind::Dots),
        code => PatternKind::of(code),
    };
    let wanted = &v["wanted"];
    let own = |v: &Value| find(v["kind"].as_str()?).map(|k| (k, number(v, "scale", k.tiles())));
    own(wanted).or_else(|| own(v))
}

fn layer(v: &Value, unknown: &mut Vec<String>) -> Layer {
    let d = Layer::default();
    let channels = v["channels"].as_array().map(|list| {
        ["color", "roughness", "metallic", "height"].map(|name| list.iter().any(|c| c.as_str() == Some(name)))
    });
    let height = number(v, "height", 0.0);
    let mut out = Layer {
        name: v["name"].as_str().unwrap_or("Fill").to_owned(),
        is_named: true,
        kind: v["kind"].as_str().and_then(LayerKind::of).unwrap_or_default(),
        color: color(&v["color"]).unwrap_or(d.color),
        roughness: number(v, "roughness", d.roughness),
        metallic: number(v, "metallic", d.metallic),
        height,
        blend: v["blend"].as_str().and_then(Blend::of).unwrap_or_default(),
        opacity: number(v, "opacity", 1.0),
        channels: channels.unwrap_or([true, true, true, height != 0.0]),
        vary: number(v, "vary", 0.0),
        grain: number(v, "grain", 0.0),
        seed: number(v, "seed", 1.0) as u32,
        picture: v["library"].as_str().map(str::to_owned),
        ..d
    };
    let p = &v["pattern"];
    if let Some(code) = p["kind"].as_str() {
        match pattern(p) {
            Some((kind, tiles)) => {
                out.pattern.kind = kind;
                // Recipes count across the model, we count from what is usual for the kind.
                out.pattern.scale = tiles / kind.tiles();
                out.pattern.amount = number(p, "amount", 0.5);
                out.pattern.relief = number(&p["values"], "relief", 0.0);
                out.pattern.seed = number(p, "seed", 1.0) as u32;
                let colors: Vec<_> = p["colors"].as_array().into_iter().flatten().filter_map(color).collect();
                out.pattern.color = colors.last().copied().unwrap_or(out.color.map(|c| c * 0.6));
                // All of the pattern: then it goes from its first colour, not from that of the layer.
                if let ([first, _, ..], true) = (colors.as_slice(), out.pattern.amount > 0.99) {
                    out.color = *first;
                }
            }
            None => unknown.push(format!("pattern {code}")),
        }
    }
    for (i, name) in ["roughness", "metallic", "height"].iter().enumerate() {
        let p = &v["channel_patterns"][name];
        let Some(code) = p["kind"].as_str() else { continue };
        let Some((kind, tiles)) = pattern(p) else {
            unknown.push(format!("pattern {code}"));
            continue;
        };
        let end = |k: usize, otherwise: f32| p["range"][k].as_f64().map_or(otherwise, |x| x as f32);
        out.more_patterns.push(MorePattern {
            channel: i as u8 + 1,
            kind,
            scale: tiles / kind.tiles(),
            seed: number(p, "seed", 1.0) as u32,
            range: [end(0, 0.0), end(1, 1.0)],
        });
    }
    out.mask_invert = v["mask_invert"].as_bool().unwrap_or(false);
    for m in v["masks"].as_array().into_iter().flatten() {
        let code = m["kind"].as_str().unwrap_or("");
        let Some(kind) = MaskKind::of(code) else {
            unknown.push(format!("mask {code}"));
            // Without the mask that holds it back, the layer would cover everything.
            if out.masks.is_empty() || !matches!(m["mode"].as_str(), Some("add" | "max" | "subtract")) {
                out.on = false;
            }
            continue;
        };
        let d = Mask::default();
        out.masks.push(Mask {
            kind,
            amount: number(m, "amount", d.amount),
            contrast: number(m, "contrast", d.contrast),
            scale: number(m, "scale", d.scale),
            breakup: number(m, "breakup", d.breakup),
            seed: number(m, "seed", 1.0) as u32,
            mode: m["mode"].as_str().and_then(MaskMode::of).unwrap_or_default(),
            invert: m["invert"].as_bool().unwrap_or(false),
            pattern: ["wanted", "pattern"]
                .iter()
                .find_map(|k| m["values"][k].as_str().and_then(PatternKind::of))
                .unwrap_or(d.pattern),
            picture: m["library"].as_str().map(str::to_owned),
            ..d
        });
        out.mask_filters.extend(filters(&m["filters"], unknown));
    }
    out.filters = filters(&v["filters"], unknown);
    out
}

fn filters(list: &Value, unknown: &mut Vec<String>) -> Vec<Filter> {
    let mut out = Vec::new();
    for f in list.as_array().into_iter().flatten() {
        let code = f["kind"].as_str().unwrap_or("");
        let Some(kind) = FilterKind::of(code) else {
            unknown.push(format!("filter {code}"));
            continue;
        };
        let mut one = Filter::new(kind);
        one.on = f["on"].as_bool().unwrap_or(true);
        one.opacity = number(f, "opacity", 1.0);
        for (own, value) in one.values.iter_mut().zip(kind.values()) {
            *own = number(&f["values"], value.code, value.start).clamp(value.range[0], value.range[1]);
        }
        for (own, c) in one.colors.iter_mut().zip(f["values"]["colors"].as_array().into_iter().flatten()) {
            *own = color(c).unwrap_or(*own);
        }
        out.push(one);
    }
    out
}
