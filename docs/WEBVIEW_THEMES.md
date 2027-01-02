# Rust manager themes

Light and Dark share the same layout and motion. Only the palette changes. System
follows the OS palette without changing the saved System selection. High contrast
omits the decorative backdrop.

The stripe on the section heading and the profile badge use one of four colors.
The active profile name determines that color, so it stays consistent when
switching themes or returning to a profile. Profiles can share a stripe color;
the name still identifies the profile. The stripe does not indicate deployment,
conflicts, or game state.

The backdrop takes inspiration from Uma Musume's loading screens: muted pastel
horseshoes of several sizes fall slowly and turn behind opaque panels, over a
subtle tinted polygonal ground that is never pure white. The shapes are original
inline SVG, with no game assets. Light and Dark use the same geometry, positions
and fall/turn cycle (54-96 s, with gentle side sway); only the palette changes.
**Settings → Pause background animation** freezes the pattern in place. The
WebView saves the choice locally, separate from library and profile data. If
browser storage is disabled, the choice lasts for the open window. The OS
reduced-motion setting stops the fall and turn regardless of the checkbox.

## Preview without the game or a manager library

From the repository root:

```powershell
python -m http.server 8765 --bind 127.0.0.1 --directory ui
```

Open `http://127.0.0.1:8765/?mock=1`. The mock bridge uses sample data and does
not launch the game, install mods, or read your library. Use the same browser
profile and URL to check that the pause checkbox survives reloading.

- In Settings, switch between Light, Dark, System and High contrast. Light and
  Dark should keep the same layout; High contrast should hide only the backdrop.
- In Library, create a mock profile, switch back to Default, then return to the
  new profile. The stripe should follow the profile without changing status colors.
- Pause and resume the backdrop. With system reduced motion enabled, it should
  stay still even when the checkbox is off.
- Tab through controls in each palette. The focus ring should stay visible on
  tabs, buttons, checkboxes and fields.

For custom themes, edit the palette variables in `ui/theme.css`. Run the palette
checks with `node --test ui/theme.test.cjs`. Check text
against both ends of the section band and against hover and selected surfaces;
`--accent`, `--positive` and the profile stripe colors serve different roles.
