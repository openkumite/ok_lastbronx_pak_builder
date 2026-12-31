use super::*;
use crate::fight::{Action, Ball, Body, CLOCK, HEALTH, Phase};
use crate::grapple::Pair;
use crate::moves::{Blow, Command, Move, Next, Pounce, Style, act};
use glam::Vec3Swizzles;
use sdk::Call;
use std::{fs::File, io::BufReader};

fn key(k: Key) -> Input {
    Input { keys: vec![(0, k)], ..Default::default() }
}
fn pads(a: u16, b: u16) -> Input {
    Input { pads: [a, b, 0, 0], ..Default::default() }
}
// The unit tests can run without the disc. This stand-in fighter has a high, a
// middle and a low attack, the low one also following up the high one, and one throw.
fn mock_style() -> std::sync::Arc<Style> {
    let still = |frames: u16| Move {
        clip: 0,
        kind: 0,
        flags: 0,
        frames,
        path: vec![[0, 300 << 16, 0]; 41],
        hits: vec![],
        open: 0,
        next: vec![],
        land: 0,
        pounce: None,
        cues: vec![(0, "sfx/YOKO_00".into())],
    };
    let blow = |start, level, damage| vec![Blow { start, active: 3, level, parts: 1 << 15, damage }];
    let walk = |step: i32| Move { path: (0..41).map(|i| [i * step, 300 << 16, 0]).collect(), ..still(40) };
    let next = vec![Next { directions: 0x3fe, buttons: 2, id: 0x55 }];
    let list = [
        still(40),
        walk(5 << 16),
        walk(-5 << 16),
        Move { hits: blow(13, 10, 10), open: 20, next, ..still(40) },
        Move { hits: blow(15, 3, 22), flags: 0x0800_0000, ..still(52) },
        Move { hits: blow(12, 0, 10), frames: 46, ..walk(10 << 16) },
        Move {
            pounce: Some(Pounce { takeoff: 10, land: 27, damage: 22, moves: [0x50; 2] }),
            path: vec![[0, 300 << 16, 0]; 31],
            ..still(30)
        },
    ];
    let mut moves = vec![None; 0x50];
    moves.extend(list.map(Some));
    let mut actions = vec![0x50; 0xb3];
    for (action, id) in [
        (act::FORWARD, 0x51),
        (act::BACK, 0x52),
        (act::STANDING + 1, 0x53),
        (act::STANDING + 2, 0x54),
        (act::CROUCHING + 2, 0x55),
        (act::POUNCE, 0x56),
    ] {
        actions[usize::from(action)] = id;
    }
    let path = vec![[0; 3]; 60];
    let pair = Pair {
        clips: Default::default(),
        paths: [path.iter().map(|_| [20_000_000, 0, 0]).collect(), path],
        frames: 60,
        hits: vec![[40, 30]],
        down: false,
        cues: vec![(30, "sfx/GAME_07".into())],
    };
    let throw = Command { buttons: 5, window: 6, steps: vec![0x7e, 0xffff], moves: [0x1001, 0] };
    std::sync::Arc::new(Style {
        actions,
        commands: vec![throw],
        moves,
        throws: [(1, pair)].into(),
        spheres: vec![],
        swing: "sfx/GAME_09".into(),
    })
}
fn mock_fight(mode: Mode, ids: impl Into<Vec<usize>>) -> Fight {
    let style = mock_style();
    assert!(style.valid(1));
    // A round torso, and a weapon that reaches one more meter.
    let body: Body =
        std::sync::Arc::new(|pos: glam::Vec2, facing: glam::Vec2, m: &Move, frame: f32, _: Option<f32>| {
            let ball = |ahead: f32, r, joint| Ball { at: (pos + facing * ahead).extend(1.).xzy(), r, joint };
            // Reach out only around the tick that should hit.
            let out = m.hits.iter().any(|h| frame / m.rate() > f32::from(h.start) + 0.5);
            vec![ball(0., 0.6, 0), ball(if out { 1. } else { 0. }, 0.2, 15)]
        });
    let ids = ids.into();
    let count = ids.len();
    Fight::new(mode, ids, vec![style; count], vec![body; count])
}
fn close(mode: Mode) -> Fight {
    let mut game = mock_fight(mode, [0, 0]);
    game.phase = Phase::Play;
    game.players[0].pos.x = -0.66;
    game.players[1].pos.x = 0.66;
    game
}
fn hps(f: &Fight) -> Vec<u8> {
    f.players.iter().map(|p| p.hp).collect()
}
/// Player two holds its pad for a while first, then player one presses.
fn strike(a: u16, b: u16) -> u8 {
    let mut f = close(Mode::Versus);
    for _ in 0..20 {
        f.tick(&pads(a & button::DOWN, b));
    }
    for _ in 0..50 {
        f.tick(&pads(a, b));
    }
    HEALTH - f.players[1].hp
}

