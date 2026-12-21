# Step 1 findings: how mods load today

Checked 2026-12-11 by reading port sources, port binaries' strings and logs on a test
PC with the Xbox Series build (1.0.2.1). No game was started for this step; the runtime
checks are part of step 3, with a test mod.

## The ports already have a mods folder (larp family)

Upstream larp (https://github.com/larpcity/larp, GPL-3.0, `apps/larp/src/mods.rs`) loads
every `.dll` and `.asi` before the game starts, from:

- `<larp root>\mods`, `<exe folder>\mods`, `%LOCALAPPDATA%\larp\mods` (same file name
  loaded once), plus `LARP_MODS_DIR` (VODKA).
- `.asi` files beside `ViceHook.dll` are left to ViceHook, unless it fails to load.
- `LARP_NO_MODS=1` turns it off. `LARP_HOST_NAME` makes the game's main module go by
  another name, for mods that only start in a host they know.

VODKA (https://github.com/skuza-oss/vodka, GPL-3.0) ported a smaller version
(`apps/larp/src/mods.rs`): `mods\` beside `vodka.exe` and `LARP_MODS_DIR`, since 0.4.12.

What it does not do:
- One flat folder: no folder per mod, no metadata, no versions or dependencies.
- Plain `LoadLibraryW`. A failed load is logged with the Windows error and skipped, which
  is good, but a mod that crashes in its start-up or later takes the game down, and
  nothing records which mod it was.
- Each port family keeps its own folders, so mods don't follow you between ports.

Ports checked without such a loader: CNF-Larp (a larp fork, snapshot of 2026-12-05) and
the larp 1.2.3 release on the test PC have no `mods.rs`; the VIctory source on the test
PC has none either (ViceHook's README says VIctory loads `%LOCALAPPDATA%\victory\mods`;
not confirmed in the source checked).

## Ports replace system DLLs

larp-family ports run the Xbox program inside a host and serve its system DLLs
themselves (`larp-hle`: a host policy allow-list, and modules such as `gameinput`).
VODKA refuses DLLs outside that policy ("host DLL: outside the host policy, refused").
So a stand-in system DLL (for example VISE's `xinput1_4.dll`) is not guaranteed to load;
the ports' own mods folder is the reliable way in.

## Frameworks

| Framework | License | On the Xbox build |
|---|---|---|
| ScriptHook VI (https://github.com/modpapi/scripthook-vi) | GPL-3.0 | Runs: its log shows `ABI 1.7`, `hosted start`, `5 engine functions bound`, and `no native table for build 1794606036`. |
| VISE (https://github.com/letilav0/VISE) | MIT | Ships a 1.0.2.1 profile and native table; loads through an `xinput1_4.dll` stand-in (see above). |
| ViceHook (https://github.com/0x000NULL/vicehook) | not stated by GitHub (NOASSERTION): read its license file before reuse | larp and VODKA leave `.asi` files beside it to it. |

## What this changes in the plan

The loader does not need to be injected into larp-family ports. `keystone play` starts
the port with its existing mods loading pointed at Keystone (`LARP_MODS_DIR`, or a single
`keystone-loader.dll` in the port's `mods\`). That one DLL then:

1. reads `<game>\mods\<id>\mod.json` for every mod,
2. loads each mod or hands it to its framework, in order, with a guard around its start,
3. writes `loading.json`, `status.json` and the logs.

Injection stays as the fallback for ports without a mods folder. The tool's `check` also
reports DLLs left in the ports' own flat folders (they load unguarded) and offers to move
them into `mods\<id>\`.

Still to check at runtime (step 3): which port the ScriptHook VI run above used; whether
VISE starts under VODKA and larp; whether a crash in a mod's start can be caught in
process (structured exception handling around `LoadLibrary` and the mod's entry) on each
port.

## Test 1: the loader under VODKA (2026-12-12)

Setup: VODKA (the port's usual command and settings) with `LARP_MODS_DIR` pointed at
`<game>\mods\.keystone\boot\`, which holds only `keystone-loader.dll` and `boot.txt`.
Three test mods (`tests/mods/test_mods.c`): one that works, one that crashes in its
start-up, one whose own thread crashes 20 s later.

| What | Result |
|---|---|
| VODKA loads the loader through its mods folder | yes: `Mod keystone-loader loaded` in VODKA's log; no injection needed |
| Working mod | `ok`, its heartbeat kept ticking for the whole run |
| Crash in start-up | Windows' own loader caught it (error 1114, "DLL initialization failed"); logged as `broken`, skipped, the game started |
| Crash in the mod's own thread, mid-game | caught by the loader's fault watch; only that thread was stopped; logged as `set-aside` with the offset (`+0x1081`); the game kept rendering at 60 fps for more than a minute after, then was closed normally |
| Saves | unchanged (compared byte for byte with a backup taken before the run) |

Not covered yet: a crash in mod code that runs on a game thread (a hook). The loader
records it in `faults.txt` with the mod's name, but cannot stop it without risking the
game; the tool uses that record to name and set aside the mod before the next start.

## Test 2: the keystone tool under VODKA (2026-12-12)

Everything through `keystone`: `init` (VODKA, the player's usual arguments), `convert`
(three test DLLs into mod folders), a hand-made `mod.json` with seven mistakes, then two
`keystone play` runs in a row, nothing changed in between.

| What | Result |
|---|---|
| `check` | all seven mistakes in the bad `mod.json` reported, that mod skipped; the loose `viper_trainer.dll` in `mods\` noted as not in a mod folder |
| Run 1: a mod that ends the game while it loads (`__fastfail`, nothing can catch it) | the game closed with 0xC0000409; the tool read `loading.json`, blamed that mod ("the game closed while this mod was loading") and set it aside |
| Run 2, no changes | the set-aside mod was left out, the game started; the mod whose thread crashes at 20 s was stopped and set aside; the game kept running until closed |
| `list`, `doctor`, `log`, `fix` | report the states and reasons; `fix` refuses without `--yes` (exit 1) |
| Saves | unchanged (byte for byte against the backup) |

## Test 3: ScriptHook VI 0.4.0 as a Keystone mod, under VODKA (2026-12-12)

ScriptHook VI's own mods-folder release (v0.4.0, checksum checked against its
`SHA256SUMS.txt`) unpacked into `mods\modpapi.scripthook-vi\` with a `mod.json` of kind
`framework` that provides `scripthook-vi` 0.4.0. Its `hello_engine.asi` sample moved out
into a separate mod, `test.hello-shvi`, whose `framework` is `scripthook-vi`.

| What | Result |
|---|---|
| VODKA is not on ScriptHook VI's list of supported hosts | It started anyway through Keystone: `Loaded from a mods folder by ...vodka.exe`, then `(mods-folder start)` once the game was mapped |
| Native table | `native table: 41 bound, 2 denied, 0 id mismatches` (ScriptHook VI 0.4.0 ships its checked table; the older run on the same PC said `no native table for build 1794606036`) |
| Hand-off | the tool placed `test.hello-shvi.asi` in ScriptHook VI's plugins folder; ScriptHook VI loaded it with its own five plugins: `ready: 6 plugin(s)` |
| Loader fault watch | no faults recorded: ScriptHook VI's start-up and memory scans did not trip it |
| Saves | unchanged |

Not checked: the plugins' scripts running in story mode (they start once the story is
loaded; the run was closed before that).

## Test 2: VISE and ViceHook under VODKA (2026-12-13)

Setup: VISE 0.5.0's Windows runner bundle as the mod `letilav0.vise` (its core, profiles,
`vise-luau.asi`, `scripts\lib\`, `ViceHook.dll`; its trainer, M&K and file-override
plugins in `plugins\.disabled`), ScriptHook VI 0.4.0 and two ScriptHook VI mods beside
it, Palmshift 1.4.0-rc.1 (a VISE plugin + Luau script, built from source) and a ViceHook
test mod (`tests/mods/vicehook_test.c`, imports `ViceHook.dll` by its import table).

| What | Result |
|---|---|
| The loader starts VISE without its `xinput1_4.dll` stand-in | yes: VISE matched the game image, verified its natives and game UI hooks, loaded its plugins |
| ScriptHook VI and VISE in the same game | both ran for the whole session |
| VISE mod handed over (Palmshift: plugin, helper program, translations, script, icon) | loaded; its Luau script ran and put its tile on the in-game phone |
| ViceHook mod handed over | VISE attached its ViceHook bridge, the mod's script started and logged a heartbeat every minute |

Palmshift's own phone screen is drawn by a patched renderer that only its author's port
build has; on VODKA the tile opens nothing. That is the mod's documented requirement,
not the hand-off.

## Test 5: port features, Palmshift on the phone under VODKA (2026-12-13)

Palmshift 1.4 (piixell/palmshift) draws a car marketplace app on the in-game phone,
but only with a patched renderer. Keystone's `phone-media` port feature does that
for VODKA 0.7.0 (patch: `ports/vodka/phone-media/0.7.0.patch`, GPL-3.0 like VODKA).

- `keystone port build`: cloned VODKA v0.7.0, `git apply --check` and apply, cargo
  build in 4m55s (shared target folder). `keystone play` copied it beside the stock
  program as `vodka.keystone.exe` and started it; `vodka.exe` was not touched.
- VODKA's log: two phone-sized targets (R8G8B8A8_UNORM_SRGB, 512 x 1024), helper
  started, "the app was opened", "the app is on the phone". The app showed on the
  phone screen with the bank balance; d-pad, A and B worked.
- Found in play: while the app was open the left stick was held still, and the app
  reopened once by itself, so the player was stuck with the phone out. Fixed: the
  sticks stay the game's, and the app closes when the phone screen stops being drawn
  for 0.75 s. Why it reopened is not known yet.
- After the patch changed, `keystone play` rebuilt the port by itself (~4 min) before
  starting the game.
- The Phone Media Bridge (a window over the phone, for ports without the feature)
  stays idle when `KEYSTONE_PORT_FEATURES` names `phone-media`. Without that it had
  started its own copy of the app too.


Screenshots (VODKA 0.7.0, 2026-12-13): [the Palmshift tile from VISE](images/palmshift/1-tile-on-vodka.jpg),
[the bridge's window over the phone](images/palmshift/2-bridge-window.jpg),
[drawn on the phone with the phone-media port feature](images/palmshift/3-on-the-phone.jpg).

## Test 6: Palmshift 0.1.1 as a plain VISE script, stock VODKA 0.7.1 (2026-12-13)

Palmshift 0.1.1 dropped the helper program, the ASI plugin and the patched renderer:
it is one Luau script (`palmshift_rt.luau`, an icon and seven photo sheets) that makes
its own render target and puts it on the phone model through VISE 0.5.0. Installed as
a `kind: "script"` mod (`entry: "scripts/palmshift_rt.luau"`), no `port.needs`.

- `keystone check` passed; `keystone port` reports that no mod needs a port feature,
  so `keystone play` started the stock `vodka.exe`. The old plugin, helper and bridge
  files left VISE's folder by themselves (the placed-files list).
- VISE's log: `[PalmshiftRT] 0.1.1 icon registered`. In game the catalog, photos, bank
  balance and pad controls showed on the phone screen.
- Two crashes before that were the port's, not a mod's (Keystone's crash check agreed):
  `0xC0000409` while building pipelines with ~6 GB of Windows commit free (VODKA #699),
  and `0xCFFFFFFF` seconds after DLSS frame generation was re-enabled on focus regain
  (VODKA #1070), with the third-party RTXMFG unlocker loaded through the port's env.
  VODKA 0.7.1 plus dropping `LARP_MFG_UNLOCKER` from the port's env: no crash since.
  0.7.1 throttles pipeline workers on low commit ("Low Windows commit - up to 2 workers")
  instead of failing.

  ![VODKA 0.7.1 compiling pipelines with the low-commit warning, up to 2 workers](images/vodka-0.7.1-low-commit-workers.png)

The `phone-media` port feature stays for apps made for the DILIH native-home renderer;
its patch is for VODKA 0.7.0 only, so on 0.7.1 a mod that needs it falls back to stock.

Screenshot (VODKA 0.7.1, 2026-12-13): [Palmshift 0.1.1 on the phone, stock port](images/palmshift/4-0.1.1-on-stock-vodka.png).

Found in play: a car bought and delivered through Palmshift spawns, but the game does not
treat it as the player's car (no blue car icon with the J): [screenshot](images/palmshift/5-delivered-car-not-owned.png).
Reported to Palmshift.

## Test 7: ports without `LARP_MODS_DIR`, and vicerpf packages (2026-12-20)

No game was started for this test.

- `LARP_MODS_DIR` is VODKA's own. larp-more-better 0.8.0 (its `apps/larp/src/mods.rs` and its
  program's strings) and the larp 1.2.3 and CNF-Larp release programs on the test PC do not
  know it, but do know `LARP_NO_MODS`: larp-more-better loads from `mods\` beside the program, `mods\` in the
  port's folder and `%LOCALAPPDATA%\larp\mods`. So Keystone 0.2 started these ports with no
  mods and no message (issue #3). This corrects "larp 1.2.3 has no `mods.rs`" above.
- Fix, checked with a stand-in port that loads `mods\*.dll` beside itself: the loader is put
  there for the run, finds `boot\` through `KEYSTONE_BOOT`, loaded the test mod (`ok` in
  `status.json`) and was taken out after. Started without Keystone, the same DLL did nothing.
  Not yet run in game under larp or larp-more-better.
- vicerpf 0.8.5 as a framework mod, on a copy of `common.rpf`: two packages changing one entry
  were installed, left alone on the next `prepare`, reordered after a `loadAfter`, and
  uninstalled when turned off (`rpf\` gone). The copy of the archive was unchanged. Not yet
  checked: the game reading the rebuilt archive through Keystone's loader.
