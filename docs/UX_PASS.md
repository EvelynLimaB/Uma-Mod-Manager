# UX pass: what other mod managers settled on, and what this one is missing

Written after reading how comparable managers solve the same problems, then reading
this UI's own code. Every claim below points at a file or a source; anything that is
an opinion says so.

## Method and sources

| source | what it established |
|---|---|
| ltk-manager `docs/ux/MOD_HEALTH.md` | a mod user needs a verdict and one button, not a rule engine; repair is behind an explicit press |
| FMMLoader docs | toggling marks intent, **Apply writes**; every Apply makes a restore point with a visible Rollback |
| pzmm README | pending changes summarised as `+X enable -Y disable`, with Undo |
| Arsenal docs | deploy state per row (green/orange/red ring), Run Game in every view, conflicts surfaced per row |
| machine-party `ui-design.md` | first run: one copy loads directly, several ask, none offers "Set up later" |
| Vortex issue #24741 | the regressions users actually report: truncated names, no Ctrl+A, one filter at a time, no clear-all, inverted sort arrow |
| bugnet.io (mod manager UI) | separate **loaded** from **pending**; never imply a change is live when it is not |
| DVModManager | file logs plus a status bar for operational feedback |

## What this UI does today

| behaviour | evidence |
|---|---|
| Library table: checkbox, name, version, source, size, state | `ui/index.html` #mod-rows, `ui/app.js` renderMods |
| toggling writes the profile immediately; nothing is written to the game until Apply | `ui_api::set_enabled`, `apply` |
| Apply re-plans, refuses on blockers, reports counts | `ui/app.js` apply handler |
| Conflicts live in a separate tab, filled only when a plan runs | `renderPlan`, `#conflict-rows` |
| errors appear in one line in the footer (`#result`) | `resultText` |
| no pending/dirty indicator, no restore button, no drag & drop, no shortcuts | measured: absent from `app.js` |
| long names: table cells have no truncation rule | `theme.css` `.mods td` |

## Findings, ordered by what makes a user stop

1. **No separation between "enabled" and "applied".** The checkbox changes the
   profile; the game still has the old files. A user who toggles and closes the app
   believes it took effect. Every comparable manager separates these two states, and
   bugnet names this as the top cause of "my mod is enabled but not working".
2. **Conflicts are invisible until Apply.** The plan refuses correctly, but the list
   shows nothing; the user learns at the last step, in another tab.
3. **There is no visible way back.** Baselines and `restore` exist in the engine, and
   `apply` already restores unclaimed targets, but no button says "Restore".
4. **Feedback is one line at the bottom.** Apply progress, import results, errors and
   hints share the same corner; a failure is easy to miss.
5. **Keyboard is not supported.** No Ctrl+A, no Space, no Delete, no Ctrl+F. Vortex's
   most-upvoted regression is exactly this.
6. **Long mod names will overflow.** No `text-overflow` on cells; the Vortex report
   lists truncation with no tooltip as a major regression, so the target is ellipsis
   **plus** `title`.

## Plan

### P0 — the state model must be honest (do first)

| change | acceptance |
|---|---|
| `LibrarySummary.pending` = targets that would change on Apply | changing a checkbox changes the number without running anything |
| Apply button reads `Apply N change(s)` and is disabled at 0 | 0 pending → disabled, with a hint |
| conflict count per mod in `LibrarySummary`, shown as a row badge | two mods claiming one target shows both rows marked, before Apply |
| a visible activity line (last action + counts) that does not share space with errors | error and last-success are distinguishable |

### P1 — recovery and reach

| change | acceptance |
|---|---|
| **Restore vanilla** button, confirm by second click, uses baselines | **done**: `ui_api::restore` runs an empty profile through the same journal, ownership check and baselines; unit test asserts the vanilla bytes return and `active.json` empties; browser check shows the two-click arm and the request |
| keyboard: Ctrl+A, Space, Delete, Ctrl+F | verified in the browser against the mock bridge |
| drag & drop an archive/folder onto the window | drop imports and lands in the list |
| live game-running pill (poll) | becomes "game running" without clicking Apply |

### P2 — browsing at scale

| change | acceptance |
|---|---|
| column sort + filters (enabled / disabled / needs prepare) + "clear" | filter state visible with a count, one click clears |
| truncation with tooltip on names and targets | long name shows ellipsis and full text on hover |
| Discover empty/error states distinct | "nothing found" vs "the provider did not answer" |

## Status after the first slice

| P0 item | status | evidence |
|---|---|---|
| `pending` count in the summary | done | `ui_api::pending_changes`, unit test `pending_counts_what_apply_would_change` |
| Apply reads `Apply N change(s)`, disabled at 0 | done | browser check: label 1 → 2 → 1 with checkbox and Ctrl+A |
| per-mod conflict flag | done | `two_mods_on_one_target_mark_both_rows`; badge visible in the mock |
| keyboard shortcuts | done (Ctrl+A, Ctrl+F, Space, Delete) | browser check |
| truncation with tooltip | done | `theme.css` `.mods td` + `title` on the name cell |
| visible activity line separate from errors | **not done** | still `#result` |

P1 (restore button, drag & drop, live game pill) and P2 (sort, filters) are
unchanged and remain the next slice.

## A neuroscience lens (video: "the neuroscience behind apps that feel 10x better")

Five principles, and where this UI stood against each. The transcript was pulled with
`yt-dlp` (auto-captions, so wording is approximate).

| principle | what it means | state here |
|---|---|---|
| **cross-modal perception** | quality is read from tiny details | buttons had no transition, no pressed state, no visible focus → **fixed** |
| **habituation** | repeated things stop being noticed | update badges exist; still no "what changed since last time" → partial |
| **predictive processing** | familiar patterns feel free; surprises feel broken | two-click confirm is not a familiar pattern → **deliberate divergence**, the label names the state; revisit with native dialogs |
| **occupied vs unoccupied time** | an explained wait feels shorter | install now says `downloading 10.0 MB…`; apply says `Applying N changes…`; still no real progress bar → **partial** |
| **Hick's law** | too many options stall a decision | Settings showed the metadata key to everyone → **moved under "Advanced (normally automatic)"** |

Measured in the browser: `transition` is present on buttons, the advanced block is
closed by default with both fields inside, and the apply label reads
`Apply 1 change`.

## What this plan deliberately does not do

- No drag-to-reorder: this build has no load order, and inventing one before the
  engine understands it would be a lie in the UI (Arsenal and FMMLoader disagree on
  what order means; the engine here has no notion at all).
- No automatic repair of mods: ltk-manager's lesson is that a repair must be an
  explicit press.
- No modal dialogs for confirmation: the native window has no reliable `confirm()`,
  and a second click is testable.
