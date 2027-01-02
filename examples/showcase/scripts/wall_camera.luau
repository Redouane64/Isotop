-- A camera on a wall that a player looks through. Something has to activate it, such as a
-- button below a screen. Then it turns with the look of whoever pressed that, until they
-- press the use key again.
--
--     entity wall_camera  name range-camera  facing "1 0.3 -0.4"  use false
--     entity button  target range-camera  touch false  use true
entity_type("wall_camera", "Lets the player who activated it see from its place")
needs_shapes()
property("facing", vector.create(1, 0, 0), "Where it looks at first, as the map draws it")
means("facing", "way")
property("aside", 60, "How far it turns to each side, in degrees")
range("aside", 0, 170)
property("upward", 25, "How far it looks up and down, in degrees")
range("upward", 0, 90)

local function degrees(way)
	return math.deg(math.atan2(way.y, way.x))
end

function activated(self)
	local player = user(self)
	if not player then
		return
	end
	local facing = vector.normalize(get(self, "facing"))
	-- Just in front of it.
	local lens = place(self) + facing * 0.4
	turn_to(self, 0)
	if player_control(player, self, lens, facing, get(self, "aside"), get(self, "upward")) then
		play_sound("click", (player_place(player)))
		show_text("top", "Camera: the use key switches it off", player)
	else
		show_message("Someone else looks through it", 2, player)
	end
end

-- The use key of whoever looks through it comes here, whatever they look at.
function used(self)
	local player = user(self)
	if player and player_controls(player) == self then
		player_control(player)
		show_text("top", "", player)
		play_sound("click", (player_place(player)))
	end
end

function tick(self)
	local player = controller(self)
	if player then
		local off = degrees(player_look(player)) - degrees(get(self, "facing"))
		turn_to(self, (off + 180) % 360 - 180, 180)
	end
end
