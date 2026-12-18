// All live client state, kept in sync by gateway events.
import { api, setToken, getToken, setUnauthorizedHandler } from './api';
import { Gateway, type ConnState } from './gateway';
import {
	KIND,
	PERMS,
	ALL_PERMS,
	idCompare,
	type Channel,
	type FullServer,
	type Id,
	type Member,
	type Message,
	type Presence,
	type ReadState,
	type Role,
	type SelfUser,
	type Server,
	type User,
	type VoiceState,
	type Call
} from './types';

export interface MessageBucket {
	list: Message[];
	/** More history exists above the oldest loaded message. */
	hasMore: boolean;
	loading: boolean;
}

const TYPING_MS = 10_000;

class Store {
	me = $state<SelfUser | null>(null);
	connection = $state<ConnState>('offline');
	ready = $state(false);
	servers = $state<Record<Id, Server>>({});
	serverOrder = $state<Id[]>([]);
	channels = $state<Record<Id, Channel>>({});
	roles = $state<Record<Id, Record<Id, Role>>>({});
	members = $state<Record<Id, Record<Id, Member>>>({});
	readStates = $state<Record<Id, ReadState>>({});
	presences = $state<Record<Id, Presence>>({});
	users = $state<Record<Id, User>>({});
	messages = $state<Record<Id, MessageBucket>>({});
	typing = $state<Record<Id, Record<Id, number>>>({});
	/** Who is in which voice channel, by user id. */
	voiceStates = $state<Record<Id, VoiceState>>({});
	/** DM calls that exist, by channel id. */
	calls = $state<Record<Id, Call>>({});
	voiceEnabled = $state(false);
	/** This gateway connection's id; voice sessions belong to one connection. */
	sessionId = $state('');
	/** The channel on screen (for unread/ack logic). */
	viewing = $state<Id | null>(null);

	gateway: Gateway | null = null;
	private listeners = new Set<(op: string, d: any) => void>();

	get loggedIn() {
		return !!this.me || !!getToken();
	}

	// ---------- session ----------

	async login(username: string, password: string) {
		const r = await api<{ token: string; user: SelfUser }>('POST', '/auth/login', { username, password });
		setToken(r.token);
		this.me = r.user;
		this.connect();
	}

	async register(username: string, password: string, display_name?: string) {
		const r = await api<{ token: string; user: SelfUser }>('POST', '/auth/register', { username, password, display_name });
		setToken(r.token);
		this.me = r.user;
		this.connect();
	}

	async logout() {
		try {
			await api('POST', '/auth/logout');
		} catch {}
		this.reset();
	}

	reset() {
		setToken(null);
		this.gateway?.stop();
		this.gateway = null;
		this.me = null;
		this.ready = false;
		this.connection = 'offline';
		this.servers = {};
		this.serverOrder = [];
		this.channels = {};
		this.roles = {};
		this.members = {};
		this.readStates = {};
		this.presences = {};
		this.messages = {};
		this.typing = {};
		this.voiceStates = {};
		this.calls = {};
	}

	connect() {
		if (this.gateway || !getToken()) return;
		setUnauthorizedHandler(() => this.reset());
		this.gateway = new Gateway(
			(op, d) => this.handle(op, d),
			(s) => (this.connection = s),
			() => this.reset()
		);
		this.gateway.start();
		setInterval(() => this.expireTyping(), 2000);
	}

	/** Subscribe to raw gateway events (for sounds, notifications). */
	on(fn: (op: string, d: any) => void) {
		this.listeners.add(fn);
		return () => this.listeners.delete(fn);
	}

	// ---------- event handling ----------

	private handle(op: string, d: any) {
		const h = (this as any)['on_' + op];
		if (typeof h === 'function') h.call(this, d);
		for (const l of this.listeners) l(op, d);
	}

