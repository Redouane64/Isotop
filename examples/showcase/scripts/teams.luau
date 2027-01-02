-- Puts everyone in the red or the blue team, counts points for the scores, and passes on
-- what players write: to everyone, or to the team on the channel `team`. A map needs one:
--
--     entity teams  name teams
entity_type("teams", "Makes two teams, counts their points and passes on what players write")

local team_of = {}
local points_of = {}

local function members(team)
	local all = {}
	for player, other in team_of do
		if other == team then
			table.insert(all, player)
		end
	end
	return all
end

local function add_points(player, points)
	points_of[player] += points
	set_column(player, "points", math.round(points_of[player]))
end

function tick(self)
	for player in team_of do
		if not is_playing(player) then
			team_of[player], points_of[player] = nil, nil
		end
	end
	for _, player in players() do
		if not team_of[player] then
			local team = if #members("red") > #members("blue") then "blue" else "red"
			team_of[player], points_of[player] = team, 0
			set_column(player, "team", team)
			add_points(player, 0)
			send_text(`{player_name(player)} joins the {team} team`)
		end
	end
end

function told(self, message, victim, shooter, damage)
	-- scripts/weapons.luau says so.
	if message ~= "damage" or not team_of[shooter] or not team_of[victim] then
		return
	end
	if team_of[shooter] ~= team_of[victim] then
		add_points(shooter, damage)
	end
end

function said(self, player, channel, text)
	if channel == "team" then
		send_text(text, player, members(team_of[player]), "team")
	else
		send_text(text, player)
	end
end
