<script lang="ts">
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { ArrowUp, ArrowDown, Trash2, Plus } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { api, upload, fileUrl } from '#lib/api.js';
	import { PERMS, PERM_LABELS, type Invite, type Role, type Server, type User } from '#lib/types.js';
	import { initials } from '#lib/util/format.js';
	import SettingsShell from './SettingsShell.svelte';
	import Avatar from './Avatar.svelte';
	import { memberMenu } from './memberMenu';

	let { serverId }: { serverId: string } = $props();
	let server = $derived(store.servers[serverId]);
	let isOwner = $derived(server?.owner_id === store.me?.id);

	let tabs = $derived(
		[
			store.can(serverId, PERMS.MANAGE_SERVER) && { id: 'overview', label: 'Overview' },
			store.can(serverId, PERMS.MANAGE_ROLES) && { id: 'roles', label: 'Roles' },
			{ id: 'members', label: 'Members' },
			store.can(serverId, PERMS.MANAGE_SERVER) && { id: 'invites', label: 'Invites' },
			store.can(serverId, PERMS.BAN_MEMBERS) && { id: 'bans', label: 'Bans' },
			isOwner && { id: 'delete', label: 'Delete server', danger: true }
		].filter(Boolean) as { id: string; label: string; danger?: boolean }[]
	);
	let tab = $state((ui.dialog?.kind === 'server-settings' && ui.dialog.tab) || '');
	$effect(() => {
		if (!tabs.some((t) => t.id === tab)) tab = tabs[0]?.id ?? 'members';
	});
	$effect(() => {
		if (!server) ui.close();
	});

	// ---- overview ----
	let name = $state(untrack(() => store.servers[serverId]?.name ?? ''));
	let iconInput: HTMLInputElement | undefined = $state();
	async function saveOverview() {
		try {
			await api<Server>('PATCH', `/servers/${serverId}`, { name });
			ui.toast('Saved');
		} catch (e) {
			ui.error(e);
		}
	}

	// ---- roles ----
	let roles = $derived(store.sortedRoles(serverId));
	let selRoleId = $state<string | null>(null);
	let selRole = $derived(roles.find((r) => r.id === selRoleId) ?? roles.find((r) => r.id !== serverId) ?? roles[0]);
	let myTop = $derived(store.topPosition(serverId));
	let editable = $derived(!!selRole && (selRole.id === serverId || selRole.position < myTop));
	let roleName = $state('');
	let roleColor = $state('#000000');
	$effect(() => {
		if (selRole) {
			roleName = selRole.name;
			roleColor = '#' + selRole.color.toString(16).padStart(6, '0');
		}
	});
	async function patchRole(r: Role, body: Partial<Role>) {
		try {
			await api('PATCH', `/servers/${serverId}/roles/${r.id}`, body);
		} catch (e) {
			ui.error(e);
		}
	}
	async function createRole() {
		try {
			const r = await api<Role>('POST', `/servers/${serverId}/roles`, { name: 'new role' });
			selRoleId = r.id;
		} catch (e) {
			ui.error(e);
		}
	}

	// ---- members ----
	let memberQuery = $state('');
	let memberList = $derived(
		Object.values(store.members[serverId] ?? {})
			.filter((m) => {
				const q = memberQuery.toLowerCase();
				return !q || m.user.username.toLowerCase().includes(q) || m.user.display_name.toLowerCase().includes(q) || m.nickname?.toLowerCase().includes(q);
			})
			.sort((a, b) => store.nameIn(serverId, a.user).localeCompare(store.nameIn(serverId, b.user)))
	);

	// ---- invites / bans ----
	let invites = $state<Invite[] | null>(null);
	let bans = $state<{ user: User; reason: string; created_at: string }[] | null>(null);
	$effect(() => {
		if (tab === 'invites') api<Invite[]>('GET', `/servers/${serverId}/invites`).then((v) => (invites = v), ui.error.bind(ui));
		if (tab === 'bans') api('GET', `/servers/${serverId}/bans`).then((v) => (bans = v), ui.error.bind(ui));
	});

	let confirmName = $state('');
</script>

