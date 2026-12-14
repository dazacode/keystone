# Plan

## The problem

The GTA VI PC ports run the same game program and differ only in how they start it.
Mods are scattered anyway, because each port and each mod framework has its own mods
folder and its own loading:

| Framework / port | Where it loads mods from |
|---|---|
| ScriptHook VI | `<game>\shvi\plugins\*.asi` |
| VISE | `mods\<mount>\...`, through an `xinput1_4.dll` stand-in |
| ViceHook (VIctory) | `%LOCALAPPDATA%\victory\mods` |
| VODKA's trainer | `<game>\mods\*.dll` |

Mods hosted on one central site vanished when that site shut down (Vice Mods VI,
December 2026). Nothing names the mod that crashed the game.

This is the same problem older GTA games had, and it was solved the same way each time:
a small neutral loader everyone shares (Ultimate ASI Loader) plus one folder per mod
(*modloader*), with the frameworks (ScriptHook, CLEO) loading through them.

## What we build

1. **`mod.json` + the mods-folder rule**: [spec/mod-json.md](spec/mod-json.md).
2. **`keystone-loader.dll`**: find mods, hand each to its framework, guard each start,
   record which mod is running. Nothing else.
3. **`keystone`** (Rust, one exe): a TUI for people, a CLI with `--json` for scripts and
   AI agents. Starts the game with the loader, checks mods, shows logs, finds the bad
   mod, fixes what it can, packs and validates mods for publishing.

## Evidence

| Claim | Evidence |
|---|---|
| Every port runs the same game | On a test PC, `game_scarlett_master.exe` (the Xbox Series build) is byte-for-byte the same size in every game folder; the port folders (larp, CNF-Larp, VODKA, VIctory) contain only a host program and settings, no game. |
| Ports share more than the game | larp, CNF-Larp and VODKA all keep settings under `data\7952987A\`, the game's id. |
| The frameworks already work on the Xbox build | ScriptHook VI's own log on that PC: `ScriptHook VI core, ABI 1.7 ... (hosted start)`, `resolved, 5 engine functions bound`. |
| A first gap | The same log: `no native table for build 1794606036 (cannot open)`. VISE ships a checked native table for 1.0.2.1 (MIT, https://github.com/letilav0/VISE). |
| Ports start the game themselves | "hosted start" in the log above. A stand-in DLL alone may not be enough on every port, so the tool starts the port and loads the loader itself (standard DLL injection), and ports can later add one line to load it natively. |
| ViceHook's folder and binding | https://github.com/0x000NULL/vicehook (README) |
| ScriptHook VI's per-build tables and plugin manifest | https://github.com/modpapi/scripthook-vi |
| The same mod source builds for PS5 | https://github.com/modpapi/scripthook-vi-ps5 : game commands keep their ids across platforms. |
| PS5 byte patches don't carry over | They are PS Patch System XML for the PS5 program only (https://github.com/ZiZc3/VI-Patch, https://github.com/Eizovoid/gta-vi-ps5-patches); no converter exists. |
| Asset mods aren't ready | Rebuilt archives load only with the check switched off (https://github.com/0x000NULL/vicerpf); loose-file loading has no models or textures yet (https://github.com/ragetools/openrage). |
| Keep reverse-engineered data out of this repo | Takedowns in Nov/Dec 2026 cited the ban on reverse engineering and hit repos with no game files: https://tweaktown.com/news/114877/gta-6-pc-port-takedown-confirmed-take-two-cites-rockstars-ban-on-reverse-engineering , https://twistedvoxel.com/gta-vi-pc-port-github-dmca-takedown/ |

## Steps

Each step ends with a check that shows it is done.

1. **What works today.** On a real build: which port loads ScriptHook VI plugins, does
   VISE start under VODKA and larp, licenses of ScriptHook VI and ViceHook.
   *Done when:* a table of port x framework: works / doesn't / why.
2. **First win: ScriptHook VI's missing native table.** The tool converts VISE's table
   into ScriptHook VI's per-build file **on the player's PC** (nothing committed here).
   *Done when:* ScriptHook VI's log no longer says "no native table".
   *Result:* [FINDINGS.md](FINDINGS.md). larp-family ports already load `.dll`/`.asi`
   from a mods folder, so the loader goes in through that, not by injection.
3. **The loader.** Started through the port's own mods folder (`LARP_MODS_DIR`) or, for
   ports without one, injected by the tool; reads `mods\`; guards each mod's start;
   writes `loading.json`, `status.json` and logs.
   *Done when:* a mod that crashes on purpose is set aside and the game keeps running,
   under VODKA and larp.
4. **The tool.** `play` (and `prepare` / `settle`, its two halves, for launchers that
   start the port themselves), `list`, `log`, `check`, `doctor` (names the bad mod), `fix`,
   `enable`/`disable`, `convert` (`.asi` and other formats into `mods\<id>\`),
   `validate`, `pack`; TUI over the same functions.
   *Done when:* existing mods convert and pass `validate`; the TUI shows a set-aside mod
   and its log.
5. **Templates + a first mod.** A VISE Luau template and a C++ plugin template; an AI
   agent writes, loads, reads the log and fixes a small mod.
   *Done when:* the mod works in game.
6. **Later.** A catalog of links (a git repo of `mod.json` files, like winget-pkgs);
   PS5 mods released as source; asset mods when the tools for them are ready; an
   open proposal to the VISE, ScriptHook VI and ViceHook authors.
