-- Shows how fast the player goes, at the bottom left.

local WIDTH = 140
local MOST = 12 -- Metres a second at which the bar is full.

local fastest = 0

function draw()
	local speed = own_speed()
	local along = vector.magnitude(vector.create(speed.x, speed.y, 0))
	fastest = math.max(fastest, along)
	local function length(of)
		return WIDTH * math.min(of / MOST, 1)
	end

	draw_box("bottom left", WIDTH, 8, 0, 0, vector.zero, 0.5)
	draw_box("bottom left", length(along), 8, 0, 0, vector.create(217, 153, 51))
	-- A mark for the fastest so far.
	draw_box("bottom left", 2, 8, length(fastest), 0)
	draw_text("bottom left", string.format("%.1f m/s", along), 0, -12, 16)
end
