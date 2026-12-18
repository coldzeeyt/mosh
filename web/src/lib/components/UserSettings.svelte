<script lang="ts">
	import { store } from '#lib/store.svelte.js';
	import { ui, getTheme, setTheme, type Theme } from '#lib/ui.svelte.js';
	import { api, upload } from '#lib/api.js';
	import type { SelfUser } from '#lib/types.js';
	import SettingsShell from './SettingsShell.svelte';
	import Avatar from './Avatar.svelte';
	import VoiceSettings from './VoiceSettings.svelte';
	import SoundSettings from './SoundSettings.svelte';
	import { voice } from '#lib/voice/engine.svelte.js';

	let tab = $state((ui.dialog?.kind === 'user-settings' && ui.dialog.tab) || 'profile');
	let displayName = $state(store.me?.display_name ?? '');
	let saving = $state(false);
	let err = $state('');
	let theme = $state<Theme>(getTheme());
	let avatarInput: HTMLInputElement | undefined = $state();

	async function saveName() {
		saving = true;
		err = '';
		try {
			store.me = await api<SelfUser>('PATCH', '/users/@me', { display_name: displayName });
			ui.toast('Profile saved');
		} catch (e) {
			err = (e as Error).message;
		} finally {
			saving = false;
		}
	}

	async function pickAvatar(f: File) {
		err = '';
		try {
			store.me = await upload<SelfUser>('/users/@me/avatar', f);
		} catch (e) {
			err = (e as Error).message;
		}
	}

	async function removeAvatar() {
		try {
			store.me = await api<SelfUser>('PATCH', '/users/@me', { remove_avatar: true });
		} catch (e) {
			ui.error(e);
		}
	}

	const themes: { id: Theme; name: string; bg: string; side: string; fg: string }[] = [
		{ id: 'white', name: 'White', bg: '#ffffff', side: '#f4f4f4', fg: '#111111' },
		{ id: 'cream', name: 'Cream', bg: '#fbf7ee', side: '#f3ecdd', fg: '#14110c' },
		{ id: 'dark', name: 'Dark', bg: '#1c1c1c', side: '#232323', fg: '#ececec' }
	];
</script>

<SettingsShell
	title="User settings"
	tabs={[
		{ id: 'profile', label: 'Profile' },
		{ id: 'voice', label: 'Voice & video' },
		{ id: 'sounds', label: 'Sounds' },
		{ id: 'appearance', label: 'Appearance' },
		{ id: 'logout', label: 'Log out', danger: true }
	]}
	bind:tab
	onclose={() => ui.close()}
>
	{#if tab === 'profile' && store.me}
		<h2>Profile</h2>
		<div class="avatar-row">
			<Avatar id={store.me.id} name={store.me.display_name} src={store.me.avatar} size={88} />
			<div class="col">
				<div class="btns">
					<button class="btn" onclick={() => avatarInput?.click()}>Change avatar</button>
					{#if store.me.avatar}<button class="btn plain" onclick={removeAvatar}>Remove</button>{/if}
				</div>
				<span class="hint">PNG, JPEG, GIF or WebP, up to 8 MB.</span>
				<input bind:this={avatarInput} type="file" accept="image/png,image/jpeg,image/gif,image/webp" hidden onchange={(e) => { const f = e.currentTarget.files?.[0]; if (f) pickAvatar(f); e.currentTarget.value = ''; }} />
			</div>
		</div>
		<form
			onsubmit={(e) => {
				e.preventDefault();
				saveName();
			}}
		>
			<div class="field">
				<label for="dn">Display name</label>
				<input id="dn" type="text" bind:value={displayName} maxlength="32" required />
			</div>
			<div class="field">
				<span class="label">Username</span>
				<span>@{store.me.username}</span>
			</div>
			{#if err}<p class="error">{err}</p>{/if}
			<button class="btn primary" disabled={saving || !displayName.trim() || displayName === store.me.display_name}>Save</button>
		</form>
	{:else if tab === 'voice'}
		<VoiceSettings />
	{:else if tab === 'sounds'}
		<SoundSettings />
	{:else if tab === 'appearance'}
		<h2>Appearance</h2>
		<div class="themes" role="radiogroup" aria-label="Theme">
			{#each themes as t (t.id)}
				<button
					class="theme"
					role="radio"
					aria-checked={theme === t.id}
					class:sel={theme === t.id}
					onclick={() => {
						theme = t.id;
						setTheme(t.id);
					}}
				>
					<span class="swatch" style:background={t.bg}>
						<span class="sw-side" style:background={t.side}></span>
						<span class="sw-lines"><span style:background={t.fg}></span><span style:background={t.fg}></span></span>
					</span>
					<span class="tname">{t.name}</span>
				</button>
			{/each}
		</div>
	{:else if tab === 'logout'}
		<h2>Log out</h2>
		<p>You'll need your username and password to log back in on this device.</p>
		<button
			class="btn danger solid"
			onclick={async () => {
				ui.close();
				voice.leave();
				await store.logout();
				location.href = '/login';
			}}>Log out</button
		>
	{/if}
</SettingsShell>

<style>
	h2 {
		font-size: 22px;
		margin-bottom: 20px;
	}
	.avatar-row {
		display: flex;
		gap: 18px;
		align-items: center;
		margin-bottom: 24px;
		flex-wrap: wrap;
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
	.themes {
		display: flex;
		gap: 14px;
		flex-wrap: wrap;
	}
	.theme {
		display: flex;
		flex-direction: column;
		gap: 6px;
		align-items: center;
		border: 0;
		background: none;
		cursor: pointer;
		padding: 0;
	}
	.swatch {
		width: 140px;
		height: 90px;
		border: 1px solid var(--border-strong);
		border-radius: 3px;
		display: flex;
		overflow: hidden;
	}
	.sel .swatch {
		outline: 3px solid var(--accent);
		outline-offset: 2px;
	}
	.sw-side {
		width: 34%;
	}
	.sw-lines {
		flex: 1;
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 14px 10px;
	}
	.sw-lines span {
		height: 6px;
		border-radius: 1px;
		opacity: 0.8;
	}
	.sw-lines span:last-child {
		width: 60%;
	}
	.tname {
		font-weight: 600;
	}
</style>
