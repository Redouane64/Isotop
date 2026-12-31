-- A crane that runs along its rail while a player holds the use key on one of its
-- buttons. At each end it turns around, so it never leaves the rail.
--
--     entity crane  name crane   move "10 0 0"  use false
--     entity crane  name button  drives crane
--
-- What has `drives` is a button. Several can belong to the same crane.
entity_type("crane", "Runs back and forth on its rail while a player holds one of its buttons")
needs_shapes()
property("move", vector.create(10, 0, 0), "Where the other end of its rail is, in metres from where the map puts it")
property("speed", 1.5, "Metres per second")
links("drives", "For a button: the crane that it moves")
state("held", false, "A button: whether someone holds it")
state("holds", 0, "A crane: how many of its buttons are held")
state("back", false, "A crane: whether it goes back to where the map puts it")

local function goal(crane)
	return if get(crane, "back") then vector.zero else get(crane, "move")
end

local function go(crane)
	if offset(crane) == goal(crane) then
		set(crane, "back", not get(crane, "back"))
	end
	move_to(crane, goal(crane), get(crane, "speed"))
end

local function hold(self, held)
	local crane = find(get(self, "drives"))
	if not crane or get(self, "held") == held then
		return
	end
	set(self, "held", held)
	local before = get(crane, "holds")
	local now = before + if held then 1 else -1
	set(crane, "holds", now)
	if before == 0 then
		go(crane)
	elseif now == 0 then
		move_to(crane, offset(crane))
	end
end

function used(self)
	hold(self, true)
end

function released(self)
	hold(self, false)
end

function arrived(self)
	if get(self, "holds") > 0 then
		go(self)
	end
end

-- Whoever is in the way gets out when it turns around.
function blocked(self)
	if get(self, "holds") > 0 then
		set(self, "back", not get(self, "back"))
		move_to(self, goal(self), get(self, "speed"))
	end
end

-- Only so that `drives` can name a crane.
function activated(self) end
