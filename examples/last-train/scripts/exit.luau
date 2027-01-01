-- A barrier across a track that only a fast train of scripts/train.luau breaks,
-- and the end of the game behind it.
--
--     entity barrier  name barrier  train engine  path way_out  breaks_at 12  end_place "110 -34 0.15"
--     box min 53.8 -37.8 0  max 54.2 -31.2 4  texture planks  entity barrier
--
-- A slower train stops in front of it, and can back up for another run. When the
-- train has passed `end_place`, all screens go dark, everyone reads the ending, and
-- after `seconds` the map starts again. With the rule `after-exit = "stay"` of a
-- server, or `after stay` in the map, the riders and the train return to the
-- station instead, the barrier is whole again, and the game goes on.
--
-- Other scripts:
--   told(self, "to_station", player)      hear this to bring a player back: scripts/back_to_station.luau
entity_type("barrier", "A barrier across a track that breaks only when a train hits it fast enough. When the train has passed a place behind it, the game ends and starts again")
icon("wall")
needs_shapes()
property("train", "engine", "The name of the train, an entity of the type `locomotive`")
property("path", "way_out", "The path that it stands across")
means("path", "path")
property("breaks_at", 12, "How fast the train has to hit it to break it. A slower one stops in front of it")
range("breaks_at", 0, 36)
unit("breaks_at", "m/s", 1)
property("depth", 0.4, "How thick it is along the track. The train stops half of that before its middle")
range("depth", 0, 10)
unit("depth", "m", 0.1)
property("end_place", vector.zero, "A place on the path behind it. The game ends when the middle of the train has passed it. Never unless given")
means("end_place", "place")
property("line_1", "The last train has left the yard.", "The first line of the ending. Empty for none")
property("line_2", "Behind it the lamps go out, one after the other.", "The second line of the ending")
property("line_3", "Nobody is left to see where the rails lead.", "The third line of the ending")
property("seconds", 30, "How long the ending stays before the map starts again")
range("seconds", 1, 600)
unit("seconds", "s", 5)
property("map", "maps/start.map", "The map that starts after the ending")
property("after", "again", "What happens after the ending, unless the rule of a server says so")
choices("after", "again stay", { "The map starts again", "The riders and the train return, the barrier is whole again and the game goes on" })
property("rule", "after-exit", "The name of the rule with which the owner of a server chooses `again` or `stay`")
property("home", vector.zero, "A place on the path where the train returns to with `stay`")
means("home", "place")
property("home_speed", 14, "How fast it returns there")
range("home_speed", 0.5, 36)
unit("home_speed", "m/s", 1)
property("switch", "", "The name of a `track_switch` that is set back with `stay`")
state("broken", false, "Whether the train broke it")
state("ending", 0, "When the ending began. 0 before that")
state("leaving", false, "Whether it has asked for the map to start again, which can take some seconds")
state("returning", false, "Whether the train is on its way back, after which the barrier is whole again")

local BLACK = vector.zero

-- How far along the path the front of the train meets it.
local function wall(self, path)
	return path_nearest(path, place(self)) - get(self, "depth") / 2
end

local function bar(self, train)
	local path = get(self, "path")
	set(train, "barred_path", path)
	set(train, "barred", wall(self, path))
end

function started(self)
	local train = find(get(self, "train"))
	if train then
		bar(self, train)
	else
		log(`there is no train called {get(self, "train")}`)
	end
end

local function finish(self, train)
	local after = get(self, "after")
	local rule = server_rule(get(self, "rule"))
	if rule == "stay" or rule == "again" then
		after = rule
	end
	if after ~= "stay" then
		-- Until the new map is there, this one goes on in the dark.
		set(self, "leaving", true)
		log("the yard starts again")
		change_map(get(self, "map"))
		return
	end
	set(self, "ending", 0)
	set(self, "returning", true)
	-- Everyone behind the barrier returns to the station, and so does the train.
	local path = get(self, "path")
	local from = wall(self, path)
	for _, player in players() do
		if path_nearest(path, (player_place(player))) > from then
			tell("to_station", player)
		end
	end
	local driver = controller(train)
	if driver then
		player_control(driver)
	end
	local home = get(self, "home")
	if home ~= vector.zero then
		tell("call_train", train, home, get(self, "home_speed"))
	end
	local switch = get(self, "switch")
	local lever = if switch ~= "" then find(switch) else nil
	if lever then
		set(lever, "thrown", false)
	end
	flash_screen(BLACK, 3)
	log("the riders and the train return to the station")
end

function timer(self)
	local train = find(get(self, "train"))
	if get(self, "ending") == 0 or not train then
		return
	end
	if not get(self, "leaving") and time() - get(self, "ending") >= get(self, "seconds") then
		finish(self, train)
	end
	if get(self, "ending") > 0 then
		-- A flash fades, so a new one keeps the screens dark.
		flash_screen(BLACK, 60)
		set_timer(self, 2)
	end
end

function tick(self)
	if get(self, "ending") > 0 then
		return
	end
	local train = find(get(self, "train"))
	local path = get(self, "path")
	if not train or get(train, "path") ~= path then
		return
	end
	local at = path_distance(train, path)
	if get(self, "returning") then
		-- Whole again as soon as the train is in front of it.
		if at + get(train, "nose") < wall(self, path) - 2 then
			show(self)
			set(self, "broken", false)
			set(self, "returning", false)
			bar(self, train)
			log("the barrier is whole again")
		end
	elseif not get(self, "broken") then
		local speed = get(train, "velocity")
		local gap = wall(self, path) - (at + get(train, "nose"))
		-- Two steps before the train would stop itself there.
		if speed >= get(self, "breaks_at") and gap <= speed / 30 + 0.1 and gap > -1 then
			set(self, "broken", true)
			set(train, "barred", 0)
			shake_screen(place(self), 1.5, 1.5, 40)
			-- The crash comes in the sound step of the plan.
			log(`the train broke through at {math.round(speed * 10) / 10} m/s`)
			shatter(self, true)
		end
	else
		local end_place = get(self, "end_place")
		if end_place ~= vector.zero and at >= path_nearest(path, end_place) then
			set(self, "ending", time())
			flash_screen(BLACK, 60)
			local seconds = math.min(get(self, "seconds"), 60)
			for _, line in { get(self, "line_1"), get(self, "line_2"), get(self, "line_3") } do
				if line ~= "" then
					show_message(line, seconds)
				end
			end
			set_timer(self, 2)
			log("the train has left: the ending began")
		end
	end
end
