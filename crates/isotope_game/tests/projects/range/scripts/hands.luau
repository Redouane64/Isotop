-- Lets players empty their hands anywhere, with the action `put-away` from
-- controls/usual.toml: Q.
--
--     entity hands  name hands
entity_type("hands", "Takes away what a player holds when they press the key for that")

function tick(self)
	for _, player in players() do
		if was_pressed(player, "put-away") then
			player_arm(player)
			player_hold(player)
		end
	end
end
