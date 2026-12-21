# Keystone: the open mod loader for GTA VI

**One `mods` folder for every GTA VI PC build.** Drop a mod in, press play. If a mod crashes,
Keystone tells you which one and leaves it out next time, so the game still starts.

[Website](https://dazacode.github.io/keystone/) ·
[Download](https://github.com/dazacode/keystone/releases/latest) ·
[Showcase: VI Menu](docs/SHOWCASE.md) ·
[mod.json format](docs/spec/mod-json.md)

---

Every community PC build of GTA VI (the ports: VODKA, larp, CNF-Larp, VIctory...) runs the
**same game program**. What differs is where each port and each mod framework looks for mods
and how it loads them. So a mod made for one setup rarely works on another, and when one
breaks, the game crashes and nobody knows which mod did it.

GTA V, IV and San Andreas solved this years ago with **Ultimate ASI Loader** and
**modloader**: one folder, one convention, every mod. Keystone is that for GTA VI, and it is
open, so ports, launchers and mod authors can all use it.

| Piece | What it does |
|---|---|
| **`mod.json`** | One small file that describes a mod: its id, version, which framework and game build it needs, and where its source and releases live. The same file is what a creator publishes. [Format](docs/spec/mod-json.md) |
| **`keystone-loader.dll`** | Barebones. Loads the mods in `<game>\mods\` through the port's own mods hook, and guards each one: a mod that crashes in its own thread is stopped while the game keeps running. |
| **`keystone`** | One program, two faces. Run it alone for a **TUI** (mod list, state, live log, on/off, fix, play). Run it with commands and `--json` for **scripts and AI agents**. |

Keystone is **not** another mod framework and **not** a mod host. ScriptHook VI, VISE and the
others keep doing what they do; Keystone is the layer between them and the ports.

## Proof: VI Menu

[**VI Menu**](https://github.com/dazacode/vi-menu) is a GTA VI mod menu with 190+ features
(god mode, no-clip, vehicle and ped spawning, weapons, time, weather, world). It went from
idea to running in a live game in one evening, because every piece was already there and
Keystone connected them:

1. **ScriptHook VI** 0.4.0 installed as a Keystone mod (`mods\modpapi.scripthook-vi\`) with a
   `mod.json` saying it *provides* the `scripthook-vi` framework.
2. **VI Menu** is a separate mod whose `mod.json` says it *needs* `scripthook-vi >=0.4`.
   Keystone checks that, orders the two, and hands the menu to ScriptHook VI.
3. ScriptHook VI ran under **VODKA**, a port it does not list as supported, because Keystone
   loads it through VODKA's own mods folder.

The whole story, with the logs: [docs/SHOWCASE.md](docs/SHOWCASE.md).

## Quick start (players)

1. Download `keystone-win64.zip` from [Releases](https://github.com/dazacode/keystone/releases/latest)
   (under Assets, not "Source code") and unzip all of it into one folder. `keystone-loader.dll`
   is in there too: leave it beside `keystone.exe`, Keystone gives it to the port by itself.
2. Double-click `keystone.exe`. The first time it asks for two folders, your game's and your
   port's (paste them or drag them into the window), then says what is ready and what is not.
   `keystone setup` asks again.
3. Put mods in `<game>\mods\`, one folder per mod (each with its `mod.json`). Have an old loose
   `.asi`/`.dll`? `keystone convert old-mod.asi --id someone.old-mod` makes it a mod folder.
4. Open Keystone and press **p** to play. Always start the game this way: started from the
   port's own launcher, it runs without the mods in this folder.

**A mod does nothing in game?** Press **d** in Keystone (or run `keystone doctor`): it lists what
is wrong and what to do. After the game closes, Keystone also says if the port never loaded it.

```
keystone setup      # choose the game and port folders
keystone init --game "D:\Games\GTA6" --port-dir "D:\Games\vodka"   # the same, without questions
keystone            # the TUI: mods, state, log; p play, space on/off, f fix, d doctor
keystone play       # check, start the game with the mods that pass, record what happened
keystone list       # every mod: ok / broken / set-aside / disabled
keystone doctor     # what is wrong and what to do
keystone log <id>   # a mod's log
keystone fix <id> --yes
keystone prepare    # for launchers: write the loader and load list, start nothing
keystone settle --exit-code <code>   # for launchers: after the port they started closed
```

Every command takes `--json`. Exit codes: 0 ok, 1 refused, 2 usage error, 3 failure. An AI
agent can run the whole loop: `doctor`, `log`, change the mod, `validate`, `play`.

### For launchers

A launcher that starts the port itself (VILauncher, for one) splits `play` in two, so
Keystone still checks, loads and guards the mods:

1. `keystone prepare [--port-dir <port folder>] --json` checks the mods like `play`,
   writes `mods\.keystone\boot\` (the loader and the load list) and hands files to
   frameworks. It builds no patched port and starts nothing. It prints
   `{"env": {"LARP_MODS_DIR": "<boot folder>"}, "planned": [...], "skipped": [...],
   "needs_port_features": [...], "loader": "<boot folder>\\keystone-loader.dll"}`.
   Start the port with all of `env` added to its environment. Give `--port-dir` for larp and
   larp-more-better: they do not read `LARP_MODS_DIR`, so Keystone puts its loader in the
   port's `mods` folder and adds `KEYSTONE_BOOT` to `env`; `settle` takes the loader out again.
   `warnings`, when there, is for the player (a port that cannot load mods). `needs_port_features` lists the mods
   whose `port.needs` a stock port cannot meet: warn the player (`keystone play` would
   start a patched port instead). With `--port-dir`, the port's newest crash report is
   noted in `mods\.keystone\launch.json`, so `settle` can tell a new one (`settle` uses that
   folder when it gets no `--port-dir`, else the one from `keystone init`). Exit 1 when the game build is unknown or
   `keystone-loader.dll` is missing.
2. `keystone settle --exit-code <code> [--port-dir <port folder>] [--port-log <file>] --json`
   after the port closed: records what the loader saw in `status.json` and sets aside the
   mod behind a crash, as `play` does. `<code>` is decimal or hex (`0xC0000005`). It prints
   the same outcome as `keystone play --json` and exits 0 even when a mod was set aside.
   `loader_ran: false` in it means the port never loaded Keystone, so no mods ran.

Neither needs a port set with `keystone init`: `--game` (or the saved game folder) is enough.

## For mod creators

Add a `mod.json` next to your mod:

```json
{
  "spec": 1,
  "id": "yourname.cool-mod",
  "name": "Cool Mod",
  "version": "1.0.0",
  "authors": ["yourname"],
  "license": "MIT",
  "kind": "plugin",
  "framework": { "id": "scripthook-vi", "version": ">=0.4" },
  "entry": "cool_mod.asi",
  "builds": ["xbox-1.0.2.1"]
}
```

`keystone validate <folder>` checks it; `keystone pack <folder>` makes the zip and its SHA-256
for your release. Your mod now installs the same way on every port Keystone supports.

## What works today (0.3)

| | |
|---|---|
| Ports | larp-family. **VODKA**: tested in game on the Xbox Series build 1.0.2.1. **larp** and **larp-more-better**: loaded through their own `mods` folder since 0.3, tested with a stand-in port, not in game yet. |
| Frameworks | **ScriptHook VI** 0.4+ (mods handed to it as plugins), **VISE** 0.5+ (C/C++ plugins and Luau scripts; Keystone starts VISE itself, no `xinput1_4.dll` stand-in), **ViceHook** mods (run by VISE's MIT ViceHook bridge, ViceHook 0.6.0's API), native DLL/ASI mods. All of them at once, tested under VODKA. |
| Data mods | Packages for the game's archives, installed by [vicerpf](https://github.com/0x000NULL/vicerpf) 0.8+. [How](docs/spec/mod-json.md#data-mods-for-vicerpf). Tested up to the rebuilt archive, not in game yet. |
| Crash guard | A mod crashing at start is skipped; one crashing in its own thread is stopped while the game runs on; one taking the game down is named and set aside. [Test results](docs/FINDINGS.md) |
| Port features | A mod can say it needs the port itself to do something (`"port": {"needs": ["phone-media"]}`). Keystone builds the port from its public source with a source patch on the player's PC, starts it in place of the stock program, rebuilds after a port update, and falls back to the stock port with a message when it can't. Tested: Palmshift 1.4 drawn on the in-game phone under a patched VODKA 0.7.0 (Palmshift 0.1.1 no longer needs it). [Spec](docs/spec/ports.md) |
| Planned | Other ports, a catalog of links (no hosting), VILauncher integration. [Plan](docs/PLAN.md) |

Build from source: `cargo build --release` (tool), `loader\build.cmd` (loader, MSVC).

## FAQ

**Is this legal? Does it contain the game?**
No game files, game code, addresses, signatures or native tables are in this repository, and
Keystone hosts no mods. It is a folder convention, a small loader and a tool. You need your own
copy of the game and a port. Single-player modding only.

**Do I need VILauncher?**
No. Keystone works on its own. Launchers can use it; VILauncher will.

**Which mods work?**
Any mod with a `mod.json` for a framework Keystone supports. Loose `.asi`/`.dll` files can be
converted with `keystone convert`.

**A mod crashed my game. Now what?**
Start again: Keystone already named the mod and set it aside. `keystone log <id>` shows why;
`keystone fix <id> --yes` puts it back once it is fixed.

## Ground rules

- **No game files**, ever: no executables, archives, assets, or pieces of them.
- **No game addresses, signatures or native tables.** Those belong to the mod frameworks.
- **No mod hosting.** Creators publish their mods; Keystone points at them by link and checksum.
- Single-player only.

## License

Code: MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE)). The specification in `docs/spec/` is also available under
CC BY 4.0.

Keystone is a community project. Not affiliated with or endorsed by Rockstar Games or Take-Two
Interactive. "Grand Theft Auto" and "GTA" are trademarks of their owners and are used here only
to say which game this works with.
