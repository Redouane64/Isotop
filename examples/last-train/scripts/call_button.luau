-- A button that calls a train of scripts/train.luau to a place on its path.
--
--     entity call_button  name call-yard  train engine  stop stop-yard
--     box min 4 2 1  max 4.3 2.3 1.3  texture lamp  entity call-yard
--
-- Without `stop` and `at`, the train comes to where its path is nearest to the button.
entity_type("call_button", "A button that calls a train to a place on its path, if nobody drives it")
icon("button")
needs_shapes()
property("train", "engine", "The name of the train, an entity of the type `locomotive`")
property("stop", "", "The name of a `stop` where the train halts. Unless given, `at` says where")
property("at", vector.zero, "A place near the path where the train halts. Unless given, where the button is")
means("at", "place")
property("busy", "The train is being driven", "What a player reads who calls a train that someone drives")
property("coming", "The train is coming", "What a player reads who has called the train")

function used(self)
	local player = user(self)
	local train = find(get(self, "train"))
	if not train then
		log(`there is no train called {get(self, "train")}`)
		return
	end
	if controller(train) then
		if player then
			show_message(get(self, "busy"), 3, player)
		end
		return
	end
	local where = get(self, "at")
	local stop = get(self, "stop")
	if stop ~= "" then
		local entity = find(stop)
		if entity then
			where = get(entity, "at")
		else
			log(`there is no stop called {stop}`)
		end
	end
	if where == vector.zero then
		where = place(self)
	end
	tell("call_train", train, where)
	if player then
		show_message(get(self, "coming"), 3, player)
	end
end
