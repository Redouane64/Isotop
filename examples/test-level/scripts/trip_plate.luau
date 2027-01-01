-- A plate that throws whoever steps on it off their feet. scripts/falling.luau lets them
-- stand up again.
--
--     entity trip_plate  name trip  push "-7 0 6"
entity_type("trip_plate", "Throws whoever steps on it through the air, limp")
needs_shapes()
property("push", vector.create(0, 0, 6), "How fast, in metres per second, and where to")
means("push", "way")

function stepped_on(self, player)
	-- However fast they come, they fly the same way.
	if player_fall(player, get(self, "push") - player_speed(player)) then
		play_sound("click", self)
	end
end
