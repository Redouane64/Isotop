-- Gives a player something to hold, and takes it back when they press the use key again.
--
--     entity rack  name rack    item wrench
--     entity rack  name pistol  item pistol
entity_type("rack", "Holds an item that players can take and put back")
needs_shapes()
property("item", "wrench", "What a player gets: `wrench` for the model `models/wrench.glb`")

function used(self)
	local player = user(self)
	if player then
		local item = get(self, "item")
		player_hold(player, if player_holds(player) == item then nil else item)
	end
end
