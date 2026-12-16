local function count(remaining: number): number
	if remaining == 0 then
		return 0
	end

	return 1 + count(remaining - 1)
end

return count(3)
