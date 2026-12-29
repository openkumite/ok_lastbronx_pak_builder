//! Draw in the original display coordinates. Screens use their own decoded
//! tile maps. Fighter selection and the HUD are composed from live game state.
use crate::{
    Bronx, GRID, Item, MENU, Page,
    fight::{Fight, HEALTH, Mode, Phase},
};
use anyhow::{Context, Result, ensure};
use kumite_sdk::{self as sdk, Align, Draw, Row};
use std::collections::BTreeMap;

const ATLAS: u32 = 41;
const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const GRAY: [u8; 4] = [176, 176, 184, 255];
const YELLOW: [u8; 4] = [248, 232, 24, 255];
const NAMES: [usize; 9] = [29, 23, 26, 24, 30, 28, 25, 31, 27];

pub const SEATS: [&str; 4] = ["1P", "2P", "3P", "4P"];
pub const COLORS: [[u8; 4]; 4] = [[248, 232, 24, 255], [40, 200, 248, 255], [248, 96, 168, 255], [112, 232, 96, 255]];

pub struct Sprites {
    size: [f32; 2],
    frames: BTreeMap<String, [u32; 4]>,
}

impl Sprites {
    pub fn load(frames: BTreeMap<String, [u32; 4]>) -> Result<Self> {
        let data = sdk::file("assets/screens.png").context("Rebuild the pak with the current disc converter")?;
        let img = image::load_from_memory_with_format(&data, image::ImageFormat::Png)?.into_rgba8();
        let (w, h) = img.dimensions();
        ensure!(
            frames.contains_key("title")
                && frames.values().all(|&[x, y, a, b]| x.saturating_add(a) <= w && y.saturating_add(b) <= h),
            "Invalid screen atlas"
        );
        ensure!(sdk::texture(ATLAS, [w, h], false, &img), "Could not load screen graphics");
        Ok(Self { size: [w as f32, h as f32], frames })
    }
}

struct Screen<'a> {
    sprites: &'a Sprites,
    out: &'a mut Vec<Draw>,
    scale: [f32; 2],
    offset: [f32; 2],
}

