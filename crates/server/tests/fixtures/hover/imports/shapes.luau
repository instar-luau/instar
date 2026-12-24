--!strict
--- Round thing.
export type Circle = {
	--- Distance from the center.
	radius: number,
}

local shapes = {}

--[=[
	Makes a circle.
]=]
function shapes.create(radius: number): Circle
	return { radius = radius }
end

return shapes
