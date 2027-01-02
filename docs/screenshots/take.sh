#!/bin/sh
# Takes the pictures of this folder again. From the root of the repository:
#
#     sh docs/screenshots/take.sh
#
# Pictures that exist stay as they are, so first delete those that have to
# change. hidden-rooms.png, text.png, menu.png and
# those that begin with editor are made in other ways.
set -e

cargo build -p isotope_editor -p isotope_game --example screenshots --bin isotope-editor
cargo build -p model_reduce --example heavy_model
editor=$PWD/target/debug/isotope-editor
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
player=crates/model_reduce/tests/heavier/player.glb
target/debug/examples/heavy_model "$player" 4 "$work/heavy.glb"
cp -r examples/crossfire examples/game-modes examples/menus examples/showcase examples/last-train "$work"
target/debug/examples/screenshots examples/showcase examples/showcase examples/menus "$work"
# The other players are out of sight, and the crosshair is in front of a wall.
mkdir "$work/crosshair"
target/debug/examples/screenshots examples/crossfire examples/showcase examples/menus "$work/crosshair"
mv "$work/crosshair/multiplayer.png" "$work/crosshair.png"

cd "$work"
shot() { "$editor" screenshot --renderer gl "$@" >/dev/null; }
crossfire() { shot --folder crossfire "$@"; }
# The gate is open once the first moment has passed.
crossfire --output crossfire.png --position '[0, -10, 14]' --facing -90 --pitch 4 --moves '[{ "seconds": 0.3 }]'
crossfire --output crossfire-gate.png --position '[0, -36, 4.5]' --facing -90 --pitch 0
crossfire --output crossfire-vault.png --position '[-4.877, -10.65, 1.3]' --facing 90
crossfire --output crossfire-player.png --position '[-4.5, -6.2, 5.5]' --facing 153 --pitch -10 --moves '[{ "seconds": 0.3 }]'
showcase() { shot --folder showcase "$@"; }

shot --output room.png --position '[7.4, -1.6, 2.9]' --facing 168 --pitch -10
shot --output light.png --map lights
shot --output spotlights.png --map lights --position '[10, -3.2, 1.7]' --facing 35

# The player waits for the train, steps onto it, and rides along.
showcase --output showcase.png --position '[5, -2.6, 3.4]' --facing 25 --pitch -12 --moves '[
    { "seconds": 0.28, "forward": 1 },
    { "seconds": 10.6, "facing": 90 },
    { "seconds": 0.62, "forward": 1 },
    { "seconds": 4.5, "facing": 0 }
]' --also '[
    { "after": 4, "output": "train.png", "position": [14, -0.8, 2.5], "facing": 137, "pitch": -10 }
]'

showcase --output fence.png --position '[18.5, -4, 4.7]' --facing 140 --pitch -16
showcase --output water.png --position '[9.8, 3.2, 1.5]' --facing 152 --pitch -14 --time 2
showcase --output glow.png --position '[23.3, -3.6, 1.9]' --facing 42 --pitch 3

# The button is 1.5 metres from the eyes of the player.
shot --output use.png --map machines --position '[-4.6, -1.4, 2.1]' --facing 27 --pitch -9 --moves '[
    { "seconds": 0.42, "forward": 1, "facing": 14 },
    { "seconds": 0.5, "facing": 17, "pitch": -15 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.75 }
]'

shot --output use-hint.png --map machines --moves '[
    { "seconds": 0.42, "forward": 1, "facing": 14 },
    { "seconds": 0.5, "facing": 17, "pitch": -15 }
]'
shot --folder game-modes --output game-mode.png --map maps/hill.map --moves '[
    { "seconds": 1.36, "forward": 1 },
    { "seconds": 3.2, "facing": 60, "pitch": -4 }
]'

# Close to the door, which opens by itself.
showcase --output door-open.png --position '[17.2, -1.9, 1.75]' --facing 22 \
    --moves '[{ "seconds": 2.45, "forward": 1 }, { "seconds": 0.5 }]' \
    --also '[{ "after": 0, "output": "door.png", "position": [17.2, -1.9, 1.75], "facing": 22 }]'

showcase --output lift-up.png --position '[10.6, -1.2, 1.9]' --facing -38 --pitch 2 --moves '[
    { "seconds": 1.55, "forward": 1, "facing": -21 },
    { "seconds": 0.3, "facing": 0 },
    { "seconds": 2.2 }
]' --also '[
    { "after": 2, "output": "lift.png", "position": [10.6, -1.2, 1.9], "facing": -38, "pitch": 2 }
]'

