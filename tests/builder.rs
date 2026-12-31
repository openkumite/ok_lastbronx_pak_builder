//! Exercise the shared CLI and the PakBuilder used by the WASI module.
use anyhow::Result;
use kumite_pak::Pak;
use ok_lastbronx_pak_builder::{GAME, LastBronx};
use ok_pak_common::builder::{Files, InputKind, PakBuilder, Source, Sources};
use ok_pak_common::cli::build_file;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::BufReader,
    path::Path,
    sync::atomic::AtomicU64,
};

fn build(game: &str, disc: Option<&Path>, out: &Path, stop: bool, skip: &[&str]) -> Result<()> {
    let mut from = Sources::new();
    if let Some(image) = disc {
        from.insert(
            GAME.id.into(),
            Source { files: Files::at(image, InputKind::Image)?, skip: skip.iter().map(|s| s.to_string()).collect() },
        );
    }
    build_file(&LastBronx, game, &from, out, &|_| {}, &|| stop, &AtomicU64::default())
}

#[test]
fn advertises_one_disc_and_embeds_the_sdk_game() {
    let [game] = LastBronx.games() else { panic!("one game") };
    let [disc] = game.inputs else { panic!("one disc") };
    assert_eq!((game.id, disc.id, disc.required, disc.kind), ("lastbronx", "lastbronx", true, InputKind::Image));
    assert_eq!(game.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(game.data, 5);
    assert_eq!(disc.optional.iter().map(|p| p.id).collect::<Vec<_>>(), ["music", "movies"]);
    let wasm = LastBronx.logic();
    assert!(wasm.starts_with(b"\0asm"));
    for name in ["kumite_api", "kumite_start", "kumite_tick", "kumite_draw"] {
        assert!(wasm.windows(name.len()).any(|w| w == name.as_bytes()));
    }
}

#[test]
fn errors_preserve_a_finished_pak_and_clean_work_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("game.pak");
    let image = dir.path().join("one.cue");
    fs::write(&out, b"previous pak")?;
    fs::write(dir.path().join("disk.bin"), [0; 2352 * 20])?;
    fs::write(&image, "FILE \"disk.bin\" BINARY\n TRACK 01 MODE1/2352\n INDEX 01 00:00:00\n")?;
    for (id, disc, stop, why) in [
        ("other", None, false, "no game"),
        (GAME.id, None, false, "disc is missing"),
        (GAME.id, Some(image.as_path()), true, "cancelled"),
        (GAME.id, Some(image.as_path()), false, "CD tracks"),
    ] {
        let e = build(id, disc, &out, stop, &[]).unwrap_err();
        assert!(format!("{e:#}").contains(why), "{e:#}");
        assert_eq!(fs::read(&out)?, b"previous pak");
        assert!(!out.with_extension("part").exists() && !out.with_extension("work").exists());
    }
    // Omitting music permits a data-only image but still requires a real USA disc.
    let error = build(GAME.id, Some(&image), &out, false, &["music"]).unwrap_err();
    assert!(!error.to_string().contains("CD tracks"));
    assert_eq!(fs::read(out)?, b"previous pak");
    Ok(())
}

