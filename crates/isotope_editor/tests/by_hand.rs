// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A person at the window builds a whole map with the mouse and the keyboard, and never
//! needs its text. What they only look at stays as it is.

mod editor;

use editor::{Project, TOP, above, front, picture, save};
use editor_api::ChosenModel;
use game_client::session::Session;
use game_shared::{TICKS_PER_SECOND, checksum};
use game_start::local_server;
use glam::Vec3;
use isotope_editor::window::Editor;
use map_api::{Brush, Map};
use map_text::{kind, parse};
use modules::Registry;
use net_memory::Network;
use physics_api::Command;
use platform_api::{App, Event, Key, MouseButton, Window};
use render_api::{
    Backend, Frame, Image, Info, MeshData, MeshId, ModelMeshData, RenderError, Renderer, Renderers,
    Target, TextureData, TextureId,
};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const ROOM: &str = include_str!("../../content/maps/room.map");
const STARTER: &str = include_str!("../../project/starter/start.map");
/// Every kind of shape and thing.
const MIXED: &str = "isotope-map 1
ambient 90 90 90
sky brightness 0.5
sun direction 1 2 -3
spawn at 6 -4 0  facing 90
light at 4 4 3  color 255 255 255  brightness 1  radius 12
box min -8 -8 -0.2  max 8 8 0.0  texture ground  on +z wall  tile-on +z 1.50
box min -1 -1 0  max 1 1 1  texture metal  turn 0  shift 0.250 0
wedge min 2 0 0  max 4 2 1  rises +x  texture wall  on slope metal
cylinder min -6 1 0  max -5 2 3  texture wall  sides 24  top 0.7
arch min -4 5 -1.5  max 4 9 1.5  texture wall  along x  from 0 to 180  thickness 0.3
sphere min -1 -4 0  max 0.5 -2.5 1.5  texture metal  sides 8
hull at -3 -4 0  at -1.5 -4 0  at -2 -3 0  at -2.5 -3.6 0.9  texture ground
ladder min 5 0 0  max 5.25 0.8 3  facing 0
water min 5 3 0  max 7 5 0.5  texture ground
entity door  name hall  move \"0 0 2\"
box min 1 6 0  max 2 6.2 2  texture metal  entity hall
";

/// Slow computers can take this long for a step.
const LATE: Duration = Duration::from_secs(120);

struct Screen;

impl Window for Screen {
    fn target(&self) -> Target {
        let (width, height) = (1280, 720);
        Target::Offscreen { width, height }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
}

/// Draws nothing, because these tests only look at the map, and a picture of every frame
/// takes most of the time.
struct Blind(u32);

impl Blind {
    fn next(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
}

impl Renderer for Blind {
    fn info(&self) -> Info {
        Info {
            backend: "blind",
            device: String::new(),
            max_texture_size: 8192,
        }
    }
    fn create_mesh(&mut self, _: &MeshData) -> Result<MeshId, RenderError> {
        Ok(MeshId(self.next()))
    }
    fn create_model_mesh(&mut self, _: &ModelMeshData) -> Result<MeshId, RenderError> {
        Ok(MeshId(self.next()))
    }
    fn create_texture(&mut self, _: &TextureData) -> Result<TextureId, RenderError> {
        Ok(TextureId(self.next()))
    }
    fn update_texture_rows(&mut self, _: TextureId, _: u32, _: &[u8]) -> Result<(), RenderError> {
        Ok(())
    }
    fn destroy_mesh(&mut self, _: MeshId) {}
    fn destroy_texture(&mut self, _: TextureId) {}
    fn render(&mut self, _: &Frame) -> Result<(), RenderError> {
        Ok(())
    }
    fn present(&mut self) -> Result<(), RenderError> {
        Ok(())
    }
    fn resize(&mut self, _: u32, _: u32) -> Result<(), RenderError> {
        Ok(())
    }
    fn capture(&mut self) -> Result<Image, RenderError> {
        Err(RenderError::Unavailable("it draws nothing".into()))
    }
}

/// Where to save a picture of the new room, for people who want to see it.
fn pictures() -> Option<String> {
    std::env::var("PICTURES").ok()
}

/// The three 2D views, by the axis that each looks along.
const RIGHT: usize = 0;
const FRONT: usize = 1;
const ABOVE: usize = 2;
/// How many pixels a metre has in them, so that the whole room fits.
const SCALE: f32 = 20.0;

/// Sees the window and uses the mouse and the keyboard. Each step waits until the window
/// has read the map, but not for its light, so how fast the computer is does not matter.
struct Person {
    editor: Editor,
    now: Duration,
    map: PathBuf,
    /// The bar at the bottom has a line about the last change.
    has_changed: bool,
    tool: &'static str,
    /// What new boxes are made of.
    texture: String,
    /// The last box. The next one is as deep.
    last: [Vec3; 2],
}

impl Person {
    fn new(project: &Project, folder: Option<&str>, map: &str) -> Self {
        let registry = modules::assemble(isotope_editor::MODULES).unwrap();
        Self::with(registry, project, folder, map)
    }

