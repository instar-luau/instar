local shapes = {}

export type Size = { width: number }

function shapes.measure(count: number): Size
	return { width = count }
end

return shapes
