entity_type("race", "Game mode: players run from flag to flag, and the best time stays on the screen")
links("flags", "The names of the flags in their order, with spaces between them. The first is also the end of a lap")
property("laps", 2, "How many laps a race has")
property("reach", 2, "How close to a flag players have to get, in metres")
state("record", 0, "The best time so far, in seconds")

-- For each player who has started: the number of flags they have passed, and when
-- they passed the first.
local passed = {}
local since = {}

local function flags_of(self)
	local list = {}
	for name in string.gmatch(get(self, "flags"), "%S+") do
		table.insert(list, find(name))
	end
	return list
end

local function show_record(self)
	local record = get(self, "record")
	show_text("top right", if record > 0 then string.format("Best: %.2f s", record) else "No time yet")
end

local function show_next(self, player, count)
	local done = passed[player]
	if done then
		local lap, flag = (done - 1) // count + 1, done % count + 1
		show_text("top", `Lap {lap} of {get(self, "laps")}, on to flag {flag}`, player)
	else
		show_text("top", "Run to flag 1 to start", player)
	end
end

local function finish(self, player)
	local seconds = time() - since[player]
	local record = get(self, "record")
	local is_best = record == 0 or seconds < record
	if is_best then
		set(self, "record", seconds)
		show_record(self)
	end
	local text = string.format("%.2f seconds", seconds)
	show_message(if is_best then `{text}, the best time!` else text, 5, player)
end

function started(self)
	show_record(self)
	set_timer(self, 0.1)
end

-- Ten times in a second.
function timer(self)
	set_timer(self, 0.1)
	local flags = flags_of(self)
	for number, flag in flags do
		for _, player in players(place(flag), get(self, "reach")) do
			local count = passed[player]
			if (count or 0) % #flags + 1 ~= number then
				continue
			end
			activate(flag, player)
			if count == nil then
				since[player] = time()
			elseif count == get(self, "laps") * #flags then
				-- The end of one race starts the next.
				finish(self, player)
				since[player] = time()
				count = 0
			end
			passed[player] = (count or 0) + 1
		end
	end
	for _, player in players() do
		show_next(self, player, #flags)
	end
	for player in passed do
		if not is_playing(player) then
			passed[player] = nil
			since[player] = nil
		end
	end
end
