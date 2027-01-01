# Translations

A game writes its texts in one language, right where they belong: in its [menus](menus.md), [controls](controls.md), [settings](settings.md) and scripts. For each other language, it adds a file with the texts as written on the left and what players read instead on the right. A game without translations needs nothing.

This is `texts/de.toml`:

    name = "Deutsch"

    [texts]
    "Go on" = "Weiter"
    "Leave without saving?" = "Beenden, ohne zu speichern?"
    "{count} minutes ago" = "vor {count} Minuten"

| Setting | Value |
|---|---|
| `name` | The name of the language, as those who speak it write it: one line of up to 100 characters. Players choose by it. |
| `[texts]` | The translations, each of up to 2000 characters. `\n` starts a new line. |

- The name of the file is that of the language: small letters, digits and `-`, such as `de`, `ar` or `pt-br`.
- The text on the left must be exactly the same, with upper and lower case and every dot. What the file leaves out stays as written.
- The same text has the same translation everywhere. If one word needs two, write two different texts, and give the original language [a file](#the-original-language) too.
- A file can have 512 KB, and a project 64 languages.
- A file of the project replaces the one of a [package](packages.md) with the same name.

A file with a mistake is left out. The log and `check-project` say why, with the line.

## Changing parts

A word in braces stands for something that changes, such as a number. The translation can have it in another place, or leave it out, but can't have others:

    "{count} of {all} coins" = "Von {all} Münzen {count}"

There is no other form for one or many yet. The engine itself has two texts, `{count} minute ago` for 1 and `{count} minutes ago` for more.

## The original language

`isotope.toml` can say which language the game is written in:

    language = "en"

Players read its name if `texts/en.toml` has one. That file needs nothing else, but can also replace texts:

    name = "English"

Without `language`, it is called `original`, and players read "Original", which can be translated too.

## Which language a player reads

The one of the system, if the game has it: `pt-br` for a Brazilian, or else `pt`. If it has neither, the original one. Linux says which language it is, in the variable `LC_ALL`, `LC_MESSAGES` or `LANG`. On Windows and macOS, the engine doesn't know the language yet, so players begin with the original one.

To let players choose, show [the setting](settings.md#settings-of-the-engine) `language` in a menu. Its choices are the languages of the game. A new choice applies at once, also in the open menu, and holds for all games that have this language.

    [[panels.parts]]
    kind = "setting"
    text = "Language"
    setting = "language"

The files are read again whenever the first menu opens, so you can change them while the game runs.

## What is translated

- Every text of a menu
- `label` of an action or a setting, and what players read for its choices
- The names of keys, such as `Space` and `mouse left`
- What the engine says, such as `The game can't be saved: {why}.`, `just now` and `Loading {percent}%`
- What scripts show with `show_text`, `show_message`, `draw_text`, `add_text` and `add_part`, if all of it is on the left side

The names of saved games and maps stay as they are, and so do some rare messages, such as about a damaged file. The title of the window is in English.

### In scripts

A script on the server says the same to all players, and the game of each player looks for its translation. This only works for whole texts: `show_text("top", "Find the key")`, but not `Coins: 5`. For that, let a [view script](view-scripts.md) put the text together:

```luau
function draw()
	local charge = own_state("charge")
	if charge then
		draw_text("bottom", translate("{item}: {seconds} seconds left", { own_item(), charge // 1 }))
	end
end
```

[`translate`](view-functions.md#translate) takes the values in the order in which the text as written has them. A text for `draw_text` can have 150 bytes, and that counts for what `translate` returns: 75 Arabic or Cyrillic letters. [Blocks](view-scripts.md#blocks-of-texts) take longer ones. A translation that `draw_text` finds by itself can be longer.

## Find what is missing

    isotope-editor list-texts --folder my-game --language de --missing

`list-texts` lists the texts of a project with their translations, each with the file and the line where it is first. With `--missing`, it shows only those without a translation, and with a `--language` that has no file yet, all that the new file needs. It also lists what the engine says, without a `file`. In scripts, it finds what is between quotes in a call that shows a text, which is a guess: a text that a script puts together is missing. It shows at most 1000. `count` says how many there are, and `--skip 1000` shows those after them.

`check-project` warns about each language that lacks texts of menus, controls or settings.

`screenshot` with `--language de` shows what scripts write in this language.

## Letters

[The fonts of the engine](interface.md#fonts) have Latin, Greek, Cyrillic and Arabic letters. Any other language needs a font of the game, `fonts/interface.ttf`. If that lacks bold letters for it, add `fonts/bold.ttf`. Arabic texts run from right to left and start on the right. Menus are not mirrored yet: the name of a setting stays in the left half, and its value in the right half.

## For the engine

`crates/texts` reads the files. `texts::load` returns the `Texts` of a project, and `Texts::translation` what belongs to one language. A `Text` has changing parts and is put together when it is drawn, so it follows the language: `Text::new("{count} minutes ago").with("count", 5)`. `Client::tell` takes one.
