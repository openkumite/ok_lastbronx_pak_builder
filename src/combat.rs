//! Read each fighter's commands, moves and throws. Move records and their motion
//! offsets come from CAMF1-9, the command lists from tables in LB.EXE. Only the
//! decoded values reach the pak.
use anyhow::{Context, Result, ensure};
use ok_lastbronx_converter::{
    bytes::{i16, u8, u16, u32},
    disc::Files,
    fighter::FIGHTERS,
    motion::{self, Motion},
};
use serde_json::{Value, json};

const BASE: usize = 0x0600_d300;
/// Per fighter: action to move number, then the command list. RED EYE comes last.
const TABLES: [[usize; 2]; 9] = [
    [0x0606_02eb, 0x0606_09de],
    [0x0606_07d0, 0x0606_1350],
    [0x0606_039e, 0x0606_0aec],
    [0x0606_05b7, 0x0606_0f16],
    [0x0606_0451, 0x0606_0c4e],
    [0x0606_0238, 0x0606_0884],
    [0x0606_0504, 0x0606_0dca],
    [0x0606_066a, 0x0606_1068],
    [0x0606_071d, 0x0606_11d8],
];
const ACTIONS: usize = 0xb3;
/// Per fighter: the file with the cries, and the effect that the poses with a swung weapon have.
const SOUNDS: [(&str, u8); 9] = [
    ("YOKO", 9),
    ("JOE", 9),
    ("NAGI", 9),
    ("KURO", 10),
    ("YUSAKU", 18),
    ("TOMMY", 9),
    ("LISA", 9),
    ("ZAIMOKU", 22),
    ("REDEYE", 9),
];
/// Per fighter: a word, then pointers to the collision spheres and to a byte table.
const BODIES: usize = 0x0606_2d80;
const DESCRIPTORS: usize = 0x0606_95b8;

/// Root path in signed 16.16 stage units.
fn path(m: &Motion) -> Vec<[i32; 3]> {
    let at = |axis: usize, i: usize| {
        let track = &m.pos[axis];
        track.get(i).copied().unwrap_or(track[0])
    };
    (0..m.frames).map(|i| [at(0, i), at(1, i), at(2, i)]).collect()
}

/// Byte offset of each motion. The bank reader does not report them.
fn index(d: &[u8], count: usize, offset: usize) -> Result<usize> {
    let rest = motion::bank(d.get(offset..).context("motion offset past the bank")?)?.len();
    count.checked_sub(rest).context("motion offset outside the bank")
}

/// What a move has to hear, up to `count` words from `at`: a tick, one of the effects, the fighter's cries or victory
/// words, and which.
fn cues(camf: &[u8], at: usize, count: usize, (cries, code): (&str, &str)) -> Result<Vec<(u16, String)>> {
    let mut list = vec![];
    for n in 0..count {
        let word = u32(camf, at + 4 * n)?;
        // (some have the first place empty)
        if word == 0 && n > 0 {
            break;
        }
        let id = word & 0xff;
        let file = match word >> 8 & 0xff {
            0 if word != 0 => format!("sfx/GAME_{id:02}"),
            1 => format!("sfx/{cries}_{id:02}"),
            4 => format!("voices/SR_{code}W{}", id + 1),
            // Two of RED EYE's are in none of the banks.
            _ => continue,
        };
        list.push(((word >> 16) as u16, file));
    }
    Ok(list)
}

/// Collision spheres as [x, y, z, radius, joint] in the joint's own space.
fn spheres(exe: &[u8], fighter: usize) -> Result<Vec<[i32; 5]>> {
    let at = u32(exe, BODIES - BASE + 12 * fighter + 4)? as usize - BASE;
    let mut list = vec![];
    for n in 0..48 {
        let mut s = [0; 5];
        for (k, v) in s.iter_mut().enumerate() {
            *v = u32(exe, at + 20 * n + 4 * k)? as i32;
        }
        // The tables have no count. Joints only go up, until the next fighter's table.
        let last = list.last().map_or(0, |l: &[i32; 5]| l[4]);
        if s[3] <= 0 || !(last..18).contains(&s[4]) {
            break;
        }
        list.push(s);
    }
    ensure!((30..=48).contains(&list.len()), "unexpected collision spheres");
    Ok(list)
}

