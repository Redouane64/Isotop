-- An engine that a player drives along a path of the map. Wagons are `follower`
-- entities that name it as their `leader`.
--
--     path rails  at 0 0 0 radius 10  at 60 0 0 radius 10  at 60 30 0 radius 10  at 0 30 0 radius 10  closed
--     entity locomotive  name engine  path rails
--     box min 10 -1.2 0.4  max 16 1.2 0.6  texture metal  entity engine
--     entity follower  name wagon  leader engine
--
-- The use key on the engine, while standing on it, takes the controls, and gives
-- them back. Forward speeds up, back brakes and then reverses, and without a key
-- the train keeps its speed. Without a driver it rolls to a stop.
--
-- Other scripts:
--   set(engine, "power", true)            lets it reach `full_speed` instead of `speed`
--   set(engine, "path", "way_out")        takes another path; do it while `path_shared` tells a distance
--   tell("call_train", engine, place)     lets it come to a place, if nobody drives: scripts/call_button.luau
--   tell("call_train", engine, place, 14) the same, at another speed than `call_speed`
--   set(engine, "barred_path", "way_out") with set(engine, "barred", 87.5): its front can't pass this distance
--                                         along that path, and it stops there at once: scripts/exit.luau
--   get(engine, "velocity")               how fast it goes, for crossings and barriers
--   told(self, "train_stopped", engine, speed)  it ran into what `barred` says, at this speed
--   told(self, "train_arrived", engine)   it has come where it was called
--   told(self, "train_blocked", engine)   something is in its way
entity_type("locomotive", "An engine that a player drives along a path: the use key takes the controls, forward speeds up, back brakes and then reverses")
icon("train")
needs_shapes()
property("path", "", "The path that it follows. Draw its shapes on a straight part of it")
means("path", "path")
property("speed", 8, "The fastest it goes")
range("speed", 0.5, 36)
unit("speed", "m/s", 1)
property("full_speed", 14, "The fastest it goes while `power` is true")
range("full_speed", 0.5, 36)
unit("full_speed", "m/s", 1)
property("power", false, "Whether it reaches `full_speed` instead of `speed`. A script sets it in the game")
property("gain", 1.5, "How much faster it gets each second")
range("gain", 0.1, 20)
unit("gain", "m/s²", 0.5)
property("brake", 3, "How much slower it gets each second when the driver brakes")
range("brake", 0.1, 20)
unit("brake", "m/s²", 0.5)
property("roll", 1, "How much slower it gets each second when nobody drives")
range("roll", 0.1, 20)
unit("roll", "m/s²", 0.5)
property("idle", 60, "After so many seconds without a key, the driver loses the controls")
range("idle", 1, 3600)
unit("idle", "s", 10)
property("call_speed", 3, "How fast it comes when it is called")
range("call_speed", 0.5, 36)
unit("call_speed", "m/s", 1)
property("axles", 4, "How many metres are between its two axles, which both stay on the path. 0 is for its middle alone")
range("axles", 0, 30)
unit("axles", "m", 0.5)
property("faces", "everywhere", "How it turns with the path")
choices("faces", "everywhere sides nowhere", { "It also tilts on hills", "It stays level", "It only moves" })
property("nose", 3, "How many metres its front is ahead of its middle, for barriers and crossings")
range("nose", 0, 30)
unit("nose", "m", 0.5)
property("tail", 17, "How many metres the end of its last wagon is behind its middle, for crossings")
range("tail", 0, 200)
unit("tail", "m", 1)
property("barred_path", "", "The path on which something stands that it can't pass, such as a barrier. The script of that thing sets this in the game")
means("barred_path", "path")
property("barred", 0, "How far along `barred_path` that is, in metres. Its front stops there. 0 for nothing")
range("barred", 0, 100000)
unit("barred", "m", 1)
property("horn", "primary", "The action of the game's controls that sounds the horn while driving. Empty for none")
property("horn_sound", "", "The sound of the horn. Without one, the script only writes `horn` to the log")
means("horn_sound", "sound")
state("order", "", "What it was told last, so that it is told again only when that changes")
state("was_at", 0, "How far along the path it was at the last step, to know its speed")
state("idle_since", 0, "When the driver pressed a key last")
state("calling", false, "Whether it is on its way to where it was called")
state("call_to", 0, "How far along the path it was called")
state("wait_until", 0, "When it tries again after something was in its way")
state("call_pace", 0, "How fast it comes this time, if whoever called it said so. 0 for `call_speed`")
state("velocity", 0, "How fast it goes along its path now, in metres per second. Negative backwards. Other scripts read it")
state("on_path", "", "The path that it was on at the last step, to notice when a switch changes it")

-- How far it goes on a closed path before it is told again.
local FAR = 5000

local function is_closed(path)
	local length = path_length(path)
	local first = path_place(path, 0)
	local last = path_place(path, length)
	return vector.magnitude(first - last) < 0.01
end

local function go(self, path, speed, distance, gain)
	local axles = get(self, "axles")
	follow_path(self, path, speed, distance, gain, 0, get(self, "faces"), if axles > 0 then axles else nil)
end

local function horn(self)
	local sound = get(self, "horn_sound")
	if sound ~= "" then
		play_sound(sound, self, 120)
	else
		-- The sound comes in the sound step of the plan.
		log("horn")
	end
end

local function rides(self, player)
	for _, rider in riders(self) do
		if rider == player then
			return true
		end
	end
	return false
end

function started(self)
	local path = get(self, "path")
	if path ~= "" then
		set(self, "was_at", path_distance(self, path))
		set(self, "on_path", path)
	end
end