	private on_ready(d: any) {
		this.me = d.user;
		this.servers = {};
		this.channels = {};
		this.roles = {};
		this.members = {};
		this.serverOrder = [];
		for (const s of d.servers as FullServer[]) this.addServer(s);
		for (const c of d.dms as Channel[]) this.addChannel(c);
		this.readStates = {};
		for (const r of d.read_states as ReadState[]) this.readStates[r.channel_id] = r;
		this.presences = {};
		for (const p of d.presences) this.presences[p.user_id] = p.status;
		this.voiceEnabled = !!d.voice_enabled;
		this.sessionId = d.session_id ?? '';
		this.voiceStates = {};
		for (const v of (d.voice_states ?? []) as VoiceState[]) this.voiceStates[v.user_id] = v;
		this.calls = {};
		for (const c of (d.calls ?? []) as Call[]) this.calls[c.channel_id] = c;
		// Anything that changed while we were away will be refetched.
		this.messages = {};
		this.typing = {};
		this.ready = true;
	}

	private addServer(s: FullServer) {
		const { channels, roles, members, ...server } = s;
		this.servers[s.id] = server;
		if (!this.serverOrder.includes(s.id)) this.serverOrder.push(s.id);
		for (const c of channels) this.addChannel(c);
		this.roles[s.id] = Object.fromEntries(roles.map((r) => [r.id, r]));
		this.members[s.id] = {};
		for (const m of members) {
			this.members[s.id][m.user.id] = m;
			this.users[m.user.id] = m.user;
		}
	}

	private addChannel(c: Channel) {
		this.channels[c.id] = c;
		for (const u of c.recipients ?? []) this.users[u.id] = u;
	}

	private on_voice_state_update(v: VoiceState & { channel_id: Id | null }) {
		if (v.channel_id) this.voiceStates[v.user_id] = v as VoiceState;
		else delete this.voiceStates[v.user_id];
	}
	private on_call_create(c: Call) {
		this.calls[c.channel_id] = c;
	}
	private on_call_update(c: Call) {
		this.calls[c.channel_id] = c;
	}
	private on_call_delete(d: { channel_id: Id }) {
		delete this.calls[d.channel_id];
	}

	/** People in a voice channel or DM call, in join order. */
	voiceIn(cid: Id): VoiceState[] {
		return Object.values(this.voiceStates).filter((v) => v.channel_id === cid);
	}

	private on_server_create(s: FullServer) {
		this.addServer(s);
	}
	private on_server_update(s: Server) {
		if (this.servers[s.id]) this.servers[s.id] = { ...this.servers[s.id], ...s };
	}
	private on_server_delete(d: { id: Id }) {
		delete this.servers[d.id];
		this.serverOrder = this.serverOrder.filter((x) => x !== d.id);
		for (const c of Object.values(this.channels)) if (c.server_id === d.id) delete this.channels[c.id];
		delete this.roles[d.id];
		delete this.members[d.id];
	}
	private on_channel_create(c: Channel) {
		this.addChannel(c);
	}
	private on_channel_update(c: Channel) {
		this.addChannel(c);
	}
	private on_channel_delete(d: { id: Id }) {
		delete this.channels[d.id];
		delete this.messages[d.id];
	}
	private on_member_add(m: Member) {
		(this.members[m.server_id] ??= {})[m.user.id] = m;
		this.users[m.user.id] = m.user;
	}
	private on_member_update(m: Member) {
		this.on_member_add(m);
	}
	private on_member_remove(d: { server_id: Id; user_id: Id }) {
		if (this.members[d.server_id]) delete this.members[d.server_id][d.user_id];
	}
	private on_role_create(r: Role) {
		(this.roles[r.server_id] ??= {})[r.id] = r;
	}
	private on_role_update(r: Role) {
		this.on_role_create(r);
	}
	private on_role_delete(d: { id: Id; server_id: Id }) {
		if (this.roles[d.server_id]) delete this.roles[d.server_id][d.id];
		for (const m of Object.values(this.members[d.server_id] ?? {})) m.roles = m.roles.filter((r) => r !== d.id);
	}
	private on_user_update(u: User) {
		this.users[u.id] = u;
		if (this.me?.id === u.id) this.me = { ...this.me, ...u };
		for (const sid in this.members) {
			const m = this.members[sid][u.id];
			if (m) m.user = u;
		}
		for (const c of Object.values(this.channels)) {
			if (c.recipients) c.recipients = c.recipients.map((r) => (r.id === u.id ? u : r));
		}
	}
	private on_presence_update(d: { user_id: Id; status: Presence }) {
		this.presences[d.user_id] = d.status;
	}
	private on_read_state_update(r: ReadState) {
		this.readStates[r.channel_id] = r;
	}
	private on_typing_start(d: { channel_id: Id; user_id: Id }) {
		(this.typing[d.channel_id] ??= {})[d.user_id] = Date.now() + TYPING_MS;
	}
	private expireTyping() {
		const now = Date.now();
		for (const cid in this.typing) {
			for (const uid in this.typing[cid]) if (this.typing[cid][uid] < now) delete this.typing[cid][uid];
		}
	}

