local library = require("./library")
local alias = library.run
local function caller() library.in$voke() end
local function indirect() alias() end
return caller, indirect, library.invoke
