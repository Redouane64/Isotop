-- A button that puts things back to where the map has them, such as crates that
-- players have pushed into a corner.
--
--     entity reset_button  name reset-crates  things "crate-1 crate-2"
--     box min 0 0 1.1  max 0.1 0.3 1.4  texture lamp  entity reset-crates
entity_type("reset_button", "A button that puts things back to where the map has them")
icon("button")
needs_shapes()
property("things", "", "Names of the things that it brings back, with spaces between them")
property("wait", 2, "Seconds until it works again")
range("wait", 0, 600)
unit("wait", "s", 1)
property("done", "", "What the player reads who used it. Nothing if empty")
property("sound", "", "The sound when it works. None if empty")
means("sound", "sound")
state("ready_at", 0, "When it works again")

function used(self)
	if time() < get(self, "ready_at") then
		return
	end
	set(self, "ready_at", time() + get(self, "wait"))
	local count = 0
	for word in string.gmatch(get(self, "things"), "%S+") do
		local thing = find(word)
		if thing then
			move_to(thing, vector.zero)
			count += 1
		else
			log(`there is nothing called {word}`)
		end
	end
	if get(self, "sound") ~= "" then
		play_sound(get(self, "sound"), self)
	end
	local player = user(self)
	if player and get(self, "done") ~= "" then
		show_message(get(self, "done"), 3, player)
	end
	log(`put {count} back`)
end