fn commands(exe: &[u8], mut at: usize) -> Result<Vec<Value>> {
    let mut list = vec![];
    loop {
        let head = u16(exe, at)?;
        if head & 7 == 0 {
            return Ok(list);
        }
        let n = usize::from(head >> 3 & 31);
        ensure!(n >= 3 && list.len() < 64, "unexpected command list");
        let words = (1..=n).map(|i| u16(exe, at + 2 * i)).collect::<Result<Vec<_>>>()?;
        let (steps, moves) = words.split_at(n - 2);
        list.push(json!({"buttons":head & 7,"window":head >> 8,"steps":steps,"moves":moves}));
        at += 2 * n + 2;
    }
}

pub fn read(files: &mut Files) -> Result<Value> {
    let exe = files.read("LB.EXE")?;
    let mut roster = vec![];
    for (i, (f, [actions, list])) in FIGHTERS.iter().zip(TABLES).enumerate() {
        let code = f.code;
        let (cries, swing) = SOUNDS[i];
        let camf = files.read(&format!("MAIN/CAMF{}.BIN", i + 1))?;
        let bas = files.read(&format!("MAIN/{code}_BAS.BIN"))?;
        let pair = files.read(&format!("MAIN/{code}_{code}.BIN"))?;
        let (motions, partners) = (motion::bank(&bas)?, motion::bank(&pair)?);
        let table = |n: usize| u32(&exe, DESCRIPTORS - BASE + i * 32 + 4 * n).map(|v| v as usize);
        let (count, clips, records) = (u32(&camf, table(5)?)? as usize, table(6)?, table(7)?);
        ensure!((150..256).contains(&count), "unexpected move count for {code}");
        let entry = |t: usize, id: usize| u32(&camf, t + 4 * id).map(|v| v as usize);

        // Numbers up to 0x2b are the receiving halves of throws, kept in the pair banks.
        // Some moves share a motion, so find each offset once.
        let mut known = std::collections::BTreeMap::new();
        let mut moves = vec![Value::Null; count];
        let mut throws = vec![];
        for id in 0x2c..count {
            let (offset, r) = (entry(clips, id)?, entry(records, id)?);
            let clip = match known.get(&offset) {
                Some(&n) => n,
                None => {
                    let n = index(&bas, motions.len(), offset)?;
                    known.insert(offset, n);
                    n
                }
            };
            let m = motions.get(clip).with_context(|| format!("{code} move {id:#x} has no motion"))?;
            let (kind, flags, frames) = (u32(&camf, r)?, u32(&camf, r + 4)?, u32(&camf, r + 12)?);
            ensure!(kind < 16 && (1..=2000).contains(&frames), "unexpected record for {code} move {id:#x}");
            let mut v = json!({"clip":clip,"kind":kind,"flags":flags,"frames":frames,"path":path(m)});
            let heard = match kind {
                1..=3 => cues(&camf, r + 16 + 16 * kind as usize, 4, (cries, code))?,
                11 => cues(&camf, r + 20, 8, (cries, code))?,
                12 => cues(&camf, r + 52, 4, (cries, code))?,
                _ => vec![],
            };
            if !heard.is_empty() {
                v["cues"] = json!(heard);
            }
            if matches!(kind, 1..=3) {
                // A second hit repeats the timing block, counted from the end of the first.
                let mut from = 0;
                let hits = (0..kind as usize)
                    .map(|n| {
                        let h = r + 16 + 16 * n;
                        let start = from + u16::from(u8(&camf, h)?);
                        from = start + u16::from(u8(&camf, h + 1)?) + u16::from(u8(&camf, h + 2)?);
                        Ok(json!({"start":start,"active":u8(&camf, h + 1)?,"level":u8(&camf, h + 3)?,
                            "parts":u32(&camf, h + 4)?,"damage":u8(&camf, h + 12)?}))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let tail = r + 0x20 + 16 * (kind as usize);
                let mut next = vec![];
                for n in 0..4 {
                    let word = u32(&camf, tail + 4 + 8 * n)?;
                    if word == 0 {
                        break;
                    }
                    next.push(json!({"directions":word >> 16,"buttons":word >> 14 & 3,"move":word & 0x3fff,
                        "early":i16(&camf, tail + 8 + 8 * n)?,"late":i16(&camf, tail + 10 + 8 * n)?}));
                }
                v["hits"] = hits.into();
                v["open"] = u32(&camf, tail)?.into();
                v["next"] = next.into();
            }
            if kind == 7 {
                // Falls hold this motion frame until the fighter lands.
                v["land"] = u32(&camf, r + 16)?.into();
            }
            if kind == 12 {
                let moves = [u32(&camf, r + 44)?, u32(&camf, r + 48)?];
                v["pounce"] = json!({"takeoff":u8(&camf, r + 16)?,"land":u8(&camf, r + 17)?,
                    "damage":u16(&camf, r + 26)?,"moves":moves});
            }
            if kind == 9 {
                let mut heard = cues(&camf, r + 104, 8, (cries, code))?;
                let mut hits = vec![];
                for n in 0..5 {
                    let h = r + 24 + 16 * n;
                    let (damage, tick, sound) = (u16(&camf, h)?, u16(&camf, h + 2)?, u32(&camf, h + 4)?);
                    hits.push([damage, tick]);
                    // (30 is in none of the banks)
                    if (1..30).contains(&sound) {
                        heard.push((tick, format!("sfx/GAME_{sound:02}")));
                    }
                }
                throws.push((clip, hits, frames, heard));
            }
            moves[id] = v;
        }

        let commands = commands(&exe, list - BASE)?;
        // A throw command holds the receiver's number less one. The attackers' halves
        // follow the pair bank's order.
        let codes: std::collections::BTreeSet<u64> =
            commands.iter().filter_map(|c| c["moves"][0].as_u64()).filter(|&m| m >= 0x1000).map(|m| m & 0xff).collect();
        let first = [65, 79, 1, 124, 79, 81, 83, 0, 27][i];
        // ZAIMOKU's first two throws are stored in reverse, apart from the others.
        let order: Vec<usize> =
            if code == "HAM" { vec![16, 17, 80, 81, 82, 83, 84] } else { (first..first + partners.len()).collect() };
        let mut pairs = serde_json::Map::new();
        for c in codes {
            let n = index(&pair, partners.len(), entry(clips, c as usize + 1)?)?;
            let clip = *order.get(n).context("missing throw")?;
            let (a, b) = (motions.get(clip).context("missing throw")?, partners.get(n).context("missing reaction")?);
            let (_, hits, frames, heard) =
                throws.iter().find(|t| t.0 == clip).with_context(|| format!("{code} throw {c:#x}"))?;
            ensure!((20..=360).contains(&a.frames) && (20..=360).contains(&b.frames), "unexpected throw length");
            // Some throws leave the attacker on the ground too.
            let down = a.pos[1].last().is_some_and(|&y| y < 120 * 65536);
            pairs.insert(
                c.to_string(),
                json!({"clips":[format!("BAS_{clip:03}"),format!("{code}_{n:03}")],"hits":hits,"frames":frames,"down":down,"cues":heard,"paths":[path(a),path(b)]}),
            );
        }
        let actions = exe.get(actions - BASE..actions - BASE + ACTIONS).context("missing action table")?;
        ensure!(actions.iter().all(|&m| usize::from(m) < count), "unexpected action table for {code}");
        roster.push(
            json!({"actions":actions,"commands":commands,"moves":moves,"throws":pairs,"spheres":spheres(&exe, i)?,"swing":format!("sfx/GAME_{swing:02}")}),
        );
    }
    Ok(roster.into())
}
