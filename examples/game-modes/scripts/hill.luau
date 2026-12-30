entity_type("hill", "Game mode: whoever stands on it alone collects seconds, until one player has enough")
needs_shapes()
property("goal", 30, "Seconds that win a round")
property("pause", 6, "Seconds between two rounds")
state("next_round", 0, "When the next round starts")

-- How many seconds each player has. One map has one hill, so it can be kept
-- here. Only a script that has to start again forgets it.
local seconds = {}

local function best()
	local most = 0
	for player, count in seconds do
		if is_playing(player) then
			most = math.max(most, count)
		else
			seconds[player] = nil
		end
	end
	return most
end

local function show_scores(self, state)
	local most = best()
	show_text("top", state)
	for _, player in players() do
		local own = seconds[player] or 0
		show_text("top right", `You: {own} of {get(self, "goal")}\nBest: {most}`, player)
	end
end

local function win(self, winner)
	set(self, "next_round", time() + get(self, "pause"))
	for _, player in players() do
		show_message(if player == winner then "You win!" else "Another player wins", 5, player)
	end
	flash_screen(vector.create(255, 220, 120), 1, winner)
end

function started(self)
	set_timer(self, 1)
end

-- Once in a second.
function timer(self)
	set_timer(self, 1)
	local wait = get(self, "next_round") - time()
	if wait > 0 then
		show_scores(self, `Next round in {math.ceil(wait)}`)
		if wait <= 1 then
			seconds = {}
		end
		return
	end
	local on_top = riders(self)
	if #on_top == 0 then
		show_scores(self, "Nobody holds the hill")
	elseif #on_top > 1 then
		show_scores(self, "Fight for the hill")
	else
		local king = on_top[1]
		seconds[king] = (seconds[king] or 0) + 1
		show_scores(self, "The hill is held")
		if seconds[king] >= get(self, "goal") then
			win(self, king)
		end
	end
end
