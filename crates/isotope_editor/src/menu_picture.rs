// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shows the menus of a project as the game draws them, and saves pictures of them.

use std::sync::Arc;
use std::time::Duration;

use assets::Assets;
use commands::{Command, Context, Error};
use content::Maps;
use controls::PlayerControls;
use game_client::scene::camera;
use game_client::screens::{Known, Screens};
use glam::Vec3;
use menus::{Button, Did, Heard, Save, Server, State};
use modules::Registry;
use platform_api::{Event, Key};
use project::ShortName;
use render_api::{Frame, Image, Renderer, Renderers, Target};
use requests::Request;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use settings::{Settings, Value, name};
use texts::Translation;
use ui::Ui;
use world::{Channel, HeardText, PlayerName, TalkText};

use crate::command_line::wrong;
use crate::maps::load_parts;
use crate::screenshot::{
    MENU_FRAMES, check_output, encode, open as open_renderer, save, ui_of, usual_size,
};

/// When the last of the example messages came.
const EXAMPLE_TIME: Duration = Duration::from_secs(3600);
/// What is behind the menu, instead of a game.
const BEHIND: [f32; 3] = [0.12, 0.16, 0.2];

pub fn commands() -> [Command; 1] {
    [Command::changes_project(
        "screenshot-menu",
        "Shows a picture of a menu, and saves it as a new PNG file if asked, as the game shows it, with example saved \
         games, servers and messages, and the settings and keys that the game chose. Needs no graphics card.",
        screenshot_menu,
    )]
}

#[derive(Deserialize, JsonSchema)]
struct ScreenshotMenu {
    /// Name of the project's folder.
    folder: String,
    /// The menu: main is the file menus/main.toml.
    menu: String,
    /// The new file, such as my-game/menu.png. Never replaces one, and makes the folders
    /// inside the project that are missing. Unless given, no file is saved, for callers
    /// that get the picture with the answer, as agents do.
    #[serde(default)]
    output: Option<String>,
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
    /// given, only if isotope.toml names it as a pause_menu. If false, there are no
    /// messages either, as before anyone wrote something.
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
    /// The new file, if one was asked for.
    output: Option<String>,
    /// Whether the menu was drawn as if a game ran behind it.
    playing: bool,
    /// The renderer that drew it.
    renderer: String,
}

fn screenshot_menu(context: &mut Context, input: ScreenshotMenu) -> Result<Saved, Error> {
    check_output(context, "output", input.output.as_deref())?;
    let Drawn {
        image,
        is_playing,
        renderer,
    } = draw(
        context,
        Wanted {
            folder: &input.folder,
            menu: Some(&input.menu),
            size: input.size,
            playing: input.playing,
            language: input.language,
            renderer: input.renderer,
        },
        input.focus,
    )?;
    let bytes = encode(&image).map_err(Error::failed)?;
    save(context, vec![(String::new(), input.output.clone(), bytes)])?;
    Ok(Saved {
        output: input.output,
        playing: is_playing,
        renderer: renderer.into(),
    })
}

/// What to draw, as in the input of the command, except that the menu is the `start_menu`
/// unless given.
pub struct Wanted<'a> {
    pub folder: &'a str,
    pub menu: Option<&'a str>,
    pub size: [u32; 2],
    pub playing: Option<bool>,
    pub language: Option<String>,
    pub renderer: Option<String>,
}

pub struct Drawn {
    pub image: Image,
    is_playing: bool,
    renderer: &'static str,
}

pub fn draw(context: &Context, input: Wanted, focus: usize) -> Result<Drawn, Error> {
    let mut stage = open(context, input)?.stage;
    Ok(Drawn {
        image: stage.take(focus)?,
        is_playing: stage.around.is_playing,
        renderer: stage.renderer.info().backend,
    })
}

/// A menu on the screen, and what belongs to its project.
pub struct Opened {
    pub stage: Stage,
    pub maps: Maps,
    pub registry: Registry,
}

pub fn open(context: &Context, input: Wanted) -> Result<Opened, Error> {
    let folder = input.folder;
    let (maps, mut registry) = load_parts(context, Some(folder))?;
    let Some(project) = &maps.project else {
        return Err(Error::failed("there is no project"));
    };
    let in_folder = |error: project::Error| error.inside(folder);
    let (menus, broken) = menus::load(Some(project));
    let start_menu = project.settings.start_menu.as_ref();
    let Some(menu) = input.menu.or(start_menu.map(|name| &**name)) else {
        let expected = "the name of a menu, because isotope.toml has no start_menu";
        return Err(wrong("menu", expected, "nothing"));
    };
    let name = find(menus.keys(), broken, folder, "menu", menu)?;
    // Those that the menu shows, or it would seem empty.
    let channels: Vec<Channel> = menus[&*name].channels().cloned().collect();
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
    let renderer = open_renderer(&renderers, input.renderer, target)?;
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
    if !is_playing {
        // It is behind all others until a game starts.
        screens.show_only(start_menu, true);
    }
    screens.handle(&Request::Open(name));
    let stage = Stage {
        renderer,
        ui: ui_of(&assets),
        screens,
        assets,
        size: input.size,
        around: Around {
            is_playing,
            heard: match input.playing {
                Some(false) => Vec::new(),
                _ => example_messages(&channels),
            },
            translation: texts.translation(&settings.language()),
            settings,
            controls: PlayerControls::new(controls, controls_name, None),
        },
    };
    Ok(Opened {
        stage,
        maps,
        registry,
    })
}

