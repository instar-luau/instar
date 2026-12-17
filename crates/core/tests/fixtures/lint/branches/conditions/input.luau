local result
if true then end
if (#items) then
    if visible then show() end
end
if enabled then result = left else result = right end
if not allowed then return result else return result end
