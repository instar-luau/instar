type Circle = { rad$ius: number }

local function create(radius: number): Circle
	return { radius = radius }
end

local function measure(circle: Circle)
	return circle.radius
end

local list: { Circle } = { { radius = 1 }, create(2) }
measure({ radius = 3 })

return list
