# Fonts

## Monospaced text

`jetbrains-mono.ttf` is for text in columns, such as scripts. It is [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304) 2.304, under the SIL Open Font License in [JetBrainsMono-OFL.txt](JetBrainsMono-OFL.txt). That license reserves no font name, so a smaller version may keep the name.

"NL" in the name of the original file means that it has no ligatures, so `->` stays two characters. Ours has only Latin, Greek and Cyrillic letters, punctuation, arrows, mathematical signs and box drawing, and no hinting. For anything else, egui takes the fonts of the crate `ui`. To make it again from `fonts/ttf/JetBrainsMonoNL-Regular.ttf` of that release, with fonttools 4.60.1:

    pyftsubset JetBrainsMonoNL-Regular.ttf --output-file=crates/ui_egui/fonts/jetbrains-mono.ttf \
      --no-hinting --name-IDs=* --notdef-outline --no-glyph-names --drop-tables+=GSUB,GPOS,GDEF \
      --unicodes=U+0020-024F,U+0300-052F,U+1E00-1FFF,U+2000-20CF,U+2100-22FF,U+2500-25FF,U+FFFD

## Icons

`lucide.ttf` holds the icons that `Icon` in `src/icons.rs` names. They are from [Lucide](https://lucide.dev) 1.98.0, under the ISC License and, for some, the MIT License, both in [LICENSE.txt](LICENSE.txt).

To add one, look up its number in `font/codepoints.json` of the npm package [lucide-static](https://www.npmjs.com/package/lucide-static), add it to `icons!` and to `--unicodes`, and make the file again from `font/lucide.ttf` of that package, with fonttools 4.60.1. Version 4.69.1 fails on that file:

    pyftsubset lucide.ttf --output-file=crates/ui_egui/fonts/lucide.ttf \
      --no-hinting --name-IDs=* --notdef-outline --no-glyph-names --drop-tables+=GSUB,GPOS,GDEF \
      --unicodes=U+E061,U+E064,U+E06D,U+E06F,U+E088,U+E09E,U+E0AC,U+E0B6,U+E0BA,U+E0C3,U+E0CC,U+E0D1,U+E0D7,U+E0DF,U+E0E1,U+E0EC,U+E0F2,U+E0FD,U+E0FE,U+E106,U+E10B,U+E110,U+E11D,U+E122,U+E129,U+E12C,U+E13C,U+E13D,U+E148,U+E149,U+E14D,U+E14E,U+E151,U+E154,U+E176,U+E178,U+E180,U+E18E,U+E193,U+E19F,U+E1AB,U+E1B2,U+E1B4,U+E1BB,U+E1C2,U+E1C3,U+E1CB,U+E1DD,U+E1F9,U+E221,U+E247,U+E257,U+E283,U+E299,U+E29C,U+E29E,U+E2A0,U+E2A1,U+E2C8,U+E2E5,U+E2EA,U+E2EB,U+E2FF,U+E345,U+E37D,U+E38B,U+E3B9,U+E3D6,U+E408,U+E425,U+E4C2,U+E4ED,U+E4FA,U+E4FF,U+E506,U+E525,U+E59E,U+E613,U+E63B,U+E67C,U+E682

The numbers can change with the version, so check all of them after taking another one.
