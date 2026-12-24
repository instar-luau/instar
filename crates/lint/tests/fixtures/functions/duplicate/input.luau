local function a() end
local function a() end

function m.b() end
function m.b() end
function m:c() end
function m.c() end
function m.d() end

if x then
	function m.d() end
else
	function m.d() end
end

type function t() end
type function t() end
