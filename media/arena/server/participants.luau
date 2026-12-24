local Players = game:GetService("Players")

local Participants = {}

function Participants.alive(): { Player }
	local survivors: { Player } = {}
	for _, player in Players:GetPlayers() do
		local character = player.Character
		local humanoid = if character then character:FindFirstChildOfClass("Humanoid") else nil
		if humanoid and humanoid.Health > 0 then
			table.insert(survivors, player)
		end
	end
	return survivors
end

function Participants.award(players: { Player }, amount: number)
	for _, player in players do
		local coins = player:GetAttribute("Coins")
		player:SetAttribute("Coins", (if typeof(coins) == "number" then coins else 0) + amount)
	end
end

return Participants
