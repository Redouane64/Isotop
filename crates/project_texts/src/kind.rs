// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use editor_api::Icon;
use editor_api::egui::Color32;

/// What a file of the project is for. People can make a new one of each.
pub struct Kind {
    pub name: &'static str,
    /// What the panel calls the folder with its files.
    pub title: &'static str,
    /// Where its files are. Empty if there is only one, next to `isotope.toml`.
    pub folder: &'static str,
    pub icon: Icon,
    pub color: Color32,
    /// What its files do, in the tooltips.
    pub about: &'static str,
    /// What the name of its file is, for people who write it.
    pub hint: &'static str,
    beginning: Beginning,
}

/// What a new file says.
enum Beginning {
    /// How a script begins depends on its language.
    Script,
    /// `{name}` stands for the name of the file.
    Text(&'static str),
}
use Beginning::{Script, Text};

const NAME: &str = "The name of the file, without its ending";

/// In the order of the panel.
pub const KINDS: [Kind; 9] = [
    Kind {
        name: "Script",
        title: "Scripts",
        folder: "scripts",
        icon: Icon::Script,
        color: Color32::from_rgb(124, 186, 240),
        about: "A script: what the entities of a type do",
        hint: "The name of the file, and of the type that entities get",
        beginning: Script,
    },
    Kind {
        name: "Item script",
        title: "Item scripts",
        folder: "item-scripts",
        icon: Icon::Backpack,
        color: Color32::from_rgb(224, 168, 120),
        about: "An item script: what an item does while a player holds it",
        hint: "The name of the item, in small letters",
        beginning: Script,
    },
    Kind {
        name: "View script",
        title: "View scripts",
        folder: "view-scripts",
        icon: Icon::Monitor,
        color: Color32::from_rgb(112, 200, 186),
        about: "A view script: what each player sees on the screen",
        hint: NAME,
        beginning: Script,
    },
    Kind {
        name: "Menu",
        title: "Menus",
        folder: "menus",
        icon: Icon::Menu,
        color: Color32::from_rgb(200, 156, 224),
        about: "A menu with its buttons and texts",
        hint: NAME,
        beginning: Text(
            "[[panels]]\n\n[[panels.parts]]\nkind = \"button\"\ntext = \"Go on\"\n\
             does = \"close\"\n",
        ),
    },
    Kind {
        name: "Controls",
        title: "Controls",
        folder: "controls",
        icon: Icon::Controller,
        color: Color32::from_rgb(160, 200, 130),
        about: "Controls: which keys do what",
        hint: NAME,
        beginning: Text(
            "forward = { keys = [\"W\"], does = \"forward\" }\n\
             back = { keys = [\"S\"], does = \"back\" }\n\
             left = { keys = [\"A\"], does = \"left\" }\n\
             right = { keys = [\"D\"], does = \"right\" }\n",
        ),
    },
    Kind {
        name: "Material",
        title: "Materials",
        folder: "materials",
        icon: Icon::Palette,
        color: Color32::from_rgb(232, 146, 160),
        about: "A material: how a surface looks",
        hint: NAME,
        beginning: Text("texture = \"concrete\"\n"),
    },
    Kind {
        name: "Surface",
        title: "Surfaces",
        folder: "surfaces",
        icon: Icon::Sound,
        color: Color32::from_rgb(190, 176, 150),
        about: "A surface: which other sounds play on what is made of it, such as steps",
        hint: "What materials call it in their line surface, such as metal",
        beginning: Text("[sounds]\n"),
    },
    Kind {
        name: "Translation",
        title: "Translations",
        folder: "texts",
        icon: Icon::Languages,
        color: Color32::from_rgb(214, 200, 120),
        about: "A translation: the texts of the game in another language",
        hint: "The short name of the language, such as de",
        beginning: Text("name = \"{name}\"\n\n[texts]\n"),
    },
    Kind {
        name: "Player settings",
        title: "Player settings",
        folder: "",
        icon: Icon::Settings,
        color: Color32::from_rgb(170, 180, 190),
        about: "What players can choose in the settings of the game",
        hint: "A project has only one such file, settings.toml",
        beginning: Text("[subtitles]\nlabel = \"Subtitles\"\nusual = true\n"),
    },
];

/// The file of the last kind.
pub const SETTINGS: &str = "settings.toml";

impl Kind {
    pub fn needs_name(&self) -> bool {
        !self.folder.is_empty()
    }

    /// The file that gets this name, and its first text: one for each scripting language, if
    /// it is a script. Those come from `scripts`, which gets the folder and the name.
    pub fn new_files(
        &self,
        name: &str,
        scripts: impl FnOnce(&str, &str) -> Vec<(String, String)>,
    ) -> Vec<(String, String)> {
        let name = name.trim();
        match &self.beginning {
            Script => scripts(self.folder, name),
            Text(text) => {
                let file = match self.folder {
                    "" => SETTINGS.into(),
                    folder => {
                        let name = name.strip_suffix(".toml").unwrap_or(name);
                        format!("{folder}/{name}.toml")
                    }
                };
                vec![(file, text.replace("{name}", name))]
            }
        }
    }
}
