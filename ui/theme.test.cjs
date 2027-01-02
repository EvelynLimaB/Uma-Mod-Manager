const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { test } = require("node:test");

const css = readFileSync(join(__dirname, "theme.css"), "utf8");
const palette = (selector) => {
  const start = css.indexOf(`${selector} {`);
  assert.ok(start >= 0, `Missing palette: ${selector}`);
  const body = css.slice(start).split("}", 1)[0];
  return Object.fromEntries([...body.matchAll(/--([\w-]+):\s*(#[\da-f]{6});/gi)].map(
    ([, name, color]) => [name, color],
  ));
};

function luminance(hex) {
  const channels = hex.slice(1).match(/../g).map((part) => {
    const value = parseInt(part, 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
}

const dark = palette(":root");
for (const theme of ["dark", "light", "high-contrast"]) {
  const tokens = theme === "dark" ? dark : { ...dark, ...palette(`:root[data-theme="${theme}"]`) };
  test(`${theme} palette: text, controls and pictograms meet contrast targets`, () => {
    const contrast = (ink, surface) => {
      assert.ok(tokens[ink] && tokens[surface], `Missing token: ${ink} or ${surface}`);
      const a = luminance(tokens[ink]);
      const b = luminance(tokens[surface]);
      return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    };
    const check = (ink, surface, minimum) => {
      const ratio = contrast(ink, surface);
      assert.ok(ratio >= minimum, `${ink} on ${surface}: ${ratio.toFixed(2)} < ${minimum}`);
    };

    for (const ink of ["text", "muted"]) check(ink, "bg", 4.5);
    check("focus", "bg", 3);
    if (theme !== "high-contrast") {
      for (const shoe of ["shoe-green", "shoe-blue", "shoe-yellow"]) {
        const ratio = contrast(shoe, "bg");
        assert.ok(ratio >= 1.05 && ratio <= 1.8, `Backdrop ${shoe}/bg contrast ${ratio.toFixed(2)} outside 1.05-1.8`);
      }
    }

    for (const surface of ["panel", "panel-alt", "control", "selected"]) {
      for (const ink of ["text", "muted", "positive", "warn", "danger", "secondary"]) {
        check(ink, surface, 4.5);
      }
      for (const ink of ["line-strong", "focus", "accent-edge"]) check(ink, surface, 3);
    }
    for (const surface of ["accent", "accent-hover"]) check("accent-ink", surface, 4.5);
    for (const surface of ["band", "band-end"]) check("band-ink", surface, 4.5);
    for (const fill of ["icon-rose", "icon-gold", "icon-green"]) {
      check("icon-stroke", fill, 3);
      for (const surface of ["panel", "panel-alt", "control", "accent", "accent-hover"]) {
        // The outside of a shape can be picked out by its outline or its fill.
        const ratio = Math.max(contrast("icon-stroke", surface), contrast(fill, surface));
        assert.ok(ratio >= 3, `${fill} edge on ${surface}: ${ratio.toFixed(2)} < 3`);
      }
    }
  });
}

test("backdrop keeps the loading-style horseshoes, pause and reduced motion", () => {
  const html = readFileSync(join(__dirname, "index.html"), "utf8");
  assert.match(html, /id="backdrop-horseshoe"/);
  assert.ok((html.match(/class="backdrop-shoe"/g) || []).length >= 12);
  assert.match(css, /@keyframes shoe-fall/);
  assert.match(css, /:root\[data-scenery-paused\] \.backdrop-shoe/);
  assert.match(css, /\.backdrop-shoe \{ animation: none; \}/);
});
