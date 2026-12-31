-- Five grenades to throw. scripts/weapons.luau lets them fly and explode.

local PACE = 60 -- Steps between two throws. A second has 60.

state("magazine", 5)
state("ready", 0) -- When the next one can be thrown.
state("wants", 0) -- 1 after a press, until it did something or the key is let go.

function step(now)
	if pressed("fire") then
		set("wants", 1)
	elseif not held("fire") then
		set("wants", 0)
	end

	if get("wants") == 1 and now >= get("ready") and get("magazine") > 0 then
		set("wants", 0)
		set("ready", now + PACE)
		set("magazine", get("magazine") - 1)
		kick(-60, 0, 0.5)
		act("throw")
		play_sound("throw", 80)
		tell("throw")
	end
end
