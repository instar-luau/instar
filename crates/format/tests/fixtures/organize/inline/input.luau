local b = require("b") local a = require("a")

foo(function()
	local d = require("d")
	local c = require("c")
end)
