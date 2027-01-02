# Assets

An asset is anything a game loads: a texture, a material, a [model](models.md), a [sound](#sounds) or a [font](interface.md#fonts) now, and later scripts. The crate `assets` finds them by name, converts them and keeps them up to date. The game and the Isotope Editor use it for the maps, materials and textures of a project, and the game also for its sounds.

    let wall = assets.load::<Texture>("textures/wall.png");
    let texture = wall.get();

## Names

A name is the path from the project folder, written with `/` on every system: `textures/wall.png`. It stays the same in an exported game, where there is no such folder.

- A name can't lead outside the project, neither with `..` nor through a link, however deep the link is.
- A name that some system can't have, such as `textures/aux.png` on Windows, is refused on all of them.
- Upper and lower case matter on every system. Windows would find `Wall.png` by the name `wall.png`, but Linux would not. To know how a file is really spelled, `Folder` lists its folder once and again after something in it changed.

## Where assets come from

A program gives `Assets` a list of sources, and the first one that has a name wins, even if the file is broken there. [A project](projects.md#for-programs) reads its settings, maps and scripts from sources in the same way.

| Source | Holds |
|---|---|
| `Folder` | Loose files, such as a project |
| `Embedded` | Files built into the program |
| `Package` | The files of a [package](packages.md) |
| `Sources` | Several of them as one. Folders with the same name become one. |

## Missing and broken assets

The game keeps running. A missing or broken texture shows magenta and black squares, and so does a broken material. A missing model is a cube with these squares, and a broken sound is two beeps. The log says once which one it is and why. `Handle::problem` tells a program the same.

## Live reload

The game does this while it plays a project. After `Assets::watch`, a thread checks the date and size of every loaded file 5 times a second. That works the same on every system and on network folders. A file counts as changed when two checks in a row agree, so that it is not read half written. It is then loaded beside the game, and `Handle::changed` tells the game to use the new one.

- A file that is broken now shows the placeholder, as it would after a restart. Keeping the old picture would hide the mistake. The next good version replaces the placeholder.
- A file that appears also replaces one with the same name in a source further down the list, or the engine's own texture. When it is deleted, the other one is back.
- A file that another program has locked is tried again until it can be read.
- `Assets::follow` does the same for what a program makes of several files, such as [a model with the text files beside it](models.md#changes-while-you-play). The thread makes it again when one of the files it asked for has changed, appeared or disappeared. What is made is swapped at once, so nothing mixes an old file with a new one.

`isotope-server` follows only the files of the players, and only those of a project.

An exported game has no reason to call `watch`.

## Engine files and the cache

An importer turns a source file into an engine file, which is quick to read. A `Cache` folder keeps the engine files. Each is named after a SHA-256 of the source file, the importer and its version, so an old one is never used by mistake.

- Several programs and projects can use the same folder at once.
- A damaged file in it is noticed and made again. The whole folder can be deleted at any time.
- It stays below about 1 GiB. The files that were not used for the longest time are deleted, when a program starts and again after every 64 MiB that it writes. The date of a file says when it was last used, to about 10 minutes.
- The programs keep it in `%LOCALAPPDATA%\Isotope\cache` on Windows, `~/Library/Caches/Isotope` on macOS, and `isotope` in `$XDG_CACHE_HOME` or `~/.cache` on Linux.
- The folder must belong to the user and lie outside any project, because a project can come from a stranger.

A source can also hold engine files, under the names of their source files. `Assets::engine_file` returns the one to put in an exported game, which then needs no importer.

## The light of maps

Calculating the light of a map can take many seconds, so the cache keeps that too, with the triangles. `map_build::light` returns it from there or calculates it, for the game and for `compile-map` alike. It is kept by what it depends on: the shapes, the lights, how textures lie on the shapes, their materials with the average colors of their pictures, the [models](maps.md#models) that cast shadows, and the quality. Moving a spawn or an entity calculates nothing again, unless players then start in a part of the map that they could not get to before. The same file says [what can be seen from where](architecture.md#drawing-only-what-can-be-seen).

Calculating takes less than a second for a few rooms and about 6 seconds for 50 rooms, on 4 cores from 2020. Players of an [exported game](export.md) don't wait for it: `assets::derived_file` names a file in the folder `derived` by the same rules as the cache, and `Assets::derive` looks for it in the sources before the cache. So the export only adds such files.

The game reads textures and calculates light in the background, on all processor cores but one, and shows a bar and a percentage. Frames and packets go on meanwhile. `Assets::derive` keeps anything else that a program makes from data and not from a file. `Assets::derive_from` does so for something small that is made from an asset, such as the shape of a [model that a map places](maps.md#models). So whoever only needs that waits for no pictures.

## Textures

`texture_png` reads every kind of PNG up to 32 MiB. Colors are used as they are: color profiles in the file are ignored. The files in `textures` have to be PNG. `texture_jpeg` reads the JPEG pictures that [models](models.md#what-is-refused) from other programs often contain, with the same limits. A progressive one of 4096 x 4096 pixels needs up to 260 MiB for a moment.

| Width or height | What happens |
|---|---|
| Up to the project's [`texture_size`](projects.md#project-settings) | Used as it is |
| Up to 4096 pixels | Halved until it fits, with a warning in the log and in `compile-map`. The file is not changed. |
| More than 4096 pixels | Refused with a fix, before it takes any memory |

`texture_size` is 2048 unless the project lowers it. That is also the engine's [hard limit](architecture.md#keeping-models-light), which no setting raises, and nothing larger ever reaches a renderer. Pictures up to twice that size are still read because artists often keep them that large. One needs up to about 130 MiB of memory for a moment, while it is reduced. Each further doubling would need four times as much, and a stranger's project could ask for it with a tiny file.

Each texture holds ever smaller versions of itself, down to a single pixel. Renderers use them for surfaces far away, which would flicker otherwise. They are made once, when the file is converted, so every renderer and graphics card shows the same ones. They take a third more memory.

## Sounds

`sound_wav` reads short sounds from WAV files: whole numbers of 8, 16 or 24 bits or floats of 32 bits, with one or two channels, and up to 192,000 samples a second. Two channels are mixed into one, because a sound in the world comes from one place. A sound can have about 4 million samples, which are 87 seconds at 48,000 a second, and its file 32 MiB. It should begin and end in silence, or it clicks.

The game plays these files of a project, and nothing if there is no such file:

| File | When |
|---|---|
| `sounds/move-start.wav` | A door, lift, train or anything else in the map starts to move or turns around |
| `sounds/move-stop.wav` | It stops |
| `sounds/button.wav` | A `button` reacts to a player |
| `sounds/break-wood.wav`, `break-glass.wav`, `break-metal.wav`, `break-stone.wav` | Something [breaks](maps.md#things-that-break) into pieces of this kind |

[Scripts](scripts.md#an-alarm) can play any other file in `sounds` that ends with `.wav`, once somebody has given it a name of small letters, digits, `-` and `_`. The game reads it when it is first heard.

Everyone within 22 metres hears something move, within 25 metres something break, and within 12 metres a button. It comes from the middle of its shapes, louder the closer it is. A wall or anything else that is solid muffles what is behind it: the high tones go, and it gets quieter. Only the straight line counts, so what comes around a corner is muffled as well. In a room or hall with an echo, these sounds and those of scripts that have a place echo too, but music, menus and sounds without a place never do. 64 sounds can be heard at once; if there are more, the least important are dropped first, such as footsteps, and then the quietest. `examples/showcase/sounds` has an example of each, made by a small script.

### Sounds that go on

A machine that hums or rain that falls is a sound that repeats without a pause, until logic ends it or changes its volume. It is a WAV file with the same limits as the others, so at most 87 seconds at 48,000 samples a second. It should end as it begins, or each repetition clicks. `examples/last-train/sounds/make.py` makes a fan, rain and more without a seam. It comes from a place, and moves with what makes it, such as a train. It fades in and out, and to another volume, over the seconds that logic chose. If it gets another file, the old one fades out while the new one fades in.

An area of the map can have a sound that comes from nowhere, such as wind, and an echo from 0 to 1, which everything in the world with a place gets, but not music, menus and the sounds of areas. A player hears those of the area that their ears are in. If they are in several, only the smallest counts, so a room can be in a larger area. On the way from one area to another, both fade. If both have the same sound, it just goes on, at its new volume.

Each player hears the 16 sounds that go on and the 12 areas that matter most where they are. If too many sounds play at once, those that go on are dropped before others of the world, but after footsteps, and come back after a moment.

### Music

Music is a file in the folder `music`, in the format Ogg Vorbis, with one or two channels: `music/theme.ogg`. It is read bit by bit while it plays, so its length hardly matters. A file can have 64 MiB. An [entity `music`](maps.md#music) in the map says what plays, and when.

If it repeats, it does so without a pause. A program such as [Audacity](https://www.audacityteam.org) or `ffmpeg -i theme.wav -c:a libvorbis theme.ogg` saves this format. `examples/showcase/music` has an example, made by a small script.

`audio_api::MusicFormats` is the list of formats, to which a module can add its own, as `music_ogg` does.

## Add a type of file

In a module's `register`, add an importer to the list in the registry:

    let importer = Importer::new("png", 2, &["png"], import);
    registry.slot::<Importers>().add(importer)?;

Raise its version whenever the same file would give another result. On a mistake, `import` returns a `Mistake` with the line and a fix, if it knows them. It gets bytes that can come from a stranger, so it needs a [fuzz target](fuzzing.md).

A file that holds others, such as a model with its pictures, uses `Importer::with_others`: its function also gets the other importers, so it needs no reader for PNG of its own.

For a new kind of asset, implement `Asset`: how to write and read its engine file, the largest file, and what to show when it is missing. [Materials](materials.md) are an example.
