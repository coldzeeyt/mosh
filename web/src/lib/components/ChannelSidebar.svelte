<script lang="ts">
	import { goto } from '$app/navigation';
	import { ChevronDown, ChevronRight, Hash, Volume2, Plus, UserPlus, Settings, LogOut, FolderPlus, Pencil, Trash2, Users } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui, type MenuItem } from '#lib/ui.svelte.js';
	import { api } from '#lib/api.js';
	import { KIND, PERMS, type Channel } from '#lib/types.js';
	import Avatar from './Avatar.svelte';
	import UserPanel from './UserPanel.svelte';
	import VoiceUser from './VoiceUser.svelte';
	import { voice } from '#lib/voice/engine.svelte.js';

	let { serverId, channelId }: { serverId: string; channelId: string | null } = $props();

	let server = $derived(serverId === '@me' ? null : store.servers[serverId]);
	let collapsed = $state<Record<string, boolean>>(JSON.parse(localStorage.getItem('mosh.collapsed') ?? '{}'));
	$effect(() => localStorage.setItem('mosh.collapsed', JSON.stringify(collapsed)));

	interface Group {
		cat: Channel | null;
		items: Channel[];
	}
	let groups = $derived.by<Group[]>(() => {
		if (!server) return [];
		const all = store.serverChannels(server.id);
		const cats = all.filter((c) => c.kind === KIND.CATEGORY);
		const loose = all.filter((c) => c.kind !== KIND.CATEGORY && !c.parent_id);
		const byKind = (a: Channel, b: Channel) => (a.kind === KIND.VOICE ? 1 : 0) - (b.kind === KIND.VOICE ? 1 : 0) || a.position - b.position;
		return [
			{ cat: null, items: loose.sort(byKind) },
			...cats.map((cat) => ({ cat, items: all.filter((c) => c.parent_id === cat.id).sort(byKind) }))
		];
	});

	let canManage = $derived(server ? store.can(server.id, PERMS.MANAGE_CHANNELS) : false);

	function open(c: Channel) {
		if (c.kind === KIND.VOICE && voice.channelId !== c.id) void voice.join(c.id);
		ui.leftOpen = false;
		goto(`/channels/${serverId}/${c.id}`);
	}

	function serverMenu(e: MouseEvent) {
		if (!server) return;
		const s = server;
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const items: MenuItem[] = [];
		if (store.can(s.id, PERMS.CREATE_INVITE)) items.push({ label: 'Invite people', icon: UserPlus, action: () => ui.open({ kind: 'invite', serverId: s.id }) });
		if (store.can(s.id, PERMS.MANAGE_SERVER) || store.can(s.id, PERMS.MANAGE_ROLES) || store.can(s.id, PERMS.BAN_MEMBERS))
			items.push({ label: 'Server settings', icon: Settings, action: () => ui.open({ kind: 'server-settings', serverId: s.id }) });
		if (canManage) {
			items.push({ label: 'Create channel', icon: Plus, action: () => ui.open({ kind: 'channel', serverId: s.id }) });
			items.push({ label: 'Create category', icon: FolderPlus, action: () => ui.open({ kind: 'channel', serverId: s.id, type: KIND.CATEGORY }) });
		}
		if (s.owner_id !== store.me?.id) {
			if (items.length) items.push({ label: '', separator: true });
			items.push({
				label: 'Leave server',
				icon: LogOut,
				danger: true,
				action: () =>
					ui.open({
						kind: 'confirm',
						title: `Leave ${s.name}`,
						body: `You won't be able to rejoin without a new invite.`,
						confirm: 'Leave server',
						danger: true,
						run: async () => {
							await api('DELETE', `/servers/${s.id}/members/@me`);
							goto('/channels/@me');
						}
					})
			});
		}
		ui.openMenu({ clientX: r.left + 8, clientY: r.bottom + 2 }, items);
	}

	function channelMenu(e: MouseEvent, c: Channel) {
		if (!canManage || !server) return;
		const sid = server.id;
		ui.openMenu(e, [
			{ label: c.kind === KIND.CATEGORY ? 'Edit category' : 'Edit channel', icon: Pencil, action: () => ui.open({ kind: 'channel', serverId: sid, channelId: c.id }) },
			...(c.kind === KIND.CATEGORY ? [{ label: 'Create channel here', icon: Plus, action: () => ui.open({ kind: 'channel', serverId: sid, parentId: c.id }) }] : []),
			{ label: '', separator: true },
			{
				label: c.kind === KIND.CATEGORY ? 'Delete category' : 'Delete channel',
				icon: Trash2,
				danger: true,
				action: () =>
					ui.open({
						kind: 'confirm',
						title: `Delete ${c.kind === KIND.CATEGORY ? c.name : '#' + c.name}`,
						body: c.kind === KIND.CATEGORY ? 'Channels inside it will move to the top of the list.' : 'All of its messages will be deleted. This cannot be undone.',
						confirm: 'Delete',
						danger: true,
						run: async () => {
							await api('DELETE', `/channels/${c.id}`);
							if (channelId === c.id) goto(`/channels/${sid}`);
						}
					})
			}
		]);
	}

	function dmMenu(e: MouseEvent, c: Channel) {
		const items: MenuItem[] = [];
		if (c.kind === KIND.GROUP_DM) {
			items.push({
				label: 'Leave group',
				icon: LogOut,
				danger: true,
				action: async () => {
					try {
						await api('DELETE', `/channels/${c.id}/recipients/@me`);
						if (channelId === c.id) goto('/channels/@me');
					} catch (err) {
						ui.error(err);
					}
				}
			});
		}
		if (items.length) ui.openMenu(e, items);
	}

	function otherUser(c: Channel) {
		return (c.recipients ?? []).find((u) => u.id !== store.me?.id) ?? c.recipients?.[0];
	}
