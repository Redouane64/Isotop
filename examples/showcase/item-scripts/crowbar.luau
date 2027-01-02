-- A crowbar, which goes on swinging while the key is held. scripts/weapons.luau decides
-- what its blows do.

local PACE = 24 -- Steps between two blows. A second has 60.

state("ready", 0) -- When it can swing again.

function step(now)
	if held("fire") and now >= get("ready") then
		set("ready", now + PACE)
		kick(-11, 29, 0.35)
		act("swing")
		play_sound("swing", 80)
		-- Like a single shot that doesn't get far: 20 damage, 1.2 metres.
		tell("shot", 20, 1.2, 0, 1)
	end
end
