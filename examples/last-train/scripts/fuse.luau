-- Brings a thing that players carry back to its place when it was left somewhere else.
--
--     entity pushable  name fuse-blue  carry true
--     box min 2 0 0  max 2.35 0.35 0.6  texture lamp  entity fuse-blue
--     entity fuse  name fuse-blue-home  thing fuse-blue  after 180
--
-- The thing returns to where the map puts it. It stays where it is while a player carries it or
-- stands beside it, and as long as it moves. Once the thing is removed, such as by a `socket`,
-- this entity does nothing more.
entity_type("fuse", "Brings a thing that players carry back to where the map puts it, when it has been lying somewhere else for too long")
icon("timer")
property("thing", "", "The name of the thing that it watches, such as a `pushable` with `carry true`")
property("after", 180, "How long the thing may lie somewhere else before it returns")
range("after", 1, 3600)
unit("after", "s", 10)
property("near", 2.5, "A player this close to the thing keeps it from returning, because they carry it or are about to")
range("near", 0, 20)
unit("near", "m", 0.5)
property("away", 0.5, "How far from its place the thing counts as somewhere else")
range("away", 0.05, 20)
unit("away", "m", 0.1)
property("returned", "", "What everyone reads when it has returned. Nothing unless given")
property("every", 0.5, "How often it looks where the thing is")
range("every", 0.1, 10)
unit("every", "s", 0.1)
state("since", 0, "When the thing last moved, was in its place or had a player near it")
state("last", vector.zero, "Where the thing was at the last look")

local function look(self)
	local thing = find(get(self, "thing"))
	if not thing then
		return false
	end
	local here = place(thing)
	local moved = vector.magnitude(here - get(self, "last")) > 0.02
	local home = vector.magnitude(offset(thing)) <= get(self, "away")
	local kept = moved or home
	if not kept then
		local near = get(self, "near")
		for _, player in players() do
			local feet, eyes = player_place(player)
			if vector.magnitude((feet + eyes) / 2 - here) <= near then
				kept = true
				break
			end
		end
	end
	if kept then
		set(self, "since", time())
	elseif time() - get(self, "since") >= get(self, "after") then
		move_to(thing, vector.zero)
		log(`{get(self, "thing")} returned to its place`)
		local text = get(self, "returned")
		if text ~= "" then
			show_message(text, 5)
		end
		here = place(thing)
		set(self, "since", time())
	end
	set(self, "last", here)
	return true
end

function started(self)
	if get(self, "thing") == "" then
		log("it has no `thing` to watch")
		return
	end
	set(self, "since", time())
	set_timer(self, get(self, "every"))
end

function timer(self)
	if look(self) then
		set_timer(self, math.max(0.1, get(self, "every")))
	end
end
