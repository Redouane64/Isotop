-- Shows both teams with the points of their players, as long as the key is held.

local WHITE = vector.create(255, 255, 255)
local OWN = vector.create(255, 220, 0)
local COLORS = { red = vector.create(200, 60, 50), blue = vector.create(70, 120, 220) }

local function points(player)
	return player_column(player, "points") or 0
end

local function column(team, right)
	local members, sum = {}, 0
	for _, player in players() do
		if player_column(player, "team") == team then
			table.insert(members, player)
			sum += points(player)
		end
	end
	table.sort(members, function(a, b)
		return points(a) > points(b)
	end)
	draw_box("top", 230, 20 * #members + 34, right, 30, vector.zero, 0.6)
	draw_text("top", `{team}: {sum}`, right, 34, 18, COLORS[team])
	for i, player in members do
		local down = 38 + 20 * i
		local color = if player == own_number() then OWN else WHITE
		draw_text("top", player_name(player) or "", right - 30, down, 13, color)
		draw_text("top", tostring(points(player)), right + 90, down, 13, color)
	end
end

function draw()
	if is_held("scores") then
		column("red", -120)
		column("blue", 120)
	end
end
