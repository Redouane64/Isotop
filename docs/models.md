# Models

A model is a shape from a 3D program, such as a chair, or a person with a skeleton. The crate `model_gltf` reads glTF Binary files (`.glb`), which most programs can write, and `isotope-editor` makes them [from Blender files](#from-blender). Games show [players](#the-players-of-a-game) and [things to hold](#things-to-hold) with them, and [maps place them](#in-a-map) anywhere. [The design](architecture.md#models-and-animation-from-blender) says what is planned.

## From Blender

1. Open the project in the [window of the editor](editor.md#models-from-blender). You need an installed Blender 4.0 or newer.
2. Save the Blender file in the folder `models` of the project, such as `models/chair.blend`. No export and no settings are needed. The editor makes the model from it by itself, each time you save. A game that runs shows the new model a moment later.
3. Look at it:

       isotope-editor screenshot-model --folder my-game --model models/chair.glb --output my-game/chair.png

   `--zoom 3` shows its middle three times as large, and `--facing` and `--pitch` choose the side. The light is the same on every model and bright at the back too, so the colors are those of the model.

4. Put it into a map [with the mouse](editor.md#place-models), or with a line [such as](#in-a-map) `model chair at 2 1 0`.

Without the window, such as for a coding agent, this command imports all files that are new or changed:

    isotope-editor import-models --folder my-game

A model has the same size and the same axes as in Blender: one unit is one metre, +Z is up, and its front is -Y. The point where all axes are 0 is its origin. `--facing` and `--pitch` show it from other sides. The result also says how large it is, how many triangles it has and what its materials are called.

Both write `models/chair.glb` beside the Blender file. Commit both to Git: games, servers and people without Blender only read the .glb, and packages leave the .blend out.

- **Which files:** the command takes each `.blend` in `models` and the folders in it that is new or changed. `--model models/chair.blend` imports only that one. Blender's backups, such as `chair.blend1`, don't count. Without `--model`, a file that changed in the last 5 seconds is left alone and gets the state `skipped`: someone else, such as another agent, may still be writing it, and half a file fails or becomes a wrong model. Run the command again a moment later, or name the file. The other files are imported as usual, and each has a result of its own, so one that Blender can't open never stops the rest.
- **Limits:** a model with more triangles or larger textures than its type may have [becomes lighter](#heavy-models), and one with too many bones is refused. Name its type in `isotope.toml` as `"models/chair.glb"`.
- **The result** of the command says for each file whether it was imported, was up to date or failed, and why. It has the warnings, the numbers before and after, the animations and the attachment points. A file that fails doesn't stop the others, and its old model stays. The command itself then still succeeds, so look at each `state`.
- **How heavy it was:** a model that became lighter keeps the triangles, the largest texture and the bones that Blender gave. [`list-assets`](commands.md#find-unused-and-missing-files) shows them as `before`. Models made by an older version of Isotope don't have these numbers until they are made again.
- **Exported by hand:** a .glb that Isotope didn't make is never replaced. Remove or rename it if you want Isotope to make it.
- **Up to date:** the .glb contains the SHA-256 hash of the .blend together with the limits of its type. So a model is made again after its file, its type or its limits have changed, or with a version of Isotope that makes models in another way. A picture that the Blender file uses, but does not contain, is not noticed: delete the .glb after changing one.
- **Reminder:** `check-project` warns about each Blender file whose model is missing or not up to date. It needs no Blender for that.
- **Size:** a Blender file can have 1 GiB.

You can also export a model yourself, from Blender or another program, as glTF Binary (.glb). The next sections say which settings that needs.

## In a map

    model chair at 2 1 0  turn 90

This line of a [map](maps.md#models) shows `models/chair.glb` with its origin at `2 1 0`. In Blender, put the origin where the model touches the floor or the wall, because that makes it easy to place.

1. `isotope-editor list-assets --folder my-game --kind model` says how large each model is, in metres, and whether it is over its limits.
2. Write the line into the map, or add it with [`edit-map`](commands.md#change-a-map).
3. `isotope-editor compile-map --folder my-game` says how many models the map has, and lists those whose file is missing or broken, with their lines.
4. `isotope-editor screenshot --folder my-game --output my-game/room.png` shows them.

A model that moves, such as a flag, plays its animations there again and again. If several of them move the same part, the map has to choose one:

    model flag at 0 0 2  animation sway

[Models in maps](maps.md#models) explains all values, what plays, what players bump into, and the limits.

## Blender files

The crate `blender` turns a .blend file into a .glb, with the Blender that is installed. It is tested with 4.0 and 5.3. The program is the one named in [`machine.toml`](projects.md#player-and-machine-settings), or else the first of these that works and is new enough:

1. In a folder of `PATH`
2. On Windows, the newest one in `Program Files\Blender Foundation`, or that of Steam. On macOS, the one in `Applications`. On Linux, the Snap.

The Blender of Ubuntu also needs the package `python3-numpy`. One from Flatpak is not found.

- **What comes along:** all objects that the file shows when it is opened, with an armature that is hidden, and all actions that fit one of them. No settings are needed: the script chooses those of the exporter. Without any action, an armature stays as it was posed.
- **Modifiers** are applied. On an object with shape keys they are left out, because Blender can't apply them there.
- **Repeating:** an animation repeats if its action is set to Cyclic Animation, or if all its curves have the modifier Cycles.
- **Objects that move** without an armature, such as a door or a rotor, [do so in the game too](#objects-that-move), with everything that hangs on them. One that only follows others, with a constraint or a driver, needs an action of its own: use Object > Animation > Bake Action. Otherwise it stays where it is, and this is reported.
- **Markers** of an action become events, with the same name.
- **Cloth, soft bodies** and other modifiers that change a shape over time are recorded: each frame becomes a shape key. On an armature, this happens once for each of its actions, always from the first frame. Otherwise, it becomes an animation with the name of the object, over the frames of the scene. The number of points must stay the same. A model can have 512 such frames in all, and a file with more is refused at once. Every frame holds all points, so keep both low, and shade the object smooth: a flat one has about four times as many points.
- **Materials that change** color or glow [do so in the game too](#colors-and-glow).
- **Pictures** become PNG. A film, a sequence or a picture made of tiles is left out.
- **Files outside the project** are left out: pictures that are not packed into the file, linked Blender files, volumes and recorded shapes. So are all nodes that import a file, such as Import Text. Otherwise, a file from a stranger could copy something private into the model. Blender still looks for linked files while it opens the file.
- **Left out:** fluids, particles, rigid bodies, pictures that a material moves, colors that change because nodes calculate them, and copies made with nodes. Each is reported with the name of the object and what to do about it.

Blender runs without a window, without the settings and add-ons of the person, and in a temporary folder. The .blend file is only read. Scripts and drivers with Python in it never run. After 5 minutes, or when the program that started it is gone, Blender ends.

These tests need Blender, so they run only every Monday on GitHub, or by hand. `ISOTOPE_BLENDER` can name the program:

    cargo test -p blender -- --ignored
    cargo test -p isotope_editor --test import --test saved_models -- --ignored

## Heavy models

A model from a sculpting program easily has 50 times as many triangles as a game can use. This makes a lighter copy and leaves the model as it is:

    isotope-editor reduce-model --folder my-game --model models/guard-full.glb --output my-game/models/guard.glb

How light depends on what the model is for. Name its type in the project's `isotope.toml` first, or it counts as a small prop and gets at most 1,500 triangles:

    [model_types]
    "models/guard.glb" = "character"

`list-assets` with `--kind model` says [which models are over their limits](commands.md#find-unused-and-missing-files). The settings also describe the [types](projects.md#model-types) and the [limits of each](projects.md#model-budgets). The result has the numbers before and after:

    model: my-game/models/guard-full.glb
    output: my-game/models/guard.glb
    model_type: character
    limit:
      triangles: 5000
      texture_size: 1024
      bones: 64
    before:
      triangles: 261856
    ...

- **Triangles:** points are left out, first where that changes the shape, the light, the texture, the colors of points, the bending and the shape keys least. Those that stay keep their place, their color, their weights and their place on the texture exactly. The edges of materials and of the texture stay together. If too many triangles are left before a tenth of the size of the model would be lost, the command refuses.
- **Textures:** halved until they fit.
- **Bones, shape keys and animations:** kept. A model with too many bones is refused, because removing some could break its animations. A cloth that lies flat keeps points where it folds later.
- **Within the limits:** no file is written, because the model can be used as it is.

The model may have up to 1,000,000 triangles, pictures of up to 4096 x 4096, and 96 MiB. Where thousands of triangles meet at one point, the command can refuse it, because that would take too long. The new file has only [what is read](#what-is-read), so normal maps, for example, are not in it. Keep the old one for changes. Games don't check the limits of types yet, only the hard limit.

## From far away

Where a model is small in the picture, a player can't see all its triangles. So Isotope also makes two lighter versions of each model, from the same `.glb` file and without any setting. The crate `model_reduce` does this when a game or the editor first needs them, and the cache keeps them. Servers never do. Games, the 3D view of the editor and `screenshot` draw them for the [models in a map](#in-a-map). Players, and what they hold or throw, are always drawn whole so far.

- **far** is for a model that fills up to a quarter of the height of the picture, and **farthest** for up to a tenth. They have at most 70% and 50% of the triangles, and down to 35% and 10% if the model still looks the same.
- **Whether it looks the same** is checked with small pictures from six sides, and in the middle of up to three animations. On a screen with 1080 rows, its outline may seem to move by about one pixel. A version that fails is left out, and the one before is used instead.
- **When one is drawn:** where the longest side of the model is so short in the picture that the outline moves by at most one pixel, and never above a quarter or a tenth of the height. What counts is the distance to the nearest point of the box that the model stays in. So a picture with more pixels, or with a narrower field of view, shows more detail.
- **No flickering:** each place in the map remembers its version. It becomes lighter only 15% below the limit, and whole again at the limit itself.
- **Kept:** the textures and the glow, the colors of points, both sides, the skeleton, the weights and the shape keys, so every animation plays as before. Models with fewer than 64 triangles have no lighter versions.

To make a version yourself, put it beside the model. Each name is enough alone, and replaces one version:

    models/chair.glb
    models/chair.far.glb
    models/chair.farthest.glb

Each is a whole model with its own textures. Nobody measures how different it looks, so it is drawn up to a quarter or a tenth of the height of the picture. It has its own skeleton, and plays its animations with the same names as those of the model. Without them, it stands still. `chair.far.blend` works too, and [becomes](#from-blender) `chair.far.glb`. The [limits](projects.md#model-budgets) count each file on its own, and one without a type is a small prop. Such a file counts as used if its model is, and is part of packages, exported games and downloads.

`list-assets` with `--kind model` says how many triangles the versions of each model have:

    lighter:
      - triangles: 850
      - triangles: 243
        file: models/drum.farthest.glb

## Animations

The result also names the animations of the model and how long they take. This shows one after half a second:

    isotope-editor screenshot-model --folder my-game --model models/plant.glb --animation sway --at 0.5 --output my-game/sway.png

`examples/showcase/models/plant.glb` is an example. For your own:

- Use an armature, and give every point a weight for at least one bone. An object can also hang on a bone, as its child, or on none. It can [move by itself](#objects-that-move) too.
- Each action becomes an animation with the same name. It starts at its first key, whatever its first frame is.
- If you export it yourself, turn on Data > Armature > Export Deformation Bones Only. Then control bones are left out, and what they do is kept.
- Also keep Animation > Sampling Animations turned on then, as it is unless you change it.

### Objects that move

A door, a lid or a wheel needs no armature: animate the location, rotation or scale of the object.

- Each object that an animation moves becomes a bone with its name, or `lid_2` if another bone is called `lid`. Everything that hangs on it follows, also an armature or another object that moves. Objects that stay still together take one bone.
- So these objects count with the bones against the limit of 128 and that of the [type](projects.md#model-types). Join objects that always move together (Object > Join).
- An object that turns inside one with another scale on each axis takes two bones. It works, but applying that scale saves one.
- Where the object is as you export it is where it is while nothing plays. It can have no size at first, and grow.
- Each object can have an action of its own. One that several objects share is a single animation.
- Cameras, lights and empties that carry nothing don't count, unless an empty hangs on a bone and is an [attachment point](#attachment-points). It can then move by itself too.

### Shape keys

Shape keys move points without bones, such as a smile. Give a mesh some in Blender, and animate their values. `Relative` has to stay turned on.

- A model can have bones, shape keys or both. Shape keys move the points first, and then the bones do.
- How much of a shape key shows as you export is how much shows while no animation changes it.
- Meshes share a shape key if it has the same name and always shows as much in all of them. Otherwise, the second one becomes `smile_2`.
- Players show the shape keys that their animations move. Something to hold or to throw stays as at rest.
- An action that is laid over the way a player moves changes only the shape keys that it animates. One that stays at rest during the whole animation doesn't count.
- Blender can write the actions of an armature and of shape keys as separate animations. To get a single one, export it yourself with Animation > Animation mode > Scene, without Split Animation by Object.

A recorded cloth is the same: one shape key for each picture, each of which fades into the next. A model can have 512 shape keys, which together may move 1,000,000 points. That is enough for 10 seconds at 30 pictures a second of a cloth with 3,000 points. All points of a model, counted once for each shape key of their object, may be 32,000,000.

### Colors and glow

A lamp can blink, a sign can fade and glass can appear: animate the material in Blender.

- **What counts:** Base Color, Alpha, Emission Color and Emission Strength of a Principled BSDF, also inside a group of nodes. Instead of typing them, you can link an RGB or Value node. An Emission shader works too. Base Color can also be a picture that is multiplied with a color, with a Mix node set to Multiply: the picture stays, and the color changes.
- **What doesn't:** other changes of these, such as a picture that moves or a color from a Color Ramp, are left out and reported. Changes of something that the engine never shows, such as roughness, are left out without a word.
- **The animation** has the name of the action, and repeats and has events as its action says. A driver works during every animation. If the file has no action at all, a driver that uses `frame` makes an animation with the name of the material, over the frames of the scene.
- **Several actions** for one material: put the others on tracks of the Nonlinear Animation editor (Push Down). An action that nothing uses comes along only if it is clear which material it belongs to.
- **While nothing plays,** a material looks as it does when you save the file.
- **Glow** shows where there is no light, but lights up nothing around it. 1 is as bright as a screen can show, and more than 100 counts as 100.
- **Glow from a picture**, such as for a screen or the windows of a house: connect an Image Texture to **Emission Color**, and set **Emission Strength** above 0, where it starts. What is black in the picture does not glow. The strength can be animated, but not come from a picture. The engine reads this picture where it reads that of the color, so both need the same UV map and the same Mapping. Otherwise, the glow is left out.
- **Colors of points** need no picture at all, which suits models with few triangles. Paint them in the mode **Vertex Paint**, add a **Color Attribute** node to the material, and connect its Color to **Base Color**, and its Alpha to **Alpha** if parts should be see-through. To multiply them with a picture or another color, put a **Mix Color** node in between, with the blend mode **Multiply** and the Factor 1. Colors that no material uses are left out, because Blender does not show them either.
- A material whose alpha changes is blended.

An action belongs to one thing before Blender 4.4, so a door and its lamp need one each there. Both [play at once](maps.md#models) in a map.

Another program can write the same with the glTF extension [`KHR_animation_pointer`](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Khronos/KHR_animation_pointer), for the base color, the emissive factor and the emissive strength of materials.

### Whether it repeats, and events

glTF has no place for these facts, so the engine reads and writes them as extras of an animation. All of it can be left out:

    "extras": { "isotope": {
        "repeats": true,
        "events": [{ "at": 0.5, "name": "footstep" }]
    } }

`at` is in seconds from the first key of the animation. An animation can have 256 events.

For players, each event plays the sound with its name, and [actions](#a-file-about-the-animations) repeat or not as it says here, unless the text file says something else.

## The players of a game

A project with the file `models/player.glb` shows its players with it. Without one, or if it can't be loaded, they are simple figures made of boxes; the log then says what is wrong. The origin of the model is on the ground between the feet, and its front is -Y. No animation may reach more than 1 metre from there to any side, 0.5 metres down or 2.3 metres up, or the player can disappear at the edge of the picture, and a script that looks for them can miss.

The game chooses the animation from what a player does: `idle`, `walk`, `run`, `crouch_idle`, `crouch_walk`, `jump` or `climb`. It plays them as fast as the player moves, for the speeds in the table below, and backwards for someone who walks backwards. Whoever swims is shown with `climb`. A model without one of them stands as in Blender without an animation.

Each animation fades into the next one within 0.2 seconds, unless [a text file](#a-file-about-the-animations) says otherwise. `walk`, `run` and `crouch_walk` keep their steps together meanwhile, so that the feet slide less. For that, all three have to start as the same foot touches the ground, and contain one step of each foot.

The light on a player is that of the air around it.

### Changes while you play

While a project is played, a new version of the model shows within about a second. So do changes to the files about its [animations](#a-file-about-the-animations) and [hitboxes](#hitboxes), to a model that it shares animations with, and to [things to hold](#things-to-hold) and their files. A file can also appear or disappear. Files that change together are used together.

The server changes to the new files too, in the game as in `isotope-server --project`, so scripts go on finding what players see. Actions such as `wave` end at that moment, and `hold` and `carry` begin again. If the new file is broken, everything is as after a restart with it: the log says why, and players are simple figures, or have nothing in their hands, until the next good version.

### A file about the animations

`models/player.animations.toml` says how the animations beside it are used. All of it can be left out:

    share = ["models/soldier.glb"]      # Uses the animations of this model too.

    [moves.run]                         # A way to move, with a name from above.
    animation = "Sprint"                # The animation in the model. Its own name unless given.
    speed = 6.5                         # The speed it was made for, in metres a second.
    fade = 0.15                         # Seconds until it covers what came before, up to 0.5.
    fade_from = { idle = 0.05 }         # Another time after this way to move.
    events = [
        { at = 0.0, sound = "footstep" },
        { at = 0.3, sound = "footstep" },
    ]

    [actions.reload]                    # Something to do on top of moving.
    bones = ["spine"]                   # It moves only these and all that hang on them.
    repeats = false                     # As the animation of the model says unless given.
    fade = 0.1
    events = [{ at = 0.8, sound = "magazine" }]

- **Events** play a sound of the project at a moment of the animation, given in seconds from its start: `sounds/footstep.wav` for `footstep`. Everyone within 14 metres hears it, once, however few pictures a second their computer draws. While two animations fade into each other, only the one that shows more counts. The default player has footsteps in this way. Up to 16 are possible.
- **Markers:** without `events`, a way to move or an action has the [events of its animation](#whether-it-repeats-and-events), such as the markers from Blender. The name of each is the name of its sound. One that no sound can have, such as `Step 1`, plays nothing, and only the first 16 others count; the log says so. `events = []` turns them all off. An action ends as it begins to fade out, so markers in its last moments are not heard unless it repeats.
- **Actions** are started by scripts, with [`player_animate`](script-functions.md#player_animate). The legs of someone who reloads go on running, because `bones` leaves them out. Without `bones`, an action moves the whole body. With `repeats = true`, it goes on until the script ends it; without `repeats`, the animation of the model decides. A script can only start actions that this file names, but `[actions.reload]` alone is enough.
- **Shared animations** work between skeletons whose bones have the same names and hang together in the same way. The bones can have other lengths. An animation that the model has itself is not replaced. Shape keys are found by their names too, and the animations repeat and have events as in the model that lends them.
- The server needs the same files as the players, because it decides what a script [finds](script-functions.md#player_trace). If the file has a mistake, the log says so and nothing in it counts.

### Look where they aim, and stand on uneven ground

Two steps can change a pose after its animations. Neither happens unless the file about the animations asks for it with an entry of `adjust`. This is that of the [default player](#the-default-player):

    [[adjust]]
    kind = "aim"                        # Turns the head to where the player looks.
    front = "head"                      # The bone that looks there in the end.
    bones = { spine = 0.2, chest = 0.2, neck = 0.2, head = 0.4 }    # Who turns how much of the way.
    acting = { "upper_arm.L" = 0.6, "upper_arm.R" = 0.6 }           # Only as far as an action moves them.

    [[adjust]]
    kind = "feet"                       # Puts each foot on the ground below it.
    legs = [
        ["thigh.L", "shin.L", "foot.L", "toe.L"],
        ["thigh.R", "shin.R", "foot.R", "toe.R"],
    ]

- **Order:** the entries run one after the other, as the file lists them. There can be 8, also several of the same kind.
- **When:** `moves = ["idle", "walk"]` names the [ways to move](#the-players-of-a-game) that an entry changes, and it fades in and out with them. Without it, `aim` changes all, and `feet` changes `idle`, `walk`, `run`, `crouch_idle` and `crouch_walk`. An action without `bones`, such as falling down, turns `aim` off while it lasts, and one that moves a foot turns `feet` off.
- **`aim`:** the shares of a bone and those that it hangs on add up, and can be 1 together. With less, the head doesn't get all the way. An arm in `acting` lifts what it holds, such as a tool, only during an action that moves it. Players turn with their whole body to the side, so this turns them up and down.
- **Limits of `aim`:** `up`, `down` and `side` say how far to look at most, in degrees from the front: 60, 60 and 70 unless given.
- **`feet`:** each leg is a thigh, a shin and a foot, and the toes if there are some. The knees bend, the body moves down if a leg is too short, and a sole lies flat on a slope of up to `tilt` degrees, 35 unless given. `reach` says how far below the player a foot can go, up to 0.8 metres, and 0.7 unless given. Without ground there, it stays beside the other one. Ground more than 0.46 metres above the player counts as a wall, as it does for walking.
- **The model** has to stand with its soles on the ground in its rest pose, because that says how high a foot is above its sole.
- [Hitboxes](#hitboxes) move along, and the server and all players calculate the same.
- If an entry has a mistake, the log says so, and only that entry does nothing.

Programs can have [more kinds](../AGENTS.md#add-a-step-after-the-animations).

## Hitboxes

Rays and flights hit boxes that follow the bones, each with a part of the body: head, chest, stomach, arms or legs. The game finds them by itself: each bone that moves a large enough part of the model gets a box around that part, and the points of smaller ones, such as fingers, belong to the bone they hang on. The part comes from the name of the bone, such as `upper_arm.L` or `Spine1`. A bone whose name says nothing has the part of the bone it hangs on. [Shape keys](#shape-keys) count as far as they show at rest: one that an animation changes doesn't move the boxes.

This shows them, and lists their bones and corners:

    isotope-editor screenshot-model --folder my-game --model models/player.glb --hitboxes --output my-game/hitboxes.png

`screenshot --show '["hitboxes"]'` shows them on the player in a map, and a [debugging view](debug-shapes.md) in the running game. To change some, write a file with the name of the model beside it, such as `models/player.hitboxes.toml`:

    [head]
    part = "head"
    min = [-0.08, 0, -0.1]      # Two corners in metres, seen from the bone.
    max = [0.08, 0.24, 0.13]

    ["hand.L"]                  # Names with a dot need quotes.
    skip = true                 # No box.

    [pelvis]
    part = "legs"               # The box stays as it was found.

All bones that the file doesn't name stay as they were found. If the file has a mistake, the log says so and nothing in it counts. The server needs the same files as the players, because it decides what was hit.

The boxes are also the parts of a ragdoll: a body that falls by itself, without an animation. Each bone with a box becomes a stiff part, a little slimmer than its box, and hangs on the nearest bone above it that has one. By default, it can lean by 40° to all sides and twist by 20°, counted from the pose at rest. `joint` changes that:

    ["upper_arm.L"]
    joint = { swing = 80, twist = 45 }          # How far it leans and twists, in degrees.

    ["shin.L"]
    joint = { bend = [0, 150], around = "x" }   # A hinge: from and to, in degrees.

`around` is the axis of a hinge, as a direction in the model at rest: `"x"` is to its left, `"y"` to its back and `"z"` up. `"-x"` and the like are the opposite, and three numbers such as `[-1, 0, -1]` are any other. Seen with the axis pointing at you, the part bends to the left. Around `"x"`, a leg that hangs down bends backward, as a knee does. The bone that all others hang on, such as the pelvis, has no joint. The weight comes from the size of the boxes: the default player weighs 75 kg. A ragdoll has at most 32 parts, and the smallest boxes beyond that don't count.

The 19 boxes of the default player cover its body in every animation, within 1 cm. A corner can be 15 cm away from the body. Players without a model have three boxes, for the figure that stands for them.

The server and the players agree within 0.1 mm where another player's boxes are at the same time. If packets get lost, players see others move in a straight line between the snapshots that arrived. With a delay of 100 ms and 5% loss, that was more than 2 mm away from what the server knew at 1 of 18 snapshots, mostly by 1 to 5 cm. The worst was 45 cm at a foot, after two snapshots in a row were lost while someone changed from walking back to running. A turn of the mouse in a lost snapshot adds to that.

## Ragdolls

A ragdoll is a body that falls, rolls and hangs over edges by itself, as [its hitboxes](#hitboxes) and their joints let it. Nothing in the engine makes anyone fall: when it happens, what it means and how long it takes is up to the scripts of a game.

![Limp bodies at the bottom of a staircase](screenshots/ragdolls.png)

| Function | What it does |
| --- | --- |
| [`player_fall`](script-functions.md#player_fall) | Lets a player go limp, with a push to all of the body or a blow to one place. Their keys don't move them then, and others walk through them. |
| [`player_fallen`](script-functions.md#player_fallen) | Tells whether someone lies there, and where |
| [`player_rise`](script-functions.md#player_rise) | Lets them stand up, where there is room |
| [`player_leave_body`](script-functions.md#player_leave_body) | Leaves a body that looks like the player and belongs to nobody, for up to 10 minutes |

This trap throws whoever steps on it backward, and lets them stand up after 2 seconds:

```luau
entity_type("trap", "Throws players off their feet")
needs_shapes()
local fell_at = {}

function stepped_on(self, player)
	if player_fall(player, player_look(player) * -5 + vector.create(0, 0, 4)) then
		fell_at[player] = time()
	end
end

function tick(self)
	for player, second in fell_at do
		if not is_playing(player) or not player_fallen(player) then
			fell_at[player] = nil
		elseif time() > second + 2 then
			-- Without room, it tries again in the next step.
			player_rise(player)
		end
	end
end
```

In `examples/test-level`, a striped plate in the yard throws players, grenades knock them over, and a button at the top of the stairs throws doubles of them down. `scripts/falling.luau` lets everyone stand up again.

- **The module:** `rigid_small` calculates it, on the server. The engine's programs have it. In a program of your own without it, the functions return `false`, and all else goes on.
- **What the player sees:** the view goes along with the head, but still turns only with the mouse. [Cameras](projects.md#project-settings) for third person show the body. Their own fall also comes from the server, so it begins later with a slow connection.
- **How many:** every player can lie there, and 16 bodies that were left behind. With one more, the oldest goes. Bodies touch each other, but nobody can stand on them or is stopped by them.
- **Doors and lifts** push and carry bodies, and no body ever stops them. On a lift that moves, a body is shown slightly late, so it can seem to sink in or to float a little.
- **Only players:** models that the map places can't go limp yet.
- **With [hidden players](multiplayer-security.md#who-is-told-where-others-are),** a player who lies behind a wall stays hidden. Bodies that were left behind are told to everyone.

## Attachment points

An attachment point is a place that follows a bone, such as where a hand holds a tool. In Blender, add an empty, and make it the child of a bone: select the armature, choose the bone in Pose Mode, and use Object > Parent > Bone. Its name becomes the name of the point, and it keeps its direction and size. `screenshot-model` lists the points of a model. A model can have 128, all with different names.

In code, `Pose::attachment` finds a point by its name.

### Things to hold

The game uses one point: what a player holds is drawn at `grip.R`. A script puts something there with [`player_hold`](script-functions.md#player_hold), which takes the name of any model in `models`. Its animations don't play there yet, so it looks as at rest. The origin of that model is where the hand holds it, and its front is -Y. It should not reach more than 1 metre from there, or it can disappear at the edge of the picture. `examples/test-level` has a wrench on the wall of the bunker, behind the first player, with the script `scripts/rack.luau`. What an item does is up to its [script](item-scripts.md).

Everyone else sees it, and the player too with a camera that shows them. In first person, it is at the lower right of the picture, without hands. It swings a little with the steps, follows quick turns a little late, moves up when it is taken and down when it is put away, and the [script of the item](item-functions.md#kick) can turn it for a moment or until it says otherwise. The light on it is that on the player, and it never goes into a wall.

`models/wrench.item.toml` says where `models/wrench.glb` is in first person. Both lines can be left out, and these are the values without the file, which suit a tool that is held upright:

    place = [0.28, 0.5, -0.33]  # Its origin, in metres from the eyes: to the right, ahead and up.
    turn = 35                   # To the left, in degrees. At 0, its front points ahead.

The first and the last number of `place` go from -1 to 1, the second from 0.1 to 1, and `turn` from -180 to 180. If the file has a mistake, the log says so and nothing in it counts.

A player who holds something does the [action](#a-file-about-the-animations) `hold` as long as no script starts another one, and a player who [carries](maps.md#things-to-push-and-carry) something does `carry`. Without these actions, the arms go on as usual.

## The default player

Crossfire, Showcase and the test level use the same default player. It stands about 1.8 metres tall and has 1,498 triangles, 22 bones and one 8 × 1 pixel texture that holds the seven suit colors. The engine’s [license](../LICENSE) covers the model.

| Animation | Seconds | Repeats | Made for |
|---|---|---|---|
| `idle` | 3 | yes | standing |
| `walk` | 0.9 | yes | 1.33 m/s |
| `run` | 0.6 | yes | 8.13 m/s, the fastest that players run |
| `crouch_idle` | 3 | yes | ducking |
| `crouch_walk` | 0.6 | yes | 2.71 m/s, the fastest while ducking |
| `jump` | 0.67 | no | from leaving the ground until landing on the same height |
| `climb` | 0.6 | yes | 1.67 m/s, up a ladder in front |
| `death` | 1.4 | no | falling on the back, and then lying there |
| `carry` | 1 | yes | both arms, while carrying something |
| `hold` | 1 | yes | the right arm, while holding something |
| `fire` | 0.33 | no | the right arm: a short kick after a shot |
| `swing` | 0.47 | no | the right arm: a blow with something long |
| `throw` | 0.6 | no | the right arm: over the shoulder |
| `reload` | 1.5 | no | both arms: the left hand gets a magazine from the hip |

Its [attachment points](#attachment-points) are `grip.L` and `grip.R`, in the palms.

It moves in place: the game moves the player. At another speed, play an animation faster or slower, or the feet slide. In `jump`, the origin is the bottom of the player's box, not the feet.

Edit `examples/test-level/models/player.blend` in Blender. Move the `foot_control` and `knee_control` bones to pose the legs. If the shape changes, check the [hitboxes](#hitboxes) in `player.hitboxes.toml` beside it. Tests use [a copy](../test-files/README.md), so copy both files there to have them check the new shape. Save the Blender file and run this from the repository root to export all its actions and update the model and hitboxes in all three projects. Crossfire has its own copy of `player.animations.toml`.

    blender --background --python-exit-code 1 --python examples/test-level/models/player.py

## Both sides of thin parts

A leaf, a cloth or a sheet of paper can be a single layer of triangles. It shows from both sides, and each side has the light that falls on it. In Blender, that needs nothing. Turn on **Backface Culling** in the settings of the material to show only the front.

Drawing backs takes time, and Blender asks for them in nearly every material. So the import leaves them out where nobody can see them:

- **Closed parts**, such as a box, have their backs inside. All materials and objects of a model count together, so a bottle with a label in another material is closed too. Points have to be at exactly the same place. A part with a hole anywhere shows its backs.
- **Triangles that have others for their back**, such as a poster with another picture behind it, would flicker.
- **See-through parts that are closed**, such as a bottle of glass, show only their outside.

Parts that are cut out show their backs even if they are closed, because one looks in through the holes. Something closed whose faces point inwards by mistake shows from outside, as in Blender. Shadows in maps are the same from both sides.

[Performance](performance.md#why-it-counts-instructions) says what backs cost.

## What is read

| In the file | In the engine |
|---|---|
| Objects, one inside the other | One model, with every object at its place |
| Triangles, also in strips and fans | Separate triangles |
| Normals | Smooth or flat shading. Without them, every triangle is flat. |
| Base color and its picture, or the diffuse ones of older files (`KHR_materials_pbrSpecularGlossiness`) | The texture of the material, from PNG or JPEG. The metal parts of such older files look dark. |
| Where the material moves, turns or scales this picture, such as with a Mapping node in Blender | The same, unless it changes during an animation. The picture always repeats beyond its edges. |
| Glass (`KHR_materials_transmission`, and the color of `KHR_materials_volume`) | See-through, unless the material has a picture of how much light goes through. Dark glass lets less through. |
| Colors of points (`COLOR_0`) | Multiplied with the texture, as [colors of points](#colors-and-glow) |
| Emissive factor, its picture, and its strength (`KHR_materials_emissive_strength`) | The [glow](#colors-and-glow) of the material. Left out if the file reads its picture at another place than that of the color. |
| `doubleSided` | [Both sides](#both-sides-of-thin-parts), where people could see them |
| Skeleton | Bones with their names, parents and resting places |
| Weights | The four bones that each point follows most, with weights that make up a whole |
| Shape keys (morph targets) | How far each moves the points and their normals, its name, and how much of it shows at rest |
| Animations | Position, rotation and scale of bones, the values of shape keys, and the [colors and glow](#colors-and-glow) of materials, which change in a straight line or in steps |
| `extras.isotope` of an animation | [Whether it repeats, and its events](#whether-it-repeats-and-events) |
| Empties on bones | [Attachment points](#attachment-points) |
| Alpha mode, and where something is cut out | None, cut out or blended, as in [materials](materials.md) |
| Objects that the file hides (`KHR_node_visibility`) | Left out, with all inside, also if an animation would show them |
| Name of a material | Kept. What is not a letter, digit, `-` or `_` becomes `_`: `Metal.001` is `Metal_001`. |
| Cameras, lights, further colors of points, other pictures and settings of materials | Ignored |

If something looks open, its file doesn't ask for both sides. Turn its faces around in Blender, or turn off Backface Culling.

## What is refused

The command says why, and what to do about it.

- More than 50,000 triangles or 64 materials. `reduce-model` makes [heavy models](#heavy-models) lighter.
- Pictures larger than 2048 x 2048, which `reduce-model` also makes smaller, or with more pixels together than two of those. The project's [`texture_size`](projects.md#project-settings) then makes them smaller, as for textures.
- Pictures that are neither PNG nor JPEG, such as WebP, and JPEG files that are damaged or of a rare kind, such as with arithmetic coding or 12 bits. Color profiles and the notes of cameras in a JPEG file are ignored. JPEG works only inside models: the pictures in [`textures`](assets.md#textures) are PNG.
- More than 128 bones, counting [objects that move](#objects-that-move), or 256 animations, more than 500,000 values in all animations together, and animations longer than an hour. Every key of a mesh with shape keys has a value for each of them.
- More than 512 shape keys, or shape keys that move more than 1,000,000 points together. Record a cloth for a shorter time, with fewer pictures a second or with fewer points.
- Shape keys with values below -10 or above 10, and animations with more than 256 events
- Two bones, two animations or two attachment points with the same name
- A skeleton or a moving object that is slanted, because it is turned inside something with another scale on each axis. Apply that scale in Blender.
- Curves between keys (`CUBICSPLINE`), which Blender only writes without Sampling Animations
- Animations of nothing that shows, such as only of a camera
- Lines and loose points
- Files that are compressed (Draco, meshopt), with WebP or KTX2 pictures, with copies of one mesh (`EXT_mesh_gpu_instancing`), or that need others beside them
- Anything further than 1000 metres from the origin