{#if server}
	<SettingsShell title={server.name} {tabs} bind:tab onclose={() => ui.close()}>
		{#if tab === 'overview'}
			<h2>Overview</h2>
			<div class="icon-row">
				<span class="sicon">
					{#if server.icon}<img src={fileUrl(server.icon)} alt="" />{:else}{initials(server.name)}{/if}
				</span>
				<div class="col">
					<div class="btns">
						<button class="btn" onclick={() => iconInput?.click()}>Change icon</button>
						{#if server.icon}<button class="btn plain" onclick={() => api('PATCH', `/servers/${serverId}`, { remove_icon: true }).catch(ui.error.bind(ui))}>Remove</button>{/if}
					</div>
					<span class="hint">Square images look best.</span>
				</div>
				<input
					bind:this={iconInput}
					type="file"
					accept="image/png,image/jpeg,image/gif,image/webp"
					hidden
					onchange={(e) => {
						const f = e.currentTarget.files?.[0];
						if (f) upload(`/servers/${serverId}/icon`, f).catch(ui.error.bind(ui));
						e.currentTarget.value = '';
					}}
				/>
			</div>
			<form
				onsubmit={(e) => {
					e.preventDefault();
					saveOverview();
				}}
			>
				<div class="field">
					<label for="svn">Server name</label>
					<input id="svn" type="text" bind:value={name} maxlength="100" required />
				</div>
				<button class="btn primary" disabled={!name.trim() || name === server.name}>Save</button>
			</form>
		{:else if tab === 'roles'}
			<h2>Roles</h2>
			<div class="roles">
				<div class="rlist">
					<button class="btn" onclick={createRole}><Plus size={15} /> New role</button>
					<ul>
						{#each roles as r (r.id)}
							<li>
								<button class="rbtn" class:sel={selRole?.id === r.id} onclick={() => (selRoleId = r.id)}>
									<span class="dot" style:background={r.color ? '#' + r.color.toString(16).padStart(6, '0') : 'var(--border-strong)'}></span>
									<span class="rn">{r.name}</span>
								</button>
							</li>
						{/each}
					</ul>
					<p class="hint">Higher roles outrank lower ones. You can edit roles below your own.</p>
				</div>
				{#if selRole}
					{@const r = selRole}
					<div class="redit">
						<fieldset disabled={!editable}>
							{#if r.id !== serverId}
								<div class="rowf">
									<div class="field grow">
										<label for="rname">Role name</label>
										<input id="rname" type="text" bind:value={roleName} maxlength="100" onchange={() => patchRole(r, { name: roleName })} />
									</div>
									<div class="field">
										<label for="rcol">Color</label>
										<input id="rcol" type="color" bind:value={roleColor} onchange={() => patchRole(r, { color: parseInt(roleColor.slice(1), 16) })} />
									</div>
								</div>
								<label class="check">
									<input type="checkbox" checked={r.hoist} onchange={(e) => patchRole(r, { hoist: e.currentTarget.checked })} />
									<span>Show members with this role separately in the member list</span>
								</label>
								<div class="order">
									<button class="btn" disabled={r.position + 1 >= myTop || r.position >= roles.length - 1} onclick={() => patchRole(r, { position: r.position + 1 })}><ArrowUp size={15} /> Move up</button>
									<button class="btn" disabled={r.position <= 1} onclick={() => patchRole(r, { position: r.position - 1 })}><ArrowDown size={15} /> Move down</button>
								</div>
							{:else}
								<p class="hint">@everyone applies to every member of the server.</p>
							{/if}
							<h3>Permissions</h3>
							<ul class="perms">
								{#each PERM_LABELS as p (p.bit)}
									<li>
										<label class="check">
											<input
												type="checkbox"
												checked={(r.permissions & p.bit) !== 0}
												disabled={!isOwner && !store.can(serverId, p.bit)}
												onchange={(e) => patchRole(r, { permissions: e.currentTarget.checked ? r.permissions | p.bit : r.permissions & ~p.bit })}
											/>
											<span><span class="pname">{p.name}</span>{#if p.help}<span class="phelp">{p.help}</span>{/if}</span>
										</label>
									</li>
								{/each}
							</ul>
							{#if r.id !== serverId}
								<button
									class="btn danger"
									onclick={() =>
										ui.open({
											kind: 'confirm',
											title: `Delete ${r.name}`,
											body: 'Members with this role will lose it.',
											confirm: 'Delete role',
											danger: true,
											run: async () => {
												await api('DELETE', `/servers/${serverId}/roles/${r.id}`);
												ui.open({ kind: 'server-settings', serverId, tab: 'roles' });
											}
										})}><Trash2 size={15} /> Delete role</button
								>
							{/if}
						</fieldset>
					</div>
				{/if}
			</div>
		{:else if tab === 'members'}
			<h2>Members</h2>
			<input type="search" placeholder="Search members" bind:value={memberQuery} class="search" />
			<ul class="mlist">
				{#each memberList as m (m.user.id)}
					<li>
						<Avatar id={m.user.id} name={m.user.display_name} src={m.user.avatar} size={32} />
						<span class="mnames">
							<span class="mn" style:color={store.roleColor(serverId, m.user.id)}>{store.nameIn(serverId, m.user)}</span>
							<span class="mu">@{m.user.username}{m.muted_until && new Date(m.muted_until) > new Date() ? ' · timed out' : ''}</span>
						</span>
						<span class="mroles">
							{#each m.roles as rid (rid)}{#if store.roles[serverId]?.[rid]}<span class="tag">{store.roles[serverId][rid].name}</span>{/if}{/each}
						</span>
						<button class="btn" onclick={(e) => memberMenu(e, m.user, serverId)}>Actions</button>
					</li>
				{/each}
			</ul>
		{:else if tab === 'invites'}
			<h2>Invites</h2>
			{#if invites === null}
				<p class="hint">Loading…</p>
			{:else if invites.length === 0}
				<p>No active invites.</p>
			{:else}
				<table>
					<thead><tr><th>Code</th><th>Created by</th><th>Uses</th><th>Expires</th><th></th></tr></thead>
					<tbody>
						{#each invites as inv (inv.code)}
							<tr>
								<td class="code">{inv.code}</td>
								<td>{store.users[inv.inviter_id]?.display_name ?? '—'}</td>
								<td>{inv.uses}{inv.max_uses ? ` / ${inv.max_uses}` : ''}</td>
								<td>{inv.expires_at ? new Date(inv.expires_at).toLocaleString() : 'Never'}</td>
								<td>
									<button
										class="btn"
										onclick={async () => {
											try {
												await api('DELETE', `/invites/${inv.code}`);
												invites = invites!.filter((i) => i.code !== inv.code);
											} catch (e) {
												ui.error(e);
											}
										}}>Revoke</button
									>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			{/if}
		{:else if tab === 'bans'}
			<h2>Bans</h2>
			{#if bans === null}
				<p class="hint">Loading…</p>
			{:else if bans.length === 0}
				<p>No one is banned.</p>
			{:else}
				<ul class="mlist">
					{#each bans as b (b.user.id)}
						<li>
							<Avatar id={b.user.id} name={b.user.display_name} src={b.user.avatar} size={32} />
							<span class="mnames"><span class="mn">{b.user.display_name}</span><span class="mu">@{b.user.username}{b.reason ? ' · ' + b.reason : ''}</span></span>
							<button
								class="btn"
								onclick={async () => {
									try {
										await api('DELETE', `/servers/${serverId}/bans/${b.user.id}`);
										bans = bans!.filter((x) => x.user.id !== b.user.id);
									} catch (e) {
										ui.error(e);
									}
								}}>Unban</button
							>
						</li>
					{/each}
				</ul>
			{/if}
		{:else if tab === 'delete'}
			<h2>Delete server</h2>
			<p>This permanently deletes <strong>{server.name}</strong>, its channels and all of its messages.</p>
			<div class="field">
				<label for="cn">Type the server name to confirm</label>
				<input id="cn" type="text" bind:value={confirmName} autocomplete="off" />
			</div>
			<button
				class="btn danger solid"
				disabled={confirmName !== server.name}
				onclick={async () => {
					try {
						await api('DELETE', `/servers/${serverId}`);
						ui.close();
						goto('/channels/@me');
					} catch (e) {
						ui.error(e);
					}
				}}>Delete server</button
			>
		{/if}
	</SettingsShell>
{/if}

<style>
	h2 {
		font-size: 22px;
		margin-bottom: 20px;
	}
	h3 {
		font-size: 15px;
		margin: 18px 0 8px;
		font-family: var(--font);
	}
	.icon-row {
		display: flex;
		gap: 16px;
		align-items: center;
		margin-bottom: 20px;
		flex-wrap: wrap;
	}
	.sicon {
		width: 80px;
		height: 80px;
		border-radius: 10px;
		border: 1px solid var(--border-strong);
		display: flex;
		align-items: center;
		justify-content: center;
		font-size: 26px;
		font-weight: 600;
		overflow: hidden;
		background: var(--bg-2);
	}
	.sicon img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.col {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.btns {
		display: flex;
		gap: 6px;
	}
	form {
		max-width: 420px;
	}
	.roles {
		display: flex;
		gap: 20px;
		align-items: flex-start;
	}
	.rlist {
		width: 200px;
		flex: none;
	}
	.rlist ul {
		list-style: none;
		padding: 0;
		margin: 10px 0;
		border: 1px solid var(--border);
	}
	.rbtn {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 7px 10px;
		border: 0;
		background: none;
		cursor: pointer;
		text-align: left;
	}
	.rbtn:hover {
		background: var(--bg-hover);
	}
	.rbtn.sel {
		background: var(--bg-active);
		font-weight: 600;
	}
	.rn {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.dot {
		width: 11px;
		height: 11px;
		border-radius: 50%;
		flex: none;
	}
	.redit {
		flex: 1;
		min-width: 0;
	}
	fieldset {
		border: 0;
		padding: 0;
		margin: 0;
		min-width: 0;
	}
	.rowf {
		display: flex;
		gap: 12px;
		align-items: flex-end;
	}
	.grow {
		flex: 1;
	}
	input[type='color'] {
		width: 52px;
		height: 36px;
		padding: 2px;
		border: 1px solid var(--border-strong);
		background: var(--bg-input);
		border-radius: 2px;
	}
	.order {
		display: flex;
		gap: 6px;
		margin-top: 12px;
		flex-wrap: wrap;
	}
	.perms {
		list-style: none;
		padding: 0;
		margin: 0 0 16px;
		border: 1px solid var(--border);
	}
	.perms li {
		padding: 8px 10px;
		border-bottom: 1px solid var(--border);
	}
	.perms li:last-child {
		border-bottom: 0;
	}
	.pname {
		display: block;
		font-weight: 600;
	}
	.phelp {
		display: block;
		font-size: 13.5px;
		color: var(--text-3);
	}
	.search {
		margin-bottom: 12px;
		max-width: 360px;
	}
	.mlist {
		list-style: none;
		padding: 0;
		margin: 0;
		border: 1px solid var(--border);
	}
	.mlist li {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 8px 10px;
		border-bottom: 1px solid var(--border);
	}
	.mlist li:last-child {
		border-bottom: 0;
	}
	.mnames {
		display: flex;
		flex-direction: column;
		min-width: 0;
		flex: 1;
	}
	.mn {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.mu {
		font-size: 13.5px;
		color: var(--text-3);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.mroles {
		display: flex;
		gap: 4px;
		flex-wrap: wrap;
		justify-content: flex-end;
		max-width: 40%;
	}
	.tag {
		font-size: 13px;
		padding: 0 5px;
		border: 1px solid var(--border-strong);
		border-radius: 2px;
		white-space: nowrap;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 14px;
	}
	th,
	td {
		text-align: left;
		padding: 7px 8px;
		border-bottom: 1px solid var(--border);
	}
	th {
		background: var(--bg-2);
		font-weight: 600;
	}
	.code {
		font-family: var(--mono);
	}
	@media (max-width: 700px) {
		.roles {
			flex-direction: column;
		}
		.rlist {
			width: 100%;
		}
		.mroles {
			display: none;
		}
		table,
		thead,
		tbody,
		tr,
		td {
			display: block;
		}
		thead {
			display: none;
		}
		tr {
			border: 1px solid var(--border);
			margin-bottom: 8px;
		}
		td {
			border: 0;
			padding: 4px 8px;
		}
	}
</style>
