<script lang="ts">
	import { X } from '@lucide/svelte';
	import type { Snippet } from 'svelte';

	let {
		title,
		onclose,
		children,
		footer,
		width = 460,
		full = false
	}: { title: string; onclose: () => void; children: Snippet; footer?: Snippet; width?: number; full?: boolean } = $props();

	let box: HTMLDivElement;
	$effect(() => {
		const prev = document.activeElement as HTMLElement | null;
		const first = box.querySelector<HTMLElement>('input, select, textarea, button:not(.close)');
		first?.focus();
		return () => prev?.focus?.();
	});
	function key(e: KeyboardEvent) {
		if (e.key === 'Escape') {
			e.stopPropagation();
			onclose();
		}
	}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && onclose()} onkeydown={key}>
	<div class="modal" class:full bind:this={box} role="dialog" aria-modal="true" aria-label={title} style:--w="{width}px">
		<header>
			<h2>{title}</h2>
			<button class="icon-btn close" onclick={onclose} aria-label="Close"><X size={18} /></button>
		</header>
		<div class="body scroll">{@render children()}</div>
		{#if footer}<footer>{@render footer()}</footer>{/if}
	</div>
</div>

<style>
	.backdrop {
		position: fixed;
		inset: 0;
		background: rgba(0, 0, 0, 0.45);
		display: flex;
		align-items: center;
		justify-content: center;
		z-index: 100;
		padding: 16px;
	}
	.modal {
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 4px;
		box-shadow: var(--shadow);
		width: min(var(--w), 100%);
		max-height: min(720px, 100%);
		display: flex;
		flex-direction: column;
	}
	.modal.full {
		width: min(960px, 100%);
		height: min(720px, 100%);
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding: 12px 12px 12px 18px;
		border-bottom: 1px solid var(--border);
	}
	h2 {
		font-size: 18px;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.body {
		padding: 16px 18px;
		flex: 1;
		min-height: 0;
	}
	.full .body {
		padding: 0;
		display: flex;
	}
	footer {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		padding: 12px 18px;
		border-top: 1px solid var(--border);
		background: var(--bg-2);
		flex-wrap: wrap;
	}
	@media (max-width: 600px) {
		.backdrop {
			padding: 0;
			align-items: stretch;
		}
		.modal,
		.modal.full {
			width: 100%;
			max-height: none;
			height: 100%;
			border: 0;
			border-radius: 0;
		}
	}
</style>
