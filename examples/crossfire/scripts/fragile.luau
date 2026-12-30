-- A window or a crate that breaks when a player runs or falls into it, or uses it
-- several times, and that is whole again later.
--
--     entity fragile  name pane   speed 5
--     entity fragile  name below  speed 9  holds above
--     entity fragile  name above  speed 9
--
-- What stands on something fragile belongs into its `holds`, or it stays in the air.
-- Players run at 8 metres per second. They reach 9 after falling 2 metres.
-- Only the speed straight at the surface counts.
entity_type("fragile", "Breaks when a player runs or falls into it, and is whole again later")
needs_shapes()
property("speed", 5, "Metres per second at which a player breaks it")
property("uses", 3, "How often players have to use it to break it. Never if 0")
property("return_after", 40, "Seconds until it is whole again. It waits while someone is in its place")
property("knock", "knock", "The sound when someone uses it and it holds")
links("holds", "What breaks with it")
state("knocks", 0, "How often it was used since it was whole")

-- It breaks this many seconds before the player gets there, so that it slows nobody.
local AHEAD = 0.1
-- From the middle of a player to their corners, in metres.
local BODY = 0.58

local function smash(self)
	if is_hidden(self) then
		return
	end
	activate_links(self, "holds")
	shatter(self, true)
	set_timer(self, get(self, "return_after"))
end

local function hits(self, player)
	local speed = player_speed(player)
	local fast = vector.magnitude(speed)
	if fast < get(self, "speed") then
		return false
	end
	local way = speed * AHEAD + speed / fast * BODY
	local feet, eyes = player_place(player)
	feet += vector.create(0, 0, 0.1)
	for _, from in { feet, (feet + eyes) / 2, eyes } do
		local _, surface, entity = trace(from, from + way)
		if entity == self and -vector.dot(speed, surface) >= get(self, "speed") then
			return true
		end
	end
	return false
end

function tick(self)
	for _, player in players(place(self), 3) do
		if hits(self, player) then
			smash(self)
			return
		end
	end
end

function used(self)
	set(self, "knocks", get(self, "knocks") + 1)
	if get(self, "knocks") == get(self, "uses") then
		smash(self)
	else
		play_sound(get(self, "knock"), self)
	end
end

function activated(self)
	smash(self)
end

function timer(self)
	set(self, "knocks", 0)
	show(self)
end
