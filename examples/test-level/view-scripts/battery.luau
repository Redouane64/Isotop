-- Shows the battery of the player's own flashlight at the bottom, while it is not full.
-- scripts/flashlights.luau counts it.

local WIDTH = 60
local LOW = 20 -- Percent from which on it is red.

function draw()
	local player = own_number()
	local percent = player and player_column(player, "battery")
	if not percent or percent >= 100 then
		return
	end
	local color = if percent <= LOW then vector.create(230, 70, 50) else vector.create(255, 240, 210)
	draw_box("bottom", WIDTH + 4, 10, 0, 0, vector.zero, 0.5)
	-- From the left: a box at the bottom has its middle where `right` says.
	local length = WIDTH * percent / 100
	draw_box("bottom", length, 6, (length - WIDTH) / 2, -2, color)
end
