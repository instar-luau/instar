local path = "./legacy"
shared = require(path)
pcall(print, shared)
local print = shared.log
print("local")
