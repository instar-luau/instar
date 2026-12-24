local b = require("b") local a = require("a")

foo(function()
	local c = require("c")
	local d = require("d")
end)
