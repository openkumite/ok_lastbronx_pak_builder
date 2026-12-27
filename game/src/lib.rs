//! Last Bronx for OpenKumite. All assets come from the player's own Saturn disc.
mod banks;
mod fight;
mod grapple;
mod moves;
mod scenery;
mod screens;
mod ui;
mod view;

use anyhow::{Context, Result, ensure};
use fight::{Event, Fight, Mode};
use kumite_sdk::{self as sdk, Game, Input, Key, MusicFile, SoundFile, button};
use serde::Deserialize;

const COUNT: usize = 9;
// Portrait positions follow SEL_NA, independent of the converter's model order.
const GRID: [usize; 8] = [4, 1, 6, 2, 7, 0, 3, 5];
const MENU: [&str; 5] = ["ARCADE", "VS CPU", "VS PLAYER", "PRACTICE", "MOTION GALLERY"];
const MODES: [Mode; 4] = [Mode::Arcade, Mode::Solo, Mode::Versus, Mode::Practice];
const ART: [&str; COUNT] = ["YOKO", "JOE", "NAGI", "KURO", "YUSA", "TOM", "LISA", "ZAI", "RED"];
const NAMES: [&str; COUNT] = ["YOKO", "JOE", "NAGI", "KUROSAWA", "YUSAKU", "TOMMY", "LISA", "ZAIMOKU", "RED EYE"];

