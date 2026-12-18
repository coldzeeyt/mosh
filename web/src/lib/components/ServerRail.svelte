<script lang="ts">
	import { goto } from '$app/navigation';
	import { Plus } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { fileUrl } from '#lib/api.js';
	import { initials } from '#lib/util/format.js';
	import { KIND } from '#lib/types.js';

	let { current }: { current: string } = $props();

	function openServer(sid: string) {
		const last = localStorage.getItem('mosh.last.' + sid);
		const chans = store.serverChannels(sid);
		const target = (last && store.channels[last]?.server_id === sid ? last : null) ?? chans.find((c) => c.kind === KIND.TEXT)?.id;
		goto(`/channels/${sid}${target ? '/' + target : ''}`);
	}

	function badge(n: number) {
		return n > 99 ? '99+' : String(n);
	}
</script>

<nav class="rail scroll" aria-label="Servers">
	<div class="item" class:active={current === '@me'}>
		<span class="pill"></span>
		<button class="icon home" title="Direct messages" aria-label="Direct messages" onclick={() => goto('/channels/@me')}>
			<svg viewBox="0 0 24 24" width="26" height="26" aria-hidden="true"
				><path
					d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z"
					fill="#ff6a00"
					stroke="#ff6a00"
					stroke-width="2"
					stroke-linejoin="round"
				/></svg
			>
		</button>
		{#if store.dmMentions() > 0}<span class="badge">{badge(store.dmMentions())}</span>{/if}
	</div>
	<hr />
	{#each store.serverOrder as sid (sid)}
		{@const s = store.servers[sid]}
		{@const u = store.serverUnread(sid)}
		{#if s}
			<div class="item" class:active={current === sid} class:unread={u.unread}>
				<span class="pill"></span>
				<button class="icon" title={s.name} aria-label={s.name} onclick={() => openServer(sid)}>
					{#if s.icon}
						<img src={fileUrl(s.icon)} alt="" />
					{:else}
						<span class="txt">{initials(s.name)}</span>
					{/if}
				</button>
				{#if u.mentions > 0}<span class="badge">{badge(u.mentions)}</span>{/if}
			</div>
		{/if}
	{/each}
	<div class="item">
		<span class="pill"></span>
		<button class="icon add" title="Add a server" aria-label="Add a server" onclick={() => ui.open({ kind: 'add-server' })}>
			<Plus size={22} />
		</button>
	</div>
</nav>

<style>
	.rail {
		width: 68px;
		flex: none;
		background: var(--bg-3);
		border-right: 1px solid var(--border);
		display: flex;
		flex-direction: column;
		align-items: center;
		padding: 10px 0;
		gap: 8px;
		scrollbar-width: none;
	}
	hr {
		width: 32px;
		border: 0;
		border-top: 1px solid var(--border-strong);
		margin: 0;
	}
	.item {
		position: relative;
		width: 100%;
		display: flex;
		justify-content: center;
	}
	.pill {
		position: absolute;
		left: 0;
		top: 50%;
		width: 4px;
		height: 0;
		background: var(--text);
		border-radius: 0 3px 3px 0;
		transform: translateY(-50%);
		transition: height 0.12s;
	}
	.item.unread .pill {
		height: 8px;
	}
	.item:hover .pill {
		height: 18px;
	}
	.item.active .pill {
		height: 36px;
	}
	.icon {
		width: 46px;
		height: 46px;
		border-radius: 8px;
		border: 1px solid var(--border);
		background: var(--bg);
		display: flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
		padding: 0;
		overflow: hidden;
		color: var(--text);
	}
	.icon:hover,
	.active .icon {
		border-color: var(--border-strong);
		background: var(--bg-active);
	}
	.active .icon {
		outline: 2px solid var(--accent);
		outline-offset: 1px;
	}
	.icon img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.txt {
		font-weight: 600;
		font-size: 15px;
	}
	.add {
		color: var(--ok);
		border-style: dashed;
	}
	.badge {
		position: absolute;
		right: 6px;
		bottom: -3px;
		min-width: 18px;
		height: 18px;
		padding: 0 5px;
		border-radius: 9px;
		background: var(--dnd);
		color: #fff;
		font-size: 13px;
		font-weight: 700;
		line-height: 18px;
		text-align: center;
		box-shadow: 0 0 0 2px var(--bg-3);
		pointer-events: none;
	}
</style>
