# Keystone

One mods folder for every GTA VI build.

The community PC builds (ports) all run the same game, but every port and every mod
framework loads mods from its own place, in its own way. A mod made for one setup
rarely works on another, and when a mod breaks, the game crashes and nobody knows which
mod did it.

Keystone is a small, open standard and toolset that fixes that, in the spirit of
Ultimate ASI Loader and *modloader* for the older GTA games:

| Piece | What it does |
|---|---|
| **`mod.json`** | One file that describes a mod: what it is, which framework and build it needs, and where its source and releases live. The same file is what you publish. |
| **`keystone-loader.dll`** | Barebones. Finds the mods in `<game>\mods\`, hands each one to the framework it was made for (ScriptHook VI, VISE, ViceHook, ...), and guards each mod's start. A mod that fails is set aside; the game keeps running. |
| **`keystone`** | One program, two faces. Run it alone for a **TUI** (mod list, status, live log, turn mods on/off, find the bad mod, play). Run it with commands and `--json` for **scripts and AI agents**. It also starts the game with the loader in place, because the ports don't load mods by themselves. |

Keystone is not another mod framework and not a mod host. The frameworks keep doing
what they do; Keystone is the layer between them and the ports. Launchers (VILauncher
first) can use it, but nothing needs a launcher.

## Status

Planning. See [docs/PLAN.md](docs/PLAN.md) for the plan and the evidence behind it, and
[docs/spec/mod-json.md](docs/spec/mod-json.md) for the draft format.

## Ground rules

- **No game files** in this repository, ever: no executables, archives, assets, or
  pieces of them.
- **No game addresses, signatures or native tables** in this repository. Those belong
  to the mod frameworks. Keystone only defines where such files go and reads them on the
  player's PC.
- **No mod hosting.** Mods are published by their creators (for example as GitHub
  releases); Keystone points at them by link and checksum.
- Single-player modding only.

## License

Code: MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE)). The specification text in `docs/spec/` is also
available under CC BY 4.0.

Not affiliated with or endorsed by Rockstar Games or Take-Two Interactive.
