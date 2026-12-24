local Players = game:GetService("Players")
local ReplicatedStorage = game:GetService("ReplicatedStorage")

local Configuration = require(ReplicatedStorage.Shared.configuration)
local Rounds = require(script.Parent.rounds)

while task.wait(1) do
	if #Players:GetPlayers() >= Configuration.minimumPlayers then
		Rounds.run()
	end
end
