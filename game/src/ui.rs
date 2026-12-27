//! Screen coordinates in a 720-high frame, with room for the menu at 4:3.
use crate::{
    Bronx, MENU, NAMES, Page,
    fight::{Fight, Mode, Phase},
};
use glam::{Vec2, Vec3};
use kumite_sdk::{
    Align::{self, *},
    Draw, Row,
    scene::Scene,
};

type Color = [u8; 4];
const INK: Color = [10, 11, 20, 255];
const SHADE: Color = [9, 10, 18, 236];
const PAPER: Color = [255, 249, 226, 255];
const GREY: Color = [189, 190, 201, 255];
const YELLOW: Color = [255, 205, 30, 255];
const RED: Color = [233, 52, 35, 255];
const CYAN: Color = [70, 221, 230, 255];

struct Hud {
    v: Vec<Draw>,
    w: f32,
    h: f32,
    s: f32,
}
impl Hud {
    fn rect(&mut self, at: [f32; 4], color: Color) {
        self.v.push(Draw::Rect { at: at.map(|x| x * self.s), round: 0., color });
    }
    fn poly(&mut self, p: &[[f32; 2]], color: Color) {
        self.v.push(Draw::Polygon { corners: p.iter().map(|xy| xy.map(|x| x * self.s)).collect(), color });
    }
    fn bar(&mut self, at: [f32; 4], color: Color) {
        let [x, y, w, h] = at;
        let k = h * 0.23;
        self.poly(&[[x + k, y], [x + w + k, y], [x + w, y + h], [x, y + h]], color);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, color: Color, align: Align, text: impl Into<String>) {
        self.v.push(Draw::Text {
            text: text.into(),
            at: [x * self.s, y * self.s],
            size: size * self.s,
            align,
            row: Row::Middle,
            mono: false,
            color,
        });
    }
    fn center(&mut self, y: f32, size: f32, color: Color, s: impl Into<String>) {
        self.text(self.w / 2., y, size, color, Center, s);
    }
    fn footer(&mut self, s: &str) {
        self.rect([0., self.h - 49., self.w, 49.], SHADE);
        self.center(self.h - 25., 18., PAPER, s);
    }
    fn panel(&mut self) {
        let edge = 440.;
        self.poly(&[[0., 0.], [edge + 75., 0.], [edge - 48., self.h], [0., self.h]], SHADE);
        self.poly(&[[edge + 75., 0.], [edge + 81., 0.], [edge - 42., self.h], [edge - 48., self.h]], RED);
        self.poly(&[[edge + 85., 0.], [edge + 88., 0.], [edge - 35., self.h], [edge - 38., self.h]], YELLOW);
    }
    // Original slanted display lettering drawn on the same primitives as the life bars.
    fn mark(&mut self, x: f32, y: f32, unit: f32, word: &str, color: Color) {
        for (n, ch) in word.chars().enumerate() {
            let transform = |a: f32, b: f32| [x + unit * (n as f32 * 7. + a + (9. - b) * 0.21), y + unit * b];
            let mut band = |a: f32, b: f32, w: f32, h: f32, shift: f32| {
                self.poly(
                    &[
                        transform(a, b),
                        transform(a + w, b),
                        transform(a + w + shift, b + h),
                        transform(a + shift, b + h),
                    ],
                    color,
                )
            };
            match ch {
                'L' => {
                    band(0., 0., 2., 9., 0.);
                    band(0., 7., 6., 2., 0.);
                }
                'A' => {
                    band(0., 0., 2., 9., 0.);
                    band(4., 0., 2., 9., 0.);
                    band(0., 0., 6., 2., 0.);
                    band(1., 4., 4., 1.8, 0.);
                }
                'S' => {
                    for b in [0., 3.6, 7.2] {
                        band(0., b, 6., 1.8, 0.);
                    }
                    band(0., 0., 2., 5., 0.);
                    band(4., 4., 2., 5., 0.);
                }
                'T' => {
                    band(0., 0., 6., 2., 0.);
                    band(2., 1., 2., 8., 0.);
                }
                'B' | 'R' | 'O' => {
                    band(0., 0., 2., 9., 0.);
                    band(0., 0., 5.4, 1.8, 0.);
                    band(4., 0.6, 2., if ch == 'O' { 7.8 } else { 4.2 }, 0.);
                    if ch != 'O' {
                        band(0., 3.6, 5.4, 1.8, 0.);
                    }
                    if ch != 'R' {
                        band(0., 7.2, 5.4, 1.8, 0.);
                        band(4., 4.6, 2., 3.8, 0.);
                    } else {
                        band(2.6, 4.7, 2.1, 4.3, 1.6);
                    }
                }
                'N' => {
                    band(0., 0., 1.8, 9., 0.);
                    band(4.2, 0., 1.8, 9., 0.);
                    band(0., 0., 2., 9., 4.);
                }
                _ => {
                    band(0., 0., 2.15, 9., 3.85);
                    band(3.85, 0., 2.15, 9., -3.85);
                }
            }
        }
    }
    fn title(&mut self, g: &Bronx) {
        self.panel();
        let y = (self.h - 720.) * 0.5;
        for i in 0..3 {
            self.bar([57. + i as f32 * 12., y + 52., 8., 15.], RED);
        }
        self.text(105., y + 59., 17., PAPER, Left, "OPENKUMITE    /    SATURN");
        for (dx, dy, a, b) in [(4., 6., RED, RED), (0., 0., PAPER, YELLOW)] {
            self.mark(68. + dx, y + 92. + dy, 10., "LAST", a);
            self.mark(46. + dx, y + 193. + dy, 10., "BRONX", b);
        }
        for (i, label) in MENU.iter().enumerate() {
            let yy = y + 360. + i as f32 * 52.;
            let active = i == g.cursor;
            if active {
                self.bar([43., yy - 23., 331., 46.], YELLOW);
                self.bar([380., yy - 23., 10., 46.], RED);
            }
            self.text(67., yy, 17., if active { INK } else { GREY }, Left, format!("0{}", i + 1));
            self.text(116., yy, 24., if active { INK } else { PAPER }, Left, *label);
        }
        self.text(51., y + 642., 19., YELLOW, Left, "START    Select");
        self.text(51., y + 673., 17., GREY, Left, "3    Demo           4    Quick fight");
    }
    fn select(&mut self, g: &Bronx, side: Option<usize>) {
        self.panel();
        let y = (self.h - 720.) * 0.5;
        self.text(48., y + 54., 18., YELLOW, Left, MENU[g.cursor]);
        let title = match side {
            Some(0) => "CHOOSE FIGHTER",
            Some(_) => "CHOOSE RIVAL",
            None => "CHOOSE ARENA",
        };
        self.text(46., y + 95., 35., PAPER, Left, title);
        let pick = g.picks[side.unwrap_or(0)];
        for (i, a) in g.data.arenas.iter().enumerate() {
            let row = y + 160. + i as f32 * 44.;
            let selected = i == if side.is_some() { pick.id } else { g.arena };
            let name = if side.is_some() { NAMES[i] } else { &a.name };
            if selected {
                self.bar([40., row - 19., 341., 38.], YELLOW);
            }
            self.text(60., row, 16., if selected { INK } else { GREY }, Left, format!("0{}", i + 1));
            self.text(103., row, 22., if selected { INK } else { PAPER }, Left, name);
        }
        self.rect([48., y + 554., 316., 2.], RED);
        let (name, hint) = if side.is_some() {
            let f = &g.data.fighters[pick.id];
            (f.name.clone(), format!("{}    /    {}", f.weapon, g.data.model(pick).name))
        } else {
            (format!("{}   VS   {}", NAMES[g.picks[0].id], NAMES[g.picks[1].id]), "Start match".into())
        };
        self.text(48., y + 586., 24., PAPER, Left, name);
        self.text(48., y + 619., 19., YELLOW, Left, hint);
        self.footer(if side.is_some() {
            "Arrows    Fighter          1 / 2    Costume          Start    Confirm          3    Back"
        } else {
            "Arrows    Arena          Start    Fight          3    Back"
        });
    }
    fn banner(&mut self, label: &str, help: &str) {
        let y = self.h * 0.46;
        self.bar([self.w / 2. - 235., y - 49., 449., 98.], SHADE);
        self.bar([self.w / 2. - 235., y + 43., 449., 6.], RED);
        self.center(y - 13., 42., YELLOW, label);
        self.center(y + 23., 17., PAPER, help);
    }
    fn battle(&mut self, g: &Bronx, f: &Fight, scene: &Scene) {
        let (w, h) = (self.w, self.h);
        let mid = w * 0.5;
        if let Some(hit) = f.impact {
            let eye = Vec3::from(scene.eye);
            let forward = (Vec3::from(scene.target) - eye).normalize();
            let right = forward.cross(Vec3::Y).normalize();
            let up = right.cross(forward);
            let spot = Vec3::new(hit.point.x, if hit.low { 0.39 } else { 1.27 }, hit.point.y) - eye;
            let pt = Vec2::new(spot.dot(right) * h / w, spot.dot(up)) / (spot.dot(forward) * (scene.fov * 0.5).tan());
            let r = 84. - hit.age as f32 * 2.;
            self.v.push(Draw::Light {
                texture: 20 + u32::from(hit.age / 2),
                from: [0., 0., 1., 1.],
                at: [(1. + pt.x) * mid - r, (1. - pt.y) * h * 0.5 - r, 2. * r, 2. * r].map(|x| x * self.s),
                tint: if hit.blocked { [104, 213, 255] } else { [255, 184, 55] },
            });
        }
        for (i, player) in f.players.iter().enumerate() {
            let left = i == 0;
            let align = if left { Left } else { Right };
            let x = if left { 38. } else { w - 38. };
            let len = mid - 108.;
            let base = if left { 32. } else { mid + 76. };
            let hp = len * player.hp as f32 / 100.;
            let tint = if left { YELLOW } else { CYAN };
            self.bar([base - 5., 24., len + 10., 68.], SHADE);
            self.bar([base, 62., len, 24.], [112, 27, 26, 255]);
            if hp > 0. {
                self.bar([if left { base + len - hp } else { base }, 62., hp, 24.], tint);
            }
            self.text(x + if left { 8. } else { 0. }, 43., 24., PAPER, align, NAMES[player.fighter]);
            for k in 0..2 {
                let at = if left { mid - 99. - k as f32 * 21. } else { mid + 89. + k as f32 * 21. };
                self.bar([at, 36., 14., 14.], if f.wins[i] > k { tint } else { [88, 85, 90, 255] });
            }
            if player.combo >= 2 {
                self.text(x, 128., 28., INK, align, format!("{} HIT", player.combo));
                self.text(x, 125., 28., tint, align, format!("{} HIT", player.combo));
            }
        }
        self.bar([mid - 68., 17., 121., 81.], INK);
        self.center(
            57.,
            54.,
            PAPER,
            if f.mode == Mode::Practice { "--".into() } else { format!("{:02}", f.time.div_ceil(60)) },
        );
        let mode = match f.mode {
            Mode::Demo => "DEMO     /     Start to take over".into(),
            Mode::Arcade => format!("ARCADE    {:02} / 08", g.bout + 1),
            Mode::Practice => format!(
                "PRACTICE     /     {:.1} m     /     {}     /     {} damage",
                f.players[0].pos.distance(f.players[1].pos),
                f.players[0].action.name(),
                100 - f.players[1].hp
            )
            .to_uppercase(),
            _ => format!("{}    /    ROUND {}", g.data.arenas[g.arena].name, f.round),
        };
        let half = if f.mode == Mode::Practice { 270. } else { 176. };
        self.bar([mid - half, h - 45., half * 2., 35.], SHADE);
        self.center(h - 28., 17., PAPER, mode);
        match f.phase {
            Phase::Ready(_) => self.banner(&format!("ROUND {}", f.round), &g.data.arenas[g.arena].name),
            Phase::Play if f.ticks < 106 && f.mode != Mode::Practice => self.banner("FIGHT", ""),
            Phase::Result(n) => {
                let title = if n < 45 && f.time == 0 {
                    "TIME UP".to_string()
                } else if n < 45 {
                    "K.O.".into()
                } else if let Some(i) = f.winner() {
                    format!("{} WINS", NAMES[f.players[i].fighter])
                } else {
                    "DRAW".into()
                };
                let help = if !f.finished() || n < 45 {
                    ""
                } else if f.mode == Mode::Arcade {
                    "Start    Continue"
                } else {
                    "Start    Rematch       Back    Menu"
                };
                self.banner(&title, help);
            }
            _ => {}
        }
        if f.paused {
            self.rect([0., 0., w, h], [4, 4, 9, 178]);
            self.bar([mid - 324., h / 2. - 160., 589., 320.], SHADE);
            self.center(h / 2. - 106., 42., YELLOW, "PAUSED");
            for (i, s) in [
                "Left / Right    Move          Up / Down    Circle",
                "1    Strike           2    Kick           3    Guard           4    Power",
                "Down + 2    Sweep          Down + 3    Low guard",
                "Start    Resume         3    Restart         Back    Menu",
            ]
            .iter()
            .enumerate()
            {
                self.center(h / 2. - 39. + i as f32 * 42., 20., if i == 3 { YELLOW } else { PAPER }, *s);
            }
        }
    }
}

