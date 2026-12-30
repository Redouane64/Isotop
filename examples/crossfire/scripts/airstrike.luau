entity_type("airstrike", "Triggers the Crossfire bunker alarm, slams the blast doors shut, and sounds the orbital strike")
needs_shapes()
links("doors", "The bunker blast doors to close and reopen")
property("siren", vector.create(0, -18, 5), "Position of the outdoor alarm")
property("impact", vector.create(0, -18, 8), "Position of the outdoor strike sound")
property("warning", 4, "Seconds of alarm before the blast doors slam shut")
property("strike_delay", 5, "Seconds allowed for the blast doors to close before impact")
property("cooldown", 16, "Seconds after impact or cancellation until the next call")
state("stage", "ready", "Current phase of the airstrike")

-- `act` gets every door: entities of the type `gate`.
local function each_door(self, act)
	for target in string.gmatch(get(self, "doors"), "%S+") do
		for _, door in find_all(target) do
			act(door)
		end
	end
end

-- A blocked door opens again, so don't rely on the time it takes to close.
local function bunker_sealed(self)
	local sealed = true
	each_door(self, function(door)
		sealed = sealed and get(door, "stage") == "closed"
	end)
	return sealed
end

local function open_bunker(self)
	each_door(self, function(door)
		local stage = get(door, "stage")
		set(door, "locked", false)
		if stage == "closed" or stage == "closing" then
			activate(door)
		end
	end)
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
		each_door(self, function(door)
			set(door, "locked", true)
		end)
	elseif stage == "closing" then
		set(self, "stage", "cooldown")
		set_timer(self, math.max(0, get(self, "cooldown")))
		if not bunker_sealed(self) then
			log("Satellite Operations: bunker unsealed, strike cancelled")
			open_bunker(self)
			return
		end
		log("Satellite Operations: orbital strike impact!")
		play_sound("airstrike", get(self, "impact"), 300)
		play_sound("airstrike", self, 200)
	elseif stage == "cooldown" then
		set(self, "stage", "ready")
		if bunker_sealed(self) then
			open_bunker(self)
		end
		log("Satellite Operations: all clear")
	end
end