	private on_message_create(m: Message) {
		const ch = this.channels[m.channel_id];
		if (ch) ch.last_message_id = m.id;
		this.users[m.author.id] = m.author;
		if (this.typing[m.channel_id]) delete this.typing[m.channel_id][m.author.id];
		const b = this.messages[m.channel_id];
		if (b) {
			const i = m.nonce ? b.list.findIndex((x) => x.nonce === m.nonce && x.pending) : -1;
			if (i >= 0) b.list[i] = m;
			else if (!b.list.some((x) => x.id === m.id)) b.list.push(m);
		}
		if (m.author.id === this.me?.id) return;
		// Unread + mention badges.
		const rs = (this.readStates[m.channel_id] ??= { channel_id: m.channel_id, last_read_id: '0', mention_count: 0 });
		if (this.isMention(m) && !(this.viewing === m.channel_id && document.hasFocus())) rs.mention_count++;
	}
	private on_message_update(m: Message) {
		const b = this.messages[m.channel_id];
		if (!b) return;
		const i = b.list.findIndex((x) => x.id === m.id);
		if (i >= 0) b.list[i] = m;
	}
	private on_message_delete(d: { id: Id; channel_id: Id }) {
		const b = this.messages[d.channel_id];
		if (b) b.list = b.list.filter((x) => x.id !== d.id);
	}
	private on_reaction_add(d: { message_id: Id; channel_id: Id; user_id: Id; emoji: string }) {
		const m = this.messages[d.channel_id]?.list.find((x) => x.id === d.message_id);
		if (!m) return;
		const r = m.reactions.find((r) => r.emoji === d.emoji);
		if (r) {
			if (!r.user_ids.includes(d.user_id)) r.user_ids.push(d.user_id);
		} else m.reactions.push({ emoji: d.emoji, user_ids: [d.user_id] });
	}
	private on_reaction_remove(d: { message_id: Id; channel_id: Id; user_id: Id; emoji: string }) {
		const m = this.messages[d.channel_id]?.list.find((x) => x.id === d.message_id);
		if (!m) return;
		const r = m.reactions.find((r) => r.emoji === d.emoji);
		if (!r) return;
		r.user_ids = r.user_ids.filter((u) => u !== d.user_id);
		if (r.user_ids.length === 0) m.reactions = m.reactions.filter((x) => x !== r);
	}

	// ---------- queries ----------

	isMention(m: Message): boolean {
		const me = this.me?.id;
		if (!me || m.author.id === me) return false;
		const ch = this.channels[m.channel_id];
		if (ch && ch.server_id === null) return true;
		return m.mentions.includes(me) || m.mention_everyone;
	}

	isUnread(cid: Id): boolean {
		const c = this.channels[cid];
		if (!c?.last_message_id) return false;
		const rs = this.readStates[cid];
		// No read state yet: we joined after these messages, so they count as read.
		if (!rs) return false;
		return idCompare(c.last_message_id, rs.last_read_id) > 0;
	}

	mentionCount(cid: Id): number {
		return this.readStates[cid]?.mention_count ?? 0;
	}

	serverChannels(sid: Id): Channel[] {
		return Object.values(this.channels)
			.filter((c) => c.server_id === sid)
			.sort((a, b) => a.position - b.position || idCompare(a.id, b.id));
	}

