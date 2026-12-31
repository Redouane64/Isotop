// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

/// What people can make a new file of. Scripts are not among them, because how one begins
/// depends on its language.
pub struct Kind {
    pub name: &'static str,
    /// Where its files are. Empty if there is only one, next to `isotope.toml`.
    folder: &'static str,
    /// What the name of its file is, for people who write it.
    pub hint: &'static str,
    /// What a new file says. `{name}` stands for its name.
    beginning: &'static str,
}

const TOML: &str = "The name of the file, without its ending";

pub const KINDS: [Kind; 6] = [
    Kind {
        name: "Menu",
        folder: "menus",
        hint: TOML,
        beginning: "[[panels]]\n\n[[panels.parts]]\nkind = \"button\"\ntext = \"Go on\"\n\
                    does = \"close\"\n",
    },
    Kind {
        name: "Controls",
        folder: "controls",
        hint: TOML,
        beginning: "forward = { keys = [\"W\"], does = \"forward\" }\n\
                    back = { keys = [\"S\"], does = \"back\" }\n\
                    left = { keys = [\"A\"], does = \"left\" }\n\
                    right = { keys = [\"D\"], does = \"right\" }\n",
    },
    Kind {
        name: "Settings",
        folder: "",
        hint: "A project has only one such file, settings.toml",
        beginning: "[subtitles]\nlabel = \"Subtitles\"\nusual = true\n",
    },
    Kind {
        name: "Translation",
        folder: "texts",
        hint: "The short name of the language, such as de",
        beginning: "name = \"{name}\"\n\n[texts]\n",
    },
    Kind {
        name: "Weapon",
        folder: "weapons",
        hint: TOML,
        beginning: "kind = \"bullets\"\nmodel = \"{name}\"\n",
    },
    Kind {
        name: "Material",
        folder: "materials",
        hint: TOML,
        beginning: "texture = \"concrete\"\n",
    },
];

impl Kind {
    pub fn needs_name(&self) -> bool {
        !self.folder.is_empty()
    }

    /// The file that gets this name, and its first text.
    pub fn new_file(&self, name: &str) -> (String, String) {
        let name = name.trim();
        let file = match self.folder {
            "" => "settings.toml".into(),
            folder => format!("{folder}/{name}.toml"),
        };
        (file, self.beginning.replace("{name}", name))
    }
}
