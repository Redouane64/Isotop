entity_type("airstrike", "Triggers the Crossfire bunker alarm, slams the blast doors shut, and sounds the orbital strike")
needs_shapes()
links("doors", "The bunker blast doors to close and reopen")
property("siren", vector.create(0, -18, 5), "Position of the outdoor alarm")
property("impact", vector.create(0, -18, 8), "Position of the outdoor strike sound")
property("warning", 4, "Seconds of alarm before the blast doors slam shut")
property("strike_delay", 5, "Seconds allowed for the blast doors to close before impact")
property("cooldown", 16, "Seconds after impact or cancellation until the next call")
state("stage", "ready", "Current phase of the airstrike")

-- The map places the doors open. A blocked door reverses on its own,
-- so check both leaves at impact instead of relying on the travel time.
local function bunker_sealed(self)
	local found = false
	for target in string.gmatch(get(self, "doors"), "%S+") do
		local doors = find_all(target)
		if #doors == 0 then
			return false
		end
		for _, door in doors do
			if offset(door) ~= get(door, "move") then
				return false
			end
			found = true
		end
	end
	return found
end

function used(self)
	if get(self, "stage") ~= "ready" then
		return
	end
	set(self, "stage", "warning")
	set_timer(self, math.max(0, get(self, "warning")))
	log("Satellite Operations: airstrike inbound! Get to the bunker!")
	play_sound("alarm", self, 200)
	play_sound("alarm", get(self, "siren"), 200)
end

function timer(self)
	local stage = get(self, "stage")
	if stage == "warning" then
		set(self, "stage", "closing")
		set_timer(self, math.max(0, get(self, "strike_delay")))
		play_sound("alarm", self, 200)
		activate_links(self, "doors")
	elseif stage == "closing" then
		set(self, "stage", "cooldown")
		set_timer(self, math.max(0, get(self, "cooldown")))
		if not bunker_sealed(self) then
			log("Satellite Operations: bunker unsealed, strike cancelled")
			return
		end
		log("Satellite Operations: orbital strike impact!")
		play_sound("airstrike", get(self, "impact"), 300)
		play_sound("airstrike", self, 200)
	elseif stage == "cooldown" then
		set(self, "stage", "ready")
		log("Satellite Operations: all clear")
	end
end
