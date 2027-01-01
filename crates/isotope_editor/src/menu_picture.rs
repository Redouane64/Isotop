// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saves pictures of the menus of a project, drawn as the game draws them.

use std::sync::Arc;
use std::time::Duration;

use assets::Assets;
use commands::{Command, Context, Error, Pictures};
use controls::PlayerControls;
use game_client::scene::camera;
use game_client::screens::{Known, Screens};
use glam::Vec3;
use menus::{Save, Server, State};
use platform_api::{Event, Key};
use project::{NewFile, ShortName, Workspace};
use render_api::{Frame, Image, Renderer, Renderers, Target};
use requests::Request;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use settings::{Settings, Value, name};
use texts::Translation;
use ui::Ui;

use crate::command_line::wrong;
use crate::maps::load_parts;
use crate::screenshot::{encode, open, ui_of, usual_size};

/// Of the menu, before the picture is taken, so that it can scroll to the focus.
const FRAMES: usize = 3;
/// What is behind the menu, instead of a game.
const BEHIND: [f32; 3] = [0.12, 0.16, 0.2];

pub fn commands() -> [Command; 1] {
    [Command::changes_project(
        "screenshot-menu",
        "Saves a picture of a menu as a new PNG file, as the game shows it, with example saved \
         games and servers, and the settings and keys that the game chose. Needs no graphics card.",
        screenshot_menu,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ScreenshotMenu {
    /// Name of the project's folder.
    folder: String,
    /// The menu: main is the file menus/main.toml.
    menu: String,
    /// The new file, such as my-game/menu.png. Never replaces one.
    output: String,
    /// Width and height in pixels. 1280 and 720 unless given.
    #[serde(default = "usual_size")]
    #[schemars(inner(range(min = 100, max = 4096)))]
    size: [u32; 2],
    /// Which of the things that people can choose has the focus, in the order that the
    /// Tab key takes. The first unless given.
    #[serde(default = "first")]
    #[schemars(range(min = 1, max = 1000))]
    focus: usize,
    /// Whether a game runs behind the menu, for parts that are only there then. Unless
    /// given, only if isotope.toml names it as a pause_menu.
    #[serde(default)]
    playing: Option<bool>,
    /// Shows texts in this language of the project, such as de, or as they are
    /// written unless given.
    #[serde(default)]
    language: Option<String>,
    /// The only renderer to use, such as soft, which needs no graphics card. The one in
    /// machine.toml unless given, or else the first that works.
    #[serde(default)]
    renderer: Option<String>,
}

fn first() -> usize {
    1
}

#[derive(Serialize, JsonSchema)]
struct Saved {
    /// The new file.
    output: String,
    /// Whether the menu was drawn as if a game ran behind it.
    playing: bool,
    /// The renderer that drew it.
    renderer: String,
}

fn screenshot_menu(context: &mut Context, input: ScreenshotMenu) -> Result<Saved, Error> {
    if !input.output.ends_with(".png") {
        let expected = "a file name that ends in .png";
        return Err(wrong("output", expected, "another name"));
    }
    let Drawn {
        image,
        is_playing,
        renderer,
    } = draw(
        context,
        Wanted {
            folder: &input.folder,
            menu: &input.menu,
            size: input.size,
            focus: input.focus,
            playing: input.playing,
            language: input.language,
            renderer: input.renderer,
        },
    )?;
    let bytes = encode(&image).map_err(Error::failed)?;
    let file = NewFile {
        input: "output".into(),
        path: input.output.clone(),
        bytes,
    };
    context
        .get::<Workspace>()?
        .write_new(std::slice::from_ref(&file))?;
    if let Ok(shown) = context.get::<Pictures>() {
        shown.add(file.path, file.bytes);
    }
    Ok(Saved {
        output: input.output,
        playing: is_playing,
        renderer: renderer.into(),
    })
}

/// What to draw, as in the input of the command.
pub struct Wanted<'a> {
    pub folder: &'a str,
    pub menu: &'a str,
    pub size: [u32; 2],
    pub focus: usize,
    pub playing: Option<bool>,
    pub language: Option<String>,
    pub renderer: Option<String>,
}

pub struct Drawn {
    pub image: Image,
    is_playing: bool,
    renderer: &'static str,
}

pub fn draw(context: &Context, input: Wanted) -> Result<Drawn, Error> {
    let folder = input.folder;
    let (maps, mut registry) = load_parts(context, Some(folder))?;
    let Some(project) = &maps.project else {
        return Err(Error::failed("there is no project"));
    };
    let in_folder = |error: project::Error| error.inside(folder);
    let (menus, broken) = menus::load(Some(project));
    let file = format!("menus/{}.toml", input.menu);
    if let Some(broken) = broken.into_iter().find(|error| error.file == file) {
        return Err(in_folder(broken).into());
    }
    let name = ShortName::new(input.menu).filter(|name| menus.contains_key(&**name));
    let Some(name) = name else {
        let known: Vec<&str> = menus.keys().map(|name| &**name).collect();
        let expected = match known.is_empty() {
            true => "a menu, and the project has none".into(),
            false => format!("one of the menus {}", known.join(", ")),
        };
        return Err(wrong("menu", &expected, &format!("{:?}", input.menu)));
    };
    let renderers: Renderers = registry.take().map_err(Error::failed)?;
    let mut settings = Settings::open(None, Some(project)).map_err(in_folder)?;
    settings.offer_renderers(renderers.0.iter().map(|renderer| renderer.name));
    let (texts, _) = texts::load(Some(project), None);
    settings.offer_languages(&texts);
    if let Some(language) = input.language {
        let chosen = settings.set(name::LANGUAGE, Value::Text(language.clone()));
        if chosen.is_err() {
            let languages: Vec<_> = texts.languages().map(|(code, _)| code).collect();
            return Err(wrong("language", &languages.join(" or "), &language));
        }
    }
    let (controls_name, controls, broken) = controls::load(Some(project), Some(maps.start()));
    if let Some(broken) = broken {
        return Err(in_folder(broken).into());
    }

    let [width, height] = input.size;
    let target = Target::Offscreen { width, height };
    let mut renderer = open(&renderers, input.renderer, target)?;
    let is_playing = input.playing.unwrap_or_else(|| {
        let mut maps = project.settings.all_play();
        maps.any(|play| play.pause_menu.as_ref() == Some(&name))
    });
    let assets = maps.assets(registry.take().unwrap_or_default());
    let mut screens = Screens::new(Box::new(move || menus.clone()));
    screens.set_servers(example_servers(&project.settings.name, maps.start()));
    let saves = examples(maps.start());
    let names: Vec<_> = saves.iter().map(|save| save.name.clone()).collect();
    screens.set_saves(saves);
    for name in names {
        screens.set_save_picture(name, example_picture());
    }
    screens.handle(&Request::Open(name));
    let mut picture = Picture {
        renderer: renderer.as_mut(),
        ui: ui_of(&assets),
        screens,
        assets,
        size: input.size,
        is_playing,
        translation: texts.translation(&settings.language()),
        settings,
        controls: PlayerControls::new(controls, controls_name, None),
    };
    let image = picture.take(input.focus)?;
    Ok(Drawn {
        image,
        is_playing,
        renderer: renderer.info().backend,
    })
}

fn examples(map: &str) -> Vec<Save> {
    let save = |i: u32| {
        Some(Save {
            name: ShortName::new(&format!("example-{i}"))?,
            label: format!("Example {i}"),
            time: format!("2026-01-0{} 18:30", 4 - i).into(),
            map: map.into(),
            picture: None,
        })
    };
    (1..=3).filter_map(save).collect()
}

/// One of each sort. Nobody has these addresses, which are for documentation.
fn example_servers(game: &str, map: &str) -> Vec<Server> {
    let server = |number: u8, name: &str, players: u8| Server {
        address: format!("192.0.2.{number}:27500"),
        name: name.into(),
        game: game.into(),
        map: map.into(),
        players: Some([players, 16]),
        delay: Some(Duration::from_millis(u64::from(number) * 3)),
        state: "".into(),
        can_join: true,
        is_favorite: false,
        is_recent: false,
        is_nearby: false,
        is_same_game: true,
    };
    vec![
        Server {
            is_favorite: true,
            ..server(17, "Friday evening", 3)
        },
        Server {
            is_recent: true,
            players: None,
            delay: None,
            state: "No answer".into(),
            game: String::new(),
            map: String::new(),
            ..server(23, "", 0)
        },
        Server {
            is_nearby: true,
            ..server(4, "Example server", 12)
        },
        Server {
            is_nearby: true,
            is_same_game: false,
            game: "Another game".into(),
            ..server(5, "Another game", 1)
        },
    ]
}

/// From dark to light, so that people see its edges.
fn example_picture() -> Image {
    let (width, height) = (160, 90);
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x + y) as u8 / 2 + 60));
    Image {
        width,
        height,
        rgba: pixels
            .flat_map(|light| [light, light, light, 255])
            .collect(),
    }
}

