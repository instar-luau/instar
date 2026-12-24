local function f(a, b)
	if a then
		return 1
	else
		call()
	end

	if a then
		return 1
	elseif b then
		call()
	else
		call()
	end

	if not a then
		call()
	else
		other()
	end

	if not a then
		call()
	end

	if not a then
		call()
	elseif b then
		other()
	else
		call()
	end

	local x
	if a then
		x = 1
	else
		x = 2
	end

	if a then
		global = 1
	else
		global = 2
	end

	if a then
		x = 1
	else
		b = 2
	end

	return x, b
end
