<script lang="ts">
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { KIND, type Channel, type User } from '#lib/types.js';
	import Avatar from './Avatar.svelte';
	import { memberMenu } from './memberMenu';

	let { channel }: { channel: Channel } = $props();
	let sid = $derived(channel.server_id);

	interface Section {
		title: string;
		users: User[];
	}

	let sections = $derived.by<Section[]>(() => {
		const users: User[] = sid ? Object.values(store.members[sid] ?? {}).map((m) => m.user) : (channel.recipients ?? []);
		const byName = (a: User, b: User) => store.nameIn(sid, a).localeCompare(store.nameIn(sid, b));
		const online = users.filter((u) => store.presence(u.id) !== 'offline');
		const offline = users.filter((u) => store.presence(u.id) === 'offline').sort(byName);
		const out: Section[] = [];
		const placed = new Set<string>();
		if (sid) {
			for (const r of store.sortedRoles(sid).filter((r) => r.hoist && r.id !== sid)) {
				const inRole = online.filter((u) => !placed.has(u.id) && store.member(sid, u.id)?.roles.includes(r.id));
				inRole.forEach((u) => placed.add(u.id));
				if (inRole.length) out.push({ title: r.name, users: inRole.sort(byName) });
			}
		}
		const rest = online.filter((u) => !placed.has(u.id)).sort(byName);
		if (rest.length) out.push({ title: 'Online', users: rest });
		if (offline.length) out.push({ title: 'Offline', users: offline });
		return out;
	});
</script>

<aside class="members scroll" aria-label="Members">
	{#each sections as s (s.title)}
		<h3>{s.title} — {s.users.length}</h3>
		{#each s.users as u (u.id)}
			{@const p = store.presence(u.id)}
			<button
				class="m"
				class:off={p === 'offline'}
				onclick={(e) => ui.openProfile(e, u.id, sid)}
				oncontextmenu={(e) => memberMenu(e, u, sid)}
			>
				<Avatar id={u.id} name={u.display_name} src={store.users[u.id]?.avatar ?? u.avatar} size={32} status={p} />
				<span class="n" style:color={store.roleColor(sid, u.id)}>{store.nameIn(sid, u)}</span>
				{#if store.voiceStates[u.id]?.self_stream}<span class="live-badge" title="Streaming">LIVE</span>{/if}
				{#if sid && store.servers[sid]?.owner_id === u.id}<span class="tag" title="Server owner">owner</span>{/if}
				{#if channel.kind === KIND.GROUP_DM && channel.owner_id === u.id}<span class="tag">owner</span>{/if}
			</button>
		{/each}
	{/each}
</aside>

<style>
	.members {
		width: 240px;
		flex: none;
		background: var(--bg-2);
		border-left: 1px solid var(--border);
		padding: 8px 8px 16px;
		--avatar-ring: var(--bg-2);
	}
	h3 {
		font-family: var(--font);
		font-size: 13px;
		font-weight: 700;
		text-transform: uppercase;
		letter-spacing: 0.03em;
		color: var(--text-3);
		margin: 14px 6px 4px;
	}
	.m {
		display: flex;
		align-items: center;
		gap: 10px;
		width: 100%;
		padding: 5px 6px;
		border: 0;
		border-radius: 3px;
		background: none;
		cursor: pointer;
		text-align: left;
	}
	.m:hover {
		background: var(--bg-hover);
	}
	.m.off {
		opacity: 0.55;
	}
	.n {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 15px;
		font-weight: 500;
	}
	.tag {
		font-size: 13px;
		padding: 0 4px;
		border: 1px solid var(--border-strong);
		border-radius: 2px;
		color: var(--text-3);
	}
	@media (max-width: 1000px) {
		.members {
			width: 100%;
			border-left: 0;
		}
	}
</style>
