--- Made by Isotope: `isotope-editor write-definitions` writes this file again.

--- Something in the world. Only the engine can make one.
declare extern type Entity with
end

--- Someone who plays, or did. Only the engine can make one.
declare extern type Player with
end

--- Lets the player do something that others see, such as waving, on top of how they move. It replaces the last one.
--- @param action One of the actions beside the player's model, not a key. Left out, the last one ends early
--- For: item-scripts
declare function act(action: string?): ()

--- Starts an entity, such as a door. It reacts in this step or the next.
--- @param entity Which one
--- @param player Who is behind it, for the function `user` of that entity
--- For: scripts
declare function activate(entity: Entity, player: Player?): ()

--- Starts every entity that a property made with `links` names. It still works in the step in which the entity was removed or shattered.
--- @param entity Which one
--- @param property The name of the property
--- For: scripts
declare function activate_links(entity: Entity, property: string): ()

--- Puts a box behind the last text of the block. Before the first text, it lies behind the whole block. It is as wide as the block and as high as what is in it.
--- @param color Black unless given
--- @param opacity From 0 to 1. 0.5 unless given
--- @param corner Radius of its round corners. 0 unless given
--- @param padding From its edges to the text. 6 unless given
--- For: view-scripts
declare function add_box(color: vector?, opacity: number?, corner: number?, padding: number?): ()

--- Goes on with the last text of the block in the same lines, but looks different. So a bold name can stand in front of what someone wrote.
--- @param text As in `add_text`
--- @param size That of the text before it unless given
--- @param color White unless given
--- @param font `bold`, or the name of a file in the folder `fonts`, without its ending. The normal one unless given, or if the game has no such file
--- For: view-scripts
declare function add_part(text: string, size: number?, color: vector?, font: string?): ()

--- Adds a text below the others of the block that `start_block` started. Texts of strangers are safe here, however long they are: nothing in them adds a line, changes how other texts look or is a mistake. Shows a translation as `draw_text` does.
--- @param text Ends of lines in it become spaces
--- @param size Height of the letters, from 8 to 64. 20 unless given
--- @param color Red, green and blue from 0 to 255, as in maps. White unless given
--- @param font `bold`, or the name of a file in the folder `fonts`, without its ending. The normal one unless given, or if the game has no such file
--- @param opacity Of the whole text, with its parts and its box, from 0 to 1. It keeps its room at 0. 1 unless given
--- For: view-scripts
declare function add_text(text: string, size: number?, color: vector?, font: string?, opacity: number?): ()

--- Shows glowing pieces that fly apart from a place and shrink, for less than a second. Everyone sees them, but they touch nothing and make no sound. 64 can be seen at once.
--- @param place Where in the world it begins
--- @param size How far the pieces fly, in metres, up to 50
--- @param colors 1 to 3, from the hottest in the middle to the coldest: red, green and blue from 0 to 255. From light yellow to dark red unless given
--- For: scripts
declare function burst(place: vector, size: number, colors: { vector }?): ()

--- Tells which player carries an entity, such as a crate that they picked up.
--- @param entity Which one
--- For: scripts
declare function carrier(entity: Entity): Player?

--- Ends this map after this step and starts another. What `keep` keeps goes along, and so does what the player holds if they play alone. Everything else on the new map is new. On a server it changes the map for everyone once it is loaded, which can take seconds. Until then this map goes on, but what `keep` keeps later is lost. If it fails, the game goes on and the server doesn't try this map again.
--- @param map Its file, such as `maps/next.map`
--- @param place The name of an entity on that map. The player appears where its property `place` says, or else on top of its shapes, and goes on looking and moving the same way. At a spawn unless given, and always on a server for several players
--- For: scripts
declare function change_map(map: string, place: string?): ()

--- Says which texts a property can have, so that people choose one from a list. A map with another text gets a warning.
--- @param property The name of one that `property` has added
--- @param names All of them, separated by spaces
--- @param descriptions What each of them means, in the same order
--- For: scripts
declare function choices(property: string, names: string, descriptions: { string }?): ()

--- Tells who controls an entity.
--- @param entity Which one
--- For: scripts
declare function controller(entity: Entity): Player?

--- Fades the view to a color, which then stays, as at the end of a game. View scripts and menus draw over it. `flash_screen` with the same color lets the view come back, and another `cover_screen` changes the color. Who joins later has not seen it.
--- @param color Red, green and blue from 0 to 255, as in maps
--- @param seconds How long it takes until nothing else is seen, up to 60
--- @param player Who sees it. Everyone unless given
--- For: scripts
declare function cover_screen(color: vector, seconds: number, player: Player?): ()

--- Adds an entity of any type to the world. It has no shapes, and runs from the next step on.
--- @param type The name of the type
--- @param name Its own name, if it needs one
--- For: scripts
declare function create(type: string, name: string?): Entity

--- Draws the edges of an upright box in the world, as `debug_line` does.
--- @param min Its lowest corner
--- @param max Its highest corner
--- @param color Red, green and blue from 0 to 255. White unless given
--- @param seconds How long it stays, up to 60. Only in this step unless given, which is enough for what `tick` draws each time
--- For: scripts
declare function debug_box(min: vector, max: vector, color: vector?, seconds: number?): ()

--- Writes a short text at a place in the world, as `debug_line` draws. Walls don't hide it.
--- @param place Where its middle is
--- @param text One line. What comes after 64 bytes is cut off
--- @param color Red, green and blue from 0 to 255. White unless given
--- @param seconds How long it stays, up to 60. Only in this step unless given, which is enough for what `tick` draws each time
--- For: scripts
declare function debug_label(place: vector, text: string, color: vector?, seconds: number?): ()

--- Draws a line in the world for whoever develops the game. Only players who may cheat and look at the view `scripts` see it. For all others it does nothing, so it can stay in a finished game.
--- @param from Where it starts
--- @param to Where it ends
--- @param color Red, green and blue from 0 to 255. White unless given
--- @param seconds How long it stays, up to 60. Only in this step unless given, which is enough for what `tick` draws each time
--- For: scripts
declare function debug_line(from: vector, to: vector, color: vector?, seconds: number?): ()

