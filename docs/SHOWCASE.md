# Showcase: VI Menu, a GTA VI mod menu running through Keystone

This is what Keystone is for. It shows the whole chain on a real PC, with a real save, on
2026-12-11/12: a port, a mod framework and a mod by three different people, joined by two
`mod.json` files.

| Piece | By | What it is |
|---|---|---|
| [VODKA](https://github.com/skuza-oss/vodka) | skuza-oss | A PC port of the Xbox Series build 1.0.2.1 (larp family). Loads DLLs from a mods folder. |
| [ScriptHook VI](https://github.com/modpapi/scripthook-vi) | modpapi | The mod framework: gives plugins the game's natives, a menu toolkit and an overlay. |
| [VI Menu](https://github.com/dazacode/vi-menu) | dazacode | A mod menu built on ScriptHook VI's trainer engine: 190+ features. |
| Keystone | this repo | The layer between them. |

## 1. The framework becomes a Keystone mod

ScriptHook VI's own *mods-folder* release, unpacked into `mods\modpapi.scripthook-vi\`, plus
this `mod.json`:

```json
{
  "spec": 1,
  "id": "modpapi.scripthook-vi",
  "name": "ScriptHook VI",
  "version": "0.4.0",
  "license": "GPL-3.0-or-later",
  "kind": "framework",
  "framework": { "id": "native" },
  "entry": "ScriptHookVI.dll",
  "provides": { "scripthook-vi": "0.4.0" },
  "builds": ["xbox-1.0.2.1"],
  "source": "https://github.com/modpapi/scripthook-vi",
  "release": {
    "url": "https://github.com/modpapi/scripthook-vi/releases/download/v0.4.0/scripthook-vi-0.4.0-mods-folder.zip",
    "sha256": "b89cc07c5ea00e097b60f5ef088efb2a00055b107ebd4761dc5e30ceb6ed41e1"
  }
}
```

VODKA is not on ScriptHook VI's list of supported hosts. It ran anyway, because Keystone loads
it through VODKA's own mods hook:

```
ScriptHook VI core, ABI 1.12. Loaded from a mods folder by ...\vodka.exe; waiting for the title image
ScriptHook VI core, ABI 1.12. Host game_scarlett_master.exe 0.0.0.0 (mods-folder start)
gta6: native table: 41 bound, 2 denied, 0 id mismatches, 0 outside the image
ready: 6 plugin(s); scripts start after 30 offline ticks
```

## 2. The menu is a separate mod that needs the framework

`mods\dazacode.vi-menu\mod.json`:

```json
{
  "spec": 1,
  "id": "dazacode.vi-menu",
  "name": "VI Menu",
  "version": "0.2.0",
  "license": "GPL-3.0-or-later",
  "kind": "plugin",
  "framework": { "id": "scripthook-vi", "version": ">=0.4" },
  "entry": "vi_menu.asi",
  "builds": ["xbox-1.0.2.1"]
}
```

```
> keystone check
ok         dazacode.vi-menu
ok         modpapi.scripthook-vi
Load order: modpapi.scripthook-vi -> dazacode.vi-menu
```

Keystone sees that the menu needs `scripthook-vi >=0.4`, finds the mod that provides it, puts
the provider first and hands the menu to it: the menu's `.asi` goes into ScriptHook VI's
plugins folder as `dazacode.vi-menu.asi`. Keystone tracks what it placed there and takes it
away again when the mod is turned off. ScriptHook VI's own files are never touched.

```
plugin dazacode.vi-menu.asi: load returned 0
trainer: 194 features, 192 available, 36 of them experimental
```

## 3. Why the menu took one evening

The hard part of a GTA VI mod menu is knowing which of the game's ~6,800 script commands do
what on this exact build, and which ones crash it. ScriptHook VI's author had already done that
and written it down feature by feature. VI Menu is that engine with its own front end; Keystone
made it installable as one folder that works the same way on every port Keystone supports.

That is the point of an open standard: the scene's pieces already exist. They just were not
joined.

## 4. When something goes wrong

The same setup was used to test Keystone's crash guard ([FINDINGS.md](FINDINGS.md)):

| Test mod | What Keystone did |
|---|---|
| Crashes while starting | Skipped (Windows reports error 1114), marked *broken*. The game started. |
| Crashes in its own thread after 20 s | The thread was stopped. The game kept rendering at 60 fps; the mod was set aside. |
| Kills the process (`__fastfail`) | The game closed. Keystone named the mod from `loading.json` and left it out: the next start worked. |

The save was compared with a backup after every run: unchanged.

## Try it

1. [Keystone release](https://github.com/dazacode/keystone/releases/latest)
2. [ScriptHook VI 0.4.0](https://github.com/modpapi/scripthook-vi/releases/tag/v0.4.0), the
   *mods-folder* zip, into `mods\modpapi.scripthook-vi\` with the `mod.json` above. Use its full
   native table (`extras\native_table_full.json` as `shvi\natives\1794606036.json`), and move its
   sample `trainer.asi` and `menu_demo.asi` out of `shvi\plugins\` (they also open on F4).
3. [VI Menu release](https://github.com/dazacode/vi-menu/releases/latest) into `mods\`.
4. `keystone play`, then **F4** in game.
