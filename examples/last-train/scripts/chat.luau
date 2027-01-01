-- The chat of the game: gives everyone what someone writes in menus/chat.toml, and
-- says what everyone should know: who joined and left, which fuse is in place, that
-- the way out is open and that the train has left.
--
--     entity chat  name chat  sockets "socket-blue socket-yellow socket-red"  switch exit-lever  barrier barrier
--
-- What players write has their name, which view-scripts/chat.luau and the menu show
-- in bold. What the game says has none, so nobody can write a line that looks like it.
-- A line about a fuse has the name of that fuse as its channel, such as `fuse-blue`,
-- so that both can mark it with the color of the fuse.
--
-- It asks the other entities for what they know, so their scripts need no line for it.
entity_type("chat", "Passes on what players write to everyone, and says who joined or left, which fuse is in place, when the way out is open and when the train has left")
icon("flag")
property("joined", "{name} joined", "What everyone reads when a player joins. `{name}` is their name. Empty for nothing")
property("left", "{name} left", "What everyone reads when a player leaves. Empty for nothing")
property("quiet", 5, "For so many seconds after the map started, nobody is said to have joined: they were there before, such as when the map starts again")
range("quiet", 0, 60)
unit("quiet", "s", 1)
property("sockets", "", "The names of entities of the type `socket`, with spaces between them. When one is filled, everyone reads its `message`")
property("placed", "A fuse is in place", "What everyone reads about a filled socket that has no `message`")
property("switch", "", "The name of a `track_switch`. When it gets power, everyone reads its `opened`")
property("barrier", "", "The name of a `barrier`. When the train has passed it for good, everyone reads `gone`")
property("gone", "The last train has left", "What everyone reads when the ending begins. Empty for nothing")
property("most", 5, "How many lines a player can write in `within` seconds. More are left out, so that nobody fills the chat of the others")
range("most", 1, 100)
property("within", 6, "The time that `most` counts for")
range("within", 1, 60)
unit("within", "s", 1)
property("every", 0.25, "How often it asks the sockets, the switch and the barrier")
range("every", 0.05, 5)
unit("every", "s", 0.05)
state("said", "", "The names of the entities whose news it has told already, with spaces around each")

-- The names of those who are here, because someone who has left has none any more.
local names = {}
-- When each player wrote their last lines.
local wrote = {}

local function line(text, name)
	-- A function as the replacement takes the name as it is, whatever is in it.
	return (string.gsub(text, "{name}", function()
		return name
	end))
end

local function was_said(self, name)
	return string.find(get(self, "said"), ` {name} `, 1, true) ~= nil
end

local function set_said(self, name, yes)
	local said = get(self, "said")
	if yes and not was_said(self, name) then
		set(self, "said", `{said} {name} `)
	elseif not yes and was_said(self, name) then
		local from, to = string.find(said, ` {name} `, 1, true)
		set(self, "said", string.sub(said, 1, from - 1) .. string.sub(said, to + 1))
	end
end

-- Whether a text is a word that can be the channel of a line.
local function is_channel(text)
	return #text <= 32 and string.find(text, "^[a-z0-9_-]+$") ~= nil
end

-- Says `text` once when `now` is true, and again after it was false in between.
local function news(self, name, now, text, channel)
	if not now then
		set_said(self, name, false)
	elseif not was_said(self, name) then
		set_said(self, name, true)
		if text ~= "" then
			send_text(text, nil, nil, channel)
			log(`the chat says: {text}`)
		end
	end
end

local function look(self)
	for socket in string.gmatch(get(self, "sockets"), "%S+") do
		local entity = find(socket)
		if entity then
			local ok, filled = pcall(get, entity, "filled")
			local _, text = pcall(get, entity, "message")
			local _, fuse = pcall(get, entity, "fuse")
			if type(text) ~= "string" or text == "" then
				text = get(self, "placed")
			end
			local channel = if type(fuse) == "string" and is_channel(fuse) then fuse else nil
			news(self, socket, ok and filled == true, text, channel)
		end
	end
	local switch = get(self, "switch")
	local lever = if switch ~= "" then find(switch) else nil
	if lever then
		local ok, powered = pcall(get, lever, "powered")
		local _, text = pcall(get, lever, "opened")
		news(self, switch, ok and powered == true, if type(text) == "string" then text else "")
	end
	local barrier = get(self, "barrier")
	local bar = if barrier ~= "" then find(barrier) else nil
	if bar then
		local ok, ending = pcall(get, bar, "ending")
		news(self, barrier, ok and type(ending) == "number" and ending > 0, get(self, "gone"))
	end
end

function started(self)
	set_timer(self, get(self, "every"))
end

function timer(self)
	look(self)
	set_timer(self, math.max(0.05, get(self, "every")))
end

function tick(self)
	for player, name in names do
		if not is_playing(player) then
			names[player] = nil
			wrote[player] = nil
			local text = get(self, "left")
			if text ~= "" then
				send_text(line(text, name))
			end
		end
	end
	for _, player in players() do
		if not names[player] then
			names[player] = player_name(player)
			local text = get(self, "joined")
			if text ~= "" and time() > get(self, "quiet") then
				send_text(line(text, names[player]))
			end
		end
	end
end

function said(self, player, channel, text)
	-- One chat for everyone: the menu of the game names no channel, and a changed
	-- game must not write as the game does about fuses.
	if channel ~= "" or not is_playing(player) then
		return
	end
	-- Nothing to read in it.
	if string.find(text, "%S") == nil then
		return
	end
	local now = time()
	local times = wrote[player] or {}
	wrote[player] = times
	while times[1] and now - times[1] > get(self, "within") do
		table.remove(times, 1)
	end
	if #times >= get(self, "most") then
		show_message("Not so fast: the others can't read that quickly", 3, player)
		return
	end
	table.insert(times, now)
	send_text(text, player)
end
