-- The edge of a loading platform. Before the train leaves and while it moves, whoever
-- leans over the edge is nudged back, because the train would push them into a wall
-- and get stuck. For the same reason, one of the edges can look after those who ride
-- on the train, and nudge them away from its sides wherever it is.
--
--     entity platform_edge  name edge  train shunter  from 20  to 36  riders true
--
-- Activate it a few seconds before the train leaves.
--
-- The owner of the project asked to remove this from maps/start.map, so that players can
-- move freely onto the rails. No map uses it now.
entity_type("platform_edge", "Nudges players back from the edge of a platform when the train goes")
links("train", "The train")
property("from", 0, "Where the platform begins, along x")
property("to", 1, "Where the platform ends, along x")
property("height", 0.42, "How high the platform is")
property("edge", -8.05, "Whose middle is north of this, along y, is in the way of the train")
property("riders", false, "Whether it also looks after those who ride. One edge is enough")
property("south", -7.35, "Riders whose middle is between this and `north` fit through the tunnels")
property("north", -5.95, "See `south`")
property("seconds", 5, "How long it goes on after it was activated")
state("active_until", 0, "When it stops, unless the train moves")
state("last", vector.zero, "Where the train was at the last step")

local SPEED = 2.5

local function nudge(player, way)
	local missing = SPEED - player_speed(player).y * way
	if missing > 0 then
		push(player, vector.create(0, missing * way, 0))
	end
end

function activated(self)
	set(self, "active_until", time() + get(self, "seconds"))
end

function tick(self)
	local train = find(get(self, "train"))
	if not train then
		return
	end
	local now = offset(train)
	if now ~= get(self, "last") then
		set(self, "last", now)
	elseif time() >= get(self, "active_until") then
		return
	end
	local south, north = get(self, "south"), get(self, "north")
	local riding = {}
	for _, player in riders(train) do
		local feet = player_place(player)
		-- Further out they stand more on the platform than on the train.
		if feet.y > south - 0.4 then
			riding[player] = true
			if get(self, "riders") then
				if feet.y < south then
					nudge(player, 1)
				elseif feet.y > north then
					nudge(player, -1)
				end
			end
		end
	end
	for _, player in players() do
		local feet = player_place(player)
		local above = feet.z - get(self, "height")
		local here = feet.x > get(self, "from") and feet.x < get(self, "to") and above > -0.1 and above < 1.2
		if here and not riding[player] and feet.y > get(self, "edge") and feet.y < south + 0.15 then
			nudge(player, -1)
		end
	end
end
