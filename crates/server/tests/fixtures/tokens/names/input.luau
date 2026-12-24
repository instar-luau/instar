--!strict
local shapes = require("./shapes")
const limit = 10
local count = 0
count += limit

type Pair<T> = { left: T, right: shapes.Circle }

local function add<T>(pair: Pair<T>, extra: number): number
	count = extra
	return math.floor(count) + pair.right.radius
end

local part = Instance.new("Part")
part:Destroy()
print(add, part.Position, Enum.Material.Grass, _G)
