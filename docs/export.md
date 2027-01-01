# Exported games

An exported game is a program that people can play without Isotope. You don't need programming tools to make one: Isotope takes the ready-made program `isotope-game` and attaches the files of your project to it. An exported server is the same with `isotope-server`. Nothing is compiled, so any system can export for all three.

## Export a game

    isotope-editor export-game --folder my-game --output my-game-1.0

This makes the new folder `my-game-1.0` with the game for the system that you use, and `LICENSES.txt` beside it. Give both to your players, for example in a ZIP file. The project stays as it is.

| Input | What it does |
| --- | --- |
| `--folder` | The project |
| `--output` | The new folder. A folder that is there already is never replaced. |
| `--system windows` | The system of the players: `windows`, `linux` or `macos` |
| `--server` | Makes the dedicated server instead of the game. To give away both, run the command twice. |
| `--programs FOLDER` | The folder with the ready-made programs, from the folder where you run the command. The files in it can have any names. |

Without `--programs`, the command looks beside the Isotope Editor for files whose names start with `isotope-game` or `isotope-server`. For another system, put the programs of that system into a folder and name it. They must come from the same version of Isotope as the editor.

The first export can take minutes, because it calculates the light of all maps. Players then don't wait for it. This computer keeps the light, so the next export is quick.

### Name, version and icon

