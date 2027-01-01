-- A part that another script moves, such as the bridge, the trolley, the hook and the
-- load of scripts/crane.luau. It does nothing by itself.
--
--     entity crane_part  name hook
--     box min 0 0 4  max 1 1 4.4  texture metal  entity hook
entity_type("crane_part", "A part of a crane, such as its bridge, trolley, hook or load, which the controls of the crane move: scripts/crane.luau")
needs_shapes()
