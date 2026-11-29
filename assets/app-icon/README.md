# The app's icon

Not final (2026-11-29). Drawn by Alexandre in Atelier's Figma file.

| File | What it is |
|---|---|
| `icon-1024.png` | The icon, 1024 × 1024 px, exported from Figma on Apple's icon grid: the rounded square is about 820 px wide, centred, with a transparent margin (and its shadow) around it. Read by the packaging scripts. |
| `atelier.svg` | The drawing itself (square, dots, letter, grain and shadows), exported from Figma in an earlier, tighter frame (276 × 276 units): the source to redraw from, not used by the build. |

How the packaging scripts use `icon-1024.png`:

- `scripts/bundle-macos.sh` turns it into `AppIcon.icns`, every size macOS
  asks for (16 to 1024 px, with the Retina @2x sizes), and names it in the
  app's `Info.plist`;
- `scripts/bundle-linux.sh` puts it in the AppImage as `atelier.png`, the
  icon of the desktop entry.

To change the icon, export a new 1024 × 1024 PNG from Figma over
`icon-1024.png`, keeping Apple's grid (a shape of about 824 px, centred):
macOS doesn't shrink or round an icon itself, so a bigger shape looks
bigger than every other icon in the Dock. The icon only shows in the
packaged app, not with `cargo run`.

Windows is not a target for now, so there is no `.ico`.
