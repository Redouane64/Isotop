# Screenshots

Pictures of finished features. [AGENTS.md](../../AGENTS.md#show-what-you-built) says how to add one, and `sh docs/screenshots/take.sh` takes most of them again. Many show the example project in [examples/showcase](../../examples/showcase), which was made for them.

## The game

The [Crossfire example](../../examples/crossfire/LICENSE.txt) uses the model by vrchris under CC BY 4.0.

**`crossfire.png`**: the courtyard and bunker, with sharp sun shadows and a sky from a panorama picture.

![](crossfire.png)

**`crossfire-gate.png`, `crossfire-vault.png`**: the bunker gate, which a script moves up and down, and the tunnel, whose curved ceiling is lit smoothly.

| | |
|---|---|
| ![](crossfire-gate.png) | ![](crossfire-vault.png) |

**[crossfire-player.png](crossfire-player.png)** shows the default player in Crossfire with the software renderer.

**`showcase.png`**: the hall of the example project, with lamps, evening light through the windows, and a player on the train.

![](showcase.png)

**`multiplayer.png`**: six players on one server, as the first of them sees the others. One has just opened the door.

![](multiplayer.png)

**`players.png`**: three players in the test level, as another one sees them: one climbs a ladder, one jumps, and one runs out of the store.

![](players.png)

**`chat.png`**: [chat](../view-scripts.md#chat-and-a-list-of-players) and the scores of two teams in the test level, drawn by its own view scripts.

![](chat.png)

**`chat-fading.png`**: the last messages over the game, in `examples/menus`. They fade after a while. A [view script](../view-scripts.md#chat-and-a-list-of-players) draws them.

![](chat-fading.png)

**`chat-menu.png`**: the [whole chat](../menus.md) in the same game, after someone pressed T and wrote an answer.

![](chat-menu.png)

**`network-view.png`**: the [network view](../network-view.md) in the test level, on a connection that was made slower, and then lost packets too.

![](network-view.png)

**`console.png`**: the [console](../console.md) in the test level, with messages of the log, two commands, and what Tab suggests.

![](console.png)

**`crash-question.png`, `editor-crash.png`**: what the game and the editor say after a [crash](../commands.md#logs-and-crash-reports) in an earlier run.

| | |
|---|---|
| ![](crash-question.png) | ![](editor-crash.png) |

**`performance-view.png`**: where the time of each frame goes, after pressing F3 twice, in the test level.

![](performance-view.png)

**`players-walk.png`, `players-crouch.png`**: a player who walks, and one who walks ducked.

| | |
|---|---|
| ![](players-walk.png) | ![](players-crouch.png) |

**`third-person-follow.png`, `third-person-shoulder.png`**: the two cameras for third person, behind the player and over the shoulder, in the yard of the test level.

| | |
|---|---|
| ![](third-person-follow.png) | ![](third-person-shoulder.png) |

**`carrying.png`, `held-item.png`**: a player who carries a box through the yard, and one who holds a wrench, which `player_hold` put into the hand.

| | |
|---|---|
| ![](carrying.png) | ![](held-item.png) |

**`weapon.png`**: a grenade that the scripts of the test level build bursts in the yard, and its light falls on everything around. A view script draws at the lower right how many are left.

![](weapon.png)

**`ragdolls.png`**: limp bodies that a player of the test level has thrown down the stairs with a button. Each lies as it fell.

![](ragdolls.png)

**`flashlight.png`**: a light that moves with a player in a dark tunnel. Scripts of the test level switch it with a key and count its battery, at the bottom.

![](flashlight.png)

**`moving-light.png`**: the lamp of the shunter shines along the rails and on the wall, in a picture without moves. The editor shows it too.

![](moving-light.png)

**`placed-models.png`**: drums in the yard of the test level, which its map places from a file. Players can push the one at the right.

![](placed-models.png)

**`moving-models.png`**: a flag that waves, and a lamp that turns and blinks. Blender made their animations, and the map only places them.

![](moving-models.png)

**`model-looks.png`**: a terminal with the colors of its points instead of a picture, a screen that glows where its picture says so, and a cloth whose back shows.

![](model-looks.png)

**`view-script.png`**: a view script of the test level shows the speed of the player at the lower left.

![](view-script.png)

**`crosshair.png`**: the crosshair shows what the player looks at, here a wall of the test level.

![](crosshair.png)

**`test-level-yard.png`, `test-level-bunker.png`, `test-level-walkway.png`**: the level in [examples/test-level](../../examples/test-level), where new features are tried. The yard, the gate seen from inside the bunker while it closes, and the view from the walkway.

![](test-level-yard.png)

| | |
|---|---|
| ![](test-level-bunker.png) | ![](test-level-walkway.png) |

**`lamp-on.png`, `lamp-off.png`, `door-light.png`**: a room of the test level whose lamp a player turns off. Then only the door keeps out the light of the tunnel, until it opens.

| | | |
|---|---|---|
| ![](lamp-on.png) | ![](lamp-off.png) | ![](door-light.png) |

**`room.png`**: the engine's own map, `room`, with light and shadows that are calculated when the map is compiled.

![](room.png)

**`new-project.png`**: what `create-project` makes, ready to play and change.

![](new-project.png)

**`loading.png`**: how far a map is prepared, while the connection to the server goes on.

![](loading.png)

**`hidden-rooms.png`**: a map with 50 rooms, and below it what the game draws of it for the player at the left, who looks to the right: 612 of 2,490 triangles. The ceiling is left out. This one was put together from two pictures.

![](hidden-rooms.png)

## Things that move and break, and ways to get around

**`door.png`, `door-open.png`**: a door that opens when someone comes close.

| | |
|---|---|
| ![](door.png) | ![](door-open.png) |

**`use.png`**: a door that a player has just opened with the use key, by looking at the button beside it from a distance.

![](use.png)

**`use-hint.png`**: what the player sees who looks at that button: the key that uses it.

![](use-hint.png)

**`flooded-tunnel.png`**: the way for swimmers from the channel of the test level to its west tunnel.

![](flooded-tunnel.png)

**`lift.png`, `lift-up.png`**: a lift that starts when someone steps onto it, and takes them along.

| | |
|---|---|
| ![](lift.png) | ![](lift-up.png) |

**`ladder.png`**: a player who climbs the ladder of the test level, the short way from the store door to the walkway.

![](ladder.png)

**`breaking-crate.png`**: a stack of crates in the test level bursts into boards when a player runs into it.

![](breaking-crate.png)

**`glass.png`, `glass-broken.png`**: a pane that breaks when a player walks into it. The shards bounce, come to rest and shrink away.

| | |
|---|---|
| ![](glass.png) | ![](glass-broken.png) |

**`train.png`**: a train with crates and a player, between two of its stops.

![](train.png)

## Light

**`light.png`**: the engine's map `lights`. Sun and sky come in through windows, and the light bounces through the hall.

![](light.png)

**`spotlights.png`**: another room of that map, with a warm and a cold spotlight on a pillar, and soft shadows.

![](spotlights.png)

## Materials

**`water.png`**: a half transparent material that flows, on a solid shape.

![](water.png)

**`water-above.png`, `water-below.png`**: the channel of the test level, which is real water. Its bottom shows through the surface, and whoever is in it sees everything in blue fog, here the barge.

| | |
|---|---|
| ![](water-above.png) | ![](water-below.png) |

**`fence.png`**: a fence whose holes are holes in its picture.

![](fence.png)

**`glow.png`**: a reactor that glows by itself, and whose picture rises. The blue light around it comes mostly from lights of the map.

![](glow.png)

## Models

**`model.png`**: a model from a glTF file, `models/drum.glb` of the example project, as `screenshot-model` shows it.

![](model.png)

**`skeleton.png`**: a model bent by its bones, `models/plant.glb` of the example project, in the middle of its animation `sway`.

![](skeleton.png)

**`player.png`, `player-run.png`**: the default player, `models/player.glb` of the test level, standing and running.

| | |
|---|---|
| ![](player.png) | ![](player-run.png) |

**`feet-stairs.png`, `feet-ramp.png`**: a player with each foot on another step who looks down, and one on a ramp who looks up.

| | |
|---|---|
| ![](feet-stairs.png) | ![](feet-ramp.png) |

**`hitboxes.png`, `hitboxes-run.png`**: where shots can hit a player who walks through the test level, and the default player running: red is the head, orange the chest, yellow the stomach, green the arms and blue the legs.

| | |
|---|---|
| ![](hitboxes.png) | ![](hitboxes-run.png) |

**`debug-shapes.png`**: [debugging shapes](../debug-shapes.md) in a hall of the test level: what players bump into, hitboxes, bones, a teleporter and wind that lifts.

![](debug-shapes.png)

**`reduce-before.png`, `reduce-after.png`**: a model with 42,240 triangles, and what `reduce-model` made of it with the limits of a character, here 5,000 triangles. The model is a textured test character with small waves on its surface. A model with more than 50,000 triangles can be reduced but not shown.

| | |
|---|---|
| ![](reduce-before.png) | ![](reduce-after.png) |

## Renderers

**`renderer-gl.png`, `renderer-soft.png`**: the same view, drawn with OpenGL and on the CPU.

| | |
|---|---|
| ![](renderer-gl.png) | ![](renderer-soft.png) |

## Interface

**`curved-path.png`**: a train with wagons on a curved track over a hill, with a player in it, in `examples/test-level`.

![](curved-path.png)

**`swinging-door.png`**: a swinging door that a player has pushed open, on the way to that track.

![](swinging-door.png)

**`editor.png`**: the window of the editor with a crate that is selected, the arrows that move it, its properties, and the 2D views.

![](editor.png)

**`editor-menu.png`**: the menu **View**.

![](editor-menu.png)

**`editor-packages.png`**: the panel **Packages**, after installing one from Git with another that it needs.

![](editor-packages.png)

**`editor-marks.png`**: marks for what players never see: lights, player starts, two ladders, and a trigger that is selected.

![](editor-marks.png)

**`editor-light.png`**: a spotlight that is selected, its values, and where it shines.

![](editor-light.png)

**`editor-turn.png`**: the rings that turn a crate, and the ribbon with what **Select** offers for it.

![](editor-turn.png)

**`editor-script.png`**: the script that defines a rack, in a tab beside the 3D view, with the entities that use it. The panel **Files** shows it among the other files.

![](editor-script.png)

**`editor-shapes.png`**: the tool **Box**, about to make an arch to walk through.

![](editor-shapes.png)

**`editor-cut.png`**: the tool **Cut**, about to cut a corner off at an angle.
![](editor-cut.png)
**`editor-corners.png`**: the tool **Corners**, moving two corners down.
![](editor-corners.png)
**`editor-paint.png`**: the tool **Paint**, lining up the texture of a single side.
![](editor-paint.png)
**`editor-path.png`**: a path that is selected, with squares that move its points and bend it, and the rails and the train that follow it.

![](editor-path.png)

**`editor-textures.png`**: choosing a texture for **Box**, with a larger preview of the one under the pointer.

![](editor-textures.png)

**`editor-models.png`, `editor-place-model.png`**: choosing a model for the tool **Model**, and the box that shows where the next click puts it.

| | |
|---|---|
| ![](editor-models.png) | ![](editor-place-model.png) |

**`editor-assets.png`, `editor-sounds.png`**: the panel **Assets** with a model, its hitboxes and its limits, and with the sounds of the test level.

| | |
|---|---|
| ![](editor-assets.png) | ![](editor-sounds.png) |

**`editor-files.png`**: a menu in a tab beside the 3D view, with its picture, and the files that the open map uses.

![](editor-files.png)

**`menu-main.png`** and **`menu-controls.png`**: menus of `examples/menus`, which games can copy and change.

| | |
|---|---|
| ![](menu-main.png) | ![](menu-controls.png) |

**`menu-servers.png`**: servers to join in the same menus, with invented examples: a favorite, one that doesn't answer and one nearby.

![](menu-servers.png)

**`menu-pause.png`**: the pause menu that `examples/test-level` has instead.

![](menu-pause.png)

**`game-mode.png`**: texts that a script keeps on the screen, in the example game mode "king of the hill".

![](game-mode.png)

`cargo test -p isotope_editor --test interface` writes the next two to `target/tmp`.

**`text.png`**: text, pictures, lines and boxes drawn by `ui`, at a scale of 200%.

![](text.png)

**`menu.png`**: buttons and a text field. The text field has the focus, and its caret follows the direction of the text.

![](menu.png)

**`wall-camera.png`**: what a player sees who controls the camera on the wall of `test-level`, a script of that project.

![](wall-camera.png)

**`shape-edges.png`**: a corner of the engine's map `room`. Where the walls meet the ceiling, no pixel shows what is behind the map.

![](shape-edges.png)

**`last-train-yard.png`**: the rail yard of `examples/last-train` at dusk, seen from the bridge: the walkway, the bunker on the left and the control room with its window on the right.

![](last-train-yard.png)

**`last-train-train.png`**: the train of Last Train at its station, with the lever of the track switch in front.

![](last-train-train.png)

**`last-train-crane.png`**: the crane yard of Last Train from the balcony, with the fuse on its tower.

![](last-train-crane.png)
