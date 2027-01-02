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

**`players.png`**: three players in the hall of the example project, as another one sees them: one runs, one jumps, and one ducks beside the lift.

![](players.png)

**`chat.png`**: [chat](../view-scripts.md#chat-and-a-list-of-players) and the scores of two teams in the example project, drawn by its own view scripts.

![](chat.png)

**`chat-fading.png`**: the last messages over the game, in `examples/menus`. They fade after a while. A [view script](../view-scripts.md#chat-and-a-list-of-players) draws them.

![](chat-fading.png)

**`chat-menu.png`**: the [whole chat](../menus.md) in the same game, after someone pressed T and wrote an answer.

![](chat-menu.png)

**`network-view.png`**: the [network view](../network-view.md) in the example project, on a connection that was made slower, and then lost packets too.

![](network-view.png)

**`console.png`**: the [console](../console.md) in the example project, with messages of the log, three commands, and what Tab suggests.

![](console.png)

**`crash-question.png`, `editor-crash.png`**: what the game and the editor say after a [crash](../commands.md#logs-and-crash-reports) in an earlier run.

| | |
|---|---|
| ![](crash-question.png) | ![](editor-crash.png) |

**`performance-view.png`**: where the time of each frame goes, after pressing F3 twice, in the example project.

![](performance-view.png)

**`players-walk.png`, `players-crouch.png`**: a player who walks, and one who walks ducked.

| | |
|---|---|
| ![](players-walk.png) | ![](players-crouch.png) |

**`third-person-follow.png`, `third-person-shoulder.png`**: the two cameras for third person, behind the player and over the shoulder, in the hall of the example project.

| | |
|---|---|
| ![](third-person-follow.png) | ![](third-person-shoulder.png) |

**`carrying.png`, `held-item.png`**: a player who carries a small crate through the rail yard of Last Train, and one in the example project who holds a wrench, which `player_hold` put into the hand.

| | |
|---|---|
| ![](carrying.png) | ![](held-item.png) |

**`weapon.png`**: a grenade that the scripts of the example project build bursts among the targets of its range, which tell the damage. A view script draws at the lower right how many are left.

![](weapon.png)

**`ragdolls.png`**: limp bodies that a player of the example project has thrown into its lab with a button. Each lies as it fell.

![](ragdolls.png)

**`flashlight.png`**: a light that moves with a player in the dark room of the example project. Its scripts switch it with a key and count its battery, at the bottom.

![](flashlight.png)

**`moving-light.png`**: the blue fuse in the pump room of Last Train, whose glow goes along when someone carries it, in a picture without moves. The editor shows it too.

![](moving-light.png)

**`placed-models.png`**: a plant and drums in the lab of the example project, which its map places from files. Players can push the drum that stands alone.

![](placed-models.png)

**`moving-models.png`**: a flag that waves, and a lamp that turns and blinks. Blender made their animations, and the map only places them.

![](moving-models.png)

**`model-looks.png`**: a terminal with the colors of its points instead of a picture, a screen that glows where its picture says so, and a cloth whose back shows.

![](model-looks.png)

**`view-script.png`**: a view script of the example project shows the speed of the player at the lower left.

![](view-script.png)

**`crosshair.png`**: the crosshair shows what the player looks at, here a wall in Crossfire.

![](crosshair.png)

**`lamp-off.png`, `lamp-on.png`, `door-light.png`**: the dark room of the example project before and after a player turns its lamp on with the switch, and the door of its annex, which holds back the blue light of the reactor until it opens.

| | | |
|---|---|---|
| ![](lamp-off.png) | ![](lamp-on.png) | ![](door-light.png) |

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

**`flooded-tunnel.png`**: the way for swimmers from the channel of Last Train into the flooded tunnel to its pump room, below a blue lamp.

![](flooded-tunnel.png)

**`lift.png`, `lift-up.png`**: a lift that starts when someone steps onto it, and takes them along.

| | |
|---|---|
| ![](lift.png) | ![](lift-up.png) |

**`ladder.png`**: a player who climbs a ladder in the courtyard of Crossfire.

![](ladder.png)

**`breaking-crate.png`**: a stack of crates on the range of the example project bursts into boards when a player shoots at it.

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

**`water-above.png`, `water-below.png`**: the channel of Last Train, which is real water. The lamp at the mouth of the flooded tunnel shows through the surface, and whoever is in it sees everything in blue fog.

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

**`player.png`, `player-run.png`**: the default player, `models/player.glb` of the example project, standing and running.

| | |
|---|---|
| ![](player.png) | ![](player-run.png) |

**`feet-stairs.png`, `feet-ramp.png`**: a player with one foot on the base of the reactor and the other on the floor, who looks down, and one on a ramp of Crossfire who looks up.

| | |
|---|---|
| ![](feet-stairs.png) | ![](feet-ramp.png) |

**`hitboxes.png`, `hitboxes-run.png`**: where shots can hit a player who walks through the example project, and the default player running: red is the head, orange the chest, yellow the stomach, green the arms and blue the legs.

| | |
|---|---|
| ![](hitboxes.png) | ![](hitboxes-run.png) |

**`debug-shapes.png`**: [debugging shapes](../debug-shapes.md) in the lab of the example project: what players bump into, hitboxes, bones, a teleporter and a square with half the gravity.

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

**`curved-path.png`**: the train of Last Train with its two wagons in the bend of the rail yard, seen from the walkway. A player drives it.

![](curved-path.png)

**`swinging-door.png`**: a swinging door that a player has opened with the use key: the loose grate on the walkway of Last Train.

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

**`editor-assets.png`, `editor-sounds.png`**: the panel **Assets** with a model, its hitboxes and its limits, and with the sounds of a project.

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

**`menu-pause.png`**: the pause menu that `examples/showcase` has instead.

![](menu-pause.png)

**`game-mode.png`**: texts that a script keeps on the screen, in the example game mode "king of the hill".

![](game-mode.png)

`cargo test -p isotope_editor --test interface` writes the next two to `target/tmp`.

**`text.png`**: text, pictures, lines and boxes drawn by `ui`, at a scale of 200%.

![](text.png)

**`menu.png`**: buttons and a text field. The text field has the focus, and its caret follows the direction of the text.

![](menu.png)

**`wall-camera.png`**: what a player sees who controls the camera on the far wall of the range in `examples/showcase`, a script of that project.

![](wall-camera.png)

**`shape-edges.png`**: a corner of the engine's map `room`. Where the walls meet the ceiling, no pixel shows what is behind the map.

![](shape-edges.png)

**`last-train-yard.png`**: the rail yard of `examples/last-train` at dusk, seen from the bridge: the walkway, the bunker on the left and the control room with its window on the right.

![](last-train-yard.png)

**`last-train-train.png`**: the train of Last Train at its station, with the lever of the track switch in front.

![](last-train-train.png)

**`last-train-crane.png`**: the crane yard of Last Train from the balcony, with the fuse on its tower.

![](last-train-crane.png)

**`chat-own.png`**: the chat of `examples/menus` over a game of two players. What the player wrote themselves lies in a box, which the menu chooses with `own`.

![](chat-own.png)

**`water-plain.png`**: the water of the engine in a project without a picture or a material for it: plain and see-through, so that the crate on the bottom shows.

![](water-plain.png)

**`ending.png`**: the end of a game. A script on the server covers the view with `cover_screen`, and a view script writes the last words as a block in the middle.

![](ending.png)

**`sprites-and-marks.png`**: a sprite, the glow around the lamp that turns, and two marks that the map places: the sign on the wall and the burnt place on the floor.

![](sprites-and-marks.png)

**`marks.png`**: what a shotgun leaves. A script places the holes with `place_mark`, and those in metal look different from those in stone.

![](marks.png)
