-- A warning where people cross a track, or where a train of scripts/train.luau
-- comes out of a tunnel: its lamp blinks from some seconds before the train arrives
-- until it has passed.
--
--     entity lamp  name warn-yard  on false  pattern aaaaazzzzz
--     box min 9.4 7.9 2  max 9.6 8.1 2.2  texture lamp  fit  entity warn-yard
--     entity crossing  name crossing-yard  train engine  at "12 8 0.15"  lamp warn-yard
--
-- It looks only a few times each second, and only at where the train is and how
-- fast it goes.
entity_type("crossing", "Lets a lamp blink from some seconds before a train arrives at a place on its track until it has passed")
icon("lamp")
property("train", "engine", "The name of the train, an entity of the type `locomotive`")
property("at", vector.zero, "The place on the track that it warns about")
means("at", "place")
property("lamp", "", "The name of the `lamp` that blinks, which the map gives `on false`")
property("warn", 4, "How many seconds before the train arrives it begins")
range("warn", 0.5, 60)
unit("warn", "s", 1)
property("every", 0.25, "How many seconds pass between two looks at the train")
range("every", 0.05, 5)
unit("every", "s", 0.05)
state("warns", false, "Whether it warns now")

-- Where each crossing is along the path that the train is on.
local places = {}

local function along(self, path)
	local known = places[self]
	if known and known.path == path then
		return known
	end
	local at = get(self, "at")
	local distance = path_nearest(path, at)
	local length = path_length(path)
	known = {
		path = path,
		distance = distance,
		length = length,
		-- On another track, such as beyond a switch, the train never comes here.
		near = vector.magnitude(path_place(path, distance) - at) < 3,
		closed = vector.magnitude(path_place(path, 0) - path_place(path, length)) < 0.01,
	}
	places[self] = known
	return known
end

local function comes(self)
	local train = find(get(self, "train"))
	if not train then
		return false
	end
	local path = get(train, "path")
	if path == "" then
		return false
	end
	local known = along(self, path)
	if not known.near then
		return false
	end
	local speed = get(train, "velocity")
	local gap = known.distance - path_distance(train, path)
	if known.closed then
		gap = (gap + known.length / 2) % known.length - known.length / 2
	end
	local nose = get(train, "nose")
	local tail = get(train, "tail")
	if gap <= nose and gap >= -tail then
		return math.abs(speed) > 0.2 -- It is passing.
	elseif gap > 0 then
		return speed > 0.2 and gap - nose <= speed * get(self, "warn")
	else
		return speed < -0.2 and -gap - tail <= -speed * get(self, "warn")
	end
end

function started(self)
	-- Not all in the same step.
	set_timer(self, get(self, "every") * random(1, 2))
end

function timer(self)
	set_timer(self, get(self, "every"))
	local warns = comes(self)
	if warns == get(self, "warns") then
		return
	end
	set(self, "warns", warns)
	local name = get(self, "lamp")
	local lamp = if name ~= "" then find(name) else nil
	if lamp then
		set(lamp, "on", warns)
	end
	if warns then
		-- The bell comes in the sound step of the plan: play_sound("bell", get(self, "at"), 40)
		log("bell")
	end
end
