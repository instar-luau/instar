local Types = require("types")
local class Item
    function consume(self, value: Types.Item)
        return self, value
    end
end