# Into the pane.
showcase --output glass-broken.png --position '[3.5, 0.4, 1.75]' --facing -88 --pitch -3 --moves '[
    { "seconds": 0.2, "forward": 1 },
    { "seconds": 0.5, "forward": 1, "facing": -90 },
    { "seconds": 0.25, "forward": 0.5 }
]' --also '[
    { "after": 0, "output": "glass.png", "position": [3.5, 0.4, 1.75], "facing": -88, "pitch": -3 }
]'

# Takes the pistol in the armory, and shoots from the firing line at the crates of the range.
showcase --output breaking-crate.png --position '[27.6, -27.6, 1.8]' --facing 225 --pitch -10 \
    --start '{ "position": [23.6, -9.8, 1.7], "facing": 180, "pitch": -8 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.3 },
    { "to": [25.2, -13.2], "seconds": 4 },
    { "seconds": 0.4, "facing": -90, "pitch": -3 },
    { "seconds": 0.1, "actions": ["fire"] },
    { "seconds": 0.25 }
]'

lasttrain() { shot --folder last-train "$@"; }
lasttrain --output moving-light.png --position '[37.0, -15.6, 0.9]' --facing 47 --pitch -8
showcase --output placed-models.png --position '[32.8, -7.8, 1.5]' --facing 41 --pitch -10
showcase --output moving-models.png --position '[34.8, -8.1, 1.5]' --facing 33 --pitch 5 --time 0.25
showcase --output model-looks.png --position '[38.5, -9.0, 1.45]' --facing 80 --pitch -2
lasttrain --output flooded-tunnel.png --position '[15.5, -18.5, -3.2]' --facing 0 --pitch -3 --time 2
lasttrain --output water-above.png --position '[13, -18.5, 2.2]' --facing 0 --pitch -32 --time 2
lasttrain --output water-below.png --position '[8, -18.5, -2.6]' --facing 0 --pitch 8 --time 2
# The player turns the lamp of the dark room on.
lamp='"position": [31.6, -23.2, 2.3], "facing": -20, "pitch": -12'
showcase --output lamp-on.png --position '[31.6, -23.2, 2.3]' --facing -20 --pitch -12 \
    --start '{ "position": [38.9, -23.6, 1.7], "facing": 90, "pitch": -18 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.6 }
]' --also "[
    { \"after\": 1, \"output\": \"lamp-off.png\", $lamp }
]"
# The player opens the door of the annex from the armory, and steps aside.
showcase --output door-light.png --position '[25.6, -8.6, 1.8]' --facing 112 --pitch -10 \
    --start '{ "position": [24.8, -7.2, 1.7], "facing": 90 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 1, "forward": 1, "facing": 90 },
    { "seconds": 0.1, "use": true },
    { "to": [23.1, -6.1], "seconds": 2 },
    { "seconds": 0.5, "facing": 60 }
]'
# A few steps into the hall.
hall='[{ "seconds": 1.2, "forward": 1 }, { "seconds": 0.4 }]'
showcase --output third-person-follow.png --camera follow --pitch -6 --moves "$hall"
showcase --output third-person-shoulder.png --camera shoulder --pitch -6 --moves "$hall"
showcase --output players-walk.png --position '[7.2, -1.4, 1.4]' --facing 150 --pitch -7 \
    --moves '[{ "seconds": 0.95, "forward": 0.4 }]'
showcase --output players-crouch.png --position '[7.2, -1.4, 1.4]' --facing 150 --pitch -7 \
    --moves '[{ "seconds": 1.04, "forward": 1, "duck": true }]'
showcase --output hitboxes.png --show '["hitboxes"]' --position '[7.2, -1.4, 1.4]' --facing 150 --pitch -7 \
    --moves '[{ "seconds": 0.95, "forward": 0.4 }]'
# In the lab, between the teleporter and the square with half the gravity.
showcase --output debug-shapes.png --show '["collision", "hitboxes", "skeletons", "triggers"]' \
    --position '[35.9, -14.6, 2.8]' --facing -87 --pitch -22 --start '{ "position": [36.0, -20.6, 1.7], "facing": 90 }' \
    --moves '[{ "seconds": 0.35, "forward": 0.4 }]'