#[test]
fn guard_and_crouch_follow_the_hit_level() {
    let low = button::DOWN;
    assert_eq!([strike(1, 0), strike(2, 0), strike(low | 2, 0)], [10, 22, 10]);
    assert_eq!([strike(1, 4), strike(2, 4), strike(low | 2, 4)], [0, 0, 10]);
    assert_eq!([strike(1, low | 4), strike(2, low | 4), strike(low | 2, low | 4)], [0, 22, 0]);
}

#[test]
fn attacks_keep_the_original_timing() {
    let mut f = close(Mode::Versus);
    let mut log = vec![];
    for tick in 0..60 {
        let before = f.players.clone();
        f.tick(&pads(u16::from(tick < 4), 0));
        if f.players[0].action != before[0].action {
            log.push(("move", tick));
        }
        if f.players[1].hp != before[1].hp {
            log.push(("hit", tick));
        }
        if f.players[1].action != before[1].action {
            log.push(("reaction", tick));
        }
    }
    // Traced from YUSAKU's punch: two ticks for a chord, then 13 before the active ones.
    assert_eq!(log, [("move", 2), ("hit", 15), ("reaction", 15), ("move", 42), ("reaction", 56)]);
}

#[test]
fn a_follow_up_and_a_throw_come_out() {
    let mut f = close(Mode::Versus);
    for tick in 0..60 {
        f.tick(&pads([1, 0, 0, 0, 0, 0, 2][tick.min(6)], 0));
    }
    assert_eq!((f.players[1].hp, f.players[0].combo), (HEALTH - 20, 2));
    let mut f = close(Mode::Versus);
    for _ in 0..40 {
        f.tick(&pads(5, 0));
    }
    assert_eq!(f.players[1].hp, HEALTH - 40);
}

