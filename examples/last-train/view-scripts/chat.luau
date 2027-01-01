-- The newest lines of the chat while people play: at the bottom left, for some
-- seconds each, then they fade. The whole history, and the field to write in, are in
-- menus/chat.toml, which the key T opens. scripts/chat.luau sends the lines.
--
-- The block is only as wide as its longest line, and a longer one is broken. It
-- stays clear of the rest of the game in a window of any size: it never takes more
-- than 40 % of the width, ends well before the crosshair in the middle, and stays
-- in the lower part of the window. The messages of the scripts are in the upper middle.

-- The colors of menus/chat.toml.
local TEXT = vector.create(230, 226, 216)
local GAME = vector.create(151, 162, 173)
local QUIET = vector.create(126, 137, 148)
local PANEL = vector.create(11, 16, 21)
-- A color for each player: `name_colors` of menus/chat.toml, in the same order.
-- None is blue, yellow or red, which belong to the fuses.
local NAMES = {
	vector.create(140, 207, 174), -- signal green
	vector.create(236, 164, 120), -- sand
	vector.create(186, 164, 245), -- violet
	vector.create(238, 150, 188), -- pink
	vector.create(98, 205, 212), -- teal
	vector.create(182, 214, 108), -- lime
	vector.create(172, 192, 214), -- gray like the sky
	vector.create(244, 232, 204), -- warm white
}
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
-- The sizes of what people write, of what the game says and of the hint.
local SAID = 15
local TOLD = 13
local SMALL = 12
-- Between the box and its texts.
local PADDING = 10
-- The block is at least this wide with lines in it, so that it doesn't jump with
-- every short one, and takes at most this part of the window's width.
local NARROWEST = 180
local PART = 0.4
-- What stays free between the block and the crosshair in the middle.
local CLEAR = 48
-- How high the block can be, and the part of the window's height that it can take.
local HIGH = 240
local LOW = 0.6
-- Where the block lies from the corner, as the panel of the menu does.
local RIGHT = 4
local DOWN = -4
-- How long the hint stays when nobody writes, in seconds.
local HINT = 40
local HINTS = "  to write to the others"

-- Whether this player has opened the chat or written something, so needs no hint.
local knows = false

-- How wide a line is if it is not broken.
local function wide(line)
	if line.from then
		return text_width(line.name, SAID, "bold") + text_width(`  {line.text}`, SAID)
	elseif MARKS[line.channel] then
		return text_width("•", 17, "bold") + text_width(` {line.text}`, TOLD)
	end
	return text_width(line.text, TOLD)
end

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

	-- As wide as the longest line, which players change with every text, in a
	-- window that they can resize at any time: so all of it is asked each time.
	local longest = 0
	for _, line in lines do
		longest = math.max(longest, wide(line))
	end
	if hint > 0 then
		longest = math.max(longest, text_width(key, SMALL, "bold") + text_width(HINTS, SMALL))
	end
	local across, up = screen_size()
	-- Everything keeps 20 from the edge, so the block begins at 20 + RIGHT.
	local most = math.min(PART * across, across / 2 - 20 - RIGHT - CLEAR)
	-- Alone, the hint is a small label. With lines above it, it is their last one.
	local least = if #lines > 0 then math.min(NARROWEST, most) else 0
	-- One more unit, so that a line that just fits is not broken by a rounded width.
	local width = math.clamp(math.ceil(longest) + 2 * PADDING + 1, least, most)

	start_block("bottom left", width, RIGHT, DOWN, 5, math.min(HIGH, LOW * up))
	add_box(PANEL, 0.72 * math.max(strongest, hint), 12, PADDING)
	for _, line in lines do
		if line.from then
			-- Bold and in the color of the player: no text can look like a name.
			add_text(line.name, SAID, NAMES[line.from % #NAMES + 1], "bold", line.opacity)
			add_part("  ")
			add_part(line.text, SAID, TEXT)
		else
			local mark = MARKS[line.channel]
			if mark then
				-- A dot in the color of the fuse. The engine's fonts have no larger mark.
				add_text("•", 17, mark, "bold", line.opacity)
				add_part(` {line.text}`, TOLD, GAME)
			else
				add_text(line.text, TOLD, GAME, nil, line.opacity)
			end
		end
	end
	if hint > 0 then
		add_text(key, SMALL, TEXT, "bold", hint)
		add_part(HINTS, SMALL, QUIET)
	end
end