--- Draws a sphere in the world, as `debug_line` does.
--- @param center Its middle
--- @param radius In metres
--- @param color Red, green and blue from 0 to 255. White unless given
--- @param seconds How long it stays, up to 60. Only in this step unless given, which is enough for what `tick` draws each time
--- For: scripts
declare function debug_sphere(center: vector, radius: number, color: vector?, seconds: number?): ()

--- Fills a box on the screen, over what was drawn before.
--- @param place `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right`
--- @param width From 0
--- @param height From 0
--- @param right How far to move it to the right from there. 0 unless given
--- @param down How far to move it down. 0 unless given
--- @param color Red, green and blue from 0 to 255, as in maps. White unless given
--- @param opacity From 0, which can't be seen, to 1, which hides what is behind it. 1 unless given
--- @param corner Radius of its round corners. 0 unless given
--- For: view-scripts
declare function draw_box(place: string, width: number, height: number, right: number?, down: number?, color: vector?, opacity: number?, corner: number?): ()

--- Draws a flat picture in the 3D world that always faces the camera.
--- @param picture Material or texture name: small letters, digits, `-` and `_`, at most 32
--- @param at Where its middle is in the world
--- @param size How wide it is in metres, from 0.05 to 100
--- @param height How tall it is in metres, from 0.05 to 100. The same as `size` unless given
--- @param color Red, green and blue from 0 to 255, as in maps. White unless given
--- @param alpha How solid it is, from 0 to 1. 1 unless given
--- @param brightness How bright it is, from 0 to 100. 1 unless given
--- @param blend `alpha`, `add` or `multiply`. `alpha` unless given
--- For: view-scripts
declare function draw_sprite(picture: string, at: vector, size: number, height: number?, color: vector?, alpha: number?, brightness: number?, blend: string?): ()

--- Writes on the screen, over what was drawn before. Keeps the distance from the edges that the texts of the server have. For longer texts, or several below each other, use `start_block`.
--- @param place `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right`
--- @param text At most 150 bytes in 6 lines
--- @param right How far to move it to the right from there. 0 unless given
--- @param down How far to move it down. 0 unless given
--- @param size Height of the letters, from 8 to 64. 20 unless given
--- @param color Red, green and blue from 0 to 255, as in maps. White unless given
--- @param font `bold`, or the name of a file in the folder `fonts`, without its ending. The normal one unless given, or if the game has no such file
--- For: view-scripts
declare function draw_text(place: string, text: string, right: number?, down: number?, size: number?, color: vector?, font: string?): ()

--- Names the type of entity that this script defines. Comes before the other functions.
--- @param name What maps call it
--- @param description What it does
--- For: scripts
declare function entity_type(name: string, description: string): ()

--- Tells whether an entity is still in the world.
--- @param entity Which one
--- For: scripts
declare function exists(entity: Entity): boolean

--- Finds an entity by its name. If several have it, this is the oldest.
--- @param name The name in the map
--- For: scripts
declare function find(name: string): Entity?

--- Finds every entity with a name, the oldest first. At most 1000.
--- @param name The name in the map
--- For: scripts
declare function find_all(name: string): { Entity }

--- Finds every entity of a type, the oldest first. At most 1000.
--- @param type The name of the type
--- For: scripts
declare function find_type(type: string): { Entity }

