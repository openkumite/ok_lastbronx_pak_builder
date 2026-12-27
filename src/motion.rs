//! Extract movement for the simulation. Throws pair a BAS attack with the opponent's corresponding motion bank.
//! Both roots are authored in the same coordinate system. Preserve the
//! original fixed-point paths for simulation even on ticks without a draw.
use anyhow::{Context, Result, ensure};
use ok_lastbronx_converter::{
    disc::Files,
    fighter::FIGHTERS,
    motion::{self, Motion},
};
use serde_json::{Value, json};

fn path(m: &Motion) -> Vec<[i32; 2]> {
    (0..m.frames)
        .map(|i| {
            [0, 2].map(|axis| {
                let track = &m.pos[axis];
                track.get(i).copied().unwrap_or(track[0])
            })
        })
        .collect()
}

pub fn read(files: &mut Files) -> Result<(Value, Value)> {
    // First three throws by BAS index. Some banks include extra entry frames
    // before the paired sequence begins (notably NUN).
    let clips = [
        [65, 66, 67],
        [79, 80, 81],
        [1, 2, 3],
        [124, 125, 126],
        [79, 80, 81],
        [81, 82, 83],
        [83, 84, 85],
        [16, 17, 80],
        [27, 28, 29],
    ];
    let mut roster = vec![];
    let mut travel = vec![];
    for ((f, bank), bas) in FIGHTERS.iter().zip(clips).zip(crate::banks::TRAVEL) {
        let code = f.code;
        let attacks = motion::bank(&files.read(&format!("MAIN/{code}_BAS.BIN"))?)?;
        let mut tracks = vec![];
        for index in bas {
            let m = attacks.get(index as usize).context("missing BAS movement")?;
            ensure!((2..=360).contains(&m.frames), "unexpected BAS length");
            tracks.push(path(m));
        }
        travel.push(tracks);
        let partners = motion::bank(&files.read(&format!("MAIN/{code}_{code}.BIN"))?)?;
        let mut moves = vec![];
        for (i, clip) in bank.into_iter().enumerate() {
            let a = attacks.get(clip).context("missing throw")?;
            let b = partners.get(i).context("missing throw reaction")?;
            ensure!((20..=360).contains(&a.frames) && (20..=360).contains(&b.frames), "unexpected throw length");
            let y = &b.pos[1];
            let land = (b.frames / 4..b.frames)
                .find(|&frame| y.get(frame).is_some_and(|&h| h < 90 * 65536))
                .unwrap_or(b.frames - 1);
            moves.push(json!({"clips":[format!("BAS_{clip:03}"),format!("{code}_{i:03}")],"land":land,"paths":[path(a),path(b)]}));
        }
        roster.push(Value::Array(moves));
    }
    Ok((Value::Array(roster), json!(travel)))
}
