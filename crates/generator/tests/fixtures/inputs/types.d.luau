-- SECTION BEGIN: RobloxGlobals

declare function wait(delay: number?): (number, number)
declare Game: any
declare task: {
    wait: (duration: number?) -> number,
}

-- SECTION END: RobloxGlobals

-- SECTION BEGIN: TestEZ

declare function describe(text: string)

-- SECTION END: TestEZ

-- SECTION BEGIN: Reflection

type ReflectedClass = { Name: string, Superclass: ReflectedClass? }

-- SECTION END: Reflection
