**Keystone: the open mod loader for GTA VI PC ports.** One `mods` folder for every build. Drop a mod in, press play. If a mod crashes, Keystone names it and leaves it out next time.

### New in 0.2
- `keystone prepare` and `keystone settle`, for launchers that start the port themselves: `prepare` checks the mods and writes the loader and load list, then prints the environment the port needs (`LARP_MODS_DIR`); `settle`, after the port closes with its exit code, records what the loader saw and sets aside the mod behind a crash. `keystone play` works as before. VILauncher uses them for its Mods tab.

### What's in 0.1
- `keystone.exe`: TUI and CLI (`play`, `list`, `doctor`, `log`, `fix`, `convert`, `validate`, `pack`; `--json` on every command, for scripts and AI agents).
- `keystone-loader.dll`: loads the mods in `<game>\mods\` through the port's own mods hook and guards each one.
- Ports: VODKA and larp (larp family), tested on the Xbox Series build 1.0.2.1.
- Frameworks: ScriptHook VI 0.4+ (mods handed to it as plugins), native DLL/ASI mods.

### Install
1. Unzip anywhere. Keep `keystone.exe` and `keystone-loader.dll` together.
2. `keystone init --game "<game folder>" --port vodka --port-dir "<vodka folder>"`
3. Mods go in `<game>\mods\`, one folder each with a `mod.json`.
4. `keystone`, then **P** to play.

**Showcase:** [VI Menu](https://github.com/dazacode/vi-menu), a 190-feature mod menu running on ScriptHook VI through Keystone: [the full story](https://github.com/dazacode/keystone/blob/main/docs/SHOWCASE.md).

Built by CI from this tag's source. No game files. Single player only. Not affiliated with Rockstar Games or Take-Two.