struct Picture<'a> {
    renderer: &'a mut dyn Renderer,
    ui: Ui,
    screens: Screens,
    assets: Assets,
    size: [u32; 2],
    is_playing: bool,
    translation: Arc<Translation>,
    settings: Settings,
    controls: PlayerControls,
}

impl Picture<'_> {
    fn take(&mut self, focus: usize) -> Result<Image, Error> {
        for _ in 0..FRAMES {
            self.frame()?;
        }
        let first = self.ui.focus().map(String::from);
        for passed in 1..focus {
            for pressed in [true, false] {
                let key = Key::Tab;
                self.ui.event(&Event::Key { key, pressed });
            }
            self.frame()?;
            // It starts again after the last one, and a menu may have none at all.
            if self.ui.focus() == first.as_deref() {
                let most = if first.is_some() { passed } else { 0 };
                let expected = format!("at most {most}, because no more can be chosen");
                return Err(wrong("focus", &expected, &focus.to_string()));
            }
        }
        for _ in 0..FRAMES {
            self.frame()?;
        }
        self.renderer.capture().map_err(Error::failed)
    }

    fn frame(&mut self) -> Result<(), Error> {
        let screen = self.ui.begin(self.size, 1.0);
        let known = Known {
            state: State {
                is_playing: self.is_playing,
                is_alone: self.is_playing,
            },
            loading: 0.6,
            settings: &self.settings,
            controls: &self.controls,
            translation: &self.translation,
            players: &[],
        };
        let (ui, assets) = (&mut self.ui, &self.assets);
        let drawn = (self.screens).draw(ui, screen, self.renderer, assets, known, Duration::ZERO);
        drawn.map_err(Error::failed)?;
        let overlay = self.ui.finish(self.renderer).map_err(Error::failed)?;
        let frame = Frame {
            camera: camera(Vec3::ZERO, 0.0, 0.0),
            area: None,
            clear: BEHIND,
            sky: None,
            fog: None,
            draws: &[],
            overlay,
            lights: &[],
        };
        self.renderer.render(&frame).map_err(Error::failed)?;
        self.screens.end_frame(&mut self.ui);
        Ok(())
    }
}
