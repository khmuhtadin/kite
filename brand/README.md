# Kite brand

Kite's mark is the "Grid kite": four squares turned 45 degrees into a kite, one of them lit magenta, with a tail of three small squares. It is drawn in the brand the app uses (ink `#121212`, magenta `#CC0059`, white, squares lit from the top-left corner). The design is on the "Logo" page of `design.figcraft`.

## Files

Everything here is written by `python3 brand/make_assets.py`, then `iconutil -c icns brand/AppIcon.iconset -o brand/Kite.icns`.

| File | Use |
| --- | --- |
| [AppIcon-1024.png](AppIcon-1024.png) | 1024 × 1024 RGBA app icon master: the mark on an ink tile with the light beam, clear outer corners |
| [AppIcon.iconset](AppIcon.iconset/) | 16, 32, 64, 128, 256 and 512 point icons, each at 1× and 2× |
| [Kite.icns](Kite.icns) | macOS bundle icon |
| [kite.svg](kite.svg) | The mark alone, white with the magenta cell, 24-unit viewBox (no tail: for small sizes) |
| [kite-monochrome.svg](kite-monochrome.svg) | The mark in one colour, for tinting |
| [../ui/assets/logos/kite.svg](../ui/assets/logos/kite.svg) | Runtime copy of the one-colour mark, tinted by the UI |

## Rules

- On ink: white cells, the right cell magenta. On white: ink cells, the right cell magenta. On magenta: white cells, the right cell ink.
- Under 64 points the tail goes; the four cells alone are the mark.
- The wordmark is "Kite" in Urbanist Bold, tracked -2%, to the right of the mark.
