export type Task<T> = {
	name: string,
	run: (T) -> (),
}

return {}
