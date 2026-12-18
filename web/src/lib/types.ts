export type Id = string;

export interface User {
	id: Id;
	username: string;
	display_name: string;
	avatar: string | null;
}
export interface SelfUser extends User {
	status: Status;
}
export type Status = 'online' | 'idle' | 'dnd' | 'invisible';
export type Presence = 'online' | 'idle' | 'dnd' | 'offline';

export const KIND = { TEXT: 0, VOICE: 1, CATEGORY: 2, DM: 3, GROUP_DM: 4 } as const;

export interface Channel {
	id: Id;
	server_id: Id | null;
	kind: number;
	name: string;
	topic: string;
	parent_id: Id | null;
	position: number;
	owner_id: Id | null;
	last_message_id: Id | null;
	bitrate: number;
	user_limit: number;
	recipients?: User[];
}
export interface VoiceState {
	user_id: Id;
	channel_id: Id;
	server_id: Id | null;
	session_id: string;
	self_mute: boolean;
	self_deaf: boolean;
	/** Muted by a moderator. */
	mute: boolean;
	self_video: boolean;
	self_stream: boolean;
}
export interface Call {
	channel_id: Id;
	ringing: Id[];
}
export interface Role {
	id: Id;
	server_id: Id;
	name: string;
	color: number;
	permissions: number;
	position: number;
	hoist: boolean;
}
export interface Member {
	server_id: Id;
	user: User;
	nickname: string | null;
	roles: Id[];
	joined_at: string;
	muted_until: string | null;
}
export interface Server {
	id: Id;
	name: string;
	icon: string | null;
	owner_id: Id;
}
export interface FullServer extends Server {
	channels: Channel[];
	roles: Role[];
	members: Member[];
}
export interface Attachment {
	id: Id;
	filename: string;
	content_type: string;
	size: number;
	url: string;
	width: number | null;
	height: number | null;
}
export interface Embed {
	url: string;
	type: 'link' | 'image';
	site_name?: string;
	title?: string;
	description?: string;
	image?: string;
}
export interface Reaction {
	emoji: string;
	user_ids: Id[];
}
export interface Message {
	id: Id;
	channel_id: Id;
	author: User;
	content: string;
	reply_to: { id: Id; author: User | null; content: string } | null;
	reply_to_id: Id | null;
	mentions: Id[];
	mention_everyone: boolean;
	embeds: Embed[];
	attachments: Attachment[];
	reactions: Reaction[];
	edited_at: string | null;
	created_at: string;
	nonce?: string;
	/** Client-only: still sending / failed. */
	pending?: boolean;
	failed?: boolean;
}
export interface ReadState {
	channel_id: Id;
	last_read_id: Id;
	mention_count: number;
}
export interface Invite {
	code: string;
	server_id: Id;
	inviter_id: Id;
	max_uses: number;
	uses: number;
	expires_at: string | null;
	created_at: string;
}

export const PERMS = {
	ADMINISTRATOR: 1 << 0,
	MANAGE_SERVER: 1 << 1,
	MANAGE_CHANNELS: 1 << 2,
	MANAGE_ROLES: 1 << 3,
	KICK_MEMBERS: 1 << 4,
	BAN_MEMBERS: 1 << 5,
	MUTE_MEMBERS: 1 << 6,
	CREATE_INVITE: 1 << 7,
	SEND_MESSAGES: 1 << 8,
	MANAGE_MESSAGES: 1 << 9,
	ATTACH_FILES: 1 << 10,
	ADD_REACTIONS: 1 << 11,
	MENTION_EVERYONE: 1 << 12,
	CONNECT: 1 << 13,
	SPEAK: 1 << 14,
	STREAM: 1 << 15
} as const;
export const ALL_PERMS = (1 << 16) - 1;

export const PERM_LABELS: { bit: number; name: string; help: string }[] = [
	{ bit: PERMS.ADMINISTRATOR, name: 'Administrator', help: 'Every permission, and bypasses all limits.' },
	{ bit: PERMS.MANAGE_SERVER, name: 'Manage server', help: 'Rename the server, change its icon, see invites.' },
	{ bit: PERMS.MANAGE_CHANNELS, name: 'Manage channels', help: 'Create, edit and delete channels.' },
	{ bit: PERMS.MANAGE_ROLES, name: 'Manage roles', help: 'Create and edit roles below their own.' },
	{ bit: PERMS.KICK_MEMBERS, name: 'Kick members', help: '' },
	{ bit: PERMS.BAN_MEMBERS, name: 'Ban members', help: '' },
	{ bit: PERMS.MUTE_MEMBERS, name: 'Mute members', help: 'Time out members so they cannot talk.' },
	{ bit: PERMS.CREATE_INVITE, name: 'Create invites', help: '' },
	{ bit: PERMS.SEND_MESSAGES, name: 'Send messages', help: '' },
	{ bit: PERMS.MANAGE_MESSAGES, name: 'Manage messages', help: "Delete other people's messages." },
	{ bit: PERMS.ATTACH_FILES, name: 'Attach files', help: '' },
	{ bit: PERMS.ADD_REACTIONS, name: 'Add reactions', help: '' },
	{ bit: PERMS.MENTION_EVERYONE, name: 'Mention @everyone', help: '' },
	{ bit: PERMS.CONNECT, name: 'Join voice', help: '' },
	{ bit: PERMS.SPEAK, name: 'Speak', help: '' },
	{ bit: PERMS.STREAM, name: 'Video and go live', help: '' }
];

/** Creation time of a snowflake id. */
export function idTime(id: Id): Date {
	const ms = Number(BigInt(id) >> 22n) + 1_735_689_600_000;
	return new Date(ms);
}
export function idCompare(a: Id, b: Id): number {
	const x = BigInt(a),
		y = BigInt(b);
	return x < y ? -1 : x > y ? 1 : 0;
}
