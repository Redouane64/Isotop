-- Shows players what their weapons do.
--
--     entity target  name target
entity_type("target", "Tells players how much damage they did to it, or to another player")

function shot(self, player, damage)
	if player and is_playing(player) then
		show_message(`Target: {math.round(damage)}`, 3, player)
	end
end

function player_hit(self, victim, shooter, damage, part)
	if not shooter or not is_playing(shooter) then
		return
	end
	local who = if victim == shooter then "Yourself" else "Player"
	show_message(`{who}, {part}: {math.round(damage)}`, 3, shooter)
end
