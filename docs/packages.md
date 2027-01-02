# Packages

A package is one file with the content of a [project](projects.md): maps, materials, models, textures, sounds, music and scripts. Others can use it in their own projects, on any system.

The crate `packages` builds and reads this file, and puts it into projects.

## Build one

    isotope-editor build-package --folder city-props --output city-props.package

The name of the new file must end in `.package`, and the command never replaces a file. The result lists the files in the package, its size, and the files that were [left out](#which-files-go-in). Nothing is written if something would not work for others:

- Anything that `check-project` refuses, such as a missing author or license
- No `engine` setting, or one that is newer than this version of Isotope. `create-project` writes this setting.
- A map with a mistake, or without room for a player to appear
- A model, texture or material that the engine refuses, such as a model above the [hard limit](projects.md#model-budgets). The smaller budgets of a project don't count here, because games use such models too.
- A script that a game would leave out. To find out, the scripts are loaded in their sandbox.

A project can [use packages](#use-one) itself. The new package then names them as needed, because they are in the project's settings, and doesn't contain them. Whoever installs it installs those first.

Sounds, music, and the text files beside models are not checked, and neither is whether a map names a material or a model that is missing. `compile-map` reports the latter.

## Inspect one

    isotope-editor inspect-package --package city-props.package

This shows the description, the needed packages and the files with their sizes. `problems` lists files that are damaged, and what the list above would refuse. Nothing is unpacked. A file that is no package at all, or that breaks the rules [below](#safety), is an error instead.

## Use one

    isotope-editor install-package --folder my-game --package city-props.package
    isotope-editor list-packages --folder my-game
    isotope-editor remove-package --folder my-game --package "City props"

`--package` is a file or [an address](#from-a-git-repository) for the first command, and the package's own name for the last. In the editor's window, the panel [**Packages**](editor.md#add-and-remove-packages) does the same. An installed package stays one file:

    my-game/
      isotope.toml                 names the package and its version
      packages/
        City props.package         a copy of what you installed
        lock.toml                  the version and the checksum of each package, and its address if it has one

Put all of them into Git. Then everybody who opens the project has exactly the same packages. If a file in `packages` is not the one that was installed, or if one is missing, the project doesn't open, and the error says what to do. This notices changes and damage. It can't tell whether you should trust an author, or someone who can also change `lock.toml`.

A project uses the files of its packages as its own, by the same names: a map writes `texture bark` for the material `materials/bark.toml`, wherever it is. The settings in the `isotope.toml` of a package, such as its cameras, have no effect. Its needed `modules` do.

**Installing** checks the package as `build-package` does, and also that it fits. These are refused, and the project stays as it was:

- Other content with the name and the version of a package that the project has. A package with another version replaces the old one, newer or not.
- A package that needs others which are not there in exactly that version and [can't be found](#what-a-package-needs) either, and a version that doesn't suit the packages which need it. The error names both. To change two packages that belong together, remove the one that needs the other, and then install both.
- A package with a material that the project would then show instead of its own texture with the same name
- Two packages with the same file or the same entity type, as [below](#who-wins)
- More than 64 packages, or more scripts than [a project can have](#who-wins)

**Removing** first looks for what still uses the package: the maps, groups, materials, models and scripts of the project and of its other packages. If there is anything, the command lists it and changes nothing until you add `--confirm`. In scripts it looks for the names in quotes. It can't find a name that a script puts together from parts.

If the computer stops in the middle of either, the project may not open and says why. The same command once more completes it.

### From a Git repository

    isotope-editor find-package-versions --package https://github.com/ada/city-props
    isotope-editor install-package --folder my-game --package https://github.com/ada/city-props --version 1.2.0

The repository holds the project itself, not a `.package` file. To publish a version, write it into `isotope.toml`, commit, and add the tag `v1.2.0` or `1.2.0`. Whoever installs it gets the files at that tag as the same package that `build-package` makes of them, with all the checks and limits of a file.

- **The address** is `https://host/path`, `ssh://git@host/path` or `git@host:path`, which means the same. Only for a folder in the home of your own SSH server, write `ssh://git@host/~/path`. If the project is in a folder of the repository, add that folder: `https://github.com/ada/packages#city-props`. Its tags can then start with the folder, such as `city-props/v1.2.0`, so that each package there has versions of its own.
- **The program `git`** must be installed. It logs in as it always does, for example with your SSH key, but it can't ask for a password meanwhile. An address with a password or a token in it is refused, because the project stores the address for everybody to see.
- **Refused** are files in Git LFS, and links and other repositories in the folders of the project, because they are not in the repository itself. So is a tag with another version than the one in `isotope.toml`, and a repository with more than 1 GiB at that tag. It stops if Git is not done after 200 seconds.
- **An author can move a tag.** That changes nothing for projects that have the package, and the other content is refused under the same version.

Nothing in a repository runs: Isotope never checks it out, which is when Git runs filters and hooks and follows links and submodules. It only reads the files of the package out of a copy in a temporary folder.

### What a package needs

If a package needs others that the project doesn't have in exactly that version, `install-package` looks for them where the package itself is:

- For an address, in the folder `packages` of the project there. They are in it if the author put them into Git, as described above.
- For a file, in the other `.package` files of the same folder.

Then it lists them with their authors, their licenses and the versions that they would replace, and installs all of them together once you agree with `--confirm`. It never contacts an address that a package names.

### Who wins

- **The project:** its own file always takes the place of a file with the same name in a package. In the same way, an entity type that one of its scripts defines takes the place of one with the same name in a package, whatever the files are called. An [item script](item-scripts.md) of the project takes the place of one for the same item, also in another language.
- **Between two packages** nobody wins. If both have a file with the same name, the project doesn't open, unless it has a file with that name itself. Many packages have a `maps/start.map`, and so do most projects. If the scripts of both define the same entity type, `install-package` refuses the second one.
- **Limits:** a project can have 128 scripts, 64 item scripts and 16 view scripts together with its packages. Its own count first. If those of a package are too many for the rest, all of that kind in this package are left out, which `compile-map` and the log say.

To change something in a package, make your own file with the same name. `edit-map` refuses to change a map in a package; `create-map` makes the copy. `read-file` and the panel [**Files**](editor.md#change-menus-controls-and-other-files) show the texts of packages for reading. A script in the project can also have another name, if it defines the same type.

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
| `packages` | The packages that this one needs, each with its exact version. `install-package` writes them. May be left out. |
| `start_map` | Must exist. It is a good place to show what is in the package. |

## Which files go in

Only kinds of files that the engine reads, each in its own folder:

| Folder | Endings |
|---|---|
| `maps` | `map` |
| `groups` | `group` |
| `materials`, `surfaces`, `menus`, `controls`, `texts` | `toml` |
| `models` | `glb`, `toml` |
| `textures` | `png` |
| `sounds` | `wav` |
| `music` | `ogg` |
| `scripts`, `item-scripts`, `view-scripts` | Those of the program's scripting languages, such as `luau` |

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

`packages::open` opens a project with its packages, for a game or a server. `packages::Change` installs and removes them, without the checks that need importers and languages. `packages::choose` and `build_from` build a package from files that are not in a folder. The crate `git` reads those of a repository, and `crates/isotope_editor/src/offers.rs` puts both together.

`packages::build_download` makes one file of a project with its packages, for the players of a server. It is [the content of an exported game](export.md#for-programmers) without `scripts` and `groups`, which only the server may know, and without `derived`. `Content::open_download` opens it with all the checks of a package, and refuses more than 512 MiB. `packages::Downloads` keeps such files in a folder that several programs share, named by their SHA-256 checksums. It goes on with interrupted downloads, never returns a file with other bytes, and deletes what was not used for the longest time when the folder reaches 4 GiB.
