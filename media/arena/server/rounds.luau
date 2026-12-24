local ReplicatedStorage = game:GetService("ReplicatedStorage")

local Configuration = require(ReplicatedStorage.Shared.configuration)
local Rewards = require(ReplicatedStorage.Shared.rewards)
local Waves = require(ReplicatedStorage.Shared.waves)
local Participants = require(script.Parent.participants)
local Spawning = require(script.Parent.spawning)

local Rounds = {}

local function countdown(phase: string, wave: number, duration: number)
	for remaining = duration, 0, -1 do
		ReplicatedStorage.Round:FireAllClients({ phase = phase, wave = wave, remaining = remaining })
		task.wait(1)
	end
end

function Rounds.run()
	countdown("Intermission", 0, Configuration.intermission)

	for index, wave in Waves do
		local enemies = Spawning.create(wave)
		countdown("Survive", index, wave.duration)
		Spawning.clear(enemies)

		local survivors = Participants.alive()
		local reward = Rewards.calculate(tostring(index), #survivors)
		Participants.award(survivors, reward)
	end

	ReplicatedStorage.Round:FireAllClients({ phase = "Complete", wave = #Waves, remaining = 0 })
end

return Rounds
