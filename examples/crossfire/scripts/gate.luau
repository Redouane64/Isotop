-- A gate of one or more leaves that opens or closes each time it is activated.
--
--     entity gate  name left   move "-2 0 0"  open true  leaves right
--     entity gate  name right  move "2 0 0"   open true
--
-- The map puts the leaves where the gate is closed, so that they get their light
-- there. Buttons and scripts can activate any leaf, and all of them act together.
-- Another script can lock the gate:
--
--     set(find("left"), "locked", true)            closes it and keeps it closed
--     get(find("left"), "stage") == "closed"       every leaf is in its place
--     set(find("left"), "locked", false)           stays closed until activated
--
-- The settings `open`, `locked`, `open_after` and `refused` belong to the leaf with `leaves`.
entity_type("gate", "Opens or closes when something activates it, and stays that way")
needs_shapes()
property("move", vector.create(1, 0, 0), "How far it goes to open, in metres from where the map puts it")
property("speed", 2, "Metres per second")
property("open", false, "Whether it is open at first")
links("leaves", "The other leaves, which move together with this one")
property("locked", false, "Closes it and keeps it closed. Activating it then only makes the sound `refused`")
property("open_after", 0, "Seconds until a closed gate opens by itself. Never if 0")
property("refused", "refused", "The sound when it is locked")
state("stage", "", "open, closed, opening or closing")
state("leader", nil, "The leaf that decides for this one")

-- Seconds until a locked gate that was blocked closes again.
local RETRY = 1

local function each_leaf(self, act)
	act(self)
	for leaf in string.gmatch(get(self, "leaves"), "%S+") do
		for _, other in find_all(leaf) do
			act(other)
		end
	end
end

local function place_of(leaf, open)
	return if open then get(leaf, "move") else vector.zero
end

-- Remembers last what it does: a call that was cut short is repeated.
local function go(self, open)
	set_timer(self)
	each_leaf(self, function(leaf)
		move_to(leaf, place_of(leaf, open), get(leaf, "speed"))
	end)
	set(self, "stage", if open then "opening" else "closing")
end

-- What it does by itself, now or later.
local function settle(self)
	local stage = get(self, "stage")
	if get(self, "locked") then
		if stage == "open" or stage == "opening" then
			go(self, false)
		end
	elseif stage == "closed" and get(self, "open_after") > 0 then
		set_timer(self, get(self, "open_after"))
	end
end

local function start(self)
	local open = get(self, "open")
	each_leaf(self, function(leaf)
		set(leaf, "leader", self)
		if open then
			move_to(leaf, place_of(leaf, true))
		end
	end)
	set(self, "stage", if open then "open" else "closed")
	settle(self)
end

function started(self)
	if get(self, "leader") == nil then
		start(self)
	end
end

function arrived(self)
	local leader = get(self, "leader")
	local open = get(leader, "stage") == "opening"
	local all = true
	each_leaf(leader, function(leaf)
		all = all and offset(leaf) == place_of(leaf, open)
	end)
	if all then
		set(leader, "stage", if open then "open" else "closed")
		settle(leader)
	end
end

function changed(self)
	if get(self, "leader") == self then
		settle(self)
	end
end

function timer(self)
	if get(self, "locked") then
		settle(self)
	elseif get(self, "stage") == "closed" then
		go(self, true)
	end
end

function activated(self)
	local leader = get(self, "leader") or self
	if get(leader, "locked") then
		play_sound(get(leader, "refused"), self)
		return
	end
	local stage = get(leader, "stage")
	go(leader, stage == "closed" or stage == "closing")
end

function blocked(self)
	local leader = get(self, "leader") or self
	-- Whoever is in the way gets out when it opens. While it opens, it only goes on.
	go(leader, true)
	if get(leader, "locked") then
		set_timer(leader, RETRY)
	end
end
