-- The last messages, which fade out while people play. The whole history is in
-- menus/chat.toml, which the key T opens.

local GOLD = vector.create(230, 184, 115)
local GRAY = vector.create(160, 172, 186)
local DARK = vector.create(12, 17, 24)

-- For how long a message stays, in seconds. It fades in the last of them.
local STAYS = 8

function draw()
	if open_menu() then
		return -- It could be the one with the history.
	end
	-- As wide as the texts in the menu, and right above the edge where it opens.
	start_block("bottom left", 380, 8, -8, 8, 220)
	for place = 6, 1, -1 do
		local text, from, name, channel, seconds = heard_text(place)
		if text and seconds < STAYS then
			local opacity = math.min(STAYS - seconds, 1)
			if from then
				add_text(name, 15, GOLD, "bold", opacity)
				add_part("  ")
				add_part(text)
			else
				add_text(text, 13, GRAY, nil, opacity)
			end
			add_box(DARK, 0.6, 8, 6)
		end
	end
end
