local a = Create "Frame" { Name = "a" }
local b = Create "Frame" [[text]]
local c = Create(1) { a }(2)
local d = list[1] { a }
local e = object:method "x" { a }
local f = require "x"()
