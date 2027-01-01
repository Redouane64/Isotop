-- A socket that waits for its fuse. A fuse that is carried or thrown close enough is taken,
-- stays in the socket for good, and switches lamps on.
--
--     entity socket  name socket-blue  fuse fuse-blue  placed socket-blue-fuse  lamps lamps-blue  all "socket-blue socket-red"  when_all exit-power
--     box min 0 0 1  max 0.1 0.3 1.3  texture metal  entity socket-blue
--     light at -0.3 0.15 1.5  radius 3  color 90 140 255  entity socket-blue
--     entity lamp  name socket-blue-fuse  on false
--     box min -0.3 0 1  max 0 0.3 1.3  texture lamp  entity socket-blue-fuse
--
-- The thing named by `fuse` is removed from the game, and the shapes of `placed` appear in its
-- stead. View scripts can read `filled` with `shared_value`.
entity_type("socket", "Takes its fuse when that is brought close, keeps it for good and switches lamps on. When all sockets are filled, it activates something")
icon("button")
needs_shapes()
property("fuse", "", "The name of the thing that fits, such as a `pushable` with `carry true`. Others are ignored")
property("reach", 1.2, "How close the middle of the fuse has to come to the middle of the socket")
range("reach", 0.1, 10)
unit("reach", "m", 0.1)
property("placed", "", "The name of an entity with shapes that shows the fuse in the socket. It is hidden until then, and switched on if it is a `lamp`")
property("lamps", "", "The names of the `lamp`s that go on when the socket is filled, with spaces between them")
property("all", "", "The names of all sockets that have to be filled for `when_all`, with spaces between them. Only this one unless given")
links("when_all", "What it activates when the last of the sockets in `all` is filled")
property("message", "", "What everyone reads when it is filled. Nothing unless given")
property("sound", "switch", "The sound of the project that plays when it is filled")
means("sound", "sound")
property("empty", "h", "How its own lights shine while it is empty, as the `pattern` of a `lamp`: from `a` for dark to `z`")
property("every", 0.2, "How often it looks for the fuse")
range("every", 0.05, 5)
unit("every", "s", 0.05)
state("filled", false, "Whether the fuse is in it")
share("filled")

local function each(names, what)
	for one in string.gmatch(names, "%S+") do
		for _, entity in find_all(one) do
			what(entity, one)
		end
	end
end

local function all_filled(self)
	local done = true
	each(get(self, "all"), function(socket)
		if socket ~= self and not get(socket, "filled") then
			done = false
		end
	end)
	return done
end

local function fill(self, fuse)
	remove(fuse)
	local placed = find(get(self, "placed"))
	if placed then
		show(placed)
		pcall(set, placed, "on", true)
	end
	pcall(set_shine, self, "z")
	each(get(self, "lamps"), function(lamp, name)
		if not pcall(set, lamp, "on", true) then
			log(`{name} is no lamp`)
		end
	end)
	play_sound(get(self, "sound"), self)
	local text = get(self, "message")
	if text ~= "" then
		show_message(text, 6)
	end
	log(`{name(self)} is filled with {get(self, "fuse")}`)
	set(self, "filled", true)
	if all_filled(self) then
		log("all sockets are filled")
		activate_links(self, "when_all")
	end
end

function started(self)
	local placed = find(get(self, "placed"))
	if placed then
		hide(placed)
	end
	pcall(set_shine, self, get(self, "empty"))
	set_timer(self, get(self, "every"))
end

function timer(self)
	if get(self, "filled") then
		return
	end
	local fuse = find(get(self, "fuse"))
	if fuse and vector.magnitude(place(fuse) - place(self)) <= get(self, "reach") then
		fill(self, fuse)
		return
	end
	set_timer(self, math.max(0.05, get(self, "every")))
end