pub fn draw(g: &Bronx, size: [f32; 2], camera: Option<&Scene>) -> Vec<Draw> {
    let s = (size[0] / 960.).min(size[1] / 720.).max(0.01);
    let (w, h) = (size[0] / s, size[1] / s);
    let mut ui = Hud { w, h, s, v: vec![] };
    match g.page {
        Page::Title => ui.title(g),
        Page::Select(i) => ui.select(g, Some(i)),
        Page::Arena => ui.select(g, None),
        Page::Battle => {
            if let (Some(f), Some(c)) = (&g.game, camera) {
                ui.battle(g, f, c);
            }
        }
        Page::Gallery => {
            let p = g.picks[0];
            let m = g.data.model(p);
            ui.rect([0., 0., w, 60.], SHADE);
            ui.text(32., 30., 23., YELLOW, Left, format!("{}    /    {}", NAMES[p.id], m.name.to_uppercase()));
            ui.text(
                w - 32.,
                30.,
                21.,
                PAPER,
                Right,
                format!(
                    "{}    {}   /   {:03} of {}",
                    if g.paused { "PAUSED" } else { "" },
                    m.clips[g.clip].0,
                    g.clip + 1,
                    m.clips.len()
                ),
            );
            ui.footer(
                "Arrows    Orbit / Zoom       1 / 2    Clip       3    Pause       4    Arena       Start    Back",
            );
        }
        Page::Ending(n) => {
            ui.rect([0., 0., w, h], INK);
            let aw = ((h - 145.) * 704. / 448.).min(w);
            let ah = aw * 448. / 704.;
            ui.v.push(Draw::Image {
                texture: 1,
                at: [(w - aw) * 0.5, (h - ah) * 0.5, aw, ah].map(|v| v * s),
                from: [0., 0., 1., 1.],
                tint: [255; 4],
            });
            ui.center(42., 32., YELLOW, format!("ARCADE CLEAR     /     {}", NAMES[g.picks[0].id]));
            ui.footer(if g.data.painting(g.picks[0].id, n + 1).is_some() {
                "Start    Next"
            } else {
                "Start    Main menu"
            });
        }
    }
    ui.v
}
