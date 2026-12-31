# Icons

`lucide.ttf` holds the icons that `Icon` in `src/icons.rs` names. They are from [Lucide](https://lucide.dev) 1.98.0, under the ISC License and, for some, the MIT License, both in [LICENSE.txt](LICENSE.txt).

To add one, look up its number in `font/codepoints.json` of the npm package [lucide-static](https://www.npmjs.com/package/lucide-static), add it to `Icon` and to `--unicodes`, and make the file again from `font/lucide.ttf` of that package, with fonttools 4.60.1. Version 4.69.1 fails on that file:

    pyftsubset lucide.ttf --output-file=crates/ui_egui/fonts/lucide.ttf \
      --no-hinting --name-IDs=* --notdef-outline --no-glyph-names --drop-tables+=GSUB,GPOS,GDEF \
      --unicodes=U+E061,U+E0B6,U+E0BA,U+E13C,U+E14E,U+E1BB,U+E1C3,U+E29E,U+E2A0,U+E2A1,U+E4FA,U+E4FF,U+E59E,U+E613,U+E67C

The numbers can change with the version, so check all of them after taking another one.
