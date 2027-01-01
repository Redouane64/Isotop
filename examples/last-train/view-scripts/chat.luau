-- The newest lines of the chat while people play: at the bottom left, for some
-- seconds each, then they fade. The whole history, and the field to write in, are in
-- menus/chat.toml, which the key T opens. scripts/chat.luau sends the lines.
--
-- It stays clear of the rest of the game: the crosshair is in the middle, and the
-- messages of the scripts are in the upper middle. The block ends 436 units from the
-- left and 166 from the bottom, so it only reaches the middle of a window that is
-- smaller than about 900 x 430 units.

-- The colors of menus/chat.toml.
local TEXT = vector.create(230, 226, 216)
local NAME = vector.create(140, 207, 174)
local GAME = vector.create(151, 162, 173)
local QUIET = vector.create(126, 137, 148)
local PANEL = vector.create(11, 16, 21)
-- The colors of the fuses, only for the mark in front of what the game says about one.
local MARKS = {
	["fuse-blue"] = vector.create(90, 140, 255),
	["fuse-yellow"] = vector.create(255, 205, 60),
	["fuse-red"] = vector.create(255, 70, 50),
}

-- How long a line stays, and how long it fades at the end of that, in seconds.
local STAYS = 10
local FADES = 1.5
-- How many lines there are at most. With more, the oldest goes first.
local LINES = 6
-- The size of the block, and where the panel of the menu opens.
local WIDE = 420
local HIGH = 150
-- How long the hint stays when nobody writes, in seconds.
local HINT = 40

-- Whether this player has opened the chat or written something, so needs no hint.
local knows = false

function draw()
	local menu = open_menu()
	if menu == "chat" then
		knows = true
	end
	if menu then
		return -- It would show through the menu.
	end

	local own = own_number()
	local lines = {}
	local strongest = 0
	for place = LINES, 1, -1 do
		local text, from, name, channel, seconds = heard_text(place)
		if text and seconds < STAYS then
			local opacity = math.clamp((STAYS - seconds) / FADES, 0, 1)
			strongest = math.max(strongest, opacity)
			table.insert(lines, { text = text, from = from, name = name, channel = channel, opacity = opacity })
		end
		if from and from == own then
			knows = true
		end
	end

	local key = if knows then nil else key_of("chat")
	local hint = 0
	if key then
		hint = if #lines > 0 then strongest else math.clamp((HINT - time()) / FADES, 0, 1)
	end
	if #lines == 0 and hint <= 0 then
		return
	end

	-- Alone, the hint is a small label. With lines above it, it is their last one.
	local width = if #lines > 0 then WIDE else 200
	start_block("bottom left", width, 4, -4, 5, HIGH)
	add_box(PANEL, 0.72 * math.max(strongest, hint), 12, 10)
	for _, line in lines do
		if line.from then
			-- Bold and green: no text can look like a name.
			add_text(line.name, 15, NAME, "bold", line.opacity)
			add_part("  ")
			add_part(line.text, 15, TEXT)
		else
			local mark = MARKS[line.channel]
			if mark then
				-- A dot in the color of the fuse. The engine's fonts have no larger mark.
				add_text("•", 17, mark, "bold", line.opacity)
				add_part(` {line.text}`, 13, GAME)
			else
				add_text(line.text, 13, GAME, nil, line.opacity)
			end
		end
	end
	if hint > 0 then
		add_text(key, 12, TEXT, "bold", hint)
		add_part("  to write to the others", 12, QUIET)
	end
end
