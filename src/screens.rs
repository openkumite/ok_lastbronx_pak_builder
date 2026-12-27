//! Convert only the graphics tables. The game receives a PNG atlas and source
//! rectangles, never program code, RAM dumps or captured frames.
use anyhow::{Result, ensure};
use image::{Rgba, RgbaImage};
use ok_lastbronx_converter::{
    bytes::{at, u16, u32, word},
    disc::Files,
    pixels,
};
use std::collections::BTreeMap;

fn color(c: u16) -> Rgba<u8> {
    let [r, g, b] = [0, 5, 10].map(|shift| (((c >> shift) & 31) << 3) as u8);
    Rgba([r, g, b, 255])
}

// TTL_N is an 8-bit indexed 88 by 56 tilemap. Its 32-bit entries address
// cells in 32-byte units. The upper and lower 16 scanlines are blank.
fn title(d: &[u8]) -> Result<RgbaImage> {
    let map = 187_904;
    ensure!(word(d, map)? == 88 && word(d, map + 4)? == 56, "bad title plane");
    let mut image = RgbaImage::new(704, 448);
    let cells = at(d, 512, map - 512)?;
    for i in 0..88 * 56 {
        let entry = u32(d, map + 8 + i * 4)?;
        let tile = at(cells, (entry as usize & 0x7fff) * 32, 64)?;
        for (j, &pixel) in tile.iter().enumerate() {
            let x = (j % 8) ^ if entry & 0x40000000 != 0 { 7 } else { 0 };
            let y = (j / 8) ^ if entry & 0x80000000 != 0 { 7 } else { 0 };
            image.put_pixel((i % 88 * 8 + x) as u32, (i / 88 * 8 + y) as u32, color(u16(d, 2 * pixel as usize)?));
        }
    }
    Ok(image)
}

struct Plane<'a> {
    cells: &'a [u8],
    colors: &'a [u8],
    first_bank: usize,
    wide: bool,
}

impl Plane<'_> {
    fn render(&self, w: usize, h: usize, map: &[u8]) -> Result<RgbaImage> {
        ensure!((1..=88).contains(&w) && (1..=80).contains(&h), "invalid UI map dimensions");
        let mut out = RgbaImage::new((8 * w) as u32, (8 * h) as u32);
        for i in 0..w * h {
            let entry = u16(map, 2 * i)? as usize;
            if entry == 0 {
                continue;
            }
            let index = entry & if self.wide { 0xfff } else { 0x3ff };
            let tile = at(self.cells, index * 32, 32)?;
            let bank =
                (entry >> 12).checked_sub(self.first_bank).ok_or_else(|| anyhow::anyhow!("invalid palette bank"))?;
            let palette = at(self.colors, bank * 32, 32)?;
            let flip_x = if !self.wide && entry & 1024 != 0 { 7 } else { 0 };
            let flip_y = if !self.wide && entry & 2048 != 0 { 7 } else { 0 };
            for j in 0..64 {
                let pixel = (tile[j / 2] >> if j % 2 == 0 { 4 } else { 0 }) & 15;
                if pixel == 0 {
                    continue;
                }
                let x = i % w * 8 + ((j % 8) ^ flip_x);
                let y = i / w * 8 + ((j / 8) ^ flip_y);
                out.put_pixel(x as u32, y as u32, color(u16(palette, 2 * pixel as usize)?));
            }
        }
        Ok(out)
    }

    fn pieces(
        &self,
        mut maps: &[u8],
        sizes: usize,
        name: &str,
        sprites: &mut BTreeMap<String, RgbaImage>,
    ) -> Result<()> {
        for i in 0..sizes {
            let w = u16(maps, 0)? as usize;
            let h = u16(maps, 2)? as usize;
            let image = self.render(w, h, &maps[4..])?;
            sprites.insert(format!("{name}/{i}"), image);
            let size = (4 + 2 * w * h).next_multiple_of(4);
            maps = maps.get(size..).ok_or_else(|| anyhow::anyhow!("short {name} map"))?;
        }
        ensure!(maps.is_empty(), "unexpected {name} layout");
        Ok(())
    }
}

