entity_type("airstrike", "Triggers the Crossfire bunker alarm, slams the blast doors shut, and sounds the orbital strike")
needs_shapes()
links("doors", "The bunker blast doors to close and reopen")
property("warning", 4, "Seconds of alarm before the blast doors slam shut")
property("strike_delay", 5, "Seconds after doors start closing until the strike hits")
property("cooldown", 16, "Seconds before the airstrike can be called again")
state("stage", 0, "0 = ready, 1 = warning, 2 = impact, 3 = cooldown")

function used(self)
	if get(self, "stage") ~= 0 then
		return
	end
	set(self, "stage", 1)
	log("Satellite Operations: airstrike inbound! Get to the bunker!")
	play_sound("alarm", self, 200)
	play_sound("alarm", vector.create(0, -18, 5), 200)
	set_timer(self, get(self, "warning"))
end

function timer(self)
	local stage = get(self, "stage")
	if stage == 1 then
		set(self, "stage", 2)
		play_sound("alarm", self, 200)
		activate_links(self, "doors")
		set_timer(self, get(self, "strike_delay"))
	elseif stage == 2 then
		set(self, "stage", 3)
		log("Satellite Operations: orbital strike impact!")
		play_sound("airstrike", vector.create(0, -18, 8), 300)
		play_sound("airstrike", self, 200)
		set_timer(self, get(self, "cooldown"))
	else
		set(self, "stage", 0)
		log("Satellite Operations: all clear")
	end
end
