# Packages

A package is one file with the content of a [project](projects.md): maps, materials, models, textures, sounds, music, scripts and weapons. Others can use it in their own projects, on any system.

The crate `packages` builds and reads this file. A command to install packages will follow.

## Build one

    isotope-editor build-package --folder city-props --output city-props.package

The name of the new file must end in `.package`, and the command never replaces a file. The result lists the files in the package, its size, and the files that were [left out](#which-files-go-in). Nothing is written if something would not work for others:

- Anything that `check-project` refuses, such as a missing author or license
- No `engine` setting, or one that is newer than this version of Isotope. `create-project` writes this setting.
- A map with a mistake, or without room for a player to appear
- A model, texture or material that the engine refuses, such as a model above the [hard limit](projects.md#model-budgets). The smaller budgets of a project don't count here, because games use such models too.
- A script or a weapon that a game would leave out. To find out, the scripts are loaded in their sandbox.

Sounds, music, and the text files beside models are not checked, and neither is whether a map names a material that is missing. `compile-map` reports the latter.

## Inspect one

    isotope-editor inspect-package --package city-props.package

This shows the description, the needed packages and the files with their sizes. `problems` lists files that are damaged, and what the list above would refuse. Nothing is unpacked. A file that is no package at all, or that breaks the rules [below](#safety), is an error instead.

## What a package is made from

Every project can become a package. Its `isotope.toml` is also the description of the package, because it already names the author and the license, and a second file could contradict it. Unpacked, a package is a project again.

    format = 1
    name = "City props"
    version = "1.2.0"
    author = "Ada Lovelace"
    license = "CC-BY-4.0"
    engine = "0.1.0"
    start_map = "maps/start.map"

    [packages]
    "wood textures" = "2.0.1"

| Setting | In a package |
|---|---|
| `name` | Must also work as the name of a folder: up to 64 characters, without slashes or other special characters |
| `version`, `author`, `license` | As in every project. Without one of them, nothing is built. |
| `engine` | Must be there, and `create-project` writes it. The oldest version of Isotope that can use the package. |
| `packages` | The packages that this one needs, each with its exact version. May be left out. |
| `start_map` | Must exist. It is a good place to show what is in the package. |

## Which files go in

Only kinds of files that the engine reads, each in its own folder:

| Folder | Endings |
|---|---|
| `maps` | `map` |
| `groups` | `group` |
| `materials`, `weapons` | `toml` |
| `models` | `glb`, `toml` |
| `textures` | `png` |
| `sounds` | `wav` |
| `music` | `ogg` |
| `scripts`, `view-scripts` | Those of the program's scripting languages, such as `luau` |

There is no place for native code. A file only has to have the right name to get in, but the engine never runs it as a program, whatever it holds.

Building leaves out all other files in these folders, such as those of Blender, and returns a list of them. Names that start with a dot are ignored, as everywhere in Isotope. A link to a file inside the project is packed as that file. A link that leads outside it, or to a folder, is an error.

## The format

A package is a [ZIP](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT) file, so ordinary tools can list and unpack it. Isotope only accepts the simplest kind, in which the same content always gives the same bytes:

- The files follow each other without gaps, sorted by the bytes of their names, and the list of them comes at the end. Nothing else is in the file: no comments, no folders of their own, nothing before or behind it.
- They are not compressed. Pictures, models and music hardly get smaller, and a package can never be larger unpacked than packed.
- Their names have `/` between folders on every system, and are UTF-8.
- There are no times, permissions or links.

An ordinary ZIP program writes other files than that, so change the project and build it again instead of changing the package.

## Safety

A package can come from a stranger. Opening one checks its list and its description, and an error names the file and what is wrong with it. These are refused:

- More than 10,000 files, a file above 64 MiB, or a package above 512 MiB
- Names that lead outside the package or that some system can't have, by the [rules for assets](assets.md#names)
- Two files whose names are the same, or differ only by upper and lower case or by how an accent is stored, and a file with the name of a folder
- Files of any other kind or in any other folder
- Anything that is not in the format above

The files themselves are read one by one, when they are needed. Each has a checksum, so a damaged one is noticed then. It protects from accidents, not from someone who changes a package on purpose.

The contents then go through the same importers, limits and sandbox as those of a project.

## For programs

`packages::build` takes the folder of a project and returns the bytes and what was left out. `Package::open` opens a file, and `Package::from_bytes` does the same in memory. All of them take the endings of the program's scripting languages, because no other crate knows a language. An open package has its `description` and its `files`, and implements `assets::Source`, so that `Assets` loads from it as from a folder.
