declare extern type Handle with
	name: string
end

declare engine: {
	spawn: (kind: string) -> Handle,
}
