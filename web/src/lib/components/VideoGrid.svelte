<script lang="ts">
	import { store } from '#lib/store.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import type { Id, VoiceState } from '#lib/types.js';
	import VideoTile from './VideoTile.svelte';

	let { people, serverId }: { people: VoiceState[]; serverId: Id | null } = $props();

	interface Tile {
		key: string;
		vs: VoiceState;
		source: 'camera' | 'screen';
		stream: MediaStream | null;
	}

	let joined = $derived(people.some((p) => p.user_id === store.me?.id) && voice.channelId != null);

	let tiles = $derived.by(() => {
		const out: Tile[] = [];
		for (const vs of people) {
			const self = vs.user_id === store.me?.id;
			// Screen shares first: they are what people came to watch.
			if (vs.self_stream) {
				const stream = self ? voice.localScreen : joined ? (voice.videoOf(vs.user_id, 'screen')?.stream ?? null) : null;
				out.push({ key: `${vs.user_id}:screen`, vs, source: 'screen', stream });
			}
		}
		for (const vs of people) {
			const self = vs.user_id === store.me?.id;
			const stream = self ? voice.localCamera : vs.self_video && joined ? (voice.videoOf(vs.user_id, 'camera')?.stream ?? null) : null;
			out.push({ key: `${vs.user_id}:camera`, vs, source: 'camera', stream });
		}
		return out;
	});

	let focusKey = $state<string | null>(null);
	let focused = $derived(tiles.find((t) => t.key === focusKey) ?? null);
	let rest = $derived(focused ? tiles.filter((t) => t !== focused) : tiles);

	let w = $state(0);
	let h = $state(0);
	const GAP = 8;
	const STRIP = 96;

	/** Columns and tile width that make 16:9 tiles as large as possible. */
	function fit(n: number, W: number, H: number): number {
		if (n === 0 || W <= 0 || H <= 0) return 0;
		let best = 0;
		for (let cols = 1; cols <= n; cols++) {
			const rows = Math.ceil(n / cols);
			const tw = Math.min((W - (cols - 1) * GAP) / cols, ((H - (rows - 1) * GAP) / rows) * (16 / 9));
			best = Math.max(best, tw);
		}
		return Math.floor(best);
	}

	let gridWidth = $derived(fit(tiles.length, w, h));
	let mainWidth = $derived(focused ? fit(1, w, rest.length ? h - STRIP - GAP : h) : 0);
	let stripWidth = Math.round(((STRIP - 2) * 16) / 9);

	function toggle(key: string) {
		focusKey = focusKey === key ? null : key;
	}
</script>

<div class="vg" bind:clientWidth={w} bind:clientHeight={h}>
	{#if focused}
		<div class="main">
			<VideoTile vs={focused.vs} source={focused.source} stream={focused.stream} {serverId} width={mainWidth} focused onfocus={() => toggle(focused.key)} />
		</div>
		{#if rest.length}
			<div class="strip" style:height="{STRIP}px">
				{#each rest as t (t.key)}
					<VideoTile vs={t.vs} source={t.source} stream={t.stream} {serverId} width={stripWidth} small onfocus={() => toggle(t.key)} />
				{/each}
			</div>
		{/if}
	{:else}
		<div class="grid">
			{#each tiles as t (t.key)}
				<VideoTile vs={t.vs} source={t.source} stream={t.stream} {serverId} width={gridWidth} onfocus={() => toggle(t.key)} />
			{/each}
		</div>
	{/if}
</div>

<style>
	.vg {
		position: relative;
		flex: 1;
		min-height: 0;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 8px;
		overflow: hidden;
	}
	.grid {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-wrap: wrap;
		align-content: center;
		justify-content: center;
		gap: 8px;
	}
	.main {
		flex: 1;
		min-height: 0;
		display: flex;
		align-items: center;
		justify-content: center;
	}
	.strip {
		flex: none;
		display: flex;
		gap: 8px;
		justify-content: safe center;
		overflow-x: auto;
		overflow-y: hidden;
	}
</style>