They come from [`isotope.toml`](projects.md#project-settings): `name`, `version`, `author`, `license`, and `icon` if you have one:

    icon = "icon.png"

The name is also that of the program's file, so it can't have characters such as `:` or `?`.

### What goes in

- Everything that a [package](packages.md#which-files-go-in) of the project would have, and the packages that it uses
- Its [fonts](interface.md#fonts), `settings.toml`, `LICENSE.txt` or `LICENSE.md`, and the icon
- The light of all maps, also of those in packages. It is often the largest part: a few MB for most maps, and more than 64 MB at worst. Delete maps that the game doesn't need.

A server only gets maps, models, scripts, item scripts, the controls, whose actions its scripts hear of, and the materials, which say [what hides players](multiplayer-security.md#who-is-told-where-others-are).

Nothing else goes in, such as notes, files of Blender, `.git`, or other files whose names start with a dot. The result lists as `content` what the program has, and as `left_out` the files in the folders of the project that it doesn't. The files are not compressed or encrypted, and people who know how can take them out.

The command refuses what [`build-package`](packages.md#build-one) refuses, such as a map with a mistake or a missing license.

### What players can do

The game has no [console](console.md#in-an-exported-game), unless the project asks for one. It opens with the project's `start_menu`, or else with its first map. It plays nothing but this project. Started from a terminal, it knows `--connect`, [`--find-servers`](servers.md#how-players-find-it), `--map`, `--renderer`, [`--record`, `--record-texts` and `--replay`](recordings.md), `--licenses` and `--help`; an exported server knows [`--settings`](servers.md), `--administer`, `--listen`, `--map`, `--players`, `--players-per-address`, `--key-folder`, [`--cheats`](multiplayer-security.md#cheats), [`--record`, `--record-texts`](recordings.md), `--licenses` and `--help`.

What belongs to one player, such as the [log](commands.md#logs-and-crash-reports), is in the [folder of the player](projects.md#player-and-machine-settings), under `games`. A server keeps its log and [its key](multiplayer-security.md#how-players-know-the-server), `server.key`, there too, and the addresses that it [bans](servers.md#bans).

After a crash, the next start tells the player once that there is a report and that nobody got it, and offers to show its folder. What the game begins with waits until they have answered. Translate [its texts](translations.md), or turn it off with [`crash_question`](projects.md) and tell players in your own way.

`LICENSES.txt` and `--licenses` show the licenses of Isotope and of everything in the program, then the name, author and license of your game with your `LICENSE.txt`, and those of every package. The license of Isotope asks you to pass its notice on, so don't remove the file.

## What you get

| System | Files | Icon and version |
| --- | --- | --- |
| Windows | One `.exe` | In the program. File Explorer and the taskbar show them. |
| Linux | One program | None, because programs for Linux have no place for them. For an entry in the menu of a desktop, add a [`.desktop` file](https://specifications.freedesktop.org/desktop-entry-spec/latest/) and a PNG in the package or installer that you make. |
| macOS | A folder `.app`, which people see as one program | In the folder |

- The icon is square, with 32, 64, 128, 256, 512 or 1024 pixels on each side. Use 1024: smaller sizes are made from it, and Windows takes at most 256.
- On Windows, a game opens no black window for text, and so `--help` shows nothing. A server keeps that window.
- On Linux and macOS, the program needs permission to run. Windows can't store it, so a game for them that is exported on Windows lacks it, and the command warns about that; run `chmod +x` on it on such a system before you pack it, or players have to. A ZIP file made on Windows loses it as well. A `.tar.gz` or ZIP that stores the permission keeps it.
- On Linux, the game needs [some system libraries](../README.md#libraries), which most desktops have. If one is missing, it says which package to install.
- On macOS, start a server from the terminal, with `Name.app/Contents/MacOS/Name`.
- The same program, content, title, version, author and icon give the same bytes on every computer.
- Content can have 2 GiB.

If a part of the file is missing, for example after a broken download, the program says so and stops. On Windows, a game shows this in a small window.

Don't run `strip` or a compressor such as UPX on an exported program. They remove or move the content.

## Signing for Windows

Export first and sign afterwards. The export refuses a program that is signed already, because every change breaks a signature.

[SignTool](https://learn.microsoft.com/windows/win32/seccrypto/signtool) comes with the Windows SDK. With a certificate in the certificate store or on a token:

    signtool sign /a /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 "My Game.exe"
    signtool verify /pa "My Game.exe"

The time stamp (`/tr`, from any public server) keeps the signature valid after the certificate has expired.

Microsoft [compares the ways to get a certificate](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options). At the end of 2026:

- Azure Artifact Signing, once called Trusted Signing, costs about 10 dollars a month. It is open to organizations in the USA, Canada, the EU and the UK, and to individuals in the USA and Canada.
- Certificate authorities sell certificates everywhere, for 150 dollars a year or more. The key has to be on a hardware token or in the authority's cloud.

What players see [depends on SmartScreen](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation):

- **Unsigned:** "Windows protected your PC". They have to choose "Run anyway", and a company can forbid that. Every new version starts from zero.
- **Signed, but new:** still a warning, now with your name. It goes away when enough people have installed the game, which can take weeks. Later versions with the same certificate profit from that. An expensive EV certificate no longer avoids it.

A certificate that you made yourself counts as none.

## Signing for macOS

The ready-made program has only the signature that every program needs to start on Apple's processors. It names nobody, and it doesn't cover the rest of the `.app`. That is enough to try the game on your own Mac. For players, sign the whole folder and let Apple check it, which is called [notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution). You need a Mac with Xcode, and a membership in the [Apple Developer Program](https://developer.apple.com/programs/) for a "Developer ID Application" certificate.

    codesign --force --options runtime --timestamp --sign "Developer ID Application: Your Name (TEAMID)" "My Game.app"
    codesign --verify --strict --verbose=2 "My Game.app"

    ditto -c -k --keepParent "My Game.app" upload.zip
    xcrun notarytool submit upload.zip --keychain-profile "notary" --wait
    xcrun stapler staple "My Game.app"

- `--options runtime` and `--timestamp` are required for notarization.
- `xcrun notarytool store-credentials "notary"` saves your Apple account once, under the name used above.
- `stapler` puts Apple's answer into the folder, so that the game also starts without internet. Make the ZIP file for players after that, again with `ditto`.
- Don't change anything in the folder after signing.

[Without notarization](https://support.apple.com/102445), macOS says that it can't check a downloaded game for malicious software, and doesn't open it. Players have to try once, then go to System Settings > Privacy & Security and choose Open Anyway. A folder without any signature of its own may even be called damaged, and then there is no such button. At least sign it without a certificate, on a Mac:

    codesign --force --sign - "My Game.app"

## For programmers

`programs::inspect` says what a ready-made program is: game or server, engine version, system and processor. `programs::attach` returns the files to write. In the program, a `programs::Marker` in a `static` identifies it, and `Marker::attached` returns the open file with the start and length of the content. The crate doesn't know what the content holds.

`packages::build_content` makes the content, and `packages::Content` opens it. It is a file in [the format of packages](packages.md#the-format), but it can have more kinds of files, and 2 GiB. The packages of the project are files in it, so the same rules decide [who wins](packages.md#who-wins). In the content of a server they lack what a server doesn't read. `derived` has the light of the maps, made by `assets::derived_file`, and `Assets::derive` looks there first.

- On Windows and Linux, the content follows the program, and the marker is changed to say where. A signature can come after it.
- On Windows, a new section `.rsrc` gets the icon and version, together with any resources that the program had.
- On macOS, the content is in `Contents/Resources/content`, so that the program and its signature stay as they are. Programs for several processors at once are refused.