function used(self)
	local player = user(self)
	if not player then
		return
	end
	local driver = controller(self)
	if driver == player then
		player_control(player) -- They get up.
		log("the driver got up")
	elseif driver then
		show_message("Someone else is driving", 2, player)
	elseif not rides(self, player) then
		show_message("Step into the cab to drive", 2, player)
	elseif player_control(player, self) then
		set(self, "idle_since", time())
		set(self, "calling", false)
		log("a driver took the controls")
	else
		show_message("Someone else is driving", 2, player)
	end
end

function told(self, message, train, place, speed)
	if message ~= "call_train" or train ~= self or controller(self) then
		return
	end
	local path = get(self, "path")
	if path == "" then
		return
	end
	local length = path_length(path)
	local here = path_distance(self, path)
	local way = path_nearest(path, place) - here
	if is_closed(path) then
		-- The shorter way around.
		way = way % length
		if way > length / 2 then
			way -= length
		end
	end
	set(self, "call_to", here + way)
	set(self, "calling", true)
	set(self, "call_pace", if type(speed) == "number" and speed > 0 then speed else 0)
	set(self, "order", "")
	horn(self)
	log(`called, {math.round(math.abs(way))} metres {if way < 0 then "back" else "ahead"}`)
end

function arrived(self)
	if get(self, "calling") and get(self, "order") == "call" then
		set(self, "calling", false)
		log("arrived where it was called")
		tell("train_arrived", self)
	end
	set(self, "order", "")
end

function blocked(self)
	set(self, "order", "")
	set(self, "wait_until", time() + 0.5)
	tell("train_blocked", self)
end

function tick(self)
	local path = get(self, "path")
	if path == "" then
		return
	end
	local at = path_distance(self, path)
	local was_at = get(self, "was_at")
	local velocity = (at - was_at) * 60
	set(self, "was_at", at)
	if path ~= get(self, "on_path") then
		-- A switch led it on to another path, which counts its metres from elsewhere.
		set(self, "on_path", path)
		velocity = get(self, "velocity")
		-- Where it was called is as far ahead as before.
		set(self, "call_to", get(self, "call_to") + at - was_at - velocity / 60)
	elseif math.abs(velocity) > 100 then
		velocity = 0 -- It was put somewhere else.
	end
	if velocity ~= get(self, "velocity") then
		set(self, "velocity", velocity)
	end
	local pace = math.abs(velocity)
	local ahead = velocity >= 0

	local driver = controller(self)
	local wish = 0
	if driver then
		wish = player_wish(driver)
		local action = get(self, "horn")
		local sounds = action ~= "" and was_pressed(driver, action)
		if sounds then
			horn(self)
		end
		if wish ~= 0 or sounds then
			set(self, "idle_since", time())
		elseif time() - get(self, "idle_since") >= get(self, "idle") then
			player_control(driver)
			show_message("You let go of the controls", 3, driver)
			log("the driver did nothing for too long")
			driver = nil
		end
	end

	-- What it should do now.
	local want
	if driver then
		if wish > 0.3 then
			want = if pace > 0.1 and not ahead then "brake" else "forward"
		elseif wish < -0.3 then
			want = if pace > 0.1 and ahead then "brake" else "back"
		else
			want = if pace > 0.1 then "hold" else "rest"
		end
	elseif get(self, "calling") then
		local back = get(self, "call_to") < at
		want = if pace > 0.1 and back == ahead then "brake" else "call"
	else
		want = "roll"
	end

	-- Something that it can't pass, such as a barrier: its front stops there at once.
	local barred = if get(self, "barred_path") == path then get(self, "barred") else 0
	if barred > 0 then
		local front = at + get(self, "nose")
		local there = front + (if ahead then pace / 60 else 0) >= barred - 0.02 and front <= barred + 1
		local onward = want == "forward" or ((want == "hold" or want == "roll") and ahead) or (want == "call" and get(self, "call_to") > at)
		if there and onward then
			if want == "call" then
				set(self, "calling", false)
			end
			want = if pace > 0.1 and ahead and front < barred - 0.02 then "crash" else "rest"
		end
	end

	local top = if get(self, "power") then get(self, "full_speed") else get(self, "speed")
	local order = `{want} {top} {path}`
	if order == get(self, "order") or time() < get(self, "wait_until") then
		return
	end
	set(self, "order", order)

	local closed = is_closed(path)
	local gain = get(self, "gain")
	local function onward(speed, forward)
		if forward then
			go(self, path, speed, if closed then at + FAR else nil, gain)
		else
			go(self, path, speed, if closed then at - FAR else 0, gain)
		end
	end
	-- Comes to rest as fast as `slower` says. Telling it to turn back while it
	-- still goes would stop it at once, so everything else waits for this.
	local function slow_down(slower)
		if pace > 0.05 then
			local way = pace * pace / (2 * slower)
			go(self, path, pace, at + if ahead then way else -way, slower)
		end
	end

	if want == "forward" then
		onward(top, true)
	elseif want == "back" then
		onward(top, false)
	elseif want == "hold" then
		onward(math.min(pace, top), ahead)
	elseif want == "brake" then
		slow_down(get(self, "brake"))
	elseif want == "crash" then
		go(self, path, math.max(pace, 1), barred - get(self, "nose"), 1000)
		log(`stopped by a barrier at {math.round(pace * 10) / 10} m/s`)
		tell("train_stopped", self, pace)
	elseif want == "call" then
		set(self, "order", "call")
		local pace_there = get(self, "call_pace")
		go(self, path, if pace_there > 0 then pace_there else get(self, "call_speed"), get(self, "call_to"), gain)
	elseif want == "roll" then
		slow_down(get(self, "roll"))
	end
end
