<script lang="ts">
	import { goto } from '$app/navigation';
	import { Phone, PhoneOff } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import { KIND } from '#lib/types.js';
	import Avatar from './Avatar.svelte';
	import { sounds } from '#lib/sounds.svelte.js';

	// The newest call that is ringing for us and that we aren't already in.
	let incoming = $derived(
		Object.values(store.calls).find((c) => store.me && c.ringing.includes(store.me.id) && voice.channelId !== c.channel_id && store.channels[c.channel_id])
	);
	let channel = $derived(incoming ? store.channels[incoming.channel_id] : undefined);
	let caller = $derived.by(() => {
		if (!channel) return undefined;
		const inside = store.voiceIn(channel.id).map((v) => v.user_id);
		return (channel.recipients ?? []).find((u) => inside.includes(u.id) && u.id !== store.me?.id) ?? (channel.recipients ?? []).find((u) => u.id !== store.me?.id);
	});

	// Ring for as long as the card is up. Do Not Disturb keeps the card but not the sound.
	let ringId = $derived(incoming && store.me && store.presence(store.me.id) !== 'dnd' ? incoming.channel_id : null);
	$effect(() => {
		if (!ringId) return;
		const ring = sounds.loop('ring_in');
		return () => ring.stop();
	});

	async function accept() {
		if (!channel) return;
		const id = channel.id;
		// Navigate first: joining hides this card.
		await goto(`/channels/@me/${id}`);
		void voice.join(id);
	}
	function decline() {
		if (incoming) store.gateway?.send('call_decline', { channel_id: incoming.channel_id });
	}
</script>

{#if incoming && channel && caller}
	<div class="incoming" role="alertdialog" aria-labelledby="ic-name" aria-describedby="ic-sub">
		<Avatar id={caller.id} name={caller.display_name} src={caller.avatar} size={80} />
		<div class="txt">
			<p id="ic-name" class="name">{channel.kind === KIND.GROUP_DM ? store.dmName(channel) : caller.display_name}</p>
			<p id="ic-sub" class="sub">Incoming call</p>
		</div>
		<div class="btns">
			<button class="round no" onclick={decline} aria-label="Decline" title="Decline"><PhoneOff size={22} /></button>
			<button class="round yes" onclick={accept} aria-label="Accept" title="Accept"><Phone size={22} /></button>
		</div>
	</div>
{/if}

<style>
	.incoming {
		position: fixed;
		z-index: 150;
		right: 20px;
		bottom: 20px;
		width: 260px;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
		padding: 22px 16px 18px;
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 4px;
		box-shadow: var(--shadow);
	}
	.txt {
		text-align: center;
		min-width: 0;
		max-width: 100%;
	}
	.name {
		margin: 0;
		font-weight: 700;
		font-size: 17px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.sub {
		margin: 2px 0 0;
		color: var(--text-3);
		font-size: 14px;
	}
	.btns {
		display: flex;
		gap: 28px;
	}
	.round {
		width: 52px;
		height: 52px;
		border-radius: 50%;
		border: 0;
		color: #fff;
		display: flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
	}
	.yes {
		background: var(--ok);
	}
	.no {
		background: var(--danger);
	}
	.round:hover {
		filter: brightness(1.1);
	}
	@media (max-width: 560px) {
		.incoming {
			left: 12px;
			right: 12px;
			top: 12px;
			bottom: auto;
			width: auto;
		}
	}
</style>
