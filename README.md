# Last Bronx for OpenKumite (alpha)

Build a standalone [OpenKumite](https://github.com/openkumite/openkumite) game pak from your own **Sega Saturn USA
disc, MK-81078**. The game is a Rust reimplementation compiled to WebAssembly for OpenKumite. It runs without
a BIOS or Saturn emulator. The builder reads graphics and tables from the disc and omits the original
executables from the pak. Keep the resulting pak for your own use.

This version uses pak data version 5. Rebuild earlier paks from the disc to hear the fighters' cries, their swings and
blows, and to include every fighter's full move list, command inputs, collision shapes and throws.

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

The CLI also accepts the directory containing the CUE and BIN files. The full pak is about 416 MB. Work files
are created next to the destination. Failure or cancellation leaves any previous finished pak intact.

- Add `--without lastbronx/music` to omit CD audio and save about 203 MB. This also permits an image containing
  only the two data tracks.
- Add `--without lastbronx/movies` to leave out the 10 original TrueMotion AVI files and save about 48 MB.
  The game keeps these as an archive by default. There is no movie player in this version.

## Controls

Press **Enter** at the title, choose a mode with the arrows and confirm with **Enter**. Choose a portrait with
the arrows. **U / I** change costume. Use the TAG button to switch to Red Eye. The timer confirms the current
selection after 16 seconds. Press **K** at the title for a quick CPU fight, or **J** for a demo. Press **Enter**
during the demo to take over.

| Action | Solo keyboard | Pad |
| --- | --- | --- |
| Approach or retreat | Left / Right | Left / Right |
| Dash | Tap Left or Right twice | Tap Left or Right twice |
| Jump, crouch | Up, Down | Up, Down |
| Punch (weapon) | U | 1 |
| Kick | I | 2 |
| Guard | J | 3 |
| Kick + guard | K | 4 |
| Low guard | Down + J | Down + 3 |
| Throw at close range | U + J | 1 + 3 |
| Pounce on a fighter on the ground | Up + U | Up + 1 |
| Change target (four fighters) | TAG button | TAG |
| Pause or confirm pause menu choice | Enter | Start |
| Restart while paused | J | 3 |
| Return to title during a fight | Esc | Back |

Each fighter has its own strings, directional moves and throws, entered as on the Saturn. Catching an opponent
during an attack does half as much damage again.
The pause menu lets you resume, return to character select, leave for the title or exit the game.
**Exit Game** is also the last entry of the main menu.

**Arcade** takes you through the other eight fighters. Win two rounds per match and press Enter to advance or retry.
Clear the ladder for your fighter's ending illustrations. In **VS CPU** and **VS Player** choose both fighters
and the arena. A knockout or the most health after 30 seconds wins the round. A draw scores no point.

For two players on one keyboard, player one uses WASD and F, G, V, B. Player two uses the arrows and the
semicolon, quote, period and slash keys. Both can use gamepads.

**2 vs 2** and **Free For All** put four fighters in the arena. Choose how many people play, one to four, and the
computer plays the others. Players 1 and 2 are a team against 3 and 4. Teammates cannot hurt each other, and a side
loses the round when all its fighters are down. You face one opponent at a time and turn to the next when that one
falls, or when you press TAG. A guard only stops attacks from the front. Two players can share the keyboard.
Players 3 and 4 need gamepads.

**Free practice** has no timer. The stationary opponent recovers after two seconds without a hit.

**Motion Gallery** lets you inspect each costume and animation. Use Left / Right to orbit, Up / Down to zoom,
U / I to cycle clips, J to pause and K to change arena. Enter returns to fighter selection.

## Online

**Online** plays 1 vs 1, 2 vs 2 or Free For All between two to four computers, one player on each. The players
meet through a [matchbox](https://github.com/johanhelsing/matchbox) server, which one of you runs:

```sh
cargo install matchbox_server
matchbox_server 0.0.0.0:3536
```

Everyone enters the same server address (`ws://HOST:3536`), room code and number of players. One creates the room and
the others join. The game starts when all are there, and the computer plays any fighter left over in a match of four.
Each player then chooses a fighter in turn, and player 1 the stage. All need the same pak and OpenKumite version.
A match waits for the slowest connection, and ends when somebody leaves.

No server is included, and there is no STUN or TURN server, so players must be able to reach each other directly, as on
one local network or a VPN.

## Fidelity and limitations

The [converter](https://github.com/openkumite/ok_lastbronx_converter) supplies nine fighters with three
costumes each, 1,618 motion clips across the roster, nine arenas, textures, artwork, effects and sound.
The builder decodes the title, menus, portraits, HUD, battle messages and railings from the disc.
The renderer composes these graphics from game state. A regression test compares the title with the
start prompt visible at 704 × 480 against the reference RGBA hash.

The game is a native reimplementation, not an emulator. Its 60 Hz simulation uses each fighter's moves, command
inputs, hit timing, damage, collision shapes and throws from the disc, with launches, juggles, counter hits,
guard rules and pounces written in Rust. CPU decisions, the camera and audio cues are our own and differ from the
original, as do some menus. Four-player matches and online play are additions that the original did not have.
Survival, Time Attack, movie playback, the original options and save data are unimplemented.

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
with and without media, verify checksums and paths, load every costume, animation, arena and ending, run every move and throw, and render
the title, fight and pause screens with the engine.

```sh
LASTBRONX_DISC="/path/to/Last Bronx (USA).cue" \
OK_LASTBRONX_PAK="$PWD/out/lastbronx.pak" \
OPENKUMITE="/path/to/openkumite" sh check.sh
```

Two tests feed random input to fights and menus. Set `LASTBRONX_FUZZ=5000` to run that many seeds instead of 60.

[MIT](LICENSE). Unofficial project, unaffiliated with Sega. Last Bronx belongs to its respective owners.
