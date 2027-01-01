-- A button that throws a limp double of whoever presses it. It lies around for a while, and
-- nobody can use it or bump into it.
--
--     entity double  name double  push "-5 0 2"
entity_type("double", "Throws a limp body that looks like the player who uses it")
needs_shapes()
property("push", vector.create(0, 0, 3), "How fast, in metres per second, and where to")
means("push", "way")
property("seconds", 60, "How long it lies there")
range("seconds", 1, 600)
unit("seconds", "s", 5)

function used(self)
	local player = user(self)
	if player and player_leave_body(player, get(self, "seconds"), get(self, "push")) then
		play_sound("click", self)
	end
end
