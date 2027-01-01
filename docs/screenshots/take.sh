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
cp -r examples/crossfire examples/game-modes examples/menus examples/showcase examples/test-level examples/last-train "$work"
target/debug/examples/screenshots examples/showcase examples/test-level examples/menus "$work"
# The other players are out of sight, and the crosshair is in front of a wall.
mkdir "$work/crosshair"
target/debug/examples/screenshots examples/test-level examples/test-level examples/menus "$work/crosshair"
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

# From the bunker through the tunnel into the crates.
shot --folder test-level --output breaking-crate.png --position '[0.2, -9.3, 1.6]' --facing -22 --pitch -14 --moves '[
    { "seconds": 0.62, "forward": 1, "facing": -63 },
    { "seconds": 0.87, "forward": 1, "facing": -90 },
    { "seconds": 2.4, "forward": 1, "facing": 0 },
    { "seconds": 0.62, "forward": 1, "facing": 10 },
    { "seconds": 0.1 }
]'

shot --folder test-level --output test-level-yard.png --position '[-12.9, -4.3, 2.3]' --facing 24 --pitch 1
shot --folder test-level --output moving-light.png --position '[-16.4, -6.0, 2.2]' --facing -10 --pitch -8
shot --folder test-level --output placed-models.png --position '[-3.7, -2.0, 1.5]' --facing 41 --pitch -10
shot --folder test-level --output moving-models.png --position '[-1.7, -2.3, 1.5]' --facing 33 --pitch 5 --time 0.25
shot --folder test-level --output model-looks.png --position '[2.1, -2.75, 1.35]' --facing 78 --pitch -10
shot --folder test-level --output test-level-walkway.png --position '[13.4, 6.9, 5.1]' --facing 208 --pitch -15
shot --folder test-level --output flooded-tunnel.png --position '[-12.9, -8.3, -1.0]' --facing -90 --pitch -5 --time 2
shot --folder test-level --output water-above.png --position '[-5.6, -4.4, 2]' --facing -28 --pitch -30 --time 2
shot --folder test-level --output water-below.png --position '[-13.2, -5.5, -1.9]' --facing -14 --pitch 16 --time 2
# The player presses the button beside the gate.
shot --folder test-level --output test-level-bunker.png --position '[-19.4, -3.9, 1.9]' --facing 39 --pitch 0 --moves '[
    { "seconds": 0.4, "forward": 1, "facing": 90 },
    { "seconds": 1.1, "forward": 1, "facing": 0 },
    { "seconds": 0.5 },
    { "seconds": 0.1, "use": true, "facing": 0, "pitch": -36 },
    { "seconds": 1 }
]'
# The player turns the lamp off, and then opens the door.
lamp='"position": [1.9, -9.1, 2.5], "facing": 218, "pitch": -12'
shot --folder test-level --output door-light.png --position '[1.9, -9.1, 2.5]' --facing 218 --pitch -12 \
    --start '{ "position": [-2.6, -12.8, 1.63], "facing": 180, "pitch": -8 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.5, "facing": 148, "pitch": 0 },
    { "seconds": 0.1, "use": true },
    { "seconds": 1.5 }
]' --also "[
    { \"after\": 1, \"output\": \"lamp-on.png\", $lamp },
    { \"after\": 3, \"output\": \"lamp-off.png\", $lamp }
]"
# From the bunker into the yard.
yard='[
    { "seconds": 0.45, "forward": 1, "facing": 90 },
    { "seconds": 1.1, "forward": 1, "facing": 0 },
    { "seconds": 0.33, "forward": 1, "facing": -40 },
    { "seconds": 0.5 },
    { "seconds": 0.9, "forward": 1, "facing": 0 }
]'
shot --folder test-level --output third-person-follow.png --camera follow --pitch -6 --moves "$yard"
shot --folder test-level --output third-person-shoulder.png --camera shoulder --pitch -6 --moves "$yard"
shot --folder test-level --output players-walk.png --position '[-20.9, -2.2, 1.4]' --facing 140 --pitch -7 \
    --moves '[{ "seconds": 0.95, "forward": 0.4 }]'
shot --folder test-level --output players-crouch.png --position '[-20.9, -2.2, 1.4]' --facing 140 --pitch -7 \
    --moves '[{ "seconds": 1.04, "forward": 1, "duck": true }]'
shot --folder test-level --output hitboxes.png --show '["hitboxes"]' --position '[-20.9, -2.2, 1.4]' --facing 140 --pitch -7 \
    --moves '[{ "seconds": 0.95, "forward": 0.4 }]'
