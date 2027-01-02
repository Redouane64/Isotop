-- Shows how many shots are left, as "12 / 36", darker during a reload. Items without a
-- magazine show nothing.

local LETTER = 9 -- About as wide as a digit.

function draw()
	local magazine = own_state("magazine")
	if magazine then
		local text = `{magazine} / {own_state("spare") or 0}`
		local reloads = (own_state("loaded") or 0) > 0
		local light = if reloads then 110 else 255
		draw_box("bottom right", LETTER * #text + 12, 36, 6, 6, vector.zero, 0.5)
		draw_text("bottom right", text, 0, 0, 20, vector.one * light)
	end
end