# Takes one of the small crates of the rail yard, and turns around with it.
lasttrain --output carrying.png --position '[3.9, 1.8, 1.6]' --facing 115 --pitch -3 \
    --start '{ "position": [2.2, 4.4, 1.7], "facing": 40, "pitch": -45 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.4 },
    { "seconds": 0.8, "facing": -20, "pitch": -5 }
]'
# Takes the wrench from its board in the armory, and turns around.
showcase --output held-item.png --position '[25.2, -9.4, 1.6]' --facing 157 --pitch -6 \
    --start '{ "position": [23.4, -8.4, 1.7], "facing": 180, "pitch": -5 }' --moves '[
    { "seconds": 0.3, "facing": 180, "pitch": -5 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.6 },
    { "seconds": 0.5, "facing": -10 }
]'
# Still running through the hall.
showcase --output view-script.png --moves '[
    { "seconds": 0.5 },
    { "seconds": 0.8, "forward": 1, "facing": -12 }
]'
# Takes a grenade in the armory, throws it from the way onto the range, and waits until it bursts.
showcase --output weapon.png --start '{ "position": [23.6, -12.5, 1.7], "facing": 180, "pitch": -8 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.3 },
    { "to": [23.2, -15], "seconds": 4 },
    { "seconds": 0.4, "facing": -80, "pitch": 5 },
    { "seconds": 0.1, "actions": ["fire"] },
    { "seconds": 3.14 }
]'
# A sprite around the lamp that turns, and two marks that the map places.
showcase --output sprites-and-marks.png --position '[36.6, -10.3, 1.9]' --facing 84 --pitch -12 --time 1
# Takes the shotgun in the armory, and shoots at the wall and the firing line of the range.
showcase --output marks.png --position '[25.3, -17.3, 1.5]' --facing 125 --pitch -12 \
    --start '{ "position": [23.6, -10.7, 1.7], "facing": 180, "pitch": -8 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.3 },
    { "to": [23.2, -15], "seconds": 4 },
    { "to": [25.6, -17.9], "seconds": 4 },
    { "seconds": 0.4, "facing": 142, "pitch": -5 },
    { "seconds": 0.1, "actions": ["fire"] },
    { "seconds": 1.5 },
    { "seconds": 0.3, "facing": 104, "pitch": -18 },
    { "seconds": 0.1, "actions": ["fire"] },
    { "seconds": 1 }
]'
# A light with a battery in the dark room.
showcase --output flashlight.png --start '{ "position": [37.8, -24, 1.7], "facing": 180 }' --moves '[
    { "seconds": 0.4 },
    { "seconds": 0.1, "actions": ["flashlight"] },
    { "seconds": 5 }
]'
# Halfway up the west ladder of the courtyard. Crossfire has a ladder that shows, and the
# default player.
crossfire --output ladder.png --position '[-8.9, -8.7, 2.3]' --facing -140 --pitch 0 \
    --start '{ "position": [-11.38, -9.9, 1.7], "facing": -90 }' --moves '[
    { "seconds": 0.4, "forward": 1, "facing": -90, "pitch": 20 },
    { "seconds": 0.3 }
]'

# The player stands across the edge of the reactor's base and looks down, and on the west
# ramp of Crossfire's courtyard and looks up. Showcase has no stairs or ramps.
showcase --output feet-stairs.png --position '[26.1, -3.4, 1.0]' --facing 90 --pitch -6 \
    --start '{ "position": [26.1, -0.7, 1.9], "facing": -90 }' --moves '[
    { "seconds": 1, "facing": -75, "pitch": -35 }
]'
crossfire --output feet-ramp.png --position '[-20.6, -16.9, 2.55]' --facing 170 --pitch -4 \
    --start '{ "position": [-22.9, -16.4, 3.9], "facing": -90 }' --moves '[
    { "seconds": 1, "facing": -60, "pitch": 40 }
]'

# The player takes the controls of the engine, and drives from the station round to the
# bend of the rail yard. The picture is from the walkway.
lasttrain --output curved-path.png --position '[-3, 14.3, 5.7]' --facing -78 --pitch -24 \
    --start '{ "position": [7.5, -34, 2.65], "facing": 0, "pitch": -80 }' --moves '[
    { "seconds": 0.8 },
    { "seconds": 0.1, "use": true },
    { "seconds": 24, "forward": 1, "pitch": 0 }
]'
# The player opens the grate on the walkway with the use key, and steps aside.
lasttrain --output swinging-door.png --position '[1.5, 16.3, 5.0]' --facing 127 --pitch -3 \
    --start '{ "position": [0.2, 17.0, 5.7], "facing": 95, "pitch": -40 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.6 },
    { "to": [4.5, 15.5], "seconds": 3 },
    { "seconds": 0.3 }
]'

