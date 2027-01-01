-- A plate in the floor that is pressed while a player or something heavy stands on it.
--
--     entity plate  name plate-gate  target gate
--     box min 0 0 0  max 1.5 1.5 0.05  texture metal  entity plate-gate
--     entity door  name gate  wait -1
--
-- It activates its targets when it is pressed and again when it is free, so they should
-- be things that stay as they are until the next time: a `door` with `wait -1`, a `rotor`,
-- a `lamp`, a `flow`. If one of them has turned around by itself meanwhile, such as a door
-- that had no room, the plate activates it again until it is as it should be.
entity_type("plate", "A plate that is pressed while a player or something heavy is on it, and keeps its targets in their other state meanwhile")
icon("button")
needs_shapes()
links("target", "What it activates when it is pressed, and again when it is free")
property("players", true, "Whether players press it by standing on it")
property("weights", "", "Names of the things that press it, with spaces between them. If empty, everything that players push and can't carry")
property("near", 0.15, "How close a thing has to be to the middle of the plate to press it, in metres")
range("near", 0.01, 5)
unit("near", "m", 0.05)
property("release_after", 0.3, "Seconds that it stays pressed after the last weight has left, so that a jump doesn't count")
range("release_after", 0, 10)
unit("release_after", "s", 0.1)
property("sinks", 0.03, "How far it sinks while it is pressed, in metres")
range("sinks", 0, 1)
unit("sinks", "m", 0.01)
property("sound", "", "The sound when it is pressed or free again. None if empty")
means("sound", "sound")
state("pressed", false, "Something is on it")
share("pressed")
state("free_at", -1, "When it counts as free, if nothing presses it until then. Negative while something does")
state("resting", "", "How each target was before the plate was pressed: one letter for each")
state("check_at", 0, "When it looks again whether its targets are as they should be")

-- How often it looks who is on it, in seconds.
local STEP = 0.1
-- Seconds that a target gets to react before the plate activates it again.
local PATIENCE = 0.75
-- The properties that say in which state an engine's own type is.
local STATES = { "away", "turning", "on" }

local function targets(self)
	local found = {}
	for word in string.gmatch(get(self, "target") or "", "%S+") do
		local entity = find(word)
		if entity then
			table.insert(found, entity)
		end
	end
	return found
end

-- "y" or "n" for a target with a state that the plate can read, and "?" for others.
local function state_of(entity)
	for _, property in STATES do
		local fine, value = pcall(get, entity, property)
		if fine and type(value) == "boolean" then
			return if value then "y" else "n"
		end
	end
	return "?"
end

local function weighed_down(self)
	if get(self, "players") and #riders(self) > 0 then
		return true
	end
	local names = get(self, "weights")
	local things = reach(self, get(self, "near"))
	for _, thing in things do
		if thing ~= self then
			if names == "" then
				local fine, carry = pcall(get, thing, "carry")
				if fine and carry == false then
					return true
				end
			else
				for word in string.gmatch(names, "%S+") do
					if name(thing) == word then
						return true
					end
				end
			end
		end
	end
	return false
end

local function switch(self, pressed)
	local all = targets(self)
	-- Only the first time, while every target still is as the map has it. Later a target can be on its way,
	-- such as a door that someone stands under, and what it does then says nothing about how it rests.
	if pressed and get(self, "resting") == "" then
		local resting = ""
		for _, entity in all do
			resting ..= state_of(entity)
		end
		set(self, "resting", resting)
	end
	local player = riders(self)[1]
	for _, entity in all do
		activate(entity, player)
	end
	local sinks = get(self, "sinks")
	if sinks > 0 then
		move_to(self, vector.create(0, 0, if pressed then -sinks else 0), 0.2)
	end
	if get(self, "sound") ~= "" then
		play_sound(get(self, "sound"), self)
	end
	set(self, "check_at", time() + PATIENCE)
	set(self, "pressed", pressed)
	log(if pressed then "pressed" else "free")
end

-- Activates again what is not as it should be.
local function check(self)
	local resting = get(self, "resting")
	local pressed = get(self, "pressed")
	for i, entity in targets(self) do
		local before = string.sub(resting, i, i)
		local now = state_of(entity)
		if before ~= "?" and before ~= "" and now ~= "?" and (now == before) == pressed then
			activate(entity)
		end
	end
	set(self, "check_at", time() + PATIENCE)
end

function started(self)
	set_timer(self, STEP)
end

function timer(self)
	set_timer(self, STEP)
	local pressed = get(self, "pressed")
	if weighed_down(self) then
		set(self, "free_at", -1)
		if not pressed then
			switch(self, true)
			return
		end
	elseif pressed then
		local free_at = get(self, "free_at")
		if free_at < 0 then
			set(self, "free_at", time() + get(self, "release_after"))
		elseif time() >= free_at then
			set(self, "free_at", -1)
			switch(self, false)
			return
		end
	end
	if get(self, "resting") ~= "" and time() >= get(self, "check_at") then
		check(self)
	end
end
