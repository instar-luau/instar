--!strict
--!nonstrict
--!native
--!optimize 2
--!optimize 3
--!native code
--!nolint LocalUnused
--!nolint unused_variable
--!nolint Unknown
--!typo
--! note
--!

@native
local function a() end

@native @checked
local function b() end

--!strict
call(a, b)
