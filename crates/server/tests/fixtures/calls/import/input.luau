local library = require("./library")
local alias = library.run
local function caller() library.in$voke() end
local function indirect() alias() end
return { caller = caller, indirect = indirect, invoke = library.invoke }