impl Screen<'_> {
    fn at(&self, x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
        let [sx, sy] = self.scale;
        [self.offset[0] + x * sx, self.offset[1] + y * sy, w * sx, h * sy]
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        self.out.push(Draw::Rect { at: self.at(x, y, w, h), round: 0., color });
    }
    fn tile(&mut self, name: &str, x: f32, y: f32) {
        self.sprite(name, x, y, 1., WHITE);
    }
    fn sprite(&mut self, name: &str, x: f32, y: f32, scale: f32, tint: [u8; 4]) {
        if let Some(rect) = self.sprites.frames.get(name) {
            let [u, v, w, h] = rect.map(|v| v as f32);
            let [a, b] = self.sprites.size;
            self.out.push(Draw::Image {
                texture: ATLAS,
                from: [u / a, v / b, w / a, h / b],
                at: self.at(x, y, w * scale, h * scale),
                tint,
            });
        }
    }
    fn centered(&mut self, name: &str, y: f32) {
        if let Some(rect) = self.sprites.frames.get(name) {
            self.tile(name, (704. - rect[2] as f32) * 0.5, y);
        }
    }
    fn label(&mut self, text: &str, x: f32, y: f32, scale: f32) {
        for (i, c) in text.bytes().enumerate() {
            let n = match c {
                b'A'..=b'Z' => c - b'A',
                b'0'..=b'9' => c - b'0' + 26,
                _ => continue,
            };
            self.sprite(&format!("font/{n}"), x + i as f32 * 8. * scale, y, scale, WHITE);
        }
    }
    fn title(&mut self, g: &Bronx) {
        if g.page == Page::Title {
            self.tile("title", 0., 16.);
            if g.clock % 60 < 44 {
                self.tile("start/0", 208., 336.);
            }
        } else {
            self.sprite("title", 0., 16., 1., [128, 128, 128, 255]);
            self.tile("menu/10", 336., 312.);
            self.tile("menu/9", 336., 400.);
            let text = match MENU[g.cursor] {
                Item::Teams | Item::Free if g.page == Page::Humans => {
                    &*format!("{} PLAYER{}", g.humans, if g.humans > 1 { "S" } else { "" })
                }
                Item::Arcade => return self.tile("menu/0", 248., 352.),
                Item::Versus => return self.tile("menu/7", 288., 352.),
                Item::Practice => return self.tile("menu/12", 208., 352.),
                Item::Solo => "VS CPU",
                Item::Teams => "2 VS 2",
                Item::Free => "FREE FOR ALL",
                Item::Online => "ONLINE",
                Item::Gallery => "MOTION GALLERY",
                Item::Exit => "EXIT GAME",
            };
            self.caption(text, 352., 2.);
            if g.page == Page::Humans {
                self.caption("THE COMPUTER PLAYS THE OTHERS", 452., 1.);
            }
        }
    }
    /// A row of the engine's own text, for what the game's font lacks.
    fn text(&mut self, text: &str, x: f32, y: f32, align: Align, color: [u8; 4]) {
        let [x, y, _, size] = self.at(x, y, 0., 18.);
        self.out.push(Draw::Text { text: text.into(), at: [x, y], size, align, row: Row::Middle, mono: false, color });
    }
    fn online(&mut self, g: &Bronx) {
        let o = &g.online;
        self.sprite("title", 0., 16., 1., [64, 64, 64, 255]);
        self.caption("ONLINE", 48., 3.);
        if o.open {
            self.text(
                &format!("Waiting for players: {} of {}", o.connected, o.players()),
                352.,
                220.,
                Align::Center,
                WHITE,
            );
            self.text("Back leaves the room", 352., 260., Align::Center, GRAY);
            return;
        }
        let code: String = o
            .code
            .iter()
            .enumerate()
            .map(|(i, n)| if i == o.digit { format!("[{n}]") } else { format!(" {n} ") })
            .collect();
        let mode = ["1 vs 1", "2 vs 2", "Free for all"][o.mode];
        let rows = [
            ("Mode", if o.host { mode.into() } else { format!("{mode} (the host decides)") }),
            ("Players online", o.players().to_string()),
            ("Room", if o.host { "Create" } else { "Join" }.into()),
            ("Room code", code),
            ("Server", if o.editing { format!("{}_", o.server) } else { o.server.clone() }),
            ("", if o.host { "CREATE ROOM" } else { "JOIN ROOM" }.into()),
        ];
        for (i, (name, value)) in rows.iter().enumerate() {
            let y = 130. + 40. * i as f32;
            if i == o.row {
                self.rect(48., y - 16., 608., 32., [160, 24, 24, 200]);
            }
            self.text(name, 64., y, Align::Left, GRAY);
            self.text(value, 240., y, Align::Left, WHITE);
        }
        let help = match o.row {
            3 => "Left and right choose a digit, punch and kick change it",
            4 if o.editing => "Type the address, then press Start",
            4 => "Start edits the matchbox server that all players use",
            5 => "Everyone needs the same server, code and number of players",
            _ => "Left and right change it",
        };
        self.text(if o.note.is_empty() { help } else { &o.note }, 352., 400., Align::Center, YELLOW);
    }
    fn select(&mut self, g: &Bronx, side: usize) {
        // Transparent portrait cells reveal the white backing plate.
        self.rect(272., 48., 160., 384., WHITE);
        self.tile("select/0", 0., 16.);
        // Two panels, so the third and fourth players take over those of the first two.
        for i in side / 2 * 2..=side {
            let pick = g.picks[i];
            let left_panel = i % 2 == 0;
            let pos = GRID.iter().position(|&id| id == pick.id).unwrap_or(7);
            let px = 272. + (pos % 2) as f32 * 80.;
            let py = 48. + (pos / 2) as f32 * 96.;
            let x = if left_panel { 64. } else { 464. };
            if i < 2 {
                self.tile(&format!("select/{}", 23 + i), x, 40.);
            } else {
                self.label(SEATS[i], x, 48., 3.);
            }
            self.rect(x, 104., 176., 184., if left_panel { [48, 0, 0, 255] } else { [0, 0, 40, 255] });
            self.tile(&format!("select/{}", 26 + i % 2), x, 104.);
            let name = format!("name/{}", NAMES[pick.id] - 23);
            let width = self.sprites.frames.get(&name).map_or(0., |r| r[2] as f32);
            self.tile(&name, x + 88. - width * 0.5, 280.);
            if pick.costume > 0 {
                self.label(&format!("TYPE {}", pick.costume + 1), x + 64., 312., 1.);
            }
            if pick.id == 8 {
                self.tile("select/21", px, py);
            }
            if i != side {
                continue;
            }
            let seconds = 16 - (g.clock / 60).min(16);
            for (j, n) in [seconds / 10, seconds % 10].into_iter().enumerate() {
                self.tile(&format!("select/{}", 11 + n as usize), x + 120. + 24. * j as f32, 48.);
            }
            let color = COLORS[i];
            let left = pos % 2 == 0;
            let edge = if left { px } else { px + 80. };
            let marker = if left { edge - 32. } else { edge };
            let y = py + 8.;
            self.label(SEATS[i], marker, y, 1.75);
            let dir = if left { 1. } else { -1. };
            for (offset, fill) in [(2., BLACK), (0., color)] {
                let corners = [[2., 0.], [14., 12.], [2., 24.]].map(|[dx, dy]| {
                    let [x, y, _, _] = self.at(edge + dir * (dx + offset), y + dy + offset, 0., 0.);
                    [x, y]
                });
                self.out.push(Draw::Polygon { corners: corners.to_vec(), color: fill });
            }
        }
    }
    fn caption(&mut self, text: &str, y: f32, scale: f32) {
        self.label(text, 352. - text.len() as f32 * 4. * scale, y, scale);
    }
    fn arena(&mut self, g: &Bronx) {
        self.rect(0., 16., 704., 72., [0, 0, 0, 192]);
        self.caption("STAGE SELECT", 36., 2.);
        self.rect(0., 350., 704., 114., [0, 0, 0, 192]);
        self.caption(&g.data.arenas[g.arena].name, 376., 2.);
        self.tile("menu/10", 336., 344.);
        self.tile("menu/9", 336., 412.);
        let names = g.picks.map(|p| crate::NAMES[p.id]);
        let [a, b, c, d] = names;
        let text = match MENU[g.cursor] {
            Item::Teams => format!("{a}  {b}  VS  {c}  {d}"),
            Item::Free => names.join("  VS  "),
            _ => format!("{a}  VS  {b}"),
        };
        self.caption(&text, 440., 1.);
    }
    fn gallery(&mut self, g: &Bronx) {
        let p = g.picks[0];
        let model = g.data.model(p);
        let f = &g.data.fighters[p.id];
        self.rect(0., 16., 704., 52., [0, 0, 0, 192]);
        self.label(&format!("{}   TYPE {}", crate::NAMES[p.id], p.costume + 1), 32., 24., 1.);
        self.label(&f.weapon.to_uppercase(), 32., 44., 1.);
        let clip = &model.clips[g.clip].0;
        let label = format!(
            "{}{}    {} OF {}",
            if g.paused { "PAUSE   " } else { "" },
            clip.replace('_', " "),
            g.clip + 1,
            model.clips.len()
        );
        self.label(&label, 672. - 8. * label.len() as f32, 32., 1.);
        self.rect(0., 424., 704., 40., [0, 0, 0, 192]);
        self.caption("1 2  MOTION      3  PAUSE      4  STAGE      START  BACK", 436., 1.);
    }
    /// Health of four fighters, two on each side of the clock.
    fn group(&mut self, f: &Fight) {
        for (i, p) in f.players.iter().enumerate() {
            // Teams sit together. Otherwise the bars follow where the fighters start.
            let (left, low) = if f.mode == Mode::Teams { (i < 2, i % 2 == 1) } else { (i % 2 == 0, i > 1) };
            let (x, y) = (if left { 48. } else { 432. }, if low { 80. } else { 40. });
            self.rect(x - 2., y - 2., 228., 14., COLORS[i]);
            self.rect(x, y, 224., 10., [32, 32, 32, 255]);
            for (health, color) in [(p.trail, [232, 0, 0, 255]), (p.hp, [0, 232, 0, 255])] {
                let width = 224. * f32::from(health) / f32::from(HEALTH);
                self.rect(if left { x + 224. - width } else { x }, y, width, 10., color);
            }
            let seat = if i < f.humans { SEATS[i] } else { "CPU" };
            let name = format!("{seat} {}", crate::NAMES[p.fighter]);
            self.label(&name, if left { x } else { x + 224. - name.len() as f32 * 8. }, y + 16., 1.);
            // A team's rounds are shown once.
            if f.mode == Mode::Free || !low {
                for k in 0..2 {
                    let won = if f.wins[f.side(i)] > k { "hud/46" } else { "hud/45" };
                    let k = 24. * f32::from(k);
                    self.tile(won, if left { 248. - k } else { 432. + k }, y + 14.);
                }
            }
            if p.combo >= 2 {
                let hits = format!("{} HITS", p.combo);
                self.label(&hits, if left { x + 104. } else { x + 72. }, y + 16., 1.);
            }
        }
    }
    fn battle(&mut self, g: &Bronx, f: &Fight) {
        if f.mode.group() {
            self.group(f);
        } else {
            self.tile("hud/43", 0., 16.);
        }
        for (i, p) in f.players.iter().enumerate().filter(|_| !f.mode.group()) {
            let left = i == 0;
            let name = format!("hud/{}", NAMES[p.fighter]);
            let width = self.sprites.frames.get(&name).map_or(0., |r| r[2] as f32);
            self.tile(&name, if left { 48. } else { 656. - width }, 72.);
            self.tile("hud/44", if left { 208. } else { 464. }, 72.);
            for k in 0..2 {
                self.tile(
                    if f.wins[i] > k { "hud/46" } else { "hud/45" },
                    if left { 280. - 24. * k as f32 } else { 408. + 24. * k as f32 },
                    72.,
                );
            }
            let base = if left { 56. } else { 424. };
            let bar = |health: u8| (224. * health as f32 / HEALTH as f32).round();
            let (hp, trail) = (bar(p.hp), bar(p.trail));
            for (y, c) in
                [184, 200, 200, 216, 216, 232, 232, 248, 248, 248, 248, 248, 248, 232, 232, 216].into_iter().enumerate()
            {
                // Health lost to the latest string shows red first.
                for (width, color) in [(trail, [c, 0, 0, 255]), (hp, [0, c, 0, 255])] {
                    if width > 0. {
                        self.rect(if left { base + 224. - width } else { base }, 48. + y as f32, width, 1., color);
                    }
                }
            }
            if p.combo >= 2 {
                let at = if left { 48. } else { 592. };
                self.tile(&format!("hud/{}", 32 + p.combo.min(9)), at, 96.);
                self.tile("hud/42", at + 16., 96.);
            }
        }
        if f.mode != Mode::Practice {
            let seconds = f.time / 60;
            let frac = f.time % 60 * 100 / 60;
            for (i, n) in [seconds / 10, seconds % 10].into_iter().enumerate() {
                self.tile(&format!("hud/{}", 2 + n), 312. + 24. * i as f32, 40.);
            }
            self.tile("hud/22", 360., 40.);
            for (i, n) in [frac / 10, frac % 10].into_iter().enumerate() {
                self.tile(&format!("hud/{}", 12 + n), 360. + 16. * i as f32, 64.);
            }
        }
        let stage = &g.data.arenas[g.arena].name;
        let mut x = 48.;
        if f.mode == Mode::Arcade {
            self.label(&format!("STAGE {}", g.bout + 1), x, 424., 1.);
            x += 72.;
            let elapsed = (crate::fight::CLOCK - f.time) as u32;
            self.label(&format!("{} {:02}", elapsed / 60, elapsed % 60 * 100 / 60), 600., 424., 1.);
        }
        self.label(stage, x, 424., 1.);
        if f.mode == Mode::Demo {
            self.tile("logo", 448., 376.);
            if g.clock % 60 < 44 {
                self.tile("start/0", 208., 336.);
            }
        }
        if f.mode == Mode::Practice {
            self.label(&format!("DAMAGE {}", HEALTH - f.players[1].hp), 528., 424., 1.);
        }
        match f.phase {
            Phase::Ready(n) if n > 18 => {
                self.tile("round", 240., 208.);
                self.tile(&format!("round{}", f.round.min(9)), 432., 208.);
            }
            Phase::Ready(_) => self.centered("fight", 200.),
            Phase::Result(n) => {
                let name = if n < 45 {
                    if f.time == 0 { "timeout" } else { "ko" }
                } else if let Some(winner) = f.winner() {
                    if (0..f.players.len()).all(|i| f.side(i) != winner || f.players[i].hp == HEALTH) {
                        "perfect"
                    } else if winner == 1 && f.mode == Mode::Arcade {
                        "lose"
                    } else {
                        "winner"
                    }
                } else {
                    "draw"
                };
                self.centered(name, 192.);
                if let Some(winner) = f.winner().filter(|_| n >= 45 && f.mode.group()) {
                    let first = (0..f.players.len()).find(|&i| f.side(i) == winner).unwrap_or(0);
                    let side = if f.mode == Mode::Teams { ["TEAM 1", "TEAM 2"][winner] } else { SEATS[first] };
                    self.caption(side, 260., 3.);
                }
                if f.finished() && n >= 45 && f.mode != Mode::Demo {
                    self.tile("start/0", 208., 336.);
                }
            }
            _ => {}
        }
        if f.paused {
            self.rect(0., 0., 704., 480., [0, 0, 0, 156]);
            self.centered("pause/0", 144.);
            for (i, label) in ["pause/3", "pause/2", "pause/4"].iter().enumerate() {
                let y = 208. + 40. * i as f32;
                self.tile(label, 232., y);
                if i == g.pause_choice {
                    self.tile("pause/5", 200., y);
                }
            }
            self.label("EXIT GAME", 232., 328., 2.);
            if g.pause_choice == 3 {
                self.tile("pause/5", 200., 328.);
            }
        }
    }
}

