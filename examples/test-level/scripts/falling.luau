-- Decides what falling means here: whoever went limp lies there for a moment, and stands up
-- when they want to walk, or after 3 seconds. Nothing else happens to them. A map needs one:
--
--     entity falling  name falling
--
-- scripts/trip_plate.luau lets players fall, and so do grenades: scripts/weapons.luau tells
-- who was near one.
entity_type("falling", "Lets players who have fallen stand up again, and lets explosions knock them over")

local LIES = 1 -- Seconds before the keys count.
local LONGEST = 3 -- Seconds until they stand up by themselves.
local BLOW = 6 -- Speed that the part nearest to an explosion gets on top.

-- When everyone who lies there fell.
local fell_at = {}

function tick(self)
	for _, player in players() do
		if not player_fallen(player) then
			fell_at[player] = nil
			continue
		end
		fell_at[player] = fell_at[player] or time()
		local lies = time() - fell_at[player]
		local forward, right = player_wish(player)
		local wants = forward ~= 0 or right ~= 0
		-- Without room, they try again in the next step.
		if lies > LONGEST or lies > LIES and wants then
			player_rise(player)
		end
	end
	for player in fell_at do
		if not is_playing(player) then
			fell_at[player] = nil
		end
	end
end

-- `share` is 1 in the middle of the explosion and 0 at its end. The push that everyone near
-- it gets has already happened.
function told(self, message, player, at, share)
	if message == "blown" and share > 0.4 and is_playing(player) then
		local feet, eyes = player_place(player)
		local way = vector.normalize((feet + eyes) / 2 - at)
		player_fall(player, way * BLOW * share, at)
	end
end
