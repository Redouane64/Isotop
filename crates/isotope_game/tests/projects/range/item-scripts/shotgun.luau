-- A shotgun, like the pistol with other numbers. scripts/weapons.luau decides what its
-- shots do.

local SIZE = 8 -- Shots in a magazine.
local PACE = 54 -- Steps between two shots. A second has 60.
local RELOAD = 150 -- Steps that a reload takes.

state("magazine", SIZE)
state("spare", 16)
state("ready", 0) -- When it can shoot again.
state("loaded", 0) -- When a reload ends, or 0.
state("wants", 0) -- 1 after a press, until it did something or the key is let go.

function step(now)
	if pressed("fire") then
		set("wants", 1)
	elseif not held("fire") then
		set("wants", 0)
	end

	if get("loaded") > 0 then
		if now < get("loaded") then
			set("wants", 0)
			return
		end
		local taken = math.min(SIZE - get("magazine"), get("spare"))
		set("magazine", get("magazine") + taken)
		set("spare", get("spare") - taken)
		set("loaded", 0)
		tilt(0, 0)
		return
	end

	local shoots = get("wants") == 1 and now >= get("ready")
	local is_empty = get("magazine") == 0
	local reloads = held("reload") and get("magazine") < SIZE or shoots and is_empty
	if reloads and get("spare") > 0 then
		set("wants", 0)
		set("loaded", now + RELOAD)
		tilt(-20, 0)
		act("reload")
		play_sound("shotgun-reload", 15)
	elseif shoots then
		set("wants", 0)
		set("ready", now + PACE)
		if is_empty then
			play_sound("click", 15)
			return
		end
		set("magazine", get("magazine") - 1)
		kick(4, 0, 0.25)
		act("fire")
		play_sound("shotgun-shot", 80)
		-- Damage, how far it gets in metres, how far off it can be in degrees, and how many
		-- pellets there are.
		tell("shot", 5, 40, 5, 8)
	end
end
