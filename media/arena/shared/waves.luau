local Types = require(script.Parent.types)

local scout: Types.Enemy = {
	name = "Scout",
	health = 50,
	speed = 18,
	color = Color3.new(166, 227, 161),
}

local brute: Types.Enemy = {
	name = "Brute",
	health = 150,
	speed = 10,
	color = Color3.fromRGB(243, 139, 168),
}

local waves: { Types.Wave } = {
	{ enemy = scout, count = 4, duration = 20 },
	{ enemy = scout, count = 8, duration = 25 },
	{ enemy = brute, count = 3, duration = 30 },
}

return waves
