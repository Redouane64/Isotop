// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The system libraries that a window needs on Linux. winit opens them while the
//! program runs, and without some of them it panics.

use std::ffi::CString;

struct Library {
    /// The names that winit and glutin try, in their order.
    files: [&'static str; 2],
    /// The package on Debian and Ubuntu, and the one on Fedora.
    packages: [&'static str; 2],
}

const fn library(files: [&'static str; 2], packages: [&'static str; 2]) -> Library {
    Library { files, packages }
}

const XKBCOMMON: Library = library(
    ["libxkbcommon.so.0", "libxkbcommon.so"],
    ["libxkbcommon0", "libxkbcommon"],
);

const X11: &[Library] = &[
    library(["libX11.so.6", "libX11.so"], ["libx11-6", "libX11"]),
    library(
        ["libX11-xcb.so.1", "libX11-xcb.so"],
        ["libx11-xcb1", "libX11-xcb"],
    ),
    library(
        ["libXcursor.so.1", "libXcursor.so"],
        ["libxcursor1", "libXcursor"],
    ),
    library(["libXi.so.6", "libXi.so"], ["libxi6", "libXi"]),
    XKBCOMMON,
    library(
        ["libxkbcommon-x11.so.0", "libxkbcommon-x11.so"],
        ["libxkbcommon-x11-0", "libxkbcommon-x11"],
    ),
];

const WAYLAND: &[Library] = &[
    library(
        ["libwayland-client.so.0", "libwayland-client.so"],
        ["libwayland-client0", "libwayland-client"],
    ),
    // For drawing with OpenGL. glutin panics without it.
    library(
        ["libwayland-egl.so.1", "libwayland-egl.so"],
        ["libwayland-egl1", "libwayland-egl"],
    ),
    XKBCOMMON,
];

/// Says what is missing, for the display system that winit will use.
pub fn check() -> Result<(), String> {
    // Empty variables, and those that are not text, count as not set.
    let is_set = |name| std::env::var(name).is_ok_and(|value| !value.is_empty());
    let is_wayland = is_set("WAYLAND_DISPLAY") || is_set("WAYLAND_SOCKET");
    let needed = needed(is_wayland, is_set("DISPLAY"))?;
    all_open(needed)
}

fn needed(is_wayland: bool, is_x11: bool) -> Result<&'static [Library], String> {
    match (is_wayland, is_x11) {
        (true, _) => Ok(WAYLAND),
        (false, true) => Ok(X11),
        (false, false) => Err("there is no screen, because neither WAYLAND_DISPLAY nor \
                               DISPLAY is set. Start the program on a desktop"
            .into()),
    }
}

fn all_open(libraries: &[Library]) -> Result<(), String> {
    let is_missing = |library: &&Library| !library.files.iter().any(|file| opens(file));
    let missing: Vec<_> = libraries.iter().filter(is_missing).collect();
    if missing.is_empty() {
        return Ok(());
    }
    let list = |part: fn(&Library) -> &str, separator| {
        let parts: Vec<_> = missing.iter().map(|library| part(library)).collect();
        parts.join(separator)
    };
    Err(format!(
        "the system is missing {}\n\
         To install it on Debian or Ubuntu: sudo apt-get install {}\n\
         To install it on Fedora: sudo dnf install {}",
        list(|library| library.files[0], ", "),
        list(|library| library.packages[0], " "),
        list(|library| library.packages[1], " "),
    ))
}

/// Leaves it open, because winit opens the same one next.
fn opens(file: &str) -> bool {
    let name = CString::new(file).expect("the names have no zero");
    // SAFETY: the name ends with a zero, and these libraries of the system can be
    // loaded at any time, as winit does.
    let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY) };
    !handle.is_null()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every program on Linux has it open.
    const THERE: Library = library(["libmade-up.so.9", "libc.so.6"], ["libc6", "glibc"]);

    #[test]
    fn a_missing_library_is_named_with_its_packages() {
        let gone = library(
            ["libmade-up.so.1", "libmade-up.so"],
            ["libmade-up1", "made-up-libs"],
        );
        let error = all_open(&[THERE, gone]).unwrap_err();
        assert_eq!(
            error,
            "the system is missing libmade-up.so.1\n\
             To install it on Debian or Ubuntu: sudo apt-get install libmade-up1\n\
             To install it on Fedora: sudo dnf install made-up-libs"
        );
    }

    #[test]
    fn nothing_is_missing_if_one_of_the_names_opens() {
        assert_eq!(all_open(&[THERE]), Ok(()));
    }

    #[test]
    fn only_the_display_system_in_use_needs_its_libraries() {
        let first = |is_wayland, is_x11| needed(is_wayland, is_x11).map(|all| all[0].files[0]);
        assert_eq!(first(false, true), Ok("libX11.so.6"));
        assert_eq!(first(true, false), Ok("libwayland-client.so.0"));
        assert_eq!(first(true, true), Ok("libwayland-client.so.0"));
        assert!(first(false, false).unwrap_err().contains("no screen"));
    }
}
