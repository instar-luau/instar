--!strict
local remote: RemoteEvent = nil :: any
remote:FireServer(1)
remote:FireClient(script)
remote["FireServer"](remote)
print(remote.OnServerEvent, remote.Name)

return nil
