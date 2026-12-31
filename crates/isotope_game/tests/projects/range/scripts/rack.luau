-- Gives a player something to hold, and takes it back when they press the use key again.
--
--     entity rack  name rack    item wrench
--     entity rack  name pistol  weapon pistol
entity_type("rack", "Holds an item or a weapon that players can take and put back")
needs_shapes()
property("item", "wrench", "What a player gets: `wrench` for the model `models/wrench.glb`")
property("weapon", "", "A weapon instead: `pistol` for the file `weapons/pistol.toml`")

function used(self)
	local player = user(self)
	if not player then
		return
	end
	local item, weapon = get(self, "item"), get(self, "weapon")
	if weapon ~= "" then
		player_arm(player, if player_weapon(player) == weapon then nil else weapon)
	else
		local had = player_holds(player) == item
		-- Nobody fires with a wrench in the hand.
		player_arm(player)
		player_hold(player, if had then nil else item)
	end
end
