<script lang="ts">
	import { ui } from '#lib/ui.svelte.js';
	import { Check } from '@lucide/svelte';

	let el: HTMLDivElement | undefined = $state();
	let pos = $state({ x: 0, y: 0 });

	$effect(() => {
		const m = ui.menu;
		if (!m || !el) return;
		const r = el.getBoundingClientRect();
		pos = {
			x: Math.max(4, Math.min(m.x, innerWidth - r.width - 4)),
			y: Math.max(4, Math.min(m.y, innerHeight - r.height - 4))
		};
		el.querySelector<HTMLElement>('button:not(:disabled)')?.focus();
	});

	function onkey(e: KeyboardEvent) {
		if (!ui.menu) return;
		if (e.key === 'Escape') ui.menu = null;
		if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			const btns = [...(el?.querySelectorAll<HTMLElement>('button:not(:disabled)') ?? [])];
			const i = btns.indexOf(document.activeElement as HTMLElement);
			const n = e.key === 'ArrowDown' ? (i + 1) % btns.length : (i - 1 + btns.length) % btns.length;
			btns[n]?.focus();
		}
	}
</script>

<svelte:window
	onkeydown={onkey}
	onpointerdown={(e) => {
		if (ui.menu && el && !el.contains(e.target as Node)) ui.menu = null;
	}}
	onblur={() => (ui.menu = null)}
	onresize={() => (ui.menu = null)}
/>

{#if ui.menu}
	<div class="menu" bind:this={el} style:left="{pos.x}px" style:top="{pos.y}px" role="menu">
		{#each ui.menu.items as item, i (i)}
			{#if item.separator}
				<hr />
			{:else if item.slider}
				{@const sl = item.slider}
				<label class="slider">
					<span class="slider-top"><span>{item.label}</span><span class="pct">{sl.value}%</span></span>
					<input
						type="range"
						min="0"
						max={sl.max}
						step="1"
						value={sl.value}
						oninput={(e) => {
							const v = +e.currentTarget.value;
							sl.value = v;
							sl.oninput(v);
						}}
					/>
				</label>
			{:else}
				<button
					role="menuitem"
					class:danger={item.danger}
					disabled={item.disabled}
					onclick={() => {
						ui.menu = null;
						item.action?.();
					}}
				>
					<span class="ic">
						{#if item.checked}<Check size={15} />{:else if item.icon}<item.icon size={15} />{/if}
					</span>
					<span class="lbl">{item.label}</span>
				</button>
			{/if}
		{/each}
	</div>
{/if}

<style>
	.slider {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 6px 12px 8px;
		font-size: 14px;
	}
	.slider-top {
		display: flex;
		justify-content: space-between;
	}
	.pct {
		color: var(--text-3);
		font-variant-numeric: tabular-nums;
	}
	.slider input {
		width: 100%;
	}
	.menu {
		position: fixed;
		z-index: 200;
		min-width: 190px;
		max-width: 280px;
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 3px;
		box-shadow: var(--shadow);
		padding: 4px 0;
	}
	button {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 7px 12px 7px 8px;
		border: 0;
		background: none;
		text-align: left;
		cursor: pointer;
		font-size: 14px;
	}
	button:hover:not(:disabled),
	button:focus {
		background: var(--bg-hover);
		outline: none;
	}
	button:disabled {
		color: var(--text-3);
		cursor: default;
	}
	.danger {
		color: var(--danger);
	}
	.ic {
		width: 18px;
		display: flex;
		justify-content: center;
		flex: none;
	}
	.lbl {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	hr {
		border: 0;
		border-top: 1px solid var(--border);
		margin: 4px 0;
	}
</style>
