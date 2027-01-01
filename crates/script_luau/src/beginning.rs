// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a new script says at first. Each one works, and shows how to go on.

const SCRIPT: &str = r#"-- Put one into the map with the tool Place, or with these two lines:
--
--     entity NAME  name my-NAME
--     box min 0 0 0  max 1 1 1  texture concrete  entity my-NAME
entity_type("NAME", "Moves away when a player uses it")
needs_shapes()
property("way", vector.create(0, 0, 2), "Where it goes, in metres")
means("way", "way")

-- A player pressed the use key in front of it.
function used(self)
	move_to(self, get(self, "way"), 2)
end
"#;

const ITEM: &str = r#"-- Runs while a player holds the item that has the name of this file.

state("uses", 0) -- How often the player has used it.

-- Runs 60 times a second. `now` counts these steps.
function step(now)
	-- A file in the folder controls gives the action `fire` its key.
	if pressed("fire") then
		set("uses", get("uses") + 1)
		-- Scripts of the map hear this with the function `told`.
		tell("used", get("uses"))
	end
end
"#;

const VIEW: &str = r#"-- Runs in the game of each player, and shows something on their screen.

-- Runs 60 times a second. Draw everything each time.
function draw()
	local speed = vector.magnitude(own_speed())
	draw_text("bottom left", string.format("%.1f m/s", speed), 0, 0, 16)
end
"#;

pub fn beginning(folder: &str, name: &str) -> Option<String> {
    Some(match folder {
        "scripts" => SCRIPT.replace("NAME", &type_name(name)),
        "item-scripts" => ITEM.into(),
        "view-scripts" => VIEW.into(),
        _ => return None,
    })
}

/// A file can have more letters in its name than a type of entities can.
fn type_name(file: &str) -> String {
    const MAX: usize = 64;
    let letter = |c: char| match c.to_ascii_lowercase() {
        c @ ('a'..='z' | '0'..='9') => c,
        _ => '_',
    };
    let name: String = file.chars().map(letter).take(MAX).collect();
    let name = name.trim_start_matches(|c: char| !c.is_ascii_lowercase());
    match name {
        "" => "thing".into(),
        name => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_name_gives_a_type_name() {
        for (file, name) in [
            ("rack", "rack"),
            ("Big Door-2", "big_door_2"),
            ("2nd \"]\n", "nd____"),
            ("\u{e4}\u{f6}", "thing"),
        ] {
            assert_eq!(type_name(file), name);
        }
        assert_eq!(type_name(&"a".repeat(99)).len(), 64);
        assert_eq!(beginning("menus", "a"), None);
    }
}
