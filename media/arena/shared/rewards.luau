local Configuration = require(script.Parent.configuration)

local Rewards = {}

function Rewards.calculate(wave: number, survivors: number): number
	if (survivors <= 0) then
		return 0
	end

	return Configuration.baseReward + wave * Configuration.waveBonus
end

return Rewards
