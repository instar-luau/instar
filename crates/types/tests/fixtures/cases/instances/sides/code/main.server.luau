--!strict
local remote: RemoteEvent = nil :: any
remote:FireServer(1)
remote:FireClient(script)
remote["FireServer"](remote)
print(remote.OnServerEvent, remote.Name)

local storage = game:GetService("ServerScriptService")
print(storage.code, require("./module"))
