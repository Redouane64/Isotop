-- Runs before every script, with the whole library and outside its sandbox.
local names, globals = ...
local call

local error, rawget, select, type = error, rawget, select, type

-- Luau can stop a script at every call and every turn of a loop, but not while
-- one of its own functions works. These could work for minutes, so they get
-- less to do, or a function of Luau to call at every step.

-- Both numbers of bytes multiplied: the most that a search compares.
local MAX_SEARCH = 2 ^ 26
local MAX_VALUES = 200

local function limit_search(search)
	return function(text, pattern, ...)
		if type(text) == "string" and type(pattern) == "string" and #text * #pattern > MAX_SEARCH then
			error("the text and what to look for are too long", 2)
		end
		return search(text, pattern, ...)
	end
end

for _, name in { "find", "gmatch", "gsub", "match", "split" } do
	string[name] = limit_search(string[name])
end

-- As a metamethod, a function of the library runs without a call that Luau can
-- stop. These are slow for a long table or text, so they need one of their own.
local function stoppable(slow)
	return function(...)
		return slow(...)
	end
end

globals.next = stoppable(next)
for _, name in { "lower", "reverse", "upper" } do
	string[name] = stoppable(string[name])
end
for _, name in { "clear", "clone", "concat", "insert", "remove", "unpack" } do
	table[name] = stoppable(table[name])
end

-- Every value can have a slow `__tostring`.
local format = string.format
function string.format(...)
	if select("#", ...) > MAX_VALUES then
		error(`'format' takes at most {MAX_VALUES} values`, 2)
	end
	return format(...)
end

local sort = table.sort
function table.sort(list, comes_before)
	local compare = comes_before
	if comes_before == nil then
		compare = function(a, b)
			return a < b
		end
	elseif type(comes_before) == "function" then
		compare = function(a, b)
			return comes_before(a, b)
		end
	end
	return sort(list, compare)
end

-- Tables can have a slow `__eq`.
local find = table.find
function table.find(list, value, start)
	if type(list) ~= "table" or type(value) ~= "table" then
		return find(list, value, start)
	end
	-- Refuses a wrong start.
	find({}, value, start)
	local i = if start == nil then 1 else start // 1
	local item = rawget(list, i)
	while item ~= nil do
		if value == item then
			return i
		end
		i += 1
		item = rawget(list, i)
	end
	return nil
end

-- An error of the engine becomes an ordinary one, in the script's own line.
local function finish(ok, ...)
	if not ok then
		error((...), 3)
	end
	return ...
end

for place, name in names do
	globals[name] = function(...)
		if select("#", ...) > MAX_VALUES then
			error(`'{name}' takes at most {MAX_VALUES} values`, 2)
		end
		return finish(call(place, ...))
	end
end

local function limit_results(...)
	if select("#", ...) > MAX_VALUES then
		error(`a function returns at most {MAX_VALUES} values to the engine`, 0)
	end
	return ...
end

return function(new_call, run, ...)
	call = new_call
	return limit_results(run(...))
end
