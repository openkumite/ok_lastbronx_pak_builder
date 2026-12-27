# Last Bronx for OpenKumite (alpha)

Build a standalone [OpenKumite](https://github.com/openkumite/openkumite) game pak from your own **Sega Saturn USA
disc, MK-81078**. The source and installable builder contain no game data. Keep the resulting pak for your own use.

## Build and play

In OpenKumite, open **Game data → Pak builders**, add `lastbronx.builder` from a file and choose your disc.
Use the CUE with all its BIN files beside it, a CHD, or a ZIP or 7z archive containing the image. The Saturn
disc has two data tracks and 22 CD audio tracks. Selecting an individual BIN loses essential data.

To build directly from source, use stable Rust and a shell with `sh`. Cargo builds the game logic automatically.

```sh
rustup target add wasm32-wasip1
mkdir -p out
cargo run --locked --release -- lastbronx out/lastbronx.pak --lastbronx "/path/to/Last Bronx (USA).cue"
openkumite out/lastbronx.pak
```

The CLI also accepts the directory containing the CUE and BIN files. The full pak is about 415 MB. Work files
are created next to the destination. Failure or cancellation leaves any previous finished pak intact.

- Add `--without lastbronx/music` to omit CD audio and save about 203 MB. This also permits an image containing
  only the two data tracks.
- Add `--without lastbronx/movies` to leave out the 10 original TrueMotion AVI files and save about 48 MB.
  The game keeps these as an archive by default. There is no movie player in this version.

## Controls

Press **K** on the title screen for a quick CPU match. Press **J** to watch a demo and **Enter** to take over.
Use the arrow keys and **Enter** to select a mode, fighters and arena. **U / I** change costume.
The numbers on screen are OpenKumite face buttons in the order U, I, J, K on the default solo keyboard.

| Action | Solo keyboard | Pad |
| --- | --- | --- |
| Approach or retreat | Left / Right | Left / Right |
| Circle the opponent | Up / Down | Up / Down |
| Fast weapon strike | U | 1 |
| Kick | I | 2 |
| Guard | J | 3 |
| Power strike | K | 4 |
| Sweep | Down + I | Down + 2 |
| Low guard | Down + J | Down + 3 |
| Pause or resume | Enter | Start |
| Restart while paused | J | 3 |
| Return to title | Esc | Back |

**Arcade** takes you through the other eight fighters. Win two rounds per match and press Enter to advance or retry.
Clear the ladder for your fighter's ending illustrations. In **VS CPU** and **VS Player** choose both fighters
and the arena. A knockout or the most health after 60 seconds wins the round. A draw scores no point.

For two players on one keyboard, player one uses WASD and F, G, V, B. Player two uses the arrows and the
semicolon, quote, period and slash keys. Both can use gamepads.

**Practice** has no timer. The stationary opponent recovers after two seconds without a hit.
Try a quick strike followed by a kick during contact. Circle to evade a power strike, or sweep under a standing guard.

**Motion Gallery** lets you inspect each costume and its animation banks. Use Left / Right to orbit, Up / Down to
zoom, U / I to cycle clips, J to pause and K to change arena. Enter returns to fighter selection.

## What the alpha uses

The [converter](https://github.com/openkumite/ok_lastbronx_converter) supplies nine fighters in three costumes,
1,618 motion clips, nine arenas, textures, artwork, effects and sound from the disc. The game loads the skinned
models and stage layers in OpenKumite. Its new local rules match contact to selected frames of the disc animations.
Move selection, timing, reach, hit detection, damage, CPU behaviour, stage boundaries, camera and audio assignments
are estimates. Only a subset of the attacks and sounds are used in combat. Throws, the original sequences and
menus, online play and save data are outside this build.

## Development

- `src/` implements the shared `PakBuilder`, CLI and installable module. The converter writes through a work
  folder, then the writer takes the files in deterministic order. The engine reads `manifest.json` and
  `logic.wasm` at the root. The disc index lives at `assets/manifest.json`. Raw game files are excluded.
- `game/` contains the WebAssembly game, simulation, animation assignments, UI and rendering. Use
  `sh build_logic.sh` to rebuild just the embedded logic.
- With a sibling checkout of [ok_pak_common](https://github.com/openkumite/ok_pak_common), run
  `CARGO_ARGS=--locked sh ../ok_pak_common/build_module.sh . out` to make `out/lastbronx.builder`.
- On macOS, place the OpenKumite executable at `out/openkumite` beside the finished pak and run
  `sh macos/bundle.sh` with a sibling OpenKumite checkout. The resulting local app contains your game data.

Run `sh check.sh` for formatting, Clippy and tests. The following optional inputs exercise the disc conversion
with and without media, verify checksums and paths, load every costume, animation, arena and ending, and render
the title, fight and pause screens with the engine.

```sh
LASTBRONX_DISC="/path/to/Last Bronx (USA).cue" \
OK_LASTBRONX_PAK="$PWD/out/lastbronx.pak" \
OPENKUMITE="/path/to/openkumite" sh check.sh
```

[MIT](LICENSE). Unofficial project, unaffiliated with Sega. Last Bronx belongs to its respective owners.
