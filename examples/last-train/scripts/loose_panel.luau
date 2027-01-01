-- A panel of a floor that gives way shortly after a player has stepped on it, and is
-- back in its place later.
--
--     entity loose_panel  name vent-panel  creak 0.6  return_after 20
--     box min 0 0 2  max 1.2 1.2 2.2  texture metal  entity vent-panel
entity_type("loose_panel", "A piece of floor that gives way below a player, and comes back later")
needs_shapes()
property("creak", 0.6, "Seconds from the first step on it until it gives way")
range("creak", 0, 10)
unit("creak", "s", 0.1)
property("return_after", 20, "Seconds until it is back in its place. Never if negative. It waits while someone is in its place")
unit("return_after", "s", 5)
property("sag", 0.04, "How far it sags while it creaks, in metres")
unit("sag", "m", 0.01)
property("creak_sound", "", "The sound when someone steps on it. None if empty")
means("creak_sound", "sound")
links("target", "What it activates when it gives way")
state("phase", "whole", "`whole`, `creaking` or `gone`")

function stepped_on(self, player)
	if get(self, "phase") ~= "whole" then
		return
	end
	set_timer(self, get(self, "creak"))
	move_to(self, vector.create(0, 0, -get(self, "sag")), 0.5)
	if get(self, "creak_sound") ~= "" then
		play_sound(get(self, "creak_sound"), self)
	end
	set(self, "phase", "creaking")
	log("creaks")
end

function timer(self)
	if get(self, "phase") == "creaking" then
		-- First, because nothing can be done with an entity that is gone.
		activate_links(self, "target")
		log("gave way")
		local after = get(self, "return_after")
		if after >= 0 then
			set_timer(self, after)
			shatter(self, true)
			set(self, "phase", "gone")
		else
			shatter(self)
		end
	elseif get(self, "phase") == "gone" then
		move_to(self, vector.zero)
		show(self)
		set(self, "phase", "whole")
		log("back in place")
	end
end
