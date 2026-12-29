#![allow(clippy::unwrap_used)]
use super::*;
use std::fs;
use std::io::Write;
use std::time::Instant;

/// The net is a folder here.
struct Scene {
    folder: tempfile::TempDir,
}

type Inside<'a> = (&'a str, &'a [(&'a str, &'a str)]);

impl Scene {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("net")).unwrap();
        Self { folder }
    }

    fn put(&self, version: u64, packs: &[Inside]) {
        let net = self.folder.path().join("net");
        let mut list = Vec::new();
        for (n, (id, files)) in packs.iter().enumerate() {
            let file = format!("p{version}-{n}.zip");
            let mut zip = zip::ZipWriter::new(fs::File::create(net.join(&file)).unwrap());
            for (name, words) in *files {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(words.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
            let sum = sha256(&net.join(&file)).unwrap();
            let bytes = fs::metadata(net.join(&file)).unwrap().len();
            let files: Vec<_> = files.iter().map(|f| f.0).collect();
            list.push(serde_json::json!({"id": id, "file": file, "sha256": sum, "bytes": bytes, "files": files}));
        }
        let list = serde_json::json!({"format": 1, "version": version, "packs": list});
        fs::write(net.join(LIST), list.to_string()).unwrap();
    }

    fn run(&self) -> Look {
        let net = format!("file://{}", self.folder.path().join("net").display());
        let all = Collection::start_with(net, self.here(), Box::new(|| {}));
        let began = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let look = all.look();
            if look.coming.is_none() || began.elapsed() > Duration::from_secs(20) {
                return look;
            }
        }
    }

    fn here(&self) -> PathBuf {
        self.folder.path().join("here")
    }

    fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.here().join(name)).ok()
    }
}

#[test]
fn only_what_is_new_comes_and_what_is_gone_goes() {
    let scene = Scene::new();
    let steel: Inside = ("steel", &[("materials/steel/a.json", "steel"), ("materials/steel/old.jpg", "x")]);
    scene.put(1, &[steel, ("wood", &[("materials/wood/a.json", "wood")])]);
    assert_eq!(scene.run().changes, 2);
    fs::write(scene.here().join("materials/wood/his.txt"), "his").unwrap();

    let steel: Inside = ("steel", &[("materials/steel/a.json", "better")]);
    scene.put(2, &[steel, ("sign", &[("decals/sign/a.json", "sign")])]);
    // Two came, one went.
    assert_eq!(scene.run().changes, 3);
    assert_eq!(scene.read("materials/steel/a.json").unwrap(), "better");
    assert_eq!(scene.read("decals/sign/a.json").unwrap(), "sign");
    assert!(scene.read("materials/steel/old.jpg").is_none() && scene.read("materials/wood/a.json").is_none());
    assert_eq!(scene.read("materials/wood/his.txt").unwrap(), "his");
    assert_eq!(scene.run().changes, 0, "nothing comes twice");
    assert!(!scene.here().join(".coming").read_dir().is_ok_and(|mut d| d.next().is_some()));
}

#[test]
fn a_file_of_his_own_is_left_alone() {
    let scene = Scene::new();
    fs::create_dir_all(scene.here().join("masks")).unwrap();
    fs::write(scene.here().join("masks/a.png"), "his").unwrap();
    scene.put(1, &[("masks", &[("masks/a.png", "ours"), ("masks/b.png", "ours")])]);
    scene.run();
    scene.put(2, &[]);
    scene.run();
    assert_eq!(scene.read("masks/a.png").unwrap(), "his");
    assert!(scene.read("masks/b.png").is_none());
}

#[test]
fn a_damaged_pack_is_not_used_and_an_old_list_does_nothing() {
    let scene = Scene::new();
    scene.put(5, &[("a", &[("masks/a.png", "a")])]);
    fs::write(scene.folder.path().join("net/p5-0.zip"), "nonsense").unwrap();
    let look = scene.run();
    assert_eq!((look.changes, look.fault), (0, Some(Fault::Offline)));
    scene.put(6, &[("a", &[("masks/a.png", "a")])]);
    assert_eq!(scene.run().changes, 1);
    scene.put(4, &[]);
    scene.run();
    assert_eq!(scene.read("masks/a.png").unwrap(), "a");
}

#[test]
fn names_that_lead_elsewhere_are_refused() {
    for bad in ["../a", "/a", "a/../../b", "C:/a", "a\\b", ".hidden/a", "a//b", ""] {
        assert!(!catalog::is_inside(bad), "{bad}");
    }
    assert!(catalog::is_inside("materials/metal/steel_2.0/color.jpg"));
    let list = |file: &str| {
        let pack = serde_json::json!({"id": "a", "file": file, "sha256": "0".repeat(64), "bytes": 1, "files": []});
        serde_json::json!({"format": 1, "version": 1, "packs": [pack]}).to_string()
    };
    assert!(Catalog::read(&list("a.zip")).is_some() && Catalog::read(&list("../a.zip")).is_none());
}
