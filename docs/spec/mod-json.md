# Keystone mod format, draft 0.1

Status: draft. Everything here may change until 1.0.

## 1. The mods folder

Every game folder has one mods folder. Every port that runs that game uses it, so
switching ports keeps your mods.

```
<game folder>\
  game_scarlett_master.exe        (the game, untouched)
  mods\
    <mod-id>\                     one folder per mod
      mod.json
      ...the mod's files
    .disabled\<mod-id>\           mods turned off (move a folder here by hand, or with the tool)
    .keystone\
      status.json                 ok / broken / set aside, and why (section 4)
      loading.json                which mod the loader is working on right now (section 5)
      logs\<mod-id>.log           one log per mod (section 6)
      logs\keystone.log           the loader's own log
```

Rules:
- The loader never writes outside `mods\`. The game's own files are never changed.
- Removing `mods\` gives the plain game back.
- A folder without `mod.json` is ignored and reported, not loaded.

## 2. `mod.json`

```json
{
  "spec": 1,
  "id": "someone.bouncy-horn",
  "name": "Bouncy Horn",
  "version": "1.0.0",
  "description": "Cars near you bounce when you honk.",
  "authors": ["someone"],
  "license": "MIT",
  "kind": "script",
  "framework": { "id": "vise", "version": ">=1.0" },
  "entry": "main.luau",
  "builds": ["xbox-1.0.2.1"],
  "requires": { "someone.helper-lib": ">=0.2" },
  "conflicts": ["other.horn-mod"],
  "loadAfter": [],
  "loadBefore": [],
  "source": "https://github.com/someone/bouncy-horn",
  "release": {
    "url": "https://github.com/someone/bouncy-horn/releases/download/v1.0.0/bouncy-horn.zip",
    "sha256": "..."
  }
}
```

| Field | Required | Meaning |
|---|---|---|
| `spec` | yes | Format version. `1` for this draft. |
| `id` | yes | `<author>.<name>`, lowercase `a-z 0-9 -`, one dot. Matches the folder name. |
| `name`, `version`, `description`, `authors`, `license` | yes | `version` is semver. `license` is an SPDX id or `LicenseRef-...`. |
| `kind` | yes | `script` (run by a framework's script engine), `plugin` (a native `.asi`/`.dll`), `framework` (a mod framework itself, such as ScriptHook VI: loaded directly, and other mods are handed to it), `data` (files for a framework that serves them, such as a [vicerpf package](#data-mods-for-vicerpf)), `asset` (reserved until asset loading exists). |
| `framework` | yes, except `data` | Which framework runs it, and which versions. Known ids: `scripthook-vi`, `vise`, `vicehook`, `vicerpf`, `native` (talks to the loader directly). |
| `entry` | yes for `script`/`plugin`/`framework`, and `data` for `vicerpf` | The file the framework loads, relative to the mod folder. For `vicerpf`: the package, a folder or a `.zip`. |
| `builds` | yes | Build ids the mod was made for (section 3). `"*"` means "anything the framework supports". |
| `requires`, `conflicts`, `loadAfter`, `loadBefore` | no | Other mods by id. `requires` takes semver ranges. |
| `source` | no | Where the source lives. Strongly recommended: lets people build and check it. |
| `release` | for publishing | Download link and SHA-256 of the packaged mod. Keystone and catalogs never host the file. |
| `provides` | for `framework` | The frameworks this mod is, with their versions: `{ "scripthook-vi": "0.4.0" }`. A mod whose `framework.id` is `scripthook-vi` then needs a mod that provides it, in its version range, and loads after it. |
| `port` | no | What the mod needs the port itself to do: `{ "needs": ["phone-media"] }`. Keystone builds and starts a patched port while the mod is on, or the stock port with a message when it cannot ([ports.md](ports.md)). |
| `platforms` | no | `["xbox-gdk"]` by default. A mod also built for PS5 lists `"ps5"` and its PS5 release separately. |

Publishing a mod = a `mod.json` with `source` and `release` filled in. A catalog is just
a list of those files; anyone can mirror it.

### Handing mods to a framework

A mod with `framework.id` other than `native` is not loaded by the loader. Before each
start the tool places its `entry` file where the providing framework loads plugins from,
named `<mod-id>.<ext>`, and takes out files it placed before that are no longer wanted
(it keeps a list, `.keystone-placed.txt`, in that folder; the framework's own files are
never touched). Known frameworks:

| Framework id | Plugins folder, inside the providing mod's folder |
|---|---|
| `scripthook-vi` | `shvi\plugins\` |
| `vise` | the VISE mod's own folder: the mod's `plugins\`, `scripts\` and `mods\` are copied to the same places, names kept |
| `vicehook` | `plugins\` (VISE's ViceHook bridge, `ViceHook.dll` in the VISE mod's folder, runs them) |

A VISE mod is laid out like VISE's own folder, because VISE mods often come with
files of their own beside the entry (a helper program, pictures, translations):

```
someone.car-shop\
  mod.json                 "framework": { "id": "vise" }, "entry": "plugins/car-shop.asi"
  plugins\car-shop.asi
  plugins\CarShop\...      files the plugin uses
  scripts\car-shop.luau
