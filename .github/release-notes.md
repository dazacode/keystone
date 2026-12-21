**Keystone: the open mod loader for GTA VI PC ports.** One `mods` folder for every build. Drop a mod in, press play. If a mod crashes, Keystone names it and leaves it out next time.

### New in 0.3
- **Double-click `keystone.exe` and it asks what it needs**: your game folder and your port folder, pasted or dragged in. Before, it closed at once when it was not set up yet. Errors now stay on screen.
- **larp and larp-more-better load mods.** They ignore the variable VODKA uses, so Keystone 0.2 started them without any mods and did not say so. Keystone now uses the port's own `mods` folder while the game runs.
- It says what is ready after setup, and tells you when a port closed without ever loading Keystone.
- `keystone init` finds the port by itself, refuses a folder without one, and takes `--port-exe` for other program names.
- Data mods: a mod can carry a [vicerpf](https://github.com/0x000NULL/vicerpf) package for the game's archives.
- The zip now includes the port patches (`ports\`) that `keystone port build` needs.

### New in 0.2
- `keystone prepare` and `keystone settle`, for launchers that start the port themselves: `prepare` checks the mods and writes the loader and load list, then prints the environment the port needs (`LARP_MODS_DIR`); `settle`, after the port closes with its exit code, records what the loader saw and sets aside the mod behind a crash. `keystone play` works as before. VILauncher uses them for its Mods tab.

### What's in 0.1
- `keystone.exe`: TUI and CLI (`play`, `list`, `doctor`, `log`, `fix`, `convert`, `validate`, `pack`; `--json` on every command, for scripts and AI agents).
- `keystone-loader.dll`: loads the mods in `<game>\mods\` through the port's own mods hook and guards each one.
- Ports: VODKA (larp family), tested on the Xbox Series build 1.0.2.1.
- Frameworks: ScriptHook VI 0.4+ (mods handed to it as plugins), native DLL/ASI mods.

### Install
1. Download `keystone-win64.zip` below (not "Source code") and unzip all of it into one folder.
2. Double-click `keystone.exe` and give it your game folder and your port folder.
3. Mods go in `<game>\mods\`, one folder each with a `mod.json`.
4. Press **P** in Keystone to play. Start the game from Keystone each time, not from the port's launcher.

**Showcase:** [VI Menu](https://github.com/dazacode/vi-menu), a 190-feature mod menu running on ScriptHook VI through Keystone: [the full story](https://github.com/dazacode/keystone/blob/main/docs/SHOWCASE.md).

Built by CI from this tag's source. No game files. Single player only. Not affiliated with Rockstar Games or Take-Two.