/// The name of a menu that works. `names` are those of the menus that do, `broken` is what
/// is wrong with the others, and `field` is the input that holds `menu`.
pub fn find<'a>(
    names: impl Iterator<Item = &'a String>,
    broken: Vec<project::Error>,
    folder: &str,
    field: &str,
    menu: &str,
) -> Result<ShortName, Error> {
    let file = format!("menus/{menu}.toml");
    if let Some(broken) = broken.into_iter().find(|error| error.file == file) {
        return Err(broken.inside(folder).into());
    }
    let known: Vec<&str> = names.map(|name| &**name).collect();
    let name = ShortName::new(menu).filter(|name| known.contains(&&**name));
    name.ok_or_else(|| {
        let expected = match known.is_empty() {
            true => "a menu, and the project has none".into(),
            false => format!("one of the menus {}", known.join(", ")),
        };
        wrong(field, &expected, &format!("{menu:?}"))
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

/// Two people and the game, in turn on each of the channels, one a minute.
fn example_messages(channels: &[Channel]) -> Vec<HeardText> {
    const TEXTS: [(u32, &str, &str); 9] = [
        (1, "Anna", "Hello! Is this the right way?"),
        (2, "Ben", "I think so."),
        (0, "", "The door is open."),
        (
            3,
            "ليلى",
            "مرحبا، أنا في الطريق. انتظروني قليلا عند الباب من فضلكم.",
        ),
        (
            1,
            "Anna",
            "There is a long way around the house, past the garden and the old well, and a \
             short one through the cellar, but for that one of us needs a lamp.",
        ),
        (2, "Ben", "I have one."),
        (1, "Anna", "Then let's take the short way."),
        (3, "ليلى", "حسنا"),
        (0, "", "Ben has found the key."),
    ];
    let message = |(i, (number, name, text)): (usize, (u32, &str, &str))| {
        let channel = i.checked_rem(channels.len()).map(|i| channels[i].clone());
        Some(HeardText {
            from: PlayerName::new(name).map(|name| (number, name)),
            channel: channel.unwrap_or_default(),
            text: TalkText::new(text)?,
            at: EXAMPLE_TIME - Duration::from_secs(60 * (TEXTS.len() - 1 - i) as u64),
        })
    };
    (TEXTS.into_iter().enumerate())
        .filter_map(message)
        .collect()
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

/// Draws menus with nothing behind them.
pub struct Stage {
    renderer: Box<dyn Renderer>,
    pub ui: Ui,
    pub screens: Screens,
    pub assets: Assets,
    size: [u32; 2],
    pub around: Around,
}

/// What menus show of the program around them.
pub struct Around {
    pub is_playing: bool,
    heard: Vec<HeardText>,
    translation: Arc<Translation>,
    settings: Settings,
    controls: PlayerControls,
}

impl Around {
    fn known(&self) -> Known<'_> {
        Known {
            state: State {
                is_playing: self.is_playing,
                is_alone: self.is_playing,
            },
            loading: 0.6,
            settings: &self.settings,
            controls: &self.controls,
            translation: &self.translation,
            players: &[],
            heard: Heard {
                texts: &self.heard,
                now: EXAMPLE_TIME,
                ..Heard::default()
            },
        }
    }
}

impl Stage {
    fn take(&mut self, focus: usize) -> Result<Image, Error> {
        self.settle()?;
        let first = self.ui.focus().map(String::from);
        for passed in 1..focus {
            self.press(Key::Tab)?;
            // It starts again after the last one, and a menu may have none at all.
            if self.ui.focus() == first.as_deref() {
                let most = if first.is_some() { passed } else { 0 };
                let expected = format!("at most {most}, because no more can be chosen");
                return Err(wrong("focus", &expected, &focus.to_string()));
            }
        }
        self.settle()?;
        self.renderer.capture().map_err(Error::failed)
    }

    /// Draws until everything is where it stays.
    pub fn settle(&mut self) -> Result<(), Error> {
        for _ in 0..MENU_FRAMES {
            self.frame()?;
        }
        Ok(())
    }

    /// Returns what this did in the menu.
    pub fn press(&mut self, key: Key) -> Result<Vec<Did>, Error> {
        for pressed in [true, false] {
            let event = Event::Key { key, pressed };
            self.screens.event(&mut self.ui, &event);
        }
        self.frame()
    }

    pub fn buttons(&self) -> Vec<Button> {
        self.screens.buttons(self.around.known())
    }

    fn frame(&mut self) -> Result<Vec<Did>, Error> {
        let screen = self.ui.begin(self.size, 1.0);
        let known = self.around.known();
        let (ui, assets, renderer) = (&mut self.ui, &self.assets, self.renderer.as_mut());
        let did = (self.screens).draw(ui, screen, renderer, assets, known, Duration::ZERO);
        let did = did.map_err(Error::failed)?;
        let overlay = self.ui.finish(renderer).map_err(Error::failed)?;
        let frame = Frame {
            camera: camera(Vec3::ZERO, 0.0, 0.0),
            area: None,
            clear: BEHIND,
            sky: None,
            fog: None,
            draws: &[],
            sprites: &[],
            overlay,
            lights: &[],
        };
        renderer.render(&frame).map_err(Error::failed)?;
        self.screens.end_frame(&mut self.ui);
        Ok(did)
    }
}
