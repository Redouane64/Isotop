-- Gives every player a flashlight that they switch with the action `flashlight` from
-- controls/usual.toml: F. Its battery lasts a minute, and charges while it is off.
-- view-scripts/battery.luau shows how full it is. A map needs exactly one:
--
--     entity flashlights  name flashlights
entity_type("flashlights", "Gives every player a flashlight with a battery")

local LASTS = 60 -- Seconds of light from a full battery.
local CHARGES = 180 -- Seconds until an empty one is full again.

local COLOR = vector.create(255, 240, 210)
local REACH = 19 -- Metres.
local BRIGHTNESS = 6
local ANGLE = 45 -- Degrees from edge to edge.
local BESIDE = vector.create(0, -0.2, 0) -- To the right of the eyes, as in a hand.

-- How full the battery of each player is, from 0 to 1, and who has the light on.
local charge = {}
local lit = {}
local before

local function switch(player, on)
	lit[player] = on
	if on then
		set_light(player, REACH, COLOR, BRIGHTNESS, ANGLE, nil, BESIDE)
	else
		take_light(player)
	end
end

function tick(self)
	local now = time()
	local passed = now - (before or now)
	before = now

	for player in charge do
		if not is_playing(player) then
			charge[player], lit[player] = nil, nil
		end
	end

	for _, player in players() do
		if not charge[player] then
			charge[player] = 1
			-- A saved game keeps the light, but not these tables.
			switch(player, false)
		end
		if was_pressed(player, "flashlight") then
			switch(player, not lit[player] and charge[player] > 0)
			local _, eyes = player_place(player)
			play_sound("click", eyes, 8)
		end
		if lit[player] then
			charge[player] = math.max(charge[player] - passed / LASTS, 0)
			if charge[player] == 0 then
				switch(player, false)
			end
		else
			charge[player] = math.min(charge[player] + passed / CHARGES, 1)
		end
		set_column(player, "battery", math.ceil(charge[player] * 100))
	end
end