fn verify(path: &Path, music: bool, movies: bool) -> Result<()> {
    let mut pak = Pak::open(BufReader::new(File::open(path)?))?;
    pak.verify()?;
    assert_eq!(pak.manifest().id, GAME.id);
    assert_eq!(pak.manifest().version, GAME.version);
    assert_eq!(pak.manifest().data, GAME.data);
    assert_eq!(pak.logic()?, LastBronx.logic());
    let index: Value = serde_json::from_slice(&pak.read("assets/manifest.json")?)?;
    assert_eq!(index["source"], "MK-81078");
    assert_eq!(index["pack"], GAME.id);
    let names = pak.names()?;
    assert!(names.iter().any(|n| n == "assets/screens.png"));
    let atlas = image::load_from_memory_with_format(&pak.read("assets/screens.png")?, image::ImageFormat::Png)?;
    let tiles: std::collections::BTreeMap<String, [u32; 4]> = serde_json::from_value(index["sprites"].clone())?;
    let [_, _, w, h] = tiles["title"];
    assert_eq!([w, h], [704, 448]);
    for (name, [x, y, w, h]) in tiles {
        assert!(w > 0 && h > 0 && x + w <= atlas.width() && y + h <= atlas.height(), "{name}");
    }
    assert!(!names.iter().any(|p| p.starts_with("assets/raw/") || p.starts_with("assets/assets/")));
    for (folder, count) in [
        ("models", 27),
        ("textures", 27),
        ("images", 52),
        ("voices", 64),
        ("vfx", 52),
        ("sfx", 117),
        ("music", if music { 22 } else { 0 }),
        ("movies", if movies { 10 } else { 0 }),
    ] {
        let dir = format!("assets/{folder}/");
        assert_eq!(names.iter().filter(|p| p.starts_with(&dir)).count(), count, "{folder}");
    }
    let rows = |name: &str| index[name].as_array().unwrap();
    assert_eq!(rows("fighters").len(), 9);
    assert_eq!(rows("arenas").len(), 9);
    assert_eq!(rows("combat").len(), 9);
    for style in rows("combat") {
        for part in ["actions", "commands", "moves", "spheres"] {
            assert!(style[part].as_array().is_some_and(|list| !list.is_empty()), "{part}");
        }
        assert!(style["throws"].as_object().is_some_and(|throws| throws.len() >= 3));
        let moves = style["moves"].as_array().unwrap().iter().chain(style["throws"].as_object().unwrap().values());
        let cues: Vec<_> = moves.filter_map(|m| m["cues"].as_array()).flatten().map(|c| &c[1]).collect();
        assert!(cues.len() > 20);
        for file in cues.into_iter().chain([&style["swing"]]) {
            let path = format!("assets/{}.wav", file.as_str().unwrap());
            assert!(names.contains(&path), "no sound {path}");
        }
    }
    assert_eq!(rows("music").len(), if music { 22 } else { 0 });
    assert_eq!(rows("movies").len(), if movies { 10 } else { 0 });
    assert_eq!(rows("resources").len(), rows("movies").len());
    assert_eq!(rows("fighters").iter().map(|f| f["models"][0]["clips"].as_array().unwrap().len()).sum::<usize>(), 1618);
    fn check_paths(value: &Value, names: &[String]) {
        match value {
            Value::Object(obj) => obj.values().for_each(|v| check_paths(v, names)),
            Value::Array(arr) => arr.iter().for_each(|v| check_paths(v, names)),
            Value::String(path) if path.starts_with("assets/") => {
                assert!(names.contains(path), "dangling asset {path}")
            }
            _ => {}
        }
    }
    check_paths(&index, &names);
    for name in names.iter().filter(|n| n.starts_with("assets/")) {
        let magic = match name.rsplit('.').next().unwrap() {
            "glb" => b"glTF",
            "png" => b"\x89PNG",
            "flac" => b"fLaC",
            "AVI" | "wav" => b"RIFF",
            "json" => continue,
            _ => panic!("unexpected asset {name}"),
        };
        assert_eq!(pak.read_part(name, 0, 4)?, magic, "{name}");
    }
    Ok(())
}

#[test]
fn whole_disc_and_optional_parts() -> Result<()> {
    let Some(image) = std::env::var_os("LASTBRONX_DISC") else { return Ok(()) };
    let temp = tempfile::tempdir()?;
    let out = temp.path().join("game.pak");
    for skip in [&[][..], &["music", "movies"]] {
        build(GAME.id, Some(Path::new(&image)), &out, false, skip)?;
        verify(&out, !skip.contains(&"music"), !skip.contains(&"movies"))?;
    }
    Ok(())
}

#[test]
fn render_with_openkumite() -> Result<()> {
    let (Some(engine), Some(pak)) = (std::env::var_os("OPENKUMITE"), std::env::var_os("OK_LASTBRONX_PAK")) else {
        return Ok(());
    };
    let temp = tempfile::tempdir()?;
    let render = |ticks: &str, pads: &str| -> Result<Vec<u8>> {
        let path = temp.path().join(format!("{ticks}.png"));
        let result = std::process::Command::new(&engine)
            .arg(&pak)
            .args(["--size", "704x480", "--frames", ticks, "--pads", pads, "--shot"])
            .arg(&path)
            .env("OPENKUMITE_SAVE_DIR", temp.path())
            .output()?;
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        let bytes = fs::read(path)?;
        assert!(bytes.starts_with(b"\x89PNG") && bytes.len() > 10_000);
        Ok(bytes)
    };
    let title = render("19", "0")?;
    // Hash the native RGBA raster, independent of PNG encoder and metadata.
    let raster = image::load_from_memory_with_format(&title, image::ImageFormat::Png)?.to_rgba8();
    assert_eq!(raster.dimensions(), (704, 480));
    assert_eq!(
        Sha256::digest(raster.as_raw()).as_slice(),
        &[
            0x9c, 0x62, 0x4f, 0xba, 0xd5, 0xa1, 0xa1, 0x0f, 0x0b, 0x80, 0x48, 0x7a, 0x08, 0xf0, 0x1a, 0xe4, 0x3f, 0x94,
            0x05, 0xec, 0x80, 0x6f, 0x2c, 0xa6, 0xae, 0x87, 0x8d, 0x92, 0x64, 0xaa, 0x5e, 0x07
        ]
    );
    let battle = render("137", "8,0,1")?;
    let pause = render("202", "8,0,1,256")?;
    assert!(title != battle && pause != battle);
    Ok(())
}