#[derive(Deserialize)]
struct Catalog {
    pack: String,
    format: u32,
    fighters: Vec<Fighter>,
    arenas: Vec<Arena>,
    images: Vec<Picture>,
    throws: [Vec<grapple::Pair>; COUNT],
    travel: [moves::Travel; COUNT],
    sprites: std::collections::BTreeMap<String, [u32; 4]>,
}
#[derive(Deserialize)]
struct Picture {
    file: String,
}
#[derive(Deserialize)]
struct Fighter {
    code: String,
    weapon: String,
    models: Vec<Model>,
}
#[derive(Deserialize)]
struct Model {
    file: String,
    clips: Vec<(String, u32)>,
}
#[derive(Deserialize)]
struct Arena {
    rail: String,
    name: String,
    file: String,
}
impl Catalog {
    fn load() -> Result<Self> {
        let data = sdk::file("assets/manifest.json").context("Missing asset index")?;
        let c: Self = serde_json::from_slice(&data)?;
        ensure!(
            c.pack == "lastbronx" && c.format == 1 && c.arenas.len() == COUNT && c.fighters.len() == COUNT,
            "This pak needs to be rebuilt from the USA disc"
        );
        let order = ["TON", "NUN", "SAI", "BOK", "SSK", "KON", "KAN", "HAM", "BOS"];
        for (f, code) in c.fighters.iter().zip(order) {
            ensure!(
                f.code == code && f.models.len() == 3 && f.models.iter().all(|m| !m.clips.is_empty()),
                "Incomplete fighter {code}"
            );
        }
        ensure!(
            c.throws.iter().all(|v| v.len() == 3 && v.iter().all(grapple::Pair::valid)),
            "Invalid paired motion data"
        );
        for (i, ids) in banks::TRAVEL.iter().enumerate() {
            for (&n, path) in ids.iter().zip(&c.travel[i]) {
                let clip = c.fighters[i].models[0].clips.get(n as usize);
                ensure!(
                    (2..=360).contains(&path.len()) && clip.is_some_and(|(_, frames)| *frames as usize == path.len()),
                    "Invalid motion track"
                );
            }
        }
        Ok(c)
    }
    // Red Eye has two illustrations. The other endings have three.
    fn painting(&self, fighter: usize, page: u8) -> Option<&str> {
        let name = format!("assets/images/{}{page}_E.png", ART[fighter]);
        self.images.iter().find(|p| p.file == name).map(|p| p.file.as_str())
    }
    fn model(&self, pick: Pick) -> &Model {
        &self.fighters[pick.id].models[pick.costume]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Pick {
    id: usize,
    costume: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Title,
    Mode,
    Select(usize),
    Arena,
    Battle,
    Gallery,
    Ending(u8),
}

struct Bronx {
    data: Catalog,
    sprites: screens::Sprites,
    view: view::View,
    page: Page,
    cursor: usize,
    picks: [Pick; 2],
    arena: usize,
    clock: u32,
    game: Option<Fight>,
    bout: usize,
    clip: usize,
    paused: bool,
    pause_choice: usize,
    tag_held: bool,
    yaw: f32,
    zoom: f32,
    track: u8,
    art: Option<String>,
}

fn cycle(n: usize, delta: isize, len: usize) -> usize {
    (n as isize + delta).rem_euclid(len as isize) as usize
}
fn play(file: &str, volume: f32) {
    let path = format!("assets/{file}.wav");
    if sdk::file_size(&path).is_some() {
        sdk::sound_file(SoundFile { path: &path, volume, speed: 1., voice: None, loop_at: None });
    }
}

impl Bronx {
    fn open() -> Result<Self> {
        let mut data = Catalog::load()?;
        let sprites = screens::Sprites::load(std::mem::take(&mut data.sprites))?;
        for i in 0..8 {
            view::image(20 + i, &format!("assets/vfx/{:02}.png", 14 + 2 * i))?;
        }
        Ok(Self {
            data,
            sprites,
            view: Default::default(),
            page: Page::Title,
            cursor: 0,
            picks: [Pick { id: 4, costume: 0 }, Pick { id: 1, costume: 0 }],
            arena: 0,
            clock: 0,
            game: None,
            bout: 0,
            clip: 0,
            paused: false,
            pause_choice: 0,
            tag_held: false,
            yaw: -0.65,
            zoom: 3.9,
            track: 0,
            art: None,
        })
    }
    fn music(&mut self) {
        let track = match self.page {
            Page::Battle => [6, 7, 8, 9, 10, 5, 11, 12, 13][self.arena],
            Page::Ending(_) => 17,
            Page::Title | Page::Mode => 3,
            _ => 4,
        };
        if track == self.track {
            return;
        }
        self.track = track;
        let path = format!("assets/music/track_{track:02}.flac");
        sdk::music_file(sdk::file_size(&path).map(|_| MusicFile {
            path: &path,
            gain: 0.42,
            looped: true,
            start: 0.,
            loop_at: 0.,
        }));
    }
    fn go(&mut self, page: Page) {
        self.page = page;
        self.clock = 0;
        if page != Page::Battle {
            self.game = None;
            sdk::share_keyboard(false);
            sdk::duck(false);
        }
        sdk::release_keys();
        sdk::touch_menu(page != Page::Battle);
    }
    fn start(&mut self, mode: Mode) {
        if mode == Mode::Arcade {
            // Each opponent once, Red Eye last unless the player chose him.
            let hero = self.picks[0].id;
            let id = [5, 0, 1, 2, 3, 4, 6, 7, 8].into_iter().filter(|&i| i != hero).nth(self.bout).unwrap_or(8);
            self.picks[1] = Pick { id, costume: 0 };
            self.arena = id;
        }
        if self.picks[0] == self.picks[1] {
            self.picks[1].costume = (self.picks[0].costume + 1) % 3;
        }
        if mode == Mode::Solo || mode == Mode::Demo {
            self.cursor = 1;
        }
        let mut fight = Fight::new(mode, self.picks.map(|p| p.id), self.picks.map(|p| self.data.travel[p.id].clone()));
        fight.throws = self.picks.map(|p| self.data.throws[p.id].clone());
        self.game = Some(fight);
        sdk::share_keyboard(mode == Mode::Versus);
        self.go(Page::Battle);
    }
    fn battle(&mut self, input: &Input) {
        let Some(game) = &mut self.game else { return };
        if game.paused {
            if let Some(&(_, key)) = input.keys.first() {
                match key {
                    Key::Up | Key::Down => {
                        self.pause_choice = cycle(self.pause_choice, if key == Key::Up { -1 } else { 1 }, 3);
                        play("sfx/SELE_05", 0.35);
                        return;
                    }
                    Key::Start | Key::Button(3) => {
                        match self.pause_choice {
                            1 => {
                                self.bout = 0;
                                self.go(Page::Select(0));
                            }
                            2 => self.go(Page::Title),
                            _ => {
                                game.paused = false;
                                sdk::duck(false);
                                sdk::release_keys();
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
        } else {
            self.clock = self.clock.wrapping_add(1);
        }
        let was_paused = game.paused;
        let event = game.tick(input);
        if was_paused != game.paused {
            self.pause_choice = 0;
            sdk::duck(game.paused);
            sdk::release_keys();
        }
        match event {
            Event::None => {}
            Event::Hit => play(&format!("sfx/GAME_{:02}", game.ticks % 4), 0.88),
            Event::Guard => play("sfx/GAME_10", 0.64),
            Event::Round => play("sfx/SELE_05", 0.48),
            Event::Finish(i) => {
                play("sfx/GAME_03", 1.);
                let code = &self.data.fighters[self.picks[i].id].code;
                play(&format!("voices/SR_{code}W1"), 0.94);
            }
            Event::Leave => self.go(Page::Title),
            Event::Continue => {
                let mode = game.mode;
                if mode == Mode::Arcade && game.wins[0] == 2 {
                    self.bout += 1;
                    if self.bout == COUNT - 1 {
                        self.go(Page::Ending(1));
                        return;
                    }
                }
                self.start(mode);
            }
        }
    }
    fn demo(&mut self) {
        self.picks = [Pick { id: 1, costume: 0 }, Pick { id: 3, costume: 1 }];
        self.arena = 5;
        self.start(Mode::Demo);
    }
    fn menu(&mut self, key: Key) {
        let by = match key {
            Key::Left | Key::Up | Key::Button(0) => -1,
            _ => 1,
        };
        let confirm = matches!(key, Key::Start | Key::Button(2 | 3));
        let back = matches!(key, Key::Back);
        play(if confirm { "sfx/SELE_01" } else { "sfx/SELE_05" }, 0.35);
        match self.page {
            Page::Title => match key {
                Key::Button(2) => self.demo(),
                Key::Button(3) => {
                    self.picks = [Pick { id: 4, costume: 0 }, Pick { id: 5, costume: 0 }];
                    self.arena = 5;
                    self.start(Mode::Solo);
                }
                Key::Back => sdk::exit(""),
                _ => {
                    self.cursor = match key {
                        Key::Up | Key::Left => MENU.len() - 1,
                        Key::Right | Key::Down => 1,
                        _ => 0,
                    };
                    self.go(Page::Mode);
                }
            },
            Page::Mode => match key {
                Key::Up | Key::Down | Key::Left | Key::Right => self.cursor = cycle(self.cursor, by, MENU.len()),
                Key::Back => self.go(Page::Title),
                _ if confirm => {
                    self.bout = 0;
                    self.picks = [Pick { id: 4, costume: 0 }, Pick { id: 1, costume: 0 }];
                    self.go(Page::Select(0));
                }
                _ => {}
            },
            Page::Select(side) => {
                let p = &mut self.picks[side];
                let position = GRID.iter().position(|id| *id == p.id).unwrap_or(7);
                match key {
                    Key::Up | Key::Down => p.id = GRID[cycle(position, 2 * by, 8)],
                    Key::Left | Key::Right => p.id = GRID[position ^ 1],
                    Key::Button(4) => p.id = if p.id == 8 { 4 } else { 8 },
                    Key::Button(0 | 1) => p.costume = cycle(p.costume, by, 3),
                    _ if back => self.go(if side == 1 { Page::Select(0) } else { Page::Mode }),
                    _ if confirm => {
                        if self.cursor == 4 {
                            self.clip = 0;
                            self.paused = false;
                            self.yaw = -0.65;
                            self.zoom = 3.9;
                            self.go(Page::Gallery);
                        } else if self.cursor == 0 {
                            self.start(Mode::Arcade)
                        } else if side == 0 {
                            self.go(Page::Select(1))
                        } else {
                            self.go(Page::Arena)
                        }
                    }
                    _ => {}
                }
            }
            Page::Arena => match key {
                Key::Up | Key::Down | Key::Left | Key::Right => self.arena = cycle(self.arena, by, COUNT),
                _ if back => self.go(Page::Select(1)),
                _ if confirm => self.start(MODES[self.cursor]),
                _ => {}
            },
            Page::Gallery => match key {
                Key::Button(0 | 1) => {
                    self.clip = cycle(self.clip, by, self.data.model(self.picks[0]).clips.len());
                    self.clock = 0;
                }
                Key::Button(2) => self.paused = !self.paused,
                Key::Button(3) => self.arena = cycle(self.arena, 1, COUNT),
                Key::Back | Key::Start => self.go(Page::Select(0)),
                _ => {}
            },
            Page::Ending(n) => {
                if confirm || back {
                    self.go(if back || self.data.painting(self.picks[0].id, n + 1).is_none() {
                        Page::Title
                    } else {
                        Page::Ending(n + 1)
                    });
                }
            }
            Page::Battle => {}
        }
    }
    fn tick(&mut self, input: &Input) {
        if self.page == Page::Battle {
            self.battle(input);
        } else {
            if self.page == Page::Gallery {
                let held = |b| f32::from(u8::from(input.pads.iter().any(|p| p & b != 0)));
                self.yaw += (held(button::RIGHT) - held(button::LEFT)) * 0.04;
                self.zoom = (self.zoom + (held(button::DOWN) - held(button::UP)) * 0.05).clamp(1.3, 9.);
                if input.blurred {
                    self.paused = true;
                }
            }
            if self.page != Page::Gallery || !self.paused {
                self.clock = self.clock.wrapping_add(1);
            }
            let tag = input.pads[0] & button::TAG != 0;
            if tag && !self.tag_held && matches!(self.page, Page::Select(_)) {
                self.menu(Key::Button(4));
            } else if let Some(&(_, key)) = input.keys.first() {
                self.menu(key);
            } else if self.page == Page::Title && self.clock >= 600 {
                self.demo();
            } else if matches!(self.page, Page::Select(_)) && self.clock >= 960 {
                self.menu(Key::Start);
            }
            self.tag_held = tag;
        }
        self.music();
    }
    fn draw(&mut self, size: [f32; 2]) -> Result<()> {
        let aspect = screens::aspect(size);
        let mut camera = None;
        match self.page {
            Page::Battle => {
                let f = self.game.as_ref().context("Missing match")?;
                camera = Some(self.view.battle(&self.data, self.picks, self.arena, f, aspect)?);
            }
            Page::Title | Page::Mode | Page::Select(_) => sdk::scene::show(None),
            Page::Ending(n) => {
                sdk::scene::show(None);
                let path = self.data.painting(self.picks[0].id, n).context("Missing ending picture")?;
                if self.art.as_deref() != Some(path) {
                    view::image(1, path)?;
                    self.art = Some(path.to_owned());
                }
            }
            page => {
                let t = self.clock as f32 * 0.009;
                let (actor, arena, clip, cam) = match page {
                    Page::Gallery => (Some(self.picks[0]), self.arena, Some(self.clip), [self.yaw, self.zoom, 0.]),
                    Page::Arena => (None, self.arena, None, [t * 0.28, 4., 0.]),
                    _ => return Ok(()),
                };
                self.view.preview(&self.data, arena, actor, clip, cam, self.clock)?;
            }
        }
        sdk::draw(ui::draw(self, size, camera.as_ref()));
        Ok(())
    }
}

// A bad pak exits through the engine's error screen, including missing display resources.
struct App(Option<Bronx>);
impl Game for App {
    fn new() -> Self {
        match Bronx::open() {
            Ok(g) => Self(Some(g)),
            Err(e) => {
                sdk::exit(&format!("Last Bronx: {e:#}"));
                Self(None)
            }
        }
    }
    fn tick(&mut self, input: &Input) {
        if let Some(g) = &mut self.0 {
            g.tick(input)
        }
    }
    fn draw(&mut self, size: [f32; 2]) {
        if let Some(g) = &mut self.0
            && let Err(e) = g.draw(size)
        {
            sdk::exit(&format!("Last Bronx: {e:#}"));
            self.0 = None;
        }
    }
}
sdk::game!(App);

#[cfg(test)]
mod tests;
