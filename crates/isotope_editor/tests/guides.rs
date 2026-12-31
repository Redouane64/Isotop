// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The lines that show where the selected light shines, and the handle of a spotlight.

mod editor;

use editor::*;
use platform_api::Event;
use render_api::Image;
use serde_json::json;

/// The spotlight is the only thing with this colour.
const ROOM: &str = "isotope-map 1
ambient 90 90 90
sun direction -1 1 -1  color 0 255 0  brightness 0.1
spawn at 0 0 0
box min -4 -3 -0.5  max 4 3 0  texture tiles
box min -4 3 0  max 4 3.2 3  texture tiles
light at -1 0 2  toward 1.5 1 0  radius 2.5  cone 40  color 255 0 255  brightness 9 # a lamp
";
const LAMP: [f32; 2] = [-1.0, 0.0];
const TOWARD: [f32; 2] = [1.5, 1.0];

/// The pixel of a point in the view from above. The wall makes this map a little longer
/// than those of `above`.
fn on_map([x, y]: [f32; 2], has_line: bool) -> [f32; 2] {
    let share = 6.0 / 6.2;
    above([x * share, (y - 0.1) * share], has_line)
}

fn at(p: [f32; 2]) -> [f32; 2] {
    on_map(p, false)
}

/// How many pixels are purple, as the spotlight.
fn purple(image: &Image, [left, top, right, bottom]: [usize; 4]) -> usize {
    let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (y * 1280 + x) * 4));
    let is_purple = |i: &usize| {
        let [r, g, b] = [0, 1, 2].map(|c| image.rgba[i + c]);
        r > 200 && b > 200 && g < 80
    };
    places.filter(is_purple).count()
}

/// How many pixels have its light on them, on the right of the floor in the 3D view. Its
/// lines are brighter.
fn lit(image: &Image) -> usize {
    let places =
        (IN_3D[3] - 50..IN_3D[3]).flat_map(|y| (510..700).map(move |x| (y * 1280 + x) * 4));
    let is_lit = |i: &usize| {
        let [r, g] = [0, 1].map(|c| image.rgba[i + c]);
        (60..200).contains(&r) && r > g + g / 4
    };
    places.filter(is_lit).count()
}

fn is_purple_at(image: &Image, [x, y]: [f32; 2]) -> bool {
    let [x, y] = [x, y].map(|n| n.round() as usize);
    purple(image, [x - 2, y - 2, x + 3, y + 3]) > 0
}

/// Whether a handle of the tool is there.
fn is_orange_at(image: &Image, [x, y]: [f32; 2]) -> bool {
    let i = (y.round() as usize * 1280 + x.round() as usize) * 4;
    let [r, g, b] = [0, 1, 2].map(|c| image.rgba[i + c]);
    r > 240 && (120..150).contains(&g) && b < 70
}

/// Plays the events, and returns a picture and the map before each of the frames.
fn play(
    project: &mut Project,
    frames: &[u32],
    events: Vec<(u32, Event)>,
    name: &str,
) -> Vec<(Image, String)> {
    let mut found = Vec::new();
    project.open(
        frames.last().unwrap() + 1,
        events,
        |project, frame, editor| {
            if frames.contains(&frame) {
                let image = picture(editor);
                if let Ok(folder) = std::env::var("PICTURES") {
                    save(&image, &format!("{folder}/{name}-{frame}.png"));
                }
                found.push((image, project.map()));
            }
        },
    );
    found
}

/// Selects the lamp, and drags its handle from frame 40 to 60.
fn turn() -> Vec<(u32, Event)> {
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(20, at(LAMP)));
    let mut turn = drag(40, at(TOWARD), at([2.1, -1.1]));
    let release = turn.pop().unwrap().1;
    events.extend(turn);
    events.push((60, release));
    events
}

#[test]
fn a_spotlight_shows_where_it_shines_and_turns_by_its_handle() {
    let mut project = Project::with_map("guides", ROOM);
    let found = play(&mut project, &[19, 39, 59, 90], turn(), "guides");
    let [(before, _), (selected, _), (held, old), (after, new)] = &found[..] else {
        panic!("{} pictures", found.len());
    };
    // Beside the squares of the tool.
    let circle = at([LAMP[0] + 1.5, LAMP[1] - 2.0]);
    for view in [ABOVE, FRONT, RIGHT, IN_3D] {
        let [before, selected] = [before, selected].map(|image| purple(image, view));
        assert!(selected > before + 200, "{before}, {selected}, {view:?}");
    }
    assert!(is_purple_at(selected, circle) && !is_purple_at(before, circle));
    assert!(is_purple_at(selected, at(TOWARD)));
    // The picture follows at once, and the map once the button is up.
    let goal = at([2.0, -1.0]);
    assert!(!is_purple_at(selected, goal) && is_purple_at(held, goal));
    assert_eq!(old, ROOM);
    // The result of the command moves the views up a little.
    let [goal, start] = [[2.0, -1.0], TOWARD].map(|p| on_map(p, true));
    assert!(is_purple_at(after, goal) && !is_purple_at(after, start));
    let expected = ROOM.replace("toward 1.5 1 0", "toward 2 -1 0");
    assert_eq!(*new, expected);
    let which = json!({ "folder": "game", "map": "maps/test.map" });
    assert_eq!(project.run("undo-map", which)["can_undo"], 0);
    assert_eq!(project.map(), ROOM);
}

