-- A gun that stands somewhere. Whoever uses it stands still, aims with their look and
-- shoots with the key for that, until they press the use key again. scripts/weapons.luau
-- decides what the shots do, as for the weapons that players carry.
--
--     entity mounted_gun  name gun  facing "0 -1 0"  pivot "2 6 4.4"
--
-- The owner of the project asked to remove the gun from maps/start.map. No map uses this
-- script now.
entity_type("mounted_gun", "A gun on a stand, for one player at a time")
needs_shapes()
property("facing", vector.create(1, 0, 0), "Where it points as the map draws it")
means("facing", "way")
property("pivot", vector.zero, "Around where it turns")
means("pivot", "place")
property("aside", 50, "How far it turns to each side, in degrees")
range("aside", 0, 170)
property("upward", 30, "How far one can aim up and down, in degrees")
range("upward", 0, 90)
property("barrel", 1, "How far its end is from the pivot, in metres")
range("barrel", 0, 10)
state("ready_at", 0, "When it can shoot again")

local PACE = 0.1 -- Seconds between two shots.
local REACH = 2 -- How far away a player can be who takes it.

local function degrees(way)
	return math.deg(math.atan2(way.y, way.x))
end

-- Where shots leave, and how far the eyes of the player look until they are past the gun and
-- what it stands behind, such as a railing.
local function muzzle(self, player)
	local pivot, facing, barrel = get(self, "pivot"), get(self, "facing"), get(self, "barrel")
	local look = player_look(player)
	local _, eyes = player_place(player)
	local from = pivot + vector.normalize(vector.create(look.x, look.y, 0)) * barrel
	local ahead = vector.dot(look, facing)
	local clear = if ahead > 0.1 then (vector.dot(pivot - eyes, facing) + barrel) / ahead else 0
	return from, math.max(clear, 0)
end

function used(self)
	local player = user(self)
	if not player then
		return
	elseif player_controls(player) == self then
		player_control(player)
		return
	end
	local _, eyes = player_place(player)
	if vector.magnitude(eyes - get(self, "pivot")) > REACH then
		return
	end
	-- Without a place for the camera, they go on seeing with their own eyes.
	if player_control(player, self, nil, get(self, "facing"), get(self, "aside"), get(self, "upward")) then
		play_sound("click", self)
	end
end

function tick(self)
	local player = controller(self)
	if not player then
		return
	end
	local off = degrees(player_look(player)) - degrees(get(self, "facing"))
	turn_to(self, (off + 180) % 360 - 180, 360, 0, get(self, "pivot"))
	if is_held(player, "fire") and time() >= get(self, "ready_at") then
		set(self, "ready_at", time() + PACE)
		play_sound("pistol-shot", self, 60)
		tell("shot", player, 8, 80, 1.5, 1, muzzle(self, player))
	end
end
