-- The controls of a crane: a bridge on rails, a trolley on the bridge, and a hook
-- that lifts a load off a wagon and sets it down on a base, and back.
--
--     entity crane_part  name bridge
--     entity crane_part  name trolley
--     entity crane_part  name hook
--     entity crane_part  name load                      # hangs on the hook, where the map puts both
--     entity follower    name load-on-wagon  leader wagon  distance 0
--     entity crane  name controls  bridge bridge  trolley trolley  hook hook  load load  wagon_load load-on-wagon
--         camera "11 -5 2"  base "0 0 -3"  from "-3 -5 0"  to "3 9 0"
--     box min 0 0 1  max 0.4 0.4 1.4  texture metal  entity controls
--
-- Draw bridge, trolley, hook and load where the hook is highest. The crane then moves
-- them as far as `from` and `to` allow. At first the load is on the wagon, or on the
-- base if there is no `wagon_load`.
--
-- The use key on the controls takes them, and gives them back. The keys for walking
-- move bridge and trolley, `lift` and `lower` name the actions of the game's controls
-- for the hook. The load is one of two entities, and only one of them is visible:
-- `wagon_load` rides on the wagon, and `load` hangs on the hook or stands on the base.
-- Lowered within `snap` metres of the load, the hook finds it by itself and takes it.
-- Lowered with the load within `snap` metres of the base or of the wagon, it sets it
-- down exactly there. Elsewhere the hook stops `free` metres below its highest place,
-- and bridge and trolley move only while it is at least that high.
--
-- It writes to the log what it took and set down, and tells other scripts:
--   told(self, "crane_took", controls, "wagon" or "base")
--   told(self, "crane_set_down", controls, "wagon" or "base")
entity_type("crane", "The controls of a crane: the use key takes them, the keys for walking move bridge and trolley, and two actions lift and lower the hook, which carries a load between a wagon and a base")
icon("button")
needs_shapes()
property("bridge", "", "The name of the bridge, which moves north and south")
property("trolley", "", "The name of the trolley, which also moves east and west")
property("hook", "", "The name of the hook, which also moves up and down")
property("load", "", "The name of the load that hangs on the hook or stands on the base. Draw it hanging on the hook")
property("wagon_load", "", "The name of the same load on its wagon, a `follower`. Only one of the two is visible")
property("base", vector.create(0, 0, -3), "Where the load stands on its base, in metres from where the map puts `load`")
property("from", vector.create(-3, -5, 0), "How far the hook goes west and south of where the map puts it, as two negative numbers and a 0")
property("to", vector.create(3, 5, 0), "How far it goes east and north")
property("free", 1.5, "How far below its highest place the hook goes where nothing is to take or to set down. Bridge and trolley only move while it is that high")
unit("free", "m", 0.5)
property("snap", 1, "How near the hook must be to the load, the base or the wagon, seen from above, to find the place by itself")
unit("snap", "m", 0.5)
property("speed", 3, "How fast bridge and trolley move")
range("speed", 0.1, 20)
unit("speed", "m/s", 0.5)
property("lift_speed", 2, "How fast the hook goes up and down")
range("lift_speed", 0.1, 20)
unit("lift_speed", "m/s", 0.5)
property("forward", vector.create(-1, 0, 0), "Where the key for forward moves the hook, seen from above. The key for right moves it to the right of that")
property("camera", vector.zero, "From where the player at the controls sees. With their own eyes unless given")
means("camera", "place")
property("view", vector.create(-1, 0, 0), "Where they look at first")
property("aside", 60, "How far they can look to each side of that")
unit("aside", "°", 5)
property("upward", 40, "How far they can look up and down from that")
unit("upward", "°", 5)
property("lift", "secondary", "The action of the game's controls that lifts the hook")
property("lower", "primary", "The action of the game's controls that lowers the hook")
property("taken", "Someone else is at the controls", "What a player reads who wants the controls while another has them")
property("high", "Lift the hook first", "What the player reads who moves the crane while the hook is too low")
property("motor_sound", "", "The sound when the crane starts to move. None unless given")
means("motor_sound", "sound")
property("down_sound", "", "The sound when the load is set down. None unless given")
means("down_sound", "sound")
state("load_at", "", "Where the load is: `wagon`, `hook` or `base`")
state("home", vector.zero, "Where the middle of `load` is where the map puts it")
state("wagon_was", vector.zero, "Where the load on the wagon was at the last step, to know whether the wagon stands")
state("stands", 0, "For how many steps the wagon has stood")
state("moving", false, "Whether the crane was told to move at the last step")
state("touched", false, "Whether the hook has done its work down there, until it is lifted again")
state("told_high", 0, "When the player last read that the hook is too low")

