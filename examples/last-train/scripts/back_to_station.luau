-- The station: where players return to, so that nobody is stuck for good.
--
--     entity station  name station  at "-6 -28 0.95"  step "3 0 0"  count 5  train engine
--
-- A player returns who presses the key of the action `action`, which the button
-- "Back to the station" of menus/pause.toml does, or whom a script names:
--
--   tell("to_station", player)
--
-- When something blocks the train for more than `blocked` seconds, the players in
-- its way return too, and it tells `reset_crates`, which crates and their buttons hear:
--
--   told(self, "reset_crates")
entity_type("station", "The place where players return to: from the pause menu, when a script says so, and when they block the train for too long")
icon("flag")
property("at", vector.zero, "Where the feet of the first player arrive")
means("at", "place")
property("step", vector.create(3, 0, 0), "How far the next place is from the one before, for when someone stands there already")
property("count", 5, "How many such places there are")
range("count", 1, 32)
property("facing", vector.create(0, -1, 0), "Where they look then, seen from above")
property("action", "station", "The action of the game's controls that brings a player back. Empty for none")
property("train", "engine", "The name of a train of the type `locomotive` whose way must stay free. Empty for none")
property("wagons", "flat open", "The names of its wagons, with spaces between them. Who rides on them is not in its way")
property("blocked", 3, "After so many seconds with something in its way, the players there return and `reset_crates` is told")
range("blocked", 0.5, 60)
unit("blocked", "s", 1)
property("beside", 2.5, "How many metres beside the middle of the track a player is still in the way")
range("beside", 0.5, 10)
unit("beside", "m", 0.5)
state("blocked_since", 0, "When the train was first blocked this time")
state("blocked_last", 0, "When it was blocked last")
state("next", 0, "Which place the next player gets first")

-- Who still has to return, because there was no room yet.
local waiting = {}

local function bring(self, player)
	if not is_playing(player) then
		return true
	end
	if player_controls(player) then
		player_control(player) -- They let go of the train or the crane.
	end
	local count = get(self, "count")
	local first = get(self, "next")
	for i = 0, count - 1 do
		local index = (first + i) % count
		if teleport(player, get(self, "at") + get(self, "step") * index, get(self, "facing")) then
			set(self, "next", (index + 1) % count)
			log("a player is back at the station")
			return true
		end
	end
	return false
end

local function on_train(train, names, player)
	for _, rider in riders(train) do
		if rider == player then
			return true
		end
	end
	for name in string.gmatch(names, "%S+") do
		local wagon = find(name)
		if wagon then
			for _, rider in riders(wagon) do
				if rider == player then
					return true
				end
			end
		end
	end
	return false
end

-- The train stands against something: after a while, whoever is in its way returns.
local function blocked(self, train)
	local now = time()
	if now - get(self, "blocked_last") > 1.5 then
		set(self, "blocked_since", now)
	end
	set(self, "blocked_last", now)
	if now - get(self, "blocked_since") < get(self, "blocked") then
		return
	end
	set(self, "blocked_since", now)
	local path = get(train, "path")
	local at = path_distance(train, path)
	local from = at - get(train, "tail") - 3
	local to = at + get(train, "nose") + 3
	local beside = get(self, "beside")
	local length = path_length(path)
	local wagons = get(self, "wagons")
	for _, player in players() do
		local feet = player_place(player)
		local along = path_nearest(path, feet)
		-- On a closed path the train can lie across its beginning.
		if along > to then
			along -= length
		elseif along < from then
			along += length
		end
		local off = feet - path_place(path, path_nearest(path, feet))
		if along >= from and along <= to and vector.magnitude(off) <= beside + 1.5 and math.abs(off.z) < 3.8 and not on_train(train, wagons, player) then
			waiting[player] = true
		end
	end
	tell("reset_crates")
	log("the train was blocked for too long: players in its way return, and crates are put back")
end

function told(self, message, who)
	if message == "to_station" then
		if who then
			waiting[who] = true
		end
	elseif message == "train_blocked" then
		local name = get(self, "train")
		if name ~= "" and who == find(name) then
			blocked(self, who)
		end
	end
end

function tick(self)
	local action = get(self, "action")
	if action ~= "" then
		for _, player in players() do
			if was_pressed(player, action) then
				waiting[player] = true
			end
		end
	end
	for player in waiting do
		if bring(self, player) then
			waiting[player] = nil
		end
	end
end
