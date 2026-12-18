<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import { api, fileUrl, getToken } from '#lib/api.js';
	import { initials } from '#lib/util/format.js';
	import type { FullServer, Server, User } from '#lib/types.js';

	let code = $derived(page.params.code ?? '');
	let info = $state<{ server: Server; member_count: number; inviter: User | null } | null>(null);
	let err = $state('');
	let busy = $state(false);

	onMount(async () => {
		if (!getToken()) {
			goto(`/login?next=${encodeURIComponent('/invite/' + code)}`, { replaceState: true });
			return;
		}
		try {
			info = await api('GET', `/invites/${code}`);
		} catch (e) {
			err = (e as Error).message;
		}
	});

	async function join() {
		busy = true;
		try {
			const s = await api<FullServer>('POST', `/invites/${code}`, {});
			goto(`/channels/${s.id}`, { replaceState: true });
		} catch (e) {
			err = (e as Error).message;
			busy = false;
		}
	}
</script>

<svelte:head><title>Invite · Mosh</title></svelte:head>

<main>
	<div class="box">
		{#if info}
			<span class="icon">{#if info.server.icon}<img src={fileUrl(info.server.icon)} alt="" />{:else}{initials(info.server.name)}{/if}</span>
			<p class="by">{info.inviter ? `${info.inviter.display_name} invited you to join` : 'You have been invited to join'}</p>
			<h1>{info.server.name}</h1>
			<p class="count">{info.member_count} {info.member_count === 1 ? 'member' : 'members'}</p>
			<button class="btn primary wide" onclick={join} disabled={busy}>Join server</button>
		{:else if err}
			<h1>Invite not valid</h1>
			<p class="count">{err}</p>
			<a class="btn wide" href="/channels/@me">Go to Mosh</a>
		{:else}
			<p class="count">Loading invite…</p>
		{/if}
	</div>
</main>

<style>
	main {
		height: 100%;
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 16px;
		background: var(--bg-2);
	}
	.box {
		width: 100%;
		max-width: 380px;
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 4px;
		padding: 28px 24px 22px;
		text-align: center;
	}
	.icon {
		width: 72px;
		height: 72px;
		margin: 0 auto 12px;
		border-radius: 10px;
		border: 1px solid var(--border-strong);
		display: flex;
		align-items: center;
		justify-content: center;
		font-size: 24px;
		font-weight: 600;
		overflow: hidden;
	}
	.icon img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.by {
		color: var(--text-2);
		margin: 0 0 4px;
	}
	h1 {
		font-size: 22px;
		overflow-wrap: anywhere;
	}
	.count {
		color: var(--text-3);
		margin: 6px 0 18px;
	}
	.wide {
		width: 100%;
		min-height: 40px;
		text-decoration: none;
	}
</style>
