-- Shows each of the last 5 texts for 10 seconds, the newest at the bottom.

-- Bytes in a row. A text can have 200, but `draw_text` takes at most 150.
local ROW = 60

-- Never cuts a letter in two, which can have up to 4 bytes.
local function rows(text)
	local all = {}
	while #text > ROW do
		local next_row = utf8.offset(text, 0, ROW + 1)
		table.insert(all, text:sub(1, next_row - 1))
		text = text:sub(next_row)
	end
	table.insert(all, text)
	return all
end

function draw()
	local up = -44 -- Above the speed.
	for place = 1, 5 do
		local text, from, name, channel, seconds = heard_text(place)
		if not text or seconds > 10 then
			break
		end
		local all = rows(text)
		for i = #all, 1, -1 do
			draw_text("bottom left", all[i], if from then 12 else 0, up, 14)
			up -= 18
		end
		if from then
			-- Anyone can have a name that ends with "(team)", but not its color.
			local is_team = channel == "team"
			local who = if is_team then `{name} (team)` else name
			local color = if is_team then vector.create(120, 255, 120) else vector.create(255, 220, 0)
			draw_text("bottom left", who, 0, up, 14, color)
			up -= 18
		end
	end
end