-- How near to a place counts as there.
local NEAR = 0.02
-- How far ahead each step aims, in seconds.
local AHEAD = 0.2

local function parts(self)
	local bridge = find(get(self, "bridge"))
	local trolley = find(get(self, "trolley"))
	local hook = find(get(self, "hook"))
	local load = find(get(self, "load"))
	if bridge and trolley and hook and load then
		return bridge, trolley, hook, load
	end
	return nil
end

local function flat(way)
	return vector.create(way.x, way.y, 0)
end

-- Where the hook is, in metres from where the map puts it. While it carries the load,
-- the load says so, because that is what gets stuck first.
local function now(self, hook, load)
	return offset(if get(self, "load_at") == "hook" then load else hook)
end

local function put(self, at, speed)
	local bridge, trolley, hook, load = parts(self)
	if not bridge then
		return
	end
	move_to(bridge, vector.create(0, at.y, 0), speed)
	move_to(trolley, flat(at), speed)
	move_to(hook, at, speed)
	if get(self, "load_at") == "hook" then
		move_to(load, at, speed)
	end
end

-- The place below the hook where it has something to do, as an offset of the hook,
-- and its name. Nothing if the hook is not within `snap` of one.
local function below(self, at)
	local where = get(self, "load_at")
	local snap = get(self, "snap")
	local best, name
	local function try(place, its_name)
		local away = vector.magnitude(flat(place - at))
		if away <= snap and (not best or away < vector.magnitude(flat(best - at))) then
			best, name = place, its_name
		end
	end
	if where == "hook" or where == "base" then
		try(get(self, "base"), "base")
	end
	if where == "hook" or where == "wagon" then
		local wagon_load = find(get(self, "wagon_load"))
		if wagon_load and get(self, "stands") >= 30 then
			try(place(wagon_load) - get(self, "home"), "wagon")
		end
	end
	return best, name
end

local function clamp(self, at, lowest)
	return vector.create(
		math.clamp(at.x, get(self, "from").x, get(self, "to").x),
		math.clamp(at.y, get(self, "from").y, get(self, "to").y),
		math.clamp(at.z, lowest, 0)
	)
end

local function sound(self, property)
	local name = get(self, property)
	if name ~= "" then
		play_sound(name, self, 60)
	end
end

-- The hook has come down on the place called `name`.
local function touch(self, name, spot)
	local _, _, hook, load = parts(self)
	local wagon_load = find(get(self, "wagon_load"))
	if get(self, "load_at") == "hook" then
		if name == "wagon" and wagon_load then
			hide(load)
			show(wagon_load)
		else
			move_to(load, spot)
		end
		set(self, "load_at", name)
		sound(self, "down_sound")
		log(`set the load down on the {name}`)
		tell("crane_set_down", self, name)
	else
		if name == "wagon" and wagon_load then
			move_to(load, offset(hook))
			hide(wagon_load)
			show(load)
		end
		set(self, "load_at", "hook")
		log(`took the load from the {name}`)
		tell("crane_took", self, name)
	end
end

