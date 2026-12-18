<script lang="ts">
	import { goto } from '$app/navigation';
	import { PhoneOff, Signal } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';

	let ch = $derived(voice.connectedChannel);
	let where = $derived(
		ch ? (ch.server_id ? `${ch.name} / ${store.servers[ch.server_id]?.name ?? ''}` : store.dmName(ch)) : ''
	);
	let label = $derived(voice.status === 'connected' ? 'RTC connected' : voice.status === 'reconnecting' ? 'Reconnecting' : 'Connecting');
	let quality = $derived(voice.ping == null ? '' : voice.ping < 120 ? 'good' : voice.ping < 250 ? 'fair' : 'poor');

	function openChannel() {
		if (!ch) return;
		ui.leftOpen = false;
		goto(`/channels/${ch.server_id ?? '@me'}/${ch.id}`);
	}
</script>

{#if voice.channelId}
	<div class="vp">
		<div class="info">
			<span class="state {voice.status === 'connected' ? quality || 'good' : 'wait'}">
				<Signal size={16} />
				<span>{label}</span>
				{#if voice.status === 'connected' && voice.ping != null}<span class="ping">{voice.ping} ms</span>{/if}
			</span>
			<button class="where" onclick={openChannel} title="Go to channel">{where}</button>
		</div>
		<button class="icon-btn hang" aria-label="Disconnect" title="Disconnect" onclick={() => voice.leave()}>
			<PhoneOff size={19} />
		</button>
	</div>
{/if}

<style>
	.vp {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 8px 8px 8px 12px;
		border-top: 1px solid var(--border);
		background: var(--bg-3);
	}
	.info {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.state {
		display: flex;
		align-items: center;
		gap: 5px;
		font-weight: 600;
		font-size: 14px;
	}
	.state.good {
		color: var(--ok);
	}
	.state.fair,
	.state.wait {
		color: var(--idle);
	}
	.state.poor {
		color: var(--danger);
	}
	.ping {
		font-weight: 400;
		color: var(--text-3);
		font-variant-numeric: tabular-nums;
	}
	.where {
		border: 0;
		background: none;
		padding: 0;
		color: var(--text-3);
		font-size: 13px;
		text-align: left;
		cursor: pointer;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.where:hover {
		color: var(--text);
		text-decoration: underline;
	}
	.hang:hover {
		color: var(--danger);
	}
</style>
