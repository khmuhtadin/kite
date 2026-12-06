# Kite brand

Kite's mark is a folded orange sail pointing upward and right, with a curved crease and a short curling tail. The small square fragments at the tail connect it to the app's ordered dither texture.

## Chosen direction

**Concept 6, folded sail.** The two broad panels give the mark a clear silhouette. The curved crease adds the tension of a flying kite, and the tail gives it a light, playful gesture. Its asymmetry also gives it a clear direction. The solid sail stays readable when the texture becomes too small to resolve.

The app icon refines this concept with a shorter, thicker tail, a warm dark squircle, restrained edge lighting, and a small grid of dither fragments. The flat SVG follows the same geometry, with a simpler tail and 3 square fragments. It is hand traced with filled paths and a cutout crease.

## Concepts

Each concept is a separate 1024 × 1024 PNG generated with the built-in image generation tool.

| File | Direction | Assessment |
| --- | --- | --- |
| [01-diamond-dither-tail.png](concepts/01-diamond-dither-tail.png) | Split diamond and dither tail | Bold panels; the straight crosswise split feels stiff. |
| [02-dot-built-kite.png](concepts/02-dot-built-kite.png) | Kite formed from ordered dots | Fits the texture language; its silhouette weakens at small sizes. |
| [03-kite-cursor.png](concepts/03-kite-cursor.png) | Kite and cursor gesture | Clear direction; its narrow shape gives the cursor association more weight. |
| [04-k-lettermark.png](concepts/04-k-lettermark.png) | K formed from kite panels | The initial reads clearly; the full mark takes more space. |
| [05-orb-kite.png](concepts/05-orb-kite.png) | Dither orb with a kite cutout | Connects to the app's orbs; the surrounding dots compete with the kite. |
| [06-folded-sail.png](concepts/06-folded-sail.png) | Folded sail with curved crease | Chosen for its proportions, clear kite shape, and readable solid panels. |

The complete concept and refinement prompts are in [prompts.json](prompts.json). Raster concepts and the app icon were generated with the built-in image generation tool. The SVGs were written by hand.

## Final files

| File | Use |
| --- | --- |
| [AppIcon-1024.png](AppIcon-1024.png) | 1024 × 1024 RGBA app icon master, with clear outer corners |
| [AppIcon.iconset](AppIcon.iconset/) | 16, 32, 64, 128, 256, and 512 point icons, each at 1× and 2×; largest raster is 1024 px |
| [Kite.icns](Kite.icns) | macOS bundle icon |
| [kite.svg](kite.svg) | Flat kite orange `#FC8A39` glyph, clear background, 24-unit viewBox |
| [kite-monochrome.svg](kite-monochrome.svg) | White monochrome glyph for tinting or use on dark surfaces |
| [../ui/assets/logos/kite.svg](../ui/assets/logos/kite.svg) | Runtime copy of the monochrome glyph, tinted by the UI |

Use the flat glyph for small in-app marks. Keep its proportions and clear space. The existing Iowan Old Style display type remains the companion typeface. The icon uses warm charcoal near `#14100E` / `#1C1714` and kite orange near `#FC8A39`; generated lighting varies those colors slightly.

If the glyph changes, keep `kite-monochrome.svg` and `ui/assets/logos/kite.svg` identical, and keep `kite.svg` identical except for its fill color.

## Small-size inspection

The exported 16 px and 32 px icons were inspected at native size, alongside the 128 px export. Both small sizes retain the orange sail, diagonal crease, and curling tail. At 16 px, the dither fragments merge into the trail; recognition depends on the solid kite silhouette.

| 16 px | 32 px | 128 px |
| --- | --- | --- |
| ![16 px icon](AppIcon.iconset/icon_16x16.png) | ![32 px icon](AppIcon.iconset/icon_32x32.png) | ![128 px icon](AppIcon.iconset/icon_128x128.png) |

## Recreate the icon set

Run these commands from the repository. They only regenerate brand assets.

```sh
mkdir -p /Users/khmuhtadin/Projects/kite/brand/AppIcon.iconset
for size in 16 32 64 128 256 512; do
  sips -z "$size" "$size" /Users/khmuhtadin/Projects/kite/brand/AppIcon-1024.png \
    --out "/Users/khmuhtadin/Projects/kite/brand/AppIcon.iconset/icon_${size}x${size}.png"
  double=$((size * 2))
  sips -z "$double" "$double" /Users/khmuhtadin/Projects/kite/brand/AppIcon-1024.png \
    --out "/Users/khmuhtadin/Projects/kite/brand/AppIcon.iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns /Users/khmuhtadin/Projects/kite/brand/AppIcon.iconset \
  -o /Users/khmuhtadin/Projects/kite/brand/Kite.icns
```

## Wiring and verification

- `scripts/bundle-macos.sh` copies `brand/Kite.icns` to the main app's `Contents/Resources/Kite.icns` and writes `CFBundleIconFile = Kite.icns`. Helpers keep their existing plist settings.
- `ui/kit/icons.luau` loads `assets/logos/kite.svg` for the existing `kite` icon name. Settings, onboarding, and other existing callers pick up the new glyph and keep their inherited tint.
- `zgx lint ui`: 0 errors, 34 existing warnings in 82 files, matching the baseline. The linter returns exit status 1 for these warnings.
- `bash -n scripts/bundle-macos.sh` passed.
- The script's plist function was exercised on repository-local temporary files. Both main and helper plists passed `plutil -lint`; only the main app received the icon key.
- All concept dimensions, iconset dimensions, SVG XML, and clear master corners were checked. `iconutil` created the final ICNS.

The app was not rebuilt or launched. No installed bundle or user data was changed.
