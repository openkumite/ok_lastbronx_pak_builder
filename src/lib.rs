//! Both front ends use the full Saturn disc. The ISO directory, game files and CD audio
//! span different tracks, so passing just the first data track loses most of the game.
mod combat;
mod rail;
mod screens;
use anyhow::{Result, ensure};
use ok_converter_common::disc::Disc;
use ok_lastbronx_converter::pack;
use ok_pak_common::builder::{Game, Input, InputKind, Job, Out, Pak, PakBuilder, Part, Renamed, Sources, Vfs};

const LOGIC: &[u8] = include_bytes!("../logic/lastbronx.wasm");
const MUSIC: &str = "music";
const MOVIES: &str = "movies";

pub const GAME: Game = Game {
    id: pack::KIND,
    name: "Last Bronx",
    version: env!("CARGO_PKG_VERSION"),
    data: 4,
    stage: Some("ALPHA"),
    inputs: &[Input {
        id: pack::KIND,
        name: "Last Bronx",
        about: "Sega Saturn, USA (MK-81078). Arcade, versus CPU, local versus and practice.",
        choose: "Choose the .cue with its .bin tracks beside it, a .chd, or a .zip or .7z of the disc.",
        required: true,
        kind: InputKind::Image,
        types: &[],
        bytes: 416_000_000,
        optional: &[
            Part { id: MUSIC, name: "CD music", bytes: 203_000_000 },
            Part { id: MOVIES, name: "Original AVI files (archive only)", bytes: 48_000_000 },
        ],
    }],
};

pub struct LastBronx;

impl PakBuilder for LastBronx {
    fn games(&self) -> &'static [Game] {
        &[GAME]
    }

    fn logic(&self) -> &'static [u8] {
        LOGIC
    }

    fn build(&self, game: &str, from: &Sources, job: &Job, out: &mut dyn Out) -> Result<()> {
        ensure!(game == GAME.id, "no game {game}");
        job.go()?;
        let mut disc = job.disc(from, game)?;
        let skip = |part: &str| from.get(game).is_some_and(|source| source.skip.iter().any(|s| s == part));
        if skip(MUSIC) {
            disc.tracks.retain(|track| !track.audio);
        } else {
            ensure!(
                disc.tracks.iter().filter(|t| t.audio && !t.is_empty()).map(|t| t.number).eq(3..=24),
                "Last Bronx USA needs CD tracks 03–24. Choose the complete disc or leave out CD music."
            );
        }

        // Stage concurrent writes for Pak::take's stable order.
        let files = job.folder(game);
        convert(&disc, job, &files, &|name| !skip(MOVIES) || !name.starts_with("movies/"))?;
        (job.log)("[lastbronx] Writing the OpenKumite pak");
        let pak = Pak::new(&GAME, LOGIC, job, out)?;
        pak.take(&files)?;
        pak.finish()
    }
}

/// Everything of the disc the game reads, into `files`, whose names have no `assets/` before them. Another pak that has
/// these fighters may do without what it does not want.
pub fn convert(disc: &Disc, job: &Job, files: &dyn Vfs, wanted: &(dyn Fn(&str) -> bool + Sync)) -> Result<()> {
    let dest = Renamed {
        to: files,
        name: &|path| {
            let name = path.strip_prefix("assets/")?;
            (!name.starts_with("raw/") && wanted(name)).then(|| name.to_owned())
        },
    };
    (job.log)("[lastbronx] Converting fighters, arenas and media");
    let mut index = pack::convert(&job.ctx(&dest), disc)?;
    let movies = wanted("movies/");
    // Do not leave references to omitted original files in the converter index.
    if let Some(resources) = index["resources"].as_array_mut() {
        resources.retain(|r| movies && r["file"].as_str().is_some_and(|p| p.starts_with("assets/movies/")));
    }
    if !movies {
        index["movies"] = serde_json::json!([]);
    }
    (job.log)("[lastbronx] Decoding title, selection and battle graphics");
    let mut source = pack::open(disc)?;
    let (atlas, rects) = screens::atlas(&mut source)?;
    index["combat"] = combat::read(&mut source)?;
    for (i, barrier) in rail::read(&mut source)?.iter().enumerate() {
        let file = format!("arenas/ST{}_rail.png", i + 1);
        files.write(&file, barrier)?;
        index["arenas"][i]["rail"] = format!("assets/{file}").into();
    }
    files.write("screens.png", &atlas)?;
    index["sprites"] = rects;
    files.write("manifest.json", &serde_json::to_vec(&index)?)?;
    Ok(())
}