pub fn aspect([w, h]: [f32; 2]) -> f32 {
    if (w * 480. - h * 704.).abs() < 1. { 704. / 480. } else { 302. / 240. }
}

pub fn draw(g: &Bronx, size: [f32; 2], out: &mut Vec<Draw>) {
    let [w, h] = size;
    // At native raster sizes retain 1:1 pixels. Otherwise correct the NTSC pixel aspect.
    let aspect = aspect(size);
    let active = h.min(w / aspect);
    let offset = [(w - active * aspect) / 2., (h - active) / 2.];
    let mut screen = Screen { sprites: &g.sprites, out, offset, scale: [active * aspect / 704., active / 480.] };
    if matches!(g.page, Page::Title | Page::Mode | Page::Humans | Page::Online | Page::Select(_) | Page::Ending(_)) {
        screen.out.push(Draw::Rect { at: [0., 0., w, h], round: 0., color: BLACK });
    }
    match g.page {
        Page::Title | Page::Mode | Page::Humans => screen.title(g),
        Page::Online => screen.online(g),
        Page::Select(i) => screen.select(g, i),
        Page::Ending(_) => {
            screen.out.push(Draw::Image {
                texture: 1,
                at: screen.at(0., 16., 704., 448.),
                from: [0., 0., 1., 1.],
                tint: WHITE,
            });
        }
        Page::Arena => screen.arena(g),
        Page::Gallery => screen.gallery(g),
        Page::Battle => {
            if let Some(f) = &g.game {
                screen.battle(g, f);
            }
        }
    }
    if g.online.stalled > 30 {
        screen.caption("WAITING FOR THE OTHER PLAYERS", 400., 1.);
    }
    if matches!(g.page, Page::Battle | Page::Arena | Page::Gallery) {
        let [dx, dy] = screen.offset;
        let band = dy + 16. * screen.scale[1];
        for at in [[0., 0., dx, h], [w - dx, 0., dx, h], [0., 0., w, band], [0., h - band, w, band]] {
            screen.out.push(Draw::Rect { at, round: 0., color: BLACK });
        }
    }
}
