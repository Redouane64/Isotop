-- Gives everyone what someone writes in menus/chat.toml, and says who comes and goes. A map
-- needs one:
--
--     entity chat  name chat
entity_type("chat", "Passes on what players write, and says who comes and goes")

-- The names of those who are here.
local names = {}

function tick(self)
	for player, name in names do
		if not is_playing(player) then
			names[player] = nil
			send_text(`{name} has left`)
		end
	end
	for _, player in players() do
		if not names[player] then
			names[player] = player_name(player)
			send_text(`{names[player]} is here`)
		end
	end
end

function said(self, player, channel, text)
	-- To send it only to some, such as a team, add a list of them: see docs/scripts.md.
	send_text(text, player)
end