# Limp bodies that look like the player, who throws them into the lab with the button on
# its east wall, from another place each time.
showcase --output ragdolls.png --position '[34.0, -17.6, 2.5]' --facing 48 --pitch -17 \
    --start '{ "position": [38.8, -13, 1.7], "facing": 0, "pitch": -18 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true }, { "seconds": 0.8 },
    { "to": [38.8, -12.3], "seconds": 2 }, { "seconds": 0.1, "facing": -32, "pitch": -18 }, { "seconds": 0.1, "use": true }, { "seconds": 0.8 },
    { "to": [38.8, -13.7], "seconds": 2 }, { "seconds": 0.1, "facing": 32, "pitch": -18 }, { "seconds": 0.1, "use": true }, { "seconds": 0.8 },
    { "to": [38.8, -12], "seconds": 2 }, { "seconds": 0.1, "facing": -42, "pitch": -15 }, { "seconds": 0.1, "use": true }, { "seconds": 0.8 },
    { "to": [38.8, -14], "seconds": 2 }, { "seconds": 0.1, "facing": 42, "pitch": -15 }, { "seconds": 0.1, "use": true }, { "seconds": 0.8 },
    { "to": [38.8, -13], "seconds": 2 }, { "seconds": 0.1, "facing": 0, "pitch": -18 }, { "seconds": 0.1, "use": true }, { "seconds": 0.8 },
    { "seconds": 5, "facing": 200, "pitch": -10 }
]'

# The player looks through the camera on the far wall of the range, from the screen on
# the firing line.
showcase --output wall-camera.png \
    --start '{ "position": [28.6, -12.7, 1.7], "facing": -90, "pitch": -10 }' --moves '[
    { "seconds": 0.3 }, { "seconds": 0.1, "use": true }, { "seconds": 0.6 }
]'

menu() { "$editor" screenshot-menu --renderer gl "$@" >/dev/null; }
menu --folder menus --menu main --output menu-main.png
menu --folder menus --menu controls --output menu-controls.png
menu --folder menus --menu servers --output menu-servers.png
menu --folder showcase --menu pause --output menu-pause.png

"$editor" create-project --folder my-game --author "Ada Lovelace" >/dev/null
shot --folder my-game --output new-project.png --position '[-4.6, -3.4, 2.2]' --facing 35 --pitch -8

"$editor" screenshot-model --folder showcase --model models/drum.glb --renderer gl \
    --output model.png >/dev/null
"$editor" screenshot-model --folder showcase --model models/plant.glb --renderer gl \
    --animation sway --at 0.25 --output skeleton.png >/dev/null
"$editor" screenshot-model --folder showcase --model models/player.glb --renderer gl \
    --animation idle --at 0 --facing 115 --pitch -4 --output player.png >/dev/null
"$editor" screenshot-model --folder showcase --model models/player.glb --renderer gl \
    --animation run --at 0.1 --facing 150 --pitch -4 --output player-run.png >/dev/null
"$editor" screenshot-model --folder showcase --model models/player.glb --renderer gl --hitboxes \
    --animation run --at 0.1 --facing 150 --pitch -4 --output hitboxes-run.png >/dev/null

# models/player.glb is a character without saying so.
"$editor" create-project --folder heavy --author "Ada Lovelace" >/dev/null
mkdir -p heavy/models
mv heavy.glb heavy/models
"$editor" reduce-model --folder heavy --model models/heavy.glb --output heavy/models/player.glb
for picture in before:heavy after:player; do
    "$editor" screenshot-model --folder heavy --model "models/${picture#*:}.glb" --renderer gl \
        --animation run --at 0.1 --facing 150 --pitch -4 --output "reduce-${picture%:*}.png" >/dev/null
done

for renderer in gl soft; do
    "$editor" screenshot --folder showcase --renderer $renderer --output renderer-$renderer.png \
        --position '[21, -1.4, 2.4]' --facing 158 --pitch -8 --time 1 >/dev/null
