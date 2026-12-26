--!strict
local settings = { speed = 1 }

local function main(amount: number, name: string)
	local $sum = amount + 1
	print(sum * 2, sum)

	local $typed: number? = amount
	print(typed)

	local $speed = settings.speed
	settings.speed = 2
	print(speed)

	local call = tostring(amount)
	print(name, c$all)

	local order = tostring(amount)
	print(tostring(name), o$rder)

	local later = tostring(amount)

	if amount > 1 then
		print(l$ater)
	end

	local text = "a"
	print(t$ext:rep(2), `{text}`)

	local $changed = 1
	changed += 1

	local $hidden = amount

	do
		local amount = 2
		print(hidden, amount)
	end

	local $handler = function() end
	print(handler)
end

local $unused = 1
main(1, "a")
