--!strict
local missing = require("./missing")
local dynamic = require(missing.path)
local cast = require("./missing") :: any

return { missing, dynamic, cast }
