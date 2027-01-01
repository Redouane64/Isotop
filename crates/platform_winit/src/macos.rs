// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, ffi, sel};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply, NSColorSpace, NSView, NSWindow};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

fn native(window: &Window) -> Option<Retained<NSWindow>> {
    let Ok(RawWindowHandle::AppKit(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return None;
    };
    // SAFETY: winit's view lives as long as its window, and this is the main
    // thread, because winit gives out the handle nowhere else.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

/// Without this, macOS shows our colors in the screen's own color space, which
/// makes them too strong on most Macs.
pub fn use_srgb(window: &Window) {
    if let Some(window) = native(window) {
        window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
    }
}

/// Puts a dot in the red button, which `should_quit` looks at too.
pub fn set_unsaved(window: &Window, is_unsaved: bool) {
    if let Some(window) = native(window) {
        window.setDocumentEdited(is_unsaved);
    }
}

/// macOS asks the delegate of the application before Command+Q, the Dock or logging out
/// end it. That is an object of winit, which has no answer and no way to add one. So this
/// gives its class the missing method. Call it once there is an event loop.
pub fn ask_before_quitting() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let application = NSApplication::sharedApplication(main);
    let Some(delegate) = application.delegate() else {
        return;
    };
    let object: &AnyObject = (*delegate).as_ref();
    let class = std::ptr::from_ref(object.class()).cast_mut();
    // SAFETY: the method has the arguments and the result that AppKit expects, as the
    // types say: an unsigned number from the object, the selector and the application.
    // If winit ever has this method itself, nothing is added.
    let is_added = unsafe {
        let answer = std::mem::transmute::<Answer, Imp>(should_quit);
        ffi::class_addMethod(
            class,
            sel!(applicationShouldTerminate:),
            answer,
            c"Q@:@".as_ptr(),
        )
    };
    if !is_added.as_bool() {
        tracing::debug!("the delegate answers by itself, or was prepared before");
    }
    // The application can remember which methods its delegate has.
    application.setDelegate(None);
    application.setDelegate(Some(&delegate));
}

type Answer = extern "C-unwind" fn(&AnyObject, Sel, &NSApplication) -> NSApplicationTerminateReply;

extern "C-unwind" fn should_quit(
    _: &AnyObject,
    _: Sel,
    application: &NSApplication,
) -> NSApplicationTerminateReply {
    let windows = application.windows();
    let Some(window) = windows.iter().find(|window| window.isDocumentEdited()) else {
        return NSApplicationTerminateReply::TerminateNow;
    };
    // The person has to see the question, also if they quit from the Dock.
    application.unhide(None);
    #[allow(deprecated, reason = "its successor needs macOS 14")]
    application.activateIgnoringOtherApps(true);
    if window.isMiniaturized() {
        window.deminiaturize(None);
    }
    window.makeKeyAndOrderFront(None);
    // As if they had clicked the red button.
    window.performClose(None);
    NSApplicationTerminateReply::TerminateCancel
}
