import { goto } from '$app/navigation';
import { MessageSquare, UserX, Ban, Clock, Copy, MicOff, PhoneOff } from '@lucide/svelte';
import { voice } from '#lib/voice/engine.svelte.js';
import { voiceSettings } from '#lib/voice/settings.svelte.js';
import { store } from '#lib/store.svelte.js';
import { ui, type MenuItem } from '#lib/ui.svelte.js';
import { api } from '#lib/api.js';
import { PERMS, type User } from '#lib/types.js';

export async function messageUser(u: User) {
	try {
		const c = await store.openDm([u.id]);
		ui.profile = null;
		ui.rightOpen = false;
		goto(`/channels/@me/${c.id}`);
	} catch (e) {
		ui.error(e);
	}
}

export function memberActions(u: User, sid: string | null): MenuItem[] {
	const items: MenuItem[] = [];
	const me = store.me?.id;
	if (u.id !== me) items.push({ label: 'Message', icon: MessageSquare, action: () => messageUser(u) });
	items.push({ label: 'Copy username', icon: Copy, action: () => navigator.clipboard.writeText(u.username) });
	const vs = store.voiceStates[u.id];
	if (u.id !== me && vs && voice.channelId && vs.channel_id === voice.channelId) {
		items.push(
			{ label: '', separator: true },
			{
				label: 'User volume',
				slider: {
					value: voiceSettings.volumeOf(u.id),
					max: 200,
					oninput: (v) => {
						voiceSettings.setVolume(u.id, v);
						voice.refreshGains();
					}
				}
			},
			{
				label: 'Mute for me',
				checked: voiceSettings.isLocallyMuted(u.id),
				action: () => {
					voiceSettings.toggleLocalMute(u.id);
					voice.refreshGains();
				}
			}
		);
	}
	if (sid && vs?.server_id === sid && u.id !== me && store.outranks(sid, u.id) && store.can(sid, PERMS.MUTE_MEMBERS)) {
		items.push(
			{ label: '', separator: true },
			{
				label: vs.mute ? 'Server unmute' : 'Server mute',
				icon: MicOff,
				action: () => api('PATCH', `/servers/${sid}/members/${u.id}/voice`, { mute: !vs.mute }).catch((e) => ui.error(e))
			},
			{
				label: 'Disconnect from voice',
				icon: PhoneOff,
				danger: true,
				action: () => api('DELETE', `/servers/${sid}/members/${u.id}/voice`).catch((e) => ui.error(e))
			}
		);
	}
	if (sid && u.id !== me && store.outranks(sid, u.id)) {
		const name = store.nameIn(sid, u);
		const mod: MenuItem[] = [];
		if (store.can(sid, PERMS.MUTE_MEMBERS)) mod.push({ label: 'Time out', icon: Clock, action: () => ui.open({ kind: 'timeout', serverId: sid, userId: u.id }) });
		if (store.can(sid, PERMS.KICK_MEMBERS))
			mod.push({
				label: `Kick ${name}`,
				icon: UserX,
				danger: true,
				action: () =>
					ui.open({
						kind: 'confirm',
						title: `Kick ${name}`,
						body: 'They can rejoin with an invite.',
						confirm: 'Kick',
						danger: true,
						run: () => api('DELETE', `/servers/${sid}/members/${u.id}`)
					})
			});
		if (store.can(sid, PERMS.BAN_MEMBERS))
			mod.push({
				label: `Ban ${name}`,
				icon: Ban,
				danger: true,
				action: () =>
					ui.open({
						kind: 'confirm',
						title: `Ban ${name}`,
						body: 'They will be removed and cannot rejoin until unbanned.',
						confirm: 'Ban',
						danger: true,
						run: () => api('PUT', `/servers/${sid}/bans/${u.id}`, { reason: '' })
					})
			});
		if (mod.length) items.push({ label: '', separator: true }, ...mod);
	}
	return items;
}

export function memberMenu(e: MouseEvent, u: User, sid: string | null) {
	ui.openMenu(e, memberActions(u, sid));
}

