//! The barriers are the last 32x32 sprites in CMNSPR. The same shape has a
//! different palette depending on the arena, indexed by the stage record.
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use ok_lastbronx_converter::{
    bytes::{at, nibbles, u16, word},
    disc::Files,
    exe::Exe,
    pixels,
};

pub fn read(files: &mut Files) -> Result<Vec<Vec<u8>>> {
    let exe = Exe(files.read("LB.EXE")?);
    let name = files.names().find(|p| p.ends_with("CMNSPR.BIN")).context("missing CMNSPR")?.to_owned();
    let sprites = files.read(&name)?;
    let mut result = vec![];
    for (stage, first) in [43, 43, 43, 45, 47, 45, 49, 50, 43].into_iter().enumerate() {
        let base = Exe::o(exe.word(0x60653c8 + 108 * stage + 22 * 4)?);
        let mut rail = RgbaImage::new(64, 32);
        for side in 0..2 {
            let i = if first == 49 { first } else { first + side };
            let dims = 0xf960 + 8 * i;
            let entry = 0xfb08 + 8 * i;
            ensure!(word(&sprites, dims)? == 0x00200020 && u16(&sprites, entry)? as usize == i, "bad rail {i}");
            let data = nibbles(at(&sprites, word(&sprites, entry + 4)?, 512)?);
            let mut colors = [[0; 3]; 16];
            for (n, color) in colors.iter_mut().enumerate() {
                let c = u16(&exe.0, base + 2 * n)?;
                *color = [0, 5, 10].map(|k| (((c >> k) & 31) << 3) as u8);
            }
            let tile = pixels::indexed(32, 32, &data, &colors, true)?;
            image::imageops::replace(&mut rail, &tile, 32 * side as i64, 0);
        }
        result.push(pixels::png(&rail)?);
    }
    Ok(result)
}
