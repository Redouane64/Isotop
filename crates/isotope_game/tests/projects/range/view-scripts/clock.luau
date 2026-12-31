-- Shows how long the player has been here, if they want that: `clock` in settings.toml.

function draw()
	if setting("clock") then
		local seconds = time() // 1
		draw_text("top right", string.format("%d:%02d", seconds // 60, seconds % 60), 0, 0, 16)
	end
end
