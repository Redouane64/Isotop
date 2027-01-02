-- Decides what the weapons in item-scripts do: shots, blows and grenades. A map needs exactly
-- one:
--
--     entity weapons  name weapons
--
-- Other scripts hear of it. `struck` tells an entity how much damage it got, and
-- `told(self, "damage", victim, shooter, damage, part)` that a player was hit. After an
-- explosion, `told(self, "blown", victim, at, share)` says who was near, and how near from 0 to 1.
entity_type("weapons", "Decides what the weapons of the players do")

local PUSH = 0.05 -- Speed that things get for each point of damage.

local SPEED = 14 -- How fast a grenade is thrown.
local SECONDS = 3 -- Until it explodes.
local RADIUS = 5
local DAMAGE = 100 -- In the middle of an explosion, and less further away.
local BLAST = 8 -- Speed that whoever is in the middle gets.

-- What lights up the surroundings for a moment. Blows reach less far than any shot.
local FIRE = vector.create(255, 200, 120)
local MUZZLE = vector.create(0.9, -0.2, -0.2) -- From the eyes: forward, to the left and up.
local BLOW = 2

-- Who threw the grenades that still fly.
local throwers = {}

-- A direction up to this many degrees away, evenly over the circle.
local function scatter(look: vector, degrees)
	local beside = if math.abs(look.z) < 0.9 then vector.create(0, 0, 1) else vector.create(1, 0, 0)
	local right = vector.normalize(vector.cross(look, beside))
	local up = vector.cross(right, look)
	local angle = random(0, 2 * math.pi)
	-- The root makes up for the smaller space near the middle.
	local off = math.tan(math.rad(degrees)) * math.sqrt(random(0, 1))
	return look + (right * math.cos(angle) + up * math.sin(angle)) * off
end

-- What a pellet hits. Players are where the shooter saw them. Without `from`, it leaves from
-- the eyes. With it, it leaves from there and goes to where the eyes look beyond `clear`
-- metres, so nothing before that is in its way, such as the gun itself. Players whom only that
-- way reaches are where they are now.
local function hit(player, way, distance, from, clear)
	local at, surface, entity, victim, part = player_trace(player, way, distance)
	if victim or not from then
		return entity, victim, part, at, surface
	end
	local _, eyes = player_place(player)
	local aim = eyes + way * (clear + distance)
	aim = trace(eyes + way * clear, aim) or aim
	-- A little further, or it could end just before what it should hit.
	at, surface, entity, victim = trace(from, aim + vector.normalize(aim - from) * 0.1)
	return entity, victim, "body", at, surface
end

local function shoot(player, damage, distance, spread, pellets, from, clear)
	if from then
		flash_light(from, 0.08, 8, FIRE, 5)
	elseif distance > BLOW then
		flash_light(player, 0.08, 8, FIRE, 5, MUZZLE)
	end
	-- Pellets that hit the same part of a player count as one. For `struck`, the engine
	-- adds them up.
	local hurt = {}
	for _ = 1, pellets do
		local way = vector.normalize(scatter(player_look(player), spread))
		local entity, victim, part, at, surface = hit(player, way, distance, from, clear)
		if victim then
			hurt[victim] = hurt[victim] or {}
			hurt[victim][part] = (hurt[victim][part] or 0) + damage
		elseif at then
			-- A hole, which looks different on metal: textures/hole_metal.png.
			if distance > BLOW then
				place_mark("hole", at, surface, 0.12, entity, random(0, 360))
			end
			if entity then
				strike(entity, damage, way * damage * PUSH, player)
			end
		end
	end
	for victim, parts in hurt do
		for part, sum in parts do
			tell("damage", victim, player, sum, part)
		end
	end
end

local function throw(self, player)
	local _, eyes = player_place(player)
	local speed = player_look(player) * SPEED
	throwers[launch("grenade", eyes, speed, SECONDS, true, true, player, self)] = player
end

local function explode(at, player)
	burst(at, RADIUS * 0.45)
	-- A little higher, because it can lie on the ground.
	flash_light(at + vector.create(0, 0, 0.5), 0.4, 16, FIRE, 12)
	shake_screen(at, 3, 0.8, RADIUS * 4)
	play_sound("explosion", at, 100)
	local floor, surface, below = trace(at, at - vector.create(0, 0, 1))
	if floor then
		place_mark("scorch", floor, surface, 2.4, below, random(0, 360))
	end

	local entities, entity_shares, victims, shares = reach(at, RADIUS)
	for i, victim in victims do
		local feet, eyes = player_place(victim)
		local way = vector.normalize((feet + eyes) / 2 - at)
		-- Upwards, or the ground would stop most of it at once.
		way = vector.normalize(way + vector.create(0, 0, 0.5))
		push(victim, way * BLAST * shares[i])
		flash_screen(vector.create(255, 220, 170), 0.4 * shares[i] + 0.1, victim)
		tell("damage", victim, player, DAMAGE * shares[i], "body")
		tell("blown", victim, at, shares[i])
	end
	for i, entity in entities do
		local way = vector.normalize(place(entity) - at)
		strike(entity, DAMAGE * entity_shares[i], way * BLAST * entity_shares[i], player)
	end
end

function told(self, message, player, ...)
	if message == "shot" and is_playing(player) then
		shoot(player, ...)
	elseif message == "throw" and is_playing(player) then
		throw(self, player)
	end
end

function flight_ended(self, flight, at)
	local player = throwers[flight]
	throwers[flight] = nil
	explode(at, if player and is_playing(player) then player else nil)
end