pub fn atlas(disc: &mut Files) -> Result<(Vec<u8>, serde_json::Value)> {
    let mut sprites = BTreeMap::new();
    sprites.insert("title".into(), title(&disc.read("MAIN/TTL_N.BIN")?)?);
    // The 37 x 4 PRESS START BUTTON tilemap and its bank are in LB's data section.
    let program = disc.read("LB.EXE")?;
    // Result and round strips store a color bank, a cell count, cells, then
    // a single map. Round numerals reuse the ROUND strip's color bank.
    for (name, offset) in [
        ("draw", 199172),
        ("fight", 203960),
        ("gameover", 207940),
        ("ko", 217904),
        ("perfect", 221652),
        ("ringout", 226712),
        ("round", 230324),
        ("sudden", 233680),
        ("timeout", 237588),
        ("winner", 243804),
        ("lose", 248364),
        ("logo", 252632),
        ("round1", 257440),
        ("round2", 258016),
        ("round3", 258912),
        ("round4", 259872),
        ("round5", 260608),
        ("round6", 261568),
        ("round7", 262528),
        ("round8", 263360),
        ("round9", 264320),
    ] {
        let count = word(&program, offset)?;
        ensure!((1..=300).contains(&count), "bad {name} strip");
        let cells = at(&program, offset + 4, 32 * count)?;
        let palette = if name.starts_with("round") { 230324 } else { offset };
        let strip = Plane { cells, colors: at(&program, palette - 32, 32)?, first_bank: 15, wide: false };
        let map = offset + 4 + 32 * count;
        let (w, h) = (u16(&program, map)? as usize, u16(&program, map + 2)? as usize);
        sprites.insert(name.into(), strip.render(w, h, &program[map + 4..])?);
    }
    let pause =
        Plane { cells: at(&program, 277708, 63 * 32)?, colors: at(&program, 277672, 32)?, first_bank: 15, wide: false };
    pause.pieces(at(&program, 279724, 628)?, 6, "pause", &mut sprites)?;
    let names = disc.read("MAIN/SCR_SVR.BIN")?;
    let labels =
        Plane { cells: at(&names, 27544, 2034 * 32)?, colors: at(&names, 26004, 512)?, first_bank: 0, wide: true };
    labels.pieces(at(&names, 1864, 596)?, 9, "name", &mut sprites)?;
    let prompt =
        Plane { colors: at(&program, 280352, 32)?, cells: at(&program, 280388, 31 * 32)?, first_bank: 14, wide: false };
    prompt.pieces(at(&program, 281380, 300)?, 1, "start", &mut sprites)?;
    for (file, name, end, count, first_bank) in
        [("MAIN/SCR_MNUE.BIN", "menu", 12216, 14, 0), ("MAIN/SCR_CMN.BIN", "hud", 3184, 47, 2)]
    {
        let d = disc.read(file)?;
        let n = word(&d, end + 512)?;
        ensure!(n <= 1024, "bad {name} cell count");
        let plane = Plane { cells: at(&d, end + 516, n * 32)?, colors: at(&d, end, 512)?, first_bank, wide: false };
        plane.pieces(at(&d, 0, end)?, count, name, &mut sprites)?;
        if name == "hud" {
            // Latin capitals and digits are arranged as pairs of vertical cells.
            for i in 0..36 {
                let mut map = [0; 4];
                map.copy_from_slice(at(&d, 4 + 4 * i, 4)?);
                for bank in [0, 2] {
                    map[bank] = map[bank] & 15 | 0x60;
                }
                sprites.insert(format!("font/{i}"), plane.render(1, 2, &map)?);
            }
        }
    }
    let d = disc.read("MAIN/SEL_NA.BIN")?;
    ensure!(d.len() == 83980, "invalid fighter selection screen");
    let select = Plane { colors: at(&d, 0, 512)?, cells: at(&d, 512, 68928 - 512)?, first_bank: 0, wide: true };
    select.pieces(&d[68928..], 29, "select", &mut sprites)?;
    let (names, tiles): (Vec<_>, Vec<_>) = sprites.into_iter().unzip();
    let (atlas, corners) = pixels::atlas(&tiles);
    let rects: BTreeMap<_, _> = names
        .into_iter()
        .zip(corners.into_iter().zip(&tiles).map(|([x, y], t)| [x, y, t.width(), t.height()]))
        .collect();
    Ok((pixels::png(&atlas)?, serde_json::to_value(rects)?))
}