	serverUnread(sid: Id): { unread: boolean; mentions: number } {
		let unread = false,
			mentions = 0;
		for (const c of Object.values(this.channels)) {
			if (c.server_id !== sid || c.kind !== KIND.TEXT) continue;
			if (this.isUnread(c.id)) unread = true;
			mentions += this.mentionCount(c.id);
		}
		return { unread, mentions };
	}

	get dms(): Channel[] {
		return Object.values(this.channels)
			.filter((c) => c.server_id === null)
			.sort((a, b) => idCompare(b.last_message_id ?? b.id, a.last_message_id ?? a.id));
	}

	dmMentions(): number {
		return this.dms.reduce((n, c) => n + this.mentionCount(c.id), 0);
	}

	dmName(c: Channel): string {
		if (c.kind === KIND.GROUP_DM && c.name) return c.name;
		const others = (c.recipients ?? []).filter((u) => u.id !== this.me?.id);
		if (others.length === 0) return 'Just you';
		return others.map((u) => u.display_name).join(', ');
	}

	presence(uid: Id): Presence {
		if (uid === this.me?.id && this.connection === 'connected') {
			const s = this.me.status;
			return s === 'invisible' ? 'offline' : (this.presences[uid] ?? s);
		}
		return this.presences[uid] ?? 'offline';
	}

	member(sid: Id | null | undefined, uid: Id): Member | undefined {
		return sid ? this.members[sid]?.[uid] : undefined;
	}

	/** Name to show for a user in a given server (nickname wins). */
	nameIn(sid: Id | null | undefined, u: User): string {
		return this.member(sid, u.id)?.nickname || this.users[u.id]?.display_name || u.display_name;
	}

	sortedRoles(sid: Id): Role[] {
		return Object.values(this.roles[sid] ?? {}).sort((a, b) => b.position - a.position);
	}

	/** Color of a member's highest colored role, as CSS, or null. */
	roleColor(sid: Id | null | undefined, uid: Id): string | null {
		const m = this.member(sid, uid);
		if (!m || !sid) return null;
		let best: Role | null = null;
		for (const rid of m.roles) {
			const r = this.roles[sid]?.[rid];
			if (r && r.color && (!best || r.position > best.position)) best = r;
		}
		return best ? '#' + best.color.toString(16).padStart(6, '0') : null;
	}

	perms(sid: Id | null | undefined): number {
		if (!sid) return PERMS.SEND_MESSAGES | PERMS.ATTACH_FILES | PERMS.ADD_REACTIONS;
		const me = this.me?.id;
		const s = this.servers[sid];
		if (!s || !me) return 0;
		if (s.owner_id === me) return ALL_PERMS;
		const m = this.members[sid]?.[me];
		let bits = this.roles[sid]?.[sid]?.permissions ?? 0;
		for (const rid of m?.roles ?? []) bits |= this.roles[sid]?.[rid]?.permissions ?? 0;
		return bits & PERMS.ADMINISTRATOR ? ALL_PERMS : bits;
	}

	can(sid: Id | null | undefined, p: number): boolean {
		return (this.perms(sid) & p) === p;
	}

	/** My highest role position (owner = Infinity). */
	topPosition(sid: Id, uid?: Id): number {
		const id = uid ?? this.me?.id;
		if (!id) return 0;
		if (this.servers[sid]?.owner_id === id) return Infinity;
		const m = this.members[sid]?.[id];
		let top = 0;
		for (const rid of m?.roles ?? []) top = Math.max(top, this.roles[sid]?.[rid]?.position ?? 0);
		return top;
	}

	outranks(sid: Id, uid: Id): boolean {
		if (uid === this.servers[sid]?.owner_id) return false;
		return this.topPosition(sid) > this.topPosition(sid, uid);
	}

	// ---------- actions ----------

