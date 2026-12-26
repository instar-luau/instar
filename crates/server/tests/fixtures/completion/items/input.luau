--!strict
local function use(first: { Instance }, options: { [string]: any }?) end

use({ Play$ })
use({ Play$, workspace })
use({}, { key = Play$ })
use({}, { Play$ = 1 })
print(workspace.Play$)
