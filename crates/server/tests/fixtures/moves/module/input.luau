local first = require("./library/old")
local second = require('./library/old')
local path = "./library/old"
local third = require(path)
local other = require("./library/other")
print(first, second, third, other)