shot --folder test-level --output debug-shapes.png --show '["collision", "hitboxes", "skeletons", "triggers"]' \
    --position '[30, -14, 3.3]' --facing 42 --pitch -20 --start '{ "position": [31.5, -13, 2.1], "facing": 0 }' \
    --moves '[{ "seconds": 0.3, "forward": 1 }]'
# Takes the smaller box of the yard, and turns around with it.
shot --folder test-level --output carrying.png --position '[-7.3, 1.6, 1.6]' --facing 215 --pitch -8 --moves '[
    { "seconds": 0.45, "forward": 1, "facing": 90 },
    { "seconds": 1.1, "forward": 1, "facing": 0 },
    { "seconds": 0.33, "forward": 1, "facing": -40 },
    { "seconds": 0.5 },
    { "seconds": 0.55, "forward": 1, "facing": 0 },
    { "seconds": 0.3 },
    { "seconds": 0.1, "facing": 0, "pitch": -45, "use": true },
    { "seconds": 0.8, "facing": 70, "pitch": -10 }
]'
shot --folder test-level --output held-item.png --position '[-23.2, -1.0, 1.6]' --facing 157 --pitch -6 --moves '[
    { "seconds": 0.3, "facing": 180, "pitch": -5 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.6 },
    { "seconds": 0.5, "facing": -10 }
]'
shot --folder test-level --output view-script.png --moves '[
    { "seconds": 0.5, "forward": 1, "facing": 90 },
    { "seconds": 0.5 },
    { "seconds": 1.1, "forward": 1, "facing": 0 }
]'
# Takes a grenade in the bunker, throws it into the yard, and waits until it bursts.
shot --folder test-level --output weapon.png --start '{ "position": [-24.8, -4.1, 1.7], "facing": 180, "pitch": -8 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "use": true },
    { "seconds": 0.3 },
    { "seconds": 1.2, "forward": 1, "facing": 90, "pitch": 0 },
    { "seconds": 0.5 },
    { "seconds": 1.1, "forward": 1, "facing": 0 },
    { "seconds": 0.2 },
    { "seconds": 0.33, "forward": 1, "facing": -40 },
    { "seconds": 0.5 },
    { "seconds": 1.0, "forward": 1, "facing": -15 },
    { "seconds": 1.6, "forward": 1, "facing": 35 },
    { "seconds": 0.55, "forward": 1, "facing": 20 },
    { "seconds": 0.6, "facing": 209, "pitch": -7 },
    { "seconds": 0.1, "actions": ["fire"] },
    { "seconds": 3.14, "pitch": -3 }
]'
# A light with a battery in the tunnel of the small railway, before its train comes.
shot --folder test-level --output flashlight.png --start '{ "position": [20, -38.3, 1.7], "facing": 180 }' --moves '[
    { "seconds": 0.4 },
    { "seconds": 0.1, "actions": ["flashlight"] },
    { "seconds": 15 }
]'
# From the bunker through the yard, and halfway up.
shot --folder test-level --output ladder.png --position '[11.2, 2.6, 2.75]' --facing 57 --pitch -3 --moves '[
    { "seconds": 0.45, "forward": 1, "facing": 90 },
    { "seconds": 1.1, "forward": 1, "facing": 0 },
    { "seconds": 0.33, "forward": 1, "facing": -40 },
    { "seconds": 0.5 },
    { "seconds": 3.49, "forward": 1, "facing": 0 },
    { "seconds": 0.5 },
    { "seconds": 0.82, "forward": 1, "facing": 90, "pitch": 20 },
    { "seconds": 0.3 }
]'

# The player stands across a stair and looks down, and on a ramp and looks up.
shot --folder test-level --output feet-stairs.png --position '[-10.6, 3.6, 2.2]' --facing 90 --pitch -14 \
    --start '{ "position": [-10.95, 6.4, 3.3], "facing": -90 }' --moves '[
    { "seconds": 1, "facing": -75, "pitch": -35 }
]'
shot --folder test-level --output feet-ramp.png --position '[6.5, -0.2, 1.6]' --facing 90 --pitch -8 \
    --start '{ "position": [6.5, 3, 2.5], "facing": -90 }' --moves '[
    { "seconds": 1, "facing": -60, "pitch": 40 }
]'

