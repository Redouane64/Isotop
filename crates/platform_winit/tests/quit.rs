// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Asks the application to quit on macOS, as Command+Q and the Dock do. That ends the
//! process, so it happens in another one.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::main();
}

#[cfg(target_os = "macos")]
mod macos {
    use objc2::{MainThreadMarker, msg_send, runtime::AnyObject, sel};
    use objc2_app_kit::NSApplication;
    use platform_api::*;
    use platform_winit::WinitModule;
    use std::process::Command;
    use std::time::Duration;

    const IS_CHILD: &str = "ISOTOPE_TEST_QUITS";

    pub fn main() {
        if std::env::var_os(IS_CHILD).is_some() {
            return quit_twice();
        }
        let program = std::env::current_exe().unwrap();
        let output = Command::new(program).env(IS_CHILD, "1").output().unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            said.lines().collect::<Vec<_>>(),
            ["asked", "saved", "asked"],
            "{output:?}"
        );
        assert!(output.status.success(), "{output:?}");
        println!("quitting asks first while something is unsaved");
    }

    fn quit_twice() {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(60));
            eprintln!("it did not quit in time");
            std::process::exit(1);
        });
        let modules: &[&dyn modules::Module] = &[&WinitModule];
        let mut registry = modules::assemble(modules).unwrap();
        let platform: Box<dyn Platform> = registry.take().unwrap();
        let options = WindowOptions {
            title: "Quit".into(),
            width: 320,
            height: 200,
            icon: None,
        };
        platform.run(options, &mut Editor::default()).unwrap();
        eprintln!("the loop ended, but not the application");
        std::process::exit(1);
    }

    /// Something is unsaved until it is asked to close.
    #[derive(Default)]
    struct Editor {
        has_quit: bool,
        is_saved: bool,
    }

    impl App for Editor {
        fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
            window.set_unsaved(true);
            Ok(())
        }

        fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
            if event == Event::CloseRequested {
                println!("asked");
                if !self.is_saved {
                    self.is_saved = true;
                    self.has_quit = false;
                    window.set_unsaved(false);
                }
            }
            Ok(Flow::Continue)
        }

        fn frame(&mut self, _: &mut dyn Window, _: Duration) -> AppResult<Flow> {
            if !std::mem::replace(&mut self.has_quit, true) {
                if self.is_saved {
                    println!("saved");
                }
                quit();
            }
            Ok(Flow::Continue)
        }
    }

    /// Once the loop is idle again, as for a key.
    fn quit() {
        let main = MainThreadMarker::new().unwrap();
        let application = NSApplication::sharedApplication(main);
        let nobody: Option<&AnyObject> = None;
        // SAFETY: the method exists and has these arguments, and the application stays.
        let () = unsafe {
            msg_send![
                &application,
                performSelector: sel!(terminate:),
                withObject: nobody,
                afterDelay: 0.0_f64
            ]
        };
    }
}
