<script lang="ts">
	import { X } from '@lucide/svelte';
	import type { Snippet } from 'svelte';

	let {
		tabs,
		tab = $bindable(),
		title,
		onclose,
		children
	}: { tabs: { id: string; label: string; danger?: boolean }[]; tab: string; title: string; onclose: () => void; children: Snippet } = $props();
	let navOpen = $state(false);
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && onclose()} />

<div class="settings" role="dialog" aria-modal="true" aria-label={title}>
	<nav class:open={navOpen}>
		<div class="ttl">{title}</div>
		{#each tabs as t (t.id)}
			<button
				class:active={tab === t.id}
				class:danger={t.danger}
				onclick={() => {
					tab = t.id;
					navOpen = false;
				}}>{t.label}</button
			>
		{/each}
	</nav>
	<main class="scroll">
		<div class="mobilebar">
			<button class="btn" onclick={() => (navOpen = !navOpen)}>{tabs.find((t) => t.id === tab)?.label} ▾</button>
		</div>
		<div class="inner">{@render children()}</div>
	</main>
	<button class="icon-btn close" aria-label="Close settings" onclick={onclose}><X size={22} /></button>
</div>

<style>
	.settings {
		position: fixed;
		inset: 0;
		z-index: 90;
		display: flex;
		background: var(--bg);
	}
	nav {
		width: 230px;
		flex: none;
		background: var(--bg-2);
		border-right: 1px solid var(--border);
		padding: 40px 10px 16px;
		display: flex;
		flex-direction: column;
		gap: 2px;
		overflow-y: auto;
	}
	.ttl {
		font-size: 13px;
		font-weight: 700;
		text-transform: uppercase;
		color: var(--text-3);
		padding: 0 10px 6px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	nav button {
		text-align: left;
		padding: 7px 10px;
		border: 0;
		border-radius: 3px;
		background: none;
		cursor: pointer;
		font-size: 15px;
		color: var(--text-2);
	}
	nav button:hover {
		background: var(--bg-hover);
		color: var(--text);
	}
	nav button.active {
		background: var(--bg-active);
		color: var(--text);
		font-weight: 600;
	}
	nav button.danger {
		color: var(--danger);
	}
	main {
		flex: 1;
		min-width: 0;
		padding: 40px 40px 60px;
	}
	.inner {
		max-width: 680px;
	}
	.close {
		position: absolute;
		top: 12px;
		right: 12px;
		border: 1px solid var(--border-strong);
		border-radius: 50%;
		width: 38px;
		height: 38px;
	}
	.mobilebar {
		display: none;
	}
	@media (max-width: 700px) {
		nav {
			position: absolute;
			top: 56px;
			left: 8px;
			right: 8px;
			width: auto;
			z-index: 5;
			padding: 8px;
			border: 1px solid var(--border-strong);
			box-shadow: var(--shadow);
			display: none;
			max-height: 70vh;
		}
		nav.open {
			display: flex;
		}
		.ttl {
			display: none;
		}
		main {
			padding: 12px 16px 40px;
		}
		.mobilebar {
			display: block;
			margin: 0 52px 16px 0;
		}
	}
</style>
