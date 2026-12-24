maid
:GivePromise(load()) -- first
:Then(function()
end)
service
:query(Position, Velocity)
:with(Walking)
:without(Frozen)
:iterate(everything)
do
	return service
		:query(Position, Velocity)
		:with(Walking)
		:without(Frozen)
		:iterate(everything)
end
