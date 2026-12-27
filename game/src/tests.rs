use super::*;
use crate::fight::{Action, CLOCK, Phase};
use crate::moves::{Attack, STYLES};
use sdk::Call;
use std::{fs::File, io::BufReader};

fn key(k: Key) -> Input {
    Input { keys: vec![(0, k)], ..Default::default() }
}
fn pads(a: u16, b: u16) -> Input {
    Input { pads: [a, b, 0, 0], ..Default::default() }
}
// The unit tests can run without the disc. Use linear steps and stationary
// attack roots to isolate guard, damage, hit stop and round transitions.
fn mock_fight(mode: Mode, ids: [usize; 2]) -> Fight {
    let travel = std::array::from_fn(|_| {
        std::array::from_fn(|i| {
            let step = match i {
                4 => -640000,
                5 => 740000,
                _ => 0,
            };
            (0..42).map(|frame| [frame * step, 0]).collect()
        })
    });
    Fight::new(mode, ids, travel)
}
fn close(mode: Mode) -> Fight {
    let mut game = mock_fight(mode, [0, 0]);
    game.phase = Phase::Play;
    game.players[0].pos.x = -0.6;
    game.players[1].pos.x = 0.6;
    game
}
fn strike(a: u16, b: u16) -> [u8; 2] {
    let mut f = close(Mode::Versus);
    for _ in 0..70 {
        f.tick(&pads(a, b));
    }
    f.players.map(|p| p.hp)
}

#[test]
fn hits_trade_once_and_guard_has_two_heights() {
    assert_eq!(strike(1, 1), [91, 91]);
    assert_eq!(strike(8, 4), [100, 100]);
    assert_eq!(strike(button::DOWN | 2, 4), [100, 84]);
    assert_eq!(strike(button::DOWN | 2, button::DOWN | 4), [100, 100]);
    assert_eq!(strike(2, button::DOWN | 4), [100, 86]);
    assert_eq!(strike(8, button::UP), [100, 100]);
    assert_eq!(strike(0, 8), [76, 100]);
}

#[test]
fn practice_recovers_and_pause_stops_time() {
    let mut f = close(Mode::Practice);
    for _ in 0..32 {
        f.tick(&pads(2, 8));
    }
    assert_eq!(f.players.map(|p| p.hp), [100, 86]);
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
    assert_eq!(f.players[1].hp, 100);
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
    assert_eq!(f.players[1].action, Action::Down);
    for _ in 0..250 {
        f.tick(&Input::default());
    }
    assert_eq!((f.round, f.phase), (2, Phase::Play));
    assert_eq!(f.players[1].hp, 100);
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
    for id in 0..COUNT {
        let mut f = mock_fight(Mode::Demo, [id, (id + 1) % COUNT]);
        for _ in 0..18000 {
            if f.tick(&Input::default()) == Event::Leave {
                break;
            }
            assert!(f.players.iter().all(|p| p.pos.length() <= 4.501));
            assert!(f.players[0].pos.distance(f.players[1].pos) > 0.7);
        }
        assert!(f.finished(), "stuck on {id}");
    }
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
    g.tick(&key(Key::Start));
    g.tick(&key(Key::Start));
    assert_eq!(g.page, Page::Gallery);
    g.tick(&key(Key::Button(0)));
    assert_eq!(g.clip + 1, g.data.model(g.picks[0]).clips.len());
    g.draw(size)?;
    let mut motions = 0;
    for (id, style) in STYLES.iter().enumerate() {
        g.arena = id;
        g.picks[1] = Pick { id: (id + 1) % COUNT, costume: 0 };
        for costume in 0..3 {
            g.picks[0] = Pick { id, costume };
            let clips = &g.data.model(g.picks[0]).clips;
            for a in [Attack::Strike, Attack::Kick, Attack::Power, Attack::Sweep] {
                let m = style.attack(a);
                let (name, length) = &clips[m.clip as usize];
                assert_eq!(name, &format!("BAS_{:03}", m.clip));
                assert!(*length > u32::from(m.startup));
            }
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
            for action in [
                Action::Idle,
                Action::Step(true),
                Action::Step(false),
                Action::Block(false),
                Action::Block(true),
                Action::Hit,
                Action::Down,
                Action::Attack(Attack::Strike),
                Action::Attack(Attack::Kick),
                Action::Attack(Attack::Power),
                Action::Attack(Attack::Sweep),
            ] {
                let p = &mut g.game.as_mut().unwrap().players[0];
                p.action = action;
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
            f.wins = [2, 0];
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
    // Play each attack away from a stationary rival. With no impact or
    // boundary corrections, the simulation must follow the disc at every tick.
    for (id, paths) in g.data.travel.iter().enumerate() {
        for (button, path) in [1, 2, 8, button::DOWN | 2].into_iter().zip(paths) {
            let mut f = Fight::new(Mode::Versus, [id, 0], [paths.clone(), g.data.travel[0].clone()]);
            f.phase = Phase::Play;
            f.players[0].pos.x = -2.5;
            f.players[1].pos.x = 2.5;
            for (n, pt) in path.iter().enumerate() {
                f.tick(&pads(button, 0));
                let p = f.players[0];
                assert_eq!(p.frame as usize, n);
                let x = -2.5 + (pt[0] - path[0][0]) as f32 * 0.004 / 65536.;
                let z = (pt[1] - path[0][1]) as f32 * 0.004 / 65536.;
                assert!((p.pos.x - x).abs() < 0.0001 && (p.pos.y - z).abs() < 0.0001);
            }
            f.tick(&Input::default());
            assert_eq!(f.players[0].action, Action::Idle);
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
        for (variant, direction) in [0, button::RIGHT, button::DOWN].into_iter().enumerate() {
            for attacker in 0..2 {
                let victim = 1 - attacker;
                g.picks[attacker] = Pick { id, costume: variant };
                g.picks[victim] = Pick { id: (id + 1) % COUNT, costume: 0 };
                g.start(Mode::Versus);
                let f = g.game.as_mut().unwrap();
                f.phase = Phase::Play;
                f.players[0].pos.x = -0.6;
                f.players[1].pos.x = 0.6;
                let mut press = Input::default();
                press.pads[attacker] = 5 | direction;
                f.tick(&press);
                assert!(f.grapple.is_some());
                let pair = &g.data.throws[id][variant];
                assert_eq!(f.throw_pose(attacker).unwrap().0, pair.clips[0]);
                assert_eq!(f.throw_pose(victim).unwrap().0, pair.clips[1]);
                g.draw(size)?;
                let mut hits = 0;
                for tick in 0..365 {
                    let f = g.game.as_mut().unwrap();
                    hits += usize::from(f.tick(&Input::default()) == Event::Hit);
                    if f.grapple.is_none() {
                        break;
                    }
                    if tick == 40 {
                        g.draw(size)?;
                    }
                }
                let f = g.game.as_ref().unwrap();
                assert!(f.grapple.is_none());
                assert_eq!(hits, 1);
                assert_eq!(f.players[attacker].hp, 100);
                assert_eq!(f.players[victim].hp, 70);
            }
        }
    }
    Ok(())
}

#[test]
fn a_tap_in_hit_stop_can_chain_into_a_kick() {
    let mut game = close(Mode::Versus);
    for _ in 0..16 {
        game.tick(&pads(1, 0));
    }
    assert_eq!(game.players[1].hp, 91);
    game.tick(&pads(2, 0));
    for _ in 0..30 {
        game.tick(&Input::default());
    }
    assert_eq!(game.players[1].hp, 77);
    assert_eq!(game.players[0].combo, 2);
}
