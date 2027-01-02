# Isotope engine architecture

Last updated on December 31, 2026. Planned work is in the [GitHub milestones](https://github.com/Redouane64/Isotop/milestones).

Every part of Isotope is a module behind an interface, so new technologies, platforms and capabilities can be added without rewriting the rest. OpenGL is the first case: another renderer can replace it or ship beside it without changes to the game.

## Decisions

| Topic | Decision | Standing |
| --- | --- | --- |
| Language | Rust, with our own engine | Rust decided by Redouane |
| Graphics | OpenGL first, behind a swappable renderer interface | Decided by Redouane |
| Programs | One self-contained executable each, with everything embedded | Decided by Redouane |
| Game | Compiled to its own executable | Decided by Redouane |
| Engine and game | The engine provides primitives and never defines a game | Decided by Redouane |
| Platforms | Desktop: Windows, Linux and macOS | Browsers and mobile set aside by Redouane |
| Old hardware | Supported as far back as is practical | Decided by Redouane |
| Map editor | Our own, built into the Isotope Editor | Follows from embedding everything |
| Models | Blender files used directly, with their skeletons and animations | Blender decided by Redouane |
| Scripts | [Luau](scripts.md), sandboxed | Working assumption |
| Plugins | Sandboxed WebAssembly, after the basics work | Working assumption |

The renderer asks for OpenGL 3.1, a low version that covers everything Half-Life-style graphics need.

## The engine and the game

The engine must not define a game or be tied to one. It provides primitives, and a game builds its behavior, rules and look from them, in its project: with text files, scripts, maps and models. People change these in the Isotope Editor, and coding agents with its commands. Decided by Redouane.

Games choose their [keys](controls.md), [menus](menus.md) and [settings](settings.md), and when to [save](saves.md), also for single maps.

| | The engine provides | The game decides |
| --- | --- | --- |
| Menus | Screens, buttons, sliders and other parts, which work with mouse, keyboard and controller | Which menus there are, what is in them, how they look and what they do |
| Controls | Keys that players can change, and a memory of what they chose | The names of its actions, their usual keys and what they do |
| Settings | Basics such as volume and mouse sensitivity, and a place to keep values | Which ones players see, and settings of its own |
| Saved games | The state of the world and its players, written and read safely | When to save, what else to keep, and what happens next |
| Rules | Movement, collision, entities, events, functions for scripts | Goals, scores and story, and whether there are enemies, weapons or health at all |

To find out where something belongs, ask: would a very different game, such as a puzzle or a race, have to change the engine to get rid of this, or to do it another way? Then it belongs in the project.

- **No names from a game in the engine.** It should have no main menu, no map that must have a certain name and no key that always means the same. A project names them.
- **Ready-made parts are optional.** Doors, lifts and buttons are a module. A game uses it, replaces it or leaves it out.
- **Maps can differ too.** One project can hold maps with their own gameplay, menus and controls. What the project chooses holds for all its maps, unless one of them chooses something else.
- **Examples live outside of the engine**, in `examples`, for games to copy and change. That is where [weapons](weapons.md) are: scripts make them from tools that a game without weapons needs too, such as items, blows and things that fly.
- **Without a choice of the game, less happens.** A project without menus opens its first map at once, and one that never saves has no saved games.

Some older parts don't follow this yet, such as the name `models/player.glb` and the ways to move that its animations are named after. The crosshair is the engine's too, but a game can [hide it](projects.md#choices-for-all-maps-or-one) and draw its own. New work must, and changes to those parts should bring them closer.

## Programs

Isotope ships as three programs. Each is one executable that needs no separate libraries or tools beside it.

| Program | What is inside |
| --- | --- |
| Isotope Editor | Map editor, map compiler and lighting, Blender model import, play-testing, game export, commands for coding agents |
| Game | Engine, game rules, scripts, maps, models, textures and sounds |
| Dedicated server | Engine core, game rules, scripts and maps, without graphics or audio |

The Isotope Editor has a [window](editor.md) that shows maps and every change to them. Boxes can be [built with the mouse](editor.md#build-with-the-mouse). Everything else is still done with its [commands](commands.md), by coding agents or in the text of the map.

Blender is the only outside tool, and only people making models need it. Players need just the game file. Maps and mods they add later are extra data files that the game loads and checks.

## Modules

```mermaid
flowchart TD
    client["<b>Isotope Editor and Game</b><br/>Two programs, each assembled from a list of modules"]
    server["<b>Dedicated server</b><br/>Its own list of modules, with no graphics, audio or window"]
    backends["<b>Backends</b><br/>Renderer, audio output, window and input"]
    view["<b>Game view</b><br/>Camera, HUD, effects, sounds, movement prediction"]
    rules["<b>Game rules</b><br/>Entities, doors, triggers, scripts"]
    interfaces["<b>Interfaces</b><br/>Render, audio, platform"]
    core["<b>Engine core</b><br/>World, entities, module list, interfaces for physics, scripts, network and file formats"]
    client --> backends --> interfaces
    client --> view --> interfaces
    view --> rules
    server --> rules --> core
```

Isotope Editor and Game · Two programs, each assembled from a list of modules. · Nothing below knows which modules were chosen.\
Dedicated server · Its own list of modules, with · no graphics, audio or window.\
Backends · Renderer: OpenGL, CPU · Later: Direct3D 11, Metal · Audio output · Window and input\
Game view · First and third person camera · HUD, effects, sounds · Movement prediction\
Game rules · Entities, doors, triggers · Shared by all programs · Extended with Luau scripts\
Interfaces · Render: meshes, textures, materials, camera · Audio: sounds, positions, volume · Platform: window size, keys, mouse, time\
Engine core · World, entities, module list · Interfaces for physics, scripts, · network and file formats

Arrows show dependencies, and there are none between the game and a backend. Three rules keep it that way, and a test checks every crate against them:

1. Game code depends on interfaces and the engine core, never on a backend.
2. The engine core defines interfaces but never depends on what implements them.
3. Only the programs choose which modules are included.

The Isotope Editor uses the same modules as the game, so a map looks and plays the same in both.

## Every part can be swapped or extended

Each part has an interface, a first version we build now, and room for others later. The later options are examples, not commitments.

| Part | First version | Could be added later |
| --- | --- | --- |
| Renderer | OpenGL, plus CPU for tests | Direct3D 11, Metal, Vulkan |
| Platform | Windows, Linux, macOS | Browsers, phones, consoles |
| Audio | Simple 3D sound with an echo that a game can set | Other audio systems, voice chat |
| Physics | Half-Life-style movement and collision | Vehicles, a full physics library |
| [Ragdolls](#ragdolls) | A small simulation of our own, which a program can leave out | A physics library |
| Scripting | Luau | Other languages, through WebAssembly |
| Networking | Our own UDP protocol, encrypted with Noise | Relay services, WebSockets |
| Chat | Carries texts in order and safely. The scripts of a game choose [who gets them](scripts.md#players-who-write-to-each-other), and its [menus](menus.md#what-others-wrote) and [view scripts](view-scripts.md#chat-and-a-list-of-players) how they look | Translation, voice chat |
| File formats | Our text maps, glTF models | Other map and model formats |
| Editor | Map editing | New tools, panels and importers |
| Game | First-person shooter, with cameras for third person | Other cameras and kinds of game |

Modules work in two ways:

- **Replace:** a module implements an existing interface, such as a new renderer or audio system.
- **Add:** a module registers something new at startup, such as an entity type, a file importer, a script function or an editor tool.

Everything is loaded [by name](assets.md), the same way from a project folder and from inside a program.

Programs are assembled from a list of modules, and everything on the list is built into the one executable. A list with a missing, repeated or circular part, or a module that does not deliver what it promises, stops the program at startup with an error that names it. Two limits keep this manageable:

- **Matching rules:** the client and server must use the same physics and game rules, so they compare versions when a player connects.
- **Interfaces come from real use:** we build one working version first, then settle its interface. The renderer already has two versions to prove its interface; other parts get simple test versions.

## Swapping the renderer

The game describes what to draw, and the renderer decides how. The interface sits at the level of a scene, not at the level of graphics commands. That keeps it small and lets each renderer use whatever suits its own graphics system.

**What crosses the interface**

- Meshes, textures and lightmaps, handed over once and then referred to by id. Only lightmaps change later, a few rows at a time
- A short, fixed list of materials, such as lightmapped, unlit, model, sprite and water. A [material file](materials.md) sets their transparency, glow, scale and movement.
- Smaller versions of each texture for surfaces far away, so that no driver makes its own
- What lies flat on top, such as [text and menus](interface.md): triangles in pixels, with a texture and a color
- One order for blended surfaces, face by face from far to near and with whatever is on the other side of water behind it, which `Frame::in_order` gives to every renderer
- The sky, which `Frame::sky` describes by its colors, the sun and a picture around the horizon
- Fog, which `Frame::fog` describes by its color and distances
- Each frame: a camera and a list of things to draw
- A screenshot request, which tests and coding agents use

**What never crosses it**

- OpenGL objects, shader code or graphics state
- Projection matrices, because OpenGL and Direct3D disagree on depth range; each renderer builds its own from the camera

The build decides which renderers are included, and a setting chooses among them at startup. If the preferred one cannot start, the program tries the next. If the player asked for one by name, it reports the failure instead.

### What the prototype showed

A working prototype draws one lit room through two renderers, OpenGL and a CPU renderer. The game code is identical for both and never links either one.

| Check | Result |
| --- | --- |
| Same picture from both renderers | No pixel differed by more than 8 of 255 levels |
| OpenGL limited to version 3.1 | Passed |
| OpenGL version too low | Fell back to the CPU renderer |
| Build with only one renderer | Works for either; the CPU-only build contains no OpenGL shaders |

These checks used Mesa’s software driver on Linux. The checks on GitHub also draw through Apple’s OpenGL on macOS, but only with its software renderer, which loses parts of large triangles that reach behind the camera. Real graphics cards and Windows are still untested.

### Adding another renderer

1. Write a module that implements the interface.
2. Add it to the module lists of the editor and game.
3. Pass the shared tests, which compare its picture with the CPU renderer's.

Direct3D 11 is the likely second renderer if Windows OpenGL drivers cause trouble. Metal follows if Apple removes OpenGL.

The cost of this design is that a new visual effect must be written once for each renderer we ship. Keeping the material list short keeps that affordable.

## Light

The crate `map_build` calculates the light of a map once and keeps it in lightmaps, so it costs nearly nothing while playing. Lightmaps go through the renderer interface as plain pictures.

1. **Cut:** a face is cut along every shape that stands on it. Renderers blend neighboring points of a lightmap, and would otherwise blend light from one side of the wall into the other. What the shape covers is left out. Pieces that meet share their corners, also those of two shapes, such as a wall and the floor below. Otherwise a single pixel between them could show what is behind. What moves shares corners only with what moves along, and water only with water. In an extremely crowded map, some edges stay without the corners of others.
2. **Direct light:** from every point, up to 48 rays go to each lamp that `map_visibility` can't rule out. If the first 8 agree, the others are not needed. The rays end at different places of the lamp, which makes shadows soft. Points for the sun, for other lamps and for bounced light have their own distances, because sunlight costs little and has the sharpest shadows. For other lamps, 16 rays from a block of 4 by 4 points come first: a lamp that is hidden from all of them, or in view of all, needs no rays from each point.
3. **Bounced light:** 256 rays in all directions find what other surfaces send out, on points at least half a metre apart, which neighbouring pieces share. Two rounds with fewer rays come before, so light bounces three times. Light from the sky and from large shining surfaces arrives the same way.
4. **Seams:** where pieces look like one surface, in one plane or around a curve, their light is changed as little as possible until both sides of the edge agree. On a curve, light arrives as if the surface faced where its smooth normals point, but rays start above the flat face, so nothing leaks.
5. **Light in the air:** probes 1 metre apart, or further in large maps, keep the light that arrives from six sides near everything solid. Players, broken pieces and moving parts take theirs from the probes around them that no wall separates from the nearest one. A moving part multiplies its lightmap by how much brighter or darker the air is than where the map puts it.

**Light that changes** is calculated in the same way, but kept apart. Light adds up, so each lamp that an entity switches gets a layer of its own, with its direct and its bounced light. So does the light that passes the place of a shape with the word `shadow`. A layer holds only the patches of the lightmaps that it reaches, and the same for the air. When a lamp or a door changes, the client adds the layers again, each times how much of it there is, and sends the changed rows to the renderer. Water and moving parts look up their own light again, but only where one of the changed layers reaches them, which `map_build::Reach` finds out when the map is opened. So renderers know nothing of it, and a map without such lamps and doors costs nothing. The server sends how each lamp shines as a short pattern, and all programs read it at the tick that they show, so a flickering lamp needs no more packets.

**Lights that move**, such as a lamp in a hand or a flash, can't be in a lightmap. Renderers add up to 8 of them at each pixel, all around or as a spotlight, with the same formula as for lamps of a map. They cast no shadows. The server knows which lights players, entities and what flies carry. It sends each player the 32 nearest when something changes, and clients move them along with what carries them. Of those, the 8 nearest that can show in the picture are drawn. Each thing in the picture is drawn only with the lights that reach it, and closed walls between the [areas of a map](#drawing-only-what-can-be-seen) hold them back. What gets none is drawn with the same shader as before, so a map without such lights costs nothing more.

| Choice | Reason |
| --- | --- |
| The same rays from every point, not random ones | No noise, and light changes smoothly from point to point |
| Only basic arithmetic | The same map has the same light on every computer, with any number of threads. A test compares a checksum on all systems. |
| Lightmaps hold the square root of light, up to 2 | Multiplying it with a picture is then close to what real light does, for free. The room above 1 lets the middle of a spotlight shine. |
| Points further apart in large maps | The first start of an exported game must not take minutes. 96 places show in advance how much work a map is, which decides how far apart they are. When its surfaces are cut, up to 1,000 points for each kind of light show it more exactly, and a map that is too much is refused. |
| A door lets through a share of its light, everywhere at once | A shadow whose edge moves along needs rays in every frame, or maps of shadows, which old graphics cards draw slowly |
| Lights that move have no shadows | Each would need the map drawn again from where it is, which old graphics cards do slowly. Areas already keep most light out of other rooms. |
| Glass colors light, and a fence weakens it evenly | Its wires are finer than the points of a lightmap |

Rejected: tracing whole paths of light at random, which needs far more rays until the noise is gone, and calculating how much every pair of surfaces sees of each other, which takes too much memory in large maps.

## Drawing only what can be seen

The crate `map_visibility` splits a map into areas and finds out which ones can see each other. A [picture](screenshots/hidden-rooms.png) shows the difference. The client skips the areas that are hidden and everything outside of the picture. The crate knows nothing of graphics, so the server uses it to keep hidden players secret: `Visibility::seen_around` finds what may be visible from a point and from close to it.

1. **Reach:** a grid of points finds where players can get from the spawns. It also finds holes to the outside.
2. **Split:** planes in the middle of walls cut the map in two, again and again. The best plane is the one that walls cover most. What they leave open on it, such as a doorway, is an opening.
3. **Separate:** the space that the shapes leave free in an area is cut into convex pieces, and those that are connected belong together. So a room is kept apart from the empty space around the map, also where one area holds both. Nobody is ever in that empty space, unless a spawn, a light, a model or a moving shape is. If a crack leads there, only what the grid reached counts.
4. **Follow:** a straight line can only go from area to area through openings. Every chain of openings that a line could pass is followed, as Quake's `vis` does. This happens for every box of 4 metres in which an eye can be, because a large yard sees much more as a whole than from any place in it.

What no line from any such box reaches is never seen, such as the outer side of a tunnel. `map_build` keeps these surfaces in parts of their own, which only the editor draws. Games and the light in exported ones leave them out. Single points in the properties of entities count as places to look from, because a script may put a camera there.

Each part of a map needs a command to the graphics card, which takes the processor as long as hundreds of triangles take the card. `map_build` therefore joins still parts with the same texture, as long as that draws few hidden triangles for each command it saves.

Whatever goes wrong must only cost speed. If a plane is badly chosen, a limit is reached or a number is rounded, areas get larger or see more. The surfaces of an area are never cut at its border, only left out, so the picture is the same to the last bit. Doors and other moving shapes hide nothing.

| Other way | Why not |
| --- | --- |
| Areas and openings marked by the author | A burden, and a mistake makes things disappear |
| Test lines between many points | A line can always miss a narrow gap |
| Cut along every surface, as Quake does | Thousands of tiny areas, and small mistakes in rounding open or close them |
| Find what is hidden while playing | Costs time in every frame, and the server would have to do it for each player |

Tests look along millions of lines in random maps, and compare pictures with and without the hidden parts. What remains possible:

- Gaps narrower than 2 mm count as closed.
- A script can look from a place outside of all rooms that no property of an entity says. The sides that nobody was expected to see are missing there.
- A camera inside a shape sees everything, because it looks out through the back of it. One within 10 cm of a surface may look through that surface, as before.
- Compiling takes at most about 10 seconds for this, and the result needs at most about 350 kB for areas and 128 bytes for each part of the map.

## Swapping the scripting language

Luau is one module behind a scripting interface, and nothing else in the engine knows it exists. It can be replaced, or another language can run beside it.

The interface is `crates/script_api`. [Luau](scripts.md) and a tiny test language implement it. `crates/game_scripts` lets scripts define entity types, look around, reach players, play sounds and show effects and texts, which is enough for whole game modes. They run on the server. `crates/view_scripts` runs [other scripts](view-scripts.md) in the game of each player, with functions of their own that only show things. `crates/item_scripts` runs [those of items](item-scripts.md) for the player who holds one: on the server, and ahead of it on the client, so all that they remember is in a small state that the engine keeps.

**What the interface covers**

- Load a script, call it when something happens in the game, and stop it
- Memory and time limits, which every language must enforce
- Errors that name the file and line

**What keeps the engine independent of Luau**

- **One description of the script functions:** the engine describes each function once, with its inputs and results. Each language module builds its own version from that description, as do the documentation and the list for coding agents. `Language::definitions` makes a file for code editors of it.
- **Scripts can change while a game runs:** `content::ScriptWatch` notices saved files, and `game_scripts`, `item_scripts` and `view_scripts` each have a `reload`, which keeps the old script after a mistake. `World::change_type` moves entities to a changed type.
- **Plain data only:** scripts and the engine exchange numbers, text, positions, ids of entities and players, and lists of these, never Luau objects.
- **State stays in the engine:** saved games and network messages hold engine data, not the inside of a script. `World::save` writes the state of all entities, and `World::restore` puts it into a new world of the same map, also after small changes to a script. What only counts for one step, such as sounds, is left out. `Server::save` adds the player, if one plays alone. `saves` keeps such bytes in [files](saves.md), and `game_start::Shell` writes and loads them when a menu, a key or a script asks for it.
- **Shared tests:** every language module must pass the same tests, including attempts to escape the sandbox. A tiny test language checks the interface before we settle it.

The file ending decides which module runs a script, so one game can mix languages while it moves from one to another.

Replacing the language does not translate scripts already written in Luau. They would need rewriting, or the Luau module can stay in the build to run them.

## Extending the engine

There are four ways to extend Isotope, from the safest to the most powerful.

| Way | Good for | Runs as | Can come from a server |
| --- | --- | --- | --- |
| Content | Maps, models, sounds, textures | Checked data | Yes |
| Luau scripts | Game rules, items, triggers, HUD | Sandboxed script | Yes |
| WebAssembly plugins | Heavier logic such as AI or map generators | Sandboxed module | No, installed by the player |
| Rust modules | Renderers, audio, platforms, whole games | Native code, built in | Never |

Rust modules are linked when the program is built, not loaded as separate library files. Rust [gives no guarantee](https://users.rust-lang.org/t/abi-stability-guarantee-of-dylib-vs-cdylib/50879) that separately built libraries can share its types safely. This also gives the single executable per program that we want, and WebAssembly covers plugins added after the build.

Coding agents use the same routes. Source formats are text where possible, and commands in the Isotope Editor build a map, check it and save a screenshot without opening a window. The CPU renderer lets that work on a machine with no graphics card.

## Interacting with the world

The basic interactions of a Half-Life-style game are part of the engine, so that every game can use them without writing them again. They are modules, so a game can also leave them out.

| Interaction | What it covers | State |
| --- | --- | --- |
| Moving parts | Doors, lifts, trains, buttons, triggers, delays | Built |
| Using things | A use key for buttons, doors, levers and objects | Built |
| Breaking | Crates and glass break into pieces that fall, bounce and fade | [Built](maps.md#things-that-break) for touch and triggers; [hits, strength and items inside planned](https://github.com/Redouane64/Isotop/issues/116) |
| Moving objects | Push, pull, carry and throw | [Built](maps.md#things-to-push-and-carry) |
| Getting around | [Ladders](maps.md#ladders), [water and swimming](maps.md#water), [wind, conveyors and jump pads](maps.md#wind-conveyors-jump-pads-and-gravity), [teleporters](maps.md#teleporters) | Built |
| Turning parts | Swinging doors, levers, wheels, and trains with wagons on curved paths, which can switch tracks while they move | Built: [things that turn](maps.md#things-that-turn) and [trains on paths](maps.md#trains-on-paths) |
| Examples of damage, built from scripts | [Health and pickups](https://github.com/Redouane64/Isotop/issues/39), [weapons](https://github.com/Redouane64/Isotop/issues/38), [explosions](https://github.com/Redouane64/Isotop/issues/124) | [Weapons and explosions built](weapons.md); health and pickups planned |
| Lights that move | On lifts, trains and players, for scripts and maps | [Built](maps.md#lights-that-move) |
| Feedback | [Bullet holes and marks](scripts.md#marks-on-surfaces), [particles](https://github.com/Redouane64/Isotop/issues/21), [surface sounds](materials.md#surfaces-for-sounds-and-effects) | Marks and surface sounds built; particles planned |
| Level building blocks | [Locks and charging stations](https://github.com/Redouane64/Isotop/issues/125), [mounted guns](https://github.com/Redouane64/Isotop/issues/126), [scripted scenes](https://github.com/Redouane64/Isotop/issues/127) | [Control of guns, cameras and cranes built](scripts.md#let-players-control-something); the others planned |

The server decides what happens in all of them. What is only for show, such as broken pieces, is calculated on each player's computer and never sent.

Objects break into ready-made pieces instead of cracking where they are hit. That looks right for this style, costs little and works well in multiplayer. The server only sends when and where something broke, as the last motion of its shapes. It repeats that like every motion, so a lost packet does no harm, and the time tells who joined later that it is old news. Pushed boxes stay upright, unless the map lets them [turn](maps.md#things-that-tip-over-and-roll). These and [limp bodies](models.md#ragdolls) are calculated by a [module of its own](#ragdolls).

## Ragdolls

`physics_api` moves players, in exactly the same way on the client and the server. What falls and turns freely is behind another interface, `rigid_api`, because it needs none of that: only the server calculates it, and the clients show what it says a moment later. So another computer may round differently, and a game without ragdolls can leave the module out.

The module is `rigid_small`, which we wrote ourselves. We also built one with the library [Rapier](https://rapier.rs), and compared the two in January 2027, on a shared 4-core Linux machine with bodies of 11 parts:

| | `rigid_small` | Rapier 0.36 |
| --- | --- | --- |
| A step with 1, 8 and 16 people who fall | 19, 215 and 495 µs | 44, 486 and 1,246 µs |
| The slowest step with 16 | 1.3 ms | 2.8 ms |
| In each program | Not measured, but no new library | 2.7 MB more |
| To build | About 2,000 lines of our own | 23 more libraries |
| Of the 12 shared checks, at first | Written along with them | 4 failed until it was tuned |

Both pass all checks now. Ours is faster because it only does what ragdolls need: boxes and convex shapes, two kinds of joint, and a map that stands still except for its movers. Vehicles, ropes or hundreds of things would be a reason for a library, and the interface leaves room for that.

**To add another implementation:**

1. Create a crate in the layer `backend` that implements `rigid_api::Rigid`. The same calls must give exactly the same result on the same computer, or [recordings](recordings.md) don't stay true.
2. Call `rigid_checks::check` with its `rigid_api::Backend` in a test. It tries towers, ragdolls on stairs, lifts, doors, water and numbers that make no sense.
3. Add a module that gives the `Backend` to `Registry::provide`, and put it in place of `rigid_small::SmallModule` in the `MODULES` of the programs.

## Cameras

A camera is a module behind the interface in `camera_api`. For every picture, it gets the player's eyes, where they look and the physics, and says where the camera is and whether to draw the player's own model. A game can add cameras, replace one or leave out those of the engine. [`cameras` in `isotope.toml`](projects.md#project-settings) says which ones players can choose.

- **Only the picture changes.** All that the server knows is how far each kind of camera can be from the eyes, its `reach`, because it [tells players nothing about others they can't see](multiplayer-security.md#who-is-told-where-others-are). The player hears with their own ears.
- **Walls.** The camera is a box of 30 cm on an arm. The physics says how far it can go, so it stays out of all that players can't walk through. A wall in the way shortens the arm at once. Afterwards it gets longer slowly.
- **No jumps.** The arm also looks to its sides and at where the player will be soon, and gets shorter before a corner is in the way. Someone who starts to run right beside a corner can still make it jump, because the other choice is to show the inside of the wall.
- **Aiming.** The crosshair is in the middle of the picture, and beside the player's head in third person. `camera_api::aim` finds what is under it, and which way that is from the eyes. It ignores what is between the camera and the player. While the use key is held, the client sends this direction instead of the one the camera looks in, and turns the direction to walk back by as much. The server looks from the eyes as always, so no camera reaches further or through walls. If something is in front of the eyes but not of the camera, the player uses that or nothing. The same happens while the player holds an item with a [script](item-scripts.md) and holds or lets go of one of the game's own keys.

## Models and animation from Blender

Save a Blender file into the project and its model, skeleton and animations appear in the engine. There is no export step and there are no export settings to learn.

1. The Isotope Editor notices a new or changed Blender file.
2. It runs the Blender installed on that computer in the background, which converts the file to glTF.
3. It checks the result, reports problems in plain words, and reloads the model in the open map.

Only people editing Blender files need Blender. The finished game contains the converted models, and ready-made glTF files import without Blender.

### What Blender features become

| In Blender | In the engine |
| --- | --- |
| Armature | Skeleton |
| Weight painting | Skin that bends with up to 4 bones per point |
| Action named “walk” | Animation named “walk” |
| Cyclic setting on an action, or the modifier Cycles on all its curves | Looping animation |
| Markers of an action, such as “footstep” | Events that play a sound. They can also be in [a text file](models.md#a-file-about-the-animations) beside the model |
| Empty attached to a bone | Attachment point, such as a weapon in a hand |
| IK, constraints and control bones | Baked into the animation, so any rig works |
| Material color and texture | Simple engine material |

Complex shader materials do not carry over, only their color and texture.

### Every kind of animation

| Kind | Example | How it reaches the engine |
| --- | --- | --- |
| Skeleton | Walking, shooting | Read directly |
| Shape keys | Faces, talking | Read directly |
| Moving objects | Doors, lifts, machines | Read directly: each becomes a bone |
| Materials | Glowing or color-changing surfaces | Recorded frame by frame during import, as [colors and glow](models.md#colors-and-glow) |
| Cloth and soft bodies | Flags, curtains | Recorded frame by frame during import, as shape keys |
| Fluids and other changing shapes | Splashes, explosions | Left out, and reported, because the number of points changes |
| Calculated in the game | Aiming, feet on stairs, ragdolls | Made by engine modules, not in Blender |

Recorded shapes use far more memory than skeletons, so they count against the limits below. For most splashes, smoke and explosions, the engine’s own particle effects will look better and cost less.

### What the engine does with them

- **Play and blend:** move smoothly from walking to running.
- **Layers:** reload with the upper body while the legs keep running.
- **Aiming:** bend the spine and the head [towards the target](models.md#look-where-they-aim-and-stand-on-uneven-ground), within limits.
- **Feet:** put them on steps and slopes.
- **Sharing:** characters with the same skeleton share animations.
- **Hitboxes:** [follow the bones](models.md#hitboxes), and the server uses the same poses to judge hits. The server chooses the animation of every player and sends four bytes about it with each position: which one it is, since when, and how far the steps are. A player who lost packets, or joined later, therefore agrees again with the next snapshot. `crates/isotope_game/tests/hitboxes.rs` measures the difference. Scripts can also ask [what a player aimed at, as they saw it](multiplayer-security.md#where-a-player-saw-the-others), with [`player_trace`](script-functions.md#player_trace).

[Maps place models](maps.md#models) by name. The crate `content` finds their files after a map is read, and gives the map their triangles and what players bump into. So physics, light and tools need only the map, and a missing file never stops it from loading.

Such models play their animations again and again, by the clock that also moves water and scrolling textures. Only players calculate them: physics and the shadow in the light of the map use the model at rest. `assets::Motion` decides what plays at once, and finds a box that the model never leaves. It goes from each bone to its parent and allows every mix of moments, so the box can be too large, but never too small, and nothing disappears that someone could see. Renderers get a pose only for a model whose box may be in the picture, and one pose serves all models with the same file and animation.

The crate `animations` holds what servers and clients agree on: [the text file](models.md#a-file-about-the-animations) with fades, layers and events. It calculates the pose, and the renderer moves the points of a model with up to 128 bones and lights it as a whole. Shape keys and recorded frames move them before the bones do.

What is calculated in the game comes after the animations, in steps of its own. Each is an `animations::Adjust`, and modules add kinds of them: `body_poses` has `aim` and `feet`. The text file about the animations says which ones a model has, in which order and with which bones, so a game can leave them out, and a model with six legs needs no change of the engine. A step gets the pose, where the player looks and what is below them, and remembers nothing. Therefore the server finds the same pose for any moment in the past, from what the packets said anyway, and hitboxes stay where others see them.

Each material of a model has a look: a color that its texture is multiplied with, and a glow that shows even in the dark. Animations can change both, such as for a lamp that blinks. They mix, lie over each other and are shared as shape keys are, and a look is found by the name of its material. The values are in proportion to light, as in glTF files, and only become those of the screen after they were mixed. Not every exporter of Blender can write such animations, so our import step asks Blender for the values in every frame, and writes them with the standard extension `KHR_animation_pointer`. A color that changes is kept apart from the texture, and one that stays is multiplied into it.

### Keeping models light

Each model has a type, and each type has a detail budget. A model over budget is reduced automatically during import, so nobody has to understand polygon counts to get a working model.

| Model type | Triangles | Largest texture | Bones |
| --- | --- | --- | --- |
| Small prop | 1,500 | 512 × 512 | 16 |
| Character | 5,000 | 1024 × 1024 | 64 |
| Item in the player’s hands | 5,000 | 1024 × 1024 | 64 |
| Large object or vehicle | 10,000 | 1024 × 1024 | 64 |
| Hard limit for any model | 50,000 | 2048 × 2048 | 128 |

Redouane approved these limits. We will check them against a real map.

- **Within budget:** the model is used as it is.
- **Over budget:** the editor makes a lighter copy for the game and shows both side by side. The Blender file is never changed. So far, the commands [`import-models`](models.md#from-blender) and [`reduce-model`](models.md#heavy-models) make the copy.
- **Too many bones:** the editor names the problem and asks for a simpler rig, because removing bones automatically could break animations.
- **Over the hard limit after reduction:** the model is refused with a clear reason. The game applies the same limit to anything a server sends.
- **Far away:** each model also gets [two lighter versions](models.md#from-far-away) for the game to use at a distance. They are an asset of their own, `assets::Lighter`, which the crate `model_reduce` makes from the same file, so servers never calculate them. They hold only meshes, and use the textures and the skeleton of the model. `game_client` chooses one for each place in the map and for each view, from the size in the picture, and poses the bones only once for all versions. A view that shows many pictures in a row remembers what it chose, so that nothing flickers; a single picture doesn't depend on others. Players are still drawn whole, because their figures have nothing yet to remember a version by.
- **Whole map:** the editor shows the total cost of what is on screen and warns when a scene gets too heavy.

A game can raise or lower its budgets in its [settings](projects.md#model-budgets), up to the hard limit. The hard limit is part of the engine, because it protects players from harmful downloads.

### What the test showed

A test leg with an IK rig, a control bone and two animations was converted by Blender 5.3.1. At all 10 frames checked, the shape calculated from the converted file matched Blender’s own shape. The control bone was left out and an attachment point survived. `crates/model_gltf/tests/skeleton.rs` repeats this test with the engine's own code, except for the attachment point, which it checks with a small file made by hand.

Markers do not come through Blender’s [standard converter](https://docs.blender.org/manual/en/4.4/addons/import_export/scene_gltf2.html), so our import step reads those itself, along with the cyclic setting. It writes them into the .glb, as `extras.isotope` of each animation: `{"repeats": true, "events": [{"at": 0.25, "name": "footstep"}]}`, with seconds from its start. Blender files can also contain scripts, so the import runs with automatic scripts turned off.

The crate `blender` is this import step, and the command [`import-models`](models.md#from-blender) runs it. Its [tests](models.md#blender-files) compare the points of the .glb with those of Blender 4.0 and 5.3 in every frame, for a rig, a face, cloth and a cape with two actions. All are within 0.1 mm. What is recorded is no longer moved by bones: the points of each frame are kept where they are in the world, because cloth on a body already contains what the bones do.

Further tests on simple models covered the other kinds and automatic reduction:

- Face, moving-object and material color animations all came through the converter.
- Cloth did not, but recording it frame by frame worked.
- A test head of 251,904 triangles was reduced to 5,000, and no checked point moved more than 0.2% of its height. At 1,500 triangles the figure was 0.7%.
- A reduced leg kept its skeleton and both animations.

`reduce-model` was tried on the default player, split into 261,856 triangles with small waves. With 5,000 triangles left, 99% of the checked points were within 6 mm of the old surface at one moment of each animation, and within 0.012 of their old place on the texture. Over 18 slightly different models, the worst figures were 8 mm and 0.019. The triangles are chosen by [meshoptimizer](https://github.com/zeux/meshoptimizer), which is widely used, keeps the edges of textures together and counts what bones do. Its C++ would make the programs need more than a clean system has, so we use a [port to Rust](https://crates.io/crates/meshopt-pure) without unsafe code in the parts that we use. The port is young, so its version is fixed. It chose the same triangles as the C++ version in all 72 cases that we compared.

What shapes do counts too, so a cloth that lies flat at rest keeps the points where it folds later. Three cloths from Blender, recorded with 5,000 to 8,160 triangles and reduced to 1,500, were on average 1.6 to 5 times as close to the original as when only the shape at rest counted. With a simple face, reduced from 101,760 triangles to 5,000, the shape that lost most was 3.5 times as close.

Detailed models with thin parts will lose more in reduction than this smooth head did.

## Sharing and reuse

People can share a finished game or any part of one, and others can reuse it without installing Rust.

| What is shared | Form | Who it is for |
| --- | --- | --- |
| A game | One executable per system | Players |
| A [package](packages.md) | One file with maps, models, animations, sounds, scripts or plugins | Other creators |
| A project | A folder of text and source files, suited to Git | Teams and coding agents |

- **Export:** the Isotope Editor packs a project into a ready-made game executable. Only changes to the engine’s own Rust code need a compiler.
- **Reuse:** drop a package into a project and everything in it becomes available. A package can build on other packages, and each project records the exact versions it uses.
- **Credit:** every package names its author and license, and the editor keeps that information in the exported game.
- **Portable:** the same package works on every system, because it never contains native code.
- **Safe:** packages pass the same checks, limits and script sandbox as anything a server sends.

Packages are shared as files or through Git at first. An online library can come later as another module.

## Coding agents

Coding agents can do everything a person can: work on the engine, build maps and models, write game logic, test and export.

Every action in the engine is a named command with described inputs and results. The editor’s buttons call those same commands, so nothing exists only in the visual interface. A module that adds a command makes it available to people and agents at the same time.

| An agent wants to | It uses |
| --- | --- |
| Learn what is possible | A list of all commands, entity types and script functions, produced by the engine itself |
| Build or change a map | Text map files, or commands such as adding a room or placing an enemy |
| Make a model | Blender scripts, with the result imported automatically |
| Write game logic | Luau scripts, with errors that name the file and line |
| See the result | Screenshots from any camera position |
| Test the game | A game run without a window, with scripted player input and a report of what happened |
| Extend the engine | The Rust modules, their tests, and a guide in the repository |
| Share the work | Commands to build packages and export games |

Agents reach the commands in two ways, both built into the Isotope Editor: a [command line](commands.md) with machine-readable results, and [MCP](https://modelcontextprotocol.io), a common standard for connecting agents to tools. MCP also lets an agent work in the map a person has open, and its changes can be undone like any others.

The user connects an agent once. It then starts a small helper, the same program with `--agent`, which finds the window of the editor and passes calls on to it. So the agent works on what the person has open, and nobody has to copy addresses. If no window has the project open, the helper runs the commands itself.

A window lets agents in only after the user allowed it for that project. It accepts connections only from the same computer, and commands are limited to the folder of one project. Games given to players do not contain it. [Connect a coding agent](agents.md) describes it. We wrote this small part ourselves: the official Rust SDK would add about 40 libraries and an async runtime to the editor, for a few messages.

## Multiplayer and security

The server decides everything, as in Half-Life. Clients send only their inputs, and the server sends back the state of the world. Single-player runs the same server code inside the game, so there is one set of game rules.

- **Movement:** the client predicts its own movement with the shared game rules, then corrects itself when the server disagrees. Others can be in the way, and what it heard of them is old by a whole way to the server and back. So it lets them go on as they last did for that long. When someone turns at that moment, the view glides to the right place.
- **Outages:** when an answer of the server is 0.3 seconds later than the last ones, the player stands still, and the client repeats its last commands about 3 times per second. The game goes on by itself when packets arrive again. After 10 seconds, the connection is lost. A server that is stopped tells its players, so they need not wait.
- **Everything that moves:** the server sends each movement once, as a straight line, a turn around an axis or a ride along a path of the map, with a start and an end. Wagons only need the train that they follow and their distance to it. So the client calculates the same place for every tick and can carry its own player along. It repeats them in turn, because packets get lost. An entity that says a moment ahead when it starts moves smoothly even for distant players.
- **Incoming data:** every packet, map, model and script is treated as hostile and checked against size limits before use.
- **Abusive traffic:** the server confirms an address before it keeps anything about a player, and limits what each address can make it do. [Security of multiplayer games](multiplayer-security.md) lists the limits.
- **Hidden players:** the dedicated server tells players nothing about others who are behind walls, so that a changed client can't show them. [Who is told where others are](multiplayer-security.md#who-is-told-where-others-are) says how exact that is.
- **Encryption:** everything between computers is encrypted with the Noise protocol, and players recognise a server by its key. A module wraps any transport, so another one can replace it. The same page says what this does not protect against.
- **Downloads:** a server can send its game to players who don't have it, but never native code. [Downloads](multiplayer-security.md#downloads) says how the player's own files stay safe. Scripts in it run in [a restricted process](multiplayer-security.md#scripts-from-a-server).
- **Scripts:** they get no file, network or system access, only the functions the engine offers.
- **Limits:** each script has a memory cap and a time limit.

Luau’s authors say its sandbox [isn’t formally proven](https://luau.org/sandbox), and that running out of memory can still end the host process. So the client runs scripts from servers in a separate process that can only calculate and answer, which the crate `script_process` starts and restricts. It is a module like any other, and works with every language.

## Logging and diagnostics

Every program has the same logging and diagnostics built in: the Isotope Editor, the dedicated server, and every game made with the engine.

| Capability | What it gives | State |
| --- | --- | --- |
| Log | Messages with a level, a source module and named values, in the console and in a file | First version built |
| [Crash report](commands.md#logs-and-crash-reports) | What failed and where, the system and graphics card, and the last 200 messages, also for crashes outside of our code, such as in drivers | Built |
| [In-game console](console.md) | Live messages and commands while playing | First version built |
| [Performance view](performance-view.md) | Frame time split by module, memory, and what is being drawn | First version built |
| [Network view](network-view.md) | Delay, lost packets, corrections and traffic per player | First version built |
| [Debug drawing](debug-shapes.md) | Collision shapes, hitboxes, skeletons, triggers, lights and paths shown in the world, and what modules and scripts draw | First version built |
| [Recorded games](recordings.md) | What came into a game, from which it runs again just as it was, to watch or as a test | First version built |

- **A second process** reports crashes outside of Rust, because nothing in a crashed program can be trusted. It is the same program, started once more, and only waits. The crashed program sends it what failed, the calls that led there and the last messages. If that hangs, the second process ends it after 10 seconds and uses what arrived.
- **Scripts and plugins** log through the same system, with their file and line.
- **Games choose** how much players see. A released game keeps its log and crash reports, and its developer can switch the console and debug views off.
- **Coding agents** can read everything: log files hold one JSON object per line, and commands return the same measurements the views show.
- **Modules** can add their own measurements and views, and new destinations for logs.

### Safety and privacy

- Logs and reports stay on the player’s computer. Nothing is sent anywhere unless a game adds that and the player agrees.
- Personal data is kept out of logs, because players share them when asking for help.
- Text from servers and other players cannot forge log entries, and a log file stops growing at 10 MB.
- The 10 newest logs and 10 newest crash reports of each program are kept, in a [folder of the user](commands.md#logs-and-crash-reports) and not in the project, which could have a link that leads elsewhere.

The first version catches failures in our own Rust code. A crash inside a graphics driver ends the program before a report can be written, so a small separate watcher process will be added to catch those.

## Build order

1. **Window and renderer:** open a window on Windows and Linux with OpenGL.
2. **Map pipeline:** define our text map format, then compile a map into a lit room.
3. **Movement:** walk around it with Half-Life-style movement and collision.
4. **Networking:** connect two players to a dedicated server, with the game and server each built as one executable. This completes the first milestone.
5. **Isotope Editor:** edit maps visually, import Blender models with skeletons and animations, play-test, share packages and export a game. Its commands for coding agents are built alongside each feature, starting with the first milestone.
6. **Game systems:** audio, animation blending and layers, Luau scripts, items and what else games need to build enemies and weapons.
7. **Plugins:** sandboxed WebAssembly.

The first map is written as text, by hand or by a coding agent, because the visual editor comes after the first milestone.

## License

The engine uses the MIT license, copyright 2026 Redhouane Sobaihi, and every source file names both.

Anyone may use the engine for free or paid games, as long as they keep the license notice. The Isotope Editor adds that notice to exported games automatically. Games and shared packages keep whatever license their own authors choose.
