--!strict
local part = Instance.new("Part")
local size: string = part.Position
local service = Instance.new("Workspace")
local unknown = Instance.new("Unknown")
local name = "Part"
local dynamic: never = Instance.new(name)

local function check(instance: Instance)
	if instance:IsA("Part") then
		local position: string = instance.Position
	end

	instance:IsA("Unknown")

	local child: never = instance:FindFirstChildOfClass("Part")
	local deep: never = instance:FindFirstChildWhichIsA("Part", true)
	local ancestor: never = instance:FindFirstAncestorWhichIsA("Folder")
	local wrong = instance:FindFirstChildOfClass("Unknown")
end
