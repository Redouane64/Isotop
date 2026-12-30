-- A lift that goes to its other end when it is activated, or a while after someone
-- steps on, and stays there.
--
--     entity elevator  name lift  move "0 0 4"
--     entity button    name upstairs  target lift  touch false  use true
--
-- One button at each end is enough to call it. While it moves, buttons do nothing.
-- If something is in its way, it turns around, so nobody is trapped below it.
entity_type("elevator", "Carries players between two ends, where it waits for the next one")
needs_shapes()
property("move", vector.create(0, 0, 3), "Where its other end is, in metres from where the map puts it")
property("speed", 2, "Metres per second")
property("wait", 1, "Seconds until it starts after someone steps on. Only buttons start it if negative")
property("away", false, "Whether it is at the other end at first. Later, whether it is there or on its way there")
state("started", false, "It has gone to its first place")
state("boarded", false, "Someone is on it")

-- Distant players see a start smoothly if they know about it this many seconds before.
local NOTICE = 0.25

local function target(self)
	return if get(self, "away") then get(self, "move") else vector.zero
end

local function turn(self, delay)
	set(self, "away", not get(self, "away"))
	set_timer(self)
	move_to(self, target(self), get(self, "speed"), delay)
end

local function is_boarded(self)
	for _, player in players() do
		local feet = player_place(player)
		local _, _, below = trace(feet + vector.create(0, 0, 0.1), feet - vector.create(0, 0, 0.2))
		if below == self then
			return true
		end
	end
	return false
end

function tick(self)
	if not get(self, "started") then
		set(self, "started", true)
		move_to(self, target(self), 100000)
		return
	end
	local boarded = is_boarded(self)
	if boarded == get(self, "boarded") then
		return
	end
	set(self, "boarded", boarded)
	if not boarded then
		set_timer(self)
	elseif get(self, "wait") >= 0 and offset(self) == target(self) then
		set_timer(self, get(self, "wait"))
	end
end

function timer(self)
	turn(self, 0)
end

function activated(self)
	if offset(self) == target(self) then
		turn(self, NOTICE)
	end
end

function blocked(self)
	turn(self, 0)
end
