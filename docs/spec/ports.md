# Port features

Some mods need the port itself (the program that runs the game, such as VODKA) to do
something no framework can, such as drawing an app on the in-game phone. A mod says so
in its `mod.json`:

```json
"port": { "needs": ["phone-media"] }
```

Keystone never changes the installed port, and never downloads or hosts a built port.
When a mod that is on needs a feature:

1. `keystone port` shows what is needed, the patch for it, and what is built.
2. `keystone port build` downloads the port's public source at the tag of the installed
   version (VODKA: `CHANGELOG.md`'s first `## <version>`, tag `v<version>`), applies
   the feature's source patch (`git apply --check` first), and builds it with the
   toolchain the source names. Git and Rust (rustup) must be installed. The build goes
   to `mods\.keystone\ports\<kind>-<version>-<features>\` with a `build.json`
   (version, features, each patch's SHA-256, the program's SHA-256). The log is
   `mods\.keystone\ports\build-<kind>-<version>.log`. Set `KEYSTONE_PORT_TARGET` to
   reuse a cargo target folder.
3. `keystone play` starts the patched build in place of the stock program: it is copied
   beside it as `<program>.keystone.exe` (the port finds its own files, such as the
   D3D12 folder, beside the program). The stock program is never touched. The port gets
   `KEYSTONE_PORT_FEATURES` (comma-separated).

The stock program runs, with a message in Keystone's log, when:

- no build fits the installed version (the port updated: run `keystone port build`
  again);
- a patch changed since the build;
- no patch exists for the feature, or it does not apply to the new source.

A mod whose feature is missing still loads; it decides what to do without it.

A launcher that starts the port itself (`keystone prepare`, then `keystone settle`; see
the README) always starts its own, stock program: `prepare` builds nothing and lists the
mods whose features that port lacks in `needs_port_features`, so the launcher can warn.

## Patches

A patch is a source diff, never a program: `ports\<kind>\<feature>\<version>.patch`
beside `keystone.exe` (or in the repository, or in `KEYSTONE_PORTS`). The newest one
in the folder is tried when no exact version matches. A patch of a GPL-3.0 port is
itself GPL-3.0. A feature that the port's upstream accepts needs no patch for the
versions that have it.

## Features

| Feature | Ports | What it does |
| --- | --- | --- |
| `phone-media` | vodka | The phone app protocol of the DILIH "native-home" renderer (`MM_PHONE_MEDIA`, Palmshift 1.4; Palmshift 0.1.1 and later draw on the phone through VISE and need nothing): the helper's 512 x 1024 picture goes into the phone screen's own render target, and the pad's d-pad, A, B and X go to the app while it is open. The port sets `PHONE_MEDIA_RENDERER=larp` so a bridge that would show the app in a window stays idle. |
