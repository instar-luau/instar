local function tally(remaining: number): number
	if remaining == 0 then
		return 0
	end

	return 1 + tally(remaining - 1)
end

return tally(3)
