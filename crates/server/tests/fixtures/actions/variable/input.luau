--!strict
local value = 1

local function main(player: { Character: { Name: string } }, other: number)
	print($player.Character$.Name)
	print($ other + 1 $)

	if $other > 2$ then
		print("a", function()
			return $other * 2$ + 1
		end)
	elseif $other > 1$ then
		return value and $other$
	end

	while $other > 3$ do
		other -= $1$
	end

	local whole = $other + 1$
	$print(whole)$
	$tostring$(other)
	return `{$whole$}`
end

main({ Character = { Name = "a" } }, $value$)
