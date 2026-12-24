--!strict
export type Circle = { radius: number, shape: Shape }
type Shape = { name: (self: Shape) -> string }

local function create(radius: number): Circle
	return { radius = radius, shape = { name = function(self) return "circle" end } }
end

return { create = create }