    fn with(mut registry: Registry, project: &Project, folder: Option<&str>, map: &str) -> Self {
        let commands = isotope_editor::commands(&mut registry).unwrap();
        if pictures().is_none() {
            registry.slot::<Renderers>().0 = vec![Backend {
                name: "blind",
                create: |_| Ok(Box::new(Blind(0))),
            }];
        }
        let workspace = project.workspace.clone();
        let map = workspace.join(map);
        let folder = folder.map(String::from);
        let mut editor = Editor::open(&mut registry, commands, folder, workspace).unwrap();
        editor.watch_places();
        editor.start(&mut Screen).unwrap();
        let mut person = Self {
            editor,
            now: Duration::ZERO,
            map,
            has_changed: false,
            tool: "",
            texture: "concrete".into(),
            last: [Vec3::ZERO, Vec3::ONE],
        };
        person.wait();
        person.wait();
        person
    }

    fn text(&self) -> String {
        fs::read_to_string(&self.map).unwrap()
    }

    fn wait(&mut self) {
        self.now += Duration::from_millis(100);
        loop {
            self.editor.frame(&mut Screen, self.now).unwrap();
            if self.editor.state() != "Reading the map" {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// For lists that the window reads beside its other work.
    fn wait_for(&mut self, text: &str) {
        let start = Instant::now();
        while let Err(error) = self.editor.place_of(text) {
            assert!(start.elapsed() < LATE, "{error}");
            std::thread::sleep(Duration::from_millis(1));
            self.wait();
        }
    }

    fn send(&mut self, events: impl IntoIterator<Item = Event>) {
        for event in events {
            self.editor.event(&mut Screen, event).unwrap();
        }
        self.wait();
    }

    fn point(&mut self, [x, y]: [f32; 2]) {
        self.send([Event::PointerMoved { x, y }]);
    }

    fn button(&mut self, button: MouseButton, pressed: bool) {
        self.send([Event::MouseButton { button, pressed }]);
    }

    fn click(&mut self, place: [f32; 2]) {
        self.point(place);
        self.button(MouseButton::Left, true);
        self.button(MouseButton::Left, false);
        // What it did is seen in the next frame.
        self.wait();
    }

    fn click_on(&mut self, text: &str) {
        let place = self.editor.place_of(text).unwrap();
        self.click(place);
    }

    /// A short way would only be a click, so this makes a detour.
    fn drag(&mut self, from: [f32; 2], to: [f32; 2]) {
        self.point(from);
        self.button(MouseButton::Left, true);
        self.point([to[0] + 20.0, to[1] + 20.0]);
        self.point(to);
        self.button(MouseButton::Left, false);
        self.wait();
        self.has_changed = true;
    }

    fn key(&mut self, key: Key, pressed: bool) {
        self.send([Event::Key { key, pressed }]);
    }

    fn press(&mut self, key: Key) {
        self.key(key, true);
        self.key(key, false);
    }

    fn write(&mut self, text: &str) {
        self.send(text.chars().map(Event::Typed));
    }

    /// Writes a number into a field.
    fn enter(&mut self, place: [f32; 2], number: &str) {
        self.click(place);
        self.key(Key::Control, true);
        self.send([Event::Shortcut('A')]);
        self.key(Key::Control, false);
        self.write(number);
        self.press(Key::Enter);
        self.has_changed = true;
    }

    fn take(&mut self, tool: &'static str) {
        if self.tool != tool {
            self.click_on(tool);
            self.tool = tool;
        }
    }

    /// Where a point of the map is in a 2D view, which has the middle of a new project
    /// in its middle.
    fn at(&self, view: usize, p: Vec3) -> [f32; 2] {
        let [x, y] = above([0.0; 2], self.has_changed);
        let [left, low] = front([0.0, -0.25]);
        // The lower ones move three times as far if the bar at the bottom grows. Its line
        // is 1.5 points higher than those functions say, which matters for a thin box.
        let (y, low) = match self.has_changed {
            true => (y - 0.375, low - 1.125),
            false => (y, low + 3.0 * (y - above([0.0; 2], true)[1])),
        };
        let up = (p.z - 2.0) * SCALE;
        match view {
            ABOVE => [x + p.x * SCALE, y - p.y * SCALE],
            FRONT => [left + p.x * SCALE, low - up],
            _ => [x + p.y * SCALE, low - up],
        }
    }

    /// Opens the 2D views, and zooms them.
    fn show_2d_views(&mut self) {
        self.click_on("View");
        self.click_on("2D views");
        // They show all of a new project at first, with 9 tenths of their size. The bar at
        // the bottom still has a line about the new project then.
        let high = 0.9 * 2.0 * (above([0.0; 2], true)[1] - 0.375 - TOP);
        let wide = 8.0 * (front([1.0, 0.0])[0] - front([0.0, 0.0])[0]);
        for (view, across, up) in [(ABOVE, 11.0, 9.0), (FRONT, 11.0, 5.0), (RIGHT, 9.0, 5.0)] {
            let middle = self.at(view, Vec3::Z * 2.0);
            self.point(middle);
            let old: f32 = (wide / across).min(high / up);
            let dy = (SCALE / old).ln() / 0.005;
            self.send([Event::Scrolled { dx: 0.0, dy }]);
            // The wheel turns smoothly.
            (0..15).for_each(|_| self.wait());
        }
    }

    /// Whether the title of the buttons for what is selected ends so.
    fn title_ends(&self, end: &str) -> bool {
        let kinds = [
            "box", "wedge", "light", "spawn", "button", "door", "lift", "hull",
        ];
        let title = |kind: &&str| format!("Selected: {kind}{end}");
        let mut titles = kinds.iter().map(title);
        titles.any(|title| self.editor.place_of(&title).is_ok())
    }

    /// Clicks until the window says that this line of the map is selected.
    fn select(&mut self, line: usize, view: usize, p: Vec3) {
        self.take("Select");
        let name = format!(", line {line} (group)");
        for _ in 0..8 {
            if self.title_ends(&name) {
                return;
            }
            self.click(self.at(view, p));
            self.wait();
        }
        panic!("{name} can't be selected at {p}");
    }

    /// Runs something that adds a line, and returns its number.
    fn added(&mut self, act: impl FnOnce(&mut Self)) -> usize {
        let old = self.text();
        act(self);
        self.has_changed = true;
        self.wait();
        let new = self.text();
        let count = |text: &str| text.lines().count();
        assert_eq!(count(&new), count(&old) + 1, "{:?}", self.editor.refused());
        let mut pairs = new.lines().zip(old.lines());
        let same = pairs.position(|(new, old)| new != old);
        same.unwrap_or(count(&old)) + 1
    }

    fn choose_texture(&mut self, name: &str) {
        if self.texture != name {
            self.click_on(&self.texture.clone());
            self.wait_for("Search");
            self.write(name);
            self.wait_for(name);
            // The list can still move while it opens.
            self.wait();
            self.click_on(name);
            self.texture = name.into();
        }
    }

    /// Draws a box in the view where it already gets the right depth, or else drags its
    /// lower and upper side to where they belong.
    fn build(&mut self, new @ [min, max]: [Vec3; 2], texture: &str) -> usize {
        self.take("Box");
        self.choose_texture(texture);
        let old = self.last;
        let is_as_deep = |view: &usize| old[0][*view] == min[*view] && old[1][*view] == max[*view];
        let view = [ABOVE, FRONT, RIGHT].into_iter().find(is_as_deep);
        let line = self.added(|person| {
            let view = view.unwrap_or(ABOVE);
            person.drag(person.at(view, min), person.at(view, max));
        });
        if view.is_none() {
            let mut middle = (min + max) / 2.0;
            middle.z = (old[0].z + old[1].z) / 2.0;
            self.select(line, ABOVE, middle);
            let mut sides = [1, 0];
            if max.z <= old[0].z {
                sides.reverse();
            }
            for side in sides
                .into_iter()
                .filter(|side| old[*side].z != new[*side].z)
            {
                let [from, to] = [old, new].map(|bounds| middle.with_z(bounds[side].z));
                self.drag(self.at(FRONT, from), self.at(FRONT, to));
            }
        }
        self.last = new;
        line
    }

    /// Changes what the tool Place adds.
    fn place_instead(&mut self, old: &str, new: &str) {
        // Above the room, so that Properties shows nothing with the same name.
        self.take("Select");
        self.click(self.at(FRONT, Vec3::Z * 6.5));
        self.take("Place");
        self.click_on(old);
        self.wait_for(new);
        self.click_on(new);
    }

    /// Clicks in a view, and then drags the new mark to its exact place.
    fn place(&mut self, view: usize, rough: Vec3, exact: Vec3) -> usize {
        self.take("Place");
        let line = self.added(|person| person.click(person.at(view, rough)));
        let mut now = rough;
        for (view, next) in [(ABOVE, exact.with_z(rough.z)), (FRONT, exact)] {
            if next != now {
                self.select(line, ABOVE, now);
                self.drag(self.at(view, now), self.at(view, next));
                now = next;
            }
        }
        line
    }

    fn turn(&mut self, line: usize, p: Vec3, angle: &str) {
        self.select(line, ABOVE, p);
        self.click_on("More");
        let field = self.editor.place_of("Turned to °").unwrap();
        self.enter(field, angle);
        self.click_on("More");
    }

    fn delete(&mut self) {
        self.press(Key::Delete);
        self.has_changed = true;
        self.wait();
    }
}

/// The first of the words after a name, before a comment.
fn words<'a, const N: usize>(line: &'a str, name: &str) -> Option<[&'a str; N]> {
    let mut words = line.split('#').next()?.split_whitespace();
    words.find(|word| *word == name)?;
    let words: Vec<_> = words.take(N).collect();
    words.try_into().ok()
}

fn value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    words(line, name).map(|[word]| word)
}

fn point(line: &str, name: &str) -> Vec3 {
    let words: [&str; 3] = words(line, name).unwrap_or_else(|| panic!("no {name} in {line}"));
    words.map(|word| word.parse().unwrap()).into()
}

/// The shape of a `box` or `wedge`.
fn bounds(line: &str) -> [Vec3; 2] {
    ["min", "max"].map(|name| point(line, name))
}

/// The lines of the room that are about something.
fn lines(wanted: &str) -> Vec<&'static str> {
    let lines = ROOM.lines().filter(|line| kind(line) == Some(wanted));
    lines.collect()
}

/// The room of a new project becomes only a floor and a ramp, as large as in the other.
fn clear(person: &mut Person) {
    person.take("Select");
    // The gizmo is larger than most things here, and would be in front of their edges.
    person.press(Key::Letter('Q'));
    person.click_on("Move by 0.5 m");
    person.click_on("0.1 m");
    let old = person.text();
    person.key(Key::Shift, true);
    let others = old.lines().filter(|line| {
        let is_shape = matches!(kind(line), Some("box" | "light"));
        is_shape && value(line, "texture") != Some("tiles")
    });
    for line in others {
        let (view, place) = match value(line, "min") {
            None => (ABOVE, point(line, "at")),
            Some(_) => {
                let [min, max] = bounds(line);
                // From above, the floor would also be there.
                let is_ceiling = min.z == 4.0;
                (if is_ceiling { FRONT } else { ABOVE }, (min + max) / 2.0)
            }
        };
        person.click(person.at(view, place));
    }
    person.key(Key::Shift, false);
    person.delete();
    let left = person.text();
    let left: Vec<_> = left.lines().filter_map(kind).collect();
    assert_eq!(
        left,
        ["isotope-map", "ambient", "spawn", "spawn", "box", "wedge"]
    );

    let p = Vec3::new;
    let number = |person: &Person, wanted| {
        let text = person.text();
        text.lines()
            .position(|line| kind(line) == Some(wanted))
            .unwrap()
            + 1
    };
    let [min, max] = bounds(lines("box").iter().find(|l| l.contains("tiles")).unwrap());
    person.select(number(person, "box"), FRONT, p(-3.0, 0.0, -0.25));
    person.drag(person.at(ABOVE, p(5.5, 4.5, 0.0)), person.at(ABOVE, max));
    person.drag(person.at(ABOVE, p(-5.5, -4.5, 0.0)), person.at(ABOVE, min));

    let [min, max] = bounds(lines("wedge")[0]);
    person.select(number(person, "wedge"), ABOVE, p(1.5, 3.0, 0.0));
    person.drag(person.at(FRONT, p(3.0, 0.0, 1.2)), person.at(FRONT, max));
    let edge = |y| p(2.0, y, 0.0);
    person.drag(person.at(ABOVE, edge(4.0)), person.at(ABOVE, edge(max.y)));
    person.drag(person.at(ABOVE, edge(2.0)), person.at(ABOVE, edge(min.y)));
    person.last = [min, max];
    person.take("Paint");
    person.choose_texture("metal");
    person.click_on("Whole shape");
    person.click(person.at(ABOVE, edge(5.0)));
}

fn light(person: &mut Person, wanted: &str) {
    let at = point(wanted, "at");
    // It hangs 2 metres above the last player start.
    let rough = (at * 2.0).round().with_z(8.0) / 2.0;
    let line = person.place(ABOVE, rough, at);
    person.select(line, ABOVE, at);
    let write = |person: &mut Person, name: &str, number: &str| {
        let field = person.editor.place_of(name).unwrap();
        person.enter(field, number);
    };
    // Closes the group above the others, and opens it again.
    person.click_on("Place rows");
    let color = words::<3>(wanted, "color").unwrap();
    for (name, number) in ["R", "G", "B"].iter().zip(color) {
        if number != "255" {
            write(person, &format!("color: {name}"), number);
        }
    }
    for name in ["brightness", "radius", "size"] {
        if let Some(number) = value(wanted, name) {
            write(person, &format!("{name}: value"), number);
        }
    }
    person.click_on("Place rows");
    let Some(toward) = words::<3>(wanted, "toward") else {
        return;
    };
    person.click_on("shines: value");
    person.wait();
    person.click_on("spotlight");
    for (axis, number) in ["X", "Y", "Z"].iter().zip(toward) {
        write(person, &format!("toward: {axis}"), number);
    }
    person.click_on("Place rows");
    write(person, "cone: value", value(wanted, "cone").unwrap());
    person.click_on("Place rows");
}

/// Everything about a map that a game can notice, in the same order for every order of its
/// lines.
fn everything(map: &Map) -> Vec<String> {
    let brush = |brush: &Brush| {
        let faces = brush.faces().iter().map(|face| {
            let (plane, paint) = (face.plane, face.paint);
            let texture = &map.textures[paint.texture];
            format!("{plane:?} {texture} {:?} {:?}", paint.u, paint.v)
        });
        faces.collect::<Vec<_>>().join("\n")
    };
    let mut all: Vec<String> = map.brushes.iter().map(brush).collect();
    all.extend(map.lights.iter().map(|light| {
        let line = None;
        format!("{:?}", map_api::Light { line, ..*light })
    }));
    let spawns = map.spawns.iter();
    all.extend(spawns.map(|spawn| format!("spawn {} {}", spawn.position, spawn.yaw)));
    all.sort();
    all.push(format!("{} {} {:?}", map.ambient, map.sky, map.backdrop));
    all.push(format!("{:?} {:?} {:?}", map.sun, map.movers, map.volumes));
    all.push(format!("{:?}", map.entities));
    all
}

#[test]
fn the_first_room_is_built_from_a_new_project_by_hand() {
    let project = Project::new("rebuild");
    let mut person = Person::new(&project, None, "mine/maps/start.map");
    person.click_on("Folder");
    person.write("mine");
    person.click_on("Who makes it");
    person.write("Ada");
    person.click_on("Create");
    (0..3).for_each(|_| person.wait());
    person.show_2d_views();
    clear(&mut person);

    for wanted in lines("box") {
        if value(wanted, "texture") == Some("tiles") {
            continue;
        }
        let [min, max] = bounds(wanted);
        let line = person.build([min, max], value(wanted, "texture").unwrap());
        if let Some(angle) = value(wanted, "turn") {
            person.turn(line, (min + max) / 2.0, angle);
        }
        if wanted.contains(" fit") {
            person.select(line, ABOVE, (min + max) / 2.0);
            person.take("Paint");
            person.click_on("Fit");
        }
    }

    person.place_instead("light", "player start");
    let old: Vec<_> = person
        .text()
        .lines()
        .filter(|l| kind(l) == Some("spawn"))
        .map(String::from)
        .collect();
    for wanted in lines("spawn") {
        let at = point(wanted, "at");
        let line = if at.z == 0.0 {
            person.place(ABOVE, at, at)
        } else {
            // From the front, it is as deep as the last one.
            let rough = Vec3::new(at.x, 3.0, 2.0);
            person.place(FRONT, rough, at)
        };
        person.turn(line, at, value(wanted, "facing").unwrap());
    }
    person.place_instead("player start", "light");
    for wanted in lines("light") {
        light(&mut person, wanted);
    }
    for old in old {
        let line = person.text().lines().position(|line| line == old).unwrap() + 1;
        person.select(line, ABOVE, point(&old, "at"));
        person.delete();
    }
    if let Some(folder) = pictures() {
        save(
            &picture(&mut person.editor),
            &format!("{folder}/rebuild.png"),
        );
    }

    let text = person.text();
    let [new, room] = [&text, ROOM].map(|text| everything(&parse(text.as_bytes()).unwrap()));
    for (new, room) in new.iter().zip(&room) {
        assert_eq!(new, room, "{text}");
    }
    assert_eq!(new.len(), room.len());
    play(&text);
}

/// Lets two players walk until each has seen the other move.
fn play(text: &str) {
    let load = |text: &str| (parse(text.as_bytes()).unwrap(), checksum(text.as_bytes()));
    let backend = physics_classic::BACKEND;
    let network = Network::default();
    let types = Default::default();
    let (mut server, address) =
        local_server(&network, backend, types, "mine", load(text), 2).unwrap();
    let mut players = [0, 1].map(|_| {
        let text = text.to_owned();
        let load_map = Box::new(move |_: &str| Ok(load(&text)));
        Session::new(Box::new(network.endpoint()), address, backend, load_map).unwrap()
    });
    let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
    let mut seen = Vec::new();
    for i in 1..=120 {
        let now = tick * i;
        network.advance(tick);
        server.update(now);
        for player in &mut players {
            // They look where their player start does.
            let yaw = player.map().map_or(0.0, |(_, [yaw, _])| yaw);
            let forward = if i > 60 { 127 } else { 0 };
            let command = Command {
                forward,
                yaw,
                ..Command::default()
            };
            player.update(now, command).unwrap();
        }
        if [60, 120].contains(&i) {
            seen.push([0, 1].map(|p| players[p].figures(now)[0].position));
        }
    }
    assert_eq!(server.player_count(), 2);
    for (before, after) in seen[0].iter().zip(seen[1]) {
        assert!(before.distance(after) > 0.5, "{seen:?}");
    }
}

#[test]
fn an_angle_is_dragged_in_one_change() {
    let block = "box min 1 1 0  max 2 2 1  texture crate  turn 12.34567  # a block";
    let text = format!(
        "isotope-map 1\nspawn at 0 0 0\nbox min -4 -3 -1  max 4 3 0  texture tiles\n{block}\n"
    );
    let mut project = Project::with_map("angle", &text);
    let mut person = Person::new(&project, Some("game"), "game/maps/test.map");
    person.click_on("View");
    person.click_on("2D views");
    person.take("Select");
    person.click(above([1.5, 1.5], false));
    person.click_on("More");
    let [x, y] = person.editor.place_of("Turned to °").unwrap();
    // Someone who only looks at it keeps all digits.
    person.click([x, y]);
    person.press(Key::Enter);
    assert_eq!(person.text(), text);
    person.point([x, y]);
    person.button(MouseButton::Left, true);
    person.point([x + 30.0, y]);
    person.point([x + 60.0, y]);
    assert_eq!(person.text(), text, "while the button is held");
    person.button(MouseButton::Left, false);
    (0..2).for_each(|_| person.wait());
    let new = person.text();
    let angle = new
        .lines()
        .last()
        .and_then(|line| value(line, "turn"))
        .unwrap();
    assert_eq!(new, text.replace("12.34567", angle));
    let angle: f32 = angle.parse().unwrap();
    assert!((50.0..90.0).contains(&angle), "{angle}");
    let which = serde_json::json!({ "folder": "game", "map": "maps/test.map" });
    project.run("undo-map", which);
    assert_eq!(project.map(), text);
    if let Some(folder) = pictures() {
        save(&picture(&mut person.editor), &format!("{folder}/angle.png"));
    }
    // A number that was only written counts too once the list closes.
    person.click([x, y]);
    person.key(Key::Control, true);
    person.send([Event::Shortcut('A')]);
    person.key(Key::Control, false);
    person.write("33");
    person.click_on("More");
    person.wait();
    assert_eq!(person.text(), text.replace("12.34567", "33"));
    assert!(person.editor.place_of("Turned to °").is_err());
}

/// The same map as someone could have written it, with the line ends of Windows.
fn untidy(text: &str) -> String {
    let lines = text.lines().enumerate().map(|(i, line)| match i % 4 {
        0 => format!("{line}  \t"),
        1 => format!("\t  {line} # caf\u{e9}:  min 1 2 3"),
        2 => format!("   \r\n{line}"),
        _ => format!("{line}\r\n#x\r\n"),
    });
    lines.collect::<Vec<_>>().join("\r\n")
}

#[test]
fn a_map_that_was_only_looked_at_stays_as_it_is() {
    for (name, text) in [("starter", STARTER), ("room", ROOM), ("mixed", MIXED)] {
        println!("{name}");
        let text = untidy(text);
        let project = Project::with_map("look", &text);
        look_at(&project, &text);
        assert!(project.map() == text, "changed when the window closed");
    }
}

fn look_at(project: &Project, text: &str) {
    let mut person = Person::new(project, Some("game"), "game/maps/test.map");
    person.click_on("View");
    person.click_on("2D views");
    // In the 3D view.
    person.point([500.0, 250.0]);
    person.button(MouseButton::Right, true);
    person.key(Key::Letter('W'), true);
    person.send([Event::MouseMoved { dx: 40.0, dy: 60.0 }]);
    person.key(Key::Letter('W'), false);
    person.button(MouseButton::Right, false);
    let places = [[500.0, 250.0], [1000.0, 250.0]];
    let mut has_selected = false;
    for tool in ["Select", "Box", "Cut", "Corners", "Paint", "Place"] {
        person.take(tool);
        for [x, y] in places {
            person.point([x + 9.0, y + 9.0]);
            match tool {
                "Place" => {}
                // Otherwise it would paint.
                "Paint" => {
                    person.key(Key::Shift, true);
                    person.click([x, y]);
                    person.key(Key::Shift, false);
                }
                _ => person.click([x, y]),
            }
            has_selected |= person.editor.place_of("Copy").is_ok();
        }
    }
    assert!(has_selected, "nothing was selected");
    assert!(person.text() == text, "changed by looking at it");

    person.click(places[1]);
    assert_ne!(person.text(), text, "{:?}", person.editor.refused());
    person.key(Key::Control, true);
    person.send([Event::Shortcut('Z')]);
    person.key(Key::Control, false);
    assert!(person.text() == text, "changed after undo");
    person.send([Event::CloseRequested]);
}

#[test]
fn models_are_placed_by_clicks() {
    let text = "isotope-map 1\nambient 90 90 90\nspawn at 4 2 0  facing 90\n\
        box min 0 0 -1  max 8 8 0  texture tiles\nbox min 0 8 0  max 8 9 4  texture tiles\n";
    let mut project = Project::with_map("place-models", text);
    let folder = project.workspace.join("game/models");
    fs::create_dir_all(&folder).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(folder.join("drum.glb"), drum).unwrap();
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    registry.slot::<ChosenModel>().set("drum");
    let mut person = Person::with(registry, &project, Some("game"), "game/maps/test.map");
    person.take("Model");
    // In the 3D view.
    let floor = [640.0, 590.0];
    let start = Instant::now();
    // A click does nothing until the model has been read, which happens beside the window.
    while person.text() == text {
        assert!(start.elapsed() < LATE, "{:?}", person.editor.refused());
        person.click(floor);
        person.wait();
    }
    person.has_changed = true;
    let first = format!("{text}model drum  at 4 5.75 0\n");
    assert_eq!(person.text(), first);
    let clicks = [
        // Its radius away from the wall.
        ([640.0, 300.0], "model drum  at 4 7.698 2.25"),
        // On top of the first one.
        ([640.0, 470.0], "model drum  at 4 5.5 0.89"),
    ];
    let place = |person: &mut Person, at, expected| {
        let line = person.added(|person| person.click(at));
        if let Some(folder) = pictures() {
            let file = format!("{folder}/models-{line}.png");
            save(&picture(&mut person.editor), &file);
        }
        assert_eq!(person.text().lines().nth(line - 1), Some(expected));
    };
    for (at, expected) in clicks {
        place(&mut person, at, expected);
    }
    person.click_on("Left 45°");
    person.click_on("View");
    person.click_on("2D views");
    // As high as the last one, and then as deep.
    let seen = above([-1.0, 0.0], true);
    place(&mut person, seen, "model drum  at 2.5 4.75 0.89  turn 45");
    let seen = front([-1.0, 0.0]);
    place(&mut person, seen, "model drum  at 2.75 4.75 1.75  turn 45");

    let which = serde_json::json!({ "folder": "game", "map": "maps/test.map" });
    (0..5).for_each(|_| drop(project.run("undo-map", which.clone())));
    assert_eq!(project.map(), text);
}
