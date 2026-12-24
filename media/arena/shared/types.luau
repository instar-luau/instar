export type Enemy = {
	name: string,
	health: number,
	speed: number,
	color: Color3,
}

export type Wave = {
	enemy: Enemy,
	count: number,
	duration: number,
}

export type Status = {
	phase: string,
	wave: number,
	remaining: number,
}

return {}
