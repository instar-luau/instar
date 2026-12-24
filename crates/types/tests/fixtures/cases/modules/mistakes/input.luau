--!strict
local counter = require("./counter")

local total: string = counter.count
counter.increment("one")

local unknown = missing
local result = counter.reset()
