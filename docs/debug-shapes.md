# Debugging shapes

They show in the world what is otherwise invisible: lines, boxes, spheres and labels for walls that players bump into, hitboxes, areas of triggers and more. They are for whoever develops a game. While all views are off, they cost next to nothing.

![](screenshots/debug-shapes.png)

## The views

Each view is switched on by its name:

| View | What it shows |
|---|---|
| `collision` | What players bump into, and the room that each player takes |
| `hitboxes` | [Where lines hit players](models.md#hitboxes): red is the head, orange the chest, yellow the stomach, green the arms and blue the legs |
| `skeletons` | The bones of players |
| `triggers` | Areas that do something to whoever enters them, such as triggers, water, ladders and forces |
| `sounds` | Where sounds begin to play, with their names, and [sounds that go on](assets.md#sounds-that-go-on) with the areas of sounds and echoes |
| `lights` | The lamps of the map |
| `paths` | The paths of the map |
| `aim` | How the server judged [what players aimed at](script-functions.md#player_trace) |
| `scripts` | What the [scripts](#draw-from-a-script) of the game draw |

The client finds most of this by itself. The areas of entities, `aim` and `scripts` come from the server, so they are right even if the client is wrong, but up to 0.1 seconds older, and later by the time that packets take.

You see your own hitboxes and bones only with a [camera](projects.md#project-settings) that shows you, such as `follow`.

## Switch them on

- **In the [console](console.md):** `show-shapes collision` shows a view, or hides it if it is on. Tab completes the names. Without a name, it hides all. `shapes` lists them.
- **With a key or a button:** the request `show shapes VIEW` does the same, for a [key](controls.md) or a [menu](menus.md#what-buttons-do):

      [collision]
      label = "Show collision"
      keys = ["F9"]
      request = "show shapes collision"

- **In a picture:** `screenshot --show` takes a list. Coding agents can use it too. See [Pictures with debugging shapes](commands.md#pictures-with-debugging-shapes).

The views that you chose stay on in the next map and the next game, until the program ends.

## Who can see them

Shapes show what is behind walls, so only a server that [allows cheats](console.md#cheats) lets players see any. This holds for all views, also for those that the client finds by itself:

- **Whoever plays alone** in `isotope-game` or from the editor can always use them.
- **A server** allows them if it was started with `--cheats`.
- **An exported game** has none, unless its `isotope.toml` says so:

      [console]
      cheats = true

This is not a protection: a changed client can always draw what it knows. A server without cheats never sends it more than it needs to play.

## Draw from a script

[Scripts of the server](scripts.md) have `debug_line`, `debug_box`, `debug_sphere` and `debug_label`. What they draw is in the view `scripts`:

    function tick(self)
        local here = place(self)
        debug_sphere(here, 5)                                        -- white, in this step only
        debug_label(here, "waits", vector.create(255, 200, 0))       -- orange
    end

    function used(self)
        debug_line(place(self), place(find("gate")), vector.create(0, 255, 0), 2)    -- for 2 seconds
    end

They do nothing while nobody looks, so they can stay in a finished game. [Functions for scripts](script-functions.md#debug_line) describes them.

## Draw from a module

Any module of the client or the server can draw into a view, and needs only the crate `debug_shapes`:

    if debug_shapes::is_on("monsters") {
        let way = Shape::line(monster, goal).color([255, 0, 0]);
        debug_shapes::draw("monsters", way.in_front());     // for this frame, or this step of the server
        debug_shapes::keep("monsters", Shape::label(goal, "lost it"), Duration::from_secs(2));
    }

`in_front` also shows a shape through walls. Labels always show through them. Ask `is_on` first if a shape takes time to find.

So that people can find a view of its own, the module adds it in `register`:

    registry.slot::<debug_shapes::Views>().0.push(debug_shapes::View {
        name: "monsters",
        description: "Where monsters go",
    });

A name has up to 32 small letters, digits and `-`. The program of the player needs the module with the name, also if only the server draws. The documentation of `crates/debug_shapes` says more.

## Limits

- At most 16 views can be on.
- A client and a server each have room for 4096 shapes at a time. More are left out.
- A server sends at most 6 packets with shapes to a player, 10 times a second. If they don't all fit, each player gets those nearby first.
- A label has up to 64 bytes.