```

Keystone never replaces a file it did not place: a VISE mod with a file of the same
name as one of VISE's own is refused until the mod renames it.

The VISE mod itself (`kind: "framework"`, `entry: "vise_core.dll"`, `provides: { "vise": ..., "vicehook": ... }`)
is loaded by the loader and started with `vise_core_bootstrap(<its folder>)` from a
thread of the loader's, the way VISE's `xinput1_4.dll` stand-in starts it. Larp-family
ports refuse stand-in system DLLs, so this is the way in on them.

The loader still names the mod behind a fault in such a file: a module loaded from inside
`mods\` belongs to the mod folder it is in, and a handed file to the mod in its name.

### Data mods for vicerpf

[vicerpf](https://github.com/0x000NULL/vicerpf) mods are files for the game's archives. A
Keystone mod names one as its `entry`: a folder or `.zip` with `vicerpf-mod.json`.

```json
{ "kind": "data", "framework": { "id": "vicerpf", "version": ">=0.8" }, "entry": "package" }
```

(and the usual `id`, `name`, `version`, ...). vicerpf itself is a `framework` mod the player
installs like any other. Keystone does not download it. Its folder holds `mod.json`,
`vicerpf.exe` and its mod loader `vicerpf_mods.dll` (`vicerpf mod loader --mods <that folder>`
gets it):

```json
{ "kind": "framework", "framework": { "id": "native" }, "entry": "vicerpf_mods.dll",
  "provides": { "vicerpf": "0.8.5" } }
```

That folder is vicerpf's mods folder. Before each start the tool runs `vicerpf mod install`
there for each package that is new or changed (or when the game build changed), `mod uninstall`
for packages of mods that are off or gone, and `mod order` to follow Keystone's load order; a
package's own order rules win. The rebuilt archives go to `rpf\` in that folder, never into the
game's files. When vicerpf refuses a package, the start stops with its reason and the mod's id.
Packages the player installed there by hand are left alone; what Keystone installed is listed
in `.keystone-vicerpf.json`.

## 3. Build ids

A build id names a game program, by what any player can check without opening it:
`<platform>-<version>`, for example `xbox-1.0.2.1`. The tool identifies the player's
build from the file version and the PE timestamp of `game_scarlett_master.exe`; a short
public list maps those to build ids. That list holds identifiers only, never code or
addresses.

Ports are not part of the build id. Every port runs the same game program; which port
starts it is recorded in logs and status, because a port can still clash with a mod
(for example two things drawing an overlay).

## 4. `status.json`

Written by the loader and the tool, read by anything.

```json
{
  "spec": 1,
  "updated": "2026-12-11T22:14:03Z",
  "build": "xbox-1.0.2.1",
  "port": "vodka",
  "mods": {
    "someone.bouncy-horn": { "state": "ok" },
    "other.broken-thing": {
      "state": "set-aside",
      "stage": "start",
      "reason": "crashed during start (access violation)",
      "since": "2026-12-11T22:14:02Z",
      "log": "logs/other.broken-thing.log"
    }
  }
}
```

States: `ok`, `broken` (failed a check before the game started: missing file, wrong
build, missing framework, conflict), `set-aside` (failed or crashed while loading or
running; skipped on the next start until fixed or turned back on), `disabled` (turned
off by the player).

## 5. `loading.json`

The loader rewrites it each time it hands work to a mod: `{ "mod": "<id>", "stage":
"start", "at": "<time>" }`. If the game dies, the tool reads it to name the mod that was
running. If it can't tell, the tool narrows it down over the next starts by turning
halves of the mods off (and says so).

## 6. Logs

One line per event:

```
2026-12-11T22:14:02.880Z WARN  other.broken-thing  start  crashed during start (access violation at plugin+0x1a2b)
```

`<time> <LEVEL> <mod-id or keystone> <stage> <message>`. Stages: `check`, `load`,
`start`, `run`, `crash`, `fix`. Logs hold no player names or home-folder paths.

## 7. The tool's exit codes

`0` ok, `1` refused, `2` usage error, `3` failure. Every command takes `--json`.
