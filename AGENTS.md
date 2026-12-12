# Notes for AI agents and contributors

- Read [docs/PLAN.md](docs/PLAN.md) and [docs/spec/mod-json.md](docs/spec/mod-json.md) first.
- Never add game files, or game addresses, byte signatures or native tables, to this
  repository. Frameworks own those; Keystone reads them on the player's PC.
- Never commit player data: saves, names, home-folder paths, logs from a real PC.
- Never host mods. A mod is referenced by `source` and `release` (link + SHA-256).
- Keep the loader barebones: find, hand over, guard. Checking, fixing and UI belong in
  the `keystone` tool.
- Every tool command takes `--json`. Exit codes: 0 ok, 1 refused, 2 usage error,
  3 failure. Errors go to stderr.
- When you change the format, update `docs/spec/` in the same change.
