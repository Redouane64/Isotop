# Functions for scripts

What a script on the server can call. [Scripts](scripts.md) shows how to use them. This list is made from the code: `UPDATE_DOCS=1 cargo test -p game_scripts` writes it.

## activate

`activate(entity)`

Starts an entity, such as a door. It reacts in this step or the next.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

## activate_links

`activate_links(entity, property)`

Starts every entity that a property made with `links` names.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `property` | text | The name of the property |

## create

`create(type, name?) -> entity`

Adds an entity of any type to the world. It has no shapes, and runs from the next step on.

| Input | Value | Description |
| --- | --- | --- |
| `type` | text | The name of the type |
| `name` | text, optional | Its own name, if it needs one |

| Result | Value | Description |
| --- | --- | --- |
| `entity` | entity | The new one |

## entity_type

`entity_type(name, description)`

Names the type of entity that this script defines. Comes before the other functions.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | What maps call it |
| `description` | text | What it does |

## exists

`exists(entity) -> exists`

Tells whether an entity is still in the world.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `exists` | yes or no | False after it was removed |

## find

`find(name, number?) -> entity?`

Finds an entity by its name. Several can have the same one.

| Input | Value | Description |
| --- | --- | --- |
| `name` | text | The name in the map |
| `number` | number, optional | Which one, from 1 for the oldest. The oldest unless given |

| Result | Value | Description |
| --- | --- | --- |
| `entity` | entity, optional | Nothing if there is none |

## get

`get(entity, property) -> value?`

Reads a property of any entity.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `property` | text | The name of the property |

| Result | Value | Description |
| --- | --- | --- |
| `value` | any value, optional | Nothing for an entity that is not set |

## links

`links(property, description)`

Adds a property with the names of entities that this one activates.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | Its name |
| `description` | text | What it is for |

## log

`log(text)`

Writes a line to the log of the server, for whoever makes the game.

| Input | Value | Description |
| --- | --- | --- |
| `text` | text | What to write |

## move_to

`move_to(entity, offset, speed, delay?)`

Moves the shapes of an entity in a straight line. They stop if something is in the way.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `offset` | vector | In metres from where the map puts them |
| `speed` | number | Metres per second |
| `delay` | number, optional | Seconds until they start. With 0.25, distant players see even the start smoothly |

## name

`name(entity) -> name`

Tells the name of an entity.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `name` | text | Empty if it has none |

## needs_shapes

`needs_shapes()`

Says that this type does nothing without shapes in the map, so that a map without them gets a warning.

## offset

`offset(entity) -> offset`

Tells how far the shapes of an entity are from where the map puts them.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

| Result | Value | Description |
| --- | --- | --- |
| `offset` | vector | In metres |

## property

`property(property, default?, description)`

Adds a property that maps can set.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | Its name |
| `default` | any value, optional | What it is at first, which also decides its kind. Nothing for an entity |
| `description` | text | What it is for |

## random

`random(low, high) -> number`

Picks a random number.

| Input | Value | Description |
| --- | --- | --- |
| `low` | number | The smallest it can be |
| `high` | number | It stays below this |

| Result | Value | Description |
| --- | --- | --- |
| `number` | number | Usually not a whole one |

## remove

`remove(entity)`

Takes an entity and its shapes out of the world.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |

## set

`set(entity, property, value?)`

Changes a property of any entity. It keeps its kind. Only the script of a type can change its state.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | Which one |
| `property` | text | The name of the property |
| `value` | any value, optional | Nothing for no entity |

## set_timer

`set_timer(entity, seconds?)`

Calls the script's function `timer` once, after some time. Each entity has one timer, so this replaces what was set before.

| Input | Value | Description |
| --- | --- | --- |
| `entity` | entity | One of the script's own type |
| `seconds` | number, optional | How long. Stops the timer unless given |

## state

`state(property, default?, description)`

Adds a property that maps can't set. Everything that an entity has to remember belongs in one, because variables of the script are lost when it starts again.

| Input | Value | Description |
| --- | --- | --- |
| `property` | text | Its name |
| `default` | any value, optional | What it is at first, which also decides its kind. Nothing for an entity |
| `description` | text | What it is for |

## time

`time() -> seconds`

Tells how long the world has been running.

| Result | Value | Description |
| --- | --- | --- |
| `seconds` | number | Seconds of the game |