--- Shows a light for a moment, which fades evenly and casts no shadows. 32 can be seen at once, and then the oldest ends.
--- @param carrier A place in the world where it stays, or what it moves along with, as for `set_light`
--- @param seconds Until it is dark again, up to 10
--- @param radius Where its light ends, in metres, from 0.1 to 50
--- @param color Red, green and blue from 0 to 255. White unless given
--- @param brightness As for a [`light` of a map](maps.md#light), up to 100. 1 unless given
--- @param offset How far it is from the eyes of a player, in metres: forward, to the left and up, as they look. For an entity, from the middle of its shapes: along the axes of the map, and turning with them. For anything else, along these axes
--- For: scripts
declare function flash_light(carrier: any, seconds: number, radius: number, color: vector?, brightness: number?, offset: vector?): ()

--- Fills the view with a color, which then fades out. No player sees more than 3 flashes in a second, because that is dangerous for some.
--- @param color Red, green and blue from 0 to 255, as in maps
--- @param seconds How long it takes to fade out, up to 60
--- @param player Who sees it. Everyone unless given
--- For: scripts
declare function flash_screen(color: vector, seconds: number, player: Player?): ()

--- Moves the shapes of an entity along a path, as a `train` goes. They speed up, and slow down in time. From anywhere else they get to the nearest place on the path at once, so the map should put them on it, looking where it leads. The middle of their lowest side follows the path. Call it again for another distance or speed on the way: nothing jerks, unless they have to turn back. With another path, they go on along that just as smoothly if `path_shared` tells a distance, and otherwise get there at once and start anew. They stop if something is in the way. Without a distance they go to the end of the path, or to its start with a negative speed. On a closed path they then go round and round, until another call says where to stop.
--- @param entity One with shapes
--- @param path The name of a path of the map
--- @param speed The fastest they get, in metres per second. Without a distance, a negative one leads back to the start of the path
--- @param distance Where they stop, in metres from the start of the path, as `path_distance` tells it. Unless given, the end of the path that the speed leads to, or never on a closed one
--- @param gain How much faster or slower they get, in metres per second each second. 1 unless given
--- @param delay Seconds until they start, if they stand still. With 0.25, distant players see even the start smoothly
--- @param faces How they turn with the path: `nowhere`, `sides`, or `everywhere`, which is also uphill and downhill and what they do unless given
--- @param axles How far apart the two places are that stay on the path, in metres. Only the middle unless given
--- For: scripts
declare function follow_path(entity: Entity, path: string, speed: number, distance: number?, gain: number?, delay: number?, faces: string?, axles: number?): ()

--- Reads a property of any entity.
--- @param entity Which one
--- @param property The name of the property
--- For: scripts
---
--- Reads a number that `state` has declared.
--- @param name As in `state`
--- For: item-scripts
declare get: ((entity: Entity, property: string) -> any) & ((name: string) -> number)

--- Reads one of the last texts that a script on the server sent to this player with `send_text`. Strangers can have written the text and the name, so be ready for anything. `add_text` and `add_part` can show all of them. `draw_text` fails for more than 150 bytes, and `translate` for a text with `{` and `}` in it.
--- @param place 1 for the newest, 2 for the one before it, and so on
--- For: view-scripts
declare function heard_text(place: number): (string?, number?, string?, string?, number?)

--- Tells whether the player holds the key of an action. Never while they carry something else, and then not until they let go of the key.
--- @param action One of the actions of the project
--- For: item-scripts
declare function held(action: string): boolean

--- Hides the shapes of an entity from the end of this step on. Players can't see, touch or use them, and `trace` passes through. The entity itself goes on, and can still be activated and moved.
--- @param entity One with shapes
--- For: scripts
declare function hide(entity: Entity): ()

--- Chooses the icon of this type in the editor. One that the editor doesn't know changes nothing.
--- @param name Such as `lightbulb`
--- For: scripts
declare function icon(name: string): ()

--- Tells whether a player holds the key of one of the game's own actions, also if that was only for a moment since the last step.
--- @param player Which one
--- @param action Its name in the file of the game's controls. It has neither `does` nor `request` there
--- For: scripts
---
--- Tells whether this player holds the key of one of the game's own actions, also if that was only for a moment since the last call of `draw`.
--- @param action Its name in the file of the game's controls. It has neither `does` nor `request` there
--- For: view-scripts
declare is_held: ((player: Player, action: string) -> boolean) & ((action: string) -> boolean)

--- Tells whether a script has hidden an entity.
--- @param entity One with shapes
--- For: scripts
declare function is_hidden(entity: Entity): boolean

--- Tells whether this player wants no texts from another one. A menu can change that.
--- @param number As in `players`
--- For: view-scripts
declare function is_muted(number: number): boolean

--- Tells whether a player is still there. The other functions fail for one who has left.
--- @param player Which one
--- For: scripts
declare function is_playing(player: Player): boolean

--- Keeps a value for the whole game: on the next maps, and in saved games. All scripts share these values, up to 256.
--- @param name Up to 32 small letters, digits, `-` and `_`
--- @param value A number, a vector, true or false, or a text of up to 256 bytes. Forgets the name unless given
--- For: scripts
declare function keep(name: string, value: any): ()

--- Tells a value that `keep` has kept, on this map or an earlier one.
--- @param name Up to 32 small letters, digits, `-` and `_`
--- For: scripts
declare function kept(name: string): any

--- Tells which key does something now, to write it on the screen.
--- @param action The name of any action in the file of the game's controls
--- For: view-scripts
declare function key_of(action: string): string?

--- Turns the item in the player's own view for a moment. It changes neither the aim nor what others see.
--- @param up Degrees, from -90 to 90
--- @param left Degrees, from -90 to 90
--- @param seconds Until it is back, from 0 to 2
--- For: item-scripts
declare function kick(up: number, left: number, seconds: number): ()

--- Lets something fly, such as a ball or a paper plane. The first thing that it hits ends its flight, unless it bounces, and it ends after a minute at the latest. What it does besides is up to its owner. 64 can fly at once, and then the oldest ends.
--- @param model `ball` for the model `models/ball.glb`: small letters, digits, `-` and `_`, at most 32. Its front, -Y, points where it flies
--- @param from Where it starts, outside all shapes
--- @param speed In metres per second, at most 200 in all
--- @param seconds When its flight ends by itself. After a minute unless given
--- @param bounces It bounces off whatever it hits, and comes to rest. No unless given
--- @param falls Yes unless given
--- @param player Whom it passes through for the first quarter of a second, because they launch it
--- @param owner Whose script hears of it, with `flight_hit` and `flight_ended`
--- For: scripts
declare function launch(model: string, from: vector, speed: vector, seconds: number?, bounces: boolean?, falls: boolean?, player: Player?, owner: Entity?): number

--- Adds a property with the names of entities that this one activates.
--- @param property Its name
--- @param description What it is for
--- For: scripts
declare function links(property: string, description: string): ()

--- Goes on from a saved game after this step, for example when the player has died. Only for someone who plays alone. If there is no such game, nothing happens.
--- @param name The newest unless given
--- For: scripts
declare function load_game(name: string?): ()

--- Writes a line to the log of the server, for whoever makes the game. The log also names the file and the line of the script.
--- @param text What to write
--- For: scripts
---
--- Writes a line to the log of this player's game, with the file and the line of the script.
--- @param text At most 1024 bytes
--- For: view-scripts
declare function log(text: string): ()

--- Says what a property stands for, so that people can choose it in a better way than by writing it.
--- @param property The name of one that `property` has added
--- @param meaning For a text: `material`, `sound`, `music`, `model`, `path` for a path of the map, or `action` for an action of the game's own, by its name in the controls. For a vector: `color` with red, green and blue from 0 to 255, `place` for one in the map, or `way` for one from the entity to somewhere else. For a number: `facing`, a direction in degrees
--- For: scripts
declare function means(property: string, meaning: string): ()

--- Moves the shapes of an entity in a straight line. They stop if something is in the way. Without a speed they are there at the end of this step, without a sound and without pushing or carrying anyone. If a player is in that place, they stay hidden until it is free.
--- @param entity Which one
--- @param offset In metres from where the map puts them
--- @param speed Metres per second. At once unless given
--- @param delay Seconds until they start. With 0.25, distant players see even the start smoothly
--- For: scripts
declare function move_to(entity: Entity, offset: vector, speed: number?, delay: number?): ()

--- Tells the name of an entity.
--- @param entity Which one
--- For: scripts
declare function name(entity: Entity): string

--- Says that this type does nothing without shapes in the map, so that a map without them gets a warning.
--- For: scripts
declare function needs_shapes(): ()

--- Tells how far the shapes of an entity are from where the map puts them.
--- @param entity Which one
--- For: scripts
declare function offset(entity: Entity): vector

--- Tells which menu of the game is open. What scripts draw lies below it, so leave out what would disturb there.
--- For: view-scripts
declare function open_menu(): string?

--- Tells what this player holds.
--- For: view-scripts
declare function own_item(): string?

--- Tells which of the `players` this one is.
--- For: view-scripts
declare function own_number(): number?

--- Tells where this player is.
--- For: view-scripts
declare function own_place(): vector

--- Tells how fast this player moves, and where to.
--- For: view-scripts
declare function own_speed(): vector

--- Reads a number that the script of the item in the hand of this player keeps.
--- @param name As in `state` of that script
--- For: view-scripts
declare function own_state(name: string): number?

--- Tells whether a path of the map is closed: its end leads on to its start, so what follows it can go round and round.
--- @param path The name of a path of the map
--- For: scripts
declare function path_closed(path: string): boolean

--- Tells how far along a path the shapes of an entity are. Each round counts while they follow a closed one. If they don't follow it, this is the nearest distance to them.
--- @param entity One with shapes
--- @param path The name of a path of the map
--- For: scripts
declare function path_distance(entity: Entity, path: string): number

--- Tells how long a path of the map is.
--- @param path The name of a path of the map
--- For: scripts
declare function path_length(path: string): number

--- Tells how far from its start a path is nearest to a place.
--- @param path The name of a path of the map
--- @param place In the map
--- For: scripts
declare function path_nearest(path: string, place: vector): number

--- Tells which place on a path is this far from its start, and where the path leads there. An open path stops at its ends, and a closed one goes on and on.
--- @param path The name of a path of the map
--- @param distance In metres
--- For: scripts
declare function path_place(path: string, distance: number): (vector, vector)

--- Tells how far along another path the shapes of an entity are, if `follow_path` can lead them on along it now without a jerk. That is so if both paths are the same, and lead the same way, everywhere between the first and the last of them and of all that follow them. So a train with wagons can take another track before the two part.
--- @param entity One that follows a path
--- @param path The name of a path of the map
--- For: scripts
declare function path_shared(entity: Entity, path: string): number?

--- Tells how fast the shapes of an entity go along the path that they follow now, also while they speed up or brake.
--- @param entity One with shapes
--- For: scripts
declare function path_speed(entity: Entity): number

--- Tells where an entity with shapes is in the world.
--- @param entity Which one
--- For: scripts
declare function place(entity: Entity): vector

--- Places a flat picture on a surface for every player to see, cut at its edges. If the surface has a material surface name such as `metal`, the client first tries `<picture>_<surface>` and otherwise uses `<picture>`. All scripts together can place 32 in a step.
--- @param picture Material or texture name, such as `scorch` or `spray`: small letters, digits, `-` and `_`, at most 32
--- @param at Where on the surface to place it
--- @param surface Straight out of the surface, as from `trace`
--- @param size Width and height in metres, from 0.02 to 20. 0.3 unless given
--- @param entity Entity with shapes that the mark moves with, as from `trace`
--- @param turn Turns the mark around `surface`, in degrees. 0 unless given
--- For: scripts
declare function place_mark(picture: string, at: vector, surface: vector, size: number?, entity: Entity?, turn: number?): ()

--- Plays a sound of the project once, for every player near it. All scripts together can start 8 in a step, and more are left out.
--- @param sound `alarm` for the file `sounds/alarm.wav`: small letters, digits, `-` and `_`, at most 32. Without the file there is silence
--- @param at A place in the world, or an entity with shapes, for where it is now
--- @param distance How many metres away it becomes silent, up to 1000. 22 unless given
--- @param material What it is heard on, as `trace` returns it: if the project has [another sound](materials.md#surfaces-for-sounds-and-effects) for that, it plays instead
--- For: scripts
---
--- Plays a sound where the player is, for everyone near. A script can play 4 in a step.
--- @param sound `click` for the file `sounds/click.wav`. Without the file there is silence
--- @param distance How many metres away it becomes silent, from 0.1 to 1000. 22 unless given
--- For: item-scripts
---
--- Plays a sound that only this player hears. Only 4 new ones are heard in a step, 32 different ones in a game, and none without its file.
--- @param name The file in the folder `sounds`, without its ending
--- For: view-scripts
declare function play_sound(sound: string, at: any, distance: number?, material: string?): ()

--- Lets a player do something that others see, such as waving, on top of how they move. It replaces the last one.
--- @param player Which one
--- @param action One of the actions in the text file beside the model of the players. Nothing ends the last one
--- For: scripts
declare function player_animate(player: Player, action: string?): ()

--- Tells which entity a player carries. What they hold as an item, from `player_hold`, does not count.
--- @param player Which one
--- For: scripts
declare function player_carries(player: Player): Entity?

--- Reads what a script on the server puts beside the name of a player with `set_column`, such as points.
--- @param number As in `players`
--- @param column As in `set_column`
--- For: view-scripts
declare function player_column(number: number, column: string): any

--- Lets a player control an entity instead of themselves, such as a camera or a crane, until they leave, the entity is gone or a script ends it. They stand still meanwhile and hold nothing that reacts to keys. What the entity does is up to its script, with `player_look`, `player_wish`, `is_held` and `was_pressed`. The use key reaches the entity as `used`, wherever the player looks, even if the map says `use false`. Calling this again for the same entity only changes their view.
--- @param player Which one
--- @param entity What they control, instead of what they did before. Nothing ends it
--- @param camera The place from where they see, which then moves and turns with the entity. The direction stays up to them. At the end, they look where they did before. Unless given, they see as always
--- @param direction Where they look at first, and the middle of what the next two allow. As before unless given
--- @param aside How far they can look to each side of it, in degrees. All around unless given
--- @param upward The same up and down. As far as always unless given
--- For: scripts
declare function player_control(player: Player, entity: Entity?, camera: vector?, direction: vector?, aside: number?, upward: number?): boolean

--- Tells what a player controls.
--- @param player Which one
--- For: scripts
declare function player_controls(player: Player): Entity?

--- Tells how long the connection of a player takes, there and back.
--- @param player Which one
--- For: scripts
---
--- Tells how long the connection of a player takes, there and back.
--- @param number As in `players`
--- For: view-scripts
declare player_delay: ((player: Player) -> number) & ((number: number) -> number?)

--- Lets a player go limp, so that their body falls and rolls like a thing, or pushes one who has fallen already. Their keys don't move them then, and they are in nobody's way, until `player_rise` or `teleport` lets them stand again. When that happens, and what it means, is up to the game. 1024 pushes count in a step.
--- @param player Which one
--- @param push Speed on top of their own, in metres per second, at most 1000 in all. None unless given. No part gets faster than 40
--- @param at Only the part of the body nearest to this place gets the push, like a blow. All parts unless given
--- For: scripts
declare function player_fall(player: Player, push: vector?, at: vector?): boolean

--- Tells whether a player has fallen, and where they lie.
--- @param player Which one
--- For: scripts
declare function player_fallen(player: Player): vector?

--- Puts something into the hand of a player, where others see it, instead of what was there. If the item has a [script of its own](item-scripts.md), that begins with its first values, also when the player already held the same one.
--- @param player Which one
--- @param item `wrench` for the model `models/wrench.glb`: small letters, digits, `-` and `_`, at most 32. Nothing takes it away
--- For: scripts
declare function player_hold(player: Player, item: string?): ()

--- Tells what a player holds.
--- @param player Which one
--- For: scripts
declare function player_holds(player: Player): string?

--- Leaves a limp body behind that looks as the player does now. It belongs to nobody, and nothing happens to the player. When to do that, and what the body means, is up to the game. 16 can lie around at once, and then the oldest goes.
--- @param player Which one
--- @param seconds When it goes, from 0 to 600
--- @param push As in `player_fall`
--- @param at Only the part of the body nearest to this place gets the push, like a blow. All parts unless given
--- For: scripts
declare function player_leave_body(player: Player, seconds: number, push: vector?, at: vector?): boolean

--- Takes what a player carries out of their hands, without throwing it. It is then where they held it, and goes on from there as its type decides: a `pushable` falls. They can pick it up again at once, so when they may is up to the game.
--- @param player Which one
--- For: scripts
declare function player_let_go(player: Player): Entity?

--- Tells where a player looks.
--- @param player Which one
--- For: scripts
declare function player_look(player: Player): vector

--- Tells what a player is called. Two players never have the same name at a time, but names can look alike, and everyone can choose any. So never decide by a name who may do something.
--- @param player Which one
--- For: scripts
---
--- Tells what a player is called. They chose it, so it can be anything.
--- @param number As in `players`
--- For: view-scripts
declare player_name: ((player: Player) -> string) & ((number: number) -> string?)

--- Tells where a player is.
--- @param player Which one
--- For: scripts
declare function player_place(player: Player): (vector, vector)

--- Lets a player who has fallen stand up at once, at the nearest place with room, at most a metre from the middle of their body. Without room, nothing happens, and the script can try again in a later step. Nobody stands up by themselves: when they do is up to the game.
--- @param player Which one
--- For: scripts
declare function player_rise(player: Player): boolean

--- Tells how fast a player moves, and where to.
--- @param player Which one
--- For: scripts
declare function player_speed(player: Player): vector

--- Follows a straight line from the eyes of a player to the first thing it hits, as `trace` does. But the other players are where this player saw them, up to half a second ago, because it takes time until news get to a player and back. So it hits whom they aimed at. It never hits the player themselves.
--- @param player From whose eyes
--- @param direction Where to, with any length but 0, such as from `player_look`
--- @param distance How far in metres, more than 0 and up to 1000
--- For: scripts
declare function player_trace(player: Player, direction: vector, distance: number): (vector?, vector?, Entity?, Player?, string?, string?)

--- Tells how deep a player is in water, slime or lava.
--- @param player Which one
--- For: scripts
declare function player_water(player: Player): (number, number, string?)

--- Tells where a player wants to go with their keys, also while they can't.
--- @param player Which one
--- For: scripts
declare function player_wish(player: Player): (number, number)

--- Lists everyone who plays, or only those near a place.
--- @param near A place in the world. The list then begins with whoever is closest to it
--- @param distance How close their body has to be to `near`, in metres. Any distance unless given
--- For: scripts
---
--- Lists everyone in the game, also those whom this player can't see. Each has a number, which nobody else gets later.
--- For: view-scripts
declare players: ((near: vector, distance: number?) -> { Player }) & (() -> { any })

--- Tells whether the player has just begun to hold the key of an action. A key that was held before they took the item doesn't count.
--- @param action One of the actions of the project
--- For: item-scripts
declare function pressed(action: string): boolean

--- Adds a property that maps can set.
--- @param property Its name
--- @param default What it is at first, which also decides its kind. Nothing for an entity
--- @param description What it is for
--- For: scripts
declare function property(property: string, default: any, description: string): ()

--- Gives a player more speed at the end of this step, on top of their own. On the ground it wears off within a second. To lift them off the ground takes more than 4.6 upwards. If they have fallen, all parts of their body get it.
--- @param player Which one
--- @param speed In metres per second
--- For: scripts
declare function push(player: Player, speed: vector): ()

--- Puts the shapes of an entity on a path at once, this far from its start, where they stand still. All that follow them come along, as far behind as before. Nobody is carried there or pushed: whoever rides stays where they are, and shapes wait to appear where a player is inside them. `arrived` is not called.
--- @param entity One with shapes
--- @param path The name of a path of the map
--- @param distance In metres from the start of the path, as `path_distance` tells it. On an open path, the nearest one where all of them have room
--- @param faces As for `follow_path`
--- @param axles As for `follow_path`
--- For: scripts
declare function put_on_path(entity: Entity, path: string, distance: number, faces: string?, axles: number?): ()

--- Picks a random number.
--- @param low The smallest it can be
--- @param high It stays below this
--- For: scripts
declare function random(low: number, high: number): number

--- Says which numbers make sense for a property, or for each part of a vector. A map can still have others, so the script has to cope with them.
--- @param property The name of one that `property` has added
--- @param low The smallest. Any unless given
--- @param high The largest. Any unless given
--- For: scripts
declare function range(property: string, low: number?, high: number?): ()

--- Finds the players and entities near a place that nothing hides, the nearest first. All scripts together can follow 1024 lines in a step to find out what is hidden, 1 to 4 for most bodies, and then nothing else is found.
--- @param place A place in the world, or an entity with shapes, for the middle of where it is now. Its own shapes then hide nothing
--- @param radius How close the nearest part of their body has to be, in metres, up to 50
--- For: scripts
declare function reach(place: any, radius: number): ({ Entity }, { number }, { Player }, { number })

--- Takes an entity and its shapes out of the world.
--- @param entity Which one
--- For: scripts
declare function remove(entity: Entity): ()

--- Asks for something that a button of a menu can do, such as opening a menu, but not join a server. All view scripts together can ask 4 times a second. More is left out.
--- @param what As in menus, such as `open map` or `press flare`
--- For: view-scripts
declare function request(what: string): ()

--- Lists the players who stand on the shapes of an entity.
--- @param entity One with shapes
--- For: scripts
declare function riders(entity: Entity): { Player }

--- Saves the game after this step, instead of what was saved under the same name. Only for someone who plays alone. On a server for several players it does nothing.
--- @param name The game chooses it, such as `quick`
--- For: scripts
declare function save_game(name: string): ()

--- Tells how large the window of this player is now, in the units of everything that scripts draw. Texts, boxes and blocks keep 20 from its edges, so a box at `top left` begins at 20 and 20, and the middle of the screen is at half of both. Ask each time, because players change their windows.
--- For: view-scripts
declare function screen_size(): (number, number)

--- Sends a line to players, such as one that a script heard of with `said`. The view scripts and menus of the game show it, and without them nobody sees it. 256 can be sent in a step, and more are left out.
--- @param text One line. What comes after 200 bytes is cut off, and nothing is sent if there is nothing to read in it
--- @param from Who wrote it. Nothing if the game itself says it. From someone who has left, nothing is sent
--- @param to A player or a list of players. Those who have left are skipped, and an empty list is nobody. Whoever wrote the text only gets it if they are in it. Everyone unless given
--- @param channel What the game calls this kind of text, such as `team`: up to 32 small letters, digits, `-` and `_`. None unless given
--- For: scripts
declare function send_text(text: string, from: Player?, to: any, channel: string?): ()

--- Tells what the owner of the server chose for a rule of the game, in the settings of the server under `[rules]`. The game gives each rule its name and its meaning. Nothing if the owner didn't set it, and always for someone who plays alone, so add the usual value with `or`. For a rule that can be `false`, compare with `nil` instead.
--- @param name Up to 32 small letters, digits, `-` and `_`
--- For: scripts
declare function server_rule(name: string): any

--- Changes a property of any entity. It keeps its kind. Only the script of a type can change what it added with `state`. For the state of another type, `tell` a message that its script hears with `told`, or make it a `property` there.
--- @param entity Which one
--- @param property The name of the property
--- @param value Nothing for no entity
--- For: scripts
---
--- Changes a number that `state` has declared.
--- @param name As in `state`
--- @param value About 7 digits are kept
--- For: item-scripts
declare set: ((entity: Entity, property: string, value: any) -> ()) & ((name: string, value: number) -> ())

--- Puts a value beside the name of a player in lists of players, such as points. The game of everyone is told it, also of those who can't see the player. It ends when the player leaves, and a saved game does not keep it.
--- @param player Which one
--- @param column What view scripts and menus call it: up to 32 small letters, digits, `-` and `_`. A player can have 8
--- @param value A number, true or false, or a text of up to 32 bytes. Nothing takes it away
--- For: scripts
declare function set_column(player: Player, column: string, value: any): ()

--- Gives something a light that moves along with it, until `take_light` or until it is gone. Each has one at most, so this replaces the last one. It casts no shadows. 64 can shine at once, counting each `moving_light` of the map, and one more is a mistake. Setting the same one again changes nothing.
--- @param carrier A player, an entity with shapes, or the number of a flight from `launch`
--- @param radius Where its light ends, in metres, from 0.1 to 50
--- @param color Red, green and blue from 0 to 255. White unless given
--- @param brightness As for a [`light` of a map](maps.md#light), up to 100. 1 unless given
--- @param angle Makes it a spotlight, this wide from edge to edge: 1 to 170 degrees. It shines all around unless given
--- @param direction Where a spotlight points, with the axes of `offset`. Along the first one unless given, which for a player is where they look
--- @param offset How far it is from the eyes of a player, in metres: forward, to the left and up, as they look. For an entity, from the middle of its shapes: along the axes of the map, and turning with them. For anything else, along these axes
--- For: scripts
declare function set_light(carrier: any, radius: number, color: vector?, brightness: number?, angle: number?, direction: vector?, offset: vector?): ()

--- Changes how the lights that belong to an entity shine, from the end of this step on. A `lamp` decides this itself: set its `on` and `pattern` instead.
--- @param entity One that lights of the map name
--- @param pattern 1 to 32 letters, ten for each second, again and again: from `a` for dark to `z` for as bright as the map says. `z` is on, `a` is off, and `zzzazzaz` flickers
--- For: scripts
declare function set_shine(entity: Entity, pattern: string): ()

--- Gives something a sound that goes on without a pause and moves along with it, until `take_sound` or until it is gone. Each has one at most. Setting another volume or distance changes the one that is heard, without starting it again, and setting the same one again changes nothing. 128 can go on at once, counting each `sound_source` of the map, and one more is a mistake.
--- @param carrier A player, an entity with shapes, or the number of a flight from `launch`
--- @param sound As for `play_sound`
--- @param distance How many metres away it becomes silent, up to 1000. 22 unless given
--- @param volume From 0 for silent to 1 for as loud as the file. 1 unless given
--- @param fade How many seconds it takes to come, to go and to change, up to 60. 0.5 unless given
--- For: scripts
declare function set_sound(carrier: any, sound: string, distance: number?, volume: number?, fade: number?): ()

--- Changes how strong the wind, conveyors, jump pads and currents are that an entity switches. It begins a quarter of a second later, so that every player feels it at the same moment as they see it. To change it slowly, say how long it takes instead of calling this again and again. A `flow` and a `rotor` decide this themselves: activate them, or set the `strength` of a flow.
--- @param entity One that forces or water of the map name
--- @param strength From -1 to 1: 1 is as strong as the map says, 0 is off, and less than 0 goes the other way
--- @param seconds How long the change takes, from 0 to 600. 0 by default
--- For: scripts
declare function set_strength(entity: Entity, strength: number, seconds: number?): ()

--- Calls the script's function `timer` once, after some time. Each entity has one timer, so this replaces what was set before.
--- @param entity One of the script's own type
--- @param seconds How long. Stops the timer unless given
--- For: scripts
declare function set_timer(entity: Entity, seconds: number?): ()

--- Reads a setting of the engine or of the game, as this player has it.
--- @param name Such as `volume`
--- For: view-scripts
declare function setting(name: string): any

--- Shakes the view of players near a place, less with the distance and the time. Where they aim and walk stays the same.
--- @param place Where in the world it is strongest
--- @param strength How far the view turns there, in degrees, up to 10. 1 is a lot already
--- @param seconds How long it takes to calm down, up to 60
--- @param distance How many metres away nothing shakes, up to 1000. 22 unless given
--- For: scripts
declare function shake_screen(place: vector, strength: number, seconds: number, distance: number?): ()

--- Lets the game of every player know a property added before, so that view scripts can read it with `shared_value`. It only works for entities with a name, and not for references to entities. Players get nothing in place of a text longer than 128 bytes.
--- @param property Its name
--- For: scripts
declare function share(property: string): ()

--- Reads a property of an entity, if its type shares it with `share` on the server.
--- @param entity The name of the entity in the map
--- @param property The name of the property
--- For: view-scripts
declare function shared_value(entity: string, property: string): any

--- Like `remove`, but players see and hear its shapes break into pieces. What comes back later is only hidden, until `show`. Otherwise the entity is gone at once, so read its properties first; `activate_links` still works in the same step.
--- @param entity Which one
--- @param comes_back Hides its shapes as `hide` does, and keeps the entity. No unless given
--- For: scripts
declare function shatter(entity: Entity, comes_back: boolean?): ()

--- Tells how the lights that belong to an entity shine.
--- @param entity One that lights of the map name
--- For: scripts
declare function shine(entity: Entity): string

--- Shows the shapes of an entity again after `hide`. While a player is in their place they stay away, so that nobody is trapped in them.
--- @param entity One with shapes
--- For: scripts
declare function show(entity: Entity): ()

--- Writes a line in the upper middle of the screen. The last 3 are shown. The same text again only stays longer.
--- @param text At most 200 bytes. Control characters are left out
--- @param seconds How long it stays, up to 60
--- @param player Who sees it. Everyone unless given
--- For: scripts
declare function show_message(text: string, seconds: number, player: Player?): ()

--- Keeps a text on the screen, such as a score, until it is replaced or taken away. Players who join later see it too.
--- @param place `top left`, `top`, `top right`, `bottom left`, `bottom` or `bottom right`
--- @param text At most 150 bytes in 6 lines. Without one, the place is empty again
--- @param player Who sees it, instead of the text for everyone in this place. Everyone unless given
--- For: scripts
declare function show_text(place: string, text: string?, player: Player?): ()

--- Reads what a script on the server keeps on the screen with `show_text`.
--- @param place `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right`
--- For: view-scripts
declare function shown_text(place: string): string?

--- Tells how large the shapes of an entity are, so that a script need not know the map.
--- @param entity Which one
--- For: scripts
declare function size(entity: Entity): (vector, vector)

--- Starts a block of texts below each other, which `add_text` adds. The engine breaks their lines between words and stacks them, so a script needs no sizes. A block at the top of the screen grows down, and one at the bottom grows up, so that the newest text is always the lowest. It lies over what was drawn before, and under what is drawn later.
--- @param place `top left`, `top`, `top right`, `middle`, `bottom left`, `bottom` or `bottom right`
--- @param width Of the block with its boxes, from 1
--- @param right How far to move it to the right from there. 0 unless given
--- @param down How far to move it down. 0 unless given
--- @param gap Between two texts. 4 unless given
--- @param height What it can have at most. The oldest texts that don't fit are left out. As high as the screen unless given
--- @param align Where the lines lie in the width: `start`, which is the left side except for languages that are read from the right, `middle` or `end`. `start` unless given
--- For: view-scripts
declare function start_block(place: string, width: number, right: number?, down: number?, gap: number?, height: number?, align: string?): ()

--- Adds a property that maps can't set. Everything that an entity has to remember belongs in one, because variables of the script are lost when it starts again.
--- @param property Its name
--- @param default What it is at first, which also decides its kind. Nothing for an entity
--- @param description What it is for
--- For: scripts
---
--- Declares a number that the engine keeps for each player who holds the item. Only works outside functions, at most 8 times.
--- @param name Small letters, digits, `-` and `_`, at most 32
--- @param value What it is when a player takes the item
--- For: item-scripts
declare state: ((property: string, default: any, description: string) -> ()) & ((name: string, value: number) -> ())

--- Tells how strong the forces and currents that an entity switches are now.
--- @param entity One that forces or water of the map name
--- For: scripts
declare function strength(entity: Entity): number

--- Gives an entity a blow. Its script hears of it with `struck`, a `breakable` breaks, and a `pushable` gets the push. 1024 blows count in a step.
--- @param entity Which one
--- @param strength What that means is up to the game, from 0 to 1000000. Nothing breaks from 0
--- @param push Speed that it gets, in metres per second. None unless given
--- @param player Who is behind it, if anyone
--- For: scripts
declare function strike(entity: Entity, strength: number, push: vector?, player: Player?): ()

--- Takes away the light that `set_light` gave. Without one, nothing happens.
--- @param carrier As for `set_light`
--- For: scripts
declare function take_light(carrier: any): ()

--- Ends the sound that `set_sound` gave, which fades out. Without one, nothing happens.
--- @param carrier As for `set_sound`
--- For: scripts
declare function take_sound(carrier: any): ()

--- Puts a player somewhere at once, standing still. Use `push` afterwards to give them speed. They need room there: without it, nothing happens, and the script can try again in a later step. Other functions find them there from now on. If they have fallen, they stand up there.
--- @param player Which one
--- @param place Where their feet arrive
--- @param direction Where they look then, seen from above. As before unless given
--- For: scripts
declare function teleport(player: Player, place: vector, direction: vector?): boolean

--- Tells something to every entity whose script has a function `told`, also to this one. That gets the message and the values, once and in order, in this step or the next. The last 1024 messages wait for whoever has not heard them.
--- @param message What the scripts of the game call it, in 1 to 64 bytes
--- @param a Any value but a list. A text can have 256 bytes
--- @param b Any value but a list. A text can have 256 bytes
--- @param c Any value but a list. A text can have 256 bytes
--- @param d Any value but a list. A text can have 256 bytes
--- @param e Any value but a list. A text can have 256 bytes
--- @param f Any value but a list. A text can have 256 bytes
--- @param g Any value but a list. A text can have 256 bytes
--- @param h Any value but a list. A text can have 256 bytes
--- For: scripts
---
--- Sends a message to the scripts on the server, which decide what happens in the world. Those that have a function `told` get the message, the player and the values. A script can send 8 in a step.
--- @param message A name: small letters, digits, `-` and `_`, at most 32
--- @param a Left out, or a number, a vector, yes or no, or a text of at most 64 bytes
--- @param b Left out, or a number, a vector, yes or no, or a text of at most 64 bytes
--- @param c Left out, or a number, a vector, yes or no, or a text of at most 64 bytes
--- @param d Left out, or a number, a vector, yes or no, or a text of at most 64 bytes
--- @param e Left out, or a number, a vector, yes or no, or a text of at most 64 bytes
--- @param f Left out, or a number, a vector, yes or no, or a text of at most 64 bytes
--- @param g Left out, or a number, a vector, yes or no, or a text of at most 64 bytes
--- @param h Left out, or a number, a vector, yes or no, or a text of at most 64 bytes
--- For: item-scripts
declare function tell(message: string, a: any, b: any, c: any, d: any, e: any, f: any, g: any, h: any): ()

--- Tells how wide a text is in one line, as `draw_text`, `add_text` and `add_part` write it: in the language of this player if the game has a translation of the whole text, and with the same font. It depends on the fonts, the language and the window, so ask each time. Strangers can have written the text, so any text works.
--- @param text One line. Of a longer one, only the first 1024 bytes count
--- @param size Height of the letters, from 8 to 64. 20 unless given
--- @param font `bold`, or the name of a file in the folder `fonts`, without its ending. The normal one unless given, or if the game has no such file
--- For: view-scripts
declare function text_width(text: string, size: number?, font: string?): number

--- Turns the item in the player's own view, until the script turns it again. `tilt(0, 0)` holds it as usual.
--- @param up Degrees, from -90 to 90
--- @param left Degrees, from -90 to 90
--- For: item-scripts
declare function tilt(up: number, left: number): ()

--- Tells how long the world has been running.
--- For: scripts
---
--- Tells how long the game has been running on this computer.
--- For: view-scripts
declare function time(): number

--- Follows a straight line to the first thing it hits: a player, or shapes of the map or an entity. It passes through whatever it starts in, so it can start at `place(self)` or at the eyes of a player.
--- @param from Where it starts, at most 1000 metres from the middle of the map
--- @param to Where it ends, also at most 1000 metres from there
--- For: scripts
declare function trace(from: vector, to: vector): (vector?, vector?, Entity?, Player?, string?)

--- Returns a text in the language of this player, or as it is if the game has no translation of it. `draw_text` does this by itself for texts without changing parts.
--- @param text Such as `{count} of {all} coins`
--- @param values Numbers and texts for its changing parts, in the order that `text` has them in
--- For: view-scripts
declare function translate(text: string, values: { any }?): string

--- Turns the shapes of an entity around a line. They stop if something is in the way. Without a speed they are there at the end of this step, without a sound and without pushing or carrying anyone. If a player is in that place, they stay hidden until it is free.
--- @param entity Which one
--- @param degrees From how the map puts them. Seen against the axis, to the left. Negative to the right. Can be more than a whole turn
--- @param speed Degrees per second. At once unless given. No part goes faster than 36 metres per second
--- @param delay Seconds until they start. With 0.25, distant players see even the start smoothly
--- @param hinge A place on the line, where the map puts it. The middle of the shapes unless given
--- @param axis The direction of the line that they turn around. Upright unless given
--- For: scripts
declare function turn_to(entity: Entity, degrees: number, speed: number?, delay: number?, hinge: vector?, axis: vector?): ()

--- Tells how far the shapes of an entity are turned from how the map puts them.
--- @param entity Which one
--- @param axis The direction of the line that they turn around. Upright unless given
--- For: scripts
declare function turned(entity: Entity, axis: vector?): number

--- Tells the type of an entity.
--- @param entity Which one
--- For: scripts
declare function type_of(entity: Entity): string

--- Says what the numbers of a property count, and by how much they usually change.
--- @param property The name of one that `property` has added
--- @param unit Such as `m`, `m/s`, `s` or `degrees`, up to 16 bytes
--- @param step More than 0. 1 unless given
--- For: scripts
declare function unit(property: string, unit: string, step: number?): ()

--- Tells which player used, touched, struck or activated an entity last, also through a button or other entities in between.
--- @param entity Which one
--- For: scripts
declare function user(entity: Entity): Player?

--- Tells whether a player pressed the key of one of the game's own actions since the last step. Holding it down is one press.
--- @param player Which one
--- @param action Its name in the file of the game's controls. It has neither `does` nor `request` there
--- For: scripts
---
--- Tells whether this player pressed the key of one of the game's own actions since the last call of `draw`. Holding it down is one press.
--- @param action Its name in the file of the game's controls. It has neither `does` nor `request` there
--- For: view-scripts
declare was_pressed: ((player: Player, action: string) -> boolean) & ((action: string) -> boolean)
