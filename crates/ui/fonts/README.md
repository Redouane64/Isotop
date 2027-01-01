# Fonts

All are [Noto Sans](https://fonts.google.com/noto) by the Noto Project Authors, under the SIL Open Font License in [OFL.txt](OFL.txt). It allows changing them and putting them inside a program, free or paid. Each file also names its authors and license itself.

| File | Letters | Version |
|---|---|---|
| `NotoSans.ttf` | Latin with Vietnamese, Greek, Cyrillic, punctuation, currencies | 2.015 |
| `NotoSansArabic.ttf` | Arabic, Persian, Urdu and other languages with this script | 2.013 |
| `NotoSansBold.ttf`, `NotoSansArabicBold.ttf` | The same letters, but bold | 2.015 and 2.013 |

Letters nobody needs were left out, which makes them 394 KB instead of 1749 KB, half of it for the bold ones. This makes them again, with fonttools 4.69.1 and the files `NotoSans-Regular.ttf` and `NotoSansArabic-Regular.ttf` from `fonts/*/hinted/ttf` in [notofonts.github.io](https://github.com/notofonts/notofonts.github.io):

    options='--no-hinting --name-IDs=* --notdef-outline --no-glyph-names --drop-tables+=gasp'
    pyftsubset NotoSans-Regular.ttf $options --output-file=NotoSans.ttf \
      --layout-features=ccmp,locl,mark,mkmk,kern,liga,calt \
      --unicodes=U+0020-007E,U+00A0-024F,U+0259,U+02BB-02DD,U+0300-0304,U+0306-030C,U+0323,U+0326-0328,U+0331,U+0370-03FF,U+0400-052F,U+1E00-1EFF,U+2010-2027,U+2030-2044,U+2070-209F,U+20A0-20C0,U+2116,U+2122,U+2190-2193,U+2212,U+2215,U+25CC,U+FFFD
    pyftsubset NotoSansArabic-Regular.ttf $options --output-file=NotoSansArabic.ttf \
      --layout-features=ccmp,locl,mark,mkmk,kern,liga,calt,rlig,init,medi,fina,isol,curs \
      --unicodes=U+0020-0021,U+002C-002E,U+0030-003A,U+00A0,U+00AB,U+00BB,U+0600-06FF,U+0750-077F,U+200C-200D,U+2010-2011,U+25CC

The bold ones are made in the same way from `NotoSans-Bold.ttf` and `NotoSansArabic-Bold.ttf`.
