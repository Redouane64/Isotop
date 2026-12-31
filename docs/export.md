# Exported games

An exported game is a ready-made `isotope-game` with the files of a project attached to it, and an exported server the same with `isotope-server`. Nothing is compiled, so any system can export for all three.

The crate `programs` attaches the content, and the running program finds it again. It doesn't know what the content holds. The command that exports a project isn't there yet.

## What you get

| System | Files | Icon and version |
| --- | --- | --- |
| Windows | One `.exe` | In the program. File Explorer and the taskbar show them. |
| Linux | One program | None, because programs for Linux have no place for them. For an entry in the menu of a desktop, add a [`.desktop` file](https://specifications.freedesktop.org/desktop-entry-spec/latest/) and a PNG in the package or installer that you make. |
| macOS | A folder `.app`, which people see as one program | In the folder |

- The icon is square, with 32, 64, 128, 256, 512 or 1024 pixels on each side. Use 1024: smaller sizes are made from it, and Windows takes at most 256.
- On Windows, a game opens no black window for text, and so `--help` shows nothing. A server keeps that window.
- On Linux and macOS, the program needs permission to run. A ZIP file made on Windows usually loses it; players then have to run `chmod +x` themselves. A `.tar.gz` or ZIP that stores the permission keeps it.
- On macOS, start a server from the terminal, with `Name.app/Contents/MacOS/Name`.
- The same program, content, title, version, author and icon give the same bytes on every computer.
- Content can have 2 GiB.

If a part of the file is missing, for example after a broken download, the program says so and stops.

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

`programs::inspect` says what a ready-made program is: game or server, engine version, system and processor. `programs::attach` returns the files to write. In the program, a `programs::Marker` in a `static` identifies it, and `Marker::attached` returns the open file with the start and length of the content. Whoever reads the content has to check it.

- On Windows and Linux, the content follows the program, and the marker is changed to say where. A signature can come after it.
- On Windows, a new section `.rsrc` gets the icon and version, together with any resources that the program had.
- On macOS, the content is in `Contents/Resources/content`, so that the program and its signature stay as they are. Programs for several processors at once are refused.
