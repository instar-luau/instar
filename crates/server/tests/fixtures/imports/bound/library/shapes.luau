export type Shape<T = string> = { kind: T }
export type Pair<A, B...> = { first: A }
export type Local<T = Shape> = { kind: T }
local shapes = {}
function shapes.measure(size: number): number
	return size
end
shapes.limit = 1
return shapes
