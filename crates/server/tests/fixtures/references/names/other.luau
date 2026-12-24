local shapes = require("./shapes")

local other: shapes.Circle = shapes.create(3)
local unrelated = { create = 1, radius = 2 }
print(unrelated.create, unrelated.radius, other.radius)

return other
