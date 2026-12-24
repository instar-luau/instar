local Module = require("module")
type A<T, U...> = (T, U...) -> A<T>
type B = Module.Item | Other
type C = typeof(Module)

local function f<T>(value: T): T
	return value :: T
end

type function g(t)
	return t, Module
end

local h: C = f<<B>>(1)
