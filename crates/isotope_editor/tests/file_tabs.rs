// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens files of a project in tabs beside the 3D view.

mod editor;

use editor::*;

#[test]
fn a_file_opens_in_front_of_the_map_and_closes() {
    let mut project = Project::new("tabs-open");
    let mut events = menu(5, "View", "Files");
    events.extend(left(20, on("isotope.toml")));
    events.extend(left(40, on("3D view")));
    let has_text = |editor: &isotope_editor::window::Editor| editor.place_of("Save").is_ok();
    project.open(50, events, |_, frame, editor| match frame {
        18 => assert!(editor.place_of("3D view").is_err()),
        35 => {
            if let Ok(folder) = std::env::var("PICTURES") {
                save(&picture(editor), &format!("{folder}/tabs.png"));
            }
            assert!(has_text(editor));
        }
        49 => assert!(!has_text(editor)),
        _ => {}
    });
}