done

shot --output shape-edges.png --position '[1.34, 0.715, 3.976]' --facing 64.34 --pitch -8.19

# Last Train: the yard from the bridge, the train at the station, and the crane from the balcony.
shot --folder last-train --output last-train-yard.png --position '[0, -22, 2.2]' --facing 90 --pitch 2 --moves '[{"seconds":0.5}]'
shot --folder last-train --output last-train-train.png --position '[16, -27.5, 2.6]' --facing 200 --pitch -8 --moves '[{"seconds":0.5}]'
shot --folder last-train --output last-train-crane.png --position '[36, 21, 6.5]' --facing 150 --pitch -5 --moves '[{"seconds":0.5}]'

# The chat of the example for menus over a game of two: Ana wrote what lies in a box.
shot --folder menus --output chat-own.png --menu chat --players '[
    { "name": "Ana", "moves": [{ "seconds": 1, "say": "The gate is open." }, { "seconds": 2 },
        { "seconds": 1, "say": "Go on, I hold it." }, { "seconds": 1 }] },
    { "name": "Ben", "start": { "position": [3, 3, 1.6] }, "moves": [{ "seconds": 2 },
        { "seconds": 1, "say": "On my way!" }, { "seconds": 2 }] }
]'

# The water of the engine, in a project that has neither a picture nor a material for it.
"$editor" create-project --folder pool --author Isotope >/dev/null
cat >pool/maps/start.map <<'MAP'
isotope-map 1

# A pool in a room, with the water of the engine: no picture, no material.

ambient 60 64 72

box min -1 -1 3.9  max 1 1 4  texture lamp fit
light at 0 0 3.4  color 255 240 215  brightness 3  radius 12

spawn at -4 -3 0  facing 35

# Ceiling and walls.
box min -5.5 -4.5  4    max  5.5  4.5 4.5  texture concrete
box min -5.5 -4.5 -2    max -5    4.5 4    texture bricks
box min  5   -4.5 -2    max  5.5  4.5 4    texture bricks
box min -5   -4.5 -2    max  5   -4   4    texture bricks
box min -5    4   -2    max  5    4.5 4    texture bricks

# The floor around the pool, and its bottom.
box min -5 -4 -0.5  max -2  4 0    texture tiles
box min  4 -4 -0.5  max  5  4 0    texture tiles
box min -2 -4 -0.5  max  4 -2 0    texture tiles
box min -2  3 -0.5  max  4  4 0    texture tiles
box min -5 -4 -2    max  5  4 -1.5 texture tiles
box min -2 -2 -1.5  max -1.9 3 0   texture concrete

# Something on the bottom, to see through the water.
box min 0.5 -0.5 -1.5  max 1.5 0.5 -0.7  texture crate fit turn 20

water min -1.9 -2 -1.5  max 4 3 -0.25  texture water
MAP
shot --folder pool --output water-plain.png --position '[-4.2, -3.4, 2.2]' --facing 38 --pitch -22

# The end of a game: the server covers the view, and a view script writes the last words.
"$editor" create-project --folder ending --author Isotope >/dev/null
printf '\nentity game  name game\n' >>ending/maps/start.map
cat >ending/scripts/game.luau <<'SCRIPT'
-- Ends the game a moment after it began: the view fades to black and stays.
entity_type("game", "Ends the game after a while")
property("after", 1, "Seconds until the end")
state("over", false, "Whether the game is over")
share("over")

function started(self)
	set_timer(self, get(self, "after"))
end

function timer(self)
	set(self, "over", true)
	cover_screen(vector.zero, 1)
end
SCRIPT
cat >ending/view-scripts/end.luau <<'SCRIPT'
-- The last words, in the middle of the screen, once the server says that the game is over.
function draw()
	if shared_value("game", "over") then
		start_block("middle", 480, 0, 0, 12, nil, "middle")
		add_text("The river won", 40, nil, "bold")
		add_text("The bridge fell before anyone was over it. Whoever wants to try again finds the ranger's boat at the old mill.", 18, vector.create(200, 200, 200))
	end
end
SCRIPT
shot --folder ending --output ending.png --moves '[{ "seconds": 3.5 }]'

cd - >/dev/null
for picture in "$work"/*.png; do
    name=docs/screenshots/$(basename "$picture")
    [ -e "$name" ] || mv "$picture" "$name"
done
