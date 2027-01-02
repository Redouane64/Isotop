-- Shows players what their weapons do. scripts/weapons.luau tells it.
--
--     entity target  name target
entity_type("target", "Tells players how much damage they did to it, or to another player")

function struck(self, player, damage)
	if player and is_playing(player) then
		show_message(`Target: {math.round(damage)}`, 3, player)
	end
end

function told(self, message, victim, shooter, damage, part)
	if message ~= "damage" or not shooter or not is_playing(shooter) then
		return
	end
	local who = if victim == shooter then "Yourself" else "Player"
	show_message(`{who}, {part}: {math.round(damage)}`, 3, shooter)
end
