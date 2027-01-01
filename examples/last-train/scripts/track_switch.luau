-- A lever that sets the points for a train of scripts/train.luau, once it has power.
--
--     entity relay  name exit-power  target exit-lever  wait -1
--     entity track_switch  name exit-lever  train engine  main loop  branch way_out  signals exit-signals  red switch-red  green switch-green
--     box min 17.8 -27.2 1.85  max 18.2 -26.8 2.15  texture metal  entity exit-lever
--
-- Activating it gives it power: its signals come on, and everyone reads `opened`.
-- Then the use key throws it: the train takes `branch` as soon as all of it is
-- where both paths are the same, and gets its full power. The use key again leads
-- it back to `main`.
--
-- Other scripts:
--   set(lever, "thrown", false)           sets the points back to `main`
entity_type("track_switch", "A lever that leads a train on to another path, once something has activated it to give it power")
icon("lever")
needs_shapes()
property("train", "engine", "The name of the train, an entity of the type `locomotive`")
property("main", "loop", "The path that the train takes at first")
means("main", "path")
property("branch", "way_out", "The path that the train takes once the lever is thrown. It lies on `main` where they share the track")
means("branch", "path")
property("signals", "", "The names of lamps that come on when it gets power, with spaces between them")
property("red", "", "The name of a lamp that shines while it has power and leads to `main`")
property("green", "", "The name of a lamp that shines while it leads to `branch`")
property("full_power", true, "Whether throwing it also gives the train its full speed, which it keeps")
property("no_power", "No power", "What a player reads who uses it before it has power")
property("opened", "The way out is open", "What everyone reads when it gets power. Empty for nothing")
state("powered", false, "Whether it has power. Activating it gives it power")
property("thrown", false, "Whether it leads to `branch`. The lever changes it in the game, and another script can set it back")
state("waiting", false, "Whether the train still has to get to where it can change its path")

local function lamp(name, on)
	if name == "" then
		return
	end
	local entity = find(name)
	if entity then
		set(entity, "on", on)
	else
		log(`there is no lamp called {name}`)
	end
end

local function lamps(self)
	local thrown = get(self, "thrown")
	lamp(get(self, "red"), get(self, "powered") and not thrown)
	lamp(get(self, "green"), thrown)
end

function started(self)
	lamps(self)
end

function activated(self)
	if get(self, "powered") then
		return
	end
	set(self, "powered", true)
	for name in string.gmatch(get(self, "signals"), "%S+") do
		lamp(name, true)
	end
	lamps(self)
	local line = get(self, "opened")
	if line ~= "" then
		show_message(line, 8)
	end
	log("power is on: the lever is free")
end

function used(self)
	local player = user(self)
	if not get(self, "powered") then
		if player then
			show_message(get(self, "no_power"), 3, player)
		end
		log("no power")
		return
	end
	local thrown = not get(self, "thrown")
	set(self, "thrown", thrown)
	set(self, "waiting", true)
	lamps(self)
	local train = find(get(self, "train"))
	if thrown and train and get(self, "full_power") then
		set(train, "power", true)
	end
	-- The switch sound comes in the sound step of the plan.
	log(`the lever leads to {if thrown then get(self, "branch") else get(self, "main")}`)
end

-- Another script set it back.
function changed(self)
	set(self, "waiting", true)
	lamps(self)
end

function tick(self)
	if not get(self, "waiting") then
		return
	end
	local train = find(get(self, "train"))
	if not train then
		set(self, "waiting", false)
		return
	end
	local path = if get(self, "thrown") then get(self, "branch") else get(self, "main")
	if get(train, "path") == path then
		set(self, "waiting", false)
	elseif path_shared(train, path) then
		-- All of it is where both paths are the same.
		set(train, "path", path)
		set(self, "waiting", false)
		log(`the train takes {path}`)
	end
end