	async loadMessages(cid: Id, before?: Id) {
		const b = (this.messages[cid] ??= { list: [], hasMore: true, loading: false });
		if (b.loading) return;
		b.loading = true;
		try {
			const q = before ? `?limit=50&before=${before}` : '?limit=50';
			const page = await api<Message[]>('GET', `/channels/${cid}/messages${q}`);
			const bucket = this.messages[cid];
			if (!bucket) return;
			const known = new Set(bucket.list.map((m) => m.id));
			const fresh = page.filter((m) => !known.has(m.id));
			bucket.list = before ? [...fresh, ...bucket.list] : [...fresh, ...bucket.list.filter((m) => m.pending)];
			if (!before) bucket.list.sort((a, b) => (a.pending ? 1 : b.pending ? -1 : idCompare(a.id, b.id)));
			bucket.hasMore = page.length === 50;
		} finally {
			if (this.messages[cid]) this.messages[cid].loading = false;
		}
	}

	async sendMessage(cid: Id, content: string, opts: { reply_to_id?: Id | null; attachment_ids?: Id[]; attachments?: any[] } = {}) {
		const nonce = crypto.randomUUID();
		const me = this.me!;
		const b = (this.messages[cid] ??= { list: [], hasMore: true, loading: false });
		const pending: Message = {
			id: '9223372036854775807',
			channel_id: cid,
			author: me,
			content,
			reply_to: null,
			reply_to_id: opts.reply_to_id ?? null,
			mentions: [],
			mention_everyone: false,
			embeds: [],
			attachments: opts.attachments ?? [],
			reactions: [],
			edited_at: null,
			created_at: new Date().toISOString(),
			nonce,
			pending: true
		};
		b.list.push(pending);
		try {
			const m = await api<Message>('POST', `/channels/${cid}/messages`, {
				content,
				nonce,
				reply_to_id: opts.reply_to_id ?? undefined,
				attachment_ids: opts.attachment_ids ?? []
			});
			const bucket = this.messages[cid];
			if (bucket) {
				const i = bucket.list.findIndex((x) => x.nonce === nonce && x.pending);
				if (i >= 0) {
					if (bucket.list.some((x) => x.id === m.id)) bucket.list.splice(i, 1);
					else bucket.list[i] = m;
				}
			}
		} catch (e) {
			const bucket = this.messages[cid];
			const x = bucket?.list.find((x) => x.nonce === nonce);
			if (x) {
				x.failed = true;
				x.pending = true;
			}
			throw e;
		}
	}

	private ackTimers: Record<Id, ReturnType<typeof setTimeout>> = {};
	/** Mark a channel read up to its latest message (debounced). */
	ack(cid: Id) {
		const c = this.channels[cid];
		if (!c?.last_message_id) return;
		const rs = this.readStates[cid];
		if (rs && rs.mention_count === 0 && idCompare(rs.last_read_id, c.last_message_id) >= 0) return;
		const last = c.last_message_id;
		this.readStates[cid] = { channel_id: cid, last_read_id: last, mention_count: 0 };
		clearTimeout(this.ackTimers[cid]);
		this.ackTimers[cid] = setTimeout(() => {
			api('POST', `/channels/${cid}/ack`, { message_id: last }).catch(() => {});
		}, 400);
	}

	private lastTyping: Record<Id, number> = {};
	typingStart(cid: Id) {
		const now = Date.now();
		if ((this.lastTyping[cid] ?? 0) + 8000 > now) return;
		this.lastTyping[cid] = now;
		this.gateway?.send('typing_start', { channel_id: cid });
	}
	typingStop(cid: Id) {
		this.lastTyping[cid] = 0;
	}

	async setStatus(status: SelfUser['status']) {
		if (this.me) this.me.status = status;
		this.gateway?.send('presence_update', { status });
	}

	async openDm(userIds: Id[]): Promise<Channel> {
		const c = await api<Channel>('POST', '/dms', { recipient_ids: userIds });
		this.addChannel(c);
		return c;
	}

	async toggleReaction(m: Message, emoji: string) {
		const mine = m.reactions.find((r) => r.emoji === emoji)?.user_ids.includes(this.me!.id);
		const path = `/channels/${m.channel_id}/messages/${m.id}/reactions/${encodeURIComponent(emoji)}`;
		await api(mine ? 'DELETE' : 'PUT', path);
	}
}

export const store = new Store();
