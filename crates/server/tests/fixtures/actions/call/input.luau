local function main()
	local function require(name: string): string
		return name
	end

	local $part = require("part")
end

main()