# The player rides over the hill of the train loop, and goes there through its door.
shot --folder test-level --output curved-path.png --position '[36, -37, 4]' --facing 27 --pitch -8 \
    --start '{ "position": [25.5, -17.4, 2], "facing": -90 }' --moves '[
    { "seconds": 0.5, "forward": 1, "facing": -90 },
    { "seconds": 19.7 }
]'
shot --folder test-level --output swinging-door.png --position '[28, -11.2, 2.1]' --facing -115 --pitch -4 \
    --start '{ "position": [26, -11.6, 2], "facing": -90 }' --moves '[
    { "seconds": 0.95, "forward": 1, "facing": -90 },
    { "seconds": 0.3 }
]'

# Limp bodies that look like the player, who throws them down the stairs with a button.
shot --folder test-level --output ragdolls.png --position '[-12.7, 3.0, 2.2]' --facing 67 --pitch -13 \
    --start '{ "position": [-7.5, 6.9, 4.9], "facing": -90, "pitch": -25 }' --moves '[
    { "seconds": 0.3 },
    { "seconds": 0.1, "facing": -90, "pitch": -25 }, { "seconds": 0.1, "use": true, "facing": -90, "pitch": -25 }, { "seconds": 0.8, "facing": -90, "pitch": -25 },
    { "seconds": 0.12, "forward": 0.5, "facing": 180 }, { "seconds": 0.1, "facing": -112, "pitch": -22 }, { "seconds": 0.1, "use": true, "facing": -112, "pitch": -22 }, { "seconds": 0.8, "facing": -112, "pitch": -22 },
    { "seconds": 0.24, "forward": 0.5, "facing": 0 }, { "seconds": 0.1, "facing": -70, "pitch": -22 }, { "seconds": 0.1, "use": true, "facing": -70, "pitch": -22 }, { "seconds": 0.8, "facing": -70, "pitch": -22 },
    { "seconds": 0.1, "forward": 0.5, "facing": 90 }, { "seconds": 0.1, "facing": -90, "pitch": -25 }, { "seconds": 0.1, "use": true, "facing": -90, "pitch": -25 }, { "seconds": 0.8, "facing": -90, "pitch": -25 },
    { "seconds": 0.14, "forward": 0.5, "facing": 180 }, { "seconds": 0.1, "facing": -122, "pitch": -20 }, { "seconds": 0.1, "use": true, "facing": -122, "pitch": -20 }, { "seconds": 0.8, "facing": -122, "pitch": -20 },
    { "seconds": 0.26, "forward": 0.5, "facing": 0 }, { "seconds": 0.1, "facing": -60, "pitch": -20 }, { "seconds": 0.1, "use": true, "facing": -60, "pitch": -20 }, { "seconds": 0.8, "facing": -60, "pitch": -20 },
    { "seconds": 0.1, "forward": 0.5, "facing": 180 }, { "seconds": 0.1, "facing": -90, "pitch": -25 }, { "seconds": 0.1, "use": true, "facing": -90, "pitch": -25 }, { "seconds": 0.8, "facing": -90, "pitch": -25 },
    { "seconds": 5, "facing": -120, "pitch": -10 }
]'

# The player looks through the camera on the wall, which they control.
shot --folder test-level --output wall-camera.png \
    --start '{ "position": [19, 1.7, 4.9], "facing": -90, "pitch": -10 }' --moves '[
    { "seconds": 0.3 }, { "seconds": 0.1, "use": true }, { "seconds": 0.6 }
]'

menu() { "$editor" screenshot-menu --renderer gl "$@" >/dev/null; }
menu --folder menus --menu main --output menu-main.png
menu --folder menus --menu controls --output menu-controls.png
menu --folder menus --menu servers --output menu-servers.png
menu --folder test-level --menu pause --output menu-pause.png

"$editor" create-project --folder my-game --author "Ada Lovelace" >/dev/null
shot --folder my-game --output new-project.png --position '[-4.6, -3.4, 2.2]' --facing 35 --pitch -8

"$editor" screenshot-model --folder showcase --model models/drum.glb --renderer gl \
    --output model.png >/dev/null
"$editor" screenshot-model --folder showcase --model models/plant.glb --renderer gl \
    --animation sway --at 0.25 --output skeleton.png >/dev/null
"$editor" screenshot-model --folder test-level --model models/player.glb --renderer gl \
    --animation idle --at 0 --facing 115 --pitch -4 --output player.png >/dev/null
"$editor" screenshot-model --folder test-level --model models/player.glb --renderer gl \
    --animation run --at 0.1 --facing 150 --pitch -4 --output player-run.png >/dev/null
"$editor" screenshot-model --folder test-level --model models/player.glb --renderer gl --hitboxes \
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

cd - >/dev/null
for picture in "$work"/*.png; do
    name=docs/screenshots/$(basename "$picture")
    [ -e "$name" ] || mv "$picture" "$name"
done
