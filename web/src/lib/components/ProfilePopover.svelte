<script lang="ts">
	import { MoreHorizontal, Plus } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { api } from '#lib/api.js';
	import { PERMS, idTime } from '#lib/types.js';
	import Avatar from './Avatar.svelte';
	import { memberActions, messageUser } from './memberMenu';

	let el: HTMLDivElement | undefined = $state();
	let pos = $state({ left: 0, top: 0 });

	let p = $derived(ui.profile);
	let user = $derived(p ? store.users[p.userId] : null);
	let member = $derived(p && p.serverId ? store.member(p.serverId, p.userId) : undefined);
	let roles = $derived(p?.serverId && member ? store.sortedRoles(p.serverId).filter((r) => member!.roles.includes(r.id)) : []);
	let canRoles = $derived(!!p?.serverId && store.can(p.serverId, PERMS.MANAGE_ROLES));
	let assignable = $derived(
		p?.serverId && canRoles ? store.sortedRoles(p.serverId).filter((r) => r.id !== p!.serverId && r.position < store.topPosition(p!.serverId!) && !member?.roles.includes(r.id)) : []
	);

	$effect(() => {
		if (!p || !el) return;
		const r = el.getBoundingClientRect();
		let left = p.x;
		if (left + r.width > innerWidth - 8) left = Math.max(8, p.x - r.width - 60);
		if (innerWidth < 500) left = (innerWidth - r.width) / 2;
		pos = { left, top: Math.max(8, Math.min(p.y, innerHeight - r.height - 8)) };
	});

	async function setRoles(ids: string[]) {
		if (!p?.serverId) return;
		try {
			await api('PATCH', `/servers/${p.serverId}/members/${p.userId}`, { roles: ids });
		} catch (e) {
			ui.error(e);
		}
	}

	function addRole(e: MouseEvent) {
		ui.openMenu(
			e,
			assignable.map((r) => ({ label: r.name, action: () => setRoles([...(member?.roles ?? []), r.id]) }))
		);
	}

	function hex(c: number) {
		return c ? '#' + c.toString(16).padStart(6, '0') : 'var(--border-strong)';
	}
</script>

<svelte:window
	onpointerdown={(e) => {
		if (ui.profile && el && !el.contains(e.target as Node) && !(e.target as HTMLElement).closest('[role=menu]')) ui.profile = null;
	}}
	onkeydown={(e) => e.key === 'Escape' && (ui.profile = null)}
/>

{#if p && user}
	<div class="card" bind:this={el} style:left="{pos.left}px" style:top="{pos.top}px" role="dialog" aria-label="Profile of {user.display_name}">
		<div class="head">
			<Avatar id={user.id} name={user.display_name} src={user.avatar} size={64} status={store.presence(user.id)} />
			<button class="icon-btn more" aria-label="More" onclick={(e) => ui.openMenu(e, memberActions(user!, p!.serverId))}><MoreHorizontal size={18} /></button>
		</div>
		<div class="dn">{store.nameIn(p.serverId, user)}</div>
		<div class="un">@{user.username}</div>
		{#if member?.nickname}<div class="un">{user.display_name}</div>{/if}
		<dl>
			<dt>Joined Mosh</dt>
			<dd>{idTime(user.id).toLocaleDateString()}</dd>
			{#if member}
				<dt>Joined server</dt>
				<dd>{new Date(member.joined_at).toLocaleDateString()}</dd>
			{/if}
		</dl>
		{#if member && (roles.length || assignable.length)}
			<div class="label">Roles</div>
			<div class="roles">
				{#each roles as r (r.id)}
					<span class="role">
						<span class="swatch" style:background={hex(r.color)}></span>{r.name}
						{#if canRoles && r.position < store.topPosition(p.serverId!)}
							<button aria-label="Remove role {r.name}" onclick={() => setRoles(member!.roles.filter((x) => x !== r.id))}>×</button>
						{/if}
					</span>
				{/each}
				{#if assignable.length}
					<button class="role add" aria-label="Add role" onclick={addRole}><Plus size={13} /></button>
				{/if}
			</div>
		{/if}
		{#if user.id !== store.me?.id}
			<button class="btn primary msg" onclick={() => messageUser(user!)}>Message</button>
		{/if}
	</div>
{/if}

<style>
	.card {
		position: fixed;
		z-index: 120;
		width: 290px;
		max-width: calc(100vw - 16px);
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 4px;
		box-shadow: var(--shadow);
		padding: 14px;
		--avatar-ring: var(--bg);
	}
	.head {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
	}
	.dn {
		font-size: 18px;
		font-weight: 600;
		margin-top: 8px;
		font-family: var(--font-display);
		overflow-wrap: anywhere;
	}
	.un {
		color: var(--text-2);
		font-size: 14px;
	}
	dl {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 2px 12px;
		margin: 12px 0;
		font-size: 14px;
	}
	dt {
		color: var(--text-3);
	}
	dd {
		margin: 0;
	}
	.label {
		font-size: 13px;
		font-weight: 600;
		color: var(--text-2);
		margin-bottom: 4px;
	}
	.roles {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
	}
	.role {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		padding: 1px 6px;
		border: 1px solid var(--border);
		border-radius: 3px;
		font-size: 13px;
		background: var(--bg-2);
	}
	.role button {
		border: 0;
		background: none;
		padding: 0 0 0 2px;
		cursor: pointer;
		color: var(--text-3);
		font-size: 15px;
		line-height: 1;
	}
	.role.add {
		cursor: pointer;
		padding: 3px 5px;
	}
	.swatch {
		width: 10px;
		height: 10px;
		border-radius: 50%;
	}
	.msg {
		width: 100%;
		margin-top: 14px;
	}
</style>
