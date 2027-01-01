-- A bulb of a signal that lights up or goes out when something activates it, silently.
--
--     entity signal_bulb  name stop  lit true
--     entity signal_bulb  name go
--
-- Its shapes are the bulb while it is lit. Put a slightly smaller, dark one in the
-- same place, which shows while it is out. Lights that name the entity go on and off
-- with it.
entity_type("signal_bulb", "Lights up or goes out when something activates it, without a sound")
needs_shapes()
property("lit", false, "Whether it is lit at first. Later, whether it is lit now")

local function update(self)
	if get(self, "lit") then
		show(self)
		set_shine(self, "z")
	else
		hide(self)
		set_shine(self, "a")
	end
end

function started(self)
	update(self)
end

function activated(self)
	set(self, "lit", not get(self, "lit"))
	update(self)
end
