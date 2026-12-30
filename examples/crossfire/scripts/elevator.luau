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

-- Distant players see a start smoothly if they know about it this many seconds before.
local NOTICE = 0.25

local function place_of(self, away)
	return if away then get(self, "move") else vector.zero
end

local function is_resting(self)
	return offset(self) == place_of(self, get(self, "away"))
end

-- Remembers last what it does: a call that was cut short is repeated.
local function turn(self, delay)
	local away = not get(self, "away")
	set_timer(self)
	move_to(self, place_of(self, away), get(self, "speed"), delay)
	set(self, "away", away)
end

function started(self)
	move_to(self, place_of(self, get(self, "away")))
end

function stepped_on(self)
	if get(self, "wait") >= 0 and is_resting(self) then
		set_timer(self, get(self, "wait"))
	end
end

function timer(self)
	if #riders(self) > 0 then
		turn(self, 0)
	end
end

function activated(self)
	if is_resting(self) then
		turn(self, NOTICE)
	end
end

function blocked(self)
	turn(self, 0)
end
