--!strict
const limit = 10
local Types = require("./types")
type Pair<T> = { read first: T, second: Types.Item }

@native
local function add(a: number, b: Pair<string>): number
	return a + limit + b.first
end

function Types.outer:inner(...)
	self.count = add(1, ...)
	Types.make("x"):go(`n {limit}`)
	continue
end

local callback = function() end
callback()
export type Callback = (value: typeof(limit)) -> ()
