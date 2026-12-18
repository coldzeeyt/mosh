<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import { Menu, MessageSquarePlus } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { getToken } from '#lib/api.js';
	import { KIND } from '#lib/types.js';
	import ServerRail from '#lib/components/ServerRail.svelte';
	import ChannelSidebar from '#lib/components/ChannelSidebar.svelte';
	import ChatView from '#lib/components/ChatView.svelte';
	import MemberList from '#lib/components/MemberList.svelte';
	import ContextMenu from '#lib/components/ContextMenu.svelte';
	import ProfilePopover from '#lib/components/ProfilePopover.svelte';
	import Dialogs from '#lib/components/Dialogs.svelte';
	import VoiceView from '#lib/components/VoiceView.svelte';
	import IncomingCall from '#lib/components/IncomingCall.svelte';
	import { voice } from '#lib/voice/engine.svelte.js';
	import { startSoundCues } from '#lib/soundCues.svelte.js';

	let serverId = $derived(page.params.server ?? '@me');
	let channelId = $derived(page.params.channel ?? null);
	let channel = $derived(channelId ? store.channels[channelId] : undefined);
	let server = $derived(serverId === '@me' ? null : store.servers[serverId]);

	onMount(() => {
		if (!getToken()) goto('/login', { replaceState: true });
		voice.start();
		startSoundCues();
	});

	// Logged out elsewhere (bad token).
	$effect(() => {
		if (!store.me && !getToken()) goto('/login', { replaceState: true });
	});

	// Unknown server/channel after READY: fall back sensibly.
	$effect(() => {
		if (!store.ready) return;
		if (serverId !== '@me' && !server) {
			goto('/channels/@me', { replaceState: true });
			return;
		}
		if (channelId && !channel) {
			goto(`/channels/${serverId}`, { replaceState: true });
			return;
		}
		if (server && !channelId) {
			const last = localStorage.getItem('mosh.last.' + server.id);
			const first = store.serverChannels(server.id).find((c) => c.kind === KIND.TEXT);
			const target = last && store.channels[last]?.server_id === server.id && store.channels[last]?.kind === KIND.TEXT ? last : first?.id;
			if (target) goto(`/channels/${server.id}/${target}`, { replaceState: true });
		}
	});

	$effect(() => {
		store.viewing = channelId;
		if (server && channelId) localStorage.setItem('mosh.last.' + server.id, channelId);
	});

	$effect(() => {
		const base = channel ? (channel.kind === KIND.TEXT ? `#${channel.name}` : channel.kind === KIND.VOICE ? channel.name : store.dmName(channel)) : server ? server.name : 'Direct messages';
		const unread = Object.values(store.readStates).reduce((n, r) => n + r.mention_count, 0);
		document.title = `${unread ? `(${unread}) ` : ''}${base}${server && channel ? ` · ${server.name}` : ''} · Mosh`;
	});

	let hasMembers = $derived(!!channel && channel.kind !== KIND.DM && channel.kind !== KIND.VOICE);

	// Swipe to open drawers on touch screens.
	let sx = 0,
		sy = 0;
	function touchstart(e: TouchEvent) {
		sx = e.touches[0].clientX;
		sy = e.touches[0].clientY;
	}
	function touchend(e: TouchEvent) {
		if (innerWidth > 768) return;
		const dx = e.changedTouches[0].clientX - sx;
		const dy = e.changedTouches[0].clientY - sy;
		if (Math.abs(dx) < 70 || Math.abs(dy) > Math.abs(dx) * 0.7) return;
		if (dx > 0) {
			if (ui.rightOpen) ui.rightOpen = false;
			else ui.leftOpen = true;
		} else {
			if (ui.leftOpen) ui.leftOpen = false;
			else if (hasMembers) ui.rightOpen = true;
		}
	}
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="app" ontouchstart={touchstart} ontouchend={touchend}>
	{#if !store.ready}
		<div class="boot">
			<img src="/favicon.svg" alt="" width="48" height="48" />
			<p>{store.connection === 'reconnecting' ? 'Reconnecting…' : 'Connecting…'}</p>
		</div>
	{:else}
		<div class="left" class:open={ui.leftOpen}>
			<ServerRail current={serverId} />
			<ChannelSidebar {serverId} {channelId} />
		</div>
		{#if ui.leftOpen || ui.rightOpen}
			<button class="scrim" aria-label="Close panel" onclick={() => (ui.leftOpen = ui.rightOpen = false)}></button>
		{/if}

		{#if channel}
			{#key channel.id}
				{#if channel.kind === KIND.VOICE}
					<VoiceView {channel} />
				{:else}
					<ChatView {channel} />
				{/if}
			{/key}
		{:else}
			<section class="empty">
				<header class="top"><button class="icon-btn mobile" aria-label="Open channels" onclick={() => (ui.leftOpen = true)}><Menu size={20} /></button></header>
				<div class="empty-body">
					{#if serverId === '@me'}
						<h2>Direct messages</h2>
						<p>Pick a conversation, or start a new one with anyone by their username.</p>
						<button class="btn primary" onclick={() => ui.open({ kind: 'new-dm' })}><MessageSquarePlus size={17} /> New message</button>
					{:else}
						<h2>{server?.name}</h2>
						<p>This server has no text channels yet.</p>
					{/if}
				</div>
			</section>
		{/if}

		{#if hasMembers && channel}
			<div class="right" class:open={ui.rightOpen} class:hidden={!ui.showMembers}>
				<MemberList {channel} />
			</div>
		{/if}
	{/if}
</div>

<ContextMenu />
<ProfilePopover />
<Dialogs />
<IncomingCall />

<div class="toasts" aria-live="polite">
	{#each ui.toasts as t (t.id)}
		<div class="toast" class:err={t.error}>{t.text}</div>
	{/each}
</div>

<style>
	.app {
		position: fixed;
		inset: 0;
		display: flex;
		overflow: hidden;
	}
	.left {
		display: flex;
		flex: none;
		min-height: 0;
	}
	.right {
		display: flex;
		flex: none;
		min-height: 0;
	}
	.right.hidden {
		display: none;
	}
	.boot {
		flex: 1;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		color: var(--text-2);
	}
	.empty {
		flex: 1;
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.top {
		height: 48px;
		border-bottom: 1px solid var(--border);
		display: flex;
		align-items: center;
		padding: 0 12px;
		flex: none;
	}
	.mobile {
		display: none;
	}
	.empty-body {
		flex: 1;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		text-align: center;
		padding: 24px;
		gap: 10px;
	}
	.empty-body p {
		color: var(--text-2);
		margin: 0 0 6px;
		max-width: 360px;
	}
	.scrim {
		display: none;
	}
	.toasts {
		position: fixed;
		left: 50%;
		bottom: 90px;
		transform: translateX(-50%);
		z-index: 300;
		display: flex;
		flex-direction: column;
		gap: 6px;
		width: max-content;
		max-width: calc(100vw - 24px);
		pointer-events: none;
	}
	.toast {
		background: var(--text);
		color: var(--bg);
		padding: 8px 14px;
		border-radius: 3px;
		font-size: 14px;
		box-shadow: var(--shadow);
		text-align: center;
	}
	.toast.err {
		background: var(--danger);
		color: #fff;
	}

	/* Medium screens: the member list becomes a drawer. */
	@media (max-width: 1000px) {
		.right,
		.right.hidden {
			display: flex;
			position: fixed;
			top: 0;
			bottom: 0;
			right: 0;
			width: min(300px, 85vw);
			z-index: 60;
			transform: translateX(100%);
			transition: transform 0.18s ease-out;
			box-shadow: var(--shadow);
			visibility: hidden;
		}
		.right.open {
			transform: none;
			visibility: visible;
		}
		.scrim {
			display: block;
			position: fixed;
			inset: 0;
			z-index: 55;
			border: 0;
			background: rgba(0, 0, 0, 0.4);
		}
	}
	/* Phones: channels become a drawer too. */
	@media (max-width: 768px) {
		.left {
			position: fixed;
			top: 0;
			bottom: 0;
			left: 0;
			width: min(388px, calc(100vw - 44px));
			z-index: 60;
			transform: translateX(-100%);
			transition: transform 0.18s ease-out;
			box-shadow: var(--shadow);
			visibility: hidden;
		}
		.left.open {
			transform: none;
			visibility: visible;
		}
		.mobile {
			display: inline-flex;
		}
	}
	@media (min-width: 769px) {
		.left.open ~ .scrim {
			display: none;
		}
	}
</style>