#[test]
fn the_light_turns_before_the_button_is_up() {
    let text = ROOM.replace("radius 2.5", "radius 9");
    let mut project = Project::with_map("guides-light", &text);
    let found = play(&mut project, &[39, 59], turn(), "guides-light");
    let [before, held] = [0, 1].map(|i| lit(&found[i].0));
    assert!(before < 1000 && held > 4000, "{before}, {held}");
    assert_eq!(found[1].1, text);
}

#[test]
fn an_arrow_shows_the_way_of_the_sun_without_a_tool() {
    let mut project = Project::with_map("guides-sun", ROOM);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(15, on("Sun")));
    let found = play(&mut project, &[14, 30], events, "guides-sun");
    let green = |(image, _): &(Image, String)| {
        let [left, top, right, bottom] = ABOVE;
        let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (y * 1280 + x) * 4));
        let is_green = |i: &usize| image.rgba[i + 1] > 200 && image.rgba[*i] < 80;
        places.filter(is_green).count()
    };
    let [before, after] = [0, 1].map(|i| green(&found[i]));
    assert!(after > before + 50, "{before}, {after}");
}

#[test]
fn a_ring_follows_the_form_while_someone_changes_the_radius() {
    let mut project = Project::with_map("guides-form", ROOM);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(20, at(LAMP)));
    // Closes the group above.
    events.extend(left(25, on("Place rows")));
    // Written, but not yet confirmed.
    events.extend(write(30, on("radius: value"), "1.5"));
    let found = play(&mut project, &[29, 45], events, "guides-form");
    let ring = |radius: f32| at([LAMP[0] + radius * 0.6, LAMP[1] - radius * 0.8]);
    let [(before, _), (held, map)] = &found[..] else {
        panic!("{} pictures", found.len());
    };
    assert!(is_purple_at(before, ring(2.5)) && !is_purple_at(before, ring(1.5)));
    assert!(!is_purple_at(held, ring(2.5)) && is_purple_at(held, ring(1.5)));
    assert_eq!(map, ROOM);
}

#[test]
fn the_square_on_the_circle_of_a_lamp_changes_its_radius() {
    let mut project = Project::with_map("guides-radius", ROOM);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(20, at(LAMP)));
    let below = |radius: f32| at([LAMP[0], LAMP[1] - radius]);
    let mut pull = drag(40, below(2.5), below(1.6));
    let release = pull.pop().unwrap().1;
    events.extend(pull);
    events.push((60, release));
    let found = play(&mut project, &[39, 59, 90], events, "guides-radius");
    let [(selected, _), (held, old), (_, new)] = &found[..] else {
        panic!("{} pictures", found.len());
    };
    assert!(is_orange_at(selected, below(2.5)) && !is_orange_at(selected, below(1.5)));
    assert!(is_orange_at(held, below(1.5)) && !is_orange_at(held, below(2.5)));
    // The circle follows too.
    let beside = |radius: f32| at([LAMP[0] + radius * 0.6, LAMP[1] - radius * 0.8]);
    assert!(is_purple_at(selected, beside(2.5)) && is_purple_at(held, beside(1.5)));
    assert_eq!(old, ROOM);
    assert_eq!(*new, ROOM.replace("radius 2.5", "radius 1.5"));
    let which = json!({ "folder": "game", "map": "maps/test.map" });
    assert_eq!(project.run("undo-map", which)["can_undo"], 0);
    assert_eq!(project.map(), ROOM);
}

#[test]
fn the_label_hides_no_square_that_shows_a_direction() {
    let map = "isotope-map 1\nspawn at -1 0 0\n\
        box min -4 -3 -0.5  max 4 3 0  texture tiles\nbox min -4 3 0  max 4 3.2 3  texture tiles\n";
    let mut project = Project::with_map("guides-facing", map);
    let mut events = menu(2, "View", "2D views");
    events.extend(left(10, on("Select")));
    events.extend(left(20, at(LAMP)));
    let found = play(&mut project, &[39], events, "guides-facing");
    // It is a little further to the right than the red arrow, and as high.
    let [x, y] = at(LAMP);
    assert!((110..125).any(|by| is_orange_at(&found[0].0, [x + by as f32, y + 3.0])));
}
