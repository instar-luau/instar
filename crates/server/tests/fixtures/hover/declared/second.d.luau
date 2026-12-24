--- Makes a box.
declare function make(name: string): Box

declare extern type Lid extends Box with
	shape: string
end

declare lid: Lid
