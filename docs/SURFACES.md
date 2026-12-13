# What each surface can do

Three ways into the same engine: the window (buttons), the CLI (`umml`) and the
MCP server (`umml-mcp`). This table exists because "the CLI can do everything" is
the kind of claim that is true until someone tries.

Legend: **yes** · `write` = the MCP tool is hidden and refused without
`--allow-write` · gap = intentionally absent or not yet built.

| capability | window | CLI | MCP |
|---|---|---|---|
| find the game and record its paths | Find game | `detect` | `detect_game` (write) |
| list mods, state, conflicts, pending | Library | `usage`, `profile list`, `info` | `library` |
| enable / disable a mod | checkbox | `enable`, `disable` | `enable` (write) |
| create a profile | New profile | `profile create` | `create_profile` (write) |
| search the catalogue | Discover | `discover [query]` | `search` |
| see covers and hide NSFW | Discover: cover, NSFW toggle (off by default), category filter, sort | gap: names only | gap: names only |
| page through the catalogue | gap: page 1 only | `--page`, `--limit` | `page`, `perPage` |
| list a submission's files | file picker in the card | `files <id>` | `files` |
| install from the catalogue | Install | `install <id> [file]` | `install` (write) |
| see which mods have a newer file | "update" badge in the list | `updates` | `updates` |
| update a mod | Update mod (list or Discover) | `update <path\|id>` | `update` (write) |
| import folder or archive | Import folder/archive, drag & drop | `import <path>` | `import` (write) |
| decode bundles into targets | automatic | `prepare <id>` | `prepare` (write) |
| plan, with the asset behind each target | Conflicts tab | `plan` | `plan` |
| write the profile to the game | Apply | `apply` | `apply` (write) |
| back to vanilla | Restore vanilla | `restore` | `restore` (write) |
| delete a mod and its files | Remove (two clicks) | `delete <id>` | `delete` (write) |
| adopt folders missing from the registry | automatic on clean | `adopt`, `clean` | `adopt`, `clean` (write) |
| disk used per mod, cache, orphans | Settings | `usage`, `clean` | `usage` |
| one mod's details | details panel (partial) | `info <id>` | `info` |
| read settings | Settings | `settings` | `settings` |
| write settings (paths, key, theme) | Settings | `settings --dat-path …` | `configure` (write) |
| audit the library read-only | gap: no button | `selftest` | `audit` |
| is the game running / what do we own | pill, polled | gap: checked by apply/restore | `status` |
| launch the game | Play | `launch` | `launch` (write) |
| theme | Settings | `settings --theme` | `configure` (write) |
| drag & drop a file | yes | not applicable | not applicable |
| keyboard (Ctrl+A/F, Space, Delete) | yes | not applicable | not applicable |
| activity log of the session | Activity panel | not applicable | not applicable |

## Gaps that remain, and why

| gap | reason |
|---|---|
| Discover pagination in the window | the UI requests page 1 with 24 entries; the CLI and MCP can page |
| `selftest` in the window | `audit` exists in the bridge now; no button calls it yet |
| `status` in the CLI | the check exists in the bridge; the CLI only exercises it inside apply/restore |
| registry-only `remove` | the bridge has it, no surface uses it: "Remove" in the window deletes files, which is what users mean |
| option groups, load order | not modelled by the engine; refusing is deliberate |

## What this means for an agent

With `--allow-write`, an MCP client can drive the whole player workflow:
detect → search → files → install → plan → apply → restore, plus settings,
profiles, adoption and cleanup. Without the flag it can read everything and change
nothing. The window adds drag & drop, keyboard and the activity log, which are
input conveniences rather than capabilities.