#[test]
fn a_blow_and_a_throw_are_heard_once() {
    for (pad, sounds) in [(1, ["sfx/YOKO_00", "sfx/GAME_09", "sfx/GAME_06"]), (5, ["", "sfx/GAME_07", ""])] {
        let mut f = close(Mode::Versus);
        let mut heard = vec![];
        for tick in 0..60 {
            if let Event::Hit(sound) = f.tick(&pads(if tick < 8 { pad } else { 0 }, 0)) {
                heard.push(sound.to_string());
            }
            heard.extend(f.heard(0).into_iter().map(|(file, _)| file));
        }
        heard.sort();
        let mut sounds = sounds.map(String::from);
        sounds.sort();
        assert_eq!(
            heard.iter().filter(|s| !s.is_empty()).collect::<Vec<_>>(),
            sounds.iter().filter(|s| !s.is_empty()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn damage_depends_on_what_the_victim_was_doing() {
    // Player one's punch lands at tick 15, during or after the kick player two starts.
    let punch = |wait: usize| {
        let mut f = close(Mode::Versus);
        f.players[0].pos.x = -4.;
        for t in 0..wait + 16 {
            if t == wait {
                f.players[0].pos.x = f.players[1].pos.x - 1.32;
            }
            f.tick(&pads(u16::from(t >= wait), if t < 4 { 2 } else { 0 }));
        }
        HEALTH - f.players[1].hp
    };
    assert_eq!([punch(0), punch(20), punch(60)], [15, 12, 10]);
    // A second hit on a falling fighter does four fifths.
    let mut f = close(Mode::Versus);
    let mut hits = vec![];
    for t in 0..80 {
        if matches!(f.players[1].action, Action::Fall(_)) && f.players[0].action == Action::Stance(act::IDLE) {
            f.players[0].set(Action::Attack(0x54));
        }
        if let Action::Fall(_) = f.players[1].action {
            f.players[1].pos.x = f.players[0].pos.x + 1.32;
        }
        let hp = f.players[1].hp;
        f.tick(&pads(if t < 4 { 2 } else { 0 }, 0));
        if f.players[1].hp < hp {
            hits.push(hp - f.players[1].hp);
            f.players[0].set(Action::Stance(act::IDLE));
        }
    }
    assert_eq!(hits[..2], [22, 17]);
}

#[test]
fn a_reaction_moves_for_as_long_as_it_lasts() {
    let mut style = (*mock_style()).clone();
    let slow = Move { frames: 58, ..style.get(0x50).clone() };
    style.moves[0x50] = Some(slow);
    let mut f = close(Mode::Versus);
    f.styles[1] = std::sync::Arc::new(style);
    f.players[1].set(Action::Hit(0x48));
    let mut last = 0.;
    for _ in 1..58 {
        f.tick(&Input::default());
        let frame = f.players[1].motion(&f.styles[1]).1;
        assert!(matches!(f.players[1].action, Action::Hit(_)) && frame > last);
        last = frame;
    }
    assert_eq!(last, 40.);
    f.tick(&Input::default());
    assert_eq!(f.players[1].action, Action::Stance(act::IDLE));
}

#[test]
fn a_pounce_reaches_only_a_fighter_on_the_ground() {
    for (down, damage) in [(true, 22), (false, 0)] {
        let mut f = close(Mode::Versus);
        f.players[1].pos.x = 1.5;
        if down {
            f.players[1].set(Action::Lie);
        }
        for t in 0..60 {
            f.tick(&pads((button::UP * u16::from(t < 7)) | u16::from((3..7).contains(&t)), 0));
        }
        assert_eq!(HEALTH - f.players[1].hp, damage);
        assert!(f.players[0].pos.x < f.players[1].pos.x);
    }
}

#[test]
fn commands_read_the_direction_history() {
    // Newest first: 1 up, 2 down, 4 back, 8 forward.
    let run = |c: &Command, past: &[u8]| c.matches(|n| past.get(n).copied().unwrap_or(0));
    let tap = Command { buttons: 1, window: 0, steps: vec![0x68, 0], moves: [1, 0] };
    assert!(run(&tap, &[8, 8, 8]) && !run(&tap, &[8; 9]) && !run(&tap, &[4, 4]));
    let dash = Command { steps: vec![0x148, 0x108, 0], ..tap.clone() };
    assert!(run(&dash, &[8, 8, 0, 0, 8, 8]) && !run(&dash, &[8, 8]));
    let quarter = Command { window: 0x14, steps: vec![0x21, 0x40, 8, 4, 0xffff], ..tap };
    assert!(run(&quarter, &[8, 8, 10, 10, 2, 2]) && run(&quarter, &[0, 8, 10, 2]) && !run(&quarter, &[8, 8, 2]));
}

#[test]
fn practice_recovers_and_pause_stops_time() {
    let mut f = close(Mode::Practice);
    for _ in 0..32 {
        f.tick(&pads(2, 8));
    }
    assert_eq!(hps(&f), [HEALTH, HEALTH - 22]);
    f.tick(&key(Key::Start));
    let ticks = f.ticks;
    for _ in 0..180 {
        f.tick(&Input::default());
    }
    assert_eq!(f.ticks, ticks);
    f.tick(&key(Key::Start));
    for _ in 0..180 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[1].hp, HEALTH);
    assert_eq!(f.time, CLOCK);
}

#[test]
fn knockout_and_time_are_first_to_two() {
    let mut f = close(Mode::Versus);
    f.players[1].hp = 1;
    for _ in 0..16 {
        f.tick(&pads(1, 0));
    }
    assert_eq!(f.wins, [1, 0]);
    assert!(matches!(f.players[1].action, Action::Fall(_)));
    for _ in 0..140 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[1].action, Action::Lie);
    for _ in 0..110 {
        f.tick(&Input::default());
    }
    assert_eq!((f.round, f.phase), (2, Phase::Play));
    assert_eq!(f.players[1].hp, HEALTH);
    f.time = 1;
    f.players[1].hp = 99;
    assert_eq!(f.tick(&Input::default()), Event::Finish(0));
    assert!(f.finished());
    for _ in 0..46 {
        f.tick(&Input::default());
    }
    assert_eq!(f.tick(&key(Key::Start)), Event::Continue);
}

#[test]
fn demo_finishes_and_accepts_takeover() {
    let mut f = mock_fight(Mode::Demo, [0, 4]);
    f.tick(&key(Key::Start));
    assert_eq!(f.mode, Mode::Solo);
    let mut f = mock_fight(Mode::Demo, [0, 1]);
    for _ in 0..18000 {
        if f.tick(&Input::default()) == Event::Leave {
            break;
        }
    }
    assert!(f.finished());
}

#[test]
fn all_models_moves_stages_and_endings() -> Result<()> {
    let Some(path) = std::env::var_os("OK_LASTBRONX_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    sdk::set_handler(move |call| match call {
        Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        Call::Scene(Some(s)) => {
            assert!(s.eye.iter().chain(&s.target).all(|x| x.is_finite()));
            assert!(!s.meshes.is_empty());
            Some(vec![])
        }
        Call::MeshMove { vertices, .. } => {
            assert!(vertices.as_chunks::<4>().0.iter().all(|v| f32::from_le_bytes(*v).is_finite()));
            Some(vec![])
        }
        Call::MusicFile(m) => {
            assert!(pak.size(m.path).is_some());
            Some(vec![])
        }
        Call::Exit(e) | Call::Log(e) => panic!("{e}"),
        _ => Some(vec![]),
    });
    let mut g = Bronx::open()?;
    let size = [960., 640.];
    g.draw(size)?;
    g.tick(&key(Key::Up));
    assert_eq!(MENU[g.cursor], Item::Exit);
    g.tick(&key(Key::Up));
    g.tick(&key(Key::Start));
    g.tick(&key(Key::Start));
    assert_eq!(g.page, Page::Gallery);
    g.tick(&key(Key::Button(0)));
    assert_eq!(g.clip + 1, g.data.model(g.picks[0]).clips.len());
    g.draw(size)?;
    let mut motions = 0;
    for id in 0..COUNT {
        g.arena = id;
        g.picks[1] = Pick { id: (id + 1) % COUNT, costume: 0 };
        for costume in 0..3 {
            g.picks[0] = Pick { id, costume };
            let clips = &g.data.model(g.picks[0]).clips;
            if costume == 0 {
                let count = clips.len();
                g.go(Page::Gallery);
                for i in 0..count {
                    g.clip = i;
                    g.clock = g.data.model(g.picks[0]).clips[i].1 / 2;
                    g.draw(size)?;
                    motions += 1;
                }
            }
            g.start(Mode::Versus);
            g.tick(&Input::default());
            let style = g.data.combat[id].clone();
            let attacks =
                (0..style.moves.len()).filter(|&n| style.moves[n].as_ref().is_some_and(|m| !m.hits.is_empty()));
            let stances = [act::IDLE, act::DASH, act::CROUCH, act::GUARD, act::LOW_GUARD].map(Action::Stance);
            let others =
                [Action::Air(act::JUMP, None), Action::Hit(0x40), Action::Fall(0x2c), Action::Lie, Action::Wake];
            for action in attacks.map(|n| Action::Attack(n as u8)).chain(stances).chain(others) {
                let p = &mut g.game.as_mut().unwrap().players[0];
                p.set(action);
                p.frame = 15;
                g.draw(size)?;
            }
        }
        // Clear each ladder through the same Continue input that advances a real match.
        g.bout = 0;
        g.start(Mode::Arcade);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 1..COUNT {
            assert_ne!(g.picks[1].id, id);
            assert!(seen.insert(g.picks[1].id));
            let f = g.game.as_mut().unwrap();
            f.phase = Phase::Result(90);
            f.wins = vec![2, 0];
            g.tick(&key(Key::Start));
        }
        for page in 1..=if id == 8 { 2 } else { 3 } {
            assert_eq!(g.page, Page::Ending(page));
            g.draw(size)?;
            g.tick(&key(Key::Start));
        }
        assert_eq!(g.page, Page::Title);
    }
    assert_eq!(motions, 1618);
    // Away from a rival, every move must follow the disc's root path.
    for (id, style) in g.data.combat.iter().enumerate() {
        for button in [1, 2, 8, button::DOWN | 1, button::DOWN | 2] {
            let none: Body = std::sync::Arc::new(|_, _, _: &Move, _, _| vec![]);
            let mut f =
                Fight::new(Mode::Versus, [id, 0], [style.clone(), g.data.combat[0].clone()], [none.clone(), none]);
            f.phase = Phase::Play;
            f.players.iter_mut().zip([-2.5, 2.5]).for_each(|(p, x)| p.pos.x = x);
            f.tick(&pads(button, 0));
            f.tick(&pads(button, 0));
            let from = f.players[0].pos;
            f.tick(&pads(button, 0));
            let Action::Attack(n) = f.players[0].action else { panic!("{id} has no attack on {button:#x}") };
            let m = style.get(n);
            while f.players[0].action == Action::Attack(n) {
                f.tick(&Input::default());
            }
            let [a, b] = [m.path[0], m.path[m.path.len() - 1]];
            let end = from + glam::Vec2::new((b[0] - a[0]) as f32, (b[2] - a[2]) as f32) * 0.004 / 65536.;
            assert!(f.players[0].pos.distance(end) < 0.03, "{id} {button:#x} {:?} {end:?}", f.players[0].pos);
        }
    }
    g.go(Page::Title);
    g.tick(&key(Key::Button(3)));
    g.tick(&key(Key::Start));
    g.tick(&key(Key::Down));
    g.tick(&key(Key::Start));
    assert_eq!(g.page, Page::Select(0));
    g.tick(&pads(button::TAG, 0));
    g.tick(&pads(button::TAG, 0));
    assert_eq!(g.picks[0].id, 8);
    g.clock = 959;
    g.tick(&Input::default());
    assert_eq!(g.page, Page::Select(1));
    for id in 0..COUNT {
        for (code, pair) in g.data.combat[id].clone().throws.iter() {
            for attacker in 0..2 {
                let victim = 1 - attacker;
                g.picks[attacker] = Pick { id, costume: 0 };
                g.picks[victim] = Pick { id: (id + 1) % COUNT, costume: 0 };
                g.start(Mode::Versus);
                let f = g.game.as_mut().unwrap();
                f.phase = Phase::Play;
                f.players.iter_mut().zip([-0.6, 0.6]).for_each(|(p, x)| p.pos.x = x);
                assert!(f.grab(attacker, 0x1000 | u16::from(*code)));
                assert_eq!([attacker, victim].map(|i| f.throw_pose(i).unwrap().0), [0, 1].map(|n| &*pair.clips[n]));
                for tick in 0..500 {
                    if tick % 40 == 0 {
                        g.draw(size)?;
                    }
                    let f = g.game.as_mut().unwrap();
                    f.tick(&Input::default());
                    if f.grapples.is_empty() {
                        break;
                    }
                }
                let f = g.game.as_ref().unwrap();
                assert!(f.grapples.is_empty());
                let damage: u16 = pair.hits.iter().map(|h| h[0]).sum();
                assert!(damage > 0 && f.players[attacker].hp == HEALTH);
                assert_eq!(u16::from(f.players[victim].hp), u16::from(HEALTH) - damage, "{id} {code}");
            }
        }
    }
    Ok(())
}

/// Four fighters in a group match, all idle, the first two close to each other.
fn crowd(mode: Mode, gap: f32) -> Fight {
    let mut f = mock_fight(mode, [0; 4]);
    f.phase = Phase::Play;
    f.humans = 4;
    for (p, x) in f.players.iter_mut().zip([0., gap, -3., 3.]) {
        p.pos = glam::Vec2::new(x, 0.);
    }
    f
}

#[test]
fn friends_are_safe_and_a_side_loses_only_when_all_are_down() {
    let punch = Input { pads: [1, 0, 0, 0], ..Default::default() };
    // Everyone against everyone: the punch lands. In a team the same swing passes the friend.
    for (mode, damage) in [(Mode::Free, 10), (Mode::Teams, 0)] {
        let mut f = crowd(mode, 1.32);
        f.players[0].foe = if mode == Mode::Teams { 3 } else { 1 };
        for _ in 0..30 {
            f.tick(&punch);
        }
        assert_eq!(HEALTH - f.players[1].hp, damage, "{mode:?}");
    }
    let mut f = crowd(Mode::Teams, -1.32);
    f.players[2].hp = 0;
    f.tick(&Input::default());
    assert_eq!((f.phase, f.players[0].foe), (Phase::Play, 3));
    f.players[3].hp = 0;
    assert_eq!(f.tick(&Input::default()), Event::Finish(0));
    assert_eq!(f.wins, [1, 0]);
    let mut f = crowd(Mode::Free, 1.32);
    f.players[..2].iter_mut().for_each(|p| p.hp = 0);
    f.tick(&Input::default());
    assert_eq!((f.phase, f.players[2].foe), (Phase::Play, 3));
    f.players[2].hp = 0;
    assert_eq!(f.tick(&Input::default()), Event::Finish(3));
    assert_eq!(f.wins, [0, 0, 0, 1]);
}

#[test]
fn tag_changes_the_target_and_a_guard_covers_only_the_front() {
    let mut f = crowd(Mode::Free, 1.32);
    let tag = Input { pads: [button::TAG, 0, 0, 0], ..Default::default() };
    f.tick(&tag);
    f.tick(&tag);
    assert_eq!(f.players[0].foe, 2);
    // Player two guards, first towards player one's punch and then with its back to it.
    for (foe, damage) in [(0, 0), (3, 10)] {
        let mut f = crowd(Mode::Free, 1.32);
        f.players[1].foe = foe;
        for t in 0..50 {
            f.tick(&Input { pads: [u16::from(t > 20), 4, 0, 0], ..Default::default() });
        }
        assert_eq!(HEALTH - f.players[1].hp, damage);
    }
}

#[test]
fn a_throw_leaves_the_others_free() {
    let mut f = crowd(Mode::Free, 1.);
    f.players[2].pos.x = -1.6;
    f.players[3].pos.x = -2.9;
    f.players[2].foe = 3;
    f.players[3].foe = 2;
    for _ in 0..30 {
        f.tick(&Input { pads: [5, 0, 1, 0], ..Default::default() });
    }
    assert!(f.throw_pose(0).is_some() && f.throw_pose(1).is_some() && f.throw_pose(3).is_none());
    assert_eq!(HEALTH - f.players[3].hp, 10);
}

/// Several computers in one room, played in turn. Pads arrive late, as they do over a network.
#[test]
fn online_players_share_one_match() -> Result<()> {
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};
    #[derive(Default)]
    struct Lobby {
        me: usize,
        setup: String,
        sent: Vec<Vec<(u16, u32)>>,
        read: Vec<usize>,
        left: Vec<bool>,
    }
    let Some(path) = std::env::var_os("OK_LASTBRONX_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let lobby = Rc::new(RefCell::new(Lobby::default()));
    let shared = lobby.clone();
    sdk::set_handler(move |call| {
        let mut l = shared.borrow_mut();
        let me = l.me;
        match call {
            Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
            Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
            Call::Preferences => postcard::to_allocvec(&sdk::Preferences::default()).ok(),
            Call::RoomOpen { host, setup, players, .. } => {
                assert_eq!(usize::from(players), l.sent.len());
                if host {
                    l.setup = setup.into();
                }
                Some(vec![])
            }
            Call::RoomState => {
                postcard::to_allocvec(&sdk::Room::Playing { seat: me as u8, setup: l.setup.clone() }).ok()
            }
            Call::RoomAdvance { pad, hash } => {
                assert_eq!(pad & !0x1ff, 0, "a room drops this button");
                let frame = l.read[me];
                if l.sent[me].len() == frame {
                    l.sent[me].push((pad, hash));
                }
                let all: Option<Vec<_>> = l.sent.iter().map(|s| s.get(frame).copied()).collect();
                let pads = all.map(|all| {
                    assert!(all.iter().all(|a| a.1 == all[0].1), "computers disagree at tick {frame}");
                    let mut pads = [0; 4];
                    pads.iter_mut().zip(&all).for_each(|(p, a)| *p = a.0);
                    pads
                });
                l.read[me] += usize::from(pads.is_some());
                postcard::to_allocvec(&pads).ok()
            }
            Call::RoomLeave => {
                l.left[me] = true;
                Some(vec![])
            }
            Call::Exit(e) | Call::Log(e) => panic!("{e}"),
            _ => Some(vec![]),
        }
    });
    for (mode, players) in [(0, 2), (1, 2), (1, 4), (2, 3)] {
        *lobby.borrow_mut() = Lobby {
            sent: vec![vec![]; players],
            read: vec![0; players],
            left: vec![false; players],
            ..Default::default()
        };
        let mut games = VecDeque::new();
        for i in 0..players {
            lobby.borrow_mut().me = i;
            let mut g = Bronx::open()?;
            g.go(Page::Online);
            // Mode, players, host or join, then the last row.
            let mut keys = vec![Key::Right; mode];
            keys.push(Key::Down);
            keys.extend(vec![Key::Right; (players + 3 - 4) % 3]);
            keys.push(Key::Down);
            keys.extend(vec![Key::Right; usize::from(i > 0)]);
            keys.extend([Key::Down, Key::Down, Key::Down, Key::Start]);
            keys.into_iter().for_each(|k| g.tick(&key(k)));
            assert!(g.online.open);
            games.push_back(g);
        }
        let mut fuzz = Fuzz(77 + players as u32);
        let mut input = vec![Input::default(); players];
        let mut hurt = false;
        for tick in 0..6000 {
            for (i, g) in games.iter_mut().enumerate() {
                // Now and then a computer is slow.
                if fuzz.next().is_multiple_of(7) {
                    continue;
                }
                lobby.borrow_mut().me = i;
                input[i] = fuzz.input(&input[i]);
                input[i].keys.clear();
                // Start would pause or restart, so press it only to get through the menus.
                input[i].pads[0] &= !button::START;
                if g.page != Page::Battle && tick % 40 < 4 {
                    input[i].pads[0] = button::START;
                }
                g.tick(&input[i]);
                hurt |= g.game.as_ref().is_some_and(|f| f.players.iter().any(|p| p.hp < HEALTH));
            }
        }
        assert!(hurt, "nobody fought in mode {mode}");
        let f = games[0].game.as_ref().context("no match")?;
        assert_eq!((f.players.len(), f.humans), (if mode == 0 { 2 } else { 4 }, players));
        // One of them backs out.
        lobby.borrow_mut().me = 1;
        games[1].tick(&key(Key::Back));
        assert!(games[1].page == Page::Online && lobby.borrow().left[1]);
    }
    Ok(())
}

/// Seeded pads and menu keys. The same seed always gives the same inputs, so a failure can be replayed.
struct Fuzz(u32);
impl Fuzz {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    fn input(&mut self, last: &Input) -> Input {
        // Hold most pads for a few ticks so moves come out, and mash keys far less often.
        let mut pads = last.pads;
        for pad in &mut pads {
            if self.next().is_multiple_of(6) {
                *pad = (self.next() & self.next()) as u16;
            }
        }
        let mut keys = vec![];
        if self.next().is_multiple_of(24) {
            let all = [Key::Up, Key::Down, Key::Left, Key::Right, Key::Start, Key::Back];
            let n = self.next() as usize % 11;
            keys.push((0, all.get(n).copied().unwrap_or_else(|| Key::Button(n as u8 - 6))));
        }
        Input { pads, keys, blurred: self.next().is_multiple_of(900), ..Default::default() }
    }
}

fn fuzz_seeds() -> std::ops::Range<u32> {
    // LASTBRONX_FUZZ=5000 runs that many seeds instead of the quick default.
    1..1 + std::env::var("LASTBRONX_FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(60)
}

#[test]
fn fuzzed_fights_keep_their_invariants() {
    for seed in fuzz_seeds() {
        let mut fuzz = Fuzz(seed.wrapping_mul(0x9E37_79B9) | 1);
        let modes =
            [Mode::Arcade, Mode::Solo, Mode::Versus, Mode::Practice, Mode::Demo, Mode::Teams, Mode::Free, Mode::Free];
        let mode = modes[seed as usize % modes.len()];
        let ids: Vec<_> = (0..if mode.group() { 4 } else { 2 }).map(|_| fuzz.next() as usize % COUNT).collect();
        let humans = 1 + fuzz.next() as usize % 4;
        let start = || {
            let mut f = mock_fight(mode, ids.clone());
            if mode.group() {
                f.humans = humans;
            }
            f
        };
        let mut f = start();
        let mut input = Input::default();
        for tick in 0..4000 {
            input = fuzz.input(&input);
            let hp = hps(&f);
            let round = f.round;
            let event = f.tick(&input);
            let at = format!("seed {seed} tick {tick} {mode:?} {ids:?}");
            for p in &f.players {
                assert!(p.pos.is_finite() && p.pos.length() <= crate::fight::RADIUS + 0.001, "{at}: {:?}", p.pos);
            }
            assert!(f.wins.iter().filter(|&&w| w >= 2).count() <= 1, "{at}: {:?}", f.wins);
            assert!(f.time <= 2 * CLOCK, "{at}");
            for (i, p) in f.players.iter().enumerate().filter(|_| mode.group() && f.phase == Phase::Play) {
                assert!(f.side(p.foe) != f.side(i), "{at}: {i} faces a friend");
            }
            if mode != Mode::Practice && f.round == round && f.ticks > 1 && !f.paused {
                assert!(f.players.iter().zip(hp).all(|(p, was)| p.hp <= was), "{at}: health rose");
            }
            if matches!(event, Event::Leave | Event::Continue) {
                f = start();
            }
        }
    }
}

#[test]
fn fuzzed_menus_and_matches_never_exit() -> Result<()> {
    let Some(path) = std::env::var_os("OK_LASTBRONX_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let left = std::rc::Rc::new(std::cell::Cell::new(false));
    let quit = left.clone();
    sdk::set_handler(move |call| match call {
        Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        // Back at the title leaves the game normally, with no message.
        Call::Exit("") => {
            quit.set(true);
            Some(vec![])
        }
        Call::Exit(e) | Call::Log(e) => panic!("{e}"),
        _ => Some(vec![]),
    });
    let mut g = Bronx::open()?;
    for seed in fuzz_seeds().take(400) {
        let mut fuzz = Fuzz(seed.wrapping_mul(0x9E37_79B9) | 1);
        let mut input = Input::default();
        for tick in 0..1500 {
            input = fuzz.input(&input);
            g.tick(&input);
            assert!(
                g.arena < COUNT && g.picks.iter().all(|p| p.id < COUNT && p.costume < 3),
                "seed {seed} tick {tick}"
            );
            assert_eq!(g.page == Page::Battle, g.game.is_some(), "seed {seed} tick {tick}");
            if tick % 25 == 0 {
                let size = [[960., 640.], [704., 480.], [320., 900.], [1920., 1080.]][fuzz.next() as usize % 4];
                g.draw(size).with_context(|| format!("seed {seed} tick {tick} {:?}", g.page))?;
            }
        }
    }
    assert!(left.get(), "the fuzzer never reached the title's exit");
    Ok(())
}
