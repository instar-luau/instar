describe("a", function()
	it(
		"logs a message that is longer than the line allows",
		function()
			warn(
				"a string which is much too long to fit in the line width whatever happens"
			)
		end
	)
end)
promise:andThen(function(value)
	return value
end, function(problem)
	warn(
		"a string which is much too long to fit in the line width whatever happens"
	)
end)