function started(self)
	local bridge, _, _, load = parts(self)
	if not bridge then
		log("a crane needs `bridge`, `trolley`, `hook` and `load`")
		return
	end
	set(self, "home", place(load) - offset(load))
	if get(self, "load_at") ~= "" then
		return -- A saved game goes on.
	end
	local wagon_load = find(get(self, "wagon_load"))
	if wagon_load then
		set(self, "load_at", "wagon")
		hide(load)
	else
		set(self, "load_at", "base")
		move_to(load, get(self, "base"))
		if wagon_load then
			hide(wagon_load)
		end
	end
end

function used(self)
	local player = user(self)
	if not player then
		return
	end
	if player_controls(player) == self then
		player_control(player) -- They let go.
		log("the crane is free")
		return
	end
	local camera = get(self, "camera")
	local has
	if camera == vector.zero then
		has = player_control(player, self)
	else
		has = player_control(player, self, camera, get(self, "view"), get(self, "aside"), get(self, "upward"))
	end
	if has then
		log("a player took the crane")
	else
		show_message(get(self, "taken"), 2, player)
		log("someone else is at the controls")
	end
end

function tick(self)
	local bridge, _, hook, load = parts(self)
	if not bridge then
		return
	end

	-- Whether the wagon stands.
	local wagon_load = find(get(self, "wagon_load"))
	if wagon_load then
		local is = place(wagon_load)
		if vector.magnitude(is - get(self, "wagon_was")) < 0.001 then
			set(self, "stands", math.min(get(self, "stands") + 1, 1000))
		else
			set(self, "stands", 0)
		end
		set(self, "wagon_was", is)
	end

	local player = controller(self)
	local at = now(self, hook, load)
	if not player then
		if get(self, "moving") then
			set(self, "moving", false)
			put(self, at, get(self, "speed"))
		end
		return
	end

	local free = -get(self, "free")
	local spot, name = below(self, at)
	local lowest = if spot then math.min(spot.z, free) else free
	if spot and at.z > spot.z + 0.1 then
		set(self, "touched", false)
	elseif not spot then
		set(self, "touched", false)
	end

	local speed = get(self, "speed")
	local lift_speed = get(self, "lift_speed")
	local way = vector.zero
	local up = 0
	if is_held(player, get(self, "lift")) then
		up += 1
	end
	if is_held(player, get(self, "lower")) then
		up -= 1
	end

	local ahead, right = player_wish(player)
	local wants = math.abs(ahead) > 0.3 or math.abs(right) > 0.3
	if at.z >= free - NEAR then
		if wants then
			local forward = flat(get(self, "forward"))
			local aside = vector.create(forward.y, -forward.x, 0)
			way = (forward * ahead + aside * right) * speed
		end
	elseif wants and time() - get(self, "told_high") > 2 then
		set(self, "told_high", time())
		show_message(get(self, "high"), 2, player)
	end

	-- Below the free height, the hook finds the place by itself.
	if spot and up < 0 and not get(self, "touched") then
		local goal = clamp(self, spot, lowest)
		local aside = flat(goal - at)
		local far = vector.magnitude(aside)
		if far > NEAR then
			-- First above it, then down.
			way = aside / far * math.min(speed, far / AHEAD)
			lowest = math.max(lowest, math.min(at.z, free))
		elseif at.z <= goal.z + NEAR then
			touch(self, name, spot)
			set(self, "touched", true)
			put(self, goal)
			set(self, "moving", false)
			return
		else
			way = vector.zero
		end
	end
	if get(self, "touched") and up < 0 then
		up = 0
	end

	local speed_now = way + vector.create(0, 0, up * lift_speed)
	local fast = vector.magnitude(speed_now)
	if fast < 0.01 then
		if get(self, "moving") then
			set(self, "moving", false)
			put(self, at, speed)
		end
		return
	end
	if not get(self, "moving") then
		set(self, "moving", true)
		sound(self, "motor_sound")
	end
	put(self, clamp(self, at + speed_now * AHEAD, lowest), fast)
end
