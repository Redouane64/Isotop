entity_type("flag", "A post that a race goes past. It ducks when someone gets there")
needs_shapes()

function activated(self)
	move_to(self, vector.create(0, 0, -0.6), 6)
	set_timer(self, 0.4)
end

function timer(self)
	move_to(self, vector.zero, 3)
end