</script>

<aside class="side">
	{#if server}
		<button class="head" onclick={serverMenu} aria-haspopup="menu">
			<span class="name">{server.name}</span>
			<ChevronDown size={18} />
		</button>
		<div class="list scroll">
			{#each groups as g (g.cat?.id ?? 'root')}
				{#if g.cat}
					{@const cat = g.cat}
					<div class="cat" oncontextmenu={(e) => channelMenu(e, cat)} role="group">
						<button class="cat-btn" onclick={() => (collapsed[cat.id] = !collapsed[cat.id])} aria-expanded={!collapsed[cat.id]}>
							{#if collapsed[cat.id]}<ChevronRight size={13} />{:else}<ChevronDown size={13} />{/if}
							<span>{cat.name}</span>
						</button>
						{#if canManage}
							<button class="cat-add" aria-label="Create channel in {cat.name}" title="Create channel" onclick={() => ui.open({ kind: 'channel', serverId: server!.id, parentId: cat.id })}><Plus size={15} /></button>
						{/if}
					</div>
				{/if}
				{#each g.items as c (c.id)}
					{@const unread = store.isUnread(c.id)}
					{@const mentions = store.mentionCount(c.id)}
					{#if !g.cat || !collapsed[g.cat.id] || c.id === channelId || mentions > 0}
						<button
							class="chan"
							class:active={c.id === channelId}
							class:unread
							onclick={() => open(c)}
							oncontextmenu={(e) => channelMenu(e, c)}
							aria-current={c.id === channelId ? 'page' : undefined}
						>
							{#if c.kind === KIND.VOICE}<Volume2 size={17} />{:else}<Hash size={17} />{/if}
							<span class="cname">{c.name}</span>
							{#if mentions > 0}<span class="count">{mentions}</span>{/if}
							{#if c.kind === KIND.VOICE && c.user_limit > 0}<span class="lim">{store.voiceIn(c.id).length}/{c.user_limit}</span>{/if}
						</button>
					{/if}
					{#if c.kind === KIND.VOICE}
						{#each store.voiceIn(c.id) as vs (vs.user_id)}<VoiceUser {vs} />{/each}
					{/if}
				{/each}
			{/each}
		</div>
	{:else}
		<div class="head static"><span class="name">Direct messages</span>
			<button class="icon-btn" aria-label="New message" title="New message" onclick={() => ui.open({ kind: 'new-dm' })}><Plus size={18} /></button>
		</div>
		<div class="list scroll">
			{#each store.dms as c (c.id)}
				{@const other = otherUser(c)}
				{@const mentions = store.mentionCount(c.id)}
				<button
					class="dm"
					class:active={c.id === channelId}
					class:unread={store.isUnread(c.id)}
					onclick={() => {
						ui.leftOpen = false;
						goto(`/channels/@me/${c.id}`);
					}}
					oncontextmenu={(e) => dmMenu(e, c)}
				>
					{#if c.kind === KIND.GROUP_DM}
						<span class="group-ic"><Users size={18} /></span>
					{:else if other}
						<Avatar id={other.id} name={other.display_name} src={other.avatar} size={32} status={store.presence(other.id)} />
					{/if}
					<span class="dm-text">
						<span class="cname">{store.dmName(c)}</span>
						{#if store.calls[c.id] || store.voiceIn(c.id).length}<span class="sub call">In a call</span>
						{:else if c.kind === KIND.GROUP_DM}<span class="sub">{c.recipients?.length ?? 0} members</span>{/if}
					</span>
					{#if mentions > 0}<span class="count">{mentions}</span>{/if}
				</button>
			{:else}
				<p class="empty">No conversations yet. Use the + button to message someone by username.</p>
			{/each}
		</div>
	{/if}
	<UserPanel />
</aside>

<style>
	.side {
		width: 240px;
		flex: none;
		display: flex;
		flex-direction: column;
		background: var(--bg-2);
		border-right: 1px solid var(--border);
		min-height: 0;
		--avatar-ring: var(--bg-2);
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 6px;
		height: 48px;
		padding: 0 8px 0 14px;
		border: 0;
		border-bottom: 1px solid var(--border);
		background: none;
		font-weight: 600;
		font-size: 15px;
		text-align: left;
		cursor: pointer;
		flex: none;
		font-family: var(--font-display);
	}
	.head:not(.static):hover {
		background: var(--bg-hover);
	}
	.head.static {
		cursor: default;
	}
	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.list {
		flex: 1;
		min-height: 0;
		padding: 8px 6px;
	}
	.cat {
		display: flex;
		align-items: center;
		margin-top: 12px;
	}
	.cat-btn {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 3px;
		border: 0;
		background: none;
		padding: 2px 2px;
		font-size: 13px;
		font-weight: 700;
		letter-spacing: 0.03em;
		text-transform: uppercase;
		color: var(--text-3);
		cursor: pointer;
		text-align: left;
	}
	.cat-btn span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.cat-btn:hover {
		color: var(--text);
	}
	.cat-add {
		border: 0;
		background: none;
		color: var(--text-3);
		cursor: pointer;
		padding: 2px;
		display: flex;
	}
	.cat-add:hover {
		color: var(--text);
	}
	.chan,
	.dm {
		position: relative;
		display: flex;
		align-items: center;
		gap: 7px;
		width: 100%;
		padding: 6px 8px;
		margin: 1px 0;
		border: 0;
		border-radius: 3px;
		background: none;
		color: var(--text-3);
		cursor: pointer;
		text-align: left;
		font-size: 15px;
	}
	.dm {
		padding: 5px 8px;
		color: var(--text-2);
	}
	.chan:hover,
	.dm:hover {
		background: var(--bg-hover);
		color: var(--text);
	}
	.chan.active,
	.dm.active {
		background: var(--bg-active);
		color: var(--text);
	}
	.chan.unread,
	.dm.unread {
		color: var(--text);
		font-weight: 600;
	}
	.chan.unread::before {
		content: '';
		position: absolute;
		left: -6px;
		width: 4px;
		height: 8px;
		border-radius: 0 3px 3px 0;
		background: var(--text);
	}
	.cname {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.dm-text {
		display: flex;
		flex-direction: column;
		min-width: 0;
		flex: 1;
	}
	.sub {
		font-size: 13px;
		color: var(--text-3);
		font-weight: 400;
	}
	.sub.call {
		color: var(--ok);
		font-weight: 600;
	}
	.lim {
		font-size: 13px;
		color: var(--text-3);
		font-variant-numeric: tabular-nums;
	}
	.group-ic {
		width: 32px;
		height: 32px;
		border-radius: 50%;
		background: var(--bg-active);
		display: flex;
		align-items: center;
		justify-content: center;
		flex: none;
		color: var(--text-2);
	}
	.count {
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
	}
	.empty {
		color: var(--text-3);
		font-size: 14px;
		padding: 8px;
	}
	@media (max-width: 768px) {
		.side {
			width: auto;
			flex: 1;
			min-width: 0;
		}
	}
</style>
