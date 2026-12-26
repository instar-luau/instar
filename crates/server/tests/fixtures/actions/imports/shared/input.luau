local count = $Counter.add(1, 2)
$Players.PlayerAdded:Connect($print)
local size: $Size = $measure(count)
local twice = $Twice

return size
