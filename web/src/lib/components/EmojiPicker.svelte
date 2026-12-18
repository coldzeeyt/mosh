<script lang="ts">
	import { EMOJI_GROUPS } from '#lib/util/emoji.js';

	let { x, y, onpick, onclose }: { x: number; y: number; onpick: (e: string) => void; onclose: () => void } = $props();

	let q = $state('');
	let el: HTMLDivElement | undefined = $state();
	let pos = $state({ left: 0, top: 0 });
	let recent = $state<string[]>(JSON.parse(localStorage.getItem('mosh.recentEmoji') ?? '[]'));

	let groups = $derived.by(() => {
		const s = q.trim().toLowerCase();
		const base = EMOJI_GROUPS.map((g) => ({ name: g.name, items: s ? g.items.filter(([, w]) => w.includes(s)) : g.items })).filter((g) => g.items.length);
		if (!s && recent.length) return [{ name: 'Recent', items: recent.map((e) => [e, ''] as [string, string]) }, ...base];
		return base;
	});

	$effect(() => {
		if (!el) return;
		const r = el.getBoundingClientRect();
		pos = { left: Math.max(4, Math.min(x - r.width, innerWidth - r.width - 4)), top: Math.max(4, Math.min(y - r.height - 6, innerHeight - r.height - 4)) };
		el.querySelector('input')?.focus();
	});

	function pick(e: string) {
		recent = [e, ...recent.filter((x) => x !== e)].slice(0, 16);
		localStorage.setItem('mosh.recentEmoji', JSON.stringify(recent));
		onpick(e);
	}
</script>

<svelte:window
	onpointerdown={(e) => {
		if (el && !el.contains(e.target as Node)) onclose();
	}}
	onkeydown={(e) => e.key === 'Escape' && onclose()}
/>

<div class="picker" bind:this={el} style:left="{pos.left}px" style:top="{pos.top}px" role="dialog" aria-label="Emoji">
	<input type="search" placeholder="Find an emoji" bind:value={q} onkeydown={(e) => e.key === 'Enter' && groups[0] && pick(groups[0].items[0][0])} />
	<div class="grid-wrap scroll">
		{#each groups as g (g.name)}
			<div class="gname">{g.name}</div>
			<div class="grid">
				{#each g.items as [e, words] (e)}
					<button title={words || e} onclick={() => pick(e)}>{e}</button>
				{/each}
			</div>
		{:else}
			<p class="none">No emoji found</p>
		{/each}
	</div>
</div>

<style>
	.picker {
		position: fixed;
		z-index: 150;
		width: min(340px, calc(100vw - 8px));
		height: 360px;
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 3px;
		box-shadow: var(--shadow);
		display: flex;
		flex-direction: column;
	}
	input {
		margin: 8px;
		width: auto;
	}
	.grid-wrap {
		flex: 1;
		padding: 0 6px 8px;
	}
	.gname {
		font-size: 13px;
		font-weight: 700;
		color: var(--text-3);
		text-transform: uppercase;
		padding: 8px 4px 4px;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(36px, 1fr));
	}
	.grid button {
		font-size: 22px;
		height: 38px;
		border: 0;
		background: none;
		border-radius: 3px;
		cursor: pointer;
		padding: 0;
	}
	.grid button:hover,
	.grid button:focus {
		background: var(--bg-hover);
	}
	.none {
		color: var(--text-3);
		padding: 8px;
	}
</style>
