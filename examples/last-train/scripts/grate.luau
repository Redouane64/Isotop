-- A grate that breaks after some knocks with the use key.
--
--     entity grate  name vent-grate  knocks 3
--     box min 0 0 0  max 0.1 1.2 1.1  texture metal  entity vent-grate
entity_type("grate", "A grate that breaks after some knocks with the use key")
needs_shapes()
property("knocks", 3, "How often players have to use it until it breaks")
range("knocks", 1, 100)
property("return_after", -1, "Seconds until it is whole again. Never if negative. It waits while someone is in its place")
unit("return_after", "s", 10)
property("shake", vector.create(0.04, 0, 0), "How far a knock moves it for a moment, in metres")
property("knock", "", "The sound of a knock. None if empty")
means("knock", "sound")
links("target", "What it activates when it breaks")
state("hits", 0, "How often it was knocked since it was whole")
state("gone", false, "It is broken")

-- Seconds until it is back in its place after a knock.
local BACK = 0.12

function used(self)
	if get(self, "gone") then
		return
	end
	local hits = get(self, "hits") + 1
	if hits < get(self, "knocks") then
		set(self, "hits", hits)
		move_to(self, get(self, "shake"))
		set_timer(self, BACK)
		if get(self, "knock") ~= "" then
			play_sound(get(self, "knock"), self)
		end
		log(`knock {hits} of {get(self, "knocks")}`)
		return
	end
	-- First, because nothing can be done with an entity that is gone.
	activate_links(self, "target")
	log("broke")
	set(self, "hits", 0)
	local after = get(self, "return_after")
	if after >= 0 then
		set_timer(self, after)
		move_to(self, vector.zero)
		shatter(self, true)
		set(self, "gone", true)
	else
		set_timer(self)
		shatter(self)
	end
end

function timer(self)
	if get(self, "gone") then
		show(self)
		set(self, "gone", false)
		log("whole again")
	else
		move_to(self, vector.zero)
	end
end
