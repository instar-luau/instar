export type Shape = "circle" | "square"

export type Circle = { radius: number, kind: Shape }

local shapes = {}

function shapes.create(radius: number): Circle
	return { radius = radius, kind = "circle" }
end

shapes.unit = shapes.create(1)

return shapes
